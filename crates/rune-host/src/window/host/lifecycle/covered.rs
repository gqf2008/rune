//! Opt-in per-window drawing while completely covered by other windows (macOS).
//!
//! By default (`draw_while_covered == false`), covered macOS windows rest, stop pacing, and shrink
//! their `CAMetalLayer` drawables to save GPU power. When an app opts in (for example, while
//! recording a single window in the background with ScreenCaptureKit), a shown, ordered-in,
//! unminimized window whose app is not hidden stays live, skips occlusion rest, acquires Metal
//! drawables ignoring AppKit's occlusion bit, paces active animations on `TIMER_FRAME` instead of
//! an occluded `NSView` display link, and holds a public `NSProcessInfo` activity to avoid App Nap
//! without preventing idle display or system sleep.

use super::Host;
#[cfg(any(target_os = "macos", test))]
use crate::window::state::{Cover, Life};
#[cfg(target_os = "macos")]
use crate::window::state::{FrameHoldEvent, hold};
#[cfg(target_os = "macos")]
use crate::window::surface::{BackoffEvent, TIMER_FRAME, Win};

#[cfg(test)]
#[path = "covered_tests.rs"]
mod tests;

/// `NSActivityUserInitiatedAllowingIdleSystemSleep` (`0x00FFFFFF & !(1 << 20)`): prevents App Nap
/// and timer throttling while still allowing idle display and system sleep.
#[cfg(target_os = "macos")]
pub(crate) const NS_ACTIVITY_USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP: u64 =
    0x00FF_FFFF & !(1 << 20);

/// Per-window `draw_while_covered` request and its optional macOS App Nap activity assertion.
#[derive(Default)]
pub(crate) struct DrawWhileCovered {
    requested: bool,
    #[cfg(target_os = "macos")]
    activity: Option<rune_objc::Retained<rune_objc::AnyObject>>,
}

impl DrawWhileCovered {
    #[inline]
    pub(crate) const fn new(requested: bool) -> Self {
        Self {
            requested,
            #[cfg(target_os = "macos")]
            activity: None,
        }
    }

    #[inline]
    pub(crate) const fn requested(&self) -> bool {
        self.requested
    }

    #[inline]
    pub(crate) fn set_requested(&mut self, requested: bool) {
        self.requested = requested;
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sync_activity(&mut self, active: bool) {
        if active {
            if self.activity.is_none() {
                self.activity = rune_objc::autoreleasepool(|| {
                    rune_objc::foundation::NSProcessInfo::process_info().begin_activity(
                        NS_ACTIVITY_USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP,
                        "Drawing covered window",
                    )
                });
            }
        } else {
            self.release();
        }
    }

    /// Releases any active macOS `NSProcessInfo` activity token without clearing `requested`.
    #[inline]
    pub(crate) fn release(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(activity) = self.activity.take() {
            rune_objc::autoreleasepool(|| {
                rune_objc::foundation::NSProcessInfo::process_info().end_activity(&activity);
            });
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(crate) const fn has_activity(&self) -> bool {
        self.activity.is_some()
    }
}

#[cfg(target_os = "macos")]
impl Drop for DrawWhileCovered {
    fn drop(&mut self) {
        self.release();
    }
}

/// Whether a macOS window may stay live and draw despite lacking `NSWindowOcclusionStateVisible`.
///
/// Minimized, ordered-out, unshown, and app-hidden windows always return `false` so they still
/// rest and release drawables.
#[cfg(any(target_os = "macos", test))]
#[inline]
pub(crate) const fn macos_allows_covered_draw(
    draw_while_covered: bool,
    shown: bool,
    ordered_in: bool,
    minimized: bool,
    app_hidden: bool,
) -> bool {
    draw_while_covered && shown && ordered_in && !minimized && !app_hidden
}

/// Whether a macOS window should be treated as occluded for cover/rest decisions.
#[cfg(any(target_os = "macos", test))]
#[inline]
pub(crate) const fn macos_effectively_occluded(
    natively_occluded: bool,
    allow_covered: bool,
) -> bool {
    natively_occluded && !allow_covered
}

/// Whether a macOS window should hold an `NSProcessInfo` activity preventing App Nap.
#[cfg(any(target_os = "macos", test))]
#[inline]
pub(crate) const fn macos_should_hold_app_nap_activity(
    draw_while_covered: bool,
    shown: bool,
    finished: bool,
    minimized: bool,
    app_hidden: bool,
) -> bool {
    draw_while_covered && shown && !finished && !minimized && !app_hidden
}

/// Cover transition to apply when `draw_while_covered` toggles at runtime on macOS.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToggleCoverAction {
    None,
    Uncover,
    Cover,
}

/// Computes the cover transition needed after toggling `draw_while_covered` to `enabled`.
#[cfg(any(target_os = "macos", test))]
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn macos_toggle_cover_action(
    enabled: bool,
    life: Life,
    launcher: bool,
    natively_occluded: bool,
    ordered_in: bool,
    minimized: bool,
    app_hidden: bool,
    priming: bool,
) -> ToggleCoverAction {
    if launcher || !life.shown() {
        return ToggleCoverAction::None;
    }
    if enabled {
        if life.covered()
            && macos_allows_covered_draw(true, true, ordered_in, minimized, app_hidden)
        {
            ToggleCoverAction::Uncover
        } else {
            ToggleCoverAction::None
        }
    } else if !life.covered_by(Cover::System)
        && !priming
        && (natively_occluded || minimized || app_hidden)
    {
        ToggleCoverAction::Cover
    } else {
        ToggleCoverAction::None
    }
}

/// Evaluates [`macos_allows_covered_draw`] for a live macOS [`Win`], returning `false` with zero
/// AppKit calls when `draw_while_covered` is off.
#[cfg(target_os = "macos")]
#[inline]
pub(crate) fn macos_allows_covered_draw_win(
    draw_while_covered: bool,
    shown: bool,
    win: &Win,
) -> bool {
    if !draw_while_covered || !shown {
        return false;
    }
    let minimized = win.is_minimized_native();
    let ordered_in = !minimized && win.is_visible_native();
    macos_allows_covered_draw(
        true,
        true,
        ordered_in,
        minimized,
        crate::platform::reopen::is_hidden(),
    )
}

impl Host {
    /// `Tx::set_draw_while_covered`: applies a pending per-window toggle since the shell last ran.
    #[doc(hidden)]
    pub fn apply_tx_draw_while_covered(&mut self) {
        if let Some(draw) = self.app.rt_mut().host.window_draw_while_covered.take() {
            self.set_draw_while_covered(draw);
        }
    }

    /// Updates `draw_while_covered` for this window, retained across native window recreation.
    #[doc(hidden)]
    pub fn set_draw_while_covered(&mut self, draw: bool) {
        self.draw_while_covered.set_requested(draw);
        self.native_handle.set_draw_while_covered_state(draw);
        self.app.rt_mut().host.draw_while_covered = draw;
        self.sync_draw_while_covered();
        #[cfg(target_os = "macos")]
        {
            if self.life.finished() || self.gpu_loss_failed() {
                return;
            }
            let Some(w) = self.win.as_ref() else { return };
            let minimized = w.is_minimized_native();
            let ordered_in = !minimized && w.is_visible_native();
            let action = macos_toggle_cover_action(
                draw,
                self.life,
                self.launcher(),
                w.natively_occluded(),
                ordered_in,
                minimized,
                crate::platform::reopen::is_hidden(),
                w.native.prime.presumes(),
            );
            match action {
                ToggleCoverAction::None => {}
                ToggleCoverAction::Uncover => self.uncover_macos_for_covered_draw(),
                ToggleCoverAction::Cover => self.set_cover(Cover::System, true),
            }
        }
    }

    /// Reconciles the macOS App Nap activity assertion with current request and window state.
    pub(crate) fn sync_draw_while_covered(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let active = if !self.draw_while_covered.requested() {
                false
            } else if let Some(w) = self.win.as_ref() {
                macos_should_hold_app_nap_activity(
                    true,
                    self.life.shown(),
                    self.life.finished(),
                    w.is_minimized_native(),
                    crate::platform::reopen::is_hidden(),
                )
            } else {
                false
            };
            self.draw_while_covered.sync_activity(active);
        }
    }

    /// Whether `win` should be treated as occluded for macOS cover/rest recovery.
    #[cfg(target_os = "macos")]
    #[inline]
    pub(crate) fn macos_effectively_occluded(&self, win: &Win) -> bool {
        let allow = macos_allows_covered_draw_win(
            self.draw_while_covered.requested(),
            self.life.shown(),
            win,
        );
        macos_effectively_occluded(win.natively_occluded(), allow)
    }

    /// Handles `WindowEvent::Occluded(true)` when `draw_while_covered` keeps a shown, ordered-in,
    /// unminimized, unhidden macOS window live. Returns `true` when the event was consumed so the
    /// window skips resting, dropping images, and shrinking drawables.
    #[cfg(target_os = "macos")]
    pub(crate) fn on_macos_covered_while_drawing(&mut self) -> bool {
        if !self.draw_while_covered.requested() || self.macos_window.launcher {
            return false;
        }
        let Some(w) = self.win.as_ref() else { return false };
        if !w.natively_occluded()
            || !macos_allows_covered_draw_win(true, self.life.shown(), w)
        {
            return false;
        }
        self.revoke_stall_present();
        self.placement_watch.mark_dirty();
        self.sync_draw_while_covered();
        if self.life.covered() {
            self.uncover_macos_for_covered_draw();
            return true;
        }
        // An occluded NSView CADisplayLink can stop ticking and hold back `wake_deadline` timers;
        // stop it and hand any active animation over to `TIMER_FRAME` backoff until uncovered.
        let stale = self.app.rt().stale();
        if let Some(w) = self.win.as_mut() {
            let was_paced = w.paced();
            w.stop_pacing();
            if stale {
                w.request_redraw();
            } else if was_paced || !self.idle {
                w.backoff_step(BackoffEvent::At(crate::time::now() + TIMER_FRAME));
            }
        }
        true
    }

    #[cfg(target_os = "macos")]
    fn uncover_macos_for_covered_draw(&mut self) {
        let had_sys = self.life.covered_by(Cover::System);
        let had_surface = self.life.covered_by(Cover::Surface);
        if !had_sys && !had_surface {
            return;
        }
        if had_sys {
            self.life.cover(Cover::Surface, false);
            self.set_cover(Cover::System, false);
        } else {
            self.set_cover(Cover::Surface, false);
        }
        if self.life.uncovered()
            && let Some(l) = self.win.as_mut()
        {
            let _ = l.restore_hidden_drawable_internal();
            l.stop_pacing();
            l.damage.reset();
            l.bump_swap_generation();
            l.request_redraw();
            let _ = hold::step(&mut self.frame_hold, FrameHoldEvent::Reset);
        }
    }
}
