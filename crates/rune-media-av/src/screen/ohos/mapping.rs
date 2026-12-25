//! Pure target/error/format mapping helpers for OpenHarmony screen capture (unit-testable on host).

use crate::screen::{ScreenCaptureError, ScreenTarget};

pub(super) const MODE_HOME_SCREEN: i32 = 0;
pub(super) const MODE_SPECIFIED_SCREEN: i32 = 1;

pub(super) const ERR_OK: i32 = 0;
pub(super) const ERR_NO_MEMORY: i32 = 1;
pub(super) const ERR_OPERATE_NOT_PERMIT: i32 = 2;
pub(super) const ERR_INVALID_VAL: i32 = 3;
pub(super) const ERR_INVALID_STATE: i32 = 8;
pub(super) const ERR_UNSUPPORT: i32 = 9;

/// `OH_NativeBuffer_Format` 4-byte RGB family values from `native_buffer.h`.
pub(super) fn bgra_swap_flag(format: i32) -> Option<bool> {
    match format {
        20 | 19 => Some(true),   // BGRA_8888, BGRX_8888
        12 | 11 => Some(false),  // RGBA_8888, RGBX_8888
        _ => None,
    }
}

/// Builds `(capture_mode, display_id, default_display_id)` for a capture target.
pub(super) fn resolve_mode(target: &ScreenTarget) -> Result<(i32, u64, bool), ScreenCaptureError> {
    match target {
        ScreenTarget::SystemPicker => Ok((MODE_HOME_SCREEN, 0, false)),
        ScreenTarget::Source(id) => {
            if let Some(rest) = id.strip_prefix("display:") {
                let display_id = rest.trim().parse::<u64>().map_err(|_| {
                    ScreenCaptureError::SourceNotFound(format!("invalid display target id '{id}'"))
                })?;
                Ok((MODE_SPECIFIED_SCREEN, display_id, true))
            } else {
                Err(ScreenCaptureError::SourceNotFound(format!(
                    "unknown screen source id '{id}'"
                )))
            }
        }
    }
}

/// Filters window numbers into valid non-negative `i32` content-filter IDs, deduplicated.
pub(super) fn plan_window_exclusions(window_numbers: &[u32]) -> Vec<i32> {
    let mut out = Vec::with_capacity(window_numbers.len());
    for &num in window_numbers {
        if let Ok(id) = i32::try_from(num)
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

/// Pure error mapper from `OH_AVSCREEN_CAPTURE_ErrCode`.
pub(super) fn map_err_code(code: i32, context: &str) -> ScreenCaptureError {
    match code {
        ERR_OK => ScreenCaptureError::Backend(format!("{context} succeeded unexpectedly")),
        ERR_NO_MEMORY => ScreenCaptureError::Backend(format!("out of memory during {context}")),
        ERR_OPERATE_NOT_PERMIT => ScreenCaptureError::PermissionDenied(format!(
            "screen capture permission not granted during {context}"
        )),
        ERR_INVALID_VAL => {
            ScreenCaptureError::InvalidConfig(format!("invalid parameter during {context}"))
        }
        ERR_UNSUPPORT => ScreenCaptureError::Unsupported(format!("unsupported during {context}")),
        _ => ScreenCaptureError::Backend(format!("screen capture {context} failed (code {code})")),
    }
}

/// State machine decision for `OH_AVScreenCaptureStateCode` transitions delivered asynchronously.
pub(super) enum StateAction {
    Ignore,
    StoppedCleanly,
    Failed(ScreenCaptureError),
}

pub(super) fn state_action(code: i32) -> StateAction {
    match code {
        1 => StateAction::Failed(ScreenCaptureError::Cancelled(
            "screen capture picker was cancelled".into(),
        )),
        2 | 10 => StateAction::Failed(ScreenCaptureError::Cancelled(
            "screen capture stopped by user".into(),
        )),
        3 => StateAction::Failed(ScreenCaptureError::Cancelled(
            "screen capture interrupted by another screen capture".into(),
        )),
        4 => StateAction::StoppedCleanly,
        _ => StateAction::Ignore,
    }
}
