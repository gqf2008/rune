//! 微信（鸿蒙版）— a WeChat client for OpenHarmony built with Rune.
//!
//! The WeChat protocol stack comes from agent-wechat (`wechat-hub` /
//! `wechat-protocol`): the hub runs in-process on a background thread and the
//! Rune UI talks to its loopback HTTP API.

mod backend;
mod demo;
mod icons;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use rune::{App, AppSpec, Cx, El, Image, ImageCache, TextEdit, Tx, Waker};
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
        tx.wake_after(Duration::from_millis(200));
    }

    pub fn close_thread(&mut self) {
        self.selected = None;
        self.messages.clear();
        self.draft.clear();
        self.panel = Panel::None;
    }

    pub fn set_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.tab = tab;
        self.page = None;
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
        self.page = Some(page);
        self.chat_plus_open = false;
    }

    pub fn close_page(&mut self) {
        self.page = None;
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
        let Some(account) = self.account_id.clone() else { return };
        let Some(thread) = self.selected.clone() else { return };
        self.draft.clear();
        self.pending_seq += 1;
        let tmp = format!("pending-{}", self.pending_seq);
        self.messages.push(MessageInfo {
            id: tmp.clone(),
            thread: thread.clone(),
            outgoing: true,
            sender: None,
            sender_name: None,
            body: text.clone(),
            time: backend::clock_time_now(),
            kind: MsgKind::Text,
            pending: true,
            failed: false,
        });
        if self.demo {
            let sent_at = tx.clock;
            self.demo_jobs.push(demo::Job { thread, client_id: tmp, sent_at, marked: false, replied: false });
            self.toast = None;
            tx.wake_after(Duration::from_millis(300));
            return;
        }
        self.backend.send(Cmd::SendText { account, thread, text, client_id: tmp });
        self.toast = None;
        tx.wake_after(Duration::from_millis(600));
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

pub fn build_app() -> App<State> {
    App::new(AppSpec {
        poll: Some(poll),
        ..AppSpec::new("微信", (412.0, 892.0), State::default, view)
    })
}

pub fn start() {
    build_app().run();
}

rune::rune_ohos_main!(start);
