//! Embedded agent-wechat hub and its loopback HTTP client.
//!
//! The hub (`wechat_hub::start`) owns its own Tokio runtime inside its own
//! worker thread; this module keeps it alive and talks to its loopback HTTP
//! API with a tiny blocking HTTP/1.1 client so the Rune UI never blocks on
//! networking.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use serde_json::{Value, json};

pub const APP_ID: &str = "dev.rune.wechat";

#[derive(Clone, Debug)]
pub struct AccountInfo {
    pub id: String,
    pub alias: Option<String>,
    pub authenticated: bool,
    pub connection: String,
    pub own_username: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ThreadInfo {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub preview: String,
    pub time: String,
    pub unread: u32,
    pub pinned: bool,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgKind {
    Text,
    Image,
    Voice,
    Video,
    File,
    Sticker,
    Link,
    Location,
    RedPacket,
    Transfer,
    System,
    Other,
}

#[derive(Clone, Debug)]
pub struct MessageInfo {
    pub id: String,
    pub thread: String,
    pub outgoing: bool,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub body: String,
    pub time: String,
    pub kind: MsgKind,
    pub pending: bool,
    pub failed: bool,
}

#[derive(Clone, Debug)]
pub struct ContactInfo {
    pub id: String,
    pub name: String,
    pub alias: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OperationInfo {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub detail: String,
}

pub enum Cmd {
    ListAccounts,
    CreateAccount,
    StartLogin { account: String },
    PollOperation { account: String, op: String, want_qr: bool },
    CancelOperation { account: String, op: String },
    RefreshThreads { account: String },
    RefreshContacts { account: String },
    LoadMessages { account: String, thread: String },
    SendText { account: String, thread: String, text: String, client_id: String },
    Logout { account: String },
}

pub enum Evt {
    Ready,
    StartupError(String),
    Accounts(Vec<AccountInfo>),
    AccountCreated(String),
    Operation(OperationInfo),
    Qr { op: String, png: Vec<u8> },
    LoggedOut { account: String },
    Threads { account: String, items: Vec<ThreadInfo> },
    Contacts { account: String, items: Vec<ContactInfo> },
    Messages { account: String, thread: String, items: Vec<MessageInfo> },
    Sent { thread: String, client_id: String, ok: bool, error: Option<String> },
    Failed { context: String, error: String },
}

pub struct Backend {
    pub cmd_tx: Sender<Cmd>,
    pub evt_rx: Receiver<Evt>,
}

impl Backend {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// Starts the embedded hub on a dedicated thread and returns the UI-facing
/// backend handles. Any hub start failure is reported through `Evt::StartupError`.
pub fn spawn_backend() -> Backend {
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (evt_tx, evt_rx) = mpsc::channel::<Evt>();
    let _ = std::thread::Builder::new()
        .name("wechat-hub".into())
        .stack_size(2 * 1024 * 1024)
        .spawn(move || worker(cmd_rx, evt_tx));
    Backend { cmd_tx, evt_rx }
}

fn data_dir() -> std::path::PathBuf {
    if let Some(dirs) = rune::dirs::AppDirs::new(APP_ID) {
        return dirs.data().to_path_buf();
    }
    std::env::temp_dir().join("rune-wechat")
}

fn worker(cmd_rx: Receiver<Cmd>, evt_tx: Sender<Evt>) {
    // The hub creates the data directory itself with owner-only permissions (0700 / private DACL);
    // pre-creating it with default permissions would make hub startup reject it.
    let dir = data_dir();
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = evt_tx.send(Evt::StartupError(format!("无法启动异步运行时: {e}")));
            return;
        }
    };
    let options = wechat_hub::Options::new(&dir)
        .listen(SocketAddr::from(([127, 0, 0, 1], 0)))
        .token(make_token());
    let hub = match rt.block_on(wechat_hub::start(options)) {
        Ok(hub) => hub,
        Err(e) => {
            let _ = evt_tx.send(Evt::StartupError(format!("内嵌后端启动失败: {e:#}")));
            return;
        }
    };
    let client = HubClient { addr: hub.address(), token: hub.token().to_string() };
    let _ = evt_tx.send(Evt::Ready);
    let mut idem_seq: u64 = 0;
    loop {
        let cmd = match cmd_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => cmd,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        idem_seq = idem_seq.wrapping_add(1);
        let idem = format!("ohos-{}-{idem_seq}", std::process::id());
        handle(&client, cmd, &idem, &evt_tx);
    }
    // `hub` and `rt` stay alive for the whole worker loop.
}

fn make_token() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::time::SystemTime::now().hash(&mut h);
    std::process::id().hash(&mut h);
    (&h as *const _ as usize).hash(&mut h);
    let a = h.finish();
    std::time::SystemTime::now().hash(&mut h);
    let b = h.finish();
    format!("{a:016x}{b:016x}")
}

pub(crate) struct Resp {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
}

pub(crate) struct HubClient {
    pub(crate) addr: SocketAddr,
    pub(crate) token: String,
}

impl HubClient {
    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
        headers: &[(&str, &str)],
    ) -> Result<Resp, String> {
        let mut stream = TcpStream::connect_timeout(&self.addr, Duration::from_secs(5))
            .map_err(|e| format!("连接后端失败: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: */*\r\n",
            self.addr, self.token
        );
        if let Some(b) = body {
            req.push_str("Content-Type: application/json\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).map_err(|e| format!("发送请求失败: {e}"))?;
        if let Some(b) = body {
            stream.write_all(b).map_err(|e| format!("发送请求体失败: {e}"))?;
        }
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| format!("读取响应失败: {e}"))?;
        parse_http(&raw)
    }

    pub(crate) fn get_json(&self, path: &str) -> Result<Value, String> {
        let r = self.request("GET", path, None, &[])?;
        decode_json(r)
    }

    pub(crate) fn post_json(&self, path: &str, body: &Value, idem: Option<&str>) -> Result<(u16, Value), String> {
        let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        self.post_raw(path, Some(&bytes), idem)
    }

    /// POST with an empty body (routes declared with `Body::None`).
    pub(crate) fn post_empty(&self, path: &str) -> Result<(u16, Value), String> {
        self.post_raw(path, None, None)
    }

    fn post_raw(&self, path: &str, bytes: Option<&[u8]>, idem: Option<&str>) -> Result<(u16, Value), String> {
        let mut headers = Vec::new();
        if let Some(key) = idem {
            headers.push(("Idempotency-Key", key));
        }
        let r = self.request("POST", path, bytes, &headers)?;
        if r.status >= 400 && r.body.is_empty() {
            return Err(format!("HTTP {}", r.status));
        }
        let value = serde_json::from_slice::<Value>(&r.body)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&r.body).to_string()}));
        if r.status >= 400 {
            Err(error_text(r.status, &value))
        } else {
            Ok((r.status, value))
        }
    }

    pub(crate) fn delete_json(&self, path: &str) -> Result<Value, String> {
        let r = self.request("DELETE", path, None, &[])?;
        decode_json(r)
    }

    pub(crate) fn get_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let r = self.request("GET", path, None, &[])?;
        if r.status >= 400 {
            return Err(error_text(r.status, &serde_json::from_slice(&r.body).unwrap_or(Value::Null)));
        }
        Ok(r.body)
    }
}

pub(crate) fn error_text(status: u16, v: &Value) -> String {
    let msg = v
        .get("error")
        .and_then(|e| e.get("message").and_then(Value::as_str).or_else(|| e.as_str()))
        .or_else(|| v.get("message").and_then(Value::as_str))
        .or_else(|| v.get("code").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string());
    format!("HTTP {status}: {msg}")
}

fn decode_json(r: Resp) -> Result<Value, String> {
    let value = serde_json::from_slice::<Value>(&r.body)
        .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&r.body).to_string()}));
    if r.status >= 400 { Err(error_text(r.status, &value)) } else { Ok(value) }
}

pub(crate) fn parse_http(raw: &[u8]) -> Result<Resp, String> {
    let Some(pos) = find_sub(raw, b"\r\n\r\n") else {
        return Err("后端返回了不完整的 HTTP 响应".into());
    };
    let head = String::from_utf8_lossy(&raw[..pos]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("无法解析状态行: {status_line}"))?;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k == "content-length" {
                content_length = v.parse().ok();
            } else if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }
    let mut body = raw[pos + 4..].to_vec();
    if chunked {
        body = decode_chunked(&body)?;
    } else if let Some(n) = content_length {
        body.truncate(n.min(body.len()));
    }
    Ok(Resp { status, body })
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

pub(crate) fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let Some(eol) = find_sub(data, b"\r\n") else { return Err("chunked 响应不完整".into()) };
        let size_str = String::from_utf8_lossy(&data[..eol]);
        let size_str = size_str.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16).map_err(|_| "chunked 长度无效".to_string())?;
        data = &data[eol + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return Err("chunked 数据被截断".into());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

fn enc(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn handle(client: &HubClient, cmd: Cmd, idem: &str, evt: &Sender<Evt>) {
    match cmd {
        Cmd::ListAccounts => match list_accounts(client) {
            Ok(items) => { let _ = evt.send(Evt::Accounts(items)); }
            Err(e) => { let _ = evt.send(Evt::Failed { context: "list_accounts".into(), error: e }); }
        },
        Cmd::CreateAccount => match client.post_json("/v1/accounts", &json!({}), None) {
            Ok((_, v)) => {
                if let Some(id) = v.get("id").and_then(Value::as_str) {
                    let _ = evt.send(Evt::AccountCreated(id.to_string()));
                } else {
                    let _ = evt.send(Evt::Failed { context: "create_account".into(), error: v.to_string() });
                }
            }
            Err(e) => { let _ = evt.send(Evt::Failed { context: "create_account".into(), error: e }); }
        },
        Cmd::StartLogin { account } => {
            let path = format!("/v1/accounts/{}/auth/login", enc(&account));
            let body = json!({"strategy": "qr", "forceQr": true, "qrRefresh": {"mode": "auto", "maxRefreshes": 3}});
            match client.post_json(&path, &body, Some(idem)) {
                Ok((_, v)) => {
                    let op = parse_operation(&v);
                    let _ = evt.send(Evt::Operation(op));
                }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "login".into(), error: e }); }
            }
        }
        Cmd::PollOperation { account, op, want_qr } => {
            let path = format!("/v1/accounts/{}/account-operations/{}", enc(&account), enc(&op));
            match client.get_json(&path) {
                Ok(v) => {
                    let info = parse_operation(&v);
                    let terminal = matches!(info.state.as_str(), "failed" | "cancelled");
                    let _ = evt.send(Evt::Operation(info));
                    if want_qr && !terminal {
                        let qpath = format!("/v1/accounts/{}/account-operations/{}/qr", enc(&account), enc(&op));
                        match client.get_bytes(&qpath) {
                            Ok(png) => { let _ = evt.send(Evt::Qr { op, png }); }
                            Err(e) => { let _ = evt.send(Evt::Failed { context: "qr".into(), error: e }); }
                        }
                    }
                }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "operation".into(), error: e }); }
            }
        }
        Cmd::CancelOperation { account, op } => {
            let path = format!("/v1/accounts/{}/account-operations/{}", enc(&account), enc(&op));
            match client.delete_json(&path) {
                Ok(v) => {
                    let info = parse_operation(&v);
                    let _ = evt.send(Evt::Operation(info));
                }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "cancel_login".into(), error: e }); }
            }
        }
        Cmd::RefreshThreads { account } => {
            let path = format!("/v1/accounts/{}/threads?limit=80", enc(&account));
            match client.get_json(&path).map(|v| parse_threads(&v)) {
                Ok(items) => { let _ = evt.send(Evt::Threads { account, items }); }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "threads".into(), error: e }); }
            }
        }
        Cmd::RefreshContacts { account } => {
            let path = format!("/v1/accounts/{}/contacts?limit=300", enc(&account));
            match client.get_json(&path).map(|v| parse_contacts(&v)) {
                Ok(items) => { let _ = evt.send(Evt::Contacts { account, items }); }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "contacts".into(), error: e }); }
            }
        }
        Cmd::LoadMessages { account, thread } => {
            let path = format!("/v1/accounts/{}/threads/{}/messages?limit=80", enc(&account), enc(&thread));
            match client.get_json(&path).map(|v| parse_messages(&v, &thread)) {
                Ok(items) => { let _ = evt.send(Evt::Messages { account, thread, items }); }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "messages".into(), error: e }); }
            }
        }
        Cmd::SendText { account, thread, text, client_id } => {
            let path = format!("/v1/accounts/{}/sends", enc(&account));
            let body = json!({"kind": "text", "threadId": thread, "text": text});
            match client.post_json(&path, &body, Some(idem)) {
                Ok(_) => { let _ = evt.send(Evt::Sent { thread, client_id, ok: true, error: None }); }
                Err(e) => { let _ = evt.send(Evt::Sent { thread, client_id, ok: false, error: Some(e) }); }
            }
        }
        Cmd::Logout { account } => {
            let path = format!("/v1/accounts/{}/auth/logout-local", enc(&account));
            match client.post_empty(&path) {
                Ok(_) => { let _ = evt.send(Evt::LoggedOut { account }); }
                Err(e) => { let _ = evt.send(Evt::Failed { context: "logout".into(), error: e }); }
            }
        }
    }
}

pub(crate) fn list_accounts(client: &HubClient) -> Result<Vec<AccountInfo>, String> {
    let v = client.get_json("/v1/accounts")?;
    Ok(v.get("items").and_then(Value::as_array).map(|arr| arr.iter().map(parse_account).collect()).unwrap_or_default())
}

pub(crate) fn parse_account(v: &Value) -> AccountInfo {
    AccountInfo {
        id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        alias: v.get("alias").and_then(Value::as_str).map(str::to_owned),
        authenticated: v.get("authenticated").and_then(Value::as_bool).unwrap_or(false),
        connection: v.get("connection").and_then(Value::as_str).unwrap_or("disconnected").to_string(),
        own_username: v.get("ownUsername").and_then(Value::as_str).map(str::to_owned),
    }
}

pub(crate) fn parse_operation(v: &Value) -> OperationInfo {
    let mut detail = String::new();
    if let Some(result) = v.get("result") {
        if let Some(err) = result.get("error").and_then(Value::as_str) {
            detail = err.to_string();
        } else if let Some(code) = result.get("errorCode").and_then(Value::as_str) {
            detail = code.to_string();
        }
    }
    OperationInfo {
        id: v.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        kind: v.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
        state: v.get("state").and_then(Value::as_str).unwrap_or("").to_string(),
        detail,
    }
}

pub(crate) fn parse_threads(v: &Value) -> Vec<ThreadInfo> {
    let mut out = Vec::new();
    for item in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        if item.get("id").and_then(Value::as_str).is_none() {
            continue;
        }
        let id = item.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let name = item
            .get("displayName")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_string();
        let last = item.get("lastMessage");
        let preview = last.and_then(|m| m.get("text")).and_then(Value::as_str).unwrap_or("").to_string();
        let created = last.and_then(|m| m.get("createdAt")).and_then(Value::as_str).unwrap_or("");
        let unread = item.get("badgeCount").and_then(Value::as_u64).or_else(|| item.get("unreadCount").and_then(Value::as_u64)).unwrap_or(0) as u32;
        out.push(ThreadInfo {
            id,
            kind: item.get("kind").and_then(Value::as_str).unwrap_or("direct").to_string(),
            name,
            preview,
            time: list_time(created),
            unread,
            pinned: item.get("pinned").and_then(Value::as_bool).unwrap_or(false),
            muted: item.get("muted").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    out
}

pub(crate) fn parse_contacts(v: &Value) -> Vec<ContactInfo> {
    let mut out = Vec::new();
    for item in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        let name = item
            .get("displayName")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| item.get("nickname").and_then(Value::as_str).filter(|s| !s.is_empty()))
            .unwrap_or(id);
        out.push(ContactInfo {
            id: id.to_string(),
            name: name.to_string(),
            alias: item.get("alias").and_then(Value::as_str).map(str::to_owned),
        });
    }
    out
}

pub(crate) fn parse_messages(v: &Value, thread: &str) -> Vec<MessageInfo> {
    let mut out = Vec::new();
    for item in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        if item.get("id").and_then(Value::as_str).is_none() {
            continue;
        }
        let ty = item.get("type").and_then(Value::as_i64).unwrap_or(0);
        let app_ty = item.get("appMessageType").and_then(Value::as_i64).unwrap_or(0);
        let kind = classify(ty, app_ty);
        let raw_body = item.get("body").and_then(Value::as_str).unwrap_or("");
        let body = if raw_body.is_empty() {
            let link_title = item.get("link").and_then(|l| l.get("title")).and_then(Value::as_str).unwrap_or("");
            if link_title.is_empty() { kind.placeholder().to_string() } else { link_title.to_string() }
        } else {
            raw_body.to_string()
        };
        let direction = item.get("direction").and_then(Value::as_str).unwrap_or("");
        let sender = item.get("senderId").and_then(Value::as_str).map(str::to_owned);
        out.push(MessageInfo {
            id: item.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            thread: item.get("threadId").and_then(Value::as_str).unwrap_or(thread).to_string(),
            outgoing: direction == "outgoing",
            sender_name: None,
            sender,
            body,
            time: clock_time(item.get("createdAt").and_then(Value::as_str).unwrap_or("")),
            kind,
            pending: false,
            failed: false,
        });
    }
    out.reverse(); // API lists newest first; UI shows oldest -> newest
    out
}

pub(crate) fn classify(ty: i64, app_ty: i64) -> MsgKind {
    match ty {
        1 => MsgKind::Text,
        3 => MsgKind::Image,
        34 => MsgKind::Voice,
        43 => MsgKind::Video,
        47 => MsgKind::Sticker,
        49 => match app_ty {
            5 | 33 | 36 => MsgKind::Link,
            6 => MsgKind::File,
            8 => MsgKind::Sticker,
            19 | 57 => MsgKind::Text,
            _ => MsgKind::Other,
        },
        10000 | 10002 => MsgKind::System,
        _ => MsgKind::Other,
    }
}

impl MsgKind {
    fn placeholder(self) -> &'static str {
        match self {
            MsgKind::Text => "",
            MsgKind::Image => "[图片]",
            MsgKind::Voice => "[语音]",
            MsgKind::Video => "[视频]",
            MsgKind::File => "[文件]",
            MsgKind::Sticker => "[表情]",
            MsgKind::Link => "[链接]",
            MsgKind::Location => "[位置]",
            MsgKind::RedPacket => "[红包]",
            MsgKind::Transfer => "[转账]",
            MsgKind::System => "",
            MsgKind::Other => "[消息]",
        }
    }
}

fn parse_rfc3339(rfc: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(rfc.trim()).ok().map(|d| d.with_timezone(&Utc))
}

/// "HH:MM" in the device's local time, from an RFC 3339 timestamp.
pub fn clock_time(rfc: &str) -> String {
    match parse_rfc3339(rfc) {
        Some(d) => d.with_timezone(&Local).format("%H:%M").to_string(),
        None => String::new(),
    }
}

/// "HH:MM" for today's local date, "MM-DD" this year, "YYYY-MM-DD" otherwise.
pub fn list_time(rfc: &str) -> String {
    let Some(d) = parse_rfc3339(rfc) else { return String::new() };
    let local = d.with_timezone(&Local);
    let today = Local::now().date_naive();
    if local.date_naive() == today {
        local.format("%H:%M").to_string()
    } else if local.format("%Y").to_string() == today.format("%Y").to_string() {
        local.format("%m-%d").to_string()
    } else {
        local.format("%Y-%m-%d").to_string()
    }
}

/// "HH:MM" for the current local clock (used for optimistic outgoing messages).
pub fn clock_time_now() -> String {
    Local::now().format("%H:%M").to_string()
}
