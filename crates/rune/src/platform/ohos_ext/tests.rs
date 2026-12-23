#![allow(unsafe_code)]

use super::{haptics, input, links, picker};
use crate::file_dialog::{FileDialogKind, FileDialogOptions, PhotoFilter, PhotoPickerOptions};
use crate::{Key, Modifier, Mods, PhysicalInput};
use rune_el::file_dialog::{DialogAnswer, DialogOutcome};
use std::sync::Mutex;

#[test]
fn key_tracker_maps_letters_shift_caps_and_repeat() {
    let mut kt = input::KeyTracker::default();
    let a = kt.process(2017, true).unwrap(); // KEY_A
    assert_eq!(a.base, Some('a'));
    assert!(matches!(a.key.as_ref().map(|k| &k.key), Some(Key::Text(t)) if t == "a"));
    assert!(matches!(
        a.input,
        PhysicalInput::Key {
            pressed: true,
            repeat: false,
            ..
        }
    ));
    let a_rep = kt.process(2017, true).unwrap();
    assert!(matches!(
        a_rep.input,
        PhysicalInput::Key { repeat: true, .. }
    ));
    let a_up = kt.process(2017, false).unwrap();
    assert!(matches!(
        a_up.input,
        PhysicalInput::Key {
            pressed: false,
            repeat: false,
            ..
        }
    ));
    assert!(kt.held_codes().is_empty());

    // ShiftLeft -> 'A' with consumed Shift, then release Shift.
    let sh = kt.process(2047, true).unwrap();
    assert_eq!(sh.logical_modifier, Some(Modifier::ShiftLeft));
    assert_eq!(kt.mods(), Mods::SHIFT);
    let a_sh = kt.process(2017, true).unwrap();
    assert!(matches!(a_sh.key.as_ref().map(|k| &k.key), Some(Key::Text(t)) if t == "A"));
    assert_eq!(a_sh.key.as_ref().map(|k| k.mods), Some(Mods::SHIFT));
    kt.process(2017, false).unwrap();
    kt.process(2047, false).unwrap();
    kt.release_all();
    assert!(kt.held_codes().is_empty());
    assert_eq!(kt.mods(), Mods::NONE);

    // CapsLock toggles letter case until toggled again.
    kt.process(2074, true).unwrap();
    kt.process(2074, false).unwrap();
    let cap = kt.process(2017, true).unwrap();
    assert!(matches!(cap.key.as_ref().map(|k| &k.key), Some(Key::Text(t)) if t == "A"));
    kt.process(2017, false).unwrap();
    kt.process(2074, true).unwrap();
    kt.process(2074, false).unwrap();
}

#[test]
fn key_tracker_ctrl_shortcuts_and_named_keys() {
    let mut kt = input::KeyTracker::default();
    kt.process(2072, true).unwrap(); // CTRL_LEFT
    let c = kt.process(2019, true).unwrap(); // KEY_C (2017 + 16 = 2019)
    assert!(matches!(
        c.key.as_ref().map(|k| &k.key),
        Some(Key::Command('c'))
    ));
    let mods = c.key.as_ref().unwrap().mods;
    assert!(mods.cmd && mods.ctrl);
    kt.process(2019, false).unwrap();
    kt.process(2072, false).unwrap();

    for (code, expect) in [
        (2054, Key::Enter),
        (2055, Key::Backspace),
        (2071, Key::Delete),
        (2070, Key::Escape),
        (2049, Key::Tab),
        (2012, Key::Up),
        (2015, Key::Right),
        (2081, Key::Home),
        (2082, Key::End),
        (2067, Key::ContextMenu),
        (2090, Key::Function(1)),
        (2101, Key::Function(12)),
    ] {
        let m = kt.process(code, true).unwrap();
        assert_eq!(&m.key.unwrap().key, &expect, "code {code}");
        kt.process(code, false).unwrap();
    }
    let punct = kt.process(2057, true).unwrap(); // MINUS
    assert_eq!(punct.base, Some('-'));
    kt.process(2047, true).unwrap();
    let under = kt.process(2057, true).unwrap();
    assert!(matches!(under.key.as_ref().map(|k| &k.key), Some(Key::Text(t)) if t == "_"));
    assert!(kt.process(99999, true).is_none());
}

#[test]
fn mouse_and_axis_mappings() {
    use crate::PointerButton;
    assert_eq!(input::pointer_button(1), PointerButton::Primary);
    assert_eq!(input::pointer_button(2), PointerButton::Secondary);
    assert_eq!(input::pointer_button(4), PointerButton::Middle);
    assert_eq!(input::pointer_button(8), PointerButton::Back);
    assert_eq!(input::pointer_button(16), PointerButton::Forward);
    assert_eq!(input::pointer_button(32), PointerButton::Other(32));
    let (dx, dy) = input::axis_wheel_delta(1.0, -2.0);
    assert!(
        dy < 0.0 && dx > 0.0,
        "wheel down scrolls content up: ({dx}, {dy})"
    );
    assert_eq!(input::axis_wheel_delta(f64::NAN, 0.0), (0.0, 0.0));
    assert_eq!(input::MOUSE_PRESS, 1);
    assert_eq!(input::MOUSE_RELEASE, 2);
    assert_eq!(input::MOUSE_MOVE, 3);
}

#[test]
fn haptic_durations_are_positive_and_ordered() {
    use crate::{Haptic, HapticOutcome, ImpactStrength};
    let sel = haptics::vibration_ms(Haptic::Selection);
    let heavy = haptics::vibration_ms(Haptic::Impact(ImpactStrength::Heavy));
    let err = haptics::vibration_ms(Haptic::Notify(HapticOutcome::Error));
    assert!(sel > 0 && sel < heavy && heavy < err);
}

static LAST_OPENED: Mutex<Option<Vec<u8>>> = Mutex::new(None);

extern "C" fn fake_open_url(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len == 0 {
        return -1;
    }
    // SAFETY: test passes valid slice pointer and length.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    *LAST_OPENED.lock().unwrap() = Some(bytes);
    0
}

#[test]
fn open_url_bridge_calls_registered_callback() {
    links::set_open_url_callback(fake_open_url as *const () as usize);
    links::open_external_url("https://example.com/docs").unwrap();
    let got = LAST_OPENED.lock().unwrap().take().unwrap();
    assert_eq!(&got, b"https://example.com/docs");
}

#[test]
fn incoming_url_sanitization_rejects_bad_urls() {
    assert!(links::receive_incoming_url(
        "https://example.com/oauth?code=1"
    ));
    assert!(links::receive_incoming_url("runeapp://chat/general"));
    assert!(!links::receive_incoming_url(""));
    assert!(!links::receive_incoming_url("//schemeless.example"));
    assert!(!links::receive_incoming_url("http://exa mple.com"));
    assert!(!links::receive_incoming_url("123:badscheme"));
    assert!(!links::receive_incoming_url("http://bad\ncontrol"));
}

#[test]
fn picker_request_json_escapes_strings() {
    let mut opts = FileDialogOptions::default();
    opts.title = "Save \"report\"\nfile".to_owned();
    opts.file_name = Some("report.txt".to_owned());
    opts.filters = vec![("Text".to_owned(), vec!["txt".to_owned(), "md".to_owned()])];
    let j = picker::file_request_json(7, FileDialogKind::Save, false, &opts);
    assert!(j.contains("\"kind\":\"save\""));
    assert!(j.contains("\\\"report\\\"\\nfile"));
    assert!(j.contains("\"exts\":[\"txt\",\"md\"]"));

    let mut popts = PhotoPickerOptions::default();
    popts.filter = PhotoFilter::ImagesAndVideos;
    popts.selection_limit = std::num::NonZeroUsize::new(4);
    let pj = picker::photo_request_json(9, &popts);
    assert!(pj.contains("\"kind\":\"photo\""));
    assert!(pj.contains("\"maxSelect\":4"));
    assert!(pj.contains("\"filter\":\"images-and-videos\""));
}

fn handle_paths(out: DialogOutcome) -> Vec<std::path::PathBuf> {
    match out {
        Ok(DialogAnswer::Handles(Some(handles))) => handles
            .into_iter()
            .map(|h| h.path().unwrap().to_path_buf())
            .collect(),
        other => panic!("expected handles, got {other:?}"),
    }
}

#[test]
fn picker_outcome_parses_paths_cancel_and_errors() {
    let j = "{\"paths\":[\"/data/storage/el2/base/cache/a.txt\",\"/proc/self/fd/42\"]}";
    let paths = handle_paths(picker::outcome_from_result(j));
    assert_eq!(paths.len(), 2);
    assert_eq!(paths[1].to_str().unwrap(), "/proc/self/fd/42");

    let unicode = "{\"paths\":[\"\\u0041\\uD83D\\uDE80.txt\"]}";
    let u_paths = handle_paths(picker::outcome_from_result(unicode));
    assert_eq!(u_paths[0].to_str().unwrap(), "A🚀.txt");

    assert!(matches!(
        picker::outcome_from_result("{\"paths\":[]}"),
        Ok(DialogAnswer::Handles(None))
    ));
    assert!(matches!(
        picker::outcome_from_result("{\"cancelled\":true}"),
        Ok(DialogAnswer::Handles(None))
    ));
    assert!(matches!(
        picker::outcome_from_result("{}"),
        Ok(DialogAnswer::Handles(None))
    ));

    let err = picker::outcome_from_result("{\"error\":\"copy failed\"}");
    assert!(matches!(err, Err(e) if e.0 == "copy failed"));
    assert!(matches!(picker::outcome_from_result("not json"), Err(_)));
    assert!(matches!(
        picker::outcome_from_result("{\"paths\":[1,2]}"),
        Ok(DialogAnswer::Handles(None))
    ));
}

static PRESENT_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
extern "C" fn fake_present(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len == 0 {
        return -1;
    }
    PRESENT_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    0
}

#[test]
fn picker_present_callback_roundtrip() {
    picker::set_present_callback(fake_present as *const () as usize);
    assert!(picker::present_request("{\"id\":2}"));
    assert!(PRESENT_COUNT.load(std::sync::atomic::Ordering::Relaxed) >= 1);
    assert!(matches!(picker::unavailable_dialog_outcome(), Err(_)));
}
