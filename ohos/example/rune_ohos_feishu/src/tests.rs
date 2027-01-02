use std::collections::HashMap;

use serde_json::json;

use crate::api::{flatten_post, parse_message};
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
