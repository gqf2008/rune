#![allow(unsafe_code)]

use std::sync::{Mutex, Once, OnceLock};

use super::*;

extern "C" fn fake_enabled() -> i32 {
    1
}
extern "C" fn fake_post(_p: *const u8, _l: usize) -> i32 {
    1
}

#[test]
fn post_json_and_numeric_id_and_cancel_roundtrip() {
    assert_eq!(
        notification_num_id("rune-test"),
        notification_num_id("rune-test")
    );
    assert!(notification_num_id("rune-test") >= 0);
    assert_ne!(
        notification_num_id("rune-test"),
        notification_num_id("rune-test-2")
    );

    let n = Notification::new("rune-test", "标题 \"引号\"\n第二行")
        .body("正文 🦀")
        .group("chat")
        .sound(true)
        .info("url", "rune://theme/light");
    let json = post_json(&n);
    assert!(json.contains("\"numId\":"));
    assert!(json.contains("\"slot\":1"));
    let parsed = parse_root(&json).expect("valid post json");
    assert_eq!(
        parsed.get("title").and_then(JVal::as_str),
        Some("标题 \"引号\"\n第二行")
    );
    assert_eq!(parsed.get("group").and_then(JVal::as_str), Some("chat"));
    assert_eq!(
        parsed.get("openUrl").and_then(JVal::as_str),
        Some("rune://theme/light")
    );
    let click_str = parsed.get("clickJson").and_then(JVal::as_str).unwrap();
    let click = parse_click_json(click_str).unwrap();
    assert_eq!(click.id, "rune-test");
    assert_eq!(click.get("url"), Some("rune://theme/light"));

    let cancel = cancel_ids_json(&["rune-test", "rune-test-2"]);
    let cval = parse_root(&cancel).unwrap();
    assert!(matches!(cval, JVal::Arr(ref v) if v.len() == 2));

    let silent = Notification::new("s", "t").urgency(crate::Urgency::Low);
    assert!(post_json(&silent).contains("\"slot\":2"));
}

#[test]
fn delivered_and_click_parsers_handle_escaped_unicode_and_groups() {
    let raw = r#"[{"id":"a","group":"g1","title":"你好"},{"id":"b","group":"","title":"quote \"ok\" 中"}]"#;
    let list = parse_delivered_json(raw);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].group.as_deref(), Some("g1"));
    assert_eq!(list[1].group, None);
    assert_eq!(list[1].title, "quote \"ok\" 中");
    assert!(parse_delivered_json("not json").is_empty());

    let click = parse_click_json(r#"{"id":"n1","info":[["k","v"],["url","rune://x"]]}"#).unwrap();
    assert_eq!(click.get("url"), Some("rune://x"));

    // Surrogate pair (grinning face emoji).
    let emoji = parse_click_json(r#"{"id":"🦀","info":[]}"#).unwrap();
    assert_eq!(emoji.id, "🦀");
}

extern "C" fn capture_post_json(p: *const u8, l: usize) -> i32 {
    let s = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p, l) }).into_owned();
    captured().lock().unwrap().push(s);
    1
}

fn captured() -> &'static Mutex<Vec<String>> {
    static C: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Vec::new()))
}

extern "C" fn fake_cancel(_p: *const u8, _l: usize) -> i32 {
    1
}
extern "C" fn fake_cancel_group(_p: *const u8, _l: usize) -> i32 {
    1
}
extern "C" fn fake_list(out: *mut u8, cap: usize) -> isize {
    let s = b"[{\"id\":\"1\",\"group\":null,\"title\":\"cached\"}]";
    if cap < s.len() {
        return -1;
    }
    unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), out, s.len()) };
    s.len() as isize
}
extern "C" fn fake_request() -> i32 {
    1
}

#[test]
fn hooks_dispatch_post_cancel_list_and_permission_and_clicks() {
    static REGISTER: Once = std::sync::Once::new();
    let cbs = OhosNotifyCbs {
        enabled: fake_enabled,
        post_json: capture_post_json,
        cancel_ids: fake_cancel,
        cancel_group: fake_cancel_group,
        list_json: fake_list,
        request_enable: fake_request,
    };
    REGISTER.call_once(|| {
        assert_eq!(rune_notify_ohos_register_hooks(&cbs), 0);
    });
    assert!(available());
    assert!(post(&Notification::new("id1", "Title")));
    assert_eq!(
        captured()
            .lock()
            .unwrap()
            .last()
            .map(|s| s.contains("\"id\":\"id1\"")),
        Some(true)
    );

    let got = std::sync::Arc::new(Mutex::new(Vec::new()));
    let got_cb = got.clone();
    permission(move |p| got_cb.lock().unwrap().push(p));
    assert_eq!(got.lock().unwrap().as_slice(), &[Permission::Allowed]);

    let listed = std::sync::Arc::new(Mutex::new(Vec::new()));
    let listed_cb = listed.clone();
    delivered(move |l| listed_cb.lock().unwrap().extend(l));
    {
        let guard = listed.lock().unwrap();
        assert_eq!(guard.len(), 1);
        assert_eq!(guard[0].title, "cached");
    }

    // Buffer/drain of pending clicks never touches the process-global click handler in tests.
    {
        let mut q = pending_clicks().lock().unwrap_or_else(|e| e.into_inner());
        q.push(Click {
            id: "n-click".into(),
            info: vec![("k".into(), "v".into())],
        });
    }
    assert!(drain_pending_clicks().iter().any(|c| c.id == "n-click"));
}
