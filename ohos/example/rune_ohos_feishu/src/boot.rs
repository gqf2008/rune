//! Building the initial app state: saved bot accounts, credentials baked in at build time or
//! supplied by the environment, and the demo start view.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{ImageCache, TextEdit, Waker};

use crate::accounts::{self, Account};
use crate::api;
use crate::demo;
use crate::{Mock, Page, Panel, Screen, State, Tab};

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
            login_app_secret: TextEdit::default().secure(),
            login_user_token: TextEdit::default().secure(),
            login_error: None,
            login_busy: false,
            auto_connect: std::env::var_os("FEISHU_AUTOCONNECT").is_some() || has_builtin_credentials(),
            accounts: Vec::new(),
            login_show_add: true,
            login_add_from_main: false,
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
            ws_gen: 0,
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

fn has_builtin_credentials() -> bool {
    let id = option_env!("FEISHU_APP_ID").unwrap_or("");
    let secret = option_env!("FEISHU_APP_SECRET").unwrap_or("");
    let token = option_env!("FEISHU_USER_TOKEN").unwrap_or("");
    (!id.is_empty() && !secret.is_empty()) || !token.is_empty()
}
