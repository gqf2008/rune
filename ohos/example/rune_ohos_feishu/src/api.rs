//! Feishu Open Platform (open.feishu.cn) client running on a background worker thread.
//!
//! Authentication uses either a personal `user_access_token` (OAuth, preferred) or a
//! `tenant_access_token` derived from an app's App ID / App Secret. Requests are plain blocking
//! HTTPS calls (ureq + native TLS) so the Rune UI thread only exchanges small messages over mpsc.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use crate::messages::parse_message;
use crate::model::{Chat, Contact, Department, Message, UserProfile, clock_hm, preview_for};
use crate::oauth::{device_flow, oauth_login, post_form};
use crate::ws::{load_event_chats, spawn_ws};

pub const BASE: &str = "https://open.feishu.cn/open-apis";

pub enum Cmd {
    Connect { app_id: String, app_secret: String, user_token: String },
    /// Reconnect a saved OAuth account with its stored refresh token.
    ConnectOAuth { app_id: String, app_secret: String, refresh_token: String },
    /// Starts the Feishu OAuth 2.0 Device Authorization Grant (RFC 8628). No redirect URL or
    /// callback is needed: the user opens `verification_uri_complete` and confirms the code.
    DeviceStart { app_id: String, app_secret: String, scope: String },
    /// Cancels a pending device authorization poll.
    DeviceCancel,
    /// Internal: the device flow was approved and returned a user token.
    DeviceToken {
        app_id: String,
        app_secret: String,
        access_token: String,
        refresh_token: Option<String>,
        user: UserProfile,
    },
    RefreshChats,
    LoadMessages { chat_id: String },
    SendText { chat_id: String, text: String, uuid: String },
    RefreshContacts,
    Logout,
}

pub enum Evt {
    Connected {
        user: UserProfile,
        mode: String,
        key: String,
        access_token: String,
        refresh_token: Option<String>,
        /// Generation of the long connection started for this session. Every
        /// long-connection event carries the generation of the socket that produced it, so a
        /// session retired while a frame was in flight cannot leak that frame into the next one.
        ws_gen: u64,
    },
    /// Device flow prompt: show this code and open the verification URL; the background
    /// poller emits `Connected` as soon as the user approves in the browser / Feishu app.
    DeviceCode {
        user_code: String,
        verification_uri: String,
        verification_uri_complete: String,
        expires_in: u64,
        interval: u64,
    },
    /// A refreshed OAuth access token (and rotated refresh token, if any).
    TokenRefreshed { access_token: String, refresh_token: Option<String> },
    Chats(Vec<Chat>),
    Messages { chat_id: String, items: Vec<Message> },
    Sent { chat_id: String, uuid: String, ok: bool, error: Option<String> },
    Contacts { items: Vec<Contact>, departments: Vec<Department> },
    /// A message pushed over the long-connection (`im.message.receive_v1`).
    Incoming {
        chat_id: String,
        chat_type: String,
        sender_id: String,
        message: Message,
        chat_name: Option<String>,
        ws_gen: u64,
    },
    /// Long-connection status (connected or last failure).
    Realtime { connected: bool, error: Option<String>, ws_gen: u64 },
    /// Counters for the current long-connection session: binary frames / message events received.
    WsStats { frames: u64, events: u64, ws_gen: u64 },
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
    let cmd_back = cmd_tx.clone();
    let _ = std::thread::Builder::new()
        .name("feishu-api".into())
        .spawn(move || worker(cmd_rx, evt_tx, cmd_back));
    Api { cmd_tx, evt_rx }
}

struct Session {
    agent: ureq::Agent,
    token: String,
    own_open_id: String,
    members: HashMap<String, HashMap<String, String>>,
    stop: Arc<AtomicBool>,
    app_id: String,
    app_secret: String,
    account_key: String,
    refresh_token: Option<String>,
    events: Sender<Evt>,
}

impl Session {
    /// Refreshes the access token: OAuth accounts use their one-time refresh token (v3 token
    /// endpoint); app accounts exchange App ID/Secret for a new tenant token (2 hour lifetime).
    fn refresh_token(&mut self) -> Result<(), String> {
        if self.app_id.is_empty() || self.app_secret.is_empty() {
            return Err("访问令牌已失效，请重新登录".to_string());
        }
        if let Some(rt) = self.refresh_token.clone() {
            let v = post_form(
                "https://accounts.feishu.cn/oauth/v3/token",
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", &self.app_id),
                    ("client_secret", &self.app_secret),
                    ("refresh_token", &rt),
                ],
            )?;
            let token = nonempty(str_of(&v["access_token"])).ok_or_else(|| "刷新用户令牌失败".to_string())?;
            let new_rt = nonempty(str_of(&v["refresh_token"])).or(Some(rt));
            self.token = token.clone();
            self.refresh_token = new_rt.clone();
            let _ = self.events.send(Evt::TokenRefreshed { access_token: token, refresh_token: new_rt });
            return Ok(());
        }
        let v = call(
            &self.agent,
            "POST",
            "/auth/v3/tenant_access_token/internal",
            "",
            Some(json!({ "app_id": self.app_id, "app_secret": self.app_secret })),
        )?;
        let token = nonempty(str_of(&v["tenant_access_token"])).ok_or_else(|| "刷新访问令牌失败".to_string())?;
        self.token = token;
        Ok(())
    }
}

fn token_error(e: &str) -> bool {
    ["99991663", "99991664", "99991668", "99991661", "99991665", "code 20005", "invalid access token"]
        .iter()
        .any(|needle| e.contains(needle))
}

/// Authenticated Open Platform request with one transparent token refresh on expiry.
fn authed_call(s: &mut Session, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let retry_body = body.clone();
    match call(&s.agent, method, path, &s.token, body) {
        Ok(v) => Ok(v),
        Err(e) if token_error(&e) => {
            s.refresh_token()?;
            call(&s.agent, method, path, &s.token, retry_body)
        }
        Err(e) => Err(e),
    }
}

/// A freshly authorized login, ready to become the running session.
struct NewSession {
    user: UserProfile,
    mode: String,
    key: String,
    access_token: String,
    refresh_token: Option<String>,
}

/// The worker's running session: the authorized login every request answers for, the stop
/// flag of its long connection, the stop flag of a pending device authorization, and the
/// generation of the long connection.
#[derive(Default)]
struct Running {
    session: Option<Session>,
    device_stop: Option<Arc<AtomicBool>>,
    /// Generation of the long connection. Every installed session bumps it, and every event
    /// coming from a socket carries the generation of the socket that produced it, so a frame
    /// in flight when its session was retired cannot leak into the next session.
    ws_gen: u64,
}

impl Running {
    /// Stops the running session's long connection and any pending device authorization.
    fn retire(&mut self) {
        if let Some(old) = self.session.take() {
            old.stop.store(true, Ordering::Release);
        }
        self.cancel_device();
    }

    /// Stops a pending device authorization, if there is one.
    fn cancel_device(&mut self) {
        if let Some(d) = self.device_stop.take() {
            d.store(true, Ordering::Release);
        }
    }

    /// Makes a freshly authorized login the running session: retires the previous session and
    /// any pending device authorization, reports the new one, then opens its long connection.
    /// Only a successful connect reaches this, so a failed one leaves the current session
    /// untouched. `Connected` is sent before the socket thread starts, so no event of the new
    /// connection can precede it.
    fn install(&mut self, agent: &ureq::Agent, tx: &Sender<Evt>, app_id: &str, app_secret: &str, new: NewSession) {
        self.retire();
        self.ws_gen += 1;
        self.session = Some(Session {
            agent: agent.clone(),
            token: new.access_token.clone(),
            own_open_id: new.user.open_id.clone(),
            members: HashMap::new(),
            stop: Arc::new(AtomicBool::new(false)),
            app_id: app_id.trim().to_string(),
            app_secret: app_secret.trim().to_string(),
            account_key: new.key.clone(),
            refresh_token: new.refresh_token.clone(),
            events: tx.clone(),
        });
        let _ = tx.send(Evt::Connected {
            user: new.user,
            mode: new.mode,
            key: new.key,
            access_token: new.access_token,
            refresh_token: new.refresh_token,
            ws_gen: self.ws_gen,
        });
        let Some(s) = self.session.as_ref() else { return };
        // Feishu long connection (event subscription) needs app credentials; it delivers the
        // p2p/group messages that the chat list API does not expose.
        spawn_ws(agent, &s.app_id, &s.app_secret, &s.account_key, tx, &s.stop, self.ws_gen);
    }
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Evt>, cmd_tx: Sender<Cmd>) {
    // ureq's `native-tls` feature only provides an adapter; install the OS TLS connector
    // explicitly (SChannel on Windows, Security.framework on macOS, OpenSSL on Linux/OHOS).
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(20));
    if let Ok(connector) = ureq::native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(connector));
    }
    let agent = builder.build();
    let mut run = Running::default();
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Connect { app_id, app_secret, user_token } => {
                match connect(&agent, &app_id, &app_secret, &user_token) {
                    Ok((token, user, mode)) => {
                        let app = app_id.trim();
                        let key = if mode == "tenant_access_token" {
                            format!("app:{app}")
                        } else {
                            format!("oauth:{app}:{}", user.open_id)
                        };
                        run.install(&agent, &tx, &app_id, &app_secret, NewSession {
                            user,
                            mode,
                            key,
                            access_token: token,
                            refresh_token: None,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: "connect".into(), error: e });
                    }
                }
            }
            Cmd::ConnectOAuth { app_id, app_secret, refresh_token } => {
                match oauth_login(&agent, &app_id, &app_secret, &refresh_token) {
                    Ok((token, refresh, user)) => {
                        let key = format!("oauth:{}:{}", app_id.trim(), user.open_id);
                        run.install(&agent, &tx, &app_id, &app_secret, NewSession {
                            user,
                            mode: "user_access_token".to_string(),
                            key,
                            access_token: token,
                            refresh_token: refresh,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: "connect".into(), error: e });
                    }
                }
            }
            Cmd::DeviceStart { app_id, app_secret, scope } => {
                run.cancel_device();
                let stop = Arc::new(AtomicBool::new(false));
                run.device_stop = Some(stop.clone());
                let d_agent = agent.clone();
                let d_evt = tx.clone();
                let d_cmd = cmd_tx.clone();
                let _ = std::thread::Builder::new()
                    .name("feishu-device".into())
                    .spawn(move || device_flow(d_agent, app_id, app_secret, scope, d_evt, d_cmd, stop));
            }
            Cmd::DeviceCancel => run.cancel_device(),
            Cmd::DeviceToken { app_id, app_secret, access_token, refresh_token, user } => {
                let key = format!("oauth:{}:{}", app_id.trim(), user.open_id);
                run.install(&agent, &tx, &app_id, &app_secret, NewSession {
                    user,
                    mode: "user_access_token".to_string(),
                    key,
                    access_token,
                    refresh_token,
                });
            }
            Cmd::Logout => run.retire(),
            Cmd::RefreshChats => {
                let Some(s) = run.session.as_mut() else {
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
                let Some(s) = run.session.as_mut() else { continue };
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
                let Some(s) = run.session.as_mut() else { continue };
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
                let Some(s) = run.session.as_mut() else { continue };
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
    // ensure the long-connection thread stops when the worker exits
    run.retire();
}

pub(crate) fn str_of(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

pub(crate) fn nonempty(s: String) -> Option<String> {
    if s.trim().is_empty() { None } else { Some(s) }
}

/// Performs one Open Platform request and unwraps the common `{code, msg, data}` envelope.
pub(crate) fn call(agent: &ureq::Agent, method: &str, path: &str, token: &str, body: Option<Value>) -> Result<Value, String> {
    let url = if path.starts_with("https://") || path.starts_with("http://") {
        path.to_string()
    } else {
        format!("{BASE}{path}")
    };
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
        return Err(format!("{msg}（code {code}）{}", missing_scopes_suffix(&value)));
    }
    Ok(value)
}

pub(crate) fn format_http_error(status: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(Value::as_i64).unwrap_or(0);
        if let Some(msg) = v.get("msg").and_then(Value::as_str) {
            return if code != 0 {
                format!("{msg}（HTTP {status}，code {code}{}）", missing_scopes_suffix(&v))
            } else {
                format!("HTTP {status}：{msg}")
            };
        }
    }
    format!("HTTP {status}：{}", truncate(body, 120))
}

/// `，缺少权限：a、b` when an error body names the scopes the call lacked, else empty.
pub(crate) fn missing_scopes_suffix(v: &Value) -> String {
    let scopes: Vec<&str> = v["error"]["required_scopes"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    if scopes.is_empty() {
        String::new()
    } else {
        format!("，缺少权限：{}", scopes.join("、"))
    }
}

pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect::<String>() + "…"
    }
}


pub(crate) fn url_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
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
        let v = authed_call(s, "GET", &path, None)?;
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
                    from_event: false,
                });
            }
        }
        page = str_of(&data["page_token"]);
        let more = data["has_more"].as_bool().unwrap_or(false);
        if !more || page.is_empty() {
            break;
        }
    }
    // Add p2p bot chats discovered through long-connection events and saved locally;
    // GET /im/v1/chats does not list them.
    for saved in load_event_chats(&s.account_key) {
        if !chats.iter().any(|c| c.id == saved.id) {
            chats.push(saved);
        }
    }
    // Fill the preview with each chat's latest message (bounded to keep startup quick).
    let names = HashMap::new();
    for chat in chats.iter_mut().take(16) {
        let path = format!(
            "/im/v1/messages?container_id_type=chat&container_id={}&page_size=1&sort_type=ByCreateTimeDesc",
            chat.id
        );
        let Ok(v) = authed_call(s, "GET", &path, None) else { continue };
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
    if let Ok(v) = authed_call(s, "GET", &path, None) {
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
    let v = authed_call(s, "GET", &path, None)?;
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
    let v = authed_call(s, "POST", "/im/v1/messages?receive_id_type=chat_id", Some(body))?;
    Ok(str_of(&v["data"]["message_id"]))
}

fn fetch_contacts(s: &mut Session) -> Result<(Vec<Contact>, Vec<Department>), String> {
    let mut departments: Vec<Department> = Vec::new();
    if let Ok(v) = authed_call(
        s,
        "GET",
        "/contact/v3/departments?parent_department_id=0&department_id_type=open_department_id&page_size=50&fetch_child=true",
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
        let v = authed_call(s, "GET", &path, None)?;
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
