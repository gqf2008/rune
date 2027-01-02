//! Real device capabilities for the OpenHarmony build: system barcode scanner, camera
//! capture/recording, photo-library picks and media playback. Server-side Feishu APIs stay
//! mocked (demo mode); this module only drives local hardware through the template bridge.
//!
//! Requests are JSON strings sent to `HostServices.deviceRequest` in ArkTS on the UI thread:
//! `{"id":N,"op":"scan"|"scan_album"|"photo"|"video"|"open_media", ...}`. ArkTS answers
//! asynchronously through `NativeBridge.completeDevice(id, json)`, which reaches
//! [`rune_ohos_device_complete`] below, queues an event for `poll`, and wakes the host loop.
//! Other targets report the bridge as unavailable so the UI keeps its offline demo behavior.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

/// Asynchronous answers from the device bridge, drained by the app's `poll`.
pub enum DeviceEvt {
    /// Barcode / QR text from the camera scanner or a picked image.
    Scan { value: String, from_album: bool },
    /// System camera produced a photo (bytes read off the UI thread).
    Photo { bytes: Vec<u8>, name: String },
    /// System camera recorded a video into the app cache.
    Video { path: String, uri: String, duration_ms: u32, size: u64 },
    /// Photo library pick: bytes read off the UI thread, with the thread that asked.
    AlbumPhoto { bytes: Vec<u8>, name: String, thread: String },
    /// User dismissed the scanner / camera / picker.
    Cancelled { op: String },
    /// A device operation failed; `op` names the request (`scan`, `photo`, `album` …).
    Error { op: String, message: String },
    /// System media player launch succeeded or failed.
    MediaOpened { error: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKind {
    Scan,
    ScanAlbum,
    Photo,
    Video,
    OpenMedia,
}

impl PendingKind {
    fn op(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::ScanAlbum => "scan_album",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::OpenMedia => "open_media",
        }
    }
}

struct Channel {
    tx: Sender<DeviceEvt>,
    rx: Mutex<Receiver<DeviceEvt>>,
}

fn channel() -> &'static Channel {
    static CH: OnceLock<Channel> = OnceLock::new();
    CH.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        Channel { tx, rx: Mutex::new(rx) }
    })
}

fn pending() -> &'static Mutex<HashMap<u64, PendingKind>> {
    static P: OnceLock<Mutex<HashMap<u64, PendingKind>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Queues an event for the app's `poll` and wakes the host frame loop.
pub fn emit(evt: DeviceEvt) {
    let _ = channel().tx.send(evt);
    wake_host();
}

/// Drains all device events queued since the last call.
pub fn poll_events() -> Vec<DeviceEvt> {
    let guard = channel().rx.lock();
    let Ok(rx) = guard else { return Vec::new() };
    let mut out = Vec::new();
    while let Ok(evt) = rx.try_recv() {
        out.push(evt);
    }
    out
}

/// Whether the OpenHarmony device bridge is registered.
pub fn available() -> bool {
    imp::available()
}

fn send(id: u64, kind: PendingKind, extra: &str) -> bool {
    if !imp::available() {
        return false;
    }
    let mut json = format!("{{\"id\":{id},\"op\":\"{}\"", kind.op());
    if !extra.is_empty() {
        json.push(',');
        json.push_str(extra);
    }
    json.push('}');
    if imp::send(&json) {
        if let Ok(mut pending) = pending().lock() {
            pending.insert(id, kind);
        }
        true
    } else {
        false
    }
}

/// Opens the system camera scanner (ScanKit default UI). The page stays behind it while the
/// user frames a code; cancelling reports [`DeviceEvt::Cancelled`].
pub fn scan(id: u64) -> bool {
    send(id, PendingKind::Scan, "")
}

/// Picks an image from the system photo library and decodes a QR/barcode in it.
pub fn scan_album(id: u64) -> bool {
    send(id, PendingKind::ScanAlbum, "")
}

/// Opens the system camera in photo mode; the captured photo is read into memory.
pub fn capture_photo(id: u64) -> bool {
    send(id, PendingKind::Photo, "")
}

/// Opens the system camera in video mode and records a clip into the app cache.
pub fn capture_video(id: u64) -> bool {
    send(id, PendingKind::Video, "")
}

/// Asks the system to open a captured media URI in its player.
pub fn open_media(id: u64, uri: &str) -> bool {
    let mut uri_json = String::new();
    json_escape(uri, &mut uri_json);
    send(id, PendingKind::OpenMedia, &format!("\"uri\":{uri_json}"))
}

fn json_escape(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Handles `completeDevice` from ArkTS. Runs on the UI thread.
fn on_complete(id: u64, text: &str) {
    let kind = pending().lock().ok().and_then(|mut p| p.remove(&id));
    let Some(kind) = kind else { return };
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let cancelled = v.get("cancelled").and_then(Value::as_bool).unwrap_or(false);
    let error = v.get("error").and_then(Value::as_str).map(str::to_string);
    if !ok {
        if cancelled {
            emit(DeviceEvt::Cancelled { op: kind.op().to_string() });
        } else {
            emit(DeviceEvt::Error {
                op: kind.op().to_string(),
                message: error.unwrap_or_else(|| "设备操作失败".to_string()),
            });
        }
        return;
    }
    let text_of = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    match kind {
        PendingKind::Scan | PendingKind::ScanAlbum => emit(DeviceEvt::Scan {
            value: text_of("value"),
            from_album: kind == PendingKind::ScanAlbum,
        }),
        PendingKind::Photo => {
            let path = text_of("path");
            let name = file_name(&path, "photo.jpg");
            spawn_read(path, move |res| match res {
                Ok(bytes) => emit(DeviceEvt::Photo { bytes, name }),
                Err(e) => emit(DeviceEvt::Error { op: "photo".to_string(), message: e }),
            });
        }
        PendingKind::Video => emit(DeviceEvt::Video {
            path: text_of("path"),
            uri: text_of("uri"),
            duration_ms: v.get("durationMs").and_then(Value::as_u64).unwrap_or(0) as u32,
            size: v.get("size").and_then(Value::as_u64).unwrap_or(0),
        }),
        PendingKind::OpenMedia => emit(DeviceEvt::MediaOpened { error: None }),
    }
}

/// Reads a picked photo from the library on a worker thread, then queues it for `poll`.
pub fn read_album_photo(handle: rune::FileHandle, thread: String) {
    let name = handle.name().to_string();
    let name = if name.is_empty() { "photo.jpg".to_string() } else { name };
    let _ = std::thread::Builder::new().name("feishu-photo-read".into()).spawn(move || {
        match handle.read_bytes() {
            Ok(bytes) => emit(DeviceEvt::AlbumPhoto { bytes, name, thread }),
            Err(e) => emit(DeviceEvt::Error { op: "album".to_string(), message: format!("读取照片失败：{e}") }),
        }
    });
}

fn spawn_read(path: String, done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("feishu-photo-read".into()).spawn(move || {
        match std::fs::read(&path) {
            Ok(bytes) if !bytes.is_empty() => done(Ok(bytes)),
            Ok(_) => done(Err("相机返回了空文件".to_string())),
            Err(e) => done(Err(format!("读取相机照片失败：{e}"))),
        }
    });
}

fn file_name(path: &str, fallback: &str) -> String {
    path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(fallback).to_string()
}

fn wake_host() {
    imp::wake_host();
}

#[cfg(target_env = "ohos")]
mod imp {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static REQUEST_CB: AtomicUsize = AtomicUsize::new(0);

    /// Registered by the C++ host bridge: `extern "C" fn(*const u8, usize) -> i32`.
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_ohos_set_device_request_callback(cb: usize) {
        if cb != 0 {
            REQUEST_CB.store(cb, Ordering::Release);
        }
    }

    /// Called by `NativeBridge.completeDevice(id, json)` on the UI thread.
    ///
    /// # Safety
    /// `utf8` must point to `len` readable UTF-8 bytes.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rune_ohos_device_complete(id: u64, utf8: *const u8, len: usize) -> i32 {
        if utf8.is_null() {
            return -1;
        }
        // SAFETY: caller guarantees `utf8` is readable for `len` bytes.
        let slice = unsafe { std::slice::from_raw_parts(utf8, len) };
        let Ok(text) = std::str::from_utf8(slice) else {
            return -1;
        };
        super::on_complete(id, text);
        0
    }

    pub fn available() -> bool {
        REQUEST_CB.load(Ordering::Acquire) != 0
    }

    pub fn send(json: &str) -> bool {
        let addr = REQUEST_CB.load(Ordering::Acquire);
        if addr == 0 {
            return false;
        }
        // SAFETY: registered from C++ as `extern "C" fn(*const u8, usize) -> i32` on the UI thread.
        let f: extern "C" fn(*const u8, usize) -> i32 = unsafe { std::mem::transmute(addr) };
        f(json.as_ptr(), json.len()) == 0
    }

    pub fn wake_host() {
        unsafe extern "C" {
            fn rune_ohos_wake_host();
        }
        // SAFETY: exported by the linked `rune` crate; just wakes the host loop.
        unsafe { rune_ohos_wake_host() };
    }
}

#[cfg(not(target_env = "ohos"))]
mod imp {
    pub fn available() -> bool {
        false
    }

    pub fn send(_json: &str) -> bool {
        false
    }

    pub fn wake_host() {}
}
