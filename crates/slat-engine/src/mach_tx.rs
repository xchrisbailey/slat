//! Zero-copy IOSurface frame transmitter over macOS Mach bootstrap ports.

use slat_ipc::{MachPipeError, MachSurfaceSender, SlatId};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;

/// Transmits `IOSurfaceRef` handles from CEF's `on_accelerated_paint` to `slat-app`.
pub struct MachTransmitter {
    sender: MachSurfaceSender,
    frame_counters: Mutex<HashMap<SlatId, u64>>,
}

impl MachTransmitter {
    pub fn connect(service_name: &str) -> Result<Self, MachPipeError> {
        let sender = MachSurfaceSender::connect(service_name)?;
        Ok(Self {
            sender,
            frame_counters: Mutex::new(HashMap::new()),
        })
    }

    /// Sends a live `IOSurfaceRef` zero-copy to `slat-app` for `slat_id`.
    ///
    /// # Safety
    /// `iosurface` must be null or a valid live `IOSurfaceRef` from CEF `AcceleratedPaintInfo`.
    #[allow(unsafe_code)]
    pub unsafe fn send_surface(
        &self,
        slat_id: SlatId,
        iosurface: *mut c_void,
        width: u32,
        height: u32,
        scale_x100: u32,
    ) -> Result<u64, MachPipeError> {
        let frame_id = {
            let mut map = self
                .frame_counters
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let entry = map.entry(slat_id).or_insert(0);
            *entry = entry.saturating_add(1);
            *entry
        };

        // SAFETY: Caller guarantees `iosurface` is a valid live `IOSurfaceRef` (or null, which
        // `MachSurfaceSender::send_iosurface` rejects cleanly).
        unsafe {
            self.sender
                .send_iosurface(iosurface, slat_id, frame_id, width, height, scale_x100)?;
        }
        Ok(frame_id)
    }
}
