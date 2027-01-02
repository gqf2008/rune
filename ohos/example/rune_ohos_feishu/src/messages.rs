//! Reading Feishu message payloads: `post` rich text, cards and message items.

use std::collections::HashMap;

use serde_json::Value;

use crate::api::{nonempty, str_of};
use crate::model::{Message, MsgKind, clock_hm};

/// Flattens a Feishu `post` (rich text) body into plain text.
pub(crate) fn flatten_post(content: &Value) -> String {
    let mut out = String::new();
    let title = str_of(&content["title"]);
    if !title.is_empty() {
        out.push_str(&title);
    }
    // Localized post bodies wrap the paragraphs under a language key (zh_cn / en_us / ja_jp).
    let mut content_holder = content;
    if content.get("content").is_none() {
        for lang in ["zh_cn", "en_us", "ja_jp"] {
            if content.get(lang).is_some() {
                content_holder = &content[lang];
                break;
            }
        }
    }
    let t = str_of(&content_holder["title"]);
    if !t.is_empty() && out.is_empty() {
        out.push_str(&t);
    }
    if let Some(paras) = content_holder["content"].as_array() {
        for para in paras {
            let Some(elems) = para.as_array() else { continue };
            let mut line = String::new();
            for el in elems {
                match str_of(&el["tag"]).as_str() {
                    "text" | "md" => line.push_str(&str_of(&el["text"])),
                    "a" => {
                        let text = str_of(&el["text"]);
                        let href = str_of(&el["href"]);
                        if text.is_empty() { line.push_str(&href); } else { line.push_str(&text); }
                    }
                    "at" => {
                        let name = nonempty(str_of(&el["user_name"])).or_else(|| nonempty(str_of(&el["user_id"])));
                        if let Some(n) = name { line.push_str(&format!("@{n}")); }
                    }
                    "img" => line.push_str("[图片]"),
                    "emotion" => line.push_str(&str_of(&el["emoji_type"])),
                    "code_block" => line.push_str(&str_of(&el["text"])),
                    "hr" => line.push('\n'),
                    _ => {}
                }
            }
            if !line.is_empty() {
                if !out.is_empty() { out.push('\n'); }
                out.push_str(&line);
            }
        }
    }
    out
}

fn card_summary(content: &Value) -> String {
    let candidates = [
        &content["header"]["title"]["content"],
        &content["title"],
        &content["card"]["header"]["title"]["content"],
    ];
    for c in candidates {
        if let Some(s) = c.as_str() {
            if !s.trim().is_empty() {
                return s.to_string();
            }
        }
    }
    for key in ["text", "content", "summary"] {
        if let Some(s) = content[key].as_str() {
            if !s.trim().is_empty() {
                return s.to_string();
            }
        }
    }
    "[卡片]".to_string()
}

/// Converts one `im/v1/messages` item into the app's [`Message`] model.
pub(crate) fn parse_message(it: &Value, chat_id: &str, own_open_id: &str, names: &HashMap<String, String>) -> Message {
    let msg_type = str_of(&it["msg_type"]);
    let content_raw = it["body"]["content"].as_str().unwrap_or("");
    let content: Value = serde_json::from_str(content_raw).unwrap_or(Value::Null);
    let sender_id = str_of(&it["sender"]["id"]);
    let sender_type = str_of(&it["sender"]["sender_type"]);
    // Messages sent by this bot carry sender_type "app"; compare the open_id too for user tokens.
    let outgoing = (!own_open_id.is_empty() && sender_id == own_open_id) || sender_type == "app";
    let mut image_key: Option<String> = None;
    let mut file_name: Option<String> = None;
    let mut duration_ms: Option<u32> = None;
    let (kind, mut body) = match msg_type.as_str() {
        "text" => (MsgKind::Text, str_of(&content["text"])),
        "post" => (MsgKind::Text, flatten_post(&content)),
        "image" => {
            image_key = nonempty(str_of(&content["image_key"]));
            (MsgKind::Image, "[图片]".to_string())
        }
        "file" => {
            file_name = nonempty(str_of(&content["file_name"]));
            (MsgKind::File, file_name.clone().unwrap_or_else(|| "文件".to_string()))
        }
        "audio" => {
            duration_ms = content["duration"].as_u64().map(|d| d as u32);
            let secs = duration_ms.unwrap_or(0) / 1000;
            (MsgKind::Voice, format!("{secs}″"))
        }
        "media" => {
            file_name = nonempty(str_of(&content["file_name"]));
            duration_ms = content["duration"].as_u64().map(|d| d as u32);
            (MsgKind::Video, file_name.clone().unwrap_or_else(|| "视频".to_string()))
        }
        "sticker" => (MsgKind::Sticker, "[表情]".to_string()),
        "interactive" | "share_chat" | "share_user" | "card" => (MsgKind::Card, card_summary(&content)),
        "system" => {
            let text = nonempty(str_of(&content["text"]))
                .or_else(|| nonempty(str_of(&content["template"])))
                .unwrap_or_else(|| "系统消息".to_string());
            (MsgKind::System, text)
        }
        other => (MsgKind::Other, format!("[{other}]")),
    };
    if let Some(mentions) = it["mentions"].as_array() {
        for m in mentions {
            if let (Some(key), Some(name)) = (m["key"].as_str(), m["name"].as_str()) {
                body = body.replace(key, &format!("@{name}"));
            }
        }
    }
    if matches!(msg_type.as_str(), "share_chat" | "share_user") {
        body = card_summary(&content);
    }
    let create_ms = str_of(&it["create_time"]).parse::<i64>().unwrap_or(0);
    let sender_name = names.get(&sender_id).cloned().filter(|s| !s.is_empty());
    Message {
        id: str_of(&it["message_id"]),
        chat_id: chat_id.to_string(),
        outgoing,
        sender_id,
        sender_name,
        body,
        time: if create_ms > 0 { clock_hm(create_ms) } else { String::new() },
        create_ms,
        kind,
        pending: false,
        failed: false,
        image_key,
        file_name,
        duration_ms,
    }
}
