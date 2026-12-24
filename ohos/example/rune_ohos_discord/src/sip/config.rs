//! SIP account configuration and sandbox persistence (background-thread file I/O only).

use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Clone, PartialEq, Eq)]
pub struct SipAccountConfig {
    pub server_host: String,
    pub sip_port: u16,
    pub username: String,
    pub password: String,
    pub display_name: String,
    pub register_enabled: bool,
    pub auto_answer: bool,
    pub external_ip: String,
}

impl std::fmt::Debug for SipAccountConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SipAccountConfig")
            .field("server_host", &self.server_host)
            .field("sip_port", &self.sip_port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("display_name", &self.display_name)
            .field("register_enabled", &self.register_enabled)
            .field("auto_answer", &self.auto_answer)
            .field("external_ip", &self.external_ip)
            .finish()
    }
}

impl Default for SipAccountConfig {
    fn default() -> Self {
        Self {
            server_host: String::new(),
            sip_port: 5060,
            username: String::new(),
            password: String::new(),
            display_name: "RuneCord".to_string(),
            register_enabled: true,
            auto_answer: false,
            external_ip: String::new(),
        }
    }
}

impl SipAccountConfig {
    pub fn is_configured(&self) -> bool {
        !self.server_host.trim().is_empty()
    }

    /// `sip:host:port` URI string without user part (registrar / default domain).
    pub fn server_uri(&self) -> String {
        format!("sip:{}:{}", self.server_host.trim(), self.sip_port)
    }

    /// Builds `sip:user@host:port` (or `sip:target` when target is already a full URI).
    pub fn dial_uri(&self, target: &str) -> String {
        let t = target.trim();
        if t.starts_with("sip:") || t.starts_with("sips:") {
            t.to_string()
        } else if t.contains('@') {
            format!("sip:{t}")
        } else {
            format!("sip:{t}@{}:{}", self.server_host.trim(), self.sip_port)
        }
    }
}

fn hex_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(s.len() / 2);
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    for chunk in b.chunks_exact(2) {
        out.push((nib(chunk[0])? << 4) | nib(chunk[1])?);
    }
    String::from_utf8(out).ok()
}

/// Encodes config with hex-encoded values (`key=hex\n`) so arbitrary unicode/special chars in
/// passwords never need escaping. Never logs the encoded string (it contains the password).
pub fn encode_config(c: &SipAccountConfig) -> String {
    format!(
        "v=1\nserver={}\nport={}\nuser={}\npass={}\ndisplay={}\nregister={}\nauto_answer={}\nexternal_ip={}\n",
        hex_encode(&c.server_host),
        c.sip_port,
        hex_encode(&c.username),
        hex_encode(&c.password),
        hex_encode(&c.display_name),
        if c.register_enabled { 1 } else { 0 },
        if c.auto_answer { 1 } else { 0 },
        hex_encode(&c.external_ip),
    )
}

pub fn decode_config(text: &str) -> Option<SipAccountConfig> {
    let mut c = SipAccountConfig::default();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        if k == "v" {
            continue;
        }
        if k == "port" {
            c.sip_port = v.parse::<u16>().unwrap_or(5060);
            continue;
        }
        if k == "register" {
            c.register_enabled = v.trim() == "1";
            continue;
        }
        if k == "auto_answer" {
            c.auto_answer = v.trim() == "1";
            continue;
        }
        let decoded = hex_decode(v)?;
        match k {
            "server" => c.server_host = decoded,
            "user" => c.username = decoded,
            "pass" => c.password = decoded,
            "display" => c.display_name = decoded,
            "external_ip" => c.external_ip = decoded,
            _ => {}
        }
    }
    Some(c)
}

pub fn config_path() -> PathBuf {
    rune::dirs::AppDirs::new("rune-cord")
        .map(|d| d.config().to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("sip_cfg_dir"))
        .join("sip_account.cfg")
}

/// Loads persisted config on a background thread; returns receiver polled by `poll_sip`.
pub fn load_config_async() -> mpsc::Receiver<Option<SipAccountConfig>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("sip-cfg-load".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let val = std::fs::read_to_string(config_path())
                .ok()
                .and_then(|s| decode_config(&s));
            let _ = tx.send(val);
        })
        .ok();
    rx
}

/// Saves config on a background thread via tmp+rename (atomic; never on UI thread).
pub fn save_config_async(cfg: SipAccountConfig) {
    std::thread::Builder::new()
        .name("sip-cfg-save".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let path = config_path();
            if let Some(dir) = path.parent() {
                if std::fs::create_dir_all(dir).is_err() {
                    return;
                }
                let tmp = dir.join("sip_account.cfg.tmp");
                if std::fs::write(&tmp, encode_config(&cfg)).is_ok() {
                    let _ = std::fs::rename(&tmp, &path);
                }
            }
        })
        .ok();
}
