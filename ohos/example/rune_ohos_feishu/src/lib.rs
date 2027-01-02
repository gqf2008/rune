//! 飞书（Rune 全平台示例）— a Feishu/Lark client built with Rune.
//!
//! Talks to the Feishu Open Platform (`open.feishu.cn/open-apis`) with a user access token
//! or an app's tenant access token. An offline demo mode with sample data is available for
//! previewing the UI without credentials; device features on OpenHarmony (scan, camera,
//! photos, microphone, speaker) are real.

mod accounts;
mod api;
mod demo;
mod device;
mod icons;
mod media;
mod mock_data;
mod model;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{App, AppSpec, AudioClipPlayer, Camera, Cx, El, Image, ImageCache, Recorder, TextEdit, Titlebar, Tx, Waker};

use accounts::Account;
use api::{Api, Cmd, Evt};
use model::{Chat, Contact, Department, Message, MsgKind, UserProfile};
use theme::Palette;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Login,
    Main,
}

/// Bottom navigation tabs of the main screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Chats,
    Contacts,
    Workspace,
    Me,
}

/// Full-screen pages pushed above the tabs (with a back button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Search,
    Scan,
    ChatInfo,
    ContactProfile,
    Settings,
    General,
    About,
    Connections,
    Accounts,
    DocViewer,
    AppCalendar,
    AppTask,
    AppApproval,
    AppAttendance,
    AppBitable,
    AppGeneric,
    AppDoc,
}

/// Extra input panel shown under the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    None,
    Emoji,
    Plus,
}

/// Message-list filter chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatFilter {
    #[default]
    All,
    Unread,
    P2p,
    Group,
}

/// Demo interaction state for the Feishu example (calls, scan, viewer, filters …).
pub struct Mock {
    pub history: Vec<Page>,
    pub view_image: Option<String>,
    pub call: Option<Call>,
    pub call_muted: bool,
    pub call_speaker: bool,
    pub scan_state: u8,
    pub scan_result: Option<String>,
    pub doc: usize,
    pub app: String,
    pub filter: ChatFilter,
    pub search_query: TextEdit,
    pub group_pick: Vec<String>,
    pub approved: Vec<usize>,
    pub tasks_done: Vec<usize>,
    pub checked_in: bool,
    pub incoming_seq: u64,
    pub next_incoming_at: f64,
    pub selected_doc: usize,
    pub notify_on: bool,
    pub sound: bool,
    pub vibrate: bool,
}

impl Default for Mock {
    fn default() -> Self {
        Self {
            history: Vec::new(),
            view_image: None,
            call: None,
            call_muted: false,
            call_speaker: false,
            scan_state: 0,
            scan_result: None,
            doc: 0,
            app: "doc".to_string(),
            filter: ChatFilter::All,
            search_query: TextEdit::default(),
            group_pick: Vec::new(),
            approved: Vec::new(),
            tasks_done: Vec::new(),
            checked_in: false,
            incoming_seq: 0,
            next_incoming_at: 0.0,
            selected_doc: 0,
            notify_on: true,
            sound: true,
            vibrate: true,
        }
    }
}

/// A voice/video call shown as a full-screen overlay (real mic loopback + live camera preview).
#[derive(Clone)]
pub struct Call {
    pub thread: String,
    pub name: String,
    pub started_at: f64,
    pub connected_at: Option<f64>,
    pub video: bool,
    pub elapsed: u32,
}

/// Device-flow prompt shown on the login page while waiting for browser / Feishu approval.
#[derive(Clone, Debug, Default)]
pub struct DevicePrompt {
    pub user_code: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

enum PendingLogin {
    App { app_id: String, app_secret: String },
    OAuth { app_id: String, app_secret: String },
}

impl PendingLogin {
    fn creds(&self) -> (String, String) {
        match self {
            Self::App { app_id, app_secret } | Self::OAuth { app_id, app_secret } => (app_id.clone(), app_secret.clone()),
        }
    }
}

pub struct State {
    pub api: Api,
    pub screen: Screen,
    pub dark_override: Option<bool>,
    pub account: Option<UserProfile>,
    /// `demo`, `user_access_token` or `tenant_access_token`.
    pub auth_mode: String,
    pub login_app_id: TextEdit,
    pub login_app_secret: TextEdit,
    pub login_user_token: TextEdit,
    pub login_error: Option<String>,
    pub login_busy: bool,
    auto_connect: bool,
    /// Saved bot accounts (multiple bots can be kept; pick one on the login screen).
    pub accounts: Vec<Account>,
    /// Login screen shows the add-bot form instead of the saved-bot chooser.
    pub login_show_add: bool,
    /// Active device authorization prompt (None until the server returns a user code).
    pub device_prompt: Option<DevicePrompt>,
    /// Key of the currently connected account.
    pub active_key: String,
    pending_login: Option<PendingLogin>,
    // Main
    pub demo: bool,
    pub chats: Vec<Chat>,
    pub chats_loaded: bool,
    pub selected: Option<String>,
    pub messages: Vec<Message>,
    pub draft: TextEdit,
    next_chats_refresh: f64,
    next_msgs_refresh: f64,
    pending_seq: u64,
    demo_jobs: Vec<demo::Job>,
    pub toast: Option<(String, f64)>,
    /// Subtle transient status for background/intermediate failures: shown as a small line in the
    /// desktop custom titlebar (and a thin strip on mobile) instead of a toast with raw HTTP text.
    pub hint: Option<(String, f64)>,
    pub tab: Tab,
    pub page: Option<Page>,
    /// The "+" popup menu in the chats header.
    pub chat_plus_open: bool,
    pub panel: Panel,
    pub contacts: Vec<Contact>,
    pub contacts_loaded: bool,
    pub departments: Vec<Department>,
    pub selected_contact: Option<String>,
    pub mock: Mock,
    // Real device media (see `media.rs` / `device.rs`).
    pub media_cache: ImageCache,
    pub media_waker: Option<Waker>,
    pub images: HashMap<String, Image>,
    pub voices: HashMap<String, media::VoiceClip>,
    pub videos: HashMap<String, media::VideoClip>,
    pub voice_rec: Option<Recorder>,
    pub voice_auto_stop: Option<f64>,
    pub voice_playing: Option<(String, AudioClipPlayer)>,
    pub call_audio: Option<media::CallAudio>,
    pub call_camera: Option<Camera>,
    pub call_audio_error: Option<String>,
    pub call_camera_failed: Option<String>,
    pub call_mic_level: f32,
    pub next_device_id: u64,
    pub media_target: Option<String>,
    pub scan_requested: bool,
    pub scan_auto_pending: bool,
    ws_error_shown: bool,
    /// Long-connection state: 0 idle/unavailable, 1 connected, 2 failed.
    pub ws_state: u8,
    pub ws_detail: String,
    pub ws_frames: u64,
    pub ws_events: u64,
}

impl Default for State {
    fn default() -> Self {
        let api = api::spawn();
        let waker: Waker = Arc::new(|| {});
        let start_in_demo = std::env::var_os("FEISHU_DEMO").is_some()
            || std::env::var_os("FEISHU_DEMO_VIEW").is_some();
        let (screen, demo, account, auth_mode, chats, chats_loaded, contacts, departments, contacts_loaded) = if start_in_demo {
            (
                Screen::Main,
                true,
                Some(demo::account()),
                "demo".to_string(),
                demo::chats(),
                true,
                demo::contacts(),
                demo::departments(),
                true,
            )
        } else {
            (Screen::Login, false, None, String::new(), Vec::new(), false, Vec::new(), Vec::new(), false)
        };
        let mut st = Self {
            api,
            screen,
            dark_override: None,
            account,
            auth_mode,
            login_app_id: TextEdit::default(),
            login_app_secret: TextEdit::default(),
            login_user_token: TextEdit::default(),
            login_error: None,
            login_busy: false,
            auto_connect: std::env::var_os("FEISHU_AUTOCONNECT").is_some() || has_builtin_credentials(),
            accounts: Vec::new(),
            login_show_add: true,
            device_prompt: None,
            active_key: String::new(),
            pending_login: None,
            demo,
            chats,
            chats_loaded,
            selected: None,
            messages: Vec::new(),
            draft: TextEdit::default(),
            next_chats_refresh: 0.0,
            next_msgs_refresh: 0.0,
            pending_seq: 0,
            demo_jobs: Vec::new(),
            toast: None,
            hint: None,
            tab: Tab::Chats,
            page: None,
            chat_plus_open: false,
            panel: Panel::None,
            contacts,
            contacts_loaded,
            departments,
            selected_contact: None,
            mock: Mock::default(),
            media_cache: ImageCache::new(waker),
            media_waker: None,
            images: HashMap::new(),
            voices: HashMap::new(),
            videos: HashMap::new(),
            voice_rec: None,
            voice_auto_stop: None,
            voice_playing: None,
            call_audio: None,
            call_camera: None,
            call_audio_error: None,
            call_camera_failed: None,
            call_mic_level: 0.0,
            next_device_id: 0,
            media_target: None,
            scan_requested: false,
            scan_auto_pending: false,
            ws_error_shown: false,
            ws_state: 0,
            ws_detail: String::new(),
            ws_frames: 0,
            ws_events: 0,
        };
        // Built-in credentials optionally baked in at compile time (`FEISHU_APP_ID`,
        // `FEISHU_APP_SECRET`, `FEISHU_USER_TOKEN` env vars at build time; never committed).
        let builtin_id = option_env!("FEISHU_APP_ID").unwrap_or("");
        let builtin_secret = option_env!("FEISHU_APP_SECRET").unwrap_or("");
        let builtin_token = option_env!("FEISHU_USER_TOKEN").unwrap_or("");
        if !builtin_id.is_empty() {
            st.login_app_id.insert(builtin_id);
        }
        if !builtin_secret.is_empty() {
            st.login_app_secret.insert(builtin_secret);
        }
        if !builtin_token.is_empty() {
            st.login_user_token.insert(builtin_token);
        }
        // Desktop-host convenience: runtime credentials override the built-in ones.
        if let Ok(id) = std::env::var("FEISHU_APP_ID") {
            st.login_app_id.clear();
            st.login_app_id.insert(id.trim());
        }
        if let Ok(secret) = std::env::var("FEISHU_APP_SECRET") {
            st.login_app_secret.clear();
            st.login_app_secret.insert(secret.trim());
        }
        if let Ok(token) = std::env::var("FEISHU_USER_TOKEN") {
            st.login_user_token.clear();
            st.login_user_token.insert(token.trim());
        }
        // Saved bot accounts (multi-bot login chooser).
        st.accounts = accounts::load();
        let env_app_id = std::env::var("FEISHU_APP_ID").ok().unwrap_or_default();
        let env_secret = std::env::var("FEISHU_APP_SECRET").ok().unwrap_or_default();
        let seed_id = if env_app_id.trim().is_empty() { builtin_id.trim().to_string() } else { env_app_id.trim().to_string() };
        let seed_secret = if env_secret.trim().is_empty() { builtin_secret.trim().to_string() } else { env_secret.trim().to_string() };
        if !seed_id.is_empty() && !seed_secret.is_empty() {
            let key = format!("app:{seed_id}");
            if !st.accounts.iter().any(|a| a.key == key) {
                st.accounts.push(Account {
                    key,
                    app_id: seed_id,
                    app_secret: seed_secret,
                    mode: "tenant_access_token".to_string(),
                    name: "飞书机器人".to_string(),
                    ..Account::default()
                });
            }
        }
        st.login_show_add = st.accounts.is_empty();
        if st.accounts.len() > 1 && !start_in_demo {
            // Several saved bots: let the user pick which bot to log in as.
            st.auto_connect = false;
            st.screen = Screen::Login;
            st.demo = false;
        }
        if start_in_demo {
            if let Ok(view) = std::env::var("FEISHU_DEMO_VIEW") {
                match view.as_str() {
                    "chat" => {
                        st.selected = Some("oc_product_rd".to_string());
                        st.messages = demo::messages("oc_product_rd");
                    }
                    "p2p" => {
                        st.selected = Some("oc_zhangwei".to_string());
                        st.messages = demo::messages("oc_zhangwei");
                    }
                    "contacts" => st.tab = Tab::Contacts,
                    "workspace" => st.tab = Tab::Workspace,
                    "me" => st.tab = Tab::Me,
                    "scan" => st.page = Some(Page::Scan),
                    "settings" => {
                        st.tab = Tab::Me;
                        st.page = Some(Page::Settings);
                    }
                    "about" => {
                        st.tab = Tab::Me;
                        st.page = Some(Page::About);
                    }
                    "approval" => {
                        st.tab = Tab::Workspace;
                        st.mock.app = "approval".to_string();
                        st.page = Some(Page::AppApproval);
                    }
                    "calendar" => {
                        st.tab = Tab::Workspace;
                        st.page = Some(Page::AppCalendar);
                    }
                    "doc" => {
                        st.tab = Tab::Workspace;
                        st.mock.selected_doc = 0;
                        st.page = Some(Page::DocViewer);
                    }
                    "search" => st.page = Some(Page::Search),
                    "chatinfo" => {
                        st.selected = Some("oc_product_rd".to_string());
                        st.messages = demo::messages("oc_product_rd");
                        st.page = Some(Page::ChatInfo);
                    }
                    "plus" => {
                        st.selected = Some("oc_zhangwei".to_string());
                        st.messages = demo::messages("oc_zhangwei");
                        st.panel = Panel::Plus;
                    }
                    "emoji" => {
                        st.selected = Some("oc_zhangwei".to_string());
                        st.messages = demo::messages("oc_zhangwei");
                        st.panel = Panel::Emoji;
                    }
                    "login" => {
                        st.screen = Screen::Login;
                        st.demo = false;
                    }
                    "dark" => st.dark_override = Some(true),
                    _ => {}
                }
                if view == "dark" {
                    st.dark_override = Some(true);
                }
            }
            if let Ok(draft) = std::env::var("FEISHU_DEMO_DRAFT") {
                st.draft.insert(&draft);
            }
        }
        st
    }
}

impl State {
    pub fn palette(&self, cx: &Cx<State>) -> Palette {
        Palette::new(self.dark_override.unwrap_or(cx.system_dark()))
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, tx: &mut Tx) {
        let until = tx.clock + 3.5;
        self.toast = Some((msg.into(), until));
        tx.wake_at(until);
    }

    /// Shows a short-lived, low-emphasis status line (titlebar on desktop) for intermediate
    /// background failures instead of a modal-like toast.
    pub fn show_hint(&mut self, msg: impl Into<String>, tx: &mut Tx) {
        let until = tx.clock + 8.0;
        self.hint = Some((msg.into(), until));
        tx.wake_at(until);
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
        self.pending_login = Some(PendingLogin::OAuth { app_id: app_id.clone(), app_secret: app_secret.clone() });
        self.api.send(Cmd::DeviceStart { app_id, app_secret, scope: api::DEVICE_SCOPE.to_string() });
        tx.wake_after(Duration::from_millis(250));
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

    pub fn back_to_accounts(&mut self, tx: &mut Tx) {
        if self.accounts.is_empty() {
            return;
        }
        self.login_show_add = false;
        self.login_error = None;
        tx.wake_after(Duration::from_millis(30));
    }

    pub fn enter_demo(&mut self, tx: &mut Tx) {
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

    fn go_main(&mut self, user: UserProfile, mode: String, tx: &mut Tx) {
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

    pub fn set_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.tab = tab;
        self.page = None;
        self.mock.history.clear();
        self.chat_plus_open = false;
        if tab == Tab::Contacts && !self.contacts_loaded && !self.demo {
            self.api.send(Cmd::RefreshContacts);
        }
        if tab == Tab::Chats && !self.chats_loaded && !self.demo {
            self.api.send(Cmd::RefreshChats);
        }
        tx.wake_after(Duration::from_millis(80));
    }

    pub fn open_page(&mut self, page: Page) {
        if let Some(cur) = self.page {
            if cur != page {
                self.mock.history.push(cur);
            }
        }
        self.page = Some(page);
        self.chat_plus_open = false;
        self.panel = Panel::None;
        self.mock.view_image = None;
        self.selected_contact = None;
        match page {
            Page::Scan => {
                self.mock.scan_state = 0;
                self.mock.scan_result = None;
                self.scan_requested = false;
                self.scan_auto_pending = true;
            }
            Page::Search => self.mock.search_query.clear(),
            _ => {}
        }
    }

    pub fn open_app(&mut self, app_id: &str) {
        self.mock.app = app_id.to_string();
        let page = match app_id {
            "calendar" => Page::AppCalendar,
            "task" => Page::AppTask,
            "approval" => Page::AppApproval,
            "attendance" | "checkin" => Page::AppAttendance,
            "bitable" => Page::AppBitable,
            "doc" => Page::AppDoc,
            _ => Page::AppGeneric,
        };
        self.open_page(page);
    }

    pub fn open_doc(&mut self, idx: usize) {
        self.mock.selected_doc = idx.min(mock_data::DOCS.len() - 1);
        self.open_page(Page::DocViewer);
    }

    pub fn close_page(&mut self) {
        self.mock.view_image = None;
        self.selected_contact = None;
        self.page = self.mock.history.pop();
    }

    pub fn open_contact(&mut self, id: String) {
        self.selected_contact = Some(id);
        self.open_page(Page::ContactProfile);
    }

    pub fn select_chat(&mut self, id: String, tx: &mut Tx) {
        if self.selected.as_deref() == Some(id.as_str()) && self.page.is_none() {
            return;
        }
        self.selected = Some(id.clone());
        self.messages.clear();
        self.draft.clear();
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.page = None;
        self.mock.history.clear();
        self.mark_read(&id);
        self.next_msgs_refresh = tx.clock;
        if self.demo {
            self.messages = demo::messages(&id);
            return;
        }
        self.messages.clear();
        self.api.send(Cmd::LoadMessages { chat_id: id });
        tx.wake_after(Duration::from_millis(250));
    }

    pub fn close_thread(&mut self) {
        if let Some(rec) = self.voice_rec.take() {
            rec.cancel();
        }
        self.voice_auto_stop = None;
        self.voice_playing = None;
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.panel = Panel::None;
        self.page = None;
        self.mock.history.clear();
    }

    /// Handles a committed system back gesture: cancels a recording, closes the call or image
    /// viewer, pops one page or chat, otherwise returns to the Chats tab. `false` at the main
    /// list lets the OS background the app.
    pub fn handle_back(&mut self, tx: &mut Tx) -> bool {
        if self.screen != Screen::Main {
            return false;
        }
        if self.voice_rec.is_some() {
            self.finish_voice_record(true, tx);
            return true;
        }
        if self.mock.call.is_some() {
            self.hangup(tx);
            return true;
        }
        if self.mock.view_image.is_some() {
            self.mock.view_image = None;
            return true;
        }
        if self.page.is_some() {
            self.close_page();
            return true;
        }
        if self.selected.is_some() {
            self.close_thread();
            return true;
        }
        if self.chat_plus_open {
            self.chat_plus_open = false;
            return true;
        }
        if self.tab != Tab::Chats {
            self.set_tab(Tab::Chats, tx);
            return true;
        }
        false
    }

    pub fn start_call(&mut self, tx: &mut Tx) {
        self.start_call_with_video(true, tx);
    }

    pub fn start_voice_call(&mut self, tx: &mut Tx) {
        self.start_call_with_video(false, tx);
    }

    fn start_call_with_video(&mut self, video: bool, tx: &mut Tx) {
        let Some(thread) = self.selected.clone() else { return };
        if !self.demo {
            self.show_toast("演示模式或示例通话支持本地音视频", tx);
            return;
        }
        let name = self.thread_name(&thread);
        self.panel = Panel::None;
        self.stop_call_media();
        self.mock.call_muted = false;
        self.mock.call_speaker = video;
        self.mock.call = Some(Call { thread, name, started_at: tx.clock, connected_at: None, video, elapsed: 0 });
        tx.wake_after(Duration::from_millis(200));
    }

    pub fn call_contact(&mut self, id: String, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("演示模式或示例通话支持本地音视频", tx);
            return;
        }
        let name = self.thread_name(&id);
        self.stop_call_media();
        self.mock.call_muted = false;
        self.mock.call_speaker = false;
        self.mock.call = Some(Call { thread: id, name, started_at: tx.clock, connected_at: None, video: true, elapsed: 0 });
        tx.wake_after(Duration::from_millis(200));
    }

    pub fn hangup(&mut self, tx: &mut Tx) {
        let Some(call) = self.mock.call.take() else { return };
        self.stop_call_media();
        let label = if let Some(c) = call.connected_at {
            let secs = (tx.clock - c).max(0.0) as u32;
            let body = format!("通话时长 {:02}:{:02}", secs / 60, secs % 60);
            if self.selected.as_deref() == Some(call.thread.as_str()) {
                self.messages.push(Message {
                    id: format!("demo-call-{}", self.mock.incoming_seq),
                    chat_id: call.thread.clone(),
                    outgoing: false,
                    sender_id: String::new(),
                    sender_name: None,
                    body: body.clone(),
                    time: model::hm_from_ms(model::now_ms()),
                    create_ms: model::now_ms(),
                    kind: MsgKind::System,
                    pending: false,
                    failed: false,
                    image_key: None,
                    file_name: None,
                    duration_ms: None,
                });
            }
            body
        } else {
            "已取消".to_string()
        };
        self.show_toast(format!("通话结束 · {label}"), tx);
    }

    pub fn thread_name(&self, id: &str) -> String {
        if let Some(c) = self.chats.iter().find(|c| c.id == id) {
            return c.name.clone();
        }
        if let Some(c) = self.contacts.iter().find(|c| c.id == id) {
            return c.name.clone();
        }
        id.to_string()
    }

    pub fn toggle_pin(&mut self, chat_id: &str, tx: &mut Tx) {
        if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            c.pinned = !c.pinned;
            let on = c.pinned;
            self.show_toast(if on { "已置顶会话" } else { "已取消置顶" }, tx);
        }
    }

    pub fn toggle_mute(&mut self, chat_id: &str, tx: &mut Tx) {
        if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            c.muted = !c.muted;
            let on = c.muted;
            self.show_toast(if on { "已开启消息免打扰" } else { "已关闭消息免打扰" }, tx);
        }
    }

    pub fn mark_read(&mut self, chat_id: &str) {
        if let Some(c) = self.chats.iter_mut().find(|c| c.id == chat_id) {
            c.unread = 0;
        }
    }

    /// Opens the full-screen viewer for an image message.
    pub fn view_image(&mut self, id: &str) {
        self.mock.view_image = Some(id.to_string());
    }

    pub fn mock_scan(&mut self, tx: &mut Tx) {
        self.mock.scan_result = Some("https://www.feishu.cn/".to_string());
        self.mock.scan_state = 1;
        self.show_toast("扫描成功", tx);
    }

    pub fn toggle_panel(&mut self, panel: Panel) {
        self.panel = if self.panel == panel { Panel::None } else { panel };
    }

    pub fn insert_draft(&mut self, s: &str, tx: &mut Tx) {
        self.draft.insert(s);
        tx.wake_after(Duration::from_millis(60));
    }

    pub fn send_draft(&mut self, tx: &mut Tx) {
        let text = self.draft.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.draft.clear();
        if let Some(thread) = self.selected.clone() {
            let _ = self.push_outgoing_to(&thread, MsgKind::Text, text, tx);
        }
    }

    /// Sends a simulated non-text message in demo mode.
    pub fn send_mock(&mut self, kind: MsgKind, body: &str, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("演示模式才支持发送非文本消息", tx);
            return;
        }
        self.panel = Panel::None;
        if let Some(thread) = self.selected.clone() {
            let _ = self.push_outgoing_to(&thread, kind, body.to_string(), tx);
        }
    }

    /// Appends an outgoing message (targeting `thread` even if another chat is open) and returns
    /// its message id.
    pub fn push_outgoing_to(&mut self, thread: &str, kind: MsgKind, body: String, tx: &mut Tx) -> String {
        let thread = thread.to_string();
        self.pending_seq += 1;
        let now_ms = model::now_ms();
        // Also used as Feishu's idempotency `uuid`: must be unique across app restarts.
        let tmp = format!("pending-{now_ms}-{}", self.pending_seq);
        let viewing = self.selected.as_deref() == Some(thread.as_str());
        if viewing {
            self.messages.push(Message {
                id: tmp.clone(),
                chat_id: thread.clone(),
                outgoing: true,
                sender_id: self.account.as_ref().map(|a| a.open_id.clone()).unwrap_or_default(),
                sender_name: None,
                body: body.clone(),
                time: model::hm_from_ms(now_ms),
                create_ms: now_ms,
                kind,
                pending: true,
                failed: false,
                image_key: None,
                file_name: if kind == MsgKind::File { Some(body.clone()) } else { None },
                duration_ms: None,
            });
        }
        let preview = model::preview_for(kind, &body);
        if let Some(c) = self.chats.iter_mut().find(|c| c.id == thread) {
            c.preview = preview;
            c.time = model::clock_hm(now_ms);
            c.time_ms = now_ms;
        }
        if self.demo {
            let sent_at = tx.clock;
            self.demo_jobs.push(demo::Job { thread, client_id: tmp.clone(), sent_at, marked: false, replied: false });
            self.toast = None;
            tx.wake_after(Duration::from_millis(300));
            return tmp;
        }
        if kind != MsgKind::Text {
            if let Some(m) = self.messages.iter_mut().find(|m| m.id == tmp) {
                m.pending = false;
                m.failed = true;
            }
            self.show_toast("真实账号暂只支持发送文本消息", tx);
            return tmp;
        }
        self.api.send(Cmd::SendText { chat_id: thread, text: body, uuid: tmp.clone() });
        self.toast = None;
        tx.wake_after(Duration::from_millis(400));
        tmp
    }

    fn on_event(&mut self, ev: Evt, tx: &mut Tx) -> bool {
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
            Evt::Connected { user, mode, key, access_token, refresh_token } => {
                let (app_id, app_secret) = self.pending_login.take().map(|p| p.creds()).unwrap_or_default();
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
            Evt::Incoming { chat_id, chat_type, sender_id: _, message, chat_name } => {
                if self.demo {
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
            Evt::Realtime { connected, error } => {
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
            Evt::WsStats { frames, events } => {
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

/// Turns raw Open Platform errors into short user-facing phrases for background refreshes;
/// the full error goes to stderr for debugging. Raw HTTP/code text is never shown in the UI.
pub fn friendly_error(context: &str, error: &str) -> String {
    let e = error.to_ascii_lowercase();
    let no_permission = e.contains("dept authority")
        || e.contains("user authority")
        || e.contains("40004")
        || e.contains("41050")
        || e.contains("403")
        || e.contains("permission")
        || e.contains("230027")
        || e.contains("无权限");
    let network = e.contains("网络")
        || e.contains("connection")
        || e.contains("timed out")
        || e.contains("timeout")
        || e.contains("os error")
        || e.contains("dns");
    let token = e.contains("99991663")
        || e.contains("99991664")
        || e.contains("99991668")
        || e.contains("invalid access token")
        || e.contains("token");
    match context {
        "contacts" => {
            if no_permission {
                "通讯录不可用：当前应用未开通通讯录权限".to_string()
            } else if network {
                "网络不稳定，通讯录稍后自动重试".to_string()
            } else {
                "通讯录暂时不可用，稍后自动重试".to_string()
            }
        }
        "chats" => {
            if token {
                "登录状态已失效，请重新登录".to_string()
            } else if network {
                "网络不稳定，会话列表稍后自动重试".to_string()
            } else {
                "会话列表暂不可用，稍后自动重试".to_string()
            }
        }
        "messages" => {
            if no_permission {
                "消息不可用：当前应用未开通消息读取权限".to_string()
            } else if network {
                "网络不稳定，消息稍后自动重试".to_string()
            } else {
                "消息暂时不可用，稍后自动重试".to_string()
            }
        }
        "send" => {
            if no_permission {
                "发送失败：当前应用未开通发送消息权限".to_string()
            } else if network {
                "发送失败：网络不稳定，请重试".to_string()
            } else {
                "发送失败，请稍后重试".to_string()
            }
        }
        _ => {
            if network {
                "网络不稳定，请稍后重试".to_string()
            } else {
                "操作未完成，请稍后重试".to_string()
            }
        }
    }
}

fn has_builtin_credentials() -> bool {
    let id = option_env!("FEISHU_APP_ID").unwrap_or("");
    let secret = option_env!("FEISHU_APP_SECRET").unwrap_or("");
    let token = option_env!("FEISHU_USER_TOKEN").unwrap_or("");
    (!id.is_empty() && !secret.is_empty()) || !token.is_empty()
}

fn setup(s: &mut State, waker: Waker) {
    media::setup(s, waker);
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(ev) = s.api.evt_rx.try_recv() {
        changed |= s.on_event(ev, tx);
    }
    if let Some((_, until)) = s.toast {
        if now >= until {
            s.toast = None;
            changed = true;
        }
    }
    if let Some((_, until)) = s.hint {
        if now >= until {
            s.hint = None;
            changed = true;
        }
    }
    match &s.screen {
        Screen::Login => {
            if s.auto_connect && !s.login_busy && s.login_error.is_none() {
                s.auto_connect = false;
                s.connect(tx);
            }
            if s.login_busy {
                tx.wake_after(Duration::from_millis(200));
            }
        }
        Screen::Main => {
            changed |= s.poll_media(now, tx);
            if s.demo {
                changed |= poll_demo(s, now, tx);
            } else {
                let mut next_due = f64::INFINITY;
                if now >= s.next_chats_refresh {
                    s.next_chats_refresh = now + 10.0;
                    s.api.send(Cmd::RefreshChats);
                }
                next_due = next_due.min(s.next_chats_refresh);
                if let Some(chat) = s.selected.clone() {
                    if now >= s.next_msgs_refresh {
                        s.next_msgs_refresh = now + 4.0;
                        s.api.send(Cmd::LoadMessages { chat_id: chat });
                    }
                    next_due = next_due.min(s.next_msgs_refresh);
                }
                let wait = (next_due - now).clamp(0.05, 2.0);
                tx.wake_after(Duration::from_secs_f64(wait));
            }
        }
    }
    changed
}

/// Demo-mode timers: pending → sent, scripted replies, call countdown and incoming messages.
fn poll_demo(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut wake_at: Option<f64> = None;
    for job in &mut s.demo_jobs {
        let sent_done = job.sent_at + 0.45;
        if !job.marked && now >= sent_done {
            job.marked = true;
            if let Some(m) = s.messages.iter_mut().find(|m| m.id == job.client_id && m.pending) {
                m.pending = false;
                changed = true;
            }
        }
        if !job.marked {
            wake_at = Some(wake_at.map_or(sent_done, |t: f64| t.min(sent_done)));
        }
        let reply_done = job.sent_at + 1.6;
        if !job.replied && now >= reply_done {
            job.replied = true;
            if s.selected.as_deref() == Some(job.thread.as_str()) {
                let (sender, sender_name) = demo::reply_sender(&job.thread);
                let ordinal = s.pending_seq;
                let body = demo::reply_text(&job.thread, ordinal);
                let now_ms = model::now_ms();
                s.messages.push(Message {
                    id: format!("demo-reply-{}", job.client_id),
                    chat_id: job.thread.clone(),
                    outgoing: false,
                    sender_id: sender,
                    sender_name,
                    body: body.to_string(),
                    time: model::hm_from_ms(now_ms),
                    create_ms: now_ms,
                    kind: MsgKind::Text,
                    pending: false,
                    failed: false,
                    image_key: None,
                    file_name: None,
                    duration_ms: None,
                });
                changed = true;
            }
        }
        if !job.replied {
            wake_at = Some(wake_at.map_or(reply_done, |t: f64| t.min(reply_done)));
        }
    }
    if s.demo_jobs.iter().all(|j| j.marked && j.replied) {
        s.demo_jobs.clear();
    }
    if let Some(call) = s.mock.call.clone() {
        if let Some(c) = s.mock.call.as_mut() {
            if c.connected_at.is_none() && now >= call.started_at + 1.8 {
                c.connected_at = Some(now);
            }
            if let Some(t0) = c.connected_at {
                c.elapsed = (now - t0).max(0.0) as u32;
            }
        }
        changed = true;
        wake_at = Some(wake_at.map_or(now + 0.25, |t: f64| t.min(now + 0.25)));
    }
    if s.mock.next_incoming_at <= 0.0 {
        s.mock.next_incoming_at = now + 14.0;
    } else if now >= s.mock.next_incoming_at {
        s.mock.incoming_seq += 1;
        let idx = ((s.mock.incoming_seq - 1) as usize) % demo::INCOMING.len();
        let (chat_id, sender, sname, body) = demo::INCOMING[idx];
        let chat_id = chat_id.to_string();
        let viewing = s.selected.as_deref() == Some(chat_id.as_str()) && s.page.is_none();
        let mut muted = false;
        let now_ms = model::now_ms();
        if let Some(c) = s.chats.iter_mut().find(|c| c.id == chat_id) {
            c.preview = body.to_string();
            c.time = model::clock_hm(now_ms);
            c.time_ms = now_ms;
            muted = c.muted;
            if !muted && !viewing {
                c.unread += 1;
            }
        }
        if viewing {
            s.messages.push(Message {
                id: format!("demo-in-{}", s.mock.incoming_seq),
                chat_id: chat_id.clone(),
                outgoing: false,
                sender_id: sender.to_string(),
                sender_name: Some(sname.to_string()),
                body: body.to_string(),
                time: model::hm_from_ms(now_ms),
                create_ms: now_ms,
                kind: MsgKind::Text,
                pending: false,
                failed: false,
                image_key: None,
                file_name: None,
                duration_ms: None,
            });
            changed = true;
        } else if !muted {
            s.show_toast(format!("{sname} 发来一条消息"), tx);
        }
        s.mock.next_incoming_at = now + 30.0;
    }
    wake_at = Some(wake_at.map_or(s.mock.next_incoming_at, |t: f64| t.min(s.mock.next_incoming_at)));
    if let Some(t) = wake_at {
        tx.wake_after(Duration::from_secs_f64((t - now).clamp(0.05, 2.0)));
    }
    changed
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

/// System back gesture entry (Android predictive back, OpenHarmony `onBackPressed`).
fn on_back(s: &mut State, ev: rune::BackGestureEvent, tx: &mut Tx) -> bool {
    match ev {
        rune::BackGestureEvent::Committed => s.handle_back(tx),
        _ => false,
    }
}

pub fn build_app() -> App<State> {
    #[cfg(target_env = "ohos")]
    let size = (412.0, 892.0);
    #[cfg(not(target_env = "ohos"))]
    let size = (1040.0, 700.0);
    let app = App::new(AppSpec {
        poll: Some(poll),
        setup: Some(setup),
        ..AppSpec::new("飞书", size, State::default, view)
    })
    .on_back_gesture(on_back);
    #[cfg(target_env = "ohos")]
    let app = app;
    #[cfg(not(target_env = "ohos"))]
    let app = app.titlebar(Titlebar::new(38.0));
    app
}

pub fn start() {
    build_app().run();
}

rune::rune_ohos_main!(start);
