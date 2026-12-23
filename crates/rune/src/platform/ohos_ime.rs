//! Pure OpenHarmony soft-keyboard mapping and `RuntimeCore` snapshot for the NDK
//! `OH_InputMethodController` bridge (`ime_bridge.cpp` in the app template).
//!
//! No `inputmethod` NDK calls happen here: the host C++ bridge polls
//! [`fill_snapshot`] on the ArkUI UI thread and drives `OH_InputMethodProxy_*` itself
//! outside `g_mutex`, so IMF callbacks can never deadlock with Rust.

use crate::runtime::RuntimeCore;
use crate::{EnterKeyHint, InputMode};

/// Maximum UTF-16 code units carried in [`OhosImeSnapshot::text_utf16`].
pub const OHOS_IME_TEXT_CAP: usize = 4096;

/// Mirrors the C `RuneOhosImeSnapshot` struct in `ime_bridge.h` (layout must match).
#[doc(hidden)]
#[repr(C)]
pub struct OhosImeSnapshot {
    pub wants_keyboard: i32,
    pub input_type: i32,
    pub enter_key_type: i32,
    pub secure: i32,
    pub reset: i32,
    pub field_tap: i32,
    pub has_text: i32,
    pub sel_start: i32,
    pub sel_end: i32,
    pub caret_px: [f32; 4],
    pub text_len: usize,
    pub text_doc_start: usize,
    pub text_utf16: [u16; OHOS_IME_TEXT_CAP],
    pub composing: i32,
}

impl Default for OhosImeSnapshot {
    fn default() -> Self {
        Self {
            wants_keyboard: 0,
            input_type: 0,
            enter_key_type: 0,
            secure: 0,
            reset: 0,
            field_tap: 0,
            has_text: 0,
            sel_start: 0,
            sel_end: 0,
            caret_px: [0.0, 0.0, 1.0, 20.0],
            text_len: 0,
            text_doc_start: 0,
            text_utf16: [0u16; OHOS_IME_TEXT_CAP],
            composing: 0,
        }
    }
}

// `InputMethod_TextInputType` values from `inputmethod_types_capi.h`.
const TYPE_NONE: i32 = -1;
const TYPE_TEXT: i32 = 0;
const TYPE_MULTILINE: i32 = 1;
const TYPE_NUMBER: i32 = 2;
const TYPE_PHONE: i32 = 3;
const TYPE_EMAIL: i32 = 5;
const TYPE_URL: i32 = 6;
const TYPE_VISIBLE_PASSWORD: i32 = 7;
const TYPE_NUMBER_PASSWORD: i32 = 8;
const TYPE_NUMBER_DECIMAL: i32 = 12;

// `InputMethod_EnterKeyType` values from `inputmethod_types_capi.h`.
const ENTER_UNSPECIFIED: i32 = 0;
const ENTER_GO: i32 = 2;
const ENTER_SEARCH: i32 = 3;
const ENTER_SEND: i32 = 4;
const ENTER_NEXT: i32 = 5;
const ENTER_DONE: i32 = 6;
const ENTER_PREVIOUS: i32 = 7;
const ENTER_NEWLINE: i32 = 8;

/// Maps Rune's `InputMode` / `single_line` / `secure` to HarmonyOS `InputMethod_TextInputType`.
#[doc(hidden)]
pub const fn ohos_ime_input_type(mode: InputMode, single_line: bool, secure: bool) -> i32 {
    if matches!(mode, InputMode::None) {
        return TYPE_NONE;
    }
    if secure {
        return if matches!(mode, InputMode::Numeric) { TYPE_NUMBER_PASSWORD } else { TYPE_VISIBLE_PASSWORD };
    }
    match mode {
        InputMode::None => TYPE_NONE,
        InputMode::Email => TYPE_EMAIL,
        InputMode::Url => TYPE_URL,
        InputMode::Numeric => TYPE_NUMBER,
        InputMode::Decimal => TYPE_NUMBER_DECIMAL,
        InputMode::Tel => TYPE_PHONE,
        InputMode::Text | InputMode::Search => {
            if single_line { TYPE_TEXT } else { TYPE_MULTILINE }
        }
    }
}

/// Maps Rune's `EnterKeyHint` (and multiline newline preference) to `InputMethod_EnterKeyType`.
#[doc(hidden)]
pub const fn ohos_ime_enter_key_type(hint: Option<EnterKeyHint>, return_inserts_newline: bool) -> i32 {
    match hint {
        Some(EnterKeyHint::Enter) => ENTER_NEWLINE,
        Some(EnterKeyHint::Done) => ENTER_DONE,
        Some(EnterKeyHint::Go) => ENTER_GO,
        Some(EnterKeyHint::Next) => ENTER_NEXT,
        Some(EnterKeyHint::Previous) => ENTER_PREVIOUS,
        Some(EnterKeyHint::Search) => ENTER_SEARCH,
        Some(EnterKeyHint::Send) => ENTER_SEND,
        None => {
            if return_inserts_newline {
                ENTER_NEWLINE
            } else {
                ENTER_UNSPECIFIED
            }
        }
    }
}

/// Converts a UTF-16 code-unit offset in `s` to a UTF-8 byte offset, clamping a
/// mid-surrogate index to the start of that character and `> len` to `s.len()`.
#[cfg(test)]
#[doc(hidden)]
pub fn utf16_offset_to_byte(s: &str, mut u16_off: usize) -> usize {
    if u16_off == 0 {
        return 0;
    }
    for (i, ch) in s.char_indices() {
        let units = ch.len_utf16();
        if u16_off < units {
            return i;
        }
        u16_off -= units;
        if u16_off == 0 {
            return i + ch.len_utf8();
        }
    }
    s.len()
}

/// Samples `RuntimeCore` into `out`. Runs on the ArkUI UI thread; touches no OS handles.
#[doc(hidden)]
pub fn fill_snapshot(rt: &mut RuntimeCore, scale: f32, out: &mut OhosImeSnapshot) {
    #[cfg(not(feature = "text-edit"))]
    {
        let _ = rt;
        *out = OhosImeSnapshot::default();
    }
    #[cfg(feature = "text-edit")]
    fill_snapshot_text_edit(rt, scale, out);
}

#[cfg(feature = "text-edit")]
fn fill_snapshot_text_edit(rt: &mut RuntimeCore, scale: f32, out: &mut OhosImeSnapshot) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let input = rt.focused_editable_input();
    let secure = input.is_some_and(|(_, _, secure)| secure);
    let area_vp = if secure { None } else { rt.window_ime_area() };
    let wants = match input {
        Some((mode, _, _)) => mode != InputMode::None,
        None => area_vp.is_some(),
    };

    let out = &mut *out;
    out.wants_keyboard = i32::from(wants);
    out.secure = i32::from(secure);
    out.reset = i32::from(std::mem::take(&mut rt.edit.ime_reset));
    out.field_tap = i32::from(rt.take_field_tap());
    out.text_len = 0;
    out.text_doc_start = 0;
    out.has_text = 0;
    out.composing = 0;

    let mode = input.map_or(InputMode::Text, |(m, _, _)| m);
    let single_line = input.map_or(!rt.focused_editable_return_inserts_newline(), |(_, sl, _)| sl);
    out.input_type = ohos_ime_input_type(mode, single_line, secure);
    out.enter_key_type = ohos_ime_enter_key_type(
        rt.focused_editable_enter_key_hint(),
        rt.focused_editable_return_inserts_newline(),
    );
    if !wants {
        return;
    }

    out.caret_px = if let Some([x, y, w, h]) = area_vp {
        [x * scale, y * scale, w.max(1.0) * scale, h.max(1.0) * scale]
    } else if let Some([x0, y0, x1, y1]) = rt.focused_editable_bounds_px() {
        [x0 as f32, y0 as f32, (x1 - x0).max(1) as f32, (y1 - y0).max(1) as f32]
    } else {
        [0.0, 0.0, scale, 20.0 * scale]
    };

    if secure {
        return;
    }
    // `TextEdit::ime_text()` returns `None` while composing. Flag composition so the C++
    // bridge keeps the last committed text cache and does not echo selection changes back
    // into the IME mid-composition.
    if rt.focused_preedit().is_some() {
        out.composing = 1;
        return;
    }
    if let Some(t) = rt.ime_text() {
        out.text_doc_start = t.start;
        fill_text(&t.text, t.selection.start, t.selection.end, out);
    }
}

#[cfg(any(feature = "text-edit", test))]
fn fill_text(text: &str, sel_a: usize, sel_b: usize, out: &mut OhosImeSnapshot) {
    let sel_a = sel_a.min(text.len());
    let sel_b = sel_b.max(sel_a).min(text.len());
    let mut u16_len = 0usize;
    let mut s16 = 0usize;
    let mut e16 = 0usize;
    let mut placed_a = false;
    let mut placed_b = false;
    for (byte_i, ch) in text.char_indices() {
        if !placed_a && byte_i >= sel_a {
            s16 = u16_len;
            placed_a = true;
        }
        if !placed_b && byte_i >= sel_b {
            e16 = u16_len;
            placed_b = true;
        }
        let mut buf = [0u16; 2];
        let enc = ch.encode_utf16(&mut buf);
        if u16_len + enc.len() > OHOS_IME_TEXT_CAP {
            break;
        }
        out.text_utf16[u16_len..u16_len + enc.len()].copy_from_slice(enc);
        u16_len += enc.len();
    }
    if !placed_a {
        s16 = u16_len;
    }
    if !placed_b {
        e16 = u16_len;
    }
    out.text_utf16[u16_len..].fill(0);
    out.text_len = u16_len;
    out.sel_start = s16 as i32;
    out.sel_end = e16.max(s16) as i32;
    out.has_text = 1;
}

#[cfg(test)]
#[path = "ohos_ime_tests.rs"]
mod tests;
