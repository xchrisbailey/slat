//! Async `AF_UNIX` NDJSON transport with bounded line framing and clean EOF handling.

use crate::protocol::{EngineMsg, HostMsg, decode_ndjson_line};
use serde::{Serialize, de::DeserializeOwned};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};

/// Default per-line frame cap (4 MiB) to bound memory on malformed or runaway streams.
pub const DEFAULT_MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum buffer capacity retained across sends by [`IpcWriter`].
const MAX_RETAINED_WRITE_BUF_BYTES: usize = 64 * 1024;

/// Errors produced by `AF_UNIX` NDJSON framing or transport operations.
#[derive(Debug, Error)]
pub enum IpcError {
    #[error("IPC I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("IPC JSON codec error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("NDJSON frame size {len} bytes exceeds maximum {max} bytes")]
    LineTooLarge { len: usize, max: usize },
    #[error("truncated NDJSON frame before EOF")]
    TruncatedFrame,
}

/// Returns `$HOME/Library/Caches/slat/engine-<pid>.sock` when `$HOME` is set and non-empty.
pub fn default_socket_path(pid: u32) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(home)
            .join("Library/Caches/slat")
            .join(format!("engine-{pid}.sock")),
    )
}

/// Bound `AF_UNIX` listener that removes stale sockets on bind and cleans up on drop.
#[derive(Debug)]
pub struct IpcListener {
    listener: UnixListener,
    path: PathBuf,
}

impl IpcListener {
    /// Binds a Unix domain socket at `path`, creating parent directories and unlinking any stale file.
    pub fn bind(path: impl AsRef<Path>) -> Result<Self, IpcError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(IpcError::Io(err)),
        }
        let listener = UnixListener::bind(&path)?;
        Ok(Self { listener, path })
    }

    /// Returns the filesystem path of the bound socket.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Accepts a raw `UnixStream` connection.
    pub async fn accept_raw(&self) -> Result<UnixStream, IpcError> {
        let (stream, _addr) = self.listener.accept().await?;
        Ok(stream)
    }

    /// Accepts a connection and splits it into typed NDJSON reader and writer halves.
    pub async fn accept<In, Out>(&self) -> Result<(IpcReader<In>, IpcWriter<Out>), IpcError> {
        let stream = self.accept_raw().await?;
        Ok(split_stream(stream))
    }
}

impl Drop for IpcListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Connects to an `AF_UNIX` socket and returns the raw `UnixStream`.
pub async fn connect_raw(path: impl AsRef<Path>) -> Result<UnixStream, IpcError> {
    Ok(UnixStream::connect(path.as_ref()).await?)
}

/// Connects to an `AF_UNIX` socket and splits it into typed NDJSON reader and writer halves.
pub async fn connect<In, Out>(
    path: impl AsRef<Path>,
) -> Result<(IpcReader<In>, IpcWriter<Out>), IpcError> {
    let stream = connect_raw(path).await?;
    Ok(split_stream(stream))
}

/// Splits an accepted or connected `UnixStream` into independent NDJSON reader and writer halves.
pub fn split_stream<In, Out>(stream: UnixStream) -> (IpcReader<In>, IpcWriter<Out>) {
    let (read_half, write_half) = stream.into_split();
    (
        IpcReader::new(BufReader::new(read_half)),
        IpcWriter::new(write_half),
    )
}

/// Async NDJSON reader enforcing a maximum line length and returning `Ok(None)` on clean EOF.
#[derive(Debug)]
pub struct IpcReader<T, R = BufReader<OwnedReadHalf>> {
    reader: R,
    buf: Vec<u8>,
    max_line_bytes: usize,
    _marker: PhantomData<fn() -> T>,
}

impl<T, R> IpcReader<T, R> {
    /// Creates a new NDJSON reader with [`DEFAULT_MAX_LINE_BYTES`].
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            buf: Vec::with_capacity(1024),
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            _marker: PhantomData,
        }
    }

    /// Overrides the maximum allowed line size in bytes (including trailing newline).
    pub fn with_max_line_bytes(mut self, max_line_bytes: usize) -> Self {
        self.max_line_bytes = max_line_bytes;
        self
    }

    /// Returns the configured maximum line size in bytes.
    pub fn max_line_bytes(&self) -> usize {
        self.max_line_bytes
    }
}

impl<T, R> IpcReader<T, R>
where
    R: AsyncBufRead + Unpin,
    T: DeserializeOwned,
{
    /// Reads and deserializes the next NDJSON message, returning `Ok(None)` on clean EOF.
    pub async fn recv(&mut self) -> Result<Option<T>, IpcError> {
        self.buf.clear();
        loop {
            let available = self.reader.fill_buf().await?;
            if available.is_empty() {
                if self.buf.is_empty() {
                    return Ok(None);
                }
                return Err(IpcError::TruncatedFrame);
            }

            if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
                let consumed = newline_pos + 1;
                let total_len = self.buf.len() + consumed;
                if total_len > self.max_line_bytes {
                    self.buf.clear();
                    self.reader.consume(consumed);
                    return Err(IpcError::LineTooLarge {
                        len: total_len,
                        max: self.max_line_bytes,
                    });
                }

                if self.buf.is_empty() {
                    let raw_line = &available[..newline_pos];
                    if raw_line.iter().all(u8::is_ascii_whitespace) {
                        self.reader.consume(consumed);
                        continue;
                    }
                    let line = std::str::from_utf8(raw_line)
                        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err));
                    let decoded = match line {
                        Ok(s) => decode_ndjson_line(s).map_err(IpcError::from),
                        Err(io_err) => Err(IpcError::Io(io_err)),
                    };
                    self.reader.consume(consumed);
                    return Ok(Some(decoded?));
                }

                self.buf.extend_from_slice(&available[..newline_pos]);
                self.reader.consume(consumed);

                if self.buf.iter().all(u8::is_ascii_whitespace) {
                    self.buf.clear();
                    continue;
                }

                let line = std::str::from_utf8(&self.buf)
                    .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
                let msg = decode_ndjson_line(line)?;
                self.buf.clear();
                return Ok(Some(msg));
            }

            let chunk_len = available.len();
            let total_len = self.buf.len() + chunk_len;
            if total_len > self.max_line_bytes {
                self.buf.clear();
                self.reader.consume(chunk_len);
                return Err(IpcError::LineTooLarge {
                    len: total_len,
                    max: self.max_line_bytes,
                });
            }

            self.buf.extend_from_slice(available);
            self.reader.consume(chunk_len);
        }
    }
}

/// Async NDJSON writer enforcing a maximum line length and flushing per message.
#[derive(Debug)]
pub struct IpcWriter<T, W = OwnedWriteHalf> {
    writer: W,
    buf: Vec<u8>,
    max_line_bytes: usize,
    _marker: PhantomData<fn(&T)>,
}

impl<T, W> IpcWriter<T, W> {
    /// Creates a new NDJSON writer with [`DEFAULT_MAX_LINE_BYTES`].
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            buf: Vec::with_capacity(512),
            max_line_bytes: DEFAULT_MAX_LINE_BYTES,
            _marker: PhantomData,
        }
    }

    /// Overrides the maximum allowed encoded line size in bytes (including trailing newline).
    pub fn with_max_line_bytes(mut self, max_line_bytes: usize) -> Self {
        self.max_line_bytes = max_line_bytes;
        self
    }

    /// Returns the configured maximum line size in bytes.
    pub fn max_line_bytes(&self) -> usize {
        self.max_line_bytes
    }
}

impl<T, W> IpcWriter<T, W>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    /// Serializes `msg` as a `\n`-terminated JSON line and flushes it to the socket.
    pub async fn send(&mut self, msg: &T) -> Result<(), IpcError> {
        self.buf.clear();
        serde_json::to_writer(&mut self.buf, msg)?;
        self.buf.push(b'\n');
        let len = self.buf.len();
        if len > self.max_line_bytes {
            self.buf.clear();
            if self.buf.capacity() > MAX_RETAINED_WRITE_BUF_BYTES {
                self.buf.shrink_to(MAX_RETAINED_WRITE_BUF_BYTES);
            }
            return Err(IpcError::LineTooLarge {
                len,
                max: self.max_line_bytes,
            });
        }
        let res = self.writer.write_all(&self.buf).await;
        if self.buf.capacity() > MAX_RETAINED_WRITE_BUF_BYTES {
            self.buf.clear();
            self.buf.shrink_to(MAX_RETAINED_WRITE_BUF_BYTES);
        }
        res?;
        self.writer.flush().await?;
        Ok(())
    }

    /// Gracefully shuts down the write half of the stream.
    pub async fn shutdown(&mut self) -> Result<(), IpcError> {
        self.writer.shutdown().await?;
        Ok(())
    }
}

/// Reader receiving [`HostMsg`] frames (used by `slat-engine`).
pub type HostReader = IpcReader<HostMsg>;
/// Writer sending [`HostMsg`] frames (used by `slat-app`).
pub type HostWriter = IpcWriter<HostMsg>;
/// Reader receiving [`EngineMsg`] frames (used by `slat-app`).
pub type EngineReader = IpcReader<EngineMsg>;
/// Writer sending [`EngineMsg`] frames (used by `slat-engine`).
pub type EngineWriter = IpcWriter<EngineMsg>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CursorKind, PROTOCOL_VERSION, SlatId};
    use tempfile::tempdir;

    #[test]
    fn default_socket_path_uses_pid_and_caches_dir() {
        let Some(path) = default_socket_path(4242) else {
            // Skip only if HOME is unset in a stripped environment.
            return;
        };
        assert!(path.ends_with("Library/Caches/slat/engine-4242.sock"));
    }

    #[tokio::test]
    async fn bidirectional_unix_ndjson_and_clean_eof() {
        let dir = tempdir().expect("tempdir");
        let sock_path = dir.path().join("nested/engine.sock");
        let listener = IpcListener::bind(&sock_path).expect("bind unix listener");

        let client_path = sock_path.clone();
        let engine_task = tokio::spawn(async move {
            let (mut host_rx, mut engine_tx): (HostReader, EngineWriter) =
                connect(&client_path).await.expect("connect to listener");

            let hello = host_rx.recv().await.expect("recv hello");
            assert_eq!(
                hello,
                Some(HostMsg::Hello {
                    mach_service: "dev.slat.frames.999.1".into(),
                    profile_dir: PathBuf::from("/tmp/p"),
                    filter_dir: PathBuf::from("/tmp/f"),
                    widevine_cdm_path: None,
                })
            );

            engine_tx
                .send(&EngineMsg::Ready {
                    version: PROTOCOL_VERSION,
                })
                .await
                .expect("send ready");

            let nav = host_rx.recv().await.expect("recv navigate");
            assert_eq!(
                nav,
                Some(HostMsg::Navigate {
                    slat_id: SlatId(1),
                    url: "https://example.com".into(),
                })
            );

            engine_tx
                .send(&EngineMsg::SlatCursor {
                    slat_id: SlatId(1),
                    cursor: CursorKind::Pointer,
                })
                .await
                .expect("send cursor");

            let shutdown = host_rx.recv().await.expect("recv shutdown");
            assert_eq!(shutdown, Some(HostMsg::Shutdown));

            // Peer closed write half -> clean EOF.
            assert_eq!(host_rx.recv().await.expect("clean eof"), None);
            engine_tx.shutdown().await.expect("engine shutdown");
        });

        let (mut engine_rx, mut host_tx): (EngineReader, HostWriter) =
            listener.accept().await.expect("accept client");

        host_tx
            .send(&HostMsg::Hello {
                mach_service: "dev.slat.frames.999.1".into(),
                profile_dir: PathBuf::from("/tmp/p"),
                filter_dir: PathBuf::from("/tmp/f"),
                widevine_cdm_path: None,
            })
            .await
            .expect("send hello");

        let ready = engine_rx.recv().await.expect("recv ready");
        assert_eq!(
            ready,
            Some(EngineMsg::Ready {
                version: PROTOCOL_VERSION,
            })
        );

        host_tx
            .send(&HostMsg::Navigate {
                slat_id: SlatId(1),
                url: "https://example.com".into(),
            })
            .await
            .expect("send navigate");

        let cursor = engine_rx.recv().await.expect("recv cursor");
        assert_eq!(
            cursor,
            Some(EngineMsg::SlatCursor {
                slat_id: SlatId(1),
                cursor: CursorKind::Pointer,
            })
        );

        host_tx
            .send(&HostMsg::Shutdown)
            .await
            .expect("send shutdown");
        host_tx.shutdown().await.expect("host shutdown");

        // Engine closes its write half -> clean EOF on app side.
        assert_eq!(engine_rx.recv().await.expect("app clean eof"), None);

        engine_task.await.expect("engine task finished");
        drop(listener);
        assert!(!sock_path.exists());
    }

    #[tokio::test]
    async fn enforces_max_line_cap_on_reader_and_writer() {
        let dir = tempdir().expect("tempdir");
        let sock_path = dir.path().join("cap.sock");
        let listener = IpcListener::bind(&sock_path).expect("bind");

        let client_path = sock_path.clone();
        let peer = tokio::spawn(async move {
            let (mut rx, mut tx): (HostReader, EngineWriter) =
                connect(&client_path).await.expect("connect");
            rx = rx.with_max_line_bytes(32);

            let err = rx
                .recv()
                .await
                .expect_err("oversized incoming line must fail");
            assert!(matches!(err, IpcError::LineTooLarge { .. }));

            tx = tx.with_max_line_bytes(16);
            let write_err = tx
                .send(&EngineMsg::Ready {
                    version: PROTOCOL_VERSION,
                })
                .await
                .expect_err("oversized outgoing line must fail");
            assert!(matches!(write_err, IpcError::LineTooLarge { .. }));
        });

        let (_rx, mut host_tx): (EngineReader, HostWriter) =
            listener.accept().await.expect("accept");
        host_tx
            .send(&HostMsg::Navigate {
                slat_id: SlatId(99),
                url: "https://example.com/very/long/path/exceeding/32/bytes".into(),
            })
            .await
            .expect("send oversized line");

        peer.await.expect("peer task");
    }

    #[tokio::test]
    async fn truncated_frame_at_eof_returns_error() {
        let dir = tempdir().expect("tempdir");
        let sock_path = dir.path().join("trunc.sock");
        let listener = IpcListener::bind(&sock_path).expect("bind");

        let client_path = sock_path.clone();
        let writer = tokio::spawn(async move {
            let mut stream = connect_raw(&client_path).await.expect("connect");
            stream
                .write_all(br#"{"ready":{"version""#)
                .await
                .expect("write partial");
            stream.shutdown().await.expect("shutdown");
        });

        let (mut rx, _tx): (EngineReader, HostWriter) = listener.accept().await.expect("accept");
        let err = rx.recv().await.expect_err("truncated frame must error");
        assert!(matches!(err, IpcError::TruncatedFrame));
        writer.await.expect("writer task");
    }
}
