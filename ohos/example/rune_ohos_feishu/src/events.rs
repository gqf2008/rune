//! Applying API worker events (`Evt`) to the app state.

use rune::Tx;

use crate::accounts;
use crate::api::Evt;
use crate::errors::friendly_error;
use crate::model;
use crate::model::Chat;
use crate::session::DevicePrompt;
use crate::State;

impl State {
    pub(crate) fn on_event(&mut self, ev: Evt, tx: &mut Tx) -> bool {
        match ev {
            Evt::DeviceCode { user_code, verification_uri: _, verification_uri_complete, expires_in, interval } => {
                self.device_prompt = Some(DevicePrompt {
                    user_code,
                    verification_uri_complete,
                    expires_in,
                    interval,
                });
                self.show_toast("授权码已生成：点「在浏览器打开授权页」并确认验证码", tx);
                true
            }
            Evt::Connected { user, mode, key, access_token, refresh_token, ws_gen } => {
                let (app_id, app_secret) = self.pending_login.take().map(|p| p.creds()).unwrap_or_default();
                // From here on only the new session's long connection may report.
                self.ws_gen = ws_gen;
                self.device_prompt = None;
                let previous = self.accounts.iter().find(|a| a.key == key).cloned();
                let acc = accounts::from_connected(
                    &key,
                    &mode,
                    &user,
                    &app_id,
                    &app_secret,
                    &access_token,
                    refresh_token.as_deref(),
                    previous.as_ref(),
                );
                accounts::upsert(&mut self.accounts, acc);
                accounts::save(&self.accounts);
                self.active_key = key;
                self.login_show_add = false;
                self.go_main(user, mode, tx);
                true
            }
            Evt::TokenRefreshed { access_token, refresh_token } => {
                if let Some(acc) = self.accounts.iter_mut().find(|a| a.key == self.active_key) {
                    acc.access_token = access_token;
                    if let Some(rt) = refresh_token {
                        acc.refresh_token = Some(rt);
                    }
                    accounts::save(&self.accounts);
                }
                false
            }
            Evt::Chats(items) => {
                if self.demo {
                    return false;
                }
                let mut next = items;
                for chat in next.iter_mut() {
                    if let Some(old) = self.chats.iter().find(|c| c.id == chat.id) {
                        chat.pinned = old.pinned;
                        chat.muted = old.muted;
                        if chat.preview.is_empty() {
                            chat.preview = old.preview.clone();
                            chat.time = old.time.clone();
                            chat.time_ms = old.time_ms;
                        }
                        if self.selected.as_deref() == Some(chat.id.as_str()) {
                            chat.unread = 0;
                        }
                    }
                }
                // Keep p2p bot chats created from long-connection events; the chats API omits them.
                for old in &self.chats {
                    if old.from_event && !next.iter().any(|c| c.id == old.id) {
                        next.push(old.clone());
                    }
                }
                next.sort_by(|a, b| b.time_ms.cmp(&a.time_ms));
                self.chats = next;
                self.chats_loaded = true;
                true
            }
            Evt::Incoming { chat_id, chat_type, sender_id: _, message, chat_name, ws_gen } => {
                if self.demo || ws_gen != self.ws_gen {
                    return false;
                }
                let viewing = self.selected.as_deref() == Some(chat_id.as_str()) && self.page.is_none();
                let time_ms = if message.create_ms > 0 { message.create_ms } else { model::now_ms() };
                let preview = model::preview_for(message.kind, &message.body);
                if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat_id) {
                    c.preview = preview;
                    c.time = message.time.clone();
                    c.time_ms = time_ms;
                    if !c.muted && !viewing {
                        c.unread += 1;
                    }
                } else {
                    let is_group = chat_type != "p2p";
                    let name = chat_name
                        .filter(|n| !n.trim().is_empty())
                        .unwrap_or_else(|| if is_group { "群聊".to_string() } else { "飞书用户".to_string() });
                    self.chats.insert(
                        0,
                        Chat {
                            id: chat_id.clone(),
                            kind: if is_group { "group".to_string() } else { "p2p".to_string() },
                            name,
                            description: String::new(),
                            preview,
                            time: message.time.clone(),
                            time_ms,
                            unread: if viewing || self.selected.as_deref() == Some(chat_id.as_str()) { 0 } else { 1 },
                            pinned: false,
                            muted: false,
                            bot: false,
                            members: 0,
                            from_event: true,
                        },
                    );
                    if self.messages.is_empty() && viewing {
                        // Trigger a history load so earlier messages appear above the event.
                        self.next_msgs_refresh = 0.0;
                    }
                }
                if viewing {
                    if !self.messages.iter().any(|m| m.id == message.id) {
                        self.messages.push(message);
                    }
                    self.mark_read(&chat_id);
                } else if !self.chats.iter().find(|c| c.id == chat_id).map(|c| c.muted).unwrap_or(false) {
                    self.show_toast("收到一条新消息", tx);
                }
                true
            }
            Evt::Messages { chat_id, items } => {
                if self.demo {
                    return false;
                }
                if let Some(last) = items.last() {
                    if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat_id) {
                        c.preview = model::preview_for(last.kind, &last.body);
                        c.time = last.time.clone();
                        c.time_ms = last.create_ms;
                    }
                }
                if self.selected.as_deref() == Some(chat_id.as_str()) {
                    let mut merged = items;
                    // Keep only local bubbles that are still in flight or failed; a sent local
                    // bubble is replaced by its server-history copy (same reload) so it never
                    // shows twice.
                    for local in self.messages.drain(..) {
                        if (local.pending || local.failed) && !merged.iter().any(|m| m.id == local.id) {
                            merged.push(local);
                        }
                    }
                    self.messages = merged;
                    true
                } else {
                    false
                }
            }
            Evt::Sent { chat_id: _, uuid, ok, error } => {
                let mut changed = false;
                if let Some(m) = self.messages.iter_mut().find(|m| m.id == uuid) {
                    m.pending = false;
                    m.failed = !ok;
                    changed = true;
                }
                if let Some(err) = error {
                    eprintln!("[feishu-api] send: {err}");
                    self.show_toast(friendly_error("send", &err), tx);
                }
                changed
            }
            Evt::Contacts { items, departments } => {
                if self.demo {
                    return false;
                }
                self.contacts = items;
                if !departments.is_empty() {
                    self.departments = departments;
                }
                self.contacts_loaded = true;
                true
            }
            Evt::Realtime { connected, error, ws_gen } => {
                if ws_gen != self.ws_gen {
                    return false;
                }
                if connected {
                    self.ws_state = 1;
                    self.ws_detail.clear();
                    self.ws_frames = 0;
                    self.ws_events = 0;
                    self.ws_error_shown = false;
                } else {
                    self.ws_state = 2;
                    self.ws_detail = error.unwrap_or_default();
                }
                true
            }
            Evt::WsStats { frames, events, ws_gen } => {
                if ws_gen != self.ws_gen {
                    return false;
                }
                let changed = self.ws_frames != frames || self.ws_events != events;
                self.ws_frames = frames;
                self.ws_events = events;
                changed
            }
            Evt::Failed { context, error } => {
                if context == "ws" {
                    if !self.ws_error_shown {
                        self.ws_error_shown = true;
                        eprintln!("[feishu-ws] {error}");
                        self.show_hint("实时消息连接中断，正在自动重连", tx);
                        return true;
                    }
                    return false;
                }
                if context == "connect" {
                    self.login_busy = false;
                    self.login_error = Some(error);
                    self.pending_login = None;
                    self.device_prompt = None;
                    true
                } else if context == "chats" {
                    self.chats_loaded = true;
                    eprintln!("[feishu-api] chats: {error}");
                    self.show_hint(friendly_error("chats", &error), tx);
                    true
                } else if context == "contacts" {
                    self.contacts_loaded = true;
                    eprintln!("[feishu-api] contacts: {error}");
                    self.show_hint(friendly_error("contacts", &error), tx);
                    true
                } else if context.starts_with("messages:") {
                    eprintln!("[feishu-api] {context}: {error}");
                    self.show_hint(friendly_error("messages", &error), tx);
                    true
                } else {
                    eprintln!("[feishu-api] {context}: {error}");
                    self.show_toast(friendly_error("generic", &error), tx);
                    true
                }
            }
        }
    }
}
