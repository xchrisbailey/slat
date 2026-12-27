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
            // during `on_accelerated_paint`. `MachSurfacePipe` pushes directly into
            // `rune::NativeSurface` and wakes Rune's compositor without needing an NDJSON ack.
            #[allow(unsafe_code)]
            let _ = unsafe {
                mach_tx.send_surface(
                    self.slat_id,
                    info.shared_texture_io_surface,
                    width,
                    height,
                    scale_x100,
                )
            };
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

/// Extracts a safe single-component filename from a CEF-suggested download name.
pub fn sanitize_download_filename(suggested: Option<&str>) -> String {
    let Some(raw) = suggested else {
        return "download".to_string();
    };
    let name = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if name.is_empty() || name == "." || name == ".." {
        "download".to_string()
    } else {
        name.to_string()
    }
}

fn split_filename_stem_ext(filename: &str) -> (&str, &str) {
    for compound in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"] {
        if filename.len() > compound.len()
            && filename
                .get(filename.len() - compound.len()..)
                .is_some_and(|s| s.eq_ignore_ascii_case(compound))
        {
            return filename.split_at(filename.len() - compound.len());
        }
    }
    let path = Path::new(filename);
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && path.extension().is_some()
        && !stem.is_empty()
    {
        return (stem, &filename[stem.len()..]);
    }
    (filename, "")
}

/// Ensures `dir` exists and returns a non-colliding `(filename, full_path)` pair.
pub fn resolve_download_destination(dir: &Path, suggested: Option<&str>) -> (String, PathBuf) {
    let _ = std::fs::create_dir_all(dir);
    let base = sanitize_download_filename(suggested);
    let candidate = dir.join(&base);
    if !candidate.exists() {
        return (base, candidate);
    }

    let (stem, ext) = split_filename_stem_ext(&base);
    for idx in 1..=9999 {
        let name = format!("{stem} ({idx}){ext}");
        let path = dir.join(&name);
        if !path.exists() {
            return (name, path);
        }
    }

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = format!("{stem} ({ts}){ext}");
    let path = dir.join(&name);
    (name, path)
}

fn normalize_total_bytes(raw: i64) -> Option<u64> {
    u64::try_from(raw).ok().filter(|&n| n > 0)
}

wrap_download_handler! {
    pub struct SlatDownloadHandler {
        pub emit: MsgSink,
        pub canceled_downloads: Arc<Mutex<HashSet<u64>>>,
        pub finished_downloads: Arc<Mutex<HashSet<u64>>>,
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
            let mut url = CefString::from(&item.url()).to_string();
            if url.is_empty() {
                url = CefString::from(&item.original_url()).to_string();
            }
            let suggested = suggested_name.map(|s| s.to_string());
            let (filename, dest) =
                resolve_download_destination(&downloads_dir(), suggested.as_deref());
            let total_bytes = normalize_total_bytes(item.total_bytes());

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
            let total_bytes = normalize_total_bytes(item.total_bytes());
            let is_complete = item.is_complete() != 0;
            let is_canceled = item.is_canceled() != 0;
            let is_interrupted = item.is_interrupted() != 0;
            if is_complete || is_canceled || is_interrupted {
                let first_terminal = self
                    .finished_downloads
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(download_id);
                if !first_terminal {
                    return;
                }
                self.canceled_downloads
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&download_id);
                let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
                let (success, error) = if is_complete {
                    (true, None)
                } else if is_canceled {
                    (false, Some("download canceled".to_string()))
                } else {
                    (
                        false,
                        Some(format!(
                            "download interrupted ({:?})",
                            item.interrupt_reason()
                        )),
                    )
                };
                (self.emit)(EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success,
                    error,
                });
            } else if item.is_in_progress() != 0 {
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

    #[test]
    fn sanitize_download_filename_rejects_traversal_and_empty() {
        assert_eq!(sanitize_download_filename(Some("Hex.dmg")), "Hex.dmg");
        assert_eq!(
            sanitize_download_filename(Some("../../etc/passwd")),
            "passwd"
        );
        assert_eq!(sanitize_download_filename(Some("/tmp/foo.dmg")), "foo.dmg");
        assert_eq!(sanitize_download_filename(Some("")), "download");
        assert_eq!(sanitize_download_filename(Some(".")), "download");
        assert_eq!(sanitize_download_filename(Some("..")), "download");
        assert_eq!(sanitize_download_filename(Some("/")), "download");
        assert_eq!(sanitize_download_filename(None), "download");
    }

    #[test]
    fn resolve_download_destination_deduplicates_collisions() {
        let dir = std::env::temp_dir().join(format!(
            "slat-render-dl-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let (name0, path0) = resolve_download_destination(&dir, Some("Hex.dmg"));
        assert_eq!(name0, "Hex.dmg");
        assert_eq!(path0, dir.join("Hex.dmg"));
        std::fs::write(&path0, b"a").unwrap();

        let (name1, path1) = resolve_download_destination(&dir, Some("Hex.dmg"));
        assert_eq!(name1, "Hex (1).dmg");
        assert_eq!(path1, dir.join("Hex (1).dmg"));
        std::fs::write(&path1, b"b").unwrap();

        let (name2, path2) = resolve_download_destination(&dir, Some("Hex.dmg"));
        assert_eq!(name2, "Hex (2).dmg");
        assert_eq!(path2, dir.join("Hex (2).dmg"));

        let (tar0, tar_path0) = resolve_download_destination(&dir, Some("archive.tar.gz"));
        assert_eq!(tar0, "archive.tar.gz");
        std::fs::write(&tar_path0, b"c").unwrap();
        let (tar1, _) = resolve_download_destination(&dir, Some("archive.tar.gz"));
        assert_eq!(tar1, "archive (1).tar.gz");

        let (readme0, readme_path0) = resolve_download_destination(&dir, Some("README"));
        assert_eq!(readme0, "README");
        std::fs::write(&readme_path0, b"d").unwrap();
        let (readme1, _) = resolve_download_destination(&dir, Some("README"));
        assert_eq!(readme1, "README (1)");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_handler_allows_downloads() {
        let handler = SlatDownloadHandler::new(
            Arc::new(|_| {}),
            Arc::new(Mutex::new(HashSet::new())),
            Arc::new(Mutex::new(HashSet::new())),
        );
        assert_eq!(handler.can_download(None, None, None), 1);
    }
}
