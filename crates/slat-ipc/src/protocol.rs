//! Versioned App ↔ Engine NDJSON wire protocol.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::PathBuf;

pub use slat_core::{HintTarget, Modifiers, SlatId};

/// Wire protocol version exchanged in [`EngineMsg::Ready`].
pub const PROTOCOL_VERSION: u32 = 2;

/// Scroll destination edge for [`HostMsg::ScrollTo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollEdge {
    Top,
    Bottom,
}

/// Kind of pointer event forwarded from `slat-app` to `slat-engine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerEventKind {
    Move,
    Down,
    Up,
    Leave,
}

/// Mouse button identifier for [`HostMsg::PointerEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// Kind of keyboard event forwarded to CEF OSR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyEventKind {
    RawKeyDown,
    KeyDown,
    KeyUp,
    Char,
}

/// Cursor shape reported by CEF for a Slat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    IBeam,
    Crosshair,
    Hand,
    Grab,
    Grabbing,
    NotAllowed,
    ResizeNs,
    ResizeEw,
    ResizeNwse,
    ResizeNesw,
    Wait,
    Progress,
    Custom,
}

/// Page editing action dispatched to the active frame in `slat-engine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditCommand {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

/// Hit-test and navigation metadata captured by CEF `ContextMenuHandler`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextMenuContext {
    pub slat_id: SlatId,
    pub x: f32,
    pub y: f32,
    pub link_url: Option<String>,
    pub src_url: Option<String>,
    pub has_image: bool,
    pub selection_text: Option<String>,
    pub is_editable: bool,
    pub page_url: Option<String>,
    pub frame_url: Option<String>,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// Control, navigation, input, DOM, and autofill messages sent from `slat-app` to `slat-engine`.
///
/// Uses serde's externally tagged representation (`{"pointer_event":{...}}`) to avoid the
/// intermediate `Content` buffering allocation incurred by internally tagged enums.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostMsg {
    Hello {
        mach_service: String,
        profile_dir: PathBuf,
        filter_dir: PathBuf,
        #[serde(default)]
        widevine_cdm_path: Option<PathBuf>,
    },
    CreateSlat {
        slat_id: SlatId,
        url: String,
        width_pt: f32,
        height_pt: f32,
        scale: f32,
        #[serde(default)]
        container_id: Option<String>,
    },
    CloseSlat {
        slat_id: SlatId,
    },
    Navigate {
        slat_id: SlatId,
        url: String,
    },
    GoBack {
        slat_id: SlatId,
    },
    GoForward {
        slat_id: SlatId,
    },
    Reload {
        slat_id: SlatId,
    },
    Stop {
        slat_id: SlatId,
    },
    SetVisibility {
        slat_id: SlatId,
        visible: bool,
        width_pt: f32,
        height_pt: f32,
        scale: f32,
    },
    PointerEvent {
        slat_id: SlatId,
        kind: PointerEventKind,
        x: f32,
        y: f32,
        button: Option<MouseButton>,
        click_count: u32,
        modifiers: Modifiers,
    },
    WheelEvent {
        slat_id: SlatId,
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
        modifiers: Modifiers,
    },
    KeyEvent {
        slat_id: SlatId,
        kind: KeyEventKind,
        key: String,
        text: Option<String>,
        key_code: u32,
        native_key_code: u32,
        modifiers: Modifiers,
        is_repeat: bool,
    },
    FocusSlat {
        slat_id: SlatId,
        focused: bool,
    },
    SetZoom {
        slat_id: SlatId,
        zoom_level: f64,
    },
    SetSiteShield {
        host: String,
        enabled: bool,
    },
    ReloadFilters,
    ScrollBy {
        slat_id: SlatId,
        dx: f32,
        dy: f32,
    },
    ScrollTo {
        slat_id: SlatId,
        edge: ScrollEdge,
    },
    BlurActiveInput {
        slat_id: SlatId,
    },
    ScanHints {
        slat_id: SlatId,
    },
    ActivateHint {
        slat_id: SlatId,
        target_id: u64,
        new_slat: bool,
    },
    Find {
        slat_id: SlatId,
        query: String,
        forward: bool,
        match_case: bool,
    },
    StopFind {
        slat_id: SlatId,
    },
    FillCredentials {
        slat_id: SlatId,
        frame_id: String,
        username: String,
        password: String,
        otp: Option<String>,
    },
    PasskeyReply {
        slat_id: SlatId,
        request_id: u64,
        reply: PasskeyReplyPayload,
    },
    EditAction {
        slat_id: SlatId,
        command: EditCommand,
    },
    CancelDownload {
        download_id: u64,
    },
    OpenDevTools {
        slat_id: SlatId,
        devtools_slat_id: SlatId,
        width_pt: f32,
        height_pt: f32,
        scale: f32,
        inspect_x: Option<f32>,
        inspect_y: Option<f32>,
    },
    CloseDevTools {
        slat_id: SlatId,
    },
    Shutdown,
}

/// Passkey registration response payload forwarded to the page WebAuthn shim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyCreatedPayload {
    pub credential_id: String,
    pub client_data_json: String,
    pub attestation_object: String,
    pub authenticator_data: String,
    pub public_key: String,
}

/// Passkey assertion response payload forwarded to the page WebAuthn shim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyAssertionPayload {
    pub credential_id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    pub user_handle: String,
}

/// Outcome of a WebAuthn / Passkey IPC request resolved by `slat-app` + Deadbolt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasskeyReplyPayload {
    Capabilities { ready: bool },
    Created(PasskeyCreatedPayload),
    Assertion(PasskeyAssertionPayload),
    Fallback,
    Error { name: String, message: String },
}

/// Asynchronous browser, DOM, download, and lifecycle events sent from `slat-engine` to `slat-app`.
///
/// Uses serde's externally tagged representation (`{"ready":{"version":2}}`) to avoid the
/// intermediate `Content` buffering allocation incurred by internally tagged enums.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineMsg {
    Ready {
        version: u32,
    },
    SlatMeta {
        slat_id: SlatId,
        url: String,
        title: String,
        is_loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    SlatOpenRequested {
        source_slat_id: SlatId,
        url: String,
    },
    SlatCursor {
        slat_id: SlatId,
        cursor: CursorKind,
    },
    SlatInputFocus {
        slat_id: SlatId,
        focused: bool,
    },
    SlatBlockedCount {
        slat_id: SlatId,
        total_blocked: u64,
    },
    HintsScanned {
        slat_id: SlatId,
        hints: Vec<HintTarget>,
    },
    LoginFormDetected {
        slat_id: SlatId,
        frame_id: String,
        origin: String,
        has_username: bool,
        has_password: bool,
        is_new_password: bool,
    },
    LoginSubmitted {
        slat_id: SlatId,
        origin: String,
        url: String,
        title: String,
        username: String,
        password: String,
    },
    FindResult {
        slat_id: SlatId,
        count: u32,
        active_ordinal: u32,
    },
    DownloadStarted {
        download_id: u64,
        url: String,
        filename: String,
        total_bytes: Option<u64>,
    },
    DownloadProgress {
        download_id: u64,
        received_bytes: u64,
        total_bytes: Option<u64>,
    },
    DownloadDone {
        download_id: u64,
        path: PathBuf,
        success: bool,
        error: Option<String>,
    },
    SlatCrashed {
        slat_id: SlatId,
    },
    FrameAck {
        slat_id: SlatId,
        frame_id: u64,
    },
    PasskeyCapabilitiesRequested {
        slat_id: SlatId,
        request_id: u64,
        origin: String,
    },
    PasskeyCreateRequested {
        slat_id: SlatId,
        request_id: u64,
        origin: String,
        rp_id: Option<String>,
        challenge: String,
        user_id: String,
        user_name: String,
        user_display_name: String,
        algorithms: Option<Vec<Option<i32>>>,
        exclude: Vec<String>,
        user_verification: Option<String>,
        attachment: Option<String>,
        attestation: Option<String>,
        has_unsupported_extensions: bool,
    },
    PasskeyGetRequested {
        slat_id: SlatId,
        request_id: u64,
        origin: String,
        rp_id: Option<String>,
        challenge: String,
        allow: Option<Vec<Option<String>>>,
        user_verification: Option<String>,
        mediation: Option<String>,
        has_unsupported_extensions: bool,
    },
    PasskeyCancelled {
        slat_id: SlatId,
        request_id: u64,
    },
    ContextMenuRequested(ContextMenuContext),
}

/// Serializes any protocol message into a single NDJSON line ending with `\n`.
pub fn encode_ndjson_line<T: Serialize>(msg: &T) -> Result<String, serde_json::Error> {
    let mut line = serde_json::to_string(msg)?;
    line.push('\n');
    Ok(line)
}

/// Deserializes a single NDJSON line (trailing `\n` / `\r\n` tolerated).
pub fn decode_ndjson_line<T: DeserializeOwned>(line: &str) -> Result<T, serde_json::Error> {
    serde_json::from_str(line.trim_end_matches(['\r', '\n']))
}

impl HostMsg {
    /// Encodes this host message as a `\n`-terminated NDJSON line.
    pub fn to_ndjson_line(&self) -> Result<String, serde_json::Error> {
        encode_ndjson_line(self)
    }

    /// Decodes a host message from an NDJSON line.
    pub fn from_ndjson_line(line: &str) -> Result<Self, serde_json::Error> {
        decode_ndjson_line(line)
    }
}

impl EngineMsg {
    /// Encodes this engine message as a `\n`-terminated NDJSON line.
    pub fn to_ndjson_line(&self) -> Result<String, serde_json::Error> {
        encode_ndjson_line(self)
    }

    /// Decodes an engine message from an NDJSON line.
    pub fn from_ndjson_line(line: &str) -> Result<Self, serde_json::Error> {
        decode_ndjson_line(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_modifiers() -> Modifiers {
        Modifiers {
            cmd: true,
            shift: false,
            ctrl: true,
            opt: false,
        }
    }

    #[test]
    fn host_msg_all_variants_ndjson_round_trip() {
        let s1 = SlatId(42);
        let mods = sample_modifiers();
        let cases = vec![
            HostMsg::Hello {
                mach_service: "dev.slat.frames.1234.1".into(),
                profile_dir: PathBuf::from("/tmp/slat/profile"),
                filter_dir: PathBuf::from("/tmp/slat/filters"),
                widevine_cdm_path: Some(PathBuf::from("/tmp/slat/widevine")),
            },
            HostMsg::CreateSlat {
                slat_id: s1,
                url: "https://example.com".into(),
                width_pt: 1200.0,
                height_pt: 800.0,
                scale: 2.0,
                container_id: Some("work".into()),
            },
            HostMsg::CloseSlat { slat_id: s1 },
            HostMsg::Navigate {
                slat_id: s1,
                url: "https://github.com".into(),
            },
            HostMsg::GoBack { slat_id: s1 },
            HostMsg::GoForward { slat_id: s1 },
            HostMsg::Reload { slat_id: s1 },
            HostMsg::Stop { slat_id: s1 },
            HostMsg::SetVisibility {
                slat_id: s1,
                visible: true,
                width_pt: 900.0,
                height_pt: 700.0,
                scale: 2.0,
            },
            HostMsg::PointerEvent {
                slat_id: s1,
                kind: PointerEventKind::Down,
                x: 120.5,
                y: 240.25,
                button: Some(MouseButton::Left),
                click_count: 1,
                modifiers: mods,
            },
            HostMsg::PointerEvent {
                slat_id: s1,
                kind: PointerEventKind::Leave,
                x: 0.0,
                y: 0.0,
                button: None,
                click_count: 0,
                modifiers: Modifiers::default(),
            },
            HostMsg::WheelEvent {
                slat_id: s1,
                x: 50.0,
                y: 60.0,
                delta_x: -4.5,
                delta_y: 12.0,
                modifiers: mods,
            },
            HostMsg::KeyEvent {
                slat_id: s1,
                kind: KeyEventKind::KeyDown,
                key: "k".into(),
                text: Some("k".into()),
                key_code: 75,
                native_key_code: 40,
                modifiers: mods,
                is_repeat: false,
            },
            HostMsg::FocusSlat {
                slat_id: s1,
                focused: true,
            },
            HostMsg::SetZoom {
                slat_id: s1,
                zoom_level: 1.25,
            },
            HostMsg::SetSiteShield {
                host: "example.com".into(),
                enabled: false,
            },
            HostMsg::ReloadFilters,
            HostMsg::ScrollBy {
                slat_id: s1,
                dx: 0.0,
                dy: 220.0,
            },
            HostMsg::ScrollTo {
                slat_id: s1,
                edge: ScrollEdge::Top,
            },
            HostMsg::ScrollTo {
                slat_id: s1,
                edge: ScrollEdge::Bottom,
            },
            HostMsg::BlurActiveInput { slat_id: s1 },
            HostMsg::ScanHints { slat_id: s1 },
            HostMsg::ActivateHint {
                slat_id: s1,
                target_id: 99,
                new_slat: true,
            },
            HostMsg::Find {
                slat_id: s1,
                query: "slat".into(),
                forward: true,
                match_case: false,
            },
            HostMsg::StopFind { slat_id: s1 },
            HostMsg::FillCredentials {
                slat_id: s1,
                frame_id: "frame-main".into(),
                username: "alice".into(),
                password: "correct-horse-battery-staple".into(),
                otp: Some("123456".into()),
            },
            HostMsg::PasskeyReply {
                slat_id: s1,
                request_id: 1,
                reply: PasskeyReplyPayload::Capabilities { ready: true },
            },
            HostMsg::PasskeyReply {
                slat_id: s1,
                request_id: 2,
                reply: PasskeyReplyPayload::Created(PasskeyCreatedPayload {
                    credential_id: "cred-1".into(),
                    client_data_json: "cdj".into(),
                    attestation_object: "ao".into(),
                    authenticator_data: "ad".into(),
                    public_key: "pk".into(),
                }),
            },
            HostMsg::PasskeyReply {
                slat_id: s1,
                request_id: 3,
                reply: PasskeyReplyPayload::Assertion(PasskeyAssertionPayload {
                    credential_id: "cred-1".into(),
                    client_data_json: "cdj".into(),
                    authenticator_data: "ad".into(),
                    signature: "sig".into(),
                    user_handle: "uh".into(),
                }),
            },
            HostMsg::PasskeyReply {
                slat_id: s1,
                request_id: 4,
                reply: PasskeyReplyPayload::Fallback,
            },
            HostMsg::PasskeyReply {
                slat_id: s1,
                request_id: 5,
                reply: PasskeyReplyPayload::Error {
                    name: "NotAllowedError".into(),
                    message: "cancelled".into(),
                },
            },
            HostMsg::EditAction {
                slat_id: s1,
                command: EditCommand::Copy,
            },
            HostMsg::CancelDownload { download_id: 11 },
            HostMsg::OpenDevTools {
                slat_id: s1,
                devtools_slat_id: SlatId(2),
                width_pt: 700.0,
                height_pt: 600.0,
                scale: 2.0,
                inspect_x: Some(120.0),
                inspect_y: Some(240.0),
            },
            HostMsg::CloseDevTools { slat_id: s1 },
            HostMsg::Shutdown,
        ];

        assert_eq!(cases.len(), 36);
        for msg in cases {
            let line = msg.to_ndjson_line().expect("serialize HostMsg");
            assert!(line.ends_with('\n'));
            assert_eq!(
                line.matches('\n').count(),
                1,
                "NDJSON line must not contain embedded newlines: {line}"
            );
            let decoded = HostMsg::from_ndjson_line(&line).expect("deserialize HostMsg");
            assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn engine_msg_all_variants_ndjson_round_trip() {
        let s1 = SlatId(7);
        let cases = vec![
            EngineMsg::Ready {
                version: PROTOCOL_VERSION,
            },
            EngineMsg::SlatMeta {
                slat_id: s1,
                url: "https://example.org".into(),
                title: "Example Domain".into(),
                is_loading: false,
                can_go_back: true,
                can_go_forward: false,
            },
            EngineMsg::SlatOpenRequested {
                source_slat_id: s1,
                url: "https://example.org/new".into(),
            },
            EngineMsg::SlatCursor {
                slat_id: s1,
                cursor: CursorKind::Pointer,
            },
            EngineMsg::SlatInputFocus {
                slat_id: s1,
                focused: true,
            },
            EngineMsg::SlatBlockedCount {
                slat_id: s1,
                total_blocked: 18,
            },
            EngineMsg::HintsScanned {
                slat_id: s1,
                hints: vec![HintTarget {
                    id: 1,
                    x: 10.0,
                    y: 20.0,
                    width: 80.0,
                    height: 24.0,
                    tag: "a".into(),
                }],
            },
            EngineMsg::LoginFormDetected {
                slat_id: s1,
                frame_id: "main".into(),
                origin: "https://accounts.example.org".into(),
                has_username: true,
                has_password: true,
                is_new_password: false,
            },
            EngineMsg::LoginSubmitted {
                slat_id: s1,
                origin: "https://accounts.example.org".into(),
                url: "https://accounts.example.org/login".into(),
                title: "Sign in".into(),
                username: "alice".into(),
                password: "secret".into(),
            },
            EngineMsg::FindResult {
                slat_id: s1,
                count: 5,
                active_ordinal: 2,
            },
            EngineMsg::DownloadStarted {
                download_id: 11,
                url: "https://example.org/archive.tar.gz".into(),
                filename: "archive.tar.gz".into(),
                total_bytes: Some(4096),
            },
            EngineMsg::DownloadProgress {
                download_id: 11,
                received_bytes: 2048,
                total_bytes: Some(4096),
            },
            EngineMsg::DownloadDone {
                download_id: 11,
                path: PathBuf::from("/tmp/Downloads/archive.tar.gz"),
                success: true,
                error: None,
            },
            EngineMsg::DownloadDone {
                download_id: 12,
                path: PathBuf::from("/tmp/Downloads/failed.bin"),
                success: false,
                error: Some("network reset".into()),
            },
            EngineMsg::SlatCrashed { slat_id: s1 },
            EngineMsg::FrameAck {
                slat_id: s1,
                frame_id: 101,
            },
            EngineMsg::PasskeyCapabilitiesRequested {
                slat_id: s1,
                request_id: 1,
                origin: "https://github.com".into(),
            },
            EngineMsg::PasskeyCreateRequested {
                slat_id: s1,
                request_id: 2,
                origin: "https://github.com".into(),
                rp_id: Some("github.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "octocat".into(),
                user_display_name: "The Octocat".into(),
                algorithms: Some(vec![Some(-7), Some(-257)]),
                exclude: vec!["cred-0".into()],
                user_verification: Some("preferred".into()),
                attachment: Some("platform".into()),
                attestation: Some("none".into()),
                has_unsupported_extensions: false,
            },
            EngineMsg::PasskeyGetRequested {
                slat_id: s1,
                request_id: 3,
                origin: "https://github.com".into(),
                rp_id: Some("github.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                allow: Some(vec![Some("cred-1".into())]),
                user_verification: Some("required".into()),
                mediation: Some("conditional".into()),
                has_unsupported_extensions: false,
            },
            EngineMsg::PasskeyCancelled {
                slat_id: s1,
                request_id: 3,
            },
            EngineMsg::ContextMenuRequested(ContextMenuContext {
                slat_id: s1,
                x: 140.0,
                y: 260.0,
                link_url: Some("https://example.org/docs".into()),
                src_url: None,
                has_image: false,
                selection_text: Some("example".into()),
                is_editable: false,
                page_url: Some("https://example.org".into()),
                frame_url: Some("https://example.org".into()),
                can_go_back: true,
                can_go_forward: false,
            }),
        ];

        assert_eq!(cases.len(), 21);
        for msg in cases {
            let line = msg.to_ndjson_line().expect("serialize EngineMsg");
            assert!(line.ends_with('\n'));
            assert_eq!(
                line.matches('\n').count(),
                1,
                "NDJSON line must not contain embedded newlines: {line}"
            );
            let decoded = EngineMsg::from_ndjson_line(&line).expect("deserialize EngineMsg");
            assert_eq!(decoded, msg);
        }
    }

    #[test]
    fn wire_tag_and_protocol_version() {
        assert_eq!(PROTOCOL_VERSION, 2);
        let ready = EngineMsg::Ready {
            version: PROTOCOL_VERSION,
        };
        let line = ready.to_ndjson_line().unwrap();
        assert_eq!(line, "{\"ready\":{\"version\":2}}\n");

        let reload = HostMsg::ReloadFilters;
        let line = reload.to_ndjson_line().unwrap();
        assert_eq!(line, "\"reload_filters\"\n");
    }
}
