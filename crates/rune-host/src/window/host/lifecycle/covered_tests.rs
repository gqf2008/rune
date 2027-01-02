use super::{
    DrawWhileCovered, ToggleCoverAction, macos_allows_covered_draw, macos_effectively_occluded,
    macos_should_hold_app_nap_activity, macos_toggle_cover_action,
};
use crate::window::state::{Cover, Life};

#[test]
fn allows_covered_draw_only_when_opted_in_shown_ordered_in_unminimized_and_unhidden() {
    // Default off: never draws while covered.
    assert!(!macos_allows_covered_draw(false, true, true, false, false));
    // Opted in and live on screen (just covered by another window or on another Space).
    assert!(macos_allows_covered_draw(true, true, true, false, false));
    // Unshown, ordered-out, minimized, or app-hidden windows always keep resting.
    assert!(!macos_allows_covered_draw(true, false, true, false, false));
    assert!(!macos_allows_covered_draw(true, true, false, false, false));
    assert!(!macos_allows_covered_draw(true, true, true, true, false));
    assert!(!macos_allows_covered_draw(true, true, true, false, true));
}

#[test]
fn effectively_occluded_respects_allow_covered() {
    assert!(!macos_effectively_occluded(false, false));
    assert!(!macos_effectively_occluded(false, true));
    assert!(macos_effectively_occluded(true, false));
    assert!(!macos_effectively_occluded(true, true));
}

#[test]
fn app_nap_activity_held_only_while_opted_in_and_live() {
    assert!(!macos_should_hold_app_nap_activity(false, true, false, false, false));
    assert!(macos_should_hold_app_nap_activity(true, true, false, false, false));
    assert!(!macos_should_hold_app_nap_activity(true, false, false, false, false));
    assert!(!macos_should_hold_app_nap_activity(true, true, true, false, false));
    assert!(!macos_should_hold_app_nap_activity(true, true, false, true, false));
    assert!(!macos_should_hold_app_nap_activity(true, true, false, false, true));
}

#[test]
fn toggle_cover_action_uncovers_and_recovers_cleanly() {
    let mut shown = Life::default();
    shown.show();
    let mut covered = shown;
    covered.cover(Cover::System, true);
    let mut surface_covered = shown;
    surface_covered.cover(Cover::Surface, true);
    let mut hidden = shown;
    hidden.hide(|| 1);

    // Enabling while covered uncovers shown, ordered-in, unminimized, unhidden windows.
    assert_eq!(
        macos_toggle_cover_action(true, covered, false, true, true, false, false, false),
        ToggleCoverAction::Uncover
    );
    assert_eq!(
        macos_toggle_cover_action(true, surface_covered, false, true, true, false, false, false),
        ToggleCoverAction::Uncover
    );
    // Enabling while already uncovered, minimized, app-hidden, ordered out, hidden, or launcher is a no-op.
    assert_eq!(
        macos_toggle_cover_action(true, shown, false, false, true, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(true, covered, false, true, true, true, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(true, covered, false, true, true, false, true, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(true, covered, false, true, false, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(true, hidden, false, true, true, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(true, covered, true, true, true, false, false, false),
        ToggleCoverAction::None
    );

    // Disabling while still natively occluded re-applies Cover::System immediately.
    assert_eq!(
        macos_toggle_cover_action(false, shown, false, true, true, false, false, false),
        ToggleCoverAction::Cover
    );
    // Disabling while visible, already system-covered, priming, hidden, or launcher is a no-op.
    assert_eq!(
        macos_toggle_cover_action(false, shown, false, false, true, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(false, covered, false, true, true, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(false, shown, false, true, true, false, false, true),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(false, hidden, false, true, true, false, false, false),
        ToggleCoverAction::None
    );
    assert_eq!(
        macos_toggle_cover_action(false, shown, true, true, true, false, false, false),
        ToggleCoverAction::None
    );
}

#[test]
fn draw_while_covered_defaults_off_and_preserves_request_on_release() {
    let mut state = DrawWhileCovered::default();
    assert!(!state.requested());
    state.set_requested(true);
    assert!(state.requested());
    state.release();
    assert!(state.requested());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_app_nap_activity_begins_and_releases_cleanly() {
    let mut state = DrawWhileCovered::new(true);
    assert!(!state.has_activity());
    state.sync_activity(true);
    assert!(state.has_activity());
    // Idempotent when already active.
    state.sync_activity(true);
    assert!(state.has_activity());
    state.sync_activity(false);
    assert!(!state.has_activity());
    // Re-acquire and verify Drop ends it without panicking.
    state.sync_activity(true);
    assert!(state.has_activity());
    drop(state);
}

#[test]
fn builders_tx_and_window_handle_default_false_and_toggle() {
    use crate::runtime::Runtime;
    use crate::window::WakeEvent;
    use crate::{App, AppSpec, Env, SharedWindowSpec, Tx, WindowHandle, WindowSpec, el};

    let app = App::new(AppSpec::new("Rec", (480.0, 120.0), || (), |_, _| el()));
    assert!(!app.draw_while_covered);
    let app = app.draw_while_covered(true);
    assert!(app.draw_while_covered);

    let win = WindowSpec::new("rec", AppSpec::new("Rec", (480.0, 120.0), || (), |_, _| el()));
    assert!(!win.app.draw_while_covered);
    let win = win.draw_while_covered(true);
    assert!(win.app.draw_while_covered);

    let shared = SharedWindowSpec::<()>::new("rec", "Rec", (480.0, 120.0), |_, _| el());
    assert!(!shared.draw_while_covered);
    let shared = shared.draw_while_covered(true);
    assert!(shared.draw_while_covered);

    let mut rt = Runtime::new((), |_, _| el(), (320.0, 240.0), Env::default());
    assert!(!rt.core().host.draw_while_covered);
    rt.update(|_, tx| {
        tx.set_draw_while_covered(true);
        tx.set_draw_while_covered(false);
        tx.set_draw_while_covered(true);
    });
    assert!(rt.core().host.draw_while_covered);
    assert_eq!(rt.core_mut().host.window_draw_while_covered.take(), Some(true));
    assert_eq!(rt.core().host.window_draw_while_covered, None);

    let mut base = Tx::default();
    base.set_draw_while_covered(true);
    let mut next = Tx::default();
    next.set_draw_while_covered(false);
    crate::runtime::action::merge(&mut base, next);
    assert_eq!(base.cold().and_then(|c| c.draw_while_covered), Some(false));

    let handle = WindowHandle::new("rec");
    assert!(!handle.draws_while_covered());
    handle.set_draw_while_covered(true);
    assert!(handle.draws_while_covered());
    handle.set_draw_while_covered(false);
    assert!(!handle.draws_while_covered());
    handle.set_draw_while_covered(true);
    assert!(matches!(
        handle.take_headless().as_slice(),
        [
            WakeEvent::DrawWhileCovered(0, true),
            WakeEvent::DrawWhileCovered(0, false),
            WakeEvent::DrawWhileCovered(0, true),
        ]
    ));
    handle.seed_draw_while_covered(false);
    assert!(handle.draws_while_covered());

    let seeded = WindowHandle::new("seeded");
    seeded.seed_draw_while_covered(true);
    assert!(seeded.draws_while_covered());

    let closed = WindowHandle::new("closed");
    closed.mark_closed(None);
    closed.set_draw_while_covered(true);
    assert!(!closed.draws_while_covered());
}