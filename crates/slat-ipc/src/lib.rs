//! App ↔ Engine IPC protocol, Unix socket transport, and Mach IOSurface pipe.

pub mod mach_rx;
pub mod protocol;
pub mod socket;

pub use mach_rx::{
    FRAME_MSG_ID, MachPipeError, MachSurfacePipe, MachSurfaceSender, OwnedIoSurface,
};
pub use protocol::{
    ContextMenuContext, CursorKind, EditCommand, EngineMsg, HintTarget, HostMsg, KeyEventKind,
    Modifiers, MouseButton, PROTOCOL_VERSION, PasskeyAssertionPayload, PasskeyCreatedPayload,
    PasskeyReplyPayload, PointerEventKind, ScrollEdge, SlatId, decode_ndjson_line,
    encode_ndjson_line,
};
pub use socket::{
    DEFAULT_MAX_LINE_BYTES, EngineReader, EngineWriter, HostReader, HostWriter, IpcError,
    IpcListener, IpcReader, IpcWriter, connect, connect_raw, default_socket_path, split_stream,
};
