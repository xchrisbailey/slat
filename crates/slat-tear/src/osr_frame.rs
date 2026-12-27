//! Concurrent model-based test (`concurrency: 2`) for `slat_engine::frame_crop`
//! (`SlatViewport`, `evaluate_accelerated_frame_with_content`) and `slat_ipc::MachSurfacePipe`
//! surface registry consistency.

use rune::NativeSurface;
use serde::{Deserialize, Serialize};
use slat_core::SlatId;
use slat_engine::frame_crop::{
    FrameDecision, SlatViewport, evaluate_accelerated_frame_with_content,
};
use slat_ipc::MachSurfacePipe;
use std::collections::BTreeSet;
use std::sync::Mutex;
use tear_host::{
    Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, expect_eq, parallel_round,
};

const BUG: &str = "accept-stale-frame";

const WIDTHS: [f32; 4] = [640.0, 800.0, 1200.0, 1440.0];
const HEIGHTS: [f32; 3] = [480.0, 600.0, 900.0];
const SCALES: [f32; 2] = [1.0, 2.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OsrAction {
    Resize { w_idx: u8, h_idx: u8, scale_idx: u8 },
    DeliverExactFrame,
    DeliverRoundingFrame { dx: i8, dy: i8 },
    DeliverStalePreResizeFrame,
    DeliverLetterboxedFrame,
    DeliverZeroFrame,
    RegisterSurface { slat_id: u64 },
    UnregisterSurface { slat_id: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OsrReply {
    Resized {
        changed: bool,
        generation: u64,
        expected_px: (u32, u32),
    },
    FrameAccepted {
        width: u32,
        height: u32,
        cleared_pending: bool,
        expected_px: (u32, u32),
        was_pending: bool,
    },
    FrameDropped {
        was_pending: bool,
    },
    SurfaceUpdated {
        slat_id: u64,
        registered: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsrSnapshot {
    pub expected_px: (u32, u32),
    pub resize_pending: bool,
    pub resize_generation: u64,
    pub registered_surfaces: Vec<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct OsrOracle {
    pub last_generation: u64,
    pub registered_surfaces: BTreeSet<u64>,
    pub step: usize,
    pub actions_in_step: usize,
}

struct InnerOsr {
    viewport: SlatViewport,
    prev_px: (u32, u32),
    registered: BTreeSet<u64>,
}

pub struct OsrPipelineHarness {
    inner: Mutex<InnerOsr>,
    pipe: MachSurfacePipe,
    accept_stale_bug: bool,
}

impl Drop for OsrPipelineHarness {
    fn drop(&mut self) {
        self.pipe.shutdown();
    }
}

impl OsrPipelineHarness {
    pub fn open(accept_stale_bug: bool) -> Result<Self, Failure> {
        let pipe = MachSurfacePipe::new()
            .map_err(|e| Failure::assert("open", format!("MachSurfacePipe::new: {e}")))?;
        let vp = SlatViewport::new(800.0, 600.0, 2.0);
        let initial_px = vp.expected_pixel_size();
        Ok(Self {
            inner: Mutex::new(InnerOsr {
                viewport: vp,
                prev_px: initial_px,
                registered: BTreeSet::new(),
            }),
            pipe,
            accept_stale_bug,
        })
    }

    pub fn apply(&self, action: OsrAction) -> OsrReply {
        match action {
            OsrAction::Resize {
                w_idx,
                h_idx,
                scale_idx,
            } => {
                let mut guard = self.inner.lock().unwrap();
                let before_px = guard.viewport.expected_pixel_size();
                let w = WIDTHS[(w_idx as usize) % WIDTHS.len()];
                let h = HEIGHTS[(h_idx as usize) % HEIGHTS.len()];
                let s = SCALES[(scale_idx as usize) % SCALES.len()];
                let changed = guard.viewport.apply_resize(w, h, s);
                if changed {
                    guard.prev_px = before_px;
                }
                OsrReply::Resized {
                    changed,
                    generation: guard.viewport.resize_generation,
                    expected_px: guard.viewport.expected_pixel_size(),
                }
            }
            OsrAction::DeliverExactFrame => {
                let mut guard = self.inner.lock().unwrap();
                let exp = guard.viewport.expected_pixel_size();
                let was_pending = guard.viewport.resize_pending;
                let decision = evaluate_accelerated_frame_with_content(guard.viewport, exp, None);
                apply_decision(&mut guard.viewport, decision, exp, was_pending)
            }
            OsrAction::DeliverRoundingFrame { dx, dy } => {
                let mut guard = self.inner.lock().unwrap();
                let exp = guard.viewport.expected_pixel_size();
                let was_pending = guard.viewport.resize_pending;
                let coded = (
                    exp.0.saturating_add_signed(i32::from(dx)).max(1),
                    exp.1.saturating_add_signed(i32::from(dy)).max(1),
                );
                let decision = evaluate_accelerated_frame_with_content(guard.viewport, coded, None);
                apply_decision(&mut guard.viewport, decision, exp, was_pending)
            }
            OsrAction::DeliverStalePreResizeFrame => {
                let mut guard = self.inner.lock().unwrap();
                let exp = guard.viewport.expected_pixel_size();
                let stale = if guard.prev_px != exp {
                    guard.prev_px
                } else {
                    (exp.0 + 160, exp.1 + 120)
                };
                let was_pending = guard.viewport.resize_pending;
                if self.accept_stale_bug && was_pending {
                    // Planted bug: accept stale frame and clear resize_pending anyway.
                    guard.viewport.resize_pending = false;
                    return OsrReply::FrameAccepted {
                        width: stale.0,
                        height: stale.1,
                        cleared_pending: true,
                        expected_px: exp,
                        was_pending,
                    };
                }
                let decision = evaluate_accelerated_frame_with_content(guard.viewport, stale, None);
                apply_decision(&mut guard.viewport, decision, exp, was_pending)
            }
            OsrAction::DeliverLetterboxedFrame => {
                let mut guard = self.inner.lock().unwrap();
                let exp = guard.viewport.expected_pixel_size();
                let content = (exp.0.saturating_sub(80).max(1), exp.1);
                let was_pending = guard.viewport.resize_pending;
                let decision =
                    evaluate_accelerated_frame_with_content(guard.viewport, exp, Some(content));
                apply_decision(&mut guard.viewport, decision, exp, was_pending)
            }
            OsrAction::DeliverZeroFrame => {
                let mut guard = self.inner.lock().unwrap();
                let exp = guard.viewport.expected_pixel_size();
                let was_pending = guard.viewport.resize_pending;
                let decision =
                    evaluate_accelerated_frame_with_content(guard.viewport, (0, exp.1), None);
                apply_decision(&mut guard.viewport, decision, exp, was_pending)
            }
            OsrAction::RegisterSurface { slat_id } => {
                let mut guard = self.inner.lock().unwrap();
                self.pipe
                    .register_surface(SlatId(slat_id), NativeSurface::new());
                guard.registered.insert(slat_id);
                OsrReply::SurfaceUpdated {
                    slat_id,
                    registered: true,
                }
            }
            OsrAction::UnregisterSurface { slat_id } => {
                let mut guard = self.inner.lock().unwrap();
                self.pipe.unregister_surface(SlatId(slat_id));
                guard.registered.remove(&slat_id);
                OsrReply::SurfaceUpdated {
                    slat_id,
                    registered: false,
                }
            }
        }
    }

    pub fn snapshot(&self) -> OsrSnapshot {
        let guard = self.inner.lock().unwrap();
        OsrSnapshot {
            expected_px: guard.viewport.expected_pixel_size(),
            resize_pending: guard.viewport.resize_pending,
            resize_generation: guard.viewport.resize_generation,
            registered_surfaces: guard.registered.iter().copied().collect(),
        }
    }

    pub fn pipe_matches_registry(&self) -> Result<(), Failure> {
        let guard = self.inner.lock().unwrap();
        for id in 1u64..=3 {
            let expected = guard.registered.contains(&id);
            let actual = self.pipe.has_surface(SlatId(id));
            expect_eq!("surface-registry-consistent", actual, expected);
        }
        Ok(())
    }
}

fn apply_decision(
    vp: &mut SlatViewport,
    decision: FrameDecision,
    exp: (u32, u32),
    was_pending: bool,
) -> OsrReply {
    match decision {
        FrameDecision::Accept {
            width,
            height,
            clear_resize_pending,
        } => {
            if clear_resize_pending {
                vp.resize_pending = false;
            }
            OsrReply::FrameAccepted {
                width,
                height,
                cleared_pending: clear_resize_pending,
                expected_px: exp,
                was_pending,
            }
        }
        FrameDecision::DropTransientMismatch => OsrReply::FrameDropped { was_pending },
    }
}

pub fn check_osr_invariants(app: &OsrPipelineHarness, oracle: &OsrOracle) -> Result<(), Failure> {
    let snap = app.snapshot();
    if snap.resize_generation < oracle.last_generation {
        return Err(Failure::assert(
            "generation-monotonic",
            format!(
                "resize_generation regressed: {} < {}",
                snap.resize_generation, oracle.last_generation
            ),
        ));
    }
    app.pipe_matches_registry()?;
    Ok(())
}

pub struct OsrPipelineHost;

impl Host for OsrPipelineHost {
    type App = OsrPipelineHarness;
    type Action = OsrAction;
    type Reply = OsrReply;
    type Snap = OsrSnapshot;

    fn open(&self, ctx: &HostCtx) -> Result<OsrPipelineHarness, Failure> {
        OsrPipelineHarness::open(ctx.bug.as_deref() == Some(BUG))
    }

    fn act(
        &self,
        app: &mut OsrPipelineHarness,
        action: OsrAction,
        _ctx: &HostCtx,
    ) -> Result<OsrReply, Failure> {
        Ok(app.apply(action))
    }

    fn round(
        &self,
        app: &mut OsrPipelineHarness,
        actions: Vec<OsrAction>,
        _ctx: &HostCtx,
    ) -> Result<Vec<OsrReply>, Failure> {
        parallel_round(app, actions, |a, action| Ok(a.apply(action)))
    }

    fn observe(&self, app: &OsrPipelineHarness, _ctx: &HostCtx) -> Option<OsrSnapshot> {
        Some(app.snapshot())
    }
}

pub struct OsrFramePipelineTest;

impl Test for OsrFramePipelineTest {
    type State = OsrOracle;
    type Action = OsrAction;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "osr-frame-pipeline".to_owned(),
            description: Some(
                "Concurrent SlatViewport resize/frame decisions and MachSurfacePipe registry"
                    .to_owned(),
            ),
            max_steps: Some(16),
            bug: Some(BUG.to_owned()),
            services: None,
            hosts: vec!["osr".to_owned()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("osr", OsrPipelineHost)
    }

    fn state(&self) -> OsrOracle {
        OsrOracle::default()
    }

    fn choices(&self, w: &World<'_, OsrOracle>) -> Vec<Choice<OsrAction>> {
        vec![
            Choice::exact(OsrAction::Resize {
                w_idx: (w.step % 4) as u8,
                h_idx: ((w.step + 1) % 3) as u8,
                scale_idx: (w.step % 2) as u8,
            })
            .weight(3),
            Choice::exact(OsrAction::DeliverExactFrame).weight(2),
            Choice::exact(OsrAction::DeliverRoundingFrame { dx: 2, dy: -1 }),
            Choice::exact(OsrAction::DeliverStalePreResizeFrame).weight(3),
            Choice::exact(OsrAction::DeliverLetterboxedFrame).weight(2),
            Choice::exact(OsrAction::DeliverZeroFrame),
            Choice::exact(OsrAction::RegisterSurface {
                slat_id: (w.step % 3) as u64 + 1,
            }),
            Choice::exact(OsrAction::UnregisterSurface {
                slat_id: (w.step % 3) as u64 + 1,
            }),
        ]
    }

    fn act(&self, w: &mut World<'_, OsrOracle>, action: OsrAction) -> Result<(), Failure> {
        if w.state.step != w.step {
            w.state.step = w.step;
            w.state.actions_in_step = 0;
        }
        w.state.actions_in_step += 1;
        w.send("osr", action);
        Ok(())
    }

    fn reply(
        &self,
        w: &mut World<'_, OsrOracle>,
        sent: &Sent,
        reply: serde_json::Value,
    ) -> Result<(), Failure> {
        let action: OsrAction = serde_json::from_value(sent.action.clone())
            .map_err(|e| Failure::assert("decode-action", format!("{e}")))?;
        let reply: OsrReply = serde_json::from_value(reply)
            .map_err(|e| Failure::assert("decode-reply", format!("{e}")))?;

        match (action, reply) {
            (OsrAction::Resize { .. }, OsrReply::Resized { generation, .. }) => {
                if generation < w.state.last_generation {
                    return Err(Failure::assert(
                        "generation-monotonic",
                        format!(
                            "generation regressed {generation} < {}",
                            w.state.last_generation
                        ),
                    ));
                }
                w.state.last_generation = generation;
            }
            (
                OsrAction::DeliverExactFrame | OsrAction::DeliverRoundingFrame { .. },
                OsrReply::FrameAccepted {
                    width,
                    height,
                    cleared_pending,
                    expected_px,
                    ..
                },
            ) => {
                if width > expected_px.0 || height > expected_px.1 {
                    return Err(Failure::assert(
                        "clamped-to-expected",
                        format!(
                            "accepted frame ({width}x{height}) exceeded expected ({}x{})",
                            expected_px.0, expected_px.1
                        ),
                    ));
                }
                expect_eq!("matching-clears-pending", cleared_pending, true);
            }
            (
                OsrAction::DeliverExactFrame | OsrAction::DeliverRoundingFrame { .. },
                OsrReply::FrameDropped { .. },
            ) => {
                return Err(Failure::assert(
                    "matching-frame-accepted",
                    "exact or +-2px rounding frame was unexpectedly dropped",
                ));
            }
            (
                OsrAction::DeliverStalePreResizeFrame | OsrAction::DeliverLetterboxedFrame,
                OsrReply::FrameAccepted {
                    was_pending: true, ..
                },
            ) => {
                return Err(Failure::assert(
                    "never-accept-stale-during-resize",
                    "stale or letterboxed frame was accepted while resize_pending was true",
                ));
            }
            (OsrAction::DeliverZeroFrame, OsrReply::FrameAccepted { .. }) => {
                return Err(Failure::assert(
                    "zero-frame-dropped",
                    "zero-dimension frame was accepted",
                ));
            }
            (
                OsrAction::RegisterSurface { slat_id },
                OsrReply::SurfaceUpdated {
                    registered: true, ..
                },
            ) => {
                w.state.registered_surfaces.insert(slat_id);
            }
            (
                OsrAction::UnregisterSurface { slat_id },
                OsrReply::SurfaceUpdated {
                    registered: false, ..
                },
            ) => {
                w.state.registered_surfaces.remove(&slat_id);
            }
            _ => {}
        }
        Ok(())
    }

    fn check(&self, w: &World<'_, OsrOracle>) -> Result<(), Failure> {
        check_osr_invariants(w.app::<OsrPipelineHarness>("osr"), w.state)
    }
}
