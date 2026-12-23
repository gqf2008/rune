#![allow(unsafe_code)]

//! OpenHarmony deep-link ingress (`EntryAbility` `want.uri` -> `App::on_open_url`) and egress
//! (`Tx::open_url` -> ArkTS `UIAbilityContext.openLink`).

use std::sync::OnceLock;

static OPEN_URL_CB: OnceLock<usize> = OnceLock::new();

/// Registers the C++ `extern "C" fn(const uint8_t*, size_t) -> int32_t` URL opener (first wins).
pub fn set_open_url_callback(cb: usize) {
    if cb != 0 {
        OPEN_URL_CB.get_or_init(|| cb);
    }
}

/// Opens a URL via the registered ArkTS `context.openLink` bridge.
pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    let Some(&addr) = OPEN_URL_CB.get() else {
        return Err("OpenHarmony URL bridge callback is not registered".to_owned());
    };
    // SAFETY: registered from C++ as an `extern "C" fn(*const u8, usize) -> i32` function pointer.
    let f: extern "C" fn(*const u8, usize) -> i32 = unsafe { std::mem::transmute(addr) };
    let rc = f(url.as_ptr(), url.len());
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("OHOS openLink failed ({rc})"))
    }
}

/// Sanitizes and delivers an incoming `want.uri` URL to `App::on_open_url` sinks. Returns `true`
/// when the URL passed validation and was delivered or buffered.
pub(crate) fn receive_incoming_url(raw: &str) -> bool {
    let Some(url) = crate::open_url::incoming::sanitize_incoming_url(raw) else {
        return false;
    };
    crate::open_url::incoming::receive(url);
    true
}
