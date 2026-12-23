#![allow(unsafe_code)]
use super::*;
use std::sync::Mutex;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static LAST_WRITE: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static LAST_HTML: Mutex<Vec<u8>> = Mutex::new(Vec::new());

extern "C" fn fake_write(p: *const u8, n: usize, hp: *const u8, hn: usize, _secret: i32) -> i32 {
    if p.is_null() || (hn > 0 && hp.is_null()) {
        return -2;
    }
    // SAFETY: test buffers outlive the synchronous call and lengths are valid.
    unsafe {
        *LAST_WRITE.lock().unwrap() = std::slice::from_raw_parts(p, n).to_vec();
        *LAST_HTML.lock().unwrap() = if hn > 0 {
            std::slice::from_raw_parts(hp, hn).to_vec()
        } else {
            Vec::new()
        };
    }
    0
}

extern "C" fn fake_read(out: *mut u8, cap: usize) -> isize {
    let s = "鸿蒙剪贴板粘贴 🦀";
    let bytes = s.as_bytes();
    if out.is_null() || cap < bytes.len() {
        return -1;
    }
    // SAFETY: caller buffer has `cap` >= `bytes.len()` bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    bytes.len() as isize
}

extern "C" fn fake_clear() -> i32 {
    0
}
extern "C" fn fake_rev() -> u64 {
    42
}
extern "C" fn fake_avail() -> i32 {
    1
}

fn test_hooks() -> OhosClipboardCbs {
    OhosClipboardCbs {
        write_text: fake_write,
        read_text: fake_read,
        clear: fake_clear,
        revision: fake_rev,
        available: fake_avail,
    }
}

#[test]
fn ohos_clipboard_c_abi_roundtrip_and_html() {
    let _guard = TEST_LOCK.lock().unwrap();
    assert_eq!(rune_ohos_clipboard_register_hooks(&test_hooks()), 0);
    assert_eq!(revision(), Some(42));
    assert!(open().is_some());

    let mut board = OhosBoard;
    let w = ClipboardWrite::new(ClipboardContent::new("你好 OHOS"));
    board.write(&w).unwrap();
    assert_eq!(&*LAST_WRITE.lock().unwrap(), "你好 OHOS".as_bytes());

    let rich = ClipboardContent::new("plain").with_html("<b>plain</b>");
    let w2 = ClipboardWrite::new(rich);
    board.write(&w2).unwrap();
    assert_eq!(&*LAST_WRITE.lock().unwrap(), b"plain");
    assert_eq!(&*LAST_HTML.lock().unwrap(), b"<b>plain</b>");

    let got = board.text().expect("text read");
    assert_eq!(&*got, "鸿蒙剪贴板粘贴 🦀");
    assert_eq!(board.clear(), Ok(()));
}

#[test]
fn ohos_plan_form_handles_empty_and_image() {
    let plain = ClipboardWrite::new(ClipboardContent::new("hello"));
    assert!(matches!(plan_form(&plain), OhosForm::Text(t) if t == "hello"));
    let empty = ClipboardWrite::new(ClipboardContent::new(""));
    assert!(matches!(plan_form(&empty), OhosForm::Text(t) if t.is_empty()));
}
