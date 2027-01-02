//! Re-entry hysteresis gate for [`super::DragItem::resume_in_app`].

/// Hysteresis inset (logical window points) inside a visible Rune window's content viewport before
/// a handed-off OS drag cancels and resumes the suspended in-app payload drag.
#[doc(hidden)]
pub const RESUME_INSET_PT: f32 = 8.0;

/// UI-thread predicate polled by a platform drag source while the primary button stays held;
/// returning `true` cancels the OS drag excursion with [`super::DragOutcome::Resumed`].
#[doc(hidden)]
pub type ShouldResume = Box<dyn Fn() -> bool>;

/// Whether a host window on this platform can cancel a handed-off OS drag loop mid-press and
/// return pointer control to a suspended in-app payload drag without private OS APIs.
///
/// - Windows: `true` (`IDropSource::QueryContinueDrag` returns `DRAGDROP_S_CANCEL`, then the
///   source window re-captures the pointer).
/// - Linux X11 (`feature = "x11"`, `!wayland`): `true` (the XDND v5 worker sends `XdndLeave` and
///   ungrabs the pointer/keyboard mid-press).
/// - Linux Wayland (`wayland`): `false` for explicit OS handoff (`wl_data_source.destroy` cannot
///   return an implicit pointer grab mid-press); dual `on_drag_payload` + `drag_out` drags already
///   share one `wl_data_source` across leave and re-enter.
/// - macOS, iOS, Android: `false` (`NSDraggingSession` and `UIDragInteraction` expose no public
///   API to cancel and return live pointer control while the button stays held).
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub const fn supports_resume_in_app(wayland: bool) -> bool {
    cfg!(target_os = "windows")
        || (cfg!(all(
            unix,
            not(target_os = "macos"),
            not(target_os = "ios"),
            not(target_os = "android"),
            feature = "x11",
        )) && !wayland)
}

/// Physical-pixel content viewport of one visible Rune window eligible for
/// [`super::DragItem::resume_in_app`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct ResumeWindowRect {
    /// Native OS window identifier (`HWND` on Windows, XID on X11).
    pub native_id: u64,
    /// Content viewport `[x, y, width, height]` in desktop physical pixels.
    pub rect_px: [i32; 4],
    /// Window scale factor (physical pixels per logical window point).
    pub scale: f32,
}

impl ResumeWindowRect {
    /// Whether desktop pixel `(sx, sy)` lies inside this window's content viewport.
    #[inline]
    #[doc(hidden)]
    pub fn contains_px(&self, sx: i32, sy: i32) -> bool {
        let [x, y, w, h] = self.rect_px.map(i64::from);
        if w <= 0 || h <= 0 {
            return false;
        }
        let (sx, sy) = (i64::from(sx), i64::from(sy));
        sx >= x && sx < x + w && sy >= y && sy < y + h
    }

    /// Whether desktop pixel `(sx, sy)` lies inside this window's content viewport inset by
    /// `inset_pt` logical points on every edge (clamped for very small windows so the interior
    /// stays reachable).
    #[doc(hidden)]
    pub fn contains_inset_px(&self, sx: i32, sy: i32, inset_pt: f32) -> bool {
        let [x, y, w, h] = self.rect_px.map(i64::from);
        if w <= 0 || h <= 0 {
            return false;
        }
        let scale = if self.scale.is_finite() && self.scale > 0.0 { self.scale } else { 1.0 };
        let inset = if inset_pt.is_finite() && inset_pt > 0.0 {
            (f64::from(inset_pt) * f64::from(scale)).round() as i64
        } else {
            0
        };
        let ix = inset.min((w - 1) / 2);
        let iy = inset.min((h - 1) / 2);
        let (sx, sy) = (i64::from(sx), i64::from(sy));
        sx >= x + ix && sx < x + w - ix && sy >= y + iy && sy < y + h - iy
    }
}

/// Stateful hysteresis check deciding when an active OS drag excursion should cancel and resume
/// its suspended in-app payload drag.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct ResumeGate {
    windows: Vec<ResumeWindowRect>,
    saw_outside: bool,
}

impl ResumeGate {
    /// Creates a gate over `windows`. Pass `started_outside = true` for a window-exit handoff, or
    /// `false` when `Tx::handoff_drag_out` started inside a window so the drag must leave all
    /// visible Rune windows once before re-entry can resume it.
    #[doc(hidden)]
    pub fn new(windows: Vec<ResumeWindowRect>, started_outside: bool) -> Self {
        Self { windows, saw_outside: started_outside }
    }

    /// Whether no eligible Rune window rects were captured.
    #[inline]
    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Evaluates a pointer sample at desktop physical pixels `(sx, sy)` whose visually topmost
    /// native window is `top_native_id` (`None` when over the desktop or a non-matching window).
    /// Returns `true` once the pointer has been outside every eligible window and then re-enters
    /// a topmost eligible window past [`RESUME_INSET_PT`].
    #[doc(hidden)]
    pub fn check(&mut self, sx: i32, sy: i32, top_native_id: Option<u64>) -> bool {
        let hit = top_native_id.and_then(|id| {
            self.windows
                .iter()
                .find(|w| w.native_id == id && w.contains_px(sx, sy))
        });
        let Some(win) = hit else {
            self.saw_outside = true;
            return false;
        };
        self.saw_outside && win.contains_inset_px(sx, sy, RESUME_INSET_PT)
    }
}
