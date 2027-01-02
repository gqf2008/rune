//! 微信（鸿蒙版）— a WeChat client for OpenHarmony built with Rune.
//!
//! The WeChat protocol stack comes from agent-wechat (`wechat-hub` /
//! `wechat-protocol`): the hub runs in-process on a background thread and the
//! Rune UI talks to its loopback HTTP API.

mod backend;
mod demo;
mod device;
mod icons;
mod media;
mod mock_data;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rune::{App, AppSpec, AudioClipPlayer, Camera, Cx, El, Image, ImageCache, Recorder, TextEdit, Tx, Waker};
use theme::Palette;

use backend::{AccountInfo, Backend, Cmd, ContactInfo, Evt, MessageInfo, MsgKind, ThreadInfo};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Boot,
    StartupError(String),
    Login,
    Main,
}

/// Bottom navigation tabs of the main screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Chats,
    Contacts,
    Discover,
    Me,
}

/// Full-screen pages pushed above the tabs (with a back button).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Settings,
    General,
    About,
    Profile,
    ChatInfo,
    Search,
    // Discover
    Moments,
    Scan,
    Shake,
    Channels,
    Live,
    Look,
    SearchWeb,
    Nearby,
    Shopping,
    Games,
    MiniPrograms,
    Article,
    // Contacts
    NewFriends,
    OnlyChats,
    Groups,
    Tags,
    OfficialAccounts,
    ContactProfile,
    AddFriend,
    GroupCreate,
    PayQr,
    // Me
    Services,
    Favorites,
    Cards,
    Stickers,
    AccountSecurity,
    NotifySettings,
    ChatSettings,
    Privacy,
    Help,
}

/// Mock interactive state for offline demo pages (likes, switches, call, search …).
#[derive(Default)]
pub struct Mock {
    pub liked_posts: Vec<usize>,
    pub opened_packets: Vec<String>,
    pub received_transfers: Vec<String>,
    pub accepted: Vec<String>,
    pub history: Vec<Page>,
    pub article: usize,
    pub view_image: Option<String>,
    pub sticker_pack: Option<usize>,
    pub call: Option<Call>,
    pub call_muted: bool,
    pub call_speaker: bool,
    pub scan_state: u8,
    pub scan_result: Option<String>,
    pub shake_result: Option<usize>,
    pub search_query: TextEdit,
    pub group_pick: Vec<String>,
    pub switches: Switches,
    pub incoming_seq: u64,
    pub next_incoming_at: f64,
    pub pay_qr: bool,
}

/// A simulated voice/video call shown as a full-screen overlay.
#[derive(Clone)]
pub struct Call {
    pub thread: String,
    pub name: String,
    pub started_at: f64,
    pub connected_at: Option<f64>,
    pub video: bool,
    pub elapsed: u32,
}

/// Toggle switches on the mock settings pages.
#[derive(Clone, Copy)]
pub struct Switches {
    pub new_msg_notify: bool,
    pub notify_detail: bool,
    pub sound: bool,
    pub vibrate: bool,
    pub speaker: bool,
    pub friend_verify: bool,
    pub recommend_friends: bool,
    pub auto_download: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            new_msg_notify: true,
            notify_detail: true,
            sound: true,
            vibrate: true,
            speaker: true,
            friend_verify: true,
            recommend_friends: true,
            auto_download: false,
        }
    }
}

/// Extra input panel shown under the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    None,
    Emoji,
    Plus,
}

pub struct State {
    pub backend: Backend,
    pub screen: Screen,
    pub dark_override: Option<bool>,
    pub account: Option<AccountInfo>,
    pub account_id: Option<String>,
    // Login flow
    pub op_id: Option<String>,
    pub op_state: String,
    pub login_error: Option<String>,
    pub qr: Option<Image>,
    qr_cache: ImageCache,
    qr_raw: Vec<u8>,
    qr_op: Option<String>,
    login_started: bool,
    recheck_accounts: bool,
    pub(crate) recheck_left: u8,
    restart_after_cancel: bool,
    retry_start_at: Option<f64>,
    start_retries: u8,
    next_op_poll: f64,
    // Main
    pub threads: Vec<ThreadInfo>,
    pub threads_loaded: bool,
    pub selected: Option<String>,
    pub messages: Vec<MessageInfo>,
    pub draft: TextEdit,
    next_threads_refresh: f64,
    next_msgs_refresh: f64,
    pending_seq: u64,
    pub toast: Option<(String, f64)>,
    /// Current bottom tab (Main screen).
    pub tab: Tab,
    /// Pushed full-screen page, if any.
    pub page: Option<Page>,
    /// The "+" popup menu in the chats header.
    pub chat_plus_open: bool,
    /// Emoji / plus panel under the composer.
    pub panel: Panel,
    pub contacts: Vec<ContactInfo>,
    pub contacts_loaded: bool,
    /// Offline sample mode: the UI runs on `demo` data and never calls the hub.
    pub demo: bool,
    demo_jobs: Vec<demo::Job>,
    /// Mock interactive state for the demo pages.
    pub mock: Mock,
    /// Contact opened in the contact profile page.
    pub selected_contact: Option<String>,
    // Real device media (see `media.rs` / `device.rs`).
    pub media_cache: ImageCache,
    pub media_waker: Option<Waker>,
    /// Real photo images keyed by message id.
    pub images: HashMap<String, Image>,
    /// Real voice recordings keyed by message id.
    pub voices: HashMap<String, media::VoiceClip>,
    /// Real camera recordings keyed by message id.
    pub videos: HashMap<String, media::VideoClip>,
    /// Active microphone voice recording, if any.
    pub voice_rec: Option<Recorder>,
    /// Deadline for tap-to-record "语音输入" auto-send.
    pub voice_auto_stop: Option<f64>,
    /// Currently playing real voice message.
    pub voice_playing: Option<(String, AudioClipPlayer)>,
    /// Live call microphone capture + speaker loopback.
    pub call_audio: Option<media::CallAudio>,
    pub call_camera: Option<Camera>,
    pub call_audio_error: Option<String>,
    pub call_camera_failed: Option<String>,
    pub call_mic_level: f32,
    /// Next device bridge request id.
    pub next_device_id: u64,
    /// Chat thread that requested the pending camera capture.
    pub media_target: Option<String>,
    /// Scanner request in flight.
    pub scan_requested: bool,
    /// Launch the camera scanner once when the scan page opens.
    pub scan_auto_pending: bool,
}

impl Default for State {
    fn default() -> Self {
        let backend = backend::spawn_backend();
        let waker: Waker = Arc::new(|| {});
        let start_in_demo = std::env::var_os("WECHAT_OHOS_DEMO").is_some()
            || std::env::var_os("WECHAT_OHOS_DEMO_VIEW").is_some();
        let (screen, account, account_id, threads, threads_loaded) = if start_in_demo {
            (Screen::Main, Some(demo::account()), Some(demo::DEMO_ACCOUNT_ID.to_string()), demo::threads(), true)
        } else {
            (Screen::Boot, None, None, Vec::new(), false)
        };
        let mut st = Self {
            backend,
            screen,
            dark_override: None,
            account,
            account_id,
            op_id: None,
            op_state: String::new(),
            login_error: None,
            qr: None,
            qr_cache: ImageCache::new(waker),
            qr_raw: Vec::new(),
            qr_op: None,
            login_started: false,
            recheck_accounts: false,
            recheck_left: 0,
            restart_after_cancel: false,
            retry_start_at: None,
            start_retries: 0,
            next_op_poll: 0.0,
            threads,
            threads_loaded,
            selected: None,
            messages: Vec::new(),
            draft: TextEdit::default(),
            next_threads_refresh: 0.0,
            next_msgs_refresh: 0.0,
            pending_seq: 0,
            toast: None,
            tab: Tab::Chats,
            page: None,
            chat_plus_open: false,
            panel: Panel::None,
            contacts: if start_in_demo { demo::contacts() } else { Vec::new() },
            contacts_loaded: start_in_demo,
            demo: start_in_demo,
            demo_jobs: Vec::new(),
            mock: Mock::default(),
            selected_contact: None,
            media_cache: ImageCache::new(Arc::new(|| {})),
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
        };
        if start_in_demo {
            // Optional starting view for screenshots / UI testing:
            // WECHAT_OHOS_DEMO_VIEW = chat | group | contacts | discover | me | settings | general |
            //                         about | profile | chatinfo | emoji | plus | menu | login-demo
            if let Ok(view) = std::env::var("WECHAT_OHOS_DEMO_VIEW") {
                let open_chat = |st: &mut Self, id: &str| {
                    st.selected = Some(id.to_string());
                    st.messages = demo::messages(id);
                };
                match view.as_str() {
                    "chat" => open_chat(&mut st, "wxid_zhangwei"),
                    "group" => open_chat(&mut st, "group_product@chatroom"),
                    "contacts" => st.tab = Tab::Contacts,
                    "discover" => st.tab = Tab::Discover,
                    "me" => st.tab = Tab::Me,
                    "settings" => { st.tab = Tab::Me; st.page = Some(Page::Settings); }
                    "general" => { st.tab = Tab::Me; st.page = Some(Page::General); }
                    "about" => { st.tab = Tab::Me; st.page = Some(Page::About); }
                    "profile" => { st.tab = Tab::Me; st.page = Some(Page::Profile); }
                    "chatinfo" => { open_chat(&mut st, "wxid_zhangwei"); st.page = Some(Page::ChatInfo); }
                    "emoji" => { open_chat(&mut st, "wxid_zhangwei"); st.panel = Panel::Emoji; }
                    "plus" => { open_chat(&mut st, "wxid_zhangwei"); st.panel = Panel::Plus; }
                    "menu" => st.chat_plus_open = true,
                    "login-demo" => { st.screen = Screen::Login; }
                    "search" => st.page = Some(Page::Search),
                    "moments" => st.page = Some(Page::Moments),
                    "article" => { st.mock.article = 0; st.page = Some(Page::Article); }
                    "scan" => st.page = Some(Page::Scan),
                    "shake" => st.page = Some(Page::Shake),
                    "channels" => st.page = Some(Page::Channels),
                    "live" => st.page = Some(Page::Live),
                    "look" => st.page = Some(Page::Look),
                    "searchweb" => st.page = Some(Page::SearchWeb),
                    "nearby" => st.page = Some(Page::Nearby),
                    "shopping" => st.page = Some(Page::Shopping),
                    "games" => st.page = Some(Page::Games),
                    "mini" => st.page = Some(Page::MiniPrograms),
                    "newfriends" => st.page = Some(Page::NewFriends),
                    "onlychats" => st.page = Some(Page::OnlyChats),
                    "groups" => st.page = Some(Page::Groups),
                    "tags" => st.page = Some(Page::Tags),
                    "official" => st.page = Some(Page::OfficialAccounts),
                    "contactprofile" => { st.selected_contact = Some("wxid_zhangwei".to_string()); st.page = Some(Page::ContactProfile); }
                    "addfriend" => st.page = Some(Page::AddFriend),
                    "groupcreate" => st.page = Some(Page::GroupCreate),
                    "payqr" => st.page = Some(Page::PayQr),
                    "services" => st.page = Some(Page::Services),
                    "favorites" => st.page = Some(Page::Favorites),
                    "cards" => st.page = Some(Page::Cards),
                    "stickers" => st.page = Some(Page::Stickers),
                    "security" => st.page = Some(Page::AccountSecurity),
                    "notify" => st.page = Some(Page::NotifySettings),
                    "chatset" => st.page = Some(Page::ChatSettings),
                    "privacy" => st.page = Some(Page::Privacy),
                    "help" => st.page = Some(Page::Help),
                    _ => {}
                }
                if view == "dark" {
                    st.dark_override = Some(true);
                }
            }
            if let Ok(draft) = std::env::var("WECHAT_OHOS_DEMO_DRAFT") {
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

    pub fn start_login(&mut self, tx: &mut Tx) {
        let Some(account) = self.account_id.clone() else { return };
        self.login_started = true;
        self.login_error = None;
        self.retry_start_at = None;
        self.next_op_poll = tx.clock;
        self.qr = None;
        self.qr_raw.clear();
        self.qr_op = None;
        self.op_id = None;
        self.op_state.clear();
        self.next_op_poll = tx.clock;
        self.backend.send(Cmd::StartLogin { account });
        tx.wake_after(Duration::from_millis(300));
    }

    /// Refresh / restart the QR sign-in.
    ///
    /// The hub allows only one sign-in operation per account at a time: posting
    /// `/auth/login` while one is active answers 409 `operation_in_progress`.
    /// So when an operation is still running we cancel it first and start a fresh
    /// one as soon as the hub reports it cancelled.
    pub fn retry_login(&mut self, tx: &mut Tx) {
        let active = self.op_id.is_some()
            && !matches!(
                self.op_state.as_str(),
                "succeeded" | "failed" | "cancelled" | "expired" | "rejected" | "needs_login"
            );
        if active {
            if let (Some(account), Some(op)) = (self.account_id.clone(), self.op_id.clone()) {
                self.restart_after_cancel = true;
                self.login_error = None;
                self.op_state = "cancelling".to_string();
                self.backend.send(Cmd::CancelOperation { account, op });
                tx.wake_after(Duration::from_millis(300));
            }
        } else {
            self.restart_after_cancel = false;
            self.start_retries = 0;
            self.start_login(tx);
        }
    }

    pub fn select_thread(&mut self, id: String, tx: &mut Tx) {
        if self.selected.as_deref() == Some(id.as_str()) {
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
        if let Some(account) = self.account_id.clone() {
            self.backend.send(Cmd::LoadMessages { account, thread: id });
        }
        tx.wake_after(Duration::from_millis(300));
    }

    /// Enters the offline sample experience (no WeChat account or QR scan needed).
    pub fn enter_demo(&mut self, tx: &mut Tx) {
        self.demo = true;
        self.demo_jobs.clear();
        self.account = Some(demo::account());
        self.account_id = Some(demo::DEMO_ACCOUNT_ID.to_string());
        self.screen = Screen::Main;
        self.page = None;
        self.tab = Tab::Chats;
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.threads = demo::threads();
        self.threads_loaded = true;
        self.contacts = demo::contacts();
        self.contacts_loaded = true;
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.login_error = None;
        self.op_id = None;
        self.op_state.clear();
        self.toast = None;
        self.stop_media_sessions();
        self.mock = Mock::default();
        self.selected_contact = None;
        tx.wake_after(Duration::from_millis(200));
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

    /// Handles a committed system back gesture (Android predictive back / OpenHarmony back):
    /// closes the active call or image viewer, pops one page or chat, otherwise returns to the
    /// Chats tab. Returns `false` at the main list so the OS can background the app.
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
        if self.tab != Tab::Chats {
            self.set_tab(Tab::Chats, tx);
            return true;
        }
        false
    }

    pub fn set_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.tab = tab;
        self.page = None;
        self.mock.history.clear();
        self.chat_plus_open = false;
        if tab == Tab::Contacts && !self.contacts_loaded {
            if self.demo {
                self.contacts = demo::contacts();
                self.contacts_loaded = true;
            } else if let Some(account) = self.account_id.clone() {
                self.backend.send(Cmd::RefreshContacts { account });
            }
        }
        tx.wake_after(Duration::from_millis(120));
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
            Page::Shake => self.mock.shake_result = None,
            Page::Stickers => self.mock.sticker_pack = None,
            Page::GroupCreate => self.mock.group_pick.clear(),
            Page::Search | Page::SearchWeb | Page::AddFriend => self.mock.search_query.clear(),
            Page::Article => {}
            _ => {}
        }
    }

    pub fn close_page(&mut self) {
        self.mock.view_image = None;
        self.selected_contact = None;
        self.page = self.mock.history.pop();
    }

    /// Opens a mock article page by index (from link messages, moments or lists).
    pub fn open_article(&mut self, idx: usize) {
        self.mock.article = idx.min(mock_data::ARTICLES.len() - 1);
        self.open_page(Page::Article);
    }

    /// Opens the contact profile for `id`.
    pub fn open_contact(&mut self, id: String) {
        self.selected_contact = Some(id);
        self.open_page(Page::ContactProfile);
    }

    /// Starts a call to the currently open chat using the real microphone (and camera for
    /// video); the remote peer is mocked locally.
    pub fn start_call(&mut self, tx: &mut Tx) {
        self.start_call_with_video(true, tx);
    }

    /// Starts a voice-only call from the currently open chat.
    pub fn start_voice_call(&mut self, tx: &mut Tx) {
        self.start_call_with_video(false, tx);
    }

    fn start_call_with_video(&mut self, video: bool, tx: &mut Tx) {
        let Some(thread) = self.selected.clone() else { return };
        if !self.demo {
            self.show_toast("演示模式才支持通话", tx);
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

    /// Starts a call with a contact from the profile page.
    pub fn call_contact(&mut self, id: String, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("演示模式才支持通话", tx);
            return;
        }
        let name = self.thread_name(&id);
        self.stop_call_media();
        self.mock.call_muted = false;
        self.mock.call_speaker = false;
        self.mock.call = Some(Call { thread: id, name, started_at: tx.clock, connected_at: None, video: true, elapsed: 0 });
        tx.wake_after(Duration::from_millis(200));
    }

    /// Ends the simulated call, leaving a call-duration system note in the chat.
    pub fn hangup(&mut self, tx: &mut Tx) {
        let Some(call) = self.mock.call.take() else { return };
        self.stop_call_media();
        let label = if let Some(c) = call.connected_at {
            let secs = (tx.clock - c).max(0.0) as u32;
            let body = format!("通话时长 {:02}:{:02}", secs / 60, secs % 60);
            if self.selected.as_deref() == Some(call.thread.as_str()) {
                self.messages.push(MessageInfo {
                    id: format!("demo-call-{}", self.mock.incoming_seq),
                    thread: call.thread.clone(),
                    outgoing: false,
                    sender: None,
                    sender_name: None,
                    body: body.clone(),
                    time: backend::clock_time_now(),
                    kind: MsgKind::System,
                    pending: false,
                    failed: false,
                });
            }
            body
        } else {
            "已取消".to_string()
        };
        self.show_toast(format!("通话结束 · {label}"), tx);
    }

    /// Display name for a thread or contact id.
    pub fn thread_name(&self, id: &str) -> String {
        if let Some(t) = self.threads.iter().find(|t| t.id == id) {
            return t.name.clone();
        }
        if let Some(c) = self.contacts.iter().find(|c| c.id == id) {
            return c.name.clone();
        }
        id.to_string()
    }

    /// Toggles 消息免打扰 for a thread.
    pub fn toggle_mute(&mut self, thread: &str, tx: &mut Tx) {
        if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread) {
            t.muted = !t.muted;
            let on = t.muted;
            self.show_toast(if on { "已开启消息免打扰" } else { "已关闭消息免打扰" }, tx);
        }
    }

    /// Toggles 置顶聊天 for a thread.
    pub fn toggle_pin(&mut self, thread: &str, tx: &mut Tx) {
        if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread) {
            t.pinned = !t.pinned;
            let on = t.pinned;
            self.show_toast(if on { "已置顶聊天" } else { "已取消置顶" }, tx);
        }
    }

    /// Clears the open chat's messages (local only).
    pub fn clear_chat(&mut self, tx: &mut Tx) {
        self.messages.clear();
        if let Some(t) = self.selected.as_deref().and_then(|id| self.threads.iter_mut().find(|t| t.id == id)) {
            t.preview.clear();
            t.unread = 0;
        }
        self.show_toast("已清空聊天记录", tx);
    }

    /// Marks all messages in a thread read when it is opened.
    pub fn mark_read(&mut self, thread: &str) {
        if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread) {
            t.unread = 0;
        }
    }

    /// Accepts a mock friend request (id from `mock_data::FRIEND_REQUESTS`).
    pub fn accept_friend(&mut self, id: &str, tx: &mut Tx) {
        if self.mock.accepted.iter().any(|a| a == id) {
            return;
        }
        self.mock.accepted.push(id.to_string());
        if let Some(req) = mock_data::FRIEND_REQUESTS.iter().find(|r| r.id == id) {
            if !self.contacts.iter().any(|c| c.id == id) {
                self.contacts.push(ContactInfo {
                    id: req.id.to_string(),
                    name: req.name.to_string(),
                    alias: Some(req.alias.to_string()),
                });
            }
            self.show_toast(format!("已添加 {}，现在可以开始聊天了", req.name), tx);
        }
    }

    /// Toggles a post like in 朋友圈.
    pub fn toggle_like(&mut self, post: usize) {
        if let Some(pos) = self.mock.liked_posts.iter().position(|&p| p == post) {
            self.mock.liked_posts.remove(pos);
        } else {
            self.mock.liked_posts.push(post);
        }
    }

    /// Opens the full-screen viewer for an image message.
    pub fn view_image(&mut self, id: &str) {
        self.mock.view_image = Some(id.to_string());
    }

    /// Opens the 收藏 page from the chat plus panel.
    pub fn open_favorites(&mut self) {
        self.panel = Panel::None;
        self.open_page(Page::Favorites);
    }

    /// Runs the simulated scan on the 扫一扫 page.
    pub fn mock_scan(&mut self, tx: &mut Tx) {
        self.mock.scan_result = Some("https://weixin.qq.com/demo-scan".to_string());
        self.mock.scan_state = 1;
        self.show_toast("扫描成功", tx);
    }

    /// Simulates a shake match on the 摇一摇 page.
    pub fn mock_shake(&mut self, tx: &mut Tx) {
        let n = mock_data::NEARBY.len();
        let next = self.mock.shake_result.map_or(0, |i| (i + 1) % n);
        self.mock.shake_result = Some(next);
        self.show_toast("摇一摇：找到附近的人", tx);
    }

    /// Creates a group chat from the contacts picked in 发起群聊.
    pub fn create_group(&mut self, tx: &mut Tx) {
        if self.mock.group_pick.is_empty() {
            return;
        }
        let names: Vec<String> = self
            .mock
            .group_pick
            .iter()
            .map(|id| self.thread_name(id))
            .collect();
        let id = format!("group_new_{}@chatroom", self.mock.group_pick.len());
        if !self.threads.iter().any(|t| t.id == id) {
            let title = format!("群聊（{}）", names.len());
            self.threads.insert(
                0,
                ThreadInfo {
                    id: id.clone(),
                    kind: "group".to_string(),
                    name: title,
                    preview: "你创建了群聊".to_string(),
                    time: backend::clock_time_now(),
                    unread: 0,
                    pinned: false,
                    muted: false,
                },
            );
            self.thread_preview_set(&id, "你创建了群聊");
        }
        let joined = names.join("、");
        let sys = format!("你邀请 {joined} 加入了群聊");
        self.mock.history.clear();
        self.page = None;
        self.selected = Some(id.clone());
        self.messages = vec![MessageInfo {
            id: format!("demo-sys-{id}"),
            thread: id,
            outgoing: false,
            sender: None,
            sender_name: None,
            body: sys,
            time: backend::clock_time_now(),
            kind: MsgKind::System,
            pending: false,
            failed: false,
        }];
        self.draft.clear();
        self.panel = Panel::None;
        self.mock.group_pick.clear();
        tx.wake_after(Duration::from_millis(200));
    }

    fn thread_preview_set(&mut self, thread: &str, preview: &str) {
        if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread) {
            t.preview = preview.to_string();
            t.time = backend::clock_time_now();
        }
    }

    /// Toggles the emoji / plus panel under the composer.
    pub fn toggle_panel(&mut self, panel: Panel) {
        self.panel = if self.panel == panel { Panel::None } else { panel };
    }

    /// Inserts text at the composer caret (emoji panel).
    pub fn insert_draft(&mut self, s: &str, tx: &mut Tx) {
        self.draft.insert(s);
        tx.wake_after(Duration::from_millis(80));
    }

    pub fn send_draft(&mut self, tx: &mut Tx) {
        let text = self.draft.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.draft.clear();
        self.push_outgoing(MsgKind::Text, text, tx);
    }

    /// Sends a simulated non-text message (image, voice, file, red packet …) in demo mode.
    pub fn send_mock(&mut self, kind: MsgKind, body: &str, tx: &mut Tx) {
        if !self.demo {
            self.show_toast("仅演示模式支持发送模拟媒体消息", tx);
            return;
        }
        self.panel = Panel::None;
        self.push_outgoing(kind, body.to_string(), tx);
    }

    fn push_outgoing(&mut self, kind: MsgKind, body: String, tx: &mut Tx) {
        if let Some(thread) = self.selected.clone() {
            let _ = self.push_outgoing_to(&thread, kind, body, tx);
        }
    }

    /// Appends an outgoing message (targeting `thread` even if another chat is open) and returns
    /// its message id.
    pub fn push_outgoing_to(&mut self, thread: &str, kind: MsgKind, body: String, tx: &mut Tx) -> String {
        let Some(account) = self.account_id.clone() else { return String::new() };
        let thread = thread.to_string();
        self.pending_seq += 1;
        let tmp = format!("pending-{}", self.pending_seq);
        let viewing = self.selected.as_deref() == Some(thread.as_str());
        if viewing {
            self.messages.push(MessageInfo {
                id: tmp.clone(),
                thread: thread.clone(),
                outgoing: true,
                sender: None,
                sender_name: None,
                body: body.clone(),
                time: backend::clock_time_now(),
                kind: kind.clone(),
                pending: true,
                failed: false,
            });
        }
        let preview = message_preview(&kind, &body);
        self.thread_preview_set(&thread, &preview);
        if self.demo {
            let sent_at = tx.clock;
            self.demo_jobs.push(demo::Job { thread, client_id: tmp.clone(), sent_at, marked: false, replied: false });
            self.toast = None;
            tx.wake_after(Duration::from_millis(300));
            return tmp;
        }
        if kind != MsgKind::Text {
            // Real backend currently only sends text; mark the bubble failed with a hint.
            if let Some(m) = self.messages.iter_mut().find(|m| m.id == tmp) {
                m.pending = false;
                m.failed = true;
            }
            self.show_toast("真实账号暂只支持发送文本消息", tx);
            return tmp;
        }
        self.backend.send(Cmd::SendText { account, thread, text: body, client_id: tmp.clone() });
        self.toast = None;
        tx.wake_after(Duration::from_millis(600));
        tmp
    }

    fn go_main(&mut self, account: AccountInfo, tx: &mut Tx) {
        self.account_id = Some(account.id.clone());
        self.account = Some(account);
        self.screen = Screen::Main;
        self.tab = Tab::Chats;
        self.page = None;
        self.panel = Panel::None;
        self.threads.clear();
        self.threads_loaded = false;
        self.contacts.clear();
        self.contacts_loaded = false;
        self.selected = None;
        self.messages.clear();
        self.next_threads_refresh = tx.clock;
        self.next_msgs_refresh = tx.clock + 1.5;
        self.recheck_accounts = false;
        if let Some(account) = self.account_id.clone() {
            self.backend.send(Cmd::RefreshContacts { account });
        }
    }

    fn on_event(&mut self, ev: Evt, tx: &mut Tx) -> bool {
        if self.demo {
            return false;
        }
        match ev {
            Evt::Ready => {
                if self.screen == Screen::Boot {
                    self.backend.send(Cmd::ListAccounts);
                }
                true
            }
            Evt::StartupError(e) => {
                self.screen = Screen::StartupError(e);
                true
            }
            Evt::Accounts(items) => {
                if let Some(auth) = items.iter().find(|a| a.authenticated).cloned() {
                    self.go_main(auth, tx);
                    return true;
                }
                if self.screen == Screen::Main {
                    // Account dropped its session: check again shortly.
                    return true;
                }
                if let Some(first) = items.first() {
                    let id = first.id.clone();
                    let known = self.account_id.as_deref() == Some(id.as_str());
                    self.account_id = Some(id);
                    self.account = Some(first.clone());
                    if self.screen != Screen::Login {
                        self.screen = Screen::Login;
                        self.login_started = false;
                    }
                    if self.recheck_left > 0 {
                        self.recheck_accounts = false;
                        self.recheck_left -= 1;
                        self.backend.send(Cmd::ListAccounts);
                        tx.wake_after(Duration::from_millis(700));
                    } else if !self.login_started && !known {
                        self.start_login(tx);
                    } else if !self.login_started && self.op_id.is_none() {
                        self.start_login(tx);
                    }
                } else {
                    self.screen = Screen::Login;
                    self.backend.send(Cmd::CreateAccount);
                }
                true
            }
            Evt::AccountCreated(id) => {
                self.account_id = Some(id);
                self.screen = Screen::Login;
                self.start_login(tx);
                true
            }
            Evt::Operation(info) => {
                let is_current = self.op_id.as_deref().map(|id| id == info.id).unwrap_or(true);
                if !is_current {
                    return false;
                }
                self.op_id = Some(info.id.clone());
                if !matches!(info.state.as_str(), "succeeded" | "failed" | "cancelled" | "expired" | "rejected" | "needs_login") {
                    self.start_retries = 0;
                    self.retry_start_at = None;
                }
                self.op_state = info.state.clone();
                match info.state.as_str() {
                    "succeeded" => {
                        if info.kind == "login" {
                            self.login_error = None;
                            self.recheck_accounts = true;
                            self.recheck_left = 10;
                            self.backend.send(Cmd::ListAccounts);
                            tx.wake_after(Duration::from_millis(500));
                        } else if self.screen == Screen::Main {
                            self.backend.send(Cmd::ListAccounts);
                        }
                    }
                    "failed" | "cancelled" | "expired" | "rejected" | "needs_login" => {
                        if info.kind == "login" {
                            if self.restart_after_cancel {
                                self.restart_after_cancel = false;
                                self.start_login(tx);
                            } else {
                                self.login_error = Some(if info.detail.is_empty() {
                                    format!("登录未完成（{}）", info.state)
                                } else {
                                    info.detail.clone()
                                });
                            }
                        } else {
                            let detail = if info.detail.is_empty() { info.state.clone() } else { info.detail.clone() };
                            self.show_toast(format!("操作未完成：{detail}"), tx);
                        }
                    }
                    _ => {}
                }
                true
            }
            Evt::Qr { op, png } => {
                if Some(op.as_str()) == self.op_id.as_deref() && self.qr_raw != png {
                    let img = self.qr_cache.load(png.clone());
                    self.qr_raw = png;
                    self.qr = Some(img);
                    self.qr_op = Some(op);
                    true
                } else {
                    false
                }
            }
            Evt::LoggedOut { account: _ } => {
                {
                    self.account_id = None;
                    self.account = None;
                    self.threads.clear();
                    self.threads_loaded = false;
                    self.selected = None;
                    self.messages.clear();
                    self.draft.clear();
                    self.login_started = false;
                    self.op_id = None;
                    self.op_state.clear();
                    self.qr = None;
                    self.qr_raw.clear();
                    self.qr_op = None;
                    self.recheck_left = 0;
                    self.screen = Screen::Login;
                    self.backend.send(Cmd::ListAccounts);
                    tx.wake_after(Duration::from_millis(300));
                }
                true
            }
            Evt::Contacts { account, items } => {
                if self.account_id.as_deref() == Some(account.as_str()) && self.screen == Screen::Main {
                    self.contacts = items;
                    self.contacts_loaded = true;
                    true
                } else {
                    false
                }
            }
            Evt::Threads { account, items } => {
                if self.account_id.as_deref() == Some(account.as_str()) && self.screen == Screen::Main {
                    self.threads = items;
                    self.threads_loaded = true;
                    if let Some(sel) = &self.selected {
                        if !self.threads.iter().any(|t| &t.id == sel) {
                            // Selected chat vanished; keep the open view but update title separately.
                        }
                    }
                    true
                } else {
                    false
                }
            }
            Evt::Messages { account, thread, items } => {
                if self.account_id.as_deref() == Some(account.as_str()) && self.selected.as_deref() == Some(thread.as_str()) {
                    // Keep optimistic bubbles the server has not acknowledged yet (in-flight or failed).
                    let local: Vec<MessageInfo> = self
                        .messages
                        .iter()
                        .filter(|m| (m.pending || m.failed) && !items.iter().any(|n| n.id == m.id))
                        .cloned()
                        .collect();
                    self.messages = items;
                    self.messages.extend(local);
                    true
                } else {
                    false
                }
            }
            Evt::Sent { thread, client_id, ok, error } => {
                let bubble = self.messages.iter_mut().find(|m| m.id == client_id && m.pending);
                let bubble_changed = bubble.is_some();
                if ok {
                    if let Some(m) = bubble {
                        m.pending = false;
                    }
                    if self.selected.as_deref() == Some(thread.as_str()) {
                        self.next_msgs_refresh = tx.clock;
                        self.next_threads_refresh = tx.clock;
                    }
                    tx.wake_after(Duration::from_millis(400));
                } else {
                    if let Some(m) = bubble {
                        m.pending = false;
                        m.failed = true;
                    }
                    let msg = error.unwrap_or_else(|| "发送失败".into());
                    self.show_toast(format!("发送失败：{msg}"), tx);
                }
                matches!(self.selected.as_deref(), Some(t) if t == thread.as_str()) || bubble_changed
            }
            Evt::Failed { context, error } => {
                match context.as_str() {
                    "qr" => {
                        // The QR image is not ready until the challenge exists; polling retries.
                    }
                    "operation" => {
                        // Transient poll failure: retry on the next tick.
                    }
                    "logout" => {
                        self.show_toast(format!("退出登录失败：{error}"), tx);
                    }
                    "login" => {
                        // The hub still holds the previous sign-in operation (409
                        // `operation_in_progress`); retry briefly until it lets go.
                        let busy = error.contains("operation_in_progress") || error.contains("HTTP 409");
                        if (busy || self.restart_after_cancel) && self.start_retries < 12 {
                            self.start_retries += 1;
                            self.retry_start_at = Some(tx.clock + 0.35);
                            tx.wake_after(Duration::from_millis(350));
                        } else {
                            self.restart_after_cancel = false;
                            self.start_retries = 0;
                            self.login_error = Some(error);
                            self.screen = Screen::Login;
                        }
                    }
                    "cancel_login" => {
                        // Could not cancel the running sign-in: keep waiting for it to finish,
                        // then allow a fresh attempt from the retry button.
                        self.restart_after_cancel = false;
                        self.show_toast(format!("刷新二维码失败：{error}"), tx);
                    }
                    "list_accounts" | "create_account" => {
                        self.login_error = Some(error);
                        self.screen = Screen::Login;
                    }
                    "threads" => {
                        self.show_toast(format!("刷新会话失败：{error}"), tx);
                    }
                    "messages" => {
                        self.show_toast(format!("加载消息失败：{error}"), tx);
                    }
                    "contacts" => {
                        self.contacts_loaded = true;
                    }
                    _ => {
                        self.show_toast(error, tx);
                    }
                }
                true
            }
        }
    }

    pub fn logout(&mut self, tx: &mut Tx) {
        if self.demo {
            self.demo = false;
            self.demo_jobs.clear();
            self.stop_media_sessions();
            self.mock = Mock::default();
            self.selected_contact = None;
            self.page = None;
            self.panel = Panel::None;
            self.chat_plus_open = false;
            self.tab = Tab::Chats;
            self.contacts.clear();
            self.contacts_loaded = false;
            self.account = None;
            self.account_id = None;
            self.selected = None;
            self.messages.clear();
            self.draft.clear();
            self.threads.clear();
            self.threads_loaded = false;
            self.login_started = false;
            self.op_id = None;
            self.op_state.clear();
            self.qr = None;
            self.qr_raw.clear();
            self.qr_op = None;
            self.screen = Screen::Login;
            self.next_op_poll = tx.clock;
            self.backend.send(Cmd::ListAccounts);
            tx.wake_after(Duration::from_millis(300));
            return;
        }
        let Some(account) = self.account_id.clone() else { return };
        self.stop_media_sessions();
        self.page = None;
        self.panel = Panel::None;
        self.chat_plus_open = false;
        self.tab = Tab::Chats;
        self.backend.send(Cmd::Logout { account });
        self.selected = None;
        self.messages.clear();
        self.threads.clear();
        self.threads_loaded = false;
        self.contacts.clear();
        self.contacts_loaded = false;
        self.account = None;
        self.login_started = false;
        self.op_id = None;
        self.op_state.clear();
        self.qr = None;
        self.qr_raw.clear();
        self.qr_op = None;
        self.account_id = None;
        self.screen = Screen::Login;
        self.next_op_poll = tx.clock;
        tx.wake_after(Duration::from_millis(500));
    }
}

/// Chat-list preview text for an outgoing message of any kind.
fn message_preview(kind: &MsgKind, body: &str) -> String {
    match kind {
        MsgKind::Text | MsgKind::Link | MsgKind::Other | MsgKind::System => body.to_string(),
        MsgKind::Image => format!("[图片] {body}"),
        MsgKind::Voice => format!("[语音] {body}"),
        MsgKind::Video => format!("[视频] {body}"),
        MsgKind::File => format!("[文件] {body}"),
        MsgKind::Sticker => "[表情]".to_string(),
        MsgKind::Location => format!("[位置] {body}"),
        MsgKind::RedPacket => "[红包]".to_string(),
        MsgKind::Transfer => format!("[转账] {body}"),
    }
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(ev) = s.backend.evt_rx.try_recv() {
        changed |= s.on_event(ev, tx);
    }
    if let Some((_, until)) = s.toast {
        if now >= until {
            s.toast = None;
            changed = true;
        }
    }
    if s.screen == Screen::Main {
        changed |= s.poll_media(now, tx);
    }
    match s.screen {
        Screen::Login => {
            if let Some(t) = s.retry_start_at {
                if now >= t {
                    s.retry_start_at = None;
                    s.start_login(tx);
                } else {
                    tx.wake_after(Duration::from_secs_f64((t - now).clamp(0.05, 0.5)));
                }
            }
            if s.retry_start_at.is_some() {
                // Waiting for the short retry timer above.
            } else if let Some(op) = s.op_id.clone() {
                const TERMINAL: [&str; 6] = ["succeeded", "failed", "cancelled", "expired", "rejected", "needs_login"];
                if !TERMINAL.contains(&s.op_state.as_str()) {
                    if now >= s.next_op_poll {
                        s.next_op_poll = now + 1.2;
                        if let Some(account) = s.account_id.clone() {
                            let want_qr = !matches!(s.op_state.as_str(), "awaiting_approval" | "succeeded" | "failed" | "cancelled" | "expired" | "rejected" | "needs_login");
                            s.backend.send(Cmd::PollOperation { account, op, want_qr });
                        }
                    }
                    let wait = (s.next_op_poll - now).clamp(0.05, 1.2);
                    tx.wake_after(Duration::from_secs_f64(wait));
                }
            } else if s.account_id.is_some() && !s.login_started {
                s.start_login(tx);
                changed = true;
            } else {
                tx.wake_after(Duration::from_millis(800));
            }
        }
        Screen::Main if s.demo => {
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
                        s.messages.push(MessageInfo {
                            id: format!("demo-reply-{}", job.client_id),
                            thread: job.thread.clone(),
                            outgoing: false,
                            sender: Some(sender),
                            sender_name,
                            body: body.to_string(),
                            time: backend::clock_time_now(),
                            kind: MsgKind::Text,
                            pending: false,
                            failed: false,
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
            // Simulated call overlay ticks (connecting -> connected, elapsed timer).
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
            // Scripted incoming messages from mock contacts so the offline demo feels alive.
            if s.mock.next_incoming_at <= 0.0 {
                s.mock.next_incoming_at = now + 9.0;
            } else if now >= s.mock.next_incoming_at {
                s.mock.incoming_seq += 1;
                let idx = ((s.mock.incoming_seq - 1) as usize) % mock_data::INCOMING.len();
                let (tid, sid, sname, body) = mock_data::INCOMING[idx];
                let thread_id = tid.to_string();
                let is_group = thread_id.ends_with("@chatroom");
                let preview = if is_group { format!("{sname}：{body}") } else { body.to_string() };
                let mut muted = false;
                let viewing = s.selected.as_deref() == Some(thread_id.as_str()) && s.page.is_none();
                if let Some(t) = s.threads.iter_mut().find(|t| t.id == thread_id) {
                    t.preview = preview;
                    t.time = backend::clock_time_now();
                    muted = t.muted;
                    if !muted && !viewing {
                        t.unread += 1;
                    }
                }
                if viewing {
                    s.messages.push(MessageInfo {
                        id: format!("demo-in-{}", s.mock.incoming_seq),
                        thread: thread_id.clone(),
                        outgoing: false,
                        sender: Some(sid.to_string()),
                        sender_name: if is_group { Some(sname.to_string()) } else { None },
                        body: body.to_string(),
                        time: backend::clock_time_now(),
                        kind: MsgKind::Text,
                        pending: false,
                        failed: false,
                    });
                    changed = true;
                } else if !muted {
                    s.show_toast(format!("{sname} 发来一条消息"), tx);
                }
                s.mock.next_incoming_at = now + 24.0;
            }
            wake_at = Some(wake_at.map_or(s.mock.next_incoming_at, |t: f64| t.min(s.mock.next_incoming_at)));
            if let Some(t) = wake_at {
                tx.wake_after(Duration::from_secs_f64((t - now).clamp(0.05, 2.0)));
            }
        }
        Screen::Main => {
            if let Some(account) = s.account_id.clone() {
                if now >= s.next_threads_refresh {
                    s.next_threads_refresh = now + 2.0;
                    s.backend.send(Cmd::RefreshThreads { account: account.clone() });
                }
                let mut next_due = s.next_threads_refresh;
                if let Some(thread) = s.selected.clone() {
                    if now >= s.next_msgs_refresh {
                        s.next_msgs_refresh = now + 1.5;
                        s.backend.send(Cmd::LoadMessages { account, thread });
                    }
                    next_due = next_due.min(s.next_msgs_refresh);
                }
                let wait = (next_due - now).clamp(0.05, 2.0);
                tx.wake_after(Duration::from_secs_f64(wait));
            }
        }
        Screen::Boot => {
            tx.wake_after(Duration::from_millis(400));
        }
        Screen::StartupError(_) => {}
    }
    changed
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

fn setup(s: &mut State, waker: Waker) {
    media::setup(s, waker);
}

/// System back gesture entry (Android predictive back, OpenHarmony `onBackPressed`).
fn on_back(s: &mut State, ev: rune::BackGestureEvent, tx: &mut Tx) -> bool {
    match ev {
        rune::BackGestureEvent::Committed => s.handle_back(tx),
        _ => false,
    }
}

pub fn build_app() -> App<State> {
    App::new(AppSpec {
        poll: Some(poll),
        setup: Some(setup),
        ..AppSpec::new("微信", (412.0, 892.0), State::default, view)
    })
    .on_back_gesture(on_back)
}

pub fn start() {
    build_app().run();
}

rune::rune_ohos_main!(start);
