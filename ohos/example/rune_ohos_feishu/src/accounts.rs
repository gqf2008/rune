//! Saved bot accounts (`accounts.json` in the app data directory) for the multi-bot login
//! chooser and OAuth accounts.
//!
//! Note: this example stores credentials in the app-private sandbox file in plain text so the
//! desktop host and OHOS keep working without extra platform bridges; a production client should
//! keep App Secret on a server and store OAuth refresh tokens in the OS secure store
//! (Keychain/DPAPI/libsecret/OHOS Asset Store Kit).

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::UserProfile;

#[derive(Clone, Debug, Default)]
pub struct Account {
    /// Stable account id: `app:<app_id>` or `oauth:<app_id>:<open_id>`.
    pub key: String,
    pub app_id: String,
    pub app_secret: String,
    /// `tenant_access_token` (bot app) or `user_access_token` (Feishu OAuth).
    pub mode: String,
    pub name: String,
    pub open_id: String,
    pub avatar_url: Option<String>,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub last_used_ms: i64,
    pub unread: u32,
}

impl Account {
    pub fn is_oauth(&self) -> bool {
        self.mode == "user_access_token"
    }

    pub fn can_reconnect(&self) -> bool {
        if self.app_id.trim().is_empty() {
            return false;
        }
        if self.is_oauth() {
            self.refresh_token.as_deref().is_some_and(|t| !t.trim().is_empty())
        } else {
            !self.app_secret.trim().is_empty()
        }
    }
}

fn path() -> Option<PathBuf> {
    let dirs = rune::dirs::AppDirs::new("dev.rune.feishu")?;
    Some(dirs.data().join("accounts.json"))
}

fn str_of(v: &Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

pub fn load() -> Vec<Account> {
    let Some(path) = path() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    let Ok(list) = serde_json::from_str::<Vec<Value>>(&text) else { return Vec::new() };
    list.into_iter()
        .filter_map(|v| {
            let app_id = str_of(&v["app_id"]);
            let key = str_of(&v["key"]);
            if key.is_empty() && app_id.is_empty() {
                return None;
            }
            let key = if key.is_empty() {
                format!("app:{app_id}")
            } else {
                key
            };
            Some(Account {
                key,
                app_id,
                app_secret: str_of(&v["app_secret"]),
                mode: if str_of(&v["mode"]).is_empty() { "tenant_access_token".to_string() } else { str_of(&v["mode"]) },
                name: if str_of(&v["name"]).is_empty() { "飞书机器人".to_string() } else { str_of(&v["name"]) },
                open_id: str_of(&v["open_id"]),
                avatar_url: if str_of(&v["avatar_url"]).is_empty() { None } else { Some(str_of(&v["avatar_url"])) },
                access_token: str_of(&v["access_token"]),
                refresh_token: if str_of(&v["refresh_token"]).is_empty() { None } else { Some(str_of(&v["refresh_token"])) },
                last_used_ms: v["last_used_ms"].as_i64().unwrap_or(0),
                unread: v["unread"].as_u64().unwrap_or(0) as u32,
            })
        })
        .collect()
}

pub fn save(list: &[Account]) {
    let Some(path) = path() else { return };
    let json_list: Vec<Value> = list
        .iter()
        .map(|a| {
            json!({
                "key": a.key,
                "app_id": a.app_id,
                "app_secret": a.app_secret,
                "mode": a.mode,
                "name": a.name,
                "open_id": a.open_id,
                "avatar_url": a.avatar_url,
                "access_token": a.access_token,
                "refresh_token": a.refresh_token,
                "last_used_ms": a.last_used_ms,
                "unread": a.unread,
            })
        })
        .collect();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(&json_list) {
        let _ = std::fs::write(&path, text);
    }
}

/// Updates (or inserts) an account in `list` and returns its index.
pub fn upsert(list: &mut Vec<Account>, account: Account) -> usize {
    if let Some(idx) = list.iter().position(|a| a.key == account.key) {
        let unread = list[idx].unread;
        list[idx] = Account { unread, ..account };
        idx
    } else {
        list.push(account);
        list.len() - 1
    }
}

/// Builds the account entry recorded after a successful login.
pub fn from_connected(
    key: &str,
    mode: &str,
    user: &UserProfile,
    app_id: &str,
    app_secret: &str,
    access_token: &str,
    refresh_token: Option<&str>,
    previous: Option<&Account>,
) -> Account {
    Account {
        key: key.to_string(),
        app_id: app_id.to_string(),
        app_secret: app_secret.to_string(),
        mode: mode.to_string(),
        name: user.name.clone(),
        open_id: user.open_id.clone(),
        avatar_url: user.avatar_url.clone(),
        access_token: access_token.to_string(),
        refresh_token: refresh_token.map(str::to_string).or_else(|| previous.and_then(|p| p.refresh_token.clone())),
        last_used_ms: crate::model::now_ms(),
        unread: 0,
    }
}
