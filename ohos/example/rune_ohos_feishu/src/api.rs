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

use crate::model::{Chat, Contact, Department, Message, MsgKind, UserProfile, clock_hm, preview_for};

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
    Connected { user: UserProfile, mode: String, key: String, access_token: String, refresh_token: Option<String> },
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
    },
    /// Long-connection status (connected or last failure).
    Realtime { connected: bool, error: Option<String> },
    /// Counters for the current long-connection session: binary frames / message events received.
    WsStats { frames: u64, events: u64 },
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

fn spawn_ws(agent: &ureq::Agent, app_id: &str, app_secret: &str, key: &str, tx: &Sender<Evt>, stop: &Arc<AtomicBool>) {
    if app_id.is_empty() || app_secret.is_empty() {
        return;
    }
    let ws_tx = tx.clone();
    let ws_agent = agent.clone();
    let ws_stop = stop.clone();
    let ws_aid = app_id.to_string();
    let ws_asec = app_secret.to_string();
    let ws_key = key.to_string();
    let _ = std::thread::Builder::new()
        .name("feishu-ws".into())
        .spawn(move || ws_loop(ws_agent, ws_aid, ws_asec, ws_key, ws_tx, ws_stop));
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
    let mut session: Option<Session> = None;
    let mut device_stop: Option<Arc<AtomicBool>> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Cmd::Connect { app_id, app_secret, user_token } => {
                if let Some(old) = session.take() {
                    old.stop.store(true, Ordering::Release);
                }
                if let Some(d) = device_stop.take() {
                    d.store(true, Ordering::Release);
                }
                match connect(&agent, &app_id, &app_secret, &user_token) {
                    Ok((token, user, mode)) => {
                        let stop = Arc::new(AtomicBool::new(false));
                        let aid = app_id.trim().to_string();
                        let asec = app_secret.trim().to_string();
                        let key = if mode == "tenant_access_token" {
                            format!("app:{aid}")
                        } else {
                            format!("oauth:{aid}:{}", user.open_id)
                        };
                        // Feishu long connection (event subscription) needs app credentials; it
                        // delivers p2p/group messages that the chat list API does not expose.
                        spawn_ws(&agent, &aid, &asec, &key, &tx, &stop);
                        let own = user.open_id.clone();
                        session = Some(Session {
                            agent: agent.clone(),
                            token: token.clone(),
                            own_open_id: own,
                            members: HashMap::new(),
                            stop,
                            app_id: aid,
                            app_secret: asec,
                            account_key: key.clone(),
                            refresh_token: None,
                            events: tx.clone(),
                        });
                        let _ = tx.send(Evt::Connected { user, mode, key, access_token: token, refresh_token: None });
                    }
                    Err(e) => {
                        let _ = tx.send(Evt::Failed { context: "connect".into(), error: e });
                    }
                }
            }
            Cmd::ConnectOAuth { app_id, app_secret, refresh_token } => {
                if let Some(old) = session.take() {
                    old.stop.store(true, Ordering::Release);
                }
                if let Some(d) = device_stop.take() {
                    d.store(true, Ordering::Release);
                }
                match oauth_login(&agent, &app_id, &app_secret, &refresh_token) {
                    Ok((token, refresh, user)) => {
                        let aid = app_id.trim().to_string();
                        let asec = app_secret.trim().to_string();
                        let key = format!("oauth:{aid}:{}", user.open_id);
                        let stop = Arc::new(AtomicBool::new(false));
                        spawn_ws(&agent, &aid, &asec, &key, &tx, &stop);
                        session = Some(Session {
                            agent: agent.clone(),
                            token: token.clone(),
                            own_open_id: user.open_id.clone(),
                            members: HashMap::new(),
                            stop,
                            app_id: aid,
                            app_secret: asec,
                            account_key: key.clone(),
                            refresh_token: refresh.clone(),
                            events: tx.clone(),
                        });
                        let _ = tx.send(Evt::Connected {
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
                if let Some(d) = device_stop.take() {
                    d.store(true, Ordering::Release);
                }
                let stop = Arc::new(AtomicBool::new(false));
                device_stop = Some(stop.clone());
                let d_agent = agent.clone();
                let d_evt = tx.clone();
                let d_cmd = cmd_tx.clone();
                let _ = std::thread::Builder::new()
                    .name("feishu-device".into())
                    .spawn(move || device_flow(d_agent, app_id, app_secret, scope, d_evt, d_cmd, stop));
            }
            Cmd::DeviceCancel => {
                if let Some(d) = device_stop.take() {
                    d.store(true, Ordering::Release);
                }
            }
            Cmd::DeviceToken { app_id, app_secret, access_token, refresh_token, user } => {
                if let Some(old) = session.take() {
                    old.stop.store(true, Ordering::Release);
                }
                let aid = app_id.trim().to_string();
                let asec = app_secret.trim().to_string();
                let key = format!("oauth:{aid}:{}", user.open_id);
                let stop = Arc::new(AtomicBool::new(false));
                spawn_ws(&agent, &aid, &asec, &key, &tx, &stop);
                session = Some(Session {
                    agent: agent.clone(),
                    token: access_token.clone(),
                    own_open_id: user.open_id.clone(),
                    members: HashMap::new(),
                    stop,
                    app_id: aid,
                    app_secret: asec,
                    account_key: key.clone(),
                    refresh_token: refresh_token.clone(),
                    events: tx.clone(),
                });
                let _ = tx.send(Evt::Connected {
                    user,
                    mode: "user_access_token".to_string(),
                    key,
                    access_token,
                    refresh_token,
                });
            }
            Cmd::Logout => {
                if let Some(old) = session.take() {
                    old.stop.store(true, Ordering::Release);
                }
                if let Some(d) = device_stop.take() {
                    d.store(true, Ordering::Release);
                }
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
    _worker_exit_stop(&mut session);
}

// ensure the long-connection thread stops when the worker exits
fn _worker_exit_stop(session: &mut Option<Session>) {
    if let Some(s) = session.take() {
        s.stop.store(true, Ordering::Release);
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

/// POST an `application/x-www-form-urlencoded` request (Feishu OAuth v3 token endpoint).
fn post_form(url: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let body: String = fields
        .iter()
        .map(|(k, v)| format!("{}={}", url_escape(k), url_escape(v)))
        .collect::<Vec<_>>()
        .join("&");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let sent = agent
        .post(url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body);
    let text = match sent {
        Ok(resp) => resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            return Err(format_oauth_error(status, &body));
        }
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| format!("响应不是 JSON：{}", truncate(&text, 160)))?;
    if let Some(code) = value.get("code").and_then(Value::as_i64) {
        if code != 0 {
            return Err(format_oauth_value(&value, code));
        }
    }
    if value.get("access_token").is_none() {
        return Err(format!("OAuth 响应缺少 access_token：{}", truncate(&text, 160)));
    }
    Ok(value)
}

fn format_oauth_error(status: u16, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let code = v.get("code").and_then(Value::as_i64).unwrap_or(0);
        return format_oauth_value(&v, if code != 0 { code } else { status as i64 });
    }
    format!("HTTP {status}：{}", truncate(body, 120))
}

fn format_oauth_value(v: &Value, code: i64) -> String {
    let desc = v
        .get("error_description")
        .and_then(Value::as_str)
        .or_else(|| v.get("msg").and_then(Value::as_str))
        .or_else(|| v.get("error").and_then(Value::as_str))
        .unwrap_or("授权请求失败");
    format!("{desc}（code {code}）")
}

/// Loads the personal profile for a user access token.
fn fetch_user_profile(agent: &ureq::Agent, token: &str) -> Result<UserProfile, String> {
    let info = call(agent, "GET", "/authen/v1/user_info", token, None)?;
    let d = info.get("data").cloned().unwrap_or(Value::Null);
    Ok(UserProfile {
        name: nonempty(str_of(&d["name"])).unwrap_or_else(|| "飞书用户".to_string()),
        en_name: nonempty(str_of(&d["en_name"])),
        open_id: str_of(&d["open_id"]),
        user_id: nonempty(str_of(&d["user_id"])),
        tenant_key: nonempty(str_of(&d["tenant_key"])),
        email: nonempty(str_of(&d["email"])).or_else(|| nonempty(str_of(&d["enterprise_email"]))),
        mobile: nonempty(str_of(&d["mobile"])),
        avatar_url: nonempty(str_of(&d["avatar_url"])),
        is_bot: false,
    })
}

/// Refreshes a user access token with its (single-use) refresh token and loads the profile.
fn oauth_login(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, UserProfile), String> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    if app_id.is_empty() || app_secret.is_empty() {
        return Err("飞书授权登录需要填写 App ID 和 App Secret".to_string());
    }
    let refresh_token = refresh_token.trim();
    if refresh_token.is_empty() {
        return Err("该账号缺少刷新令牌，请重新授权登录".to_string());
    }
    let v = post_form(
        "https://accounts.feishu.cn/oauth/v3/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", app_id),
            ("client_secret", app_secret),
            ("refresh_token", refresh_token),
        ],
    )?;
    let token = str_of(&v["access_token"]);
    let refresh = nonempty(str_of(&v["refresh_token"]));
    let profile = fetch_user_profile(agent, &token)?;
    Ok((token, refresh, profile))
}

/// Scopes requested by the device-flow login. `offline_access` is required for a refresh token.
pub const DEVICE_SCOPE: &str =
    "im:message im:message:readonly im:chat:read im:chat.members:read im:message.p2p_msg:get_as_user im:message.group_msg:get_as_user offline_access";

const DEVICE_AUTH_URL: &str = "https://accounts.feishu.cn/oauth/v1/device_authorization";
const TOKEN_V2_URL: &str = "https://open.feishu.cn/open-apis/authen/v2/oauth/token";

/// Minimal standard Base64 encoder for the HTTP Basic `client_id:client_secret` header.
pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Response fields of a successful device authorization request.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeviceAuth {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub(crate) fn parse_device_auth(v: &Value) -> Result<DeviceAuth, String> {
    let auth = DeviceAuth {
        device_code: str_of(&v["device_code"]),
        user_code: str_of(&v["user_code"]),
        verification_uri: str_of(&v["verification_uri"]),
        verification_uri_complete: nonempty(str_of(&v["verification_uri_complete"]))
            .unwrap_or_else(|| str_of(&v["verification_uri"])),
        expires_in: v["expires_in"].as_u64().unwrap_or(600),
        interval: v["interval"].as_u64().unwrap_or(5).max(1),
    };
    if auth.device_code.is_empty() || auth.user_code.is_empty() || auth.verification_uri_complete.is_empty() {
        return Err(format!(
            "设备授权响应缺少字段：{}",
            truncate(&v.to_string(), 160)
        ));
    }
    Ok(auth)
}

/// Calling `POST /oauth/v1/device_authorization` (Basic auth, form body).
fn device_authorize(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    scope: &str,
) -> Result<DeviceAuth, String> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    if app_id.is_empty() || app_secret.is_empty() {
        return Err("飞书授权登录需要填写 App ID 和 App Secret".to_string());
    }
    let mut scopes: Vec<&str> = scope.split_whitespace().collect();
    if !scopes.iter().any(|s| *s == "offline_access") {
        scopes.push("offline_access");
    }
    let body = format!(
        "client_id={}&scope={}",
        url_escape(app_id),
        url_escape(&scopes.join(" "))
    );
    let basic = base64_encode(format!("{app_id}:{app_secret}").as_bytes());
    let sent = agent
        .post(DEVICE_AUTH_URL)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .set("Authorization", &format!("Basic {basic}"))
        .send_string(&body);
    let text = match sent {
        Ok(resp) => resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?,
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            return Err(format_oauth_error(status, &body));
        }
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| format!("响应不是 JSON：{}", truncate(&text, 160)))?;
    parse_device_auth(&value)
}

pub(crate) enum DevicePoll {
    Pending,
    SlowDown,
    Token { access_token: String, refresh_token: Option<String> },
}

/// One poll of the device token endpoint; `authorization_pending` / `slow_down` are normal
/// states while the user has not yet approved the request.
pub(crate) fn parse_device_poll(status: u16, text: &str) -> Result<DevicePoll, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| format!("授权响应不是 JSON：{}", truncate(text, 160)))?;
    let token = nonempty(str_of(&value["access_token"]));
    let err = str_of(&value["error"]);
    if let Some(access_token) = token {
        return Ok(DevicePoll::Token {
            access_token,
            refresh_token: nonempty(str_of(&value["refresh_token"])),
        });
    }
    match err.as_str() {
        "authorization_pending" => Ok(DevicePoll::Pending),
        "slow_down" => Ok(DevicePoll::SlowDown),
        _ => {
            let code = value.get("code").and_then(Value::as_i64).unwrap_or(status as i64);
            Err(format_oauth_value(&value, code))
        }
    }
}

fn device_poll(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    device_code: &str,
) -> Result<DevicePoll, String> {
    let payload = json!({
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
        "device_code": device_code,
        "client_id": app_id,
        "client_secret": app_secret,
    });
    let sent = agent
        .post(TOKEN_V2_URL)
        .set("Content-Type", "application/json; charset=utf-8")
        .send_string(&payload.to_string());
    let (status, text) = match sent {
        Ok(resp) => (resp.status(), resp.into_string().map_err(|e| format!("读取响应失败：{e}"))?),
        Err(ureq::Error::Status(status, resp)) => (status, resp.into_string().unwrap_or_default()),
        Err(e) => return Err(format!("网络错误：{e}")),
    };
    parse_device_poll(status, &text)
}

/// Runs the RFC 8628 device flow: request a code, emit `Evt::DeviceCode`, poll until the user
/// approves (or the code expires / the flow is cancelled), then hand the token to the worker.
fn device_flow(
    agent: ureq::Agent,
    app_id: String,
    app_secret: String,
    scope: String,
    evt: Sender<Evt>,
    cmd: Sender<Cmd>,
    stop: Arc<AtomicBool>,
) {
    let auth = match device_authorize(&agent, &app_id, &app_secret, &scope) {
        Ok(a) => a,
        Err(e) => {
            let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
            return;
        }
    };
    let _ = evt.send(Evt::DeviceCode {
        user_code: auth.user_code.clone(),
        verification_uri: auth.verification_uri.clone(),
        verification_uri_complete: auth.verification_uri_complete.clone(),
        expires_in: auth.expires_in,
        interval: auth.interval,
    });
    let mut interval = auth.interval.max(1);
    let mut transient_failures = 0u32;
    let deadline = std::time::Instant::now() + Duration::from_secs(auth.expires_in.max(1));
    loop {
        // Sleep in short slices so a cancel (Logout / new login / leaving the page) is prompt.
        let mut waited = 0u64;
        let total = interval * 1000;
        while waited < total {
            if stop.load(Ordering::Acquire) {
                return;
            }
            let step = (total - waited).min(100);
            std::thread::sleep(Duration::from_millis(step));
            waited += step;
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        if std::time::Instant::now() >= deadline {
            let _ = evt.send(Evt::Failed {
                context: "connect".into(),
                error: "设备授权已过期，请重新发起授权登录".to_string(),
            });
            return;
        }
        match device_poll(&agent, &app_id, &app_secret, &auth.device_code) {
            Ok(DevicePoll::Pending) => transient_failures = 0,
            Ok(DevicePoll::SlowDown) => {
                transient_failures = 0;
                interval = (interval + 5).min(60);
            }
            Ok(DevicePoll::Token { access_token, refresh_token }) => {
                match fetch_user_profile(&agent, &access_token) {
                    Ok(user) => {
                        let _ = cmd.send(Cmd::DeviceToken {
                            app_id,
                            app_secret,
                            access_token,
                            refresh_token,
                            user,
                        });
                    }
                    Err(e) => {
                        let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
                    }
                }
                return;
            }
            Err(e) => {
                // Network hiccups while the user is in the browser must not abandon the flow;
                // only a terminal OAuth error (expired / denied / invalid request) ends polling.
                let transient = e.starts_with("网络错误")
                    || e.starts_with("读取响应失败")
                    || e.starts_with("授权响应不是 JSON");
                if !transient {
                    let _ = evt.send(Evt::Failed { context: "connect".into(), error: e });
                    return;
                }
                transient_failures += 1;
                if transient_failures >= 20 {
                    let _ = evt.send(Evt::Failed {
                        context: "connect".into(),
                        error: format!("设备授权轮询网络不可用：{e}"),
                    });
                    return;
                }
            }
        }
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


// ---- Feishu long connection (WebSocket + pbbp2.Frame) ----

/// One `pbbp2.Frame` protobuf message.
#[derive(Clone, Debug, Default)]
pub(crate) struct Frame {
    pub seq: u64,
    pub log_id: u64,
    pub service: i32,
    pub method: i32,
    pub headers: Vec<(String, String)>,
    pub payload: Vec<u8>,
}

impl Frame {
    pub(crate) fn ping(service: i32) -> Self {
        Self {
            seq: 0,
            log_id: 0,
            service,
            method: 0,
            headers: vec![("type".to_string(), "ping".to_string())],
            payload: Vec::new(),
        }
    }

    pub(crate) fn header(&self, key: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn put_ld(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    out.push(tag);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

/// Encodes a frame in ascending field order, matching the official SDK codec.
pub(crate) fn encode_frame(f: &Frame) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + f.payload.len());
    out.push(0x08);
    put_varint(&mut out, f.seq);
    out.push(0x10);
    put_varint(&mut out, f.log_id);
    out.push(0x18);
    put_varint(&mut out, f.service as u64);
    out.push(0x20);
    put_varint(&mut out, f.method as u64);
    for (k, v) in &f.headers {
        let mut h = Vec::with_capacity(k.len() + v.len() + 4);
        put_ld(&mut h, 0x0a, k.as_bytes());
        put_ld(&mut h, 0x12, v.as_bytes());
        put_ld(&mut out, 0x2a, &h);
    }
    put_ld(&mut out, 0x32, b"");
    put_ld(&mut out, 0x3a, b"");
    if !f.payload.is_empty() {
        put_ld(&mut out, 0x42, &f.payload);
    }
    put_ld(&mut out, 0x4a, b"");
    out
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v: u64 = 0;
    let mut shift = 0u32;
    loop {
        let b = *buf.get(*pos)?;
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        v |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
    }
}

fn read_ld<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = read_varint(buf, pos)? as usize;
    let end = pos.checked_add(len)?;
    let bytes = buf.get(*pos..end)?;
    *pos = end;
    Some(bytes)
}

pub(crate) fn decode_frame(buf: &[u8]) -> Option<Frame> {
    let mut f = Frame::default();
    let mut pos = 0usize;
    while pos < buf.len() {
        // Protobuf tags are varints: higher field numbers (frontier metadata, fields >= 16)
        // take more than one byte.
        let tag = read_varint(buf, &mut pos)?;
        let field = tag >> 3;
        let wire = (tag & 0x07) as u8;
        match field {
            1 if wire == 0 => f.seq = read_varint(buf, &mut pos)?,
            2 if wire == 0 => f.log_id = read_varint(buf, &mut pos)?,
            3 if wire == 0 => f.service = read_varint(buf, &mut pos)? as i32,
            4 if wire == 0 => f.method = read_varint(buf, &mut pos)? as i32,
            5 if wire == 2 => {
                let sub = read_ld(buf, &mut pos)?;
                let mut key = String::new();
                let mut val = String::new();
                let mut p = 0usize;
                while p < sub.len() {
                    let htag = read_varint(sub, &mut p)?;
                    match htag >> 3 {
                        1 if htag & 0x07 == 2 => {
                            let b = read_ld(sub, &mut p)?;
                            key = std::str::from_utf8(b).ok()?.to_string();
                        }
                        2 if htag & 0x07 == 2 => {
                            let b = read_ld(sub, &mut p)?;
                            val = std::str::from_utf8(b).ok()?.to_string();
                        }
                        _ => skip_field(sub, (htag & 0x07) as u8, &mut p)?,
                    }
                }
                f.headers.push((key, val));
            }
            6 | 7 | 9 if wire == 2 => {
                let _ = read_ld(buf, &mut pos)?;
            }
            8 if wire == 2 => f.payload = read_ld(buf, &mut pos)?.to_vec(),
            _ => skip_field(buf, wire, &mut pos)?,
        }
    }
    Some(f)
}

fn skip_field(buf: &[u8], wire: u8, pos: &mut usize) -> Option<()> {
    match wire {
        0 => {
            read_varint(buf, pos)?;
        }
        1 => {
            *pos = pos.checked_add(8)?;
            if *pos > buf.len() { return None; }
        }
        2 => {
            read_ld(buf, pos)?;
        }
        5 => {
            *pos = pos.checked_add(4)?;
            if *pos > buf.len() { return None; }
        }
        _ => return None,
    }
    Some(())
}

/// Echoes an inbound frame with `biz_rt` added and the 200 acknowledgement payload.
pub(crate) fn ack_frame(inbound: &Frame, biz_rt_ms: u64) -> Frame {
    let mut headers = inbound.headers.clone();
    headers.retain(|(k, _)| k != "biz_rt");
    headers.push(("biz_rt".to_string(), biz_rt_ms.to_string()));
    Frame {
        seq: inbound.seq,
        log_id: inbound.log_id,
        service: inbound.service,
        method: inbound.method,
        headers,
        payload: br#"{"code":200,"headers":null,"data":null}"#.to_vec(),
    }
}

fn set_tcp_timeouts(stream: &mut tungstenite::stream::MaybeTlsStream<std::net::TcpStream>, read: Duration, write: Duration) {
    use tungstenite::stream::MaybeTlsStream;
    match stream {
        MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_read_timeout(Some(read));
            let _ = tcp.set_write_timeout(Some(write));
        }
        MaybeTlsStream::NativeTls(tls) => {
            let tcp = tls.get_ref();
            let _ = tcp.set_read_timeout(Some(read));
            let _ = tcp.set_write_timeout(Some(write));
        }
        _ => {}
    }
}

fn ws_loop(agent: ureq::Agent, app_id: String, app_secret: String, account_key: String, tx: Sender<Evt>, stop: Arc<AtomicBool>) {
    let mut chat_names: HashMap<String, (Option<String>, HashMap<String, String>)> = HashMap::new();
    while !stop.load(Ordering::Acquire) {
        if let Err(e) = ws_session(&agent, &app_id, &app_secret, &account_key, &tx, &stop, &mut chat_names) {
            eprintln!("[feishu-ws] error: {e}");
            if !stop.load(Ordering::Acquire) {
                let _ = tx.send(Evt::Realtime { connected: false, error: Some(e) });
            }
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Best-effort chat title and member display names (open_id -> name) for a chat discovered
/// through an event. Group chat info carries a title; p2p chats with a bot take the peer's
/// member name instead of the raw open_id.
fn lookup_chat_meta(agent: &ureq::Agent, app_id: &str, app_secret: &str, chat_id: &str) -> (Option<String>, HashMap<String, String>) {
    let mut members = HashMap::new();
    let Ok(v) = call(agent, "POST", "/auth/v3/tenant_access_token/internal", "", Some(json!({"app_id": app_id, "app_secret": app_secret}))) else {
        return (None, members);
    };
    let token = str_of(&v["tenant_access_token"]);
    if token.is_empty() {
        return (None, members);
    }
    let members_path = format!("/im/v1/chats/{chat_id}/members?page_size=100&member_id_type=open_id");
    if let Ok(m) = call(agent, "GET", &members_path, &token, None) {
        if let Some(items) = m["data"]["items"].as_array() {
            for it in items {
                let id = str_of(&it["member_id"]);
                let name = str_of(&it["name"]);
                if !id.is_empty() && !name.is_empty() {
                    members.insert(id, name);
                }
            }
        }
    }
    let title = call(agent, "GET", &format!("/im/v1/chats/{chat_id}"), &token, None)
        .ok()
        .and_then(|c| nonempty(str_of(&c["data"]["name"])));
    (title, members)
}

fn event_meta_sender(payload: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(payload).ok()?;
    nonempty(str_of(&v["event"]["sender"]["sender_id"]["open_id"]))
}

fn event_meta_chat_type(payload: &[u8]) -> String {
    serde_json::from_slice::<Value>(payload)
        .ok()
        .map(|v| str_of(&v["event"]["message"]["chat_type"]))
        .unwrap_or_default()
}

/// Parses an `im.message.receive_v1` event payload into an [`Evt::Incoming`].
pub(crate) fn parse_event_payload(payload: &[u8], chat_name: Option<String>) -> Option<Evt> {
    let v: Value = serde_json::from_slice(payload).ok()?;
    if str_of(&v["header"]["event_type"]) != "im.message.receive_v1" {
        return None;
    }
    let ev = &v["event"];
    let msg = &ev["message"];
    let chat_id = str_of(&msg["chat_id"]);
    let sender_id = str_of(&ev["sender"]["sender_id"]["open_id"]);
    if chat_id.is_empty() || sender_id.is_empty() {
        return None;
    }
    let msg_type = str_of(&msg["message_type"]);
    let content = str_of(&msg["content"]);
    let create_time = match &msg["create_time"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let item = json!({
        "message_id": str_of(&msg["message_id"]),
        "msg_type": msg_type,
        "create_time": create_time,
        "sender": { "id": sender_id, "sender_type": "user" },
        "body": { "content": content },
        "mentions": msg.get("mentions").cloned().unwrap_or(Value::Null),
    });
    let message = parse_message(&item, &chat_id, "", &HashMap::new());
    Some(Evt::Incoming {
        chat_id,
        chat_type: str_of(&msg["chat_type"]),
        sender_id,
        message,
        chat_name,
    })
}

fn ws_session(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    account_key: &str,
    tx: &Sender<Evt>,
    stop: &AtomicBool,
    chat_names: &mut HashMap<String, (Option<String>, HashMap<String, String>)>,
) -> Result<(), String> {
    let v = call(
        agent,
        "POST",
        "https://open.feishu.cn/callback/ws/endpoint",
        "",
        Some(json!({ "AppID": app_id, "AppSecret": app_secret })),
    )?;
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    let url = str_of(&data["URL"]);
    if url.is_empty() {
        return Err("长连接地址为空".to_string());
    }
    let ping_interval = data["ClientConfig"]["PingInterval"]
        .as_u64()
        .filter(|n| *n > 0)
        .unwrap_or(120)
        .min(300);
    let service_id: i32 = url
        .split_once("service_id=")
        .and_then(|(_, rest)| rest.split(|c| c == '&' || c == '#').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let (mut socket, _resp) = tungstenite::connect(url.as_str()).map_err(|e| format!("连接长连接失败：{e}"))?;
    let ping_gap = Duration::from_secs(ping_interval);
    set_tcp_timeouts(socket.get_mut(), Duration::from_secs(5), Duration::from_secs(10));
    socket
        .send(tungstenite::Message::Binary(encode_frame(&Frame::ping(service_id))))
        .map_err(|e| format!("发送 ping 失败：{e}"))?;
    let host = url.split("://").nth(1).and_then(|r| r.split(&['/', '?'][..]).next()).unwrap_or("");
    eprintln!("[feishu-ws] connected host={host} service={service_id} ping={ping_interval}s");
    let _ = tx.send(Evt::Realtime { connected: true, error: None });
    let mut next_ping = std::time::Instant::now() + ping_gap;
    let mut fragments: HashMap<String, Vec<Option<Vec<u8>>>> = HashMap::new();
    let mut frames_seen: u64 = 0;
    let mut events_seen: u64 = 0;

    loop {
        if stop.load(Ordering::Acquire) {
            let _ = socket.close(None);
            return Ok(());
        }
        match socket.read() {
            Ok(tungstenite::Message::Binary(buf)) => {
                frames_seen += 1;
                if let Some(frame) = decode_frame(&buf) {
                    if frame.method == 1 && frame.header("type") == Some("event") {
                        events_seen += 1;
                    }
                }
                let _ = tx.send(Evt::WsStats { frames: frames_seen, events: events_seen });
                let Some(frame) = decode_frame(&buf) else {
                    eprintln!("[feishu-ws] undecodable binary len={}", buf.len());
                    continue;
                };
                eprintln!("[feishu-ws] binary len={} method={} type={:?}", buf.len(), frame.method, frame.header("type"));
                if frame.method == 0 {
                    // Control: pong may carry a new ClientConfig (not needed beyond ping).
                    if frame.header("type") == Some("pong") {
                        eprintln!("[feishu-ws] pong");
                    }
                    continue;
                }
                if frame.method != 1 {
                    continue;
                }
                let ftype = frame.header("type").unwrap_or("").to_string();
                if ftype != "event" {
                    eprintln!("[feishu-ws] data frame type={ftype} ignored");
                    continue;
                }
                eprintln!("[feishu-ws] event frame seq={} len={}", frame.seq, frame.payload.len());
                let received_at = std::time::Instant::now();
                let sum: usize = frame.header("sum").and_then(|s| s.parse().ok()).unwrap_or(1);
                let seq: usize = frame.header("seq").and_then(|s| s.parse().ok()).unwrap_or(0);
                let message_id = frame.header("message_id").unwrap_or("").to_string();
                let payload: Option<Vec<u8>> = if sum <= 1 {
                    Some(frame.payload.clone())
                } else {
                    let mut combined: Option<Vec<u8>> = None;
                    {
                        let slots = fragments.entry(message_id.clone()).or_insert_with(|| vec![None; sum]);
                        if slots.len() != sum {
                            *slots = vec![None; sum];
                        }
                        if seq < sum {
                            slots[seq] = Some(frame.payload.clone());
                        }
                        if slots.iter().all(Option::is_some) {
                            let mut bytes = Vec::new();
                            for slot in slots.iter().flatten() {
                                bytes.extend_from_slice(slot);
                            }
                            combined = Some(bytes);
                        }
                    }
                    if combined.is_some() {
                        fragments.remove(&message_id);
                    }
                    combined
                };
                if let Some(payload) = payload {
                    let ack = encode_frame(&ack_frame(&frame, received_at.elapsed().as_millis() as u64));
                    let _ = socket.send(tungstenite::Message::Binary(ack));
                    // Look up chat title and member names once per newly seen chat.
                    let event_meta = serde_json::from_slice::<Value>(&payload).ok().map(|v| {
                        (
                            str_of(&v["event"]["message"]["chat_id"]),
                            str_of(&v["event"]["sender"]["sender_id"]["open_id"]),
                            str_of(&v["event"]["message"]["chat_type"]),
                        )
                    });
                    let (chat_name, members) = match event_meta.and_then(|(cid, _, _)| {
                        if cid.is_empty() { return None; }
                        if let Some(meta) = chat_names.get(&cid) {
                            return Some((cid, meta.clone()));
                        }
                        let meta = lookup_chat_meta(agent, app_id, app_secret, &cid);
                        eprintln!("[feishu-ws] chat meta members={} title={:?}", meta.1.len(), meta.0);
                        chat_names.insert(cid.clone(), meta.clone());
                        Some((cid, meta))
                    }) {
                        Some((cid, (title, members))) => {
                            let sender_name = event_meta_sender(&payload).and_then(|sid| members.get(&sid).cloned());
                            let chat_type = event_meta_chat_type(&payload);
                            let name = title.or_else(|| if chat_type == "p2p" { sender_name.clone() } else { None });
                            let _ = cid;
                            (name, members)
                        }
                        None => (None, HashMap::new()),
                    };
                    match parse_event_payload(&payload, chat_name) {
                        Some(mut evt) => {
                            if let Evt::Incoming { chat_id, chat_type, sender_id, message, chat_name } = &mut evt {
                                if message.sender_name.is_none() {
                                    message.sender_name = members.get(sender_id.as_str()).cloned();
                                }
                                if chat_name.as_deref().unwrap_or("").is_empty() && chat_type == "p2p" {
                                    *chat_name = members.get(sender_id.as_str()).cloned();
                                }
                                let kind = if chat_type == "p2p" { "p2p" } else { "group" };
                                save_event_chat(
                                    account_key,
                                    chat_id,
                                    chat_name.as_deref().unwrap_or(""),
                                    kind,
                                    &preview_for(message.kind, &message.body),
                                    &message.time,
                                    if message.create_ms > 0 { message.create_ms } else { crate::model::now_ms() },
                                );
                            }
                            eprintln!("[feishu-ws] incoming event parsed len={}", payload.len());
                            let _ = tx.send(evt);
                        }
                        None => {
                            let preview = String::from_utf8_lossy(&payload[..payload.len().min(200)]).to_string();
                            eprintln!("[feishu-ws] event ignored: {preview}");
                        }
                    }
                }
            }
            Ok(tungstenite::Message::Ping(p)) => {
                eprintln!("[feishu-ws] ws ping len={}", p.len());
                let _ = socket.send(tungstenite::Message::Pong(p));
            }
            Ok(tungstenite::Message::Pong(_)) => {
                eprintln!("[feishu-ws] ws pong");
            }
            Ok(other) => {
                eprintln!("[feishu-ws] ws other {:?}", std::mem::discriminant(&other));
            }
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                eprintln!("[feishu-ws] read timeout kind={:?}", e.kind());
                let now = std::time::Instant::now();
                if now >= next_ping {
                    socket
                        .send(tungstenite::Message::Binary(encode_frame(&Frame::ping(service_id))))
                        .map_err(|e| format!("发送 ping 失败：{e}"))?;
                    next_ping = now + ping_gap;
                }
            }
            Err(e) => return Err(format!("长连接读取失败：{e}")),
        }
    }
}


// ---- Local persistence for event-only chats (p2p bot conversations) ----

fn event_chats_path(account_key: &str) -> Option<std::path::PathBuf> {
    let dirs = rune::dirs::AppDirs::new("dev.rune.feishu")?;
    // One file per bot account so multiple bots never mix their event-only p2p chats.
    let safe: String = account_key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let dir = dirs.data();
    if safe == "app_cli_abb26f46ce385d11" {
        // keep the pre-accounts single-account file readable for the built-in bot
        let legacy = dir.join("event_chats.json");
        if legacy.exists() { return Some(legacy); }
    }
    Some(dir.join(format!("event_chats-{safe}.json")))
}

fn load_event_chats(account_key: &str) -> Vec<Chat> {
    let Some(path) = event_chats_path(account_key) else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    let Ok(list) = serde_json::from_str::<Vec<Value>>(&text) else { return Vec::new() };
    list.into_iter()
        .filter_map(|v| {
            let id = str_of(&v["id"]);
            if id.is_empty() {
                return None;
            }
            Some(Chat {
                id,
                kind: nonempty(str_of(&v["kind"])).unwrap_or_else(|| "p2p".to_string()),
                name: nonempty(str_of(&v["name"])).unwrap_or_else(|| "飞书用户".to_string()),
                description: String::new(),
                preview: str_of(&v["preview"]),
                time: str_of(&v["time"]),
                time_ms: v["time_ms"].as_i64().unwrap_or(0),
                unread: 0,
                pinned: false,
                muted: false,
                bot: false,
                members: 0,
                from_event: true,
            })
        })
        .collect()
}

fn save_event_chat(account_key: &str, id: &str, name: &str, kind: &str, preview: &str, time: &str, time_ms: i64) {
    let Some(path) = event_chats_path(account_key) else { return };
    let mut list: Vec<Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let existing_name = list
        .iter()
        .find(|v| str_of(&v["id"]) == id)
        .map(|v| str_of(&v["name"]))
        .unwrap_or_default();
    let keep_name = if name.trim().is_empty() { existing_name } else { name.to_string() };
    list.retain(|v| str_of(&v["id"]) != id);
    list.push(json!({
        "id": id,
        "name": keep_name,
        "kind": kind,
        "preview": preview,
        "time": time,
        "time_ms": time_ms,
    }));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(&list) {
        let _ = std::fs::write(&path, text);
    }
}
