#![allow(unsafe_code)] // C ABI callbacks between libentry.so and Rune
//! OpenHarmony microphone runtime permission state (`ohos.permission.MICROPHONE`).
//!
//! On OpenHarmony, `request()` dispatches the ArkTS host-services prompt through the C++ host
//! bridge. The system dialog answers asynchronously via
//! [`rune_ohos_mic_permission_result`], which updates [`state`] and wakes the host window loop.
//! On non-OpenHarmony targets microphone access is negotiated when opening an audio input stream
//! (e.g. WASAPI / CoreAudio), so `state()` reports [`MicPermission::Granted`] and `request()` is a
//! no-op returning `true`.

#[cfg(any(target_env = "ohos", test))]
use std::sync::atomic::{AtomicI32, Ordering};
#[cfg(target_env = "ohos")]
use std::sync::atomic::AtomicUsize;

/// Runtime microphone permission status known to Rune's OpenHarmony host bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicPermission {
    /// Not requested yet (or prompt in flight).
    Unknown,
    /// User granted microphone access.
    Granted,
    /// User denied microphone access.
    Denied,
}

#[cfg(any(target_env = "ohos", test))]
const RAW_UNKNOWN: i32 = 0;
#[cfg(any(target_env = "ohos", test))]
const RAW_GRANTED: i32 = 1;
#[cfg(any(target_env = "ohos", test))]
const RAW_DENIED: i32 = 2;

#[cfg(any(target_env = "ohos", test))]
static STATE: AtomicI32 = AtomicI32::new(RAW_UNKNOWN);
#[cfg(target_env = "ohos")]
static REQUEST_CB: AtomicUsize = AtomicUsize::new(0);

#[cfg(any(target_env = "ohos", test))]
fn decode(raw: i32) -> MicPermission {
    match raw {
        RAW_GRANTED => MicPermission::Granted,
        RAW_DENIED => MicPermission::Denied,
        _ => MicPermission::Unknown,
    }
}

#[cfg(any(target_env = "ohos", test))]
fn encode(p: MicPermission) -> i32 {
    match p {
        MicPermission::Granted => RAW_GRANTED,
        MicPermission::Denied => RAW_DENIED,
        MicPermission::Unknown => RAW_UNKNOWN,
    }
}

/// Current cached microphone permission state. On OpenHarmony `state()` is `Unknown` until a
/// grant/denial result arrives from ArkTS (or `request()` completes synchronously when access was
/// already granted).
pub fn state() -> MicPermission {
    #[cfg(target_env = "ohos")]
    {
        decode(STATE.load(Ordering::Acquire))
    }
    #[cfg(not(target_env = "ohos"))]
    {
        MicPermission::Granted
    }
}

/// Requests microphone permission from the user.
///
/// Returns `true` when access is already granted or a prompt was dispatched to the OS. Callers
/// should check `state()` right after calling (the grant may complete synchronously) and observe
/// `state()` from `poll` while it stays `Unknown` for asynchronous dialog completion.
pub fn request() -> bool {
    #[cfg(not(target_env = "ohos"))]
    {
        return true;
    }
    #[cfg(target_env = "ohos")]
    {
        if state() == MicPermission::Granted {
            return true;
        }
        let addr = REQUEST_CB.load(Ordering::Acquire);
        if addr == 0 {
            return false;
        }
        // SAFETY: registered from C++ `libentry.so` as `extern "C" fn() -> int32_t`.
        let cb: extern "C" fn() -> i32 = unsafe { std::mem::transmute(addr) };
        cb() == 1
    }
}

#[cfg(any(target_env = "ohos", test))]
fn record_result(granted: bool) {
    let next = if granted { MicPermission::Granted } else { MicPermission::Denied };
    STATE.store(encode(next), Ordering::Release);
}

/// Registers the C++ host bridge callback `extern "C" fn() -> i32` that presents the permission UI.
#[cfg(target_env = "ohos")]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_mic_set_permission_callback(cb: usize) {
    if cb != 0 {
        REQUEST_CB.store(cb, Ordering::Release);
    }
}

/// Called by C++ `libentry.so` from `NativeBridge.completeMicrophonePermission` on the UI thread.
///
/// # Safety
/// Safe to call with a 0/1 `granted` flag; must be called on the thread with ArkUI host context.
#[cfg(target_env = "ohos")]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_mic_permission_result(granted: i32) {
    record_result(granted == 1);
    crate::platform::ohos::wake_ohos_host_now();
}

#[cfg(test)]
#[path = "mic_permission_tests.rs"]
mod tests;
