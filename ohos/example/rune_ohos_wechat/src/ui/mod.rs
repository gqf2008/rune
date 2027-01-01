//! Rune views for the WeChat client: login, the four main tabs, chat detail and pages.

mod chat;
mod chats;
mod common;
mod contacts;
mod discover;
mod login;
mod me;
mod moments;
mod overlays;
mod pages_contacts;
mod pages_discover;
mod pages_me;

use rune::{Color, Cx, El, Icon, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, mix};
use crate::{Page, Screen, State, Tab};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = s.palette(cx);
    let (w, h) = cx.window_size();
    let kb = if cx.keyboard_resizes_viewport() { 0.0 } else { cx.keyboard_inset() };
    let system_dark = cx.system_dark();
    let mut root = col().w_full().h_full().fill(p.list_bg).key("wechat-root");
    match &s.screen {
        Screen::Boot => root = root.child(boot_view(p)),
        Screen::StartupError(e) => root = root.child(startup_error_view(p, e)),
        Screen::Login => root = root.child(login::view(s, &p)),
        Screen::Main => {
            if let Some(page) = s.page {
                if let Page::ChatInfo = page {
                    if let Some(thread) = &s.selected {
                        root = root.child(chat::info_page(s, &p, thread));
                    }
                } else {
                    root = root.child(match page {
                        Page::Settings => me::settings_page(s, &p),
                        Page::General => me::general_page(s, &p, system_dark),
                        Page::About => me::about_page(&p),
                        Page::Profile => me::profile_page(s, &p),
                        Page::Search => moments::search_page(s, &p),
                        Page::Moments => moments::moments_page(s, &p),
                        Page::Article => moments::article_page(s, &p),
                        Page::Scan => pages_discover::scan(s, &p, w, h),
                        Page::Shake => pages_discover::shake(s, &p),
                        Page::Channels => pages_discover::channels(&p),
                        Page::Live => pages_discover::live(&p),
                        Page::Look => pages_discover::look(&p),
                        Page::SearchWeb => pages_discover::search_web(s, &p),
                        Page::Nearby => pages_discover::nearby(&p),
                        Page::Shopping => pages_discover::shopping(&p),
                        Page::Games => pages_discover::games(&p),
                        Page::MiniPrograms => pages_discover::mini_programs(&p),
                        Page::NewFriends => pages_contacts::new_friends(s, &p),
                        Page::OnlyChats => pages_contacts::only_chats(s, &p),
                        Page::Groups => pages_contacts::groups(s, &p),
                        Page::Tags => pages_contacts::tags(&p),
                        Page::OfficialAccounts => pages_contacts::official_accounts(&p),
                        Page::ContactProfile => pages_contacts::contact_profile(s, &p),
                        Page::AddFriend => pages_contacts::add_friend(s, &p),
                        Page::GroupCreate => pages_contacts::group_create(s, &p),
                        Page::PayQr => pages_contacts::pay_qr(s, &p),
                        Page::Services => pages_me::services(&p),
                        Page::Favorites => pages_me::favorites(&p),
                        Page::Cards => pages_me::cards(&p),
                        Page::Stickers => pages_me::stickers(s, &p),
                        Page::AccountSecurity => pages_me::account_security(&p),
                        Page::NotifySettings => pages_me::notify_settings(s, &p),
                        Page::ChatSettings => pages_me::chat_settings(s, &p),
                        Page::Privacy => pages_me::privacy(s, &p),
                        Page::Help => pages_me::help(&p),
                        Page::ChatInfo => unreachable!(),
                    });
                }
            } else if let Some(thread) = &s.selected {
                root = root.child(chat::view(s, &p, kb, w, thread));
            } else {
                let content = match s.tab {
                    Tab::Chats => chats::view(s, &p, w, h),
                    Tab::Contacts => contacts::view(s, &p, w, h),
                    Tab::Discover => discover::view(s, &p),
                    Tab::Me => me::view(s, &p),
                };
                root = root.child(col().w_full().h_full().key("main-shell").child(content).child(tab_bar(s, &p)));
            }
        }
    }
    if s.screen == Screen::Main {
        if s.mock.call.is_some() {
            root = root.child(overlays::call_overlay(s, &p, w, h));
        }
        if let Some(id) = s.mock.view_image.clone() {
            root = root.child(overlays::image_viewer(s, w, h, &id));
        }
    }
    if let Some((msg, _)) = &s.toast {
        let tw = (w - 64.0).min(320.0);
        root = root.child(
            col().absolute(((w - tw) * 0.5).max(12.0), 96.0).w(tw).items_center()
                .child(
                    el().px(14.0).py(10.0).radius(8.0).fill(mix(0, 0, 0, 0.82)).center().shadow(4.0, 12.0, mix(0, 0, 0, 0.25))
                        .child(text(msg.clone()).font(TextStyle::new(13.5, 400.0)).color(Color::WHITE).wrap().max_w_frac(1.0)),
                ),
        );
    }
    root
}

fn tab_bar(s: &State, p: &Palette) -> El {
    let total_unread: u32 = s.threads.iter().map(|t| t.unread).sum();
    let tabs: [(Tab, &str, &'static Icon, &'static Icon); 4] = [
        (Tab::Chats, "微信", &icons::TAB_CHAT, &icons::TAB_CHAT_FILL),
        (Tab::Contacts, "通讯录", &icons::TAB_CONTACTS, &icons::TAB_CONTACTS_FILL),
        (Tab::Discover, "发现", &icons::TAB_DISCOVER, &icons::TAB_DISCOVER_FILL),
        (Tab::Me, "我", &icons::TAB_ME, &icons::TAB_ME_FILL),
    ];
    let mut bar = row().w_full().h(56.0).fill(p.tab_bg).border_sides([0.5, 0.0, 0.0, 0.0], p.border).key("tab-bar");
    for (i, &(tab, label, outline, filled)) in tabs.iter().enumerate() {
        let active = s.tab == tab;
        let tint = if active { p.accent } else { p.tab_inactive };
        let mut icon_wrap = el().size(28.0, 26.0)
            .child(icon(if active { filled } else { outline }, 25.0).color(tint).absolute(1.5, 0.5));
        if tab == Tab::Chats && total_unread > 0 {
            let n = total_unread.min(99);
            icon_wrap = icon_wrap.child(
                el().h(16.0).min_w(16.0).px(4.0).radius(8.0).fill(p.badge).center().absolute(11.0, 0.0)
                    .child(text(n.to_string()).font(TextStyle::new(10.0, 600.0)).color(Color::WHITE)),
            );
        }
        bar = bar.child(
            col().grow(1.0).h_full().items_center().justify_center().gap(2.0)
                .key(format!("tab-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.set_tab(tab, tx))
                .child(icon_wrap)
                .child(
                    text(label.to_string()).font(TextStyle::new(10.5, if active { 600.0 } else { 400.0 })).color(tint),
                ),
        );
    }
    bar
}

fn boot_view(p: Palette) -> El {
    col().w_full().h_full().fill(p.cell_bg).items_center().justify_center().gap(14.0)
        .child(
            el().size(72.0, 72.0).radius(18.0).fill(p.accent).center()
                .child(icon(&icons::CHAT, 36.0).color(Color::WHITE)),
        )
        .child(text("微信".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text))
        .child(text("正在启动协议后端…".to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim))
}

fn startup_error_view(p: Palette, msg: &str) -> El {
    col().w_full().h_full().fill(p.cell_bg).items_center().justify_center().gap(12.0).px(32.0)
        .child(el().size(60.0, 60.0).radius(16.0).fill(mix(250, 81, 81, 0.14)).center()
            .child(icon(&icons::CLOSE, 28.0).color(p.danger)))
        .child(text("后端启动失败".to_string()).font(TextStyle::new(19.0, 700.0)).color(p.text))
        .child(text(msg.to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0))
        .child(text("请检查应用存储权限后重启应用".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted))
}
