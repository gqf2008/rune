#![allow(unsafe_code)]

//! Mapping Rune `Haptic` feedback onto OpenHarmony vibrator durations via NDK
//! `OH_Vibrator_PlayVibration` (`libohvibrator.z.so`, `ohos.permission.VIBRATE`).

use crate::{Haptic, HapticOutcome, ImpactStrength};

/// Vibrator duration in milliseconds for each semantic haptic kind.
pub(crate) const fn vibration_ms(haptic: Haptic) -> i32 {
    match haptic {
        Haptic::Selection => 12,
        Haptic::Impact(ImpactStrength::Light | ImpactStrength::Soft) => 16,
        Haptic::Impact(ImpactStrength::Medium | ImpactStrength::Rigid) => 24,
        Haptic::Impact(ImpactStrength::Heavy) => 32,
        Haptic::Notify(HapticOutcome::Success) => 24,
        Haptic::Notify(HapticOutcome::Warning) => 36,
        Haptic::Notify(HapticOutcome::Error) => 48,
    }
}

#[cfg(target_env = "ohos")]
mod imp {
    #[repr(C)]
    struct VibratorAttribute {
        vibrator_id: i32,
        usage: i32,
    }

    #[link(name = "ohvibrator.z")]
    unsafe extern "C" {
        fn OH_Vibrator_PlayVibration(duration: i32, attribute: VibratorAttribute) -> i32;
    }

    #[link(name = "hilog_ndk.z")]
    unsafe extern "C" {
        fn OH_LOG_Print(
            ty: u32,
            level: u32,
            domain: u32,
            tag: *const std::ffi::c_char,
            fmt: *const std::ffi::c_char,
            ...
        ) -> i32;
    }

    pub(super) fn log_batch(ms: i32, count: usize, rc: i32) {
        // LOG_APP = 0, LOG_INFO = 4; strings are static NUL-terminated literals.
        unsafe {
            OH_LOG_Print(
                0,
                4,
                0x5201,
                c"RuneHaptics".as_ptr(),
                c"play_batch count=%{public}d last_ms=%{public}d rc=%{public}d".as_ptr(),
                count as i32,
                ms,
                rc,
            );
        }
    }

    /// `VIBRATOR_USAGE_TOUCH` (5) from `sensors/vibrator_type.h`.
    pub(super) fn play_one(ms: i32) -> i32 {
        let attr = VibratorAttribute {
            vibrator_id: 0,
            usage: 5,
        };
        // SAFETY: plain C struct by value and duration in ms; no borrowed pointers.
        unsafe { OH_Vibrator_PlayVibration(ms, attr) }
    }
}

/// Plays up to four haptic events drained from one frame (UI thread); returns the last
/// native status code (`0` on success, negative when unsupported/denied). No-op off OHOS.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn play_batch(list: &[crate::Haptic]) -> i32 {
    #[cfg(target_env = "ohos")]
    {
        let mut last = 0;
        let mut last_ms = 0;
        let count = list.len().min(4);
        for h in list.iter().take(4) {
            last_ms = vibration_ms(*h);
            last = imp::play_one(last_ms);
        }
        if count > 0 {
            imp::log_batch(last_ms, count, last);
        }
        return last;
    }
    #[cfg(not(target_env = "ohos"))]
    {
        let _ = list;
        0
    }
}
