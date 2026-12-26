use super::*;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[test]
fn machine_prompt_lifecycle_and_stale_result_guard() {
    let mut m = Machine::default();
    let code = PermissionKind::Camera.code();

    // Initial state is Unknown/Idle.
    assert_eq!(m.entry(code), Entry { state: PermissionState::Unknown, phase: Phase::Idle });

    let effects = m.step(Event::BeginPrompt { code, request_id: 10 });
    assert_eq!(effects, vec![Effect::InvokePrompt { code, request_id: 10 }]);

    // Second request while prompting coalesces onto request_id 10 (no new InvokePrompt).
    let effects = m.step(Event::BeginPrompt { code, request_id: 11 });
    assert!(effects.is_empty(), "concurrent prompt must coalesce");
    assert_eq!(m.entry(code).phase, Phase::Prompting { request_id: 10 });

    // Stale attempt id 11 result is ignored and does not complete attempt 10.
    let effects = m.step(Event::PromptFinished { code, request_id: 11, granted: true });
    assert!(effects.is_empty(), "stale result must be ignored");
    assert_eq!(m.entry(code).phase, Phase::Prompting { request_id: 10 });

    // Matching attempt completes once with Granted and returns to Idle.
    let effects = m.step(Event::PromptFinished { code, request_id: 10, granted: true });
    assert_eq!(effects, vec![Effect::CompleteKind { code, state: PermissionState::Granted }]);
    assert_eq!(m.entry(code), Entry { state: PermissionState::Granted, phase: Phase::Idle });

    // Re-prompt after denial updates Denied.
    m.step(Event::BeginPrompt { code, request_id: 12 });
    let effects = m.step(Event::PromptFinished { code, request_id: 12, granted: false });
    assert_eq!(effects, vec![Effect::CompleteKind { code, state: PermissionState::Denied }]);
    assert_eq!(m.entry(code).state, PermissionState::Denied);

    // CancelAll clears in-flight phases and emits CompleteAll only when a prompt was active.
    m.step(Event::BeginPrompt { code, request_id: 13 });
    let effects = m.step(Event::CancelAll);
    assert_eq!(effects, vec![Effect::CompleteAll { state: PermissionState::Unknown }]);
    assert_eq!(m.entry(code).phase, Phase::Idle);
    assert!(m.step(Event::CancelAll).is_empty());
}

static CHECK_RESULT: AtomicI32 = AtomicI32::new(0);

extern "C" fn test_check_cb(_code: i32) -> i32 {
    CHECK_RESULT.load(Ordering::Acquire)
}

fn install_bridge(dispatch_fn: extern "C" fn(i32, i64) -> i32) {
    rune_ohos_permission_set_bridge(
        dispatch_fn as *const () as usize,
        test_check_cb as *const () as usize,
        0,
    );
}

fn test_serial_lock() -> &'static Mutex<()> {
    static L: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

#[test]
fn bridge_coalesces_callers_and_is_reentrant_safe() {
    let _serial = test_serial_lock().lock().unwrap_or_else(|e| e.into_inner());
    test_reset_bridge();

    static PROMPTS_SENT: AtomicUsize = AtomicUsize::new(0);
    static LAST_REQ_ID: AtomicU64 = AtomicU64::new(0);

    extern "C" fn mock_dispatch(_kind: i32, req_id: i64) -> i32 {
        PROMPTS_SENT.fetch_add(1, Ordering::AcqRel);
        LAST_REQ_ID.store(req_id as u64, Ordering::Release);
        1
    }

    install_bridge(mock_dispatch);
    CHECK_RESULT.store(0, Ordering::Release);

    let delivered = Arc::new(Mutex::new(Vec::<PermissionState>::new()));
    let d1 = Arc::clone(&delivered);
    request(PermissionKind::Camera, move |st| {
        d1.lock().unwrap().push(st);
        // Re-entrant callback querying state() must not deadlock on the registry mutex.
        let _ = state(PermissionKind::Camera);
    });
    let d2 = Arc::clone(&delivered);
    request(PermissionKind::Camera, move |st| d2.lock().unwrap().push(st));

    assert_eq!(PROMPTS_SENT.load(Ordering::Acquire), 1, "both callers shared one prompt");
    let req_id = LAST_REQ_ID.load(Ordering::Acquire) as i64;
    assert_eq!(state(PermissionKind::Camera), PermissionState::Unknown);

    CHECK_RESULT.store(1, Ordering::Release);
    rune_ohos_permission_result(2, req_id, 1);
    assert_eq!(&*delivered.lock().unwrap(), &[PermissionState::Granted, PermissionState::Granted]);
    assert_eq!(state(PermissionKind::Camera), PermissionState::Granted);

    // Subsequent request when already granted completes immediately without a new prompt.
    let already = Arc::new(Mutex::new(None));
    let ac = Arc::clone(&already);
    request(PermissionKind::Camera, move |st| *ac.lock().unwrap() = Some(st));
    assert_eq!(*already.lock().unwrap(), Some(PermissionState::Granted));
    assert_eq!(PROMPTS_SENT.load(Ordering::Acquire), 1);
    test_reset_bridge();
}

#[test]
fn bridge_synchronous_result_and_dispatch_failure_do_not_double_fire() {
    let _serial = test_serial_lock().lock().unwrap_or_else(|e| e.into_inner());
    test_reset_bridge();

    extern "C" fn sync_dispatch(kind: i32, req_id: i64) -> i32 {
        rune_ohos_permission_result(kind, req_id, 1);
        1
    }
    extern "C" fn failing_dispatch(_kind: i32, _req_id: i64) -> i32 {
        0
    }

    CHECK_RESULT.store(0, Ordering::Release);
    install_bridge(sync_dispatch);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = Arc::clone(&seen);
    request(PermissionKind::Location, move |st| sc.lock().unwrap().push(st));
    assert_eq!(&*seen.lock().unwrap(), &[PermissionState::Granted],
        "synchronous completion inside dispatch must fire once");

    // A different kind whose dispatch fails (returns 0) delivers Denied exactly once.
    test_reset_bridge();
    CHECK_RESULT.store(0, Ordering::Release);
    install_bridge(failing_dispatch);
    let seen2 = Arc::new(Mutex::new(Vec::new()));
    let sc2 = Arc::clone(&seen2);
    request(PermissionKind::ApproximateLocation, move |st| sc2.lock().unwrap().push(st));
    assert_eq!(&*seen2.lock().unwrap(), &[PermissionState::Denied]);
    test_reset_bridge();
}
