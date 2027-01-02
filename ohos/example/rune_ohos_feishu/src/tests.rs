use std::collections::HashMap;

use serde_json::json;

use crate::messages::{flatten_post, parse_message};
use crate::model::{MsgKind, preview_for};

#[test]
fn parses_text_message_with_mentions_and_sender_name() {
    let item = json!({
        "message_id": "om_1",
        "msg_type": "text",
        "create_time": "1767312000000",
        "sender": { "id": "ou_a", "id_type": "open_id", "sender_type": "user" },
        "body": { "content": "{\"text\":\"@_user_1 请看一下评审材料\"}" },
        "mentions": [{ "key": "@_user_1", "name": "张伟" }]
    });
    let mut names = HashMap::new();
    names.insert("ou_a".to_string(), "张伟".to_string());
    let m = parse_message(&item, "oc_1", "ou_me", &names);
    assert_eq!(m.kind, MsgKind::Text);
    assert_eq!(m.body, "@张伟 请看一下评审材料");
    assert_eq!(m.sender_name.as_deref(), Some("张伟"));
    assert!(!m.outgoing);
    assert_eq!(m.id, "om_1");
}

#[test]
fn own_messages_are_outgoing() {
    let item = json!({
        "message_id": "om_2",
        "msg_type": "text",
        "create_time": "1767312000000",
        "sender": { "id": "ou_me", "sender_type": "user" },
        "body": { "content": "{\"text\":\"收到\"}" }
    });
    let m = parse_message(&item, "oc_1", "ou_me", &HashMap::new());
    assert!(m.outgoing);
    assert_eq!(m.body, "收到");
}

#[test]
fn parses_media_messages() {
    let cases = [
        (json!({ "msg_type": "image", "body": { "content": "{\"image_key\":\"img_1\"}" } }), MsgKind::Image, None),
        (json!({ "msg_type": "file", "body": { "content": "{\"file_key\":\"f_1\",\"file_name\":\"方案.pdf\"}" } }), MsgKind::File, Some("方案.pdf")),
        (json!({ "msg_type": "audio", "body": { "content": "{\"file_key\":\"a_1\",\"duration\":4200}" } }), MsgKind::Voice, None),
        (json!({ "msg_type": "media", "body": { "content": "{\"file_key\":\"m_1\",\"file_name\":\"clip.mp4\",\"duration\":3000}" } }), MsgKind::Video, Some("clip.mp4")),
    ];
    for (mut item, kind, name) in cases {
        item["message_id"] = json!("om_x");
        item["create_time"] = json!("1767312000000");
        item["sender"] = json!({ "id": "ou_a", "sender_type": "user" });
        let m = parse_message(&item, "oc_1", "ou_me", &HashMap::new());
        assert_eq!(m.kind, kind);
        if let Some(n) = name {
            assert_eq!(m.file_name.as_deref(), Some(n));
        }
    }
}

#[test]
fn flattens_feishu_post_bodies() {
    let post = json!({
        "zh_cn": {
            "title": "周报",
            "content": [
                [ { "tag": "text", "text": "本周完成：" }, { "tag": "at", "user_name": "张伟" } ],
                [ { "tag": "a", "text": "需求文档", "href": "https://example.feishu.cn/docx/x" }, { "tag": "img", "image_key": "img_1" } ]
            ]
        }
    });
    let text = flatten_post(&post);
    assert!(text.contains("周报"));
    assert!(text.contains("本周完成：@张伟"));
    assert!(text.contains("需求文档[图片]"));
}

#[test]
fn parses_interactive_card_summary() {
    let item = json!({
        "message_id": "om_card",
        "msg_type": "interactive",
        "create_time": "1767312000000",
        "sender": { "id": "ou_bot", "sender_type": "app" },
        "body": { "content": "{\"header\":{\"title\":{\"content\":\"请假申请待审批\"}}}" }
    });
    let m = parse_message(&item, "oc_1", "", &HashMap::new());
    assert_eq!(m.kind, MsgKind::Card);
    assert_eq!(m.body, "请假申请待审批");
    assert!(m.outgoing, "tenant/bot token has no own open_id; app senders are outgoing");
}

#[test]
fn demo_dataset_is_consistent() {
    let chats = crate::demo::chats();
    assert!(chats.len() >= 6);
    for chat in &chats {
        let msgs = crate::demo::messages(&chat.id);
        assert!(!msgs.is_empty(), "demo chat {} should have messages", chat.id);
        for m in msgs {
            assert_eq!(m.chat_id, chat.id);
        }
        assert!(!crate::demo::reply_text(&chat.id, 0).is_empty());
    }
    assert!(crate::demo::contacts().len() >= 6);
    assert!(crate::mock_data::APPS.len() >= 12);
    for a in crate::mock_data::APPS {
        assert!(!a.name.is_empty() && !a.color.is_empty());
    }
}

#[test]
fn previews_and_colors() {
    assert_eq!(preview_for(MsgKind::Image, "x"), "[图片]");
    assert_eq!(preview_for(MsgKind::Voice, "5″"), "[语音] 5″");
    assert_eq!(preview_for(MsgKind::Text, "你好"), "你好");
    let c = crate::theme::hx("#3370FF");
    let s = rune::Color::srgb_u8(0x33, 0x70, 0xFF);
    assert!((c.r - s.r).abs() < 0.02 && (c.g - s.g).abs() < 0.02 && (c.b - s.b).abs() < 0.02);
    assert_eq!(crate::model::hm_from_ms(0).len(), 5);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn encodes_ping_frame_vector() {
    let frame = crate::ws::Frame::ping(7);
    assert_eq!(hex(&crate::ws::encode_frame(&frame)), "08001000180720002a0c0a0474797065120470696e6732003a004a00");
}

#[test]
fn decodes_data_frame_and_encodes_ack_vector() {
    let v2 = format!(
        "{}{}",
        "08ac021001180720012a0d0a047479706512056576656e742a100a0a6d6573736167655f696412026d31",
        "2a080a0373756d1201312a080a037365711201302a0e0a0874726163655f69641202743142027b7d"
    );
    let frame = crate::ws::decode_frame(&unhex(&v2)).expect("frame");
    assert_eq!(frame.seq, 300);
    assert_eq!(frame.log_id, 1);
    assert_eq!(frame.service, 7);
    assert_eq!(frame.method, 1);
    assert_eq!(frame.header("type"), Some("event"));
    assert_eq!(frame.header("message_id"), Some("m1"));
    assert_eq!(frame.payload, b"{}");
    let ack = crate::ws::ack_frame(&frame, 3);
    assert_eq!(ack.header("biz_rt"), Some("3"));
    let v3 = format!(
        "{}{}{}",
        "08ac021001180720012a0d0a047479706512056576656e742a100a0a6d6573736167655f696412026d31",
        "2a080a0373756d1201312a080a037365711201302a0e0a0874726163655f696412027431",
        "2a0b0a0662697a5f727412013332003a0042277b22636f6465223a3230302c2268656164657273223a6e756c6c2c2264617461223a6e756c6c7d4a00"
    );
    assert_eq!(hex(&crate::ws::encode_frame(&ack)), v3);
}

#[test]
fn parses_long_connection_message_event() {
    let payload = json!({
        "schema": "2.0",
        "header": { "event_id": "evt_1", "event_type": "im.message.receive_v1", "create_time": "1767312000000" },
        "event": {
            "sender": { "sender_id": { "open_id": "ou_user" }, "sender_type": "user" },
            "message": {
                "message_id": "om_ws_1",
                "chat_id": "oc_p2p_bot",
                "message_type": "text",
                "content": "{\"text\":\"你好，机器人\"}",
                "chat_type": "p2p",
                "create_time": "1767312000000"
            }
        }
    });
    let evt = crate::ws::parse_event_payload(payload.to_string().as_bytes(), Some("测试会话".into()), 1).expect("event");
    match evt {
        crate::api::Evt::Incoming { chat_id, chat_type, sender_id, message, chat_name, ws_gen } => {
            assert_eq!(ws_gen, 1);
            assert_eq!(chat_id, "oc_p2p_bot");
            assert_eq!(chat_type, "p2p");
            assert_eq!(sender_id, "ou_user");
            assert_eq!(message.kind, MsgKind::Text);
            assert_eq!(message.body, "你好，机器人");
            assert!(!message.outgoing);
            assert_eq!(chat_name.as_deref(), Some("测试会话"));
        }
        _ => panic!("unexpected event variant"),
    }
    let other = json!({ "header": { "event_type": "im.chat.member.bot.added_v1" }, "event": {} });
    assert!(crate::ws::parse_event_payload(other.to_string().as_bytes(), None, 1).is_none());
}

#[test]
fn decodes_frames_with_multibyte_tags_and_extended_fields() {
    let hexstr = "08bfdc9ce52410bcfabc8bfca4bcfb1818f681801020002a0c0a04747970651204706f6e672a0b0a0669735f61636b1201312a090a04636f64651201302a160a123a785f66726f6e746965725f6d73675f696412002a290a193a785f66726f6e746965725f6d73675f73656e645f74696d65120c646f306c64693861396137372a460a0b7472616365706172656e74123730302d36643933646134326636643632396439663863626637336462386664386339322d626463353838383131363137326365302d303132003a0042527b225265636f6e6e656374436f756e74223a2d312c225265636f6e6e656374496e74657276616c223a39302c225265636f6e6e6563744e6f6e6365223a32352c2250696e67496e74657276616c223a39307d4a353032313739383839303235343233326664626464633032303030663030363730303030303030303030303030303137343430393936521a66726f6e746965723b7374613d313739383839303235343233365a6a33373338333336353338363233363337333733393631363136363339333936323330363433303632363436333633333736353331333336333632333836313634363233343633333837633332333633303331333533383333376330316132643633366566396330303030600068007200a00100a80100b00100";
    let bytes = unhex(hexstr);
    let frame = crate::ws::decode_frame(&bytes).expect("extended frame");
    assert_eq!(frame.service, 33554678);
    assert_eq!(frame.method, 0);
    assert_eq!(frame.header("type"), Some("pong"));
    assert_eq!(frame.header("is_ack"), Some("1"));
    assert!(String::from_utf8_lossy(&frame.payload).contains("PingInterval"));
}

#[test]
fn legacy_event_chat_file_belongs_to_the_baked_in_bot_only() {
    assert!(crate::ws::legacy_single_account("app:cli_a1b2", "cli_a1b2"));
    assert!(!crate::ws::legacy_single_account("app:cli_a1b2", "cli_other"));
    assert!(!crate::ws::legacy_single_account("app:cli_a1b2", ""));
    assert!(!crate::ws::legacy_single_account("oauth:ou_1", "cli_a1b2"));
    assert_eq!(crate::ws::safe_account_key("app:cli_a1b2"), "app_cli_a1b2");
}

#[test]
fn app_sender_is_outgoing_even_with_own_open_id() {
    let item = json!({
        "message_id": "om_bot",
        "msg_type": "text",
        "create_time": "1767312000000",
        "sender": { "id": "cli_example_bot", "sender_type": "app" },
        "body": { "content": "{\"text\":\"想你想你呢\"}" }
    });
    let m = parse_message(&item, "oc_1", "ou_bot_open_id", &HashMap::new());
    assert!(m.outgoing);
    assert_eq!(m.body, "想你想你呢");
}

#[test]
fn device_flow_helpers_parse_prompt_and_poll_states() {
    use crate::oauth::{DevicePoll, parse_device_auth, parse_device_poll};
    assert_eq!(crate::oauth::base64_encode(b"cli_abc:secret"), "Y2xpX2FiYzpzZWNyZXQ=");
    let auth = parse_device_auth(&json!({
        "device_code": "dc_1",
        "user_code": "ABCD-1234",
        "verification_uri": "https://accounts.feishu.cn/oauth/v1/device/verify?flow_id=f1",
        "verification_uri_complete": "https://accounts.feishu.cn/oauth/v1/device/verify?flow_id=f1&user_code=ABCD-1234",
        "expires_in": 600,
        "interval": 5
    }))
    .expect("device auth");
    assert_eq!(auth.user_code, "ABCD-1234");
    assert_eq!(auth.interval, 5);
    assert!(auth.verification_uri_complete.contains("user_code=ABCD-1234"));
    assert!(parse_device_auth(&json!({ "message": "Use verification_uri as returned" })).is_err());

    match parse_device_poll(400, r#"{"error":"authorization_pending","error_description":"pending","code":20094}"#) {
        Ok(DevicePoll::Pending) => {}
        _ => panic!("expected pending"),
    }
    match parse_device_poll(400, r#"{"error":"slow_down","error_description":"slow","code":20095}"#) {
        Ok(DevicePoll::SlowDown) => {}
        _ => panic!("expected slow_down"),
    }
    match parse_device_poll(400, r#"{"error":"expired_token","error_description":"The device code has expired.","code":20096}"#) {
        Err(e) => assert!(e.contains("expired") && e.contains("20096"), "{e}"),
        _ => panic!("expected error"),
    }
    match parse_device_poll(200, r#"{"access_token":"u-1","refresh_token":"ur-1","expires_in":7200}"#) {
        Ok(DevicePoll::Token { access_token, refresh_token }) => {
            assert_eq!(access_token, "u-1");
            assert_eq!(refresh_token.as_deref(), Some("ur-1"));
        }
        _ => panic!("expected token"),
    }
}

#[test]
fn background_errors_are_friendly_without_raw_http_codes() {
    let raw = "no dept authority error（HTTP 403，code 40004）";
    let c = crate::errors::friendly_error("contacts", raw);
    assert!(!c.contains("403") && !c.contains("40004") && !c.contains("HTTP"), "{c}");
    assert!(c.contains("通讯录权限"), "{c}");
    let n = crate::errors::friendly_error("chats", "网络错误：Connection aborted (os error 103)");
    assert!(n.contains("网络"), "{n}");
    let s = crate::errors::friendly_error("send", "no permission（code 230027）");
    assert!(s.contains("发送失败") && !s.contains("230027"), "{s}");
    let g = crate::errors::friendly_error("generic", "HTTP 500 internal error");
    assert!(!g.contains("500"), "{g}");
}

#[test]
fn device_scope_is_well_formed_and_asks_for_user_identity_sends() {
    // The platform rejects the whole list when one entry is empty or misspelled, and sending
    // as the user needs `im:message.send_as_user` next to `im:message`.
    let scopes: Vec<&str> = crate::oauth::DEVICE_SCOPE.split(' ').collect();
    assert!(scopes.iter().all(|s| !s.is_empty() && !s.contains(char::is_whitespace)), "{scopes:?}");
    assert!(scopes.contains(&"im:message") && scopes.contains(&"im:message.send_as_user"), "{scopes:?}");
    assert!(scopes.contains(&"offline_access"), "{scopes:?}");
}

#[test]
fn permission_errors_name_the_missing_scope() {
    let body = r#"{"code":99991672,"msg":"Access token has no permission","error":{"permission_type":"scope","required_scopes":["im:message.send_as_user"]}}"#;
    let raw = crate::api::format_http_error(403, body);
    assert!(raw.contains("缺少权限：im:message.send_as_user"), "{raw}");
    let s = crate::errors::friendly_error("send", &raw);
    assert!(s.contains("send_as_user") && s.contains("重新登录"), "{s}");
    assert!(!s.contains("99991672") && !s.contains("403"), "{s}");
    let plain = crate::errors::friendly_error("send", "no permission（code 230027）");
    assert_eq!(plain, "发送失败：当前应用未开通发送消息权限");
    let other = crate::api::format_http_error(400, r#"{"code":230027,"msg":"Lack of necessary permissions"}"#);
    assert!(!other.contains("缺少权限"), "{other}");
}
