#![forbid(unsafe_code)]
//! `tear` model-based test host for Slat's stateful and concurrent subsystems.
//!
//! Serves four model tests over the `tear-host` protocol:
//! - `ui-state-machine`: `SlatApp` overlays, `InputMode`, Spaces/Slats, and headless Rune layout.
//! - `engine-ipc-recovery`: `RealEngineHost` over `AF_UNIX` NDJSON sockets + sidecar crash recovery.
//! - `deadbolt-passkey-async`: concurrent `LiveDeadboltBackend` IPC, watch stream, and passkeys.
//! - `osr-frame-pipeline`: concurrent `SlatViewport` frame decisions and `MachSurfacePipe` registry.
//!
//! Run with:
//! `tear test crates/slat-tear/Cargo.toml --runs 50`

mod deadbolt_async;
mod engine_ipc;
mod osr_frame;
mod ui_state;

use tear_host::{ErasedTest, serve_tests};

fn main() {
    let tests: Vec<Box<dyn ErasedTest>> = vec![
        Box::new(ui_state::UiStateMachineTest),
        Box::new(engine_ipc::EngineIpcRecoveryTest),
        Box::new(deadbolt_async::DeadboltPasskeyAsyncTest),
        Box::new(osr_frame::OsrFramePipelineTest),
    ];
    if let Err(err) = serve_tests(tests) {
        eprintln!("slat-tear host error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tear_host::{Host, HostCtx};

    #[test]
    fn ui_state_host_passes_clean_and_catches_planted_bug() {
        let mut clean = ui_state::UiAppHost.open(&HostCtx::default()).unwrap();
        clean.apply(ui_state::UiAction::OpenSettings).unwrap();
        clean
            .apply(ui_state::UiAction::SwitchThemePreset { preset_idx: 4 })
            .unwrap();
        clean
            .apply(ui_state::UiAction::ToggleSidebarCollapsed)
            .unwrap();
        clean.apply(ui_state::UiAction::PressEscape).unwrap();
        ui_state::check_ui_invariants(&clean).expect("clean UI state passes");

        let mut buggy = ui_state::UiAppHost
            .open(&HostCtx {
                bug: Some("stale-modal-mode".to_owned()),
                ..HostCtx::default()
            })
            .unwrap();
        buggy.apply(ui_state::UiAction::OpenSettings).unwrap();
        let snap = buggy.apply(ui_state::UiAction::PressEscape).unwrap();
        let err = ui_state::check_ui_invariants(&buggy)
            .expect_err(&format!("planted bug must fail, got snap={snap:?}"));
        assert_eq!(err.name.as_deref(), Some("no-orphan-modal-mode"));
    }

    #[test]
    fn engine_ipc_host_restores_slats_and_catches_planted_bug() {
        let mut clean = engine_ipc::EngineIpcHost.open(&HostCtx::default()).unwrap();
        let mut oracle = engine_ipc::EngineOracle::default();
        for (id, url_idx) in [(1, 0), (2, 1)] {
            clean.apply(
                engine_ipc::EngineAction::CreateSlat { id, url_idx },
                oracle.live_slats.len(),
            );
            oracle.live_slats.insert(
                id,
                if url_idx == 0 {
                    "https://example.com/one".to_owned()
                } else {
                    "https://docs.rs/slat".to_owned()
                },
            );
        }
        clean.apply(
            engine_ipc::EngineAction::CrashSidecar,
            oracle.live_slats.len(),
        );
        oracle.crashes += 1;
        engine_ipc::check_engine_invariants(&clean, &oracle).expect("clean recovery passes");

        let mut buggy = engine_ipc::EngineIpcHost
            .open(&HostCtx {
                bug: Some("drop-restore-slat".to_owned()),
                ..HostCtx::default()
            })
            .unwrap();
        buggy.apply(
            engine_ipc::EngineAction::CreateSlat { id: 1, url_idx: 0 },
            0,
        );
        buggy.apply(
            engine_ipc::EngineAction::CreateSlat { id: 2, url_idx: 1 },
            1,
        );
        buggy.apply(engine_ipc::EngineAction::CrashSidecar, 2);
        let err = engine_ipc::check_engine_invariants(&buggy, &oracle)
            .expect_err("planted drop-restore-slat bug must fail");
        assert_eq!(err.name.as_deref(), Some("restored-slats-match"));
    }

    #[test]
    fn deadbolt_host_preserves_concurrent_saves_and_catches_race_bug() {
        let mut clean = deadbolt_async::DeadboltHost
            .open(&HostCtx::default())
            .unwrap();
        let unlock_reply = clean.apply(deadbolt_async::DeadboltAction::Unlock);
        assert_eq!(unlock_reply, deadbolt_async::DeadboltReply::Unlocked);
        let replies = deadbolt_async::DeadboltHost
            .round(
                &mut clean,
                vec![
                    deadbolt_async::DeadboltAction::SaveLogin { idx: 1 },
                    deadbolt_async::DeadboltAction::SaveLogin { idx: 2 },
                ],
                &HostCtx::default(),
            )
            .unwrap();
        assert_eq!(
            replies,
            vec![
                deadbolt_async::DeadboltReply::Saved {
                    username: "user-1".to_owned()
                },
                deadbolt_async::DeadboltReply::Saved {
                    username: "user-2".to_owned()
                }
            ]
        );
        let mut oracle = deadbolt_async::DeadboltOracle::default();
        oracle.expected_saved.insert("seed".to_owned());
        oracle.expected_saved.insert("user-1".to_owned());
        oracle.expected_saved.insert("user-2".to_owned());
        deadbolt_async::check_deadbolt_invariants(&clean, &oracle)
            .expect("concurrent clean saves persist");

        let mut buggy = deadbolt_async::DeadboltHost
            .open(&HostCtx {
                bug: Some("lost-save-race".to_owned()),
                ..HostCtx::default()
            })
            .unwrap();
        buggy.apply(deadbolt_async::DeadboltAction::Unlock);
        let _ = deadbolt_async::DeadboltHost
            .round(
                &mut buggy,
                vec![
                    deadbolt_async::DeadboltAction::SaveLogin { idx: 1 },
                    deadbolt_async::DeadboltAction::SaveLogin { idx: 2 },
                ],
                &HostCtx::default(),
            )
            .unwrap();
        let err = deadbolt_async::check_deadbolt_invariants(&buggy, &oracle)
            .expect_err("planted lost-save-race must drop one concurrent save");
        assert_eq!(err.name.as_deref(), Some("saved-logins-persist"));
    }

    #[test]
    fn osr_host_drops_stale_frames_and_catches_planted_bug() {
        let clean = osr_frame::OsrPipelineHost
            .open(&HostCtx::default())
            .unwrap();
        clean.apply(osr_frame::OsrAction::Resize {
            w_idx: 2,
            h_idx: 2,
            scale_idx: 1,
        });
        let reply = clean.apply(osr_frame::OsrAction::DeliverStalePreResizeFrame);
        assert!(matches!(
            reply,
            osr_frame::OsrReply::FrameDropped { was_pending: true }
        ));

        let buggy = osr_frame::OsrPipelineHost
            .open(&HostCtx {
                bug: Some("accept-stale-frame".to_owned()),
                ..HostCtx::default()
            })
            .unwrap();
        buggy.apply(osr_frame::OsrAction::Resize {
            w_idx: 2,
            h_idx: 2,
            scale_idx: 1,
        });
        let reply = buggy.apply(osr_frame::OsrAction::DeliverStalePreResizeFrame);
        assert!(matches!(
            reply,
            osr_frame::OsrReply::FrameAccepted {
                was_pending: true,
                ..
            }
        ));
    }
}
