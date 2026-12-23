#![allow(unsafe_code)]

//! OpenHarmony system clipboard backend over the ArkTS `pasteboard` bridge.
//!
//! The native clipboard worker thread (`worker.rs`) never touches NAPI or ArkTS directly:
//! it calls narrow C function pointers registered by the OHOS C++ bridge (`libentry.so`),
//! which marshal each request onto the ArkUI UI thread's libuv loop and block the worker on
//! a bounded condition-variable wait while ArkTS runs synchronous `pasteboard` calls
//! (`setDataSync` / `getDataSync` / `clearDataSync`). `revision()` reads a lock-free atomic
//! counter bumped by the ArkTS `on('update')` observer and local writes.

use std::sync::OnceLock;

use rune_core::zeroize::Zeroizing;

use super::backend::Backend;
use super::{ClipboardContent, ClipboardWrite};

const MAX_READ_BYTES: usize = 4 * 1024 * 1024;

/// Function table supplied by the OHOS C++ host (`extern "C"`, safe to call off-thread).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OhosClipboardCbs {
    /// Write plain text (and optional HTML when `html_len > 0`) to the system clipboard.
    /// `secret != 0` marks a sensitive copy. Returns 0 on success, negative on failure.
    pub write_text: extern "C" fn(*const u8, usize, *const u8, usize, i32) -> i32,
    /// Copy up to `cap` UTF-8 bytes of clipboard plain text into `out`; returns byte count,
    /// `0` when empty, or `-1` on bridge failure/timeout.
    pub read_text: extern "C" fn(*mut u8, usize) -> isize,
    /// Clear system clipboard contents; returns 0 on success.
    pub clear: extern "C" fn() -> i32,
    /// Monotonic clipboard change counter (never blocks).
    pub revision: extern "C" fn() -> u64,
    /// Non-zero when the bridge is live and connected to ArkTS pasteboard services.
    pub available: extern "C" fn() -> i32,
}

static HOOKS: OnceLock<OhosClipboardCbs> = OnceLock::new();

/// Registers the process-wide OHOS clipboard bridge (first registration wins).
pub fn register_hooks(hooks: OhosClipboardCbs) {
    HOOKS.set(hooks).ok();
}

#[doc(hidden)]
#[unsafe(no_mangle)]
pub extern "C" fn rune_ohos_clipboard_register_hooks(hooks: *const OhosClipboardCbs) -> i32 {
    if hooks.is_null() {
        return -1;
    }
    // SAFETY: non-null pointer validated above; `#[repr(C)]` table layout matches C++.
    let copy = unsafe { *hooks };
    register_hooks(copy);
    0
}

#[cfg_attr(all(test, not(target_env = "ohos")), allow(dead_code))]
pub(super) fn open() -> Option<OhosBoard> {
    let h = HOOKS.get()?;
    if (h.available)() != 0 {
        Some(OhosBoard)
    } else {
        None
    }
}

#[cfg_attr(all(test, not(target_env = "ohos")), allow(dead_code))]
pub(super) fn revision() -> Option<u64> {
    let h = HOOKS.get()?;
    Some((h.revision)())
}

enum OhosForm {
    Text(String),
    Html { text: String, html: String },
    Unsupported(&'static str),
}

fn plan_form(copy: &ClipboardWrite) -> OhosForm {
    let text = copy.content.text();
    if let Some(html) = copy.content.html() {
        if !html.is_empty() {
            return OhosForm::Html {
                text: text.to_owned(),
                html: html.to_owned(),
            };
        }
    }
    if !text.is_empty() {
        return OhosForm::Text(text.to_owned());
    }
    if copy.content.image().is_some() {
        return OhosForm::Unsupported("OHOS clipboard image copy is not supported yet");
    }
    OhosForm::Text(String::new())
}

pub(super) struct OhosBoard;

impl Backend for OhosBoard {
    fn write(&mut self, copy: &ClipboardWrite) -> Result<(), String> {
        let h = HOOKS
            .get()
            .ok_or_else(|| "OHOS clipboard bridge unavailable".to_owned())?;
        let secret = i32::from(copy.is_secret());
        match plan_form(copy) {
            OhosForm::Text(text) => {
                let rc = (h.write_text)(text.as_ptr(), text.len(), std::ptr::null(), 0, secret);
                if rc == 0 {
                    Ok(())
                } else {
                    Err(format!("OHOS clipboard write failed ({rc})"))
                }
            }
            OhosForm::Html { text, html } => {
                let rc =
                    (h.write_text)(text.as_ptr(), text.len(), html.as_ptr(), html.len(), secret);
                if rc == 0 {
                    Ok(())
                } else {
                    Err(format!("OHOS HTML clipboard write failed ({rc})"))
                }
            }
            OhosForm::Unsupported(msg) => Err(msg.to_owned()),
        }
    }

    fn text(&mut self) -> Option<Zeroizing<String>> {
        self.read_string().map(Zeroizing::new)
    }

    fn content(&mut self, _all: bool) -> Option<ClipboardContent> {
        self.read_string().map(ClipboardContent::new)
    }

    fn primary_text(&mut self) -> Option<String> {
        self.read_string()
    }

    fn revision(&self) -> Option<u64> {
        revision()
    }

    fn clear(&mut self) -> Result<(), String> {
        let h = HOOKS
            .get()
            .ok_or_else(|| "OHOS clipboard bridge unavailable".to_owned())?;
        let rc = (h.clear)();
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("OHOS clipboard clear failed ({rc})"))
        }
    }
}

impl OhosBoard {
    fn read_string(&mut self) -> Option<String> {
        let h = HOOKS.get()?;
        let mut buf = vec![0u8; MAX_READ_BYTES];
        let n = (h.read_text)(buf.as_mut_ptr(), buf.len());
        if n < 0 {
            return None;
        }
        let n = (n as usize).min(buf.len());
        String::from_utf8(buf[..n].to_vec()).ok()
    }
}

#[cfg(test)]
#[path = "ohos_tests.rs"]
mod tests;
