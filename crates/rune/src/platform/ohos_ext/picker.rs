#![allow(unsafe_code)]

//! Serialization and result mapping for OpenHarmony native document and photo pickers.
//!
//! Rust `RuntimeCore` hands us `FileDialogOptions` / `PhotoPickerOptions` on the UI thread after
//! a frame. We serialize a compact JSON request for the C++/ArkTS host bridge (which invokes
//! `DocumentViewPicker` or `photoAccessHelper.PhotoViewPicker` and copies selected content into
//! readable sandbox paths). ArkTS completes asynchronously via NAPI -> `complete_file_dialog`,
//! and we map its JSON reply onto Rune's `DialogOutcome`. No `serde_json` dependency so minimal
//! (`default-features = false`) `full-runtime` cross builds also compile.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::file_dialog::{FileDialogKind, FileDialogOptions, PhotoFilter, PhotoPickerOptions};
use rune_el::file_dialog::{DialogAnswer, DialogOutcome, FileDialogError, FileHandle};

static PRESENT_CB: OnceLock<usize> = OnceLock::new();

/// Registers the C++ `extern "C" fn(*const u8, usize) -> i32` dialog presenter (UI thread, first wins).
pub fn set_present_callback(cb: usize) {
    if cb != 0 {
        PRESENT_CB.get_or_init(|| cb);
    }
}

/// Presents a serialized picker request to ArkTS via C++; returns `false` when the bridge is
/// not registered or rejected the request (caller must answer the dialog so it cannot hang).
pub(crate) fn present_request(json: &str) -> bool {
    let Some(&addr) = PRESENT_CB.get() else {
        return false;
    };
    // SAFETY: registered from C++ as an `extern "C" fn(*const u8, usize) -> i32` function pointer.
    let f: extern "C" fn(*const u8, usize) -> i32 = unsafe { std::mem::transmute(addr) };
    f(json.as_ptr(), json.len()) == 0
}

pub(crate) fn json_escape(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                write!(out, "\\u{:04x}", c as u32).ok();
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_filters(opts: &FileDialogOptions, out: &mut String) {
    out.push('[');
    for (i, (label, exts)) in opts.filters.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        json_escape(label, out);
        out.push_str(",\"exts\":[");
        for (j, ext) in exts.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            json_escape(ext, out);
        }
        out.push_str("]}");
    }
    out.push(']');
}

/// Builds the JSON request for a document open/save/folder dialog.
pub(crate) fn file_request_json(
    id: u64,
    kind: FileDialogKind,
    multiple: bool,
    opts: &FileDialogOptions,
) -> String {
    let kind_name = match kind {
        FileDialogKind::Open => "open",
        FileDialogKind::Save => "save",
        FileDialogKind::Folder => "folder",
    };
    let mut out = String::with_capacity(160 + opts.title.len());
    out.push_str("{\"kind\":\"");
    out.push_str(kind_name);
    out.push_str("\",\"id\":");
    out.push_str(&id.to_string());
    out.push_str(",\"multiple\":");
    out.push_str(if multiple { "true" } else { "false" });
    out.push_str(",\"title\":");
    json_escape(&opts.title, &mut out);
    out.push_str(",\"fileName\":");
    match &opts.file_name {
        Some(name) => json_escape(name, &mut out),
        None => out.push_str("null"),
    }
    out.push_str(",\"filters\":");
    push_filters(opts, &mut out);
    out.push('}');
    out
}

/// Builds the JSON request for a photo library picker.
pub(crate) fn photo_request_json(id: u64, opts: &PhotoPickerOptions) -> String {
    let filter = match opts.filter {
        PhotoFilter::Images => "images",
        PhotoFilter::Videos => "videos",
        PhotoFilter::ImagesAndVideos => "images-and-videos",
    };
    let mut out = String::with_capacity(96);
    out.push_str("{\"kind\":\"photo\",\"id\":");
    out.push_str(&id.to_string());
    out.push_str(",\"multiple\":");
    let multi = opts.selection_limit.map_or(true, |n| n.get() > 1);
    out.push_str(if multi { "true" } else { "false" });
    out.push_str(",\"maxSelect\":");
    out.push_str(&opts.selection_limit.map_or(0usize, |n| n.get()).to_string());
    out.push_str(",\"filter\":\"");
    out.push_str(filter);
    out.push_str("\"}");
    out
}

#[derive(Debug, Clone, PartialEq)]
enum JVal {
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
    Bool(bool),
    Num,
    Null,
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", b as char, self.pos))
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\u escape".to_owned());
        }
        let s =
            std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).map_err(|e| e.to_string())?;
        let v = u32::from_str_radix(s, 16).map_err(|_| "bad hex in \\u escape".to_owned())?;
        self.pos += 4;
        Ok(v)
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "trailing escape".to_owned())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u1 = self.hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&u1) {
                                if self.pos + 2 <= self.bytes.len()
                                    && &self.bytes[self.pos..self.pos + 2] == b"\\u"
                                {
                                    self.pos += 2;
                                    let u2 = self.hex4()?;
                                    if (0xDC00..=0xDFFF).contains(&u2) {
                                        0x10000 + ((u1 - 0xD800) << 10) + (u2 - 0xDC00)
                                    } else {
                                        return Err("invalid low surrogate".to_owned());
                                    }
                                } else {
                                    return Err("unpaired high surrogate".to_owned());
                                }
                            } else {
                                u1
                            };
                            out.push(
                                char::from_u32(code)
                                    .ok_or_else(|| "bad unicode scalar".to_owned())?,
                            );
                        }
                        _ => return Err("unknown escape".to_owned()),
                    }
                }
                b if b < 0x20 => return Err("control byte in string".to_owned()),
                b if b < 0x80 => out.push(b as char),
                b => {
                    let start = self.pos - 1;
                    let len = if b >= 0xF0 {
                        4
                    } else if b >= 0xE0 {
                        3
                    } else {
                        2
                    };
                    let end = (start + len).min(self.bytes.len());
                    let s = std::str::from_utf8(&self.bytes[start..end])
                        .map_err(|_| "invalid UTF-8".to_owned())?;
                    out.push_str(s);
                    self.pos = start + len;
                }
            }
        }
        Err("unterminated string".to_owned())
    }

    fn value(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 32 {
            return Err("JSON nesting too deep".to_owned());
        }
        match self.peek() {
            Some(b'"') => self.string().map(JVal::Str),
            Some(b'{') => {
                self.pos += 1;
                let mut fields = Vec::new();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(JVal::Obj(fields));
                }
                loop {
                    let key = self.string()?;
                    self.expect(b':')?;
                    let val = self.value(depth + 1)?;
                    fields.push((key, val));
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(JVal::Obj(fields));
                        }
                        _ => return Err("expected ',' or '}'".to_owned()),
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(JVal::Arr(items));
                        }
                        _ => return Err("expected ',' or ']'".to_owned()),
                    }
                }
            }
            Some(b't') if self.bytes.get(self.pos..self.pos + 4) == Some(b"true") => {
                self.pos += 4;
                Ok(JVal::Bool(true))
            }
            Some(b'f') if self.bytes.get(self.pos..self.pos + 5) == Some(b"false") => {
                self.pos += 5;
                Ok(JVal::Bool(false))
            }
            Some(b'n') if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") => {
                self.pos += 4;
                Ok(JVal::Null)
            }
            Some(b'-' | b'0'..=b'9') => {
                while self.pos < self.bytes.len()
                    && matches!(
                        self.bytes[self.pos],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.pos += 1;
                }
                Ok(JVal::Num)
            }
            _ => Err(format!("unexpected token at byte {}", self.pos)),
        }
    }
}

/// Parses ArkTS's completion JSON (`{"paths":[...]}` or `{"cancelled":true}` or `{"error":"..."}`)
/// into the `DialogOutcome` expected by `RuntimeCore::answer_file_dialog`.
pub(crate) fn outcome_from_result(json: &str) -> DialogOutcome {
    let mut p = Parser {
        bytes: json.as_bytes(),
        pos: 0,
    };
    let parsed = p.value(0).and_then(|v| {
        if p.peek().is_some() {
            return Err("trailing characters after JSON value".to_owned());
        }
        Ok(v)
    });
    let root = match parsed {
        Ok(v) => v,
        Err(e) => {
            return Err(FileDialogError(format!(
                "malformed OHOS picker result: {e}"
            )));
        }
    };
    let JVal::Obj(fields) = root else {
        return Err(FileDialogError(
            "OHOS picker result is not a JSON object".to_owned(),
        ));
    };
    for (k, v) in &fields {
        if k == "error" {
            if let JVal::Str(msg) = v {
                if !msg.is_empty() {
                    return Err(FileDialogError(msg.clone()));
                }
            }
        }
    }
    for (k, v) in &fields {
        if k == "paths" {
            if let JVal::Arr(items) = v {
                let paths: Vec<PathBuf> = items
                    .iter()
                    .filter_map(|it| match it {
                        JVal::Str(s) if !s.is_empty() => Some(PathBuf::from(s)),
                        _ => None,
                    })
                    .collect();
                if paths.is_empty() {
                    return Ok(DialogAnswer::Handles(None));
                }
                return Ok(DialogAnswer::Handles(Some(
                    paths.into_iter().map(FileHandle::from_path).collect(),
                )));
            }
        }
    }
    for (k, v) in &fields {
        if k == "cancelled" && matches!(v, JVal::Bool(true)) {
            return Ok(DialogAnswer::Handles(None));
        }
    }
    Ok(DialogAnswer::Handles(None))
}

pub(crate) fn unavailable_dialog_outcome() -> DialogOutcome {
    Err(FileDialogError(
        "OpenHarmony file picker bridge is not registered".into(),
    ))
}
