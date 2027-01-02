//! Rune views for the Feishu client: login, four main tabs, chat detail and secondary pages.

mod chat;
mod chats;
mod common;
mod contacts;
mod login;
mod me;
mod overlays;
mod pages;
mod workspace;

use rune::{Color, Cx, El, Icon, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, mix};
use crate::{Page, Screen, State, Tab};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = s.palette(cx);
    let (w, h) = cx.window_size();
    let kb = if cx.keyboard_resizes_viewport() { 0.0 } else { cx.keyboard_inset() };
    let system_dark = cx.system_dark();
    let mut root = col().w_full().h_full().fill(p.list_bg).key("feishu-root");
    match &s.screen {
        Screen::Login => root = root.child(login::view(s, &p)),
        Screen::Main => {
            if let Some(page) = s.page {
                if let Page::ChatInfo = page {
                    if let Some(chat) = &s.selected {
                        root = root.child(chat::info_page(s, &p, chat));
                    }
                } else {
                    root = root.child(match page {
                        Page::Search => pages::search(s, &p),
                        Page::Scan => pages::scan(s, &p, w, h),
                        Page::ContactProfile => pages::contact_profile(s, &p),
                        Page::Settings => me::settings_page(s, &p),
                        Page::General => me::general_page(s, &p, system_dark),
                        Page::About => me::about_page(&p),
                        Page::Connections => me::connections_page(s, &p),
                        Page::DocViewer => pages::doc_viewer(s, &p),
                        Page::AppCalendar => pages::app_calendar(&p),
                        Page::AppTask => pages::app_task(s, &p),
                        Page::AppApproval => pages::app_approval(s, &p),
                        Page::AppAttendance => pages::app_attendance(s, &p),
                        Page::AppBitable => pages::app_bitable(&p),
                        Page::AppDoc => pages::app_doc(&p),
                        Page::AppGeneric => pages::app_generic(s, &p),
                        Page::ChatInfo => unreachable!(),
                    });
                }
            } else if let Some(chat) = &s.selected {
                root = root.child(chat::view(s, &p, kb, w, chat));
            } else {
                let content = match s.tab {
                    Tab::Chats => chats::view(s, &p, w, h),
                    Tab::Contacts => contacts::view(s, &p, w, h),
                    Tab::Workspace => workspace::view(s, &p, w, h),
                    Tab::Me => me::view(s, &p),
                };
                root = root.child(
                    col().w_full().h_full().key("main-shell").child(content).child(tab_bar(s, &p)),
                );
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
    let total_unread: u32 = s.chats.iter().map(|c| c.unread).sum();
    let tabs: [(Tab, &str, &'static Icon, &'static Icon); 4] = [
        (Tab::Chats, "消息", &icons::TAB_MSG, &icons::TAB_MSG_FILL),
        (Tab::Contacts, "通讯录", &icons::TAB_CONTACTS, &icons::TAB_CONTACTS_FILL),
        (Tab::Workspace, "工作台", &icons::TAB_APPS, &icons::TAB_APPS_FILL),
        (Tab::Me, "我的", &icons::TAB_ME, &icons::TAB_ME_FILL),
    ];
    let mut bar = row().w_full().h(56.0).fill(p.tab_bg).border_sides([0.5, 0.0, 0.0, 0.0], p.border).key("tab-bar");
    for (i, &(tab, label, outline, filled)) in tabs.iter().enumerate() {
        let active = s.tab == tab;
        let tint = if active { p.accent } else { p.tab_inactive };
        let mut icon_wrap = el().size(28.0, 26.0)
            .child(icon(if active { filled } else { outline }, 24.0).color(tint).absolute(2.0, 1.0));
        if tab == Tab::Chats && total_unread > 0 {
            let n = total_unread.min(99);
            icon_wrap = icon_wrap.child(
                el().h(16.0).min_w(16.0).px(4.0).radius(8.0).fill(p.badge).center().absolute(12.0, 0.0)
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
