//! Transient resize frame crop/filter logic and generation tracking for CEF accelerated OSR paints.

/// Desired viewport dimensions, HiDPI scale, and resize generation for a Slat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlatViewport {
    pub width_pt: f32,
    pub height_pt: f32,
    pub scale: f32,
    pub resize_pending: bool,
    pub resize_generation: u64,
    pub last_accepted_generation: u64,
}

impl SlatViewport {
    pub fn new(width_pt: f32, height_pt: f32, scale: f32) -> Self {
        Self {
            width_pt: sanitize_positive(width_pt, 1.0),
            height_pt: sanitize_positive(height_pt, 1.0),
            scale: sanitize_positive(scale, 1.0),
            resize_pending: false,
            resize_generation: 0,
            last_accepted_generation: 0,
        }
    }

    /// Updates target viewport geometry, incrementing `resize_generation` and marking
    /// `resize_pending` whenever the backing pixel size changes.
    pub fn apply_resize(&mut self, width_pt: f32, height_pt: f32, scale: f32) -> bool {
        let prev_px = self.expected_pixel_size();
        self.width_pt = sanitize_positive(width_pt, 1.0);
        self.height_pt = sanitize_positive(height_pt, 1.0);
        self.scale = sanitize_positive(scale, 1.0);
        if self.expected_pixel_size() != prev_px {
            self.resize_generation = self.resize_generation.saturating_add(1);
            self.resize_pending = true;
            true
        } else {
            false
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

fn within_tolerance((aw, ah): (u32, u32), (ew, eh): (u32, u32)) -> bool {
    aw.abs_diff(ew) <= 2 && ah.abs_diff(eh) <= 2
}

/// Evaluates whether an incoming `IOSurface` frame of `coded_px` and optional `content_px` should
/// be forwarded given `viewport`, dropping stale or letterboxed pre-resize frames.
pub fn evaluate_accelerated_frame_with_content(
    viewport: SlatViewport,
    coded_px: (u32, u32),
    content_px: Option<(u32, u32)>,
) -> FrameDecision {
    let (coded_w, coded_h) = coded_px;
    if coded_w == 0 || coded_h == 0 {
        return FrameDecision::DropTransientMismatch;
    }

    let exp = viewport.expected_pixel_size();
    let effective = match content_px {
        Some((cw, ch)) if cw > 0 && ch > 0 => (cw, ch),
        _ => (coded_w, coded_h),
    };

    let coded_matches = within_tolerance((coded_w, coded_h), exp);
    let content_matches = within_tolerance(effective, exp);

    if coded_matches && content_matches {
        return FrameDecision::Accept {
            width: coded_w.min(exp.0),
            height: coded_h.min(exp.1),
            clear_resize_pending: true,
        };
    }

    if viewport.resize_pending {
        return FrameDecision::DropTransientMismatch;
    }

    // Outside an active resize transition, clamp slightly oversized dimensions cleanly.
    FrameDecision::Accept {
        width: coded_w.min(exp.0.max(coded_w)),
        height: coded_h.min(exp.1.max(coded_h)),
        clear_resize_pending: false,
    }
}

/// Evaluates whether an incoming `IOSurface` frame of `actual_px` should be forwarded
/// given `viewport`, cropping minor 1–2 px HiDPI rounding excess or dropping stale pre-resize frames.
pub fn evaluate_accelerated_frame(viewport: SlatViewport, actual_px: (u32, u32)) -> FrameDecision {
    evaluate_accelerated_frame_with_content(viewport, actual_px, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_one_px_rounding_frames_are_accepted() {
        let mut vp = SlatViewport::new(600.0, 400.0, 2.0);
        assert!(vp.apply_resize(800.0, 600.0, 2.0));
        assert_eq!(vp.resize_generation, 1);
        assert!(vp.resize_pending);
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
    fn transient_and_letterboxed_mismatch_are_dropped_while_resize_pending() {
        let mut vp = SlatViewport::new(800.0, 600.0, 2.0);
        assert!(vp.apply_resize(1000.0, 700.0, 2.0));
        assert_eq!(vp.resize_generation, 1);
        assert_eq!(
            evaluate_accelerated_frame(vp, (1600, 1200)),
            FrameDecision::DropTransientMismatch
        );
        assert_eq!(
            evaluate_accelerated_frame_with_content(vp, (2000, 1400), Some((1600, 1200))),
            FrameDecision::DropTransientMismatch
        );
        assert_eq!(
            evaluate_accelerated_frame(vp, (0, 1200)),
            FrameDecision::DropTransientMismatch
        );
        // Same-size SetVisibility does not increment generation.
        assert!(!vp.apply_resize(1000.0, 700.0, 2.0));
        assert_eq!(vp.resize_generation, 1);
    }
}
