use super::mapping::{
    ERR_OPERATE_NOT_PERMIT, MODE_HOME_SCREEN, MODE_SPECIFIED_SCREEN, StateAction, bgra_swap_flag,
    map_err_code, plan_window_exclusions, resolve_mode, state_action,
};
use crate::screen::{ScreenCaptureError, ScreenTarget};

#[test]
fn target_mode_mapping_handles_picker_and_display_sources() {
    assert_eq!(resolve_mode(&ScreenTarget::SystemPicker), Ok((MODE_HOME_SCREEN, 0, false)));
    assert_eq!(
        resolve_mode(&ScreenTarget::source("display:42")),
        Ok((MODE_SPECIFIED_SCREEN, 42, true))
    );
    assert!(resolve_mode(&ScreenTarget::source("window:7")).is_err());
    assert!(resolve_mode(&ScreenTarget::source("display:abc")).is_err());
}

#[test]
fn exclusion_filtering_dedupes_and_drops_overflow() {
    assert_eq!(plan_window_exclusions(&[3, 7, 3, u32::MAX, 0]), vec![3, 7, 0]);
    assert!(plan_window_exclusions(&[]).is_empty());
}

#[test]
fn error_and_state_codes_map_to_expected_variants() {
    assert!(matches!(map_err_code(ERR_OPERATE_NOT_PERMIT, "start"), ScreenCaptureError::PermissionDenied(_)));
    assert!(matches!(map_err_code(99, "start"), ScreenCaptureError::Backend(_)));
    assert!(matches!(state_action(1), StateAction::Failed(ScreenCaptureError::Cancelled(_))));
    assert!(matches!(state_action(2), StateAction::Failed(ScreenCaptureError::Cancelled(_))));
    assert!(matches!(state_action(4), StateAction::StoppedCleanly));
    assert!(matches!(state_action(0), StateAction::Ignore));
    assert_eq!(bgra_swap_flag(20), Some(true));
    assert_eq!(bgra_swap_flag(12), Some(false));
    assert_eq!(bgra_swap_flag(24), None);
}
