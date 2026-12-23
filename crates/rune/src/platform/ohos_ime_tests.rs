use super::*;

#[test]
fn input_type_maps_modes_single_line_and_secure() {
    assert_eq!(ohos_ime_input_type(InputMode::None, true, false), -1);
    assert_eq!(ohos_ime_input_type(InputMode::Text, true, false), 0);
    assert_eq!(ohos_ime_input_type(InputMode::Text, false, false), 1);
    assert_eq!(ohos_ime_input_type(InputMode::Search, true, false), 0);
    assert_eq!(ohos_ime_input_type(InputMode::Email, true, false), 5);
    assert_eq!(ohos_ime_input_type(InputMode::Url, true, false), 6);
    assert_eq!(ohos_ime_input_type(InputMode::Numeric, true, false), 2);
    assert_eq!(ohos_ime_input_type(InputMode::Decimal, true, false), 12);
    assert_eq!(ohos_ime_input_type(InputMode::Tel, true, false), 3);
    assert_eq!(ohos_ime_input_type(InputMode::Text, true, true), 7);
    assert_eq!(ohos_ime_input_type(InputMode::Numeric, true, true), 8);
}

#[test]
fn enter_key_type_maps_hints_and_newline_default() {
    assert_eq!(ohos_ime_enter_key_type(None, true), 8);
    assert_eq!(ohos_ime_enter_key_type(None, false), 0);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Search), false), 3);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Done), true), 6);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Go), false), 2);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Send), false), 4);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Next), false), 5);
    assert_eq!(ohos_ime_enter_key_type(Some(EnterKeyHint::Previous), false), 7);
}

#[test]
fn utf16_offsets_handle_surrogate_pairs_and_bounds() {
    let s = "a🙂b中";
    assert_eq!(utf16_offset_to_byte(s, 0), 0);
    assert_eq!(utf16_offset_to_byte(s, 1), 1);
    assert_eq!(utf16_offset_to_byte(s, 2), 1);
    assert_eq!(utf16_offset_to_byte(s, 3), 5);
    assert_eq!(utf16_offset_to_byte(s, 4), 6);
    assert_eq!(utf16_offset_to_byte(s, 99), s.len());
}

#[test]
fn fill_text_writes_utf16_selection_and_clamps_capacity() {
    let mut out = OhosImeSnapshot::default();
    let text = "ab🙂中";
    fill_text(text, 2, 6, &mut out);
    assert_eq!(out.has_text, 1);
    assert_eq!(out.text_len, 5);
    let units = &out.text_utf16[..out.text_len];
    assert_eq!(String::from_utf16_lossy(units), text);
    assert_eq!((out.sel_start, out.sel_end), (2, 4));
}

#[test]
fn snapshot_default_is_not_composing_and_clears_length() {
    let snap = super::OhosImeSnapshot::default();
    assert_eq!(snap.composing, 0);
    assert_eq!(snap.text_len, 0);
    assert_eq!(snap.text_doc_start, 0);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn snapshot_c_abi_layout_matches_ime_bridge_h() {
    use core::mem::{offset_of, size_of};
    assert_eq!(offset_of!(OhosImeSnapshot, caret_px), 36);
    assert_eq!(offset_of!(OhosImeSnapshot, text_len), 56);
    assert_eq!(offset_of!(OhosImeSnapshot, text_doc_start), 64);
    assert_eq!(offset_of!(OhosImeSnapshot, text_utf16), 72);
    assert_eq!(offset_of!(OhosImeSnapshot, composing), 8264);
    assert_eq!(size_of::<OhosImeSnapshot>(), 8272);
}
