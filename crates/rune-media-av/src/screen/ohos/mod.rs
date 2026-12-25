//! OpenHarmony AVScreenCapture NDK screen capture backend (`libnative_avscreen_capture.so`).
//!
//! Uses the OS-owned consent/picker flow ([`ScreenPickerKind::SystemOwned`]): starting capture
//! presents HarmonyOS's system screen-share consent dialog, microphone capture is explicitly
//! disabled, video arrives as `OH_VIDEO_SOURCE_SURFACE_RGBA` native buffers, and frames are packed
//! into pooled BGRA planes pushed into [`NativeSurface`](crate::NativeSurface).
//! `exclude_window_numbers` are applied via `ContentFilter` + `OH_AVScreenCapture_ExcludeContent`.
//! `exclude_self` is not applied (same limitation as the Linux ScreenCast portal).

mod mapping;

#[cfg(target_env = "ohos")]
#[allow(unsafe_code)]
mod ffi;

#[cfg(target_env = "ohos")]
#[allow(unsafe_code)]
mod session;

#[cfg(target_env = "ohos")]
pub(in crate::screen) use session::{
    IS_SUPPORTED, PICKER_KIND, list, permission, request_permission, start, thumbnail, OhosSession,
};

#[cfg(test)]
mod tests;
