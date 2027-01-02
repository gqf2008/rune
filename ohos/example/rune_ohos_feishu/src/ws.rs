//! Feishu event long connection: `pbbp2.Frame` protobuf frames over a WebSocket, message
//! events, and the local list of chats that only events reveal.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::{Value, json};

use crate::api::{call, Evt, nonempty, str_of};
use crate::messages::parse_message;
use crate::model::{Chat, preview_for};

/// Starts the long-connection thread for one session. `ws_gen` is that session's generation and is
/// stamped on everything the thread emits.
pub(crate) fn spawn_ws(
    agent: &ureq::Agent,
    app_id: &str,
    app_secret: &str,
    key: &str,
    tx: &Sender<Evt>,
    stop: &Arc<AtomicBool>,
    ws_gen: u64,
) {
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
        .spawn(move || ws_loop(ws_agent, ws_aid, ws_asec, ws_key, ws_tx, ws_stop, ws_gen));
}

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

fn ws_loop(
    agent: ureq::Agent,
    app_id: String,
    app_secret: String,
    account_key: String,
    tx: Sender<Evt>,
    stop: Arc<AtomicBool>,
    ws_gen: u64,
) {
    let mut chat_names: HashMap<String, (Option<String>, HashMap<String, String>)> = HashMap::new();
    while !stop.load(Ordering::Acquire) {
        if let Err(e) = ws_session(&agent, &app_id, &app_secret, &account_key, &tx, &stop, &mut chat_names, ws_gen) {
            eprintln!("[feishu-ws] error: {e}");
            if !stop.load(Ordering::Acquire) {
                let _ = tx.send(Evt::Realtime { connected: false, error: Some(e), ws_gen });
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

/// Parses an `im.message.receive_v1` event payload into an [`Evt::Incoming`] tagged with the
/// `ws_gen` of the connection that received it.
pub(crate) fn parse_event_payload(payload: &[u8], chat_name: Option<String>, ws_gen: u64) -> Option<Evt> {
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
        ws_gen,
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
    ws_gen: u64,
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
    let _ = tx.send(Evt::Realtime { connected: true, error: None, ws_gen });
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
                let _ = tx.send(Evt::WsStats { frames: frames_seen, events: events_seen, ws_gen });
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
                    match parse_event_payload(&payload, chat_name, ws_gen) {
                        Some(mut evt) => {
                            if let Evt::Incoming { chat_id, chat_type, sender_id, message, chat_name, .. } = &mut evt {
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
    let dir = dirs.data();
    // keep the pre-accounts single-account file readable for the bot it was written for
    if legacy_single_account(account_key, option_env!("FEISHU_APP_ID").unwrap_or("")) {
        let legacy = dir.join("event_chats.json");
        if legacy.exists() { return Some(legacy); }
    }
    // One file per bot account so multiple bots never mix their event-only p2p chats.
    Some(dir.join(format!("event_chats-{}.json", safe_account_key(account_key))))
}

/// `account_key` reduced to the characters a file name can hold.
pub(crate) fn safe_account_key(account_key: &str) -> String {
    account_key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

/// Builds from before saved accounts kept one bot's event-only chats in a shared
/// `event_chats.json`. It belongs to `builtin_app_id`, the bot whose credentials are baked
/// into this build; `builtin_app_id` is empty for a build without any.
pub(crate) fn legacy_single_account(account_key: &str, builtin_app_id: &str) -> bool {
    !builtin_app_id.is_empty() && account_key == format!("app:{builtin_app_id}")
}

pub(crate) fn load_event_chats(account_key: &str) -> Vec<Chat> {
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
