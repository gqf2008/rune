//! Account sessions: connecting a bot or a user identity, switching between saved bots,
//! logging out, and the transitions between the login and main screens.

use std::time::Duration;

use rune::{TextEdit, Tx};

use crate::accounts;
use crate::api::{self, Cmd};
use crate::demo;
use crate::model::UserProfile;
use crate::{Mock, Panel, Screen, State, Tab};

/// Device-flow prompt shown on the login page while waiting for browser / Feishu approval.
#[derive(Clone, Debug, Default)]
pub struct DevicePrompt {
    pub user_code: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub(crate) enum PendingLogin {
    App { app_id: String, app_secret: String },
    /// A saved OAuth account reconnecting with its refresh token.
    OAuth { app_id: String, app_secret: String },
    /// A device authorization waiting for the user's approval in a browser.
    Device { app_id: String, app_secret: String },
}

impl PendingLogin {
    pub(crate) fn creds(&self) -> (String, String) {
        match self {
            Self::App { app_id, app_secret }
            | Self::OAuth { app_id, app_secret }
            | Self::Device { app_id, app_secret } => (app_id.clone(), app_secret.clone()),
        }
    }

    /// A device authorization still waits for approval; it ends only when approved, refused,
    /// expired or cancelled.
    pub(crate) fn is_device(&self) -> bool {
        matches!(self, Self::Device { .. })
    }
}

impl State {
    /// The login form field mounted under `key`.
    pub(crate) fn login_field_mut(&mut self, key: &'static str) -> &mut TextEdit {
        match key {
            "login-app-id" => &mut self.login_app_id,
            "login-app-secret" => &mut self.login_app_secret,
            _ => &mut self.login_user_token,
        }
    }

    /// Masks the secret login fields again; called wherever the login form is left, so a
    /// revealed App Secret is never shown on a later visit.
    fn conceal_login_secrets(&mut self) {
        for edit in [&mut self.login_app_secret, &mut self.login_user_token] {
            if edit.is_revealed() {
                edit.set_revealed(false);
            }
        }
    }

    /// Starts connecting to the Feishu Open Platform with the fields entered on the login page.
    pub fn connect(&mut self, tx: &mut Tx) {
        if self.login_busy {
            return;
        }
        let app_id = self.login_app_id.text.trim().to_string();
        let app_secret = self.login_app_secret.text.trim().to_string();
        let user_token = self.login_user_token.text.trim().to_string();
        if user_token.is_empty() && (app_id.is_empty() || app_secret.is_empty()) {
            self.login_error = Some("请填写 App ID 与 App Secret，或填写 User Access Token".to_string());
            tx.wake_after(Duration::from_millis(60));
            return;
        }
        self.login_error = None;
        self.login_busy = true;
        self.pending_login = Some(PendingLogin::App { app_id: app_id.clone(), app_secret: app_secret.clone() });
        self.api.send(Cmd::Connect { app_id, app_secret, user_token });
        tx.wake_after(Duration::from_millis(250));
    }

    /// Starts the Feishu OAuth 2.0 Device Authorization Grant with the App ID / App Secret
    /// entered on the form. No redirect URL is needed: the worker requests a user code from
    /// `accounts.feishu.cn` and polls until the user approves it in a browser or the Feishu app.
    pub fn device_begin(&mut self, tx: &mut Tx) {
        if self.login_busy {
            return;
        }
        let app_id = self.login_app_id.text.trim().to_string();
        let app_secret = self.login_app_secret.text.trim().to_string();
        if app_id.is_empty() || app_secret.is_empty() {
            self.login_error = Some("授权登录需要 App ID 和 App Secret：可在上方点选已保存的 bot，或手动填写".to_string());
            tx.wake_after(Duration::from_millis(60));
            return;
        }
        self.login_error = None;
        self.login_busy = true;
        self.device_prompt = None;
        self.pending_login = Some(PendingLogin::Device { app_id: app_id.clone(), app_secret: app_secret.clone() });
        self.api.send(Cmd::DeviceStart { app_id, app_secret, scope: crate::oauth::DEVICE_SCOPE.to_string() });
        tx.wake_after(Duration::from_millis(250));
    }

    /// Opens the add-bot / authorization form over the current screen. A running session (or the
    /// demo) keeps going in the background: it is replaced only when the new login succeeds.
    pub fn open_add_form(&mut self, tx: &mut Tx) {
        self.login_add_from_main = self.screen == Screen::Main;
        self.auto_connect = false;
        self.screen = Screen::Login;
        self.login_show_add = true;
        self.login_error = None;
        tx.wake_after(Duration::from_millis(30));
    }

    /// Stops waiting for the device authorization approval.
    pub fn device_cancel(&mut self, tx: &mut Tx) {
        self.api.send(Cmd::DeviceCancel);
        self.device_prompt = None;
        self.pending_login = None;
        self.login_busy = false;
        self.login_error = None;
        tx.wake_after(Duration::from_millis(40));
    }

    /// Opens the device verification page (with the user code prefilled) in the system browser.
    pub fn device_open(&mut self, tx: &mut Tx) {
        let Some(prompt) = self.device_prompt.clone() else { return };
        match tx.open_url(&prompt.verification_uri_complete) {
            Ok(()) => {
                self.login_error = None;
                self.show_toast("已在浏览器打开授权页：确认验证码后会自动完成登录", tx);
            }
            Err(e) => self.login_error = Some(format!("无法打开浏览器：{e}")),
        }
    }

    /// Copies a saved bot's App ID / App Secret into the login form so the device flow can
    /// authorize that bot's app.
    pub fn fill_creds_from_account(&mut self, key: &str, tx: &mut Tx) {
        let Some(acc) = self.accounts.iter().find(|a| a.key == key).cloned() else { return };
        self.login_app_id.clear();
        self.login_app_id.insert(acc.app_id.trim());
        self.login_app_secret.clear();
        self.login_app_secret.insert(acc.app_secret.trim());
        self.login_error = None;
        tx.wake_after(Duration::from_millis(30));
    }

    /// Logs in with a saved bot account (one tap on the chooser / accounts page).
    pub fn choose_account(&mut self, key: &str, tx: &mut Tx) {
        if self.login_busy {
            return;
        }
        let Some(acc) = self.accounts.iter().find(|a| a.key == key).cloned() else { return };
        self.conceal_login_secrets();
        if !acc.can_reconnect() {
            self.login_error = Some("该 bot 缺少登录凭证，请重新添加".to_string());
            tx.wake_after(Duration::from_millis(30));
            return;
        }
        self.stop_media_sessions();
        self.demo = false;
        self.page = None;
        self.selected = None;
        self.messages.clear();
        self.chats.clear();
        self.chats_loaded = false;
        self.contacts.clear();
        self.contacts_loaded = false;
        self.departments.clear();
        self.account = None;
        self.screen = Screen::Login;
        self.login_busy = true;
        self.login_error = None;
        self.device_prompt = None;
        self.login_show_add = false;
        self.login_add_from_main = false;
        self.ws_state = 0;
        self.ws_detail.clear();
        self.ws_frames = 0;
        self.ws_events = 0;
        // A fresh worker drops the previous session and its long connection.
        self.api = api::spawn();
        if acc.is_oauth() {
            self.pending_login = Some(PendingLogin::OAuth { app_id: acc.app_id.clone(), app_secret: acc.app_secret.clone() });
            self.api.send(Cmd::ConnectOAuth { app_id: acc.app_id.clone(), app_secret: acc.app_secret.clone(), refresh_token: acc.refresh_token.clone().unwrap_or_default() });
        } else {
            self.pending_login = Some(PendingLogin::App { app_id: acc.app_id.clone(), app_secret: acc.app_secret.clone() });
            self.api.send(Cmd::Connect { app_id: acc.app_id.clone(), app_secret: acc.app_secret.clone(), user_token: String::new() });
        }
        tx.wake_after(Duration::from_millis(250));
    }

    /// Removes a saved bot from the list (logging it out first when it is active).
    pub fn remove_account(&mut self, key: &str, tx: &mut Tx) {
        self.accounts.retain(|a| a.key != key);
        accounts::save(&self.accounts);
        if self.active_key == key {
            self.logout(tx);
        } else {
            self.login_show_add = self.accounts.is_empty();
            tx.wake_after(Duration::from_millis(40));
        }
    }

    /// Leaves the add-bot form: back to the screen it was opened over (the running session's
    /// accounts page), or to the saved-bot chooser when nobody is logged in. A pending device
    /// authorization is dropped; the running session itself is not touched.
    pub fn back_to_accounts(&mut self, tx: &mut Tx) {
        // A pending device authorization must not outlive the form that shows its code.
        if self.pending_login.as_ref().is_some_and(PendingLogin::is_device) {
            self.api.send(Cmd::DeviceCancel);
            self.device_prompt = None;
            self.pending_login = None;
            self.login_busy = false;
        }
        self.conceal_login_secrets();
        if self.login_add_from_main {
            self.login_add_from_main = false;
            self.login_show_add = false;
            self.screen = Screen::Main;
        } else if !self.accounts.is_empty() {
            self.login_show_add = false;
        } else {
            return;
        }
        self.login_error = None;
        tx.wake_after(Duration::from_millis(30));
    }

    pub fn enter_demo(&mut self, tx: &mut Tx) {
        self.conceal_login_secrets();
        // A device authorization whose form was left for the demo must not log in later on.
        if self.pending_login.as_ref().is_some_and(PendingLogin::is_device) {
            self.device_cancel(tx);
        }
        self.login_add_from_main = false;
        self.demo = true;
        self.demo_jobs.clear();
        self.account = Some(demo::account());
        self.auth_mode = "demo".to_string();
        self.screen = Screen::Main;
        self.page = None;
        self.tab = Tab::Chats;
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.chats = demo::chats();
        self.chats_loaded = true;
        self.contacts = demo::contacts();
        self.contacts_loaded = true;
        self.departments = demo::departments();
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.login_error = None;
        self.login_busy = false;
        self.toast = None;
        self.stop_media_sessions();
        self.mock = Mock::default();
        self.selected_contact = None;
        self.next_chats_refresh = 0.0;
        self.next_msgs_refresh = 0.0;
        tx.wake_after(Duration::from_millis(200));
    }

    pub(crate) fn go_main(&mut self, user: UserProfile, mode: String, tx: &mut Tx) {
        self.conceal_login_secrets();
        self.login_add_from_main = false;
        self.demo = false;
        self.demo_jobs.clear();
        self.account = Some(user);
        self.auth_mode = mode;
        self.screen = Screen::Main;
        self.tab = Tab::Chats;
        self.page = None;
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.login_busy = false;
        self.login_error = None;
        self.device_prompt = None;
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.chats.clear();
        self.chats_loaded = false;
        self.contacts.clear();
        self.contacts_loaded = false;
        self.departments.clear();
        self.mock = Mock::default();
        self.selected_contact = None;
        self.ws_error_shown = false;
        self.ws_state = 0;
        self.ws_detail.clear();
        self.ws_frames = 0;
        self.ws_events = 0;
        self.toast = None;
        self.api.send(Cmd::RefreshChats);
        self.api.send(Cmd::RefreshContacts);
        self.next_chats_refresh = tx.clock + 10.0;
        tx.wake_after(Duration::from_millis(200));
    }

    pub fn logout(&mut self, tx: &mut Tx) {
        self.conceal_login_secrets();
        self.login_add_from_main = false;
        self.stop_media_sessions();
        if !self.demo {
            self.api.send(Cmd::DeviceCancel);
            self.api.send(Cmd::Logout);
        }
        // Drop the old worker (and its long connection); a fresh idle worker is ready for the
        // next account chooser / login.
        self.api = api::spawn();
        self.active_key.clear();
        self.pending_login = None;
        self.demo = false;
        self.demo_jobs.clear();
        self.mock = Mock::default();
        self.selected_contact = None;
        self.page = None;
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.tab = Tab::Chats;
        self.contacts.clear();
        self.contacts_loaded = false;
        self.departments.clear();
        self.chats.clear();
        self.chats_loaded = false;
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.account = None;
        self.auth_mode.clear();
        self.login_busy = false;
        self.login_error = None;
        self.device_prompt = None;
        self.login_show_add = self.accounts.is_empty();
        self.ws_state = 0;
        self.ws_detail.clear();
        self.ws_frames = 0;
        self.ws_events = 0;
        self.screen = Screen::Login;
        self.toast = None;
        tx.wake_after(Duration::from_millis(150));
    }

    /// Stops any active call audio/camera, voice recording/playback and scan request.
    fn stop_media_sessions(&mut self) {
        self.stop_call_media();
        if let Some(rec) = self.voice_rec.take() {
            rec.cancel();
        }
        self.voice_auto_stop = None;
        self.voice_playing = None;
        self.media_target = None;
        self.scan_requested = false;
        self.scan_auto_pending = false;
    }
}
