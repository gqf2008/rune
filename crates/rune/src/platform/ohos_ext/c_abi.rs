//! C ABI surface called by the OHOS C++ bridge (`libentry.so`) on the ArkUI UI thread. Thin
//! wrappers around `OhosLayerHost` methods and `ohos_ext` services with panic and reentry guards.

#![allow(unsafe_code)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::platform::ohos::{wake_ohos_host_now, with_ohos_host};
use crate::platform::ohos_ext::{links, picker};

const OK: i32 = 0;
const ERR_NO_HOST: i32 = -6;

/// # Safety
/// Must be called on the ArkUI UI thread (`code` is an OHOS `OH_NativeXComponent_KeyCode`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_key_event(code: i32, pressed: i32) -> i32 {
    let ok = catch_unwind(AssertUnwindSafe(|| {
        with_ohos_host(|host| host.physical_key(code, pressed != 0))
    }))
    .ok()
    .flatten()
    .unwrap_or(false);
    if ok {
        wake_ohos_host_now();
        OK
    } else {
        ERR_NO_HOST
    }
}

/// Delivers a committed system back gesture to the running app's `on_back_gesture` handlers.
/// Returns `1` when the app consumed it (system back should not background the app), `0` when
/// unhandled (or no host is attached).
///
/// # Safety
/// Must be called on the ArkUI UI thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_back_pressed() -> i32 {
    let handled = catch_unwind(AssertUnwindSafe(|| {
        with_ohos_host(|host| host.back_pressed())
    }))
    .ok()
    .flatten()
    .unwrap_or(false);
    if handled {
        wake_ohos_host_now();
        1
    } else {
        0
    }
}

/// # Safety
/// Must be called on the ArkUI UI thread; `x` and `y` are viewport points relative to XComponent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_mouse_event(action: i32, button: i32, x: f32, y: f32) -> i32 {
    let dispatched = catch_unwind(AssertUnwindSafe(|| {
        with_ohos_host(|host| {
            host.mouse_event(action, button, x, y);
            true
        })
        .unwrap_or(false)
    }))
    .unwrap_or(false);
    if dispatched {
        wake_ohos_host_now();
        OK
    } else {
        ERR_NO_HOST
    }
}

/// # Safety
/// Must be called on the ArkUI UI thread; `x`/`y` in viewport points, axis values in steps.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_axis_event(
    x: f32,
    y: f32,
    vertical: f64,
    horizontal: f64,
) -> i32 {
    let dispatched = catch_unwind(AssertUnwindSafe(|| {
        with_ohos_host(|host| {
            host.axis_event(x, y, vertical, horizontal);
            true
        })
        .unwrap_or(false)
    }))
    .unwrap_or(false);
    if dispatched {
        wake_ohos_host_now();
        OK
    } else {
        ERR_NO_HOST
    }
}

/// Registers the C++ `extern "C" fn(*const u8, usize) -> i32` callback opening a system URL.
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_set_open_url_callback(cb: usize) {
    links::set_open_url_callback(cb);
}

/// Wakes the OpenHarmony host loop so the next frame picks up an asynchronous completion
/// queued by the app's own native bridge.
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_wake_host() {
    wake_ohos_host_now();
}

/// Registers the C++ `extern "C" fn(*const u8, usize) -> i32` callback presenting a file/photo picker.
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_set_file_dialog_callback(cb: usize) {
    picker::set_present_callback(cb);
}

/// Delivers an incoming `want.uri` string from ArkTS `EntryAbility` to `App::on_open_url`.
///
/// # Safety
/// `utf8` must point to `len` readable bytes. UI thread only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_open_url_incoming(utf8: *const u8, len: usize) -> i32 {
    if utf8.is_null() {
        return -1;
    }
    // SAFETY: caller guarantees `utf8` is readable for `len` bytes.
    let slice = unsafe { std::slice::from_raw_parts(utf8, len) };
    let Ok(text) = std::str::from_utf8(slice) else {
        return -1;
    };
    let accepted =
        catch_unwind(AssertUnwindSafe(|| links::receive_incoming_url(text))).unwrap_or(false);
    if accepted {
        wake_ohos_host_now();
        OK
    } else {
        -2
    }
}

/// Completes a previously presented file/photo picker request on the UI thread.
///
/// # Safety
/// `utf8` must point to `len` readable UTF-8 bytes. UI thread only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rune_ohos_file_dialog_complete(
    id: u64,
    utf8: *const u8,
    len: usize,
) -> i32 {
    if utf8.is_null() {
        return -1;
    }
    // SAFETY: caller guarantees `utf8` is readable for `len` bytes.
    let slice = unsafe { std::slice::from_raw_parts(utf8, len) };
    let Ok(text) = std::str::from_utf8(slice) else {
        return -1;
    };
    let outcome = picker::outcome_from_result(text);
    let answered = catch_unwind(AssertUnwindSafe(|| {
        with_ohos_host(|host| {
            host.with_rt_core_mut(|rt| rt.answer_file_dialog(id, outcome));
            true
        })
        .unwrap_or(false)
    }))
    .unwrap_or(false);
    if answered {
        wake_ohos_host_now();
        OK
    } else {
        ERR_NO_HOST
    }
}
