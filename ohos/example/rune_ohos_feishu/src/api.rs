//! Feishu Open Platform (open.feishu.cn) client running on a background worker thread.
//!
//! Authentication uses either a personal `user_access_token` (OAuth, preferred) or a
//! `tenant_access_token` derived from an app's App ID / App Secret. Requests are plain blocking
//! HTTPS calls (ureq + native TLS) so the Rune UI thread only exchanges small messages over mpsc.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{Chat, Contact, Department, Message, MsgKind, UserProfile, clock_hm, preview_for};

pub const BASE: &str = "https://open.feishu.cn/open-apis";

pub enum Cmd {
    Connect { app_id: String, app_secret: String, user_token: String },
    RefreshChats,
    LoadMessages { chat_id: String },
    SendText { chat_id: String, text: String, uuid: String },
    RefreshContacts,
    Logout,
}

pub enum Evt {
    Connected { user: UserProfile, mode: String },
    Chats(Vec<Chat>),
    Messages { chat_id: String, items: Vec<Message> },
    Sent { chat_id: String, uuid: String, ok: bool, error: Option<String> },
    Contacts { items: Vec<Contact>, departments: Vec<Department> },
    Failed { context: String, error: String },
}

pub struct Api {
    pub cmd_tx: Sender<Cmd>,
    pub evt_rx: Receiver<Evt>,
}

impl Api {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.cmd_tx.send(cmd);
    }
}

pub fn spawn() -> Api {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (evt_tx, evt_rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("feishu-api".into())
        .spawn(move || worker(cmd_rx, evt_tx));
    Api { cmd_tx, evt_rx }
}

struct Session {
    agent: ureq::Agent,
    token: String,
    own_open_id: String,
    members: HashMap<String, HashMap<String, String>>,
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Evt>) {
    // ureq's `native-tls` feature only provides an adapter; install the OS TLS connector
    // explicitly (SChannel on Windows, Security.framework on macOS, OpenSSL on Linux/OHOS).
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(20));
    if let Ok(connector) = ureq::native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(connector));
    }
    let agent = builder.build();
    let mut session: Option<Session> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Connect { app_id, app_secret, user_token } => match connect(&agent, &app_id, &app_secret, &user_token) {
                Ok((token, user, mode)) => {
                    let own = user.open_id.clone();
                    session = Some(Session { agent: agent.clone(), token, own_open_id: own, members: HashMap::new() });
                    let _ = tx.send(Evt::Connected { user, mode });
                }
                Err(e) => {
                    let _ = tx.send(Evt::Failed { context: "connect".into(), error: e });
                }
            },
            Cmd::Logout => {
                session = None;
            }
            Cmd::RefreshChats => {
                let Some(s) = session.as_mut() else {
                    let _ = tx.send(Evt::Failed { context: "chats".into(), error: "尚未连接飞书开放平台".into() });
                    continue;
                };
                match fetch_chats(s) {
                    Ok(chats) => {
                        let _ = tx.send(Evt::Chats(chats));
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: "chats".into(), error: e });
                    }
                }
            }
            Cmd::LoadMessages { chat_id } => {
                let Some(s) = session.as_mut() else { continue };
                match fetch_messages(s, &chat_id) {
                    Ok(items) => {
                        let _ = tx.send(Evt::Messages { chat_id, items });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: format!("messages:{chat_id}"), error: e });
                    }
                }
            }
            Cmd::SendText { chat_id, text, uuid } => {
                let Some(s) = session.as_mut() else { continue };
                match send_text(s, &chat_id, &text, &uuid) {
                    Ok(_) => {
                        let _ = tx.send(Evt::Sent { chat_id, uuid, ok: true, error: None });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Sent { chat_id, uuid, ok: false, error: Some(e) });
                    }
                }
            }
            Cmd::RefreshContacts => {
                let Some(s) = session.as_mut() else { continue };
                match fetch_contacts(s) {
                    Ok((items, departments)) => {
                        let _ = tx.send(Evt::Contacts { items, departments });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: "contacts".into(), error: e });
                    }
                }
            }
        }
    }
}

fn str_of(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

fn nonempty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}

/// Performs one Open Platform request and unwraps the common `{code, msg, data}` envelope.
fn call(agent: &ureq::Agent, method: &str, path: &str, token: &str, body: Option<Value>) -> Result<Value, String> {
    let url = format!("{BASE}{path}");
    let mut req = agent.request(method, &url).set("Content-Type", "application/json; charset=utf-8");
    if !token.is_empty() {
        req = req.set("Authorization", &format!("Bearer {token}"));
    }
    let sent = match body {
        Some(b) => req.send_string(&b.to_string()),
        None => req.call(),
    };
    let text = match sent {
        Ok(resp) => resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            return Err(format_http_error(status, &body));
        }
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| format!("响应不是 JSON：{}", truncate(&text, 160)))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let msg = value.get("msg").and_then(Value::as_str).unwrap_or("请求失败");
        return Err(format!("{msg}（code {code}）"));
    }
    Ok(value)
}

fn format_http_error(status: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(Value::as_i64).unwrap_or(0);
        if let Some(msg) = v.get("msg").and_then(Value::as_str) {
            return if code != 0 {
                format!("{msg}（HTTP {status}，code {code}）")
            } else {
                format!("HTTP {status}：{msg}")
            };
        }
    }
    format!("HTTP {status}：{}", truncate(body, 120))
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}

fn connect(agent: &ureq::Agent, app_id: &str, app_secret: &str, user_token: &str) -> Result<(String, UserProfile, String), String> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    let user_token = user_token.trim();
    if !user_token.is_empty() {
        let v = call(agent, "GET", "/authen/v1/user_info", user_token, None)?;
        let d = v.get("data").cloned().unwrap_or(Value::Null);
        let name = nonempty(str_of(&d["name"])).unwrap_or_else(|| "飞书用户".to_string());
        let profile = UserProfile {
            name,
            en_name: nonempty(str_of(&d["en_name"])),
            open_id: str_of(&d["open_id"]),
            user_id: nonempty(str_of(&d["user_id"])),
            tenant_key: nonempty(str_of(&d["tenant_key"])),
            email: nonempty(str_of(&d["email"])).or_else(|| nonempty(str_of(&d["enterprise_email"]))),
            mobile: nonempty(str_of(&d["mobile"])),
            avatar_url: nonempty(str_of(&d["avatar_url"])),
            is_bot: false,
        };
        return Ok((user_token.to_string(), profile, "user_access_token".to_string()));
    }
    if app_id.is_empty() || app_secret.is_empty() {
        return Err("请填写 App ID 和 App Secret，或填写 User Access Token".to_string());
    }
    let body = json!({ "app_id": app_id, "app_secret": app_secret });
    let v = call(agent, "POST", "/auth/v3/tenant_access_token/internal", "", Some(body))?;
    let token = nonempty(str_of(&v["tenant_access_token"]))
        .or_else(|| nonempty(str_of(&v["app_access_token"])))
        .ok_or_else(|| "响应中没有 tenant_access_token".to_string())?;
    let mut profile = UserProfile { is_bot: true, ..Default::default() };
    profile.name = "飞书机器人".to_string();
    if let Ok(bot) = call(agent, "GET", "/bot/v3/info", &token, None) {
        let b = bot.get("bot").cloned().unwrap_or(Value::Null);
        if let Some(n) = nonempty(str_of(&b["app_name"])) {
            profile.name = n;
        }
        profile.open_id = str_of(&b["open_id"]);
        profile.avatar_url = nonempty(str_of(&b["avatar_url"]));
    }
    Ok((token, profile, "tenant_access_token".to_string()))
}

fn fetch_chats(s: &mut Session) -> Result<Vec<Chat>, String> {
    let mut chats: Vec<Chat> = Vec::new();
    let mut page = String::new();
    for _ in 0..4 {
        let path = if page.is_empty() {
            "/im/v1/chats?page_size=50&sort_type=ByCreateTimeAsc&user_id_type=open_id".to_string()
        } else {
            format!("/im/v1/chats?page_size=50&sort_type=ByCreateTimeAsc&user_id_type=open_id&page_token={page}")
        };
        let v = call(&s.agent, "GET", &path, &s.token, None)?;
        let data = v.get("data").cloned().unwrap_or(Value::Null);
        if let Some(items) = data["items"].as_array() {
            for it in items {
                let id = str_of(&it["chat_id"]);
                if id.is_empty() {
                    continue;
                }
                let mode = str_of(&it["chat_mode"]);
                let ctype = str_of(&it["chat_type"]);
                let kind = if mode == "p2p" || ctype == "p2p" {
                    "p2p"
                } else if mode == "topic" {
                    "topic"
                } else {
                    "group"
                };
                chats.push(Chat {
                    id,
                    kind: kind.to_string(),
                    name: nonempty(str_of(&it["name"])).unwrap_or_else(|| "未命名会话".to_string()),
                    description: str_of(&it["description"]),
                    preview: String::new(),
                    time: String::new(),
                    time_ms: 0,
                    unread: 0,
                    pinned: false,
                    muted: false,
                    bot: false,
                    members: 0,
                });
            }
        }
        page = str_of(&data["page_token"]);
        let more = data["has_more"].as_bool().unwrap_or(false);
        if !more || page.is_empty() {
            break;
        }
    }
    // Fill the preview with each chat's latest message (bounded to keep startup quick).
    let names = HashMap::new();
    for chat in chats.iter_mut().take(16) {
        let path = format!(
            "/im/v1/messages?container_id_type=chat&container_id={}&page_size=1&sort_type=ByCreateTimeDesc",
            chat.id
        );
        let Ok(v) = call(&s.agent, "GET", &path, &s.token, None) else { continue };
        let Some(first) = v["data"]["items"].as_array().and_then(|a| a.first()) else { continue };
        let m = parse_message(first, &chat.id, &s.own_open_id, &names);
        chat.preview = preview_for(m.kind, &m.body);
        chat.time_ms = m.create_ms;
        chat.time = if m.create_ms > 0 { clock_hm(m.create_ms) } else { String::new() };
    }
    chats.sort_by(|a, b| b.time_ms.cmp(&a.time_ms));
    Ok(chats)
}

/// Resolves open_id -> display name for a chat's members (cached per chat).
fn chat_members(s: &mut Session, chat_id: &str) -> HashMap<String, String> {
    if let Some(m) = s.members.get(chat_id) {
        return m.clone();
    }
    let path = format!("/im/v1/chats/{chat_id}/members?page_size=100&member_id_type=open_id");
    let mut map = HashMap::new();
    if let Ok(v) = call(&s.agent, "GET", &path, &s.token, None) {
        if let Some(items) = v["data"]["items"].as_array() {
            for it in items {
                let id = str_of(&it["member_id"]);
                let name = str_of(&it["name"]);
                if !id.is_empty() && !name.is_empty() {
                    map.insert(id, name);
                }
            }
        }
    }
    s.members.insert(chat_id.to_string(), map.clone());
    map
}

fn fetch_messages(s: &mut Session, chat_id: &str) -> Result<Vec<Message>, String> {
    let names = chat_members(s, chat_id);
    let path = format!(
        "/im/v1/messages?container_id_type=chat&container_id={chat_id}&page_size=30&sort_type=ByCreateTimeDesc"
    );
    let v = call(&s.agent, "GET", &path, &s.token, None)?;
    let mut items: Vec<Message> = v["data"]["items"]
        .as_array()
        .map(|arr| arr.iter().map(|it| parse_message(it, chat_id, &s.own_open_id, &names)).collect())
        .unwrap_or_default();
    items.reverse();
    Ok(items)
}

fn send_text(s: &mut Session, chat_id: &str, text: &str, uuid: &str) -> Result<String, String> {
    let body = json!({
        "receive_id": chat_id,
        "msg_type": "text",
        "content": json!({ "text": text }).to_string(),
        "uuid": uuid,
    });
    let v = call(&s.agent, "POST", "/im/v1/messages?receive_id_type=chat_id", &s.token, Some(body))?;
    Ok(str_of(&v["data"]["message_id"]))
}

fn fetch_contacts(s: &mut Session) -> Result<(Vec<Contact>, Vec<Department>), String> {
    let mut departments: Vec<Department> = Vec::new();
    if let Ok(v) = call(
        &s.agent,
        "GET",
        "/contact/v3/departments?parent_department_id=0&department_id_type=open_department_id&page_size=50&fetch_child=true",
        &s.token,
        None,
    ) {
        if let Some(items) = v["data"]["items"].as_array() {
            for it in items {
                let id = str_of(&it["open_department_id"]);
                if id.is_empty() {
                    continue;
                }
                departments.push(Department { id, name: str_of(&it["name"]) });
            }
        }
    }
    let dept_names: HashMap<String, String> = departments.iter().map(|d| (d.id.clone(), d.name.clone())).collect();
    let mut contacts: Vec<Contact> = Vec::new();
    let mut page = String::new();
    for _ in 0..4 {
        let path = if page.is_empty() {
            "/contact/v3/users?department_id=0&department_id_type=open_department_id&page_size=50&user_id_type=open_id".to_string()
        } else {
            format!("/contact/v3/users?department_id=0&department_id_type=open_department_id&page_size=50&user_id_type=open_id&page_token={page}")
        };
        let v = call(&s.agent, "GET", &path, &s.token, None)?;
        let data = v.get("data").cloned().unwrap_or(Value::Null);
        if let Some(items) = data["items"].as_array() {
            for it in items {
                let id = str_of(&it["open_id"]);
                if id.is_empty() {
                    continue;
                }
                let dept_id = it["department_ids"].as_array().and_then(|a| a.first()).map(str_of).unwrap_or_default();
                contacts.push(Contact {
                    id,
                    name: nonempty(str_of(&it["name"])).unwrap_or_else(|| "未命名成员".to_string()),
                    en_name: nonempty(str_of(&it["en_name"])),
                    department: dept_names.get(&dept_id).cloned().unwrap_or_else(|| "未分组".to_string()),
                    title: str_of(&it["job_title"]),
                    email: nonempty(str_of(&it["email"])).or_else(|| nonempty(str_of(&it["enterprise_email"]))),
                    mobile: nonempty(str_of(&it["mobile"])),
                    avatar_url: nonempty(str_of(&it["avatar"]["avatar_72"])),
                });
            }
        }
        page = str_of(&data["page_token"]);
        let more = data["has_more"].as_bool().unwrap_or(false);
        if !more || page.is_empty() {
            break;
        }
    }
    Ok((contacts, departments))
}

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
    let outgoing = if !own_open_id.is_empty() {
        sender_id == own_open_id
    } else {
        sender_type == "app"
    };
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
