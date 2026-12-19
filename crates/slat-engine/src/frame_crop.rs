//! Transient resize frame crop/filter logic for CEF accelerated OSR paints.

/// Desired viewport dimensions and HiDPI scale for a Slat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlatViewport {
    pub width_pt: f32,
    pub height_pt: f32,
    pub scale: f32,
    pub resize_pending: bool,
}

impl SlatViewport {
    pub fn new(width_pt: f32, height_pt: f32, scale: f32) -> Self {
        Self {
            width_pt: sanitize_positive(width_pt, 1.0),
            height_pt: sanitize_positive(height_pt, 1.0),
            scale: sanitize_positive(scale, 1.0),
            resize_pending: false,
        }
    }

    /// Expected backing pixel dimensions `(width_px, height_px)` rounded to integers.
    pub fn expected_pixel_size(self) -> (u32, u32) {
        let w = (self.width_pt * self.scale).round().max(1.0) as u32;
        let h = (self.height_pt * self.scale).round().max(1.0) as u32;
        (w, h)
    }

    /// Scale encoded as `scale * 100` for Mach IPC metadata.
    pub fn scale_x100(self) -> u32 {
        (self.scale * 100.0).round().max(1.0) as u32
    }
}

/// Decision for an incoming accelerated `IOSurface` frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameDecision {
    /// Frame dimensions match (or are clamped cleanly); forward to `MachSurfaceSender`.
    Accept {
        width: u32,
        height: u32,
        clear_resize_pending: bool,
    },
    /// Transient size mismatch during an active resize; skip forwarding so UI does not stretch.
    DropTransientMismatch,
}

fn sanitize_positive(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

/// Evaluates whether an incoming `IOSurface` frame of `actual_px` should be forwarded
/// given `viewport`, cropping minor 1–2 px HiDPI rounding excess or dropping stale pre-resize frames.
pub fn evaluate_accelerated_frame(viewport: SlatViewport, actual_px: (u32, u32)) -> FrameDecision {
    let (actual_w, actual_h) = actual_px;
    if actual_w == 0 || actual_h == 0 {
        return FrameDecision::DropTransientMismatch;
    }

    let (exp_w, exp_h) = viewport.expected_pixel_size();
    let dw = actual_w.abs_diff(exp_w);
    let dh = actual_h.abs_diff(exp_h);

    if dw <= 2 && dh <= 2 {
        return FrameDecision::Accept {
            width: actual_w.min(exp_w),
            height: actual_h.min(exp_h),
            clear_resize_pending: true,
        };
    }

    if viewport.resize_pending {
        return FrameDecision::DropTransientMismatch;
    }

    // Outside an active resize transition, clamp to the smaller extent if slightly oversized,
    // or accept exact actual dimensions when CEF resized autonomously.
    FrameDecision::Accept {
        width: actual_w.min(exp_w.max(actual_w)),
        height: actual_h.min(exp_h.max(actual_h)),
        clear_resize_pending: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_one_px_rounding_frames_are_accepted() {
        let vp = SlatViewport {
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            resize_pending: true,
        };
        assert_eq!(vp.expected_pixel_size(), (1600, 1200));
        assert_eq!(
            evaluate_accelerated_frame(vp, (1600, 1200)),
            FrameDecision::Accept {
                width: 1600,
                height: 1200,
                clear_resize_pending: true,
            }
        );
        assert_eq!(
            evaluate_accelerated_frame(vp, (1602, 1200)),
            FrameDecision::Accept {
                width: 1600,
                height: 1200,
                clear_resize_pending: true,
            }
        );
    }

    #[test]
    fn transient_mismatch_is_dropped_while_resize_pending() {
        let vp = SlatViewport {
            width_pt: 1000.0,
            height_pt: 700.0,
            scale: 2.0,
            resize_pending: true,
        };
        assert_eq!(
            evaluate_accelerated_frame(vp, (1600, 1200)),
            FrameDecision::DropTransientMismatch
        );
        assert_eq!(
            evaluate_accelerated_frame(vp, (0, 1200)),
            FrameDecision::DropTransientMismatch
        );
    }
}
