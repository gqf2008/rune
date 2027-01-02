//! Data model shared by the Feishu Open Platform client and the demo dataset.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgKind {
    Text,
    Image,
    Voice,
    Video,
    File,
    Sticker,
    Link,
    Card,
    System,
    Other,
}

#[derive(Clone, Debug)]
pub struct Chat {
    pub id: String,
    /// `p2p`, `group` or `topic` (Feishu chat_mode / chat_type folded for display).
    pub kind: String,
    pub name: String,
    pub description: String,
    pub preview: String,
    pub time: String,
    pub time_ms: i64,
    pub unread: u32,
    pub pinned: bool,
    pub muted: bool,
    pub bot: bool,
    pub members: u32,
    /// Created locally from a long-connection event (p2p bots chats are not listed by the API).
    pub from_event: bool,
}

impl Chat {
    pub fn is_group(&self) -> bool {
        self.kind != "p2p"
    }
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub outgoing: bool,
    pub sender_id: String,
    pub sender_name: Option<String>,
    pub body: String,
    pub time: String,
    pub create_ms: i64,
    pub kind: MsgKind,
    pub pending: bool,
    pub failed: bool,
    pub image_key: Option<String>,
    pub file_name: Option<String>,
    pub duration_ms: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub en_name: Option<String>,
    pub department: String,
    pub title: String,
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Department {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct UserProfile {
    pub name: String,
    pub en_name: Option<String>,
    pub open_id: String,
    pub user_id: Option<String>,
    pub tenant_key: Option<String>,
    pub email: Option<String>,
    pub mobile: Option<String>,
    pub avatar_url: Option<String>,
    /// True when authenticated as the app/bot (tenant token) rather than a person.
    pub is_bot: bool,
}

/// Text shown in the chat-list preview for an outgoing or parsed message.
pub fn preview_for(kind: MsgKind, body: &str) -> String {
    match kind {
        MsgKind::Text | MsgKind::Link | MsgKind::System | MsgKind::Other => body.to_string(),
        MsgKind::Image => "[图片]".to_string(),
        MsgKind::Voice => format!("[语音] {body}"),
        MsgKind::Video => format!("[视频] {body}"),
        MsgKind::File => format!("[文件] {body}"),
        MsgKind::Sticker => "[表情]".to_string(),
        MsgKind::Card => "[卡片]".to_string(),
    }
}

/// "HH:MM" (or a date for older messages) in local time from Unix milliseconds.
pub fn clock_hm(ms: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(dt) = Local.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    let now = Local::now();
    if dt.date_naive() == now.date_naive() {
        dt.format("%H:%M").to_string()
    } else if dt.year() == now.year() {
        dt.format("%m-%d").to_string()
    } else {
        dt.format("%Y-%m-%d").to_string()
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// "HH:MM" for a message time label.
pub fn hm_from_ms(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default()
}
