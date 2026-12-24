use super::{MicPermission, decode, encode, record_result};

#[test]
fn permission_codes_round_trip() {
    assert_eq!(decode(encode(MicPermission::Granted)), MicPermission::Granted);
    assert_eq!(decode(encode(MicPermission::Denied)), MicPermission::Denied);
    assert_eq!(decode(encode(MicPermission::Unknown)), MicPermission::Unknown);
    assert_eq!(decode(-99), MicPermission::Unknown);
}

#[test]
fn non_ohos_state_is_granted_and_request_succeeds() {
    assert_eq!(super::state(), MicPermission::Granted);
    assert!(super::request());
}

#[test]
fn record_result_transitions_raw_state() {
    record_result(true);
    assert_eq!(decode(super::STATE.load(std::sync::atomic::Ordering::Acquire)), MicPermission::Granted);
    record_result(false);
    assert_eq!(decode(super::STATE.load(std::sync::atomic::Ordering::Acquire)), MicPermission::Denied);
}
