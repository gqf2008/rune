use super::*;

#[test]
fn next_frame_delay_stops_when_idle_and_uses_timers_or_vsync_when_busy() {
    assert_eq!(next_frame_delay_ms(true, None), 0);
    assert_eq!(next_frame_delay_ms(true, Some(0.5)), 0);
    assert_eq!(next_frame_delay_ms(false, Some(0.5)), 500);
    assert_eq!(next_frame_delay_ms(false, Some(0.0001)), 1);
    assert_eq!(next_frame_delay_ms(false, Some(0.0)), 1, "overdue wake (0.0s left) must fire a timer frame, never park");
    assert_eq!(next_frame_delay_ms(false, Some(f64::NAN)), -1);
    assert_eq!(next_frame_delay_ms(false, None), -1);
}

#[test]
fn touch_action_mapping_matches_bridge_codes() {
    assert_eq!(touch_phase_for_action(0), Some(TouchPhase::Started));
    assert_eq!(touch_phase_for_action(1), Some(TouchPhase::Ended));
    assert_eq!(touch_phase_for_action(2), Some(TouchPhase::Moved));
    assert_eq!(touch_phase_for_action(3), Some(TouchPhase::Cancelled));
    assert_eq!(touch_phase_for_action(4), None);
    assert_eq!(touch_phase_for_action(-1), None);
}

#[test]
fn logical_viewport_sanitizes_scale_and_negative_sizes() {
    assert_eq!(logical_viewport(3000, 6000, 3.0), ((1000.0, 2000.0), 3.0));
    assert_eq!(logical_viewport(100, -50, 0.0), ((100.0, 0.0), 1.0));
    assert_eq!(logical_viewport(200, 100, f64::NAN), ((200.0, 100.0), 1.0));
}

#[test]
fn frame_time_anchor_is_monotonic_and_handles_nonpositive_timestamps() {
    let mut clock = FrameTimeAnchor::new();
    let t0 = clock.instant_for(0);
    assert!(clock.instant_for(0) >= t0);
    let a = clock.instant_for(1_000_000_000);
    let b = clock.instant_for(1_016_666_666);
    assert_eq!(b - a, Duration::from_nanos(16_666_666));
    // Mixing real-clock (`ts_ns == 0`) pumps and older vsync timestamps never moves backwards.
    let mut prev = b;
    for ts in [0, 1_010_000_000, 0, 1_020_000_000, 1_019_000_000] {
        let at = clock.instant_for(ts);
        assert!(at >= prev, "clock must be monotonic");
        prev = at;
    }
}

#[test]
fn erased_window_spec_converts_and_starts_typed_runtime() {
    crate::ensure_el_hooks();
    use crate::runtime::Env;
    let spec = crate::AppSpec::new("OHOS Test", (400.0, 800.0), || 7_u32, |_, _| crate::el());
    let key = "main".to_owned();
    let win = crate::WindowSpec::from_app(key.clone(), crate::App::new(spec));
    let any: crate::AnyWindowSpec = win.into();
    let mut erased = any.into_ohos_spec().expect("erased spec converts");
    assert_eq!(erased.key, key);
    assert!(!erased.runtime.is_started());
    let wake: crate::runtime::Waker = std::sync::Arc::new(|| {});
    erased
        .runtime
        .start_runtime((400.0, 800.0), Env::new(false, 2.0), wake)
        .expect("runtime starts from erased spec");
    assert!(erased.runtime.is_started());
    assert!(erased.runtime.core().is_some());
    assert!(!erased.runtime.compositor_animating());
}

#[test]
fn erased_runtime_fires_window_hooks_and_drains_shared_requests() {
    crate::ensure_el_hooks();
    use crate::runtime::Env;
    use std::cell::Cell;
    use std::rc::Rc;

    let window_seen = Rc::new(Cell::new(false));
    let ready_seen = Rc::new(Cell::new(false));
    let created_seen = Rc::new(Cell::new(false));

    let spec = crate::AppSpec::new("OHOS Hooks", (400.0, 800.0), || 1_u32, |_, _| crate::el());
    let mut app = crate::App::new(spec);
    app.on_window = Some({
        let window_seen = Rc::clone(&window_seen);
        Box::new(move |_| window_seen.set(true))
    });
    app.on_ready = Some({
        let ready_seen = Rc::clone(&ready_seen);
        Box::new(move |_| ready_seen.set(true))
    });
    let mut win = crate::WindowSpec::from_app("main".to_owned(), app);
    win.on_created = Some({
        let created_seen = Rc::clone(&created_seen);
        Box::new(move |_| created_seen.set(true))
    });
    let any: crate::AnyWindowSpec = win.into();
    let mut erased = any.into_ohos_spec().expect("erased spec converts");
    let wake: crate::runtime::Waker = std::sync::Arc::new(|| {});
    erased.runtime.shared_connect(wake.clone());
    erased
        .runtime
        .start_runtime((400.0, 800.0), Env::new(false, 1.0), wake)
        .expect("runtime starts");
    erased.runtime.announce_created();
    assert!(created_seen.get(), "WindowSpec::on_created runs on announce");
    assert!(window_seen.get(), "App::on_window runs on announce");
    assert!(!ready_seen.get(), "on_ready waits for the first presented frame");
    erased.runtime.notify_frame_presented();
    assert!(ready_seen.get(), "App::on_ready fires after first presented frame");
    assert!(!erased.runtime.drain_host_requests(false), "no pending shared updates");
}
