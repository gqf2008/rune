use crate::backend::{
    HubClient, MsgKind, classify, clock_time, decode_chunked, list_accounts, list_time, parse_account,
    parse_contacts, parse_http, parse_messages, parse_operation, parse_threads,
};
use serde_json::json;

/// Expected "HH:MM" in the machine's local timezone for an RFC 3339 timestamp.
fn local_hm(rfc: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("%H:%M")
        .to_string()
}

#[test]
fn parses_content_length_response() {
    let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
    let r = parse_http(raw).unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"{}");
}

#[test]
fn parses_chunked_response() {
    let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
    let r = parse_http(raw).unwrap();
    assert_eq!(r.body, b"{\"a\":1}");
    assert_eq!(decode_chunked(b"2\r\nok\r\n0\r\n\r\n").unwrap(), b"ok");
}

#[test]
fn classifies_wechat_message_types() {
    assert_eq!(classify(1, 0), MsgKind::Text);
    assert_eq!(classify(3, 0), MsgKind::Image);
    assert_eq!(classify(49, 6), MsgKind::File);
    assert_eq!(classify(49, 57), MsgKind::Text);
    assert_eq!(classify(10000, 0), MsgKind::System);
}

#[test]
fn extracts_clock_time() {
    let with_offset = "2026-12-31T23:10:05.123+08:00";
    assert_eq!(clock_time(with_offset), local_hm(with_offset));
    // The hub writes UTC (`to_rfc3339()` on a UTC timestamp); it must be shown in local time.
    let utc = "2026-12-31T15:10:05+00:00";
    assert_eq!(clock_time(utc), local_hm(utc));
    assert_eq!(clock_time(""), "");
}

#[test]
fn parses_account_status() {
    let a = parse_account(&json!({
        "id": "acc-1", "alias": "me", "authenticated": true, "connection": "online", "ownUsername": "wxid_me"
    }));
    assert_eq!(a.id, "acc-1");
    assert_eq!(a.alias.as_deref(), Some("me"));
    assert!(a.authenticated);
    assert_eq!(a.connection, "online");
    assert_eq!(a.own_username.as_deref(), Some("wxid_me"));
}

#[test]
fn parses_operation_error_detail() {
    let op = parse_operation(&json!({
        "id": "op1", "kind": "login", "state": "failed", "result": {"errorCode": "login_expired"}
    }));
    assert_eq!(op.id, "op1");
    assert_eq!(op.kind, "login");
    assert_eq!(op.state, "failed");
    assert_eq!(op.detail, "login_expired");
}

#[test]
fn parses_threads_and_skips_tombstones() {
    let page = json!({"items": [
        {"id": "filehelper", "kind": "system", "displayName": "文件传输助手", "unreadCount": 0,
         "badgeCount": 0, "pinned": true, "muted": false,
         "lastMessage": {"text": "hello", "createdAt": "2026-12-31T23:10:05+08:00"}},
        {"tombstone": true, "id": null}
    ]});
    let items = parse_threads(&page);
    assert_eq!(items.len(), 1);
    let t = &items[0];
    assert_eq!(t.id, "filehelper");
    assert_eq!(t.kind, "system");
    assert_eq!(t.name, "文件传输助手");
    assert_eq!(t.preview, "hello");
    let stamp = "2026-12-31T23:10:05+08:00";
    assert_eq!(t.time, list_time(stamp));
    assert!(t.time == local_hm(stamp) || t.time == "12-31" || t.time == "2026-12-31");
    assert!(t.pinned);
    assert_eq!(t.unread, 0);
}

#[test]
fn parses_messages_oldest_first() {
    let page = json!({"items": [
        {"id": "m2", "threadId": "t", "type": 1, "direction": "outgoing", "body": "second",
         "createdAt": "2026-12-31T23:11:00+08:00", "appMessageType": null, "senderId": "wxid_me"},
        {"id": "m1", "threadId": "t", "type": 1, "direction": "incoming", "body": "first",
         "createdAt": "2026-12-31T23:10:00+08:00", "appMessageType": null, "senderId": "wxid_peer"},
        {"id": "m0", "threadId": "t", "type": 3, "direction": "incoming", "body": null,
         "createdAt": "2026-12-31T23:09:00+08:00", "appMessageType": null, "senderId": "wxid_peer"}
    ]});
    let items = parse_messages(&page, "t");
    assert_eq!(items.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["m0", "m1", "m2"]);
    assert_eq!(items[0].kind, MsgKind::Image);
    assert_eq!(items[0].body, "[图片]");
    assert!(!items[1].outgoing);
    assert!(items[2].outgoing);
    assert_eq!(items[2].time, local_hm("2026-12-31T23:11:00+08:00"));
}

/// The hub allows one sign-in operation per account: a second `/auth/login` answers 409
/// `operation_in_progress`. Refreshing must cancel the running operation and then start a new one.
#[test]
fn login_can_be_refreshed_by_cancelling_the_active_operation() {
    let dir = std::env::temp_dir().join(format!("wechat-ohos-hub-login-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let options = wechat_hub::Options::new(&dir)
        .listen("127.0.0.1:0".parse().unwrap())
        .token("0123456789abcdef0123456789abcdef");
    let hub = rt.block_on(wechat_hub::start(options)).expect("hub start");
    let client = HubClient { addr: hub.address(), token: hub.token().to_string() };
    let (status, created) = client.post_json("/v1/accounts", &json!({"alias": "login"}), None).expect("create account");
    assert_eq!(status, 201);
    let id = created["id"].as_str().expect("account id").to_string();
    let path = format!("/v1/accounts/{id}/auth/login");
    let body = json!({"strategy": "qr", "forceQr": true, "qrRefresh": {"mode": "auto", "maxRefreshes": 3}});

    let first = client.post_json(&path, &body, Some("refresh-0")).expect("first login starts");
    let op_id = first.1["id"].as_str().expect("operation id").to_string();
    let op = parse_operation(&first.1);
    assert_eq!(op.kind, "login");

    // While it runs, another start is rejected with 409 operation_in_progress (or the
    // first operation already ended on its own, which is equally fine).
    if let Err(e) = client.post_json(&path, &body, Some("refresh-busy")) {
        assert!(e.contains("operation_in_progress") || e.contains("409"), "unexpected error: {e}");
    }

    // Refresh: cancel the current operation, then start a new one once the hub lets go.
    let cancelled = client
        .delete_json(&format!("/v1/accounts/{id}/account-operations/{op_id}"))
        .expect("cancel operation");
    assert_eq!(cancelled["state"], "cancelled");

    let mut started = None;
    let mut last_err = String::new();
    for attempt in 0..60 {
        match client.post_json(&path, &body, Some(&format!("refresh-new-{attempt}"))) {
            Ok((_, v)) => {
                started = v["id"].as_str().map(str::to_owned);
                break;
            }
            Err(e) => {
                last_err = e;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    let new_id = started.unwrap_or_else(|| panic!("new login after cancel was rejected: {last_err}"));
    assert_ne!(new_id, op_id);
    let _ = client.delete_json(&format!("/v1/accounts/{id}/account-operations/{new_id}"));

    rt.block_on(hub.shutdown()).expect("hub shutdown");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_contacts_with_fallback_names() {
    let page = json!({"items": [
        {"id": "wxid_a", "username": "wxid_a", "displayName": "张伟", "nickname": "ZW", "alias": "zhangwei"},
        {"id": "wxid_b", "username": "wxid_b", "displayName": null, "nickname": "小李小李"},
        {"id": "wxid_c", "username": "wxid_c", "displayName": "", "nickname": null}
    ]});
    let items = parse_contacts(&page);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].name, "张伟");
    assert_eq!(items[0].alias.as_deref(), Some("zhangwei"));
    assert_eq!(items[1].name, "小李小李");
    assert_eq!(items[2].name, "wxid_c");
}

/// End-to-end smoke test of the embedded hub, its loopback API and our HTTP client.
#[test]
fn embedded_hub_serves_accounts_over_loopback() {
    let dir = std::env::temp_dir().join(format!("wechat-ohos-hub-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let options = wechat_hub::Options::new(&dir)
        .listen("127.0.0.1:0".parse().unwrap())
        .token("0123456789abcdef0123456789abcdef");
    let hub = rt.block_on(wechat_hub::start(options)).expect("hub start");
    let client = HubClient { addr: hub.address(), token: hub.token().to_string() };
    let accounts = list_accounts(&client).expect("list accounts");
    assert!(accounts.is_empty());
    let (status, created) = client.post_json("/v1/accounts", &json!({"alias": "smoke"}), None).expect("create account");
    assert_eq!(status, 201);
    let id = created["id"].as_str().expect("account id").to_string();
    let accounts = list_accounts(&client).expect("list accounts after create");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, id);
    assert_eq!(accounts[0].alias.as_deref(), Some("smoke"));
    assert!(!accounts[0].authenticated);
    let threads = client.get_json(&format!("/v1/accounts/{id}/threads?limit=10"));
    // Either an empty page or an explicit profile error is acceptable before login; the hub must answer.
    assert!(threads.is_ok() || threads.unwrap_err().contains("HTTP"));
    rt.block_on(hub.shutdown()).expect("hub shutdown");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `theme::hx` / `theme::mix` take sRGB bytes and must hand Rune linear `Color` values, otherwise
/// every palette colour is gamma-encoded a second time and the whole UI looks washed out.
#[test]
fn theme_hex_decodes_srgb_to_linear_colors() {
    use crate::theme::{hx, mix};
    let got = hx("#191919");
    let expected = rune::Color::srgb_u8(0x19, 0x19, 0x19);
    for (a, b) in [(got.r, expected.r), (got.g, expected.g), (got.b, expected.b), (got.a, 1.0)] {
        assert!((a - b).abs() < 1e-6, "{a} vs {b}");
    }
    assert!(got.r < 0.02, "sRGB 0x19 must decode to ~0.0097 linear, got {}", got.r);
    let blue = mix(61, 139, 253, 1.0);
    let eb = rune::Color::srgb_u8(61, 139, 253);
    assert!((blue.r - eb.r).abs() < 1e-6 && (blue.g - eb.g).abs() < 1e-6 && (blue.b - eb.b).abs() < 1e-6);
    let translucent = hx("#191919CC");
    assert!((translucent.a - 204.0 / 255.0).abs() < 1e-6);
    assert!((translucent.r - expected.r).abs() < 1e-6);
}
