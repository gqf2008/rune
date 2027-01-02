//! Forwarding of app- and window-level [`Tx`] side-effect requests from shared-state popup
//! `RuntimeCore`s (`PopupHost::open_shared`) to their owning parent window's `Tx` (#14056, #14091).
//!
//! Capturing raw requests before the popup's own `RuntimeCore` latches or executes them preserves
//! callbacks (`open_url_then`, `open_paths_with_then`, `trash_paths`, file dialogs, `share`, auth,
//! user presence, payments, `capture_frame*`, `after_presented`), window chrome and geometry
//! requests (`set_title`, `set_full_screen`, `toggle_full_screen`, `toggle_maximized`, `minimize`,
//! `resize_window`, `set_window_frame`, etc.), parent wakers, Wayland activation-token deferral,
//! headless recording (`take_url_requests`, `take_path_requests`, `take_shell_request`), and
//! requests issued in the same handler that closes the popup. `Shell::Close` and
//! `user_close_request` intentionally stay on the popup so `Tx::close_window` continues to dismiss
//! only the popup.

use std::fmt;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::time::Duration;

use crate::el::{
    FullScreenRequest, RemoteNotificationRequest, SharedWindowRequest, Shell, WindowTxRequest,
};
use crate::runtime::RuntimeCore;
use crate::runtime::frame::EndOfFrameRequests;
use crate::{AppHideRequest, Haptic, Tx};

/// App- and window-level [`Tx`] requests captured from one or more shared-state popups awaiting
/// replay onto the owning parent window's [`Tx`].
#[derive(Default)]
#[doc(hidden)]
pub struct SharedPopupRequests {
    shell: Option<Shell>,
    quit_consent: Option<crate::quit::QuitConsentTx>,
    open_urls: Vec<crate::open_url::Link>,
    open_paths: Vec<crate::open_path::PathRequest>,
    open_with_paths: Vec<crate::open_path::OpenWithCall>,
    trash_paths: Vec<crate::open_path::TrashCall>,
    quick_look_paths: Vec<PathBuf>,
    url_schemes: Vec<crate::open_url::scheme::Request>,
    remote_notifications: Option<RemoteNotificationRequest>,
    file_dialogs: Vec<rune_el::file_dialog::Call>,
    shares: Vec<rune_el::share::Call>,
    auth_sessions: Vec<rune_el::auth_session::Call>,
    user_presence: Vec<rune_el::user_presence::Call>,
    payments: Vec<rune_el::pay::Call>,
    shared_windows: Vec<SharedWindowRequest>,
    in_window: Vec<WindowTxRequest>,
    focus_window: Option<(NonZeroU64, String)>,
    app_hide: Option<(NonZeroU64, AppHideRequest)>,
    haptics: Vec<Haptic>,
    minimize_order: Option<NonZeroU64>,
    toggle_maximized: bool,
    full_screen: Option<FullScreenRequest>,
    title: Option<String>,
    color_scheme: Option<crate::ColorScheme>,
    window_backdrop: Option<crate::WindowBackdrop>,
    window_transparent: Option<bool>,
    window_opacity: Option<f32>,
    resize_anchor: Option<crate::ResizeAnchor>,
    window_size_limits: Option<crate::window::spec::WindowSizeLimits>,
    window_aspect_ratio: Option<Option<(f32, f32)>>,
    keep_awake: Option<bool>,
    inhibit_shortcuts: Option<bool>,
    system_chrome: Option<crate::SystemChrome>,
    represented_file: Option<Option<PathBuf>>,
    document_edited: Option<bool>,
    standard_undo_state: Option<Option<rune_el::StandardUndoState>>,
    confirm_leave: Option<bool>,
    window_frame: Option<crate::window::frame::FrameRequest>,
    drag_window: bool,
    urgent_frame: bool,
    hold_frame: Option<Duration>,
    frame_captures: Vec<crate::frame::capture::CaptureRequest>,
    after_presented: Vec<crate::frame::after_presented::AfterPresentedRequest>,
}

impl fmt::Debug for SharedPopupRequests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedPopupRequests")
            .field("shell", &self.shell)
            .field("open_urls", &self.open_urls.len())
            .field("open_paths", &self.open_paths.len())
            .field("file_dialogs", &self.file_dialogs.len())
            .finish_non_exhaustive()
    }
}

#[inline]
fn merge_ordered<T>(dst: &mut Option<(NonZeroU64, T)>, next: Option<(NonZeroU64, T)>) {
    let Some((order, value)) = next else { return };
    if dst.as_ref().is_none_or(|(prev, _)| order >= *prev) {
        *dst = Some((order, value));
    }
}

#[inline]
fn merge_replace<T>(dst: &mut Option<T>, next: Option<T>) {
    if next.is_some() {
        *dst = next;
    }
}

#[inline]
fn merge_window_frame(
    dst: &mut Option<crate::window::frame::FrameRequest>,
    next: Option<crate::window::frame::FrameRequest>,
) {
    if let Some(req) = next {
        *dst = Some(dst.unwrap_or_default().merge(req));
    }
}

#[inline]
fn merge_hold_frame(dst: &mut Option<Duration>, next: Option<Duration>) {
    if let Some(max) = next {
        *dst = crate::window::frame_hold::merge_hold_duration(*dst, max);
    }
}

#[inline]
fn merge_quit_consent(
    dst: &mut Option<crate::quit::QuitConsentTx>,
    next: Option<crate::quit::QuitConsentTx>,
) {
    if let Some(next) = next {
        *dst = Some(match *dst {
            Some(prev) => prev.merge(next),
            None => next,
        });
    }
}

impl SharedPopupRequests {
    /// Appends `other` after `self`, preserving call order and monotonic/precedence rules.
    pub fn extend(&mut self, other: Self) {
        self.shell = self.shell.max(other.shell);
        merge_quit_consent(&mut self.quit_consent, other.quit_consent);
        self.open_urls.extend(other.open_urls);
        self.open_paths.extend(other.open_paths);
        self.open_with_paths.extend(other.open_with_paths);
        self.trash_paths.extend(other.trash_paths);
        self.quick_look_paths.extend(other.quick_look_paths);
        self.url_schemes.extend(other.url_schemes);
        if other.remote_notifications.is_some() {
            self.remote_notifications = other.remote_notifications;
        }
        self.file_dialogs.extend(other.file_dialogs);
        self.shares.extend(other.shares);
        self.auth_sessions.extend(other.auth_sessions);
        self.user_presence.extend(other.user_presence);
        self.payments.extend(other.payments);
        self.shared_windows.extend(other.shared_windows);
        self.in_window.extend(other.in_window);
        merge_ordered(&mut self.focus_window, other.focus_window);
        merge_ordered(&mut self.app_hide, other.app_hide);
        self.haptics.extend(other.haptics);
        self.minimize_order = self.minimize_order.max(other.minimize_order);
        self.toggle_maximized |= other.toggle_maximized;
        merge_replace(&mut self.full_screen, other.full_screen);
        merge_replace(&mut self.title, other.title);
        merge_replace(&mut self.color_scheme, other.color_scheme);
        merge_replace(&mut self.window_backdrop, other.window_backdrop);
        merge_replace(&mut self.window_transparent, other.window_transparent);
        merge_replace(&mut self.window_opacity, other.window_opacity);
        merge_replace(&mut self.resize_anchor, other.resize_anchor);
        merge_replace(&mut self.window_size_limits, other.window_size_limits);
        merge_replace(&mut self.window_aspect_ratio, other.window_aspect_ratio);
        merge_replace(&mut self.keep_awake, other.keep_awake);
        merge_replace(&mut self.inhibit_shortcuts, other.inhibit_shortcuts);
        merge_replace(&mut self.system_chrome, other.system_chrome);
        merge_replace(&mut self.represented_file, other.represented_file);
        merge_replace(&mut self.document_edited, other.document_edited);
        merge_replace(&mut self.standard_undo_state, other.standard_undo_state);
        merge_replace(&mut self.confirm_leave, other.confirm_leave);
        merge_window_frame(&mut self.window_frame, other.window_frame);
        self.drag_window |= other.drag_window;
        self.urgent_frame |= other.urgent_frame;
        merge_hold_frame(&mut self.hold_frame, other.hold_frame);
        self.frame_captures.extend(other.frame_captures);
        self.after_presented.extend(other.after_presented);
    }

    /// Replays all captured requests onto the owning parent window's [`Tx`].
    pub fn push_into_tx(self, tx: &mut Tx) {
        let cold = tx.cold_mut();
        cold.shell = cold.shell.max(self.shell);
        merge_quit_consent(&mut cold.quit_consent, self.quit_consent);
        cold.open_urls.extend(self.open_urls);
        cold.open_paths.extend(self.open_paths);
        cold.open_with_paths.extend(self.open_with_paths);
        cold.trash_paths.extend(self.trash_paths);
        cold.quick_look_paths.extend(self.quick_look_paths);
        cold.url_schemes.extend(self.url_schemes);
        merge_replace(&mut cold.remote_notifications, self.remote_notifications);
        cold.file_dialogs.extend(self.file_dialogs);
        cold.shares.extend(self.shares);
        cold.auth_sessions.extend(self.auth_sessions);
        cold.user_presence.extend(self.user_presence);
        cold.payments.extend(self.payments);
        cold.shared_windows.extend(self.shared_windows);
        cold.in_window.extend(self.in_window);
        merge_ordered(&mut cold.focus_window, self.focus_window);
        merge_ordered(&mut cold.app_hide, self.app_hide);
        cold.haptics.extend(self.haptics);
        cold.minimize_order = cold.minimize_order.max(self.minimize_order);
        cold.toggle_maximized |= self.toggle_maximized;
        merge_replace(&mut cold.full_screen, self.full_screen);
        merge_replace(&mut cold.title, self.title);
        merge_replace(&mut cold.color_scheme, self.color_scheme);
        merge_replace(&mut cold.window_backdrop, self.window_backdrop);
        merge_replace(&mut cold.window_transparent, self.window_transparent);
        merge_replace(&mut cold.window_opacity, self.window_opacity);
        merge_replace(&mut cold.resize_anchor, self.resize_anchor);
        merge_replace(&mut cold.window_size_limits, self.window_size_limits);
        merge_replace(&mut cold.window_aspect_ratio, self.window_aspect_ratio);
        merge_replace(&mut cold.keep_awake, self.keep_awake);
        merge_replace(&mut cold.inhibit_shortcuts, self.inhibit_shortcuts);
        merge_replace(&mut cold.system_chrome, self.system_chrome);
        merge_replace(&mut cold.represented_file, self.represented_file);
        merge_replace(&mut cold.document_edited, self.document_edited);
        merge_replace(&mut cold.standard_undo_state, self.standard_undo_state);
        merge_replace(&mut cold.confirm_leave, self.confirm_leave);
        merge_window_frame(&mut cold.window_frame, self.window_frame);
        cold.drag_window |= self.drag_window;
        cold.urgent_frame |= self.urgent_frame;
        merge_hold_frame(&mut cold.hold_frame, self.hold_frame);
        cold.frame_captures.extend(self.frame_captures);
        cold.after_presented.extend(self.after_presented);
    }

    /// Rejects any queued `Tx::open_shared_window` handles when the parent window closes before
    /// the captured batch could be flushed, and moves unflushed one-shot `capture_frame*` and
    /// `after_presented` callbacks onto `tx` so the closing parent answers each once.
    pub fn reject_on_parent_close(self, tx: &mut Tx) {
        if !self.shared_windows.is_empty() {
            crate::runtime::host_hooks::reject_shared_window_requests(
                &self.shared_windows,
                "parent window is closed",
            );
        }
        if !self.frame_captures.is_empty() || !self.after_presented.is_empty() {
            let cold = tx.cold_mut();
            cold.frame_captures.extend(self.frame_captures);
            cold.after_presented.extend(self.after_presented);
        }
    }
}

impl RuntimeCore {
    /// Enables forwarding of app- and window-level [`Tx`] side-effect requests from this shared
    /// popup's `RuntimeCore` to its owning parent window, and mirrors the parent's
    /// `open_urls_natively` flag so synchronous platform checks (such as `Tx::quick_look_path`)
    /// match the parent window.
    #[doc(hidden)]
    pub fn enable_shared_popup_request_forwarding(&mut self, open_urls_natively: bool) {
        self.enable_shared_popup_focus();
        if let Some(sp) = self.kbd.shared_popup.as_deref_mut() {
            sp.forward_requests = true;
        }
        self.host.open_urls_natively = open_urls_natively;
    }

    /// Takes any app- and window-level [`Tx`] requests captured on this shared popup since the
    /// previous drain.
    #[inline]
    #[doc(hidden)]
    pub fn take_shared_popup_requests(&mut self) -> Option<Box<SharedPopupRequests>> {
        self.kbd.shared_popup.as_deref_mut()?.forwarded.take()
    }

    /// Moves forwardable app- and window-level requests out of `tx` before a shared popup's own
    /// `latch_after_picks_cold` consumes them. `Shell::Close` stays in `tx` to dismiss the popup.
    #[inline]
    pub(crate) fn capture_shared_popup_tx_requests(&mut self, tx: &mut Tx) {
        if !self.kbd.shared_popup.as_deref().is_some_and(|sp| sp.forward_requests) {
            return;
        }
        self.capture_shared_popup_tx_requests_cold(tx);
    }

    /// Answers any unflushed one-shot `capture_frame*` and `after_presented` callbacks handed back
    /// by `SharedPopupOp::ParentClosed` so each callback fires once as closed/discarded.
    pub(crate) fn cancel_shared_popup_close_callbacks(
        &mut self,
        app: &mut dyn crate::runtime::driver::AppDriver,
        tx: &mut Tx,
    ) {
        let captures = tx.take_cold(|cold| &mut cold.frame_captures);
        if !captures.is_empty() {
            for req in captures {
                self.host.frame_captures.enqueue(req);
            }
            self.cancel_frame_captures(app, crate::CaptureError::WindowClosed);
        }
        let presented = tx.take_cold(|cold| &mut cold.after_presented);
        if !presented.is_empty() {
            for req in presented {
                self.host.after_presented.enqueue(req);
            }
            self.cancel_after_presented(app);
        }
    }

    #[cold]
    #[inline(never)]
    fn capture_shared_popup_tx_requests_cold(&mut self, tx: &mut Tx) {
        let snaps = tx.commit.snaps()
            || self.reduced_motion
            || tx.motion.is_some_and(|m| m.spring() == rune_motion::Spring::NONE);
        let Some(cold) = tx.cold.as_deref_mut() else { return };
        let app_shell = matches!(cold.shell, Some(Shell::Quit | Shell::Relaunch));
        let any = app_shell
            || cold.quit_consent.is_some()
            || !cold.open_urls.is_empty()
            || !cold.open_paths.is_empty()
            || !cold.open_with_paths.is_empty()
            || !cold.trash_paths.is_empty()
            || !cold.quick_look_paths.is_empty()
            || !cold.url_schemes.is_empty()
            || cold.remote_notifications.is_some()
            || !cold.file_dialogs.is_empty()
            || !cold.shares.is_empty()
            || !cold.auth_sessions.is_empty()
            || !cold.user_presence.is_empty()
            || !cold.payments.is_empty()
            || !cold.shared_windows.is_empty()
            || !cold.in_window.is_empty()
            || cold.focus_window.is_some()
            || cold.app_hide.is_some()
            || !cold.haptics.is_empty()
            || cold.minimize_order.is_some()
            || cold.toggle_maximized
            || cold.full_screen.is_some()
            || cold.title.is_some()
            || cold.color_scheme.is_some()
            || cold.window_backdrop.is_some()
            || cold.window_transparent.is_some()
            || cold.window_opacity.is_some()
            || cold.resize_anchor.is_some()
            || cold.window_size_limits.is_some()
            || cold.window_aspect_ratio.is_some()
            || cold.keep_awake.is_some()
            || cold.inhibit_shortcuts.is_some()
            || cold.system_chrome.is_some()
            || cold.represented_file.is_some()
            || cold.document_edited.is_some()
            || cold.standard_undo_state.is_some()
            || cold.confirm_leave.is_some()
            || cold.window_frame.is_some()
            || cold.drag_window
            || cold.urgent_frame
            || cold.hold_frame.is_some()
            || !cold.frame_captures.is_empty()
            || !cold.after_presented.is_empty();
        if !any {
            return;
        }
        let Some(sp) = self.kbd.shared_popup.as_deref_mut() else { return };
        let dst = sp.forwarded.get_or_insert_with(Default::default);
        if app_shell {
            dst.shell = dst.shell.max(cold.shell.take());
        }
        merge_quit_consent(&mut dst.quit_consent, cold.quit_consent.take());
        dst.open_urls.extend(std::mem::take(&mut cold.open_urls));
        dst.open_paths.extend(std::mem::take(&mut cold.open_paths));
        dst.open_with_paths.extend(std::mem::take(&mut cold.open_with_paths));
        dst.trash_paths.extend(std::mem::take(&mut cold.trash_paths));
        dst.quick_look_paths.extend(std::mem::take(&mut cold.quick_look_paths));
        dst.url_schemes.extend(std::mem::take(&mut cold.url_schemes));
        merge_replace(&mut dst.remote_notifications, cold.remote_notifications.take());
        dst.file_dialogs.extend(std::mem::take(&mut cold.file_dialogs));
        dst.shares.extend(std::mem::take(&mut cold.shares));
        dst.auth_sessions.extend(std::mem::take(&mut cold.auth_sessions));
        dst.user_presence.extend(std::mem::take(&mut cold.user_presence));
        dst.payments.extend(std::mem::take(&mut cold.payments));
        dst.shared_windows.extend(std::mem::take(&mut cold.shared_windows));
        dst.in_window.extend(std::mem::take(&mut cold.in_window));
        merge_ordered(&mut dst.focus_window, cold.focus_window.take());
        merge_ordered(&mut dst.app_hide, cold.app_hide.take());
        dst.haptics.extend(std::mem::take(&mut cold.haptics));
        dst.minimize_order = dst.minimize_order.max(cold.minimize_order.take());
        dst.toggle_maximized |= std::mem::take(&mut cold.toggle_maximized);
        merge_replace(&mut dst.full_screen, cold.full_screen.take());
        merge_replace(&mut dst.title, cold.title.take());
        merge_replace(&mut dst.color_scheme, cold.color_scheme.take());
        merge_replace(&mut dst.window_backdrop, cold.window_backdrop.take());
        merge_replace(&mut dst.window_transparent, cold.window_transparent.take());
        merge_replace(&mut dst.window_opacity, cold.window_opacity.take());
        merge_replace(&mut dst.resize_anchor, cold.resize_anchor.take());
        merge_replace(&mut dst.window_size_limits, cold.window_size_limits.take());
        merge_replace(&mut dst.window_aspect_ratio, cold.window_aspect_ratio.take());
        merge_replace(&mut dst.keep_awake, cold.keep_awake.take());
        merge_replace(&mut dst.inhibit_shortcuts, cold.inhibit_shortcuts.take());
        merge_replace(&mut dst.system_chrome, cold.system_chrome.take());
        merge_replace(&mut dst.represented_file, cold.represented_file.take());
        merge_replace(&mut dst.document_edited, cold.document_edited.take());
        merge_replace(&mut dst.standard_undo_state, cold.standard_undo_state.take());
        merge_replace(&mut dst.confirm_leave, cold.confirm_leave.take());
        if let Some(mut req) = cold.window_frame.take() {
            if snaps {
                req.animate = false;
            }
            merge_window_frame(&mut dst.window_frame, Some(req));
        }
        dst.drag_window |= std::mem::take(&mut cold.drag_window);
        dst.urgent_frame |= std::mem::take(&mut cold.urgent_frame);
        merge_hold_frame(&mut dst.hold_frame, cold.hold_frame.take());
        dst.frame_captures.extend(std::mem::take(&mut cold.frame_captures));
        dst.after_presented.extend(std::mem::take(&mut cold.after_presented));
    }

    /// Moves forwardable end-of-frame requests out of `end_of_frame` before a shared popup's own
    /// `deliver_end_of_frame_requests_cold` runs them against the popup's `RuntimeCore`.
    #[inline]
    pub(crate) fn capture_shared_popup_end_of_frame(&mut self, end_of_frame: &mut EndOfFrameRequests) {
        if !self.kbd.shared_popup.as_deref().is_some_and(|sp| sp.forward_requests) {
            return;
        }
        let any = !end_of_frame.open_urls.is_empty()
            || !end_of_frame.open_paths.is_empty()
            || !end_of_frame.open_with_paths.is_empty()
            || !end_of_frame.trash_paths.is_empty()
            || !end_of_frame.quick_look_paths.is_empty()
            || !end_of_frame.haptics.is_empty();
        if !any {
            return;
        }
        let Some(sp) = self.kbd.shared_popup.as_deref_mut() else { return };
        let dst = sp.forwarded.get_or_insert_with(Default::default);
        dst.open_urls.extend(std::mem::take(&mut end_of_frame.open_urls));
        dst.open_paths.extend(std::mem::take(&mut end_of_frame.open_paths));
        dst.open_with_paths.extend(std::mem::take(&mut end_of_frame.open_with_paths));
        dst.trash_paths.extend(std::mem::take(&mut end_of_frame.trash_paths));
        dst.quick_look_paths.extend(std::mem::take(&mut end_of_frame.quick_look_paths));
        dst.haptics.extend(std::mem::take(&mut end_of_frame.haptics));
    }
}
