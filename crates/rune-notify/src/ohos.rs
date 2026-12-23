//! OpenHarmony local notification backend (`notificationManager` via ArkTS host hooks).
//!
//! `rune-notify` is a companion crate and cannot link `rune` (or the C++ host bridge) directly,
//! so — like `rune-transfer`'s clipboard backend — the OpenHarmony host registers a table of C
//! callbacks through `rune_notify_ohos_register_hooks`. The template C++ bridge calls ArkTS
//! `HostServices` on the ArkUI UI thread; permission prompts, delivered-notification listings and
//! notification taps answer asynchronously through `rune_notify_ohos_permission_result`,
//! `rune_notify_ohos_delivered_json` and `rune_notify_ohos_click_json`.

#![allow(unsafe_code)] // FFI callback table shared with the template's C++ bridge

use std::sync::{Mutex, OnceLock};

use crate::dispatch::{caught, deliver};
use crate::{Click, DeliveredNotification, Notification, Permission};

/// C callbacks implemented by the OpenHarmony host (`libentry.so`) on the ArkUI UI thread.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OhosNotifyCbs {
    /// Returns 1 when `isNotificationEnabledSync()` allows delivery, 0 otherwise.
    pub enabled: extern "C" fn() -> i32,
    /// Posts the JSON payload produced by [`post_json`]. Returns 1 when handed to ArkTS, 0 on failure.
    pub post_json: extern "C" fn(*const u8, usize) -> i32,
    /// Cancels the numeric notification ids in the JSON array (`[123, 456]`). Returns 1 on dispatch.
    pub cancel_ids: extern "C" fn(*const u8, usize) -> i32,
    /// Cancels the group name passed as raw UTF-8 bytes. Returns 1 on dispatch.
    pub cancel_group: extern "C" fn(*const u8, usize) -> i32,
    /// Copies cached delivered notifications as JSON into `out`; returns byte count or -1 if full.
    pub list_json: extern "C" fn(*mut u8, usize) -> isize,
    /// Starts `notificationManager.requestEnableNotification(context)`; completion arrives through
    /// `rune_notify_ohos_permission_result`. Returns 1 when started.
    pub request_enable: extern "C" fn() -> i32,
}

static CBS: OnceLock<OhosNotifyCbs> = OnceLock::new();

fn hooks() -> Option<OhosNotifyCbs> {
    CBS.get().copied()
}

/// Registers the host's C callbacks (idempotent for the process lifetime).
#[unsafe(no_mangle)]
pub extern "C" fn rune_notify_ohos_register_hooks(cbs: *const OhosNotifyCbs) -> i32 {
    if cbs.is_null() {
        return -1;
    }
    // SAFETY: caller passes a valid pointer to a static C table (null checked above).
    let table = unsafe { *cbs };
    match CBS.set(table) {
        Ok(()) => 0,
        Err(_) => 1, // already registered
    }
}

pub(crate) fn available() -> bool {
    hooks().is_some_and(|h| (h.enabled)() == 1)
}

pub(crate) fn permission(cb: impl FnOnce(Permission) + Send + 'static) {
    if hooks().is_none() {
        cb(Permission::Unavailable);
        return;
    }
    cb(current_permission());
}

fn current_permission() -> Permission {
    let Some(h) = hooks() else {
        return Permission::Unavailable;
    };
    if (h.enabled)() == 1 {
        Permission::Allowed
    } else {
        Permission::Denied
    }
}

fn pending_perm() -> &'static Mutex<Option<Box<dyn FnOnce(Permission) + Send>>> {
    static PENDING: OnceLock<Mutex<Option<Box<dyn FnOnce(Permission) + Send>>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(None))
}

pub(crate) fn request_permission(cb: impl FnOnce(Permission) + Send + 'static) {
    let Some(h) = hooks() else {
        cb(Permission::Unavailable);
        return;
    };
    *pending_perm().lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(cb));
    if (h.request_enable)() != 1 {
        if let Some(cb) = pending_perm()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            cb(current_permission());
        }
    }
}

pub(crate) fn post(n: &Notification) -> bool {
    let Some(h) = hooks() else {
        return false;
    };
    let json = post_json(n);
    (h.post_json)(json.as_ptr(), json.len()) == 1
}

pub(crate) fn remove(ids: &[&str]) {
    let Some(h) = hooks() else { return };
    let json = cancel_ids_json(ids);
    (h.cancel_ids)(json.as_ptr(), json.len());
}

pub(crate) fn remove_group(group: &str) {
    let Some(h) = hooks() else { return };
    (h.cancel_group)(group.as_ptr(), group.len());
}

pub(crate) fn delivered(cb: impl FnOnce(Vec<DeliveredNotification>) + Send + 'static) {
    let Some(h) = hooks() else {
        cb(Vec::new());
        return;
    };
    let mut buf = vec![0u8; 512 * 1024];
    let n = (h.list_json)(buf.as_mut_ptr(), buf.len());
    if n < 0 || n as usize > buf.len() {
        cb(Vec::new());
        return;
    }
    buf.truncate(n as usize);
    cb(String::from_utf8(buf)
        .map(|s| parse_delivered_json(&s))
        .unwrap_or_default());
}

/// FNV-1a 32-bit hash of the string id folded into HarmonyOS's positive signed 32-bit `id` field.
pub(crate) fn notification_num_id(id: &str) -> i32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in id.as_bytes() {
        hash ^= u32::from(*b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash & 0x7fff_ffff) as i32
}

pub(crate) fn click_json(n: &Notification) -> String {
    let mut out = String::with_capacity(32 + n.id.len());
    out.push_str("{\"id\":");
    push_json_string(&mut out, &n.id);
    out.push_str(",\"info\":[");
    for (i, (k, v)) in n.info.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        push_json_string(&mut out, k);
        out.push(',');
        push_json_string(&mut out, v);
        out.push(']');
    }
    out.push_str("]}");
    out
}

pub(crate) fn post_json(n: &Notification) -> String {
    let urgency = match n.urgency {
        crate::Urgency::Low => 0,
        crate::Urgency::Normal => 1,
        crate::Urgency::TimeSensitive | crate::Urgency::Critical => 2,
    };
    let slot = if n.sound && urgency >= 1 { 1 } else { 2 };
    let open_url = n
        .info
        .iter()
        .find(|(k, _)| k == "url")
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let mut out = String::with_capacity(160 + n.title.len() + n.body.len());
    out.push_str("{\"numId\":");
    out.push_str(&notification_num_id(&n.id).to_string());
    out.push_str(",\"slot\":");
    out.push_str(&slot.to_string());
    out.push_str(",\"urgency\":");
    out.push_str(&urgency.to_string());
    out.push_str(",\"id\":");
    push_json_string(&mut out, &n.id);
    out.push_str(",\"title\":");
    push_json_string(&mut out, &n.title);
    out.push_str(",\"body\":");
    push_json_string(&mut out, &n.body);
    out.push_str(",\"group\":");
    push_json_string(&mut out, n.group.as_deref().unwrap_or(""));
    out.push_str(",\"openUrl\":");
    push_json_string(&mut out, open_url);
    out.push_str(",\"clickJson\":");
    push_json_string(&mut out, &click_json(n));
    out.push('}');
    out
}

pub(crate) fn cancel_ids_json(ids: &[&str]) -> String {
    let mut out = String::from("[");
    for (i, id) in ids.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&notification_num_id(id).to_string());
    }
    out.push(']');
    out
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// --- Minimal JSON reader for host callbacks ---

#[derive(Debug, Clone, PartialEq)]
enum JVal {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn get(&self, key: &str) -> Option<&JVal> {
        match self {
            JVal::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn parse_value(&mut self, depth: usize) -> Option<JVal> {
        if depth > 32 {
            return None;
        }
        self.skip_ws();
        match self.bytes.get(self.pos)? {
            b'"' => self.parse_string().map(JVal::Str),
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b']') {
                        self.pos += 1;
                        return Some(JVal::Arr(items));
                    }
                    items.push(self.parse_value(depth + 1)?);
                    self.skip_ws();
                    match self.bytes.get(self.pos)? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Some(JVal::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.pos += 1;
                let mut pairs = Vec::new();
                loop {
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b'}') {
                        self.pos += 1;
                        return Some(JVal::Obj(pairs));
                    }
                    let key = self.parse_string()?;
                    self.skip_ws();
                    if self.bytes.get(self.pos) != Some(&b':') {
                        return None;
                    }
                    self.pos += 1;
                    pairs.push((key, self.parse_value(depth + 1)?));
                    self.skip_ws();
                    match self.bytes.get(self.pos)? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Some(JVal::Obj(pairs));
                        }
                        _ => return None,
                    }
                }
            }
            b't' if self.bytes.get(self.pos..self.pos + 4) == Some(b"true") => {
                self.pos += 4;
                Some(JVal::Bool(true))
            }
            b'f' if self.bytes.get(self.pos..self.pos + 5) == Some(b"false") => {
                self.pos += 5;
                Some(JVal::Bool(false))
            }
            b'n' if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") => {
                self.pos += 4;
                Some(JVal::Null)
            }
            _ => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && matches!(
                        self.bytes[self.pos],
                        b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
                    )
                {
                    self.pos += 1;
                }
                if self.pos == start {
                    return None;
                }
                std::str::from_utf8(&self.bytes[start..self.pos])
                    .ok()?
                    .parse()
                    .ok()
                    .map(JVal::Num)
            }
        }
    }
    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.bytes.get(self.pos)? != &b'"' {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'u' => {
                            let hi = u32::from_str_radix(
                                std::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?)
                                    .ok()?,
                                16,
                            )
                            .ok()?;
                            self.pos += 4;
                            if (0xd800..=0xdbff).contains(&hi)
                                && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                            {
                                let lo = u32::from_str_radix(
                                    std::str::from_utf8(
                                        self.bytes.get(self.pos + 2..self.pos + 6)?,
                                    )
                                    .ok()?,
                                    16,
                                )
                                .ok()?;
                                if (0xdc00..=0xdfff).contains(&lo) {
                                    self.pos += 6;
                                    let cp = 0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00);
                                    out.push(char::from_u32(cp)?);
                                    continue;
                                }
                            }
                            out.push(char::from_u32(hi)?);
                        }
                        _ => return None,
                    }
                }
                b if b < 0x80 => out.push(b as char),
                b => {
                    let width = if b >= 0xf0 {
                        4
                    } else if b >= 0xe0 {
                        3
                    } else {
                        2
                    };
                    let start = self.pos - 1;
                    let end = (start + width).min(self.bytes.len());
                    let s = std::str::from_utf8(&self.bytes[start..end]).ok()?;
                    out.push_str(s);
                    self.pos = end;
                }
            }
        }
        None
    }
}

fn parse_root(s: &str) -> Option<JVal> {
    let mut p = Parser {
        bytes: s.as_bytes(),
        pos: 0,
    };
    let v = p.parse_value(0)?;
    p.skip_ws();
    if p.pos == p.bytes.len() {
        Some(v)
    } else {
        None
    }
}

pub(crate) fn parse_delivered_json(s: &str) -> Vec<DeliveredNotification> {
    let Some(JVal::Arr(items)) = parse_root(s) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_owned();
            let group = item
                .get("group")
                .and_then(JVal::as_str)
                .filter(|g| !g.is_empty())
                .map(str::to_owned);
            let title = item
                .get("title")
                .and_then(JVal::as_str)
                .unwrap_or("")
                .to_owned();
            Some(DeliveredNotification { id, group, title })
        })
        .collect()
}

pub(crate) fn parse_click_json(s: &str) -> Option<Click> {
    let v = parse_root(s)?;
    let id = v.get("id")?.as_str()?.to_owned();
    let mut info = Vec::new();
    if let Some(JVal::Arr(pairs)) = v.get("info") {
        for p in pairs {
            if let JVal::Arr(kv) = p
                && kv.len() == 2
                && let (Some(k), Some(val)) = (kv[0].as_str(), kv[1].as_str())
            {
                info.push((k.to_owned(), val.to_owned()));
            }
        }
    }
    Some(Click { id, info })
}

fn pending_clicks() -> &'static Mutex<Vec<Click>> {
    static Q: OnceLock<Mutex<Vec<Click>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(Vec::new()))
}

pub(crate) fn drain_pending_clicks() -> Vec<Click> {
    pending_clicks()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain(..)
        .collect()
}

/// Called by the C++ bridge when ArkTS resolves `requestEnableNotification`.
#[unsafe(no_mangle)]
pub extern "C" fn rune_notify_ohos_permission_result(enabled: i32) {
    let result = caught("notification permission result", Permission::Denied, || {
        if enabled != 0 {
            Permission::Allowed
        } else {
            Permission::Denied
        }
    });
    if let Some(cb) = pending_perm()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        cb(result);
    }
    crate::deliver_permission(result);
}

/// Called by the C++ bridge when a notification's `WantAgent` delivers `runeNotifyClick`.
#[unsafe(no_mangle)]
pub extern "C" fn rune_notify_ohos_click_json(utf8: *const u8, len: usize) {
    if utf8.is_null() || len == 0 || len > 1024 * 1024 {
        return;
    }
    // SAFETY: C++ passes a live UTF-8 byte buffer of `len` bytes for the duration of this call.
    let bytes = unsafe { std::slice::from_raw_parts(utf8, len) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    caught("notification click", (), || {
        let Some(click) = parse_click_json(text) else {
            return;
        };
        let has_handler = crate::dispatch::handler()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some();
        if has_handler {
            deliver(click);
        } else {
            let mut q = pending_clicks().lock().unwrap_or_else(|e| e.into_inner());
            if q.len() < 16 {
                q.push(click);
            }
        }
    });
}

#[cfg(test)]
#[path = "ohos_tests.rs"]
mod tests;
