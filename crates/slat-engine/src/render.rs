//! Multi-slat OSR RenderHandler, DisplayHandler, FindHandler, and DownloadHandler.

use crate::bridge::MsgSink;
use crate::frame_crop::{FrameDecision, SlatViewport, evaluate_accelerated_frame_with_content};
use crate::mach_tx::MachTransmitter;
use cef::*;
use slat_ipc::{CursorKind, EngineMsg, SlatId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Per-slat OSR viewport & residency state shared with CEF handlers.
#[derive(Debug, Clone)]
pub struct SlatRenderEntry {
    pub viewport: SlatViewport,
    pub visible: bool,
}

/// Shared registry of Slat viewports and optional Mach transmitter.
pub struct RenderRegistry {
    pub slats: HashMap<SlatId, SlatRenderEntry>,
    pub mach_tx: Option<Arc<MachTransmitter>>,
}

impl RenderRegistry {
    pub fn new() -> Self {
        Self {
            slats: HashMap::new(),
            mach_tx: None,
        }
    }
}

impl Default for RenderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps a CEF [`CursorType`] to IPC [`CursorKind`].
pub fn map_cef_cursor(cursor: cef::CursorType) -> CursorKind {
    if cursor == cef::CursorType::HAND {
        CursorKind::Hand
    } else if cursor == cef::CursorType::IBEAM {
        CursorKind::IBeam
    } else if cursor == cef::CursorType::CROSS {
        CursorKind::Crosshair
    } else if cursor == cef::CursorType::WAIT {
        CursorKind::Wait
    } else if cursor == cef::CursorType::PROGRESS {
        CursorKind::Progress
    } else if cursor == cef::CursorType::GRAB {
        CursorKind::Grab
    } else if cursor == cef::CursorType::GRABBING {
        CursorKind::Grabbing
    } else if cursor == cef::CursorType::NOTALLOWED {
        CursorKind::NotAllowed
    } else if cursor == cef::CursorType::NORTHSOUTHRESIZE
        || cursor == cef::CursorType::NORTHRESIZE
        || cursor == cef::CursorType::SOUTHRESIZE
    {
        CursorKind::ResizeNs
    } else if cursor == cef::CursorType::EASTWESTRESIZE
        || cursor == cef::CursorType::EASTRESIZE
        || cursor == cef::CursorType::WESTRESIZE
    {
        CursorKind::ResizeEw
    } else if cursor == cef::CursorType::NORTHWESTSOUTHEASTRESIZE {
        CursorKind::ResizeNwse
    } else if cursor == cef::CursorType::NORTHEASTSOUTHWESTRESIZE {
        CursorKind::ResizeNesw
    } else if cursor == cef::CursorType::CUSTOM {
        CursorKind::Custom
    } else {
        CursorKind::Pointer
    }
}

wrap_render_handler! {
    pub struct SlatRenderHandler {
        pub slat_id: SlatId,
        pub registry: Arc<Mutex<RenderRegistry>>,
        pub emit: MsgSink,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            let Some(rect) = rect else {
                return;
            };
            let guard = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            let vp = guard
                .slats
                .get(&self.slat_id)
                .map(|s| s.viewport)
                .unwrap_or_else(|| SlatViewport::new(1024.0, 768.0, 2.0));
            rect.x = 0;
            rect.y = 0;
            rect.width = vp.width_pt.round().max(1.0) as i32;
            rect.height = vp.height_pt.round().max(1.0) as i32;
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> ::std::os::raw::c_int {
            let Some(info) = screen_info else {
                return 0;
            };
            let guard = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            let vp = guard
                .slats
                .get(&self.slat_id)
                .map(|s| s.viewport)
                .unwrap_or_else(|| SlatViewport::new(1024.0, 768.0, 2.0));
            info.device_scale_factor = vp.scale;
            let w = vp.width_pt.round().max(1.0) as i32;
            let h = vp.height_pt.round().max(1.0) as i32;
            info.rect = Rect {
                x: 0,
                y: 0,
                width: w,
                height: h,
            };
            info.available_rect = info.rect.clone();
            1
        }

        fn on_accelerated_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            info: Option<&AcceleratedPaintInfo>,
        ) {
            if type_ != PaintElementType::VIEW {
                return;
            }
            let Some(info) = info else {
                return;
            };
            if info.shared_texture_io_surface.is_null() {
                return;
            }

            let (decision, scale_x100, mach_tx) = {
                let mut guard = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                let Some(entry) = guard.slats.get_mut(&self.slat_id) else {
                    return;
                };
                if !entry.visible {
                    return;
                }
                let coded_w = info.extra.coded_size.width.max(0) as u32;
                let coded_h = info.extra.coded_size.height.max(0) as u32;
                let coded_px = if coded_w > 0 && coded_h > 0 {
                    (coded_w, coded_h)
                } else {
                    entry.viewport.expected_pixel_size()
                };
                let cw = info.extra.content_rect.width.max(0) as u32;
                let ch = info.extra.content_rect.height.max(0) as u32;
                let content_px = if cw > 0 && ch > 0 {
                    Some((cw, ch))
                } else {
                    None
                };
                let decision = evaluate_accelerated_frame_with_content(
                    entry.viewport,
                    coded_px,
                    content_px,
                );
                if let FrameDecision::Accept {
                    clear_resize_pending: true,
                    ..
                } = decision
                {
                    entry.viewport.resize_pending = false;
                    entry.viewport.last_accepted_generation = entry.viewport.resize_generation;
                }
                (decision, entry.viewport.scale_x100(), guard.mach_tx.clone())
            };

            let FrameDecision::Accept { width, height, .. } = decision else {
                return;
            };
            let Some(mach_tx) = mach_tx else {
                return;
            };

            // SAFETY: `info.shared_texture_io_surface` is non-null and provided live by CEF
            // during `on_accelerated_paint`.
            #[allow(unsafe_code)]
            let sent = unsafe {
                mach_tx.send_surface(
                    self.slat_id,
                    info.shared_texture_io_surface,
                    width,
                    height,
                    scale_x100,
                )
            };
            if let Ok(frame_id) = sent {
                (self.emit)(EngineMsg::FrameAck {
                    slat_id: self.slat_id,
                    frame_id,
                });
            }
        }
    }
}

wrap_display_handler! {
    pub struct SlatDisplayHandler {
        pub slat_id: SlatId,
        pub emit: MsgSink,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if frame.as_ref().is_some_and(|f| f.is_main() == 0) {
                return;
            }
            let url = url.map(|u| u.to_string()).unwrap_or_default();
            let (is_loading, can_go_back, can_go_forward) = browser
                .map(|b| {
                    (
                        b.is_loading() != 0,
                        b.can_go_back() != 0,
                        b.can_go_forward() != 0,
                    )
                })
                .unwrap_or((false, false, false));
            (self.emit)(EngineMsg::SlatMeta {
                slat_id: self.slat_id,
                url,
                title: String::new(),
                is_loading,
                can_go_back,
                can_go_forward,
            });
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(|t| t.to_string()).unwrap_or_default();
            let (url, is_loading, can_go_back, can_go_forward) = browser
                .map(|b| {
                    let url = b
                        .main_frame()
                        .map(|f| CefString::from(&f.url()).to_string())
                        .unwrap_or_default();
                    (
                        url,
                        b.is_loading() != 0,
                        b.can_go_back() != 0,
                        b.can_go_forward() != 0,
                    )
                })
                .unwrap_or_default();
            (self.emit)(EngineMsg::SlatMeta {
                slat_id: self.slat_id,
                url,
                title,
                is_loading,
                can_go_back,
                can_go_forward,
            });
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: *mut u8,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            (self.emit)(EngineMsg::SlatCursor {
                slat_id: self.slat_id,
                cursor: map_cef_cursor(type_),
            });
            0
        }
    }
}

wrap_find_handler! {
    pub struct SlatFindHandler {
        pub slat_id: SlatId,
        pub emit: MsgSink,
    }

    impl FindHandler {
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            _identifier: ::std::os::raw::c_int,
            count: ::std::os::raw::c_int,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: ::std::os::raw::c_int,
            _final_update: ::std::os::raw::c_int,
        ) {
            (self.emit)(EngineMsg::FindResult {
                slat_id: self.slat_id,
                count: count.max(0) as u32,
                active_ordinal: active_match_ordinal.max(0) as u32,
            });
        }
    }
}

fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

/// Resolves a safe, collision-free destination filename and path inside `dir`.
pub fn resolve_download_destination(dir: &Path, suggested_name: Option<&str>) -> (String, PathBuf) {
    let base = suggested_name
        .map(str::trim)
        .and_then(|raw| Path::new(raw).file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .unwrap_or("download")
        .to_string();

    let direct = dir.join(&base);
    if !direct.exists() {
        return (base, direct);
    }

    let (stem, ext) = match base.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < base.len() => (&base[..idx], Some(&base[idx + 1..])),
        _ => (base.as_str(), None),
    };

    let mut n = 1u64;
    loop {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        let path = dir.join(&candidate);
        if !path.exists() {
            return (candidate, path);
        }
        n = n.saturating_add(1);
    }
}

wrap_download_handler! {
    pub struct SlatDownloadHandler {
        pub emit: MsgSink,
        pub canceled_downloads: Arc<Mutex<HashSet<u64>>>,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(item) = download_item else {
                return 0;
            };
            if item.is_valid() == 0 {
                return 0;
            }
            let download_id = u64::from(item.id());
            let original_url = CefString::from(&item.original_url()).to_string();
            let url = if !original_url.is_empty() {
                original_url
            } else {
                CefString::from(&item.url()).to_string()
            };
            let total_bytes = u64::try_from(item.total_bytes()).ok().filter(|&n| n > 0);

            let dir = downloads_dir();
            let _ = std::fs::create_dir_all(&dir);
            let suggested = suggested_name.map(|s| s.to_string());
            let (filename, dest) = resolve_download_destination(&dir, suggested.as_deref());
            (self.emit)(EngineMsg::DownloadStarted {
                download_id,
                url,
                filename,
                total_bytes,
            });
            if let Some(cb) = callback {
                let path_str = CefString::from(dest.to_string_lossy().as_ref());
                cb.cont(Some(&path_str), 0);
            }
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else {
                return;
            };
            if item.is_valid() == 0 {
                return;
            }
            let download_id = u64::from(item.id());
            if self
                .canceled_downloads
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&download_id)
                && let Some(cb) = callback
            {
                cb.cancel();
                return;
            }
            let received_bytes = item.received_bytes().max(0) as u64;
            let total_bytes = u64::try_from(item.total_bytes()).ok().filter(|&n| n > 0);
            if item.is_complete() != 0 {
                let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
                (self.emit)(EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success: true,
                    error: None,
                });
            } else if item.is_canceled() != 0 {
                let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
                (self.emit)(EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success: false,
                    error: Some("download canceled".to_string()),
                });
            } else if item.is_interrupted() != 0 {
                let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
                let reason = item.interrupt_reason();
                (self.emit)(EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success: false,
                    error: Some(format!("download interrupted ({reason:?})")),
                });
            } else {
                (self.emit)(EngineMsg::DownloadProgress {
                    download_id,
                    received_bytes,
                    total_bytes,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("slat-render-dl-test-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolve_download_destination_normal_and_fallbacks() {
        let dir = temp_dir();

        let (name, path) = resolve_download_destination(&dir, Some("Slat-0.1.1-arm64.dmg"));
        assert_eq!(name, "Slat-0.1.1-arm64.dmg");
        assert_eq!(path, dir.join("Slat-0.1.1-arm64.dmg"));

        for bad in [None, Some(""), Some("   "), Some("."), Some("..")] {
            let (name, path) = resolve_download_destination(&dir, bad);
            assert_eq!(name, "download", "input={bad:?}");
            assert_eq!(path, dir.join("download"), "input={bad:?}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_download_destination_strips_path_traversal() {
        let dir = temp_dir();

        let (name, path) = resolve_download_destination(&dir, Some("../../etc/passwd"));
        assert_eq!(name, "passwd");
        assert_eq!(path, dir.join("passwd"));

        let (name, path) = resolve_download_destination(&dir, Some("foo/bar.dmg"));
        assert_eq!(name, "bar.dmg");
        assert_eq!(path, dir.join("bar.dmg"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_download_destination_deduplicates_collisions() {
        let dir = temp_dir();

        std::fs::write(dir.join("file.dmg"), b"a").unwrap();
        let (name1, path1) = resolve_download_destination(&dir, Some("file.dmg"));
        assert_eq!(name1, "file (1).dmg");
        assert_eq!(path1, dir.join("file (1).dmg"));

        std::fs::write(&path1, b"b").unwrap();
        let (name2, path2) = resolve_download_destination(&dir, Some("file.dmg"));
        assert_eq!(name2, "file (2).dmg");
        assert_eq!(path2, dir.join("file (2).dmg"));

        std::fs::write(dir.join("README"), b"r").unwrap();
        let (name_no_ext, path_no_ext) = resolve_download_destination(&dir, Some("README"));
        assert_eq!(name_no_ext, "README (1)");
        assert_eq!(path_no_ext, dir.join("README (1)"));

        std::fs::write(dir.join(".env"), b"e").unwrap();
        let (name_dot, path_dot) = resolve_download_destination(&dir, Some(".env"));
        assert_eq!(name_dot, ".env (1)");
        assert_eq!(path_dot, dir.join(".env (1)"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
