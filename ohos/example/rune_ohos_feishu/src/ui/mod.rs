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
use crate::ui::common::avatar;
use crate::{Page, Screen, State, Tab};

const TITLEBAR_H: f32 = 38.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = s.palette(cx);
    let (w, window_h) = cx.window_size();
    let kb = if cx.keyboard_resizes_viewport() { 0.0 } else { cx.keyboard_inset() };
    let system_dark = cx.system_dark();
    // Desktop hosts draw their own titlebar (no native frame); OHOS keeps the system status bar.
    let custom_titlebar = !cfg!(target_env = "ohos");
    let show_titlebar = custom_titlebar && !cx.is_full_screen();
    let tb = if show_titlebar { TITLEBAR_H } else { 0.0 };
    let h = (window_h - tb).max(0.0);
    let mut body = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg).key("feishu-body");
    let desktop = w >= 700.0 && h >= 380.0;
    match &s.screen {
        Screen::Login => body = body.child(if desktop {
            row().w_full().h_full().fill(p.cell_bg)
                .child(el().grow(1.0).h_full().fill(mix(51, 112, 255, 0.06)).center()
                    .child(col().items_center().gap(10.0)
                        .child(el().size(72.0, 72.0).radius(18.0).fill(p.accent).center().child(icon(&icons::LOGO, 42.0).color(Color::WHITE)))
                        .child(text("飞书".to_string()).font(TextStyle::new(26.0, 700.0)).color(p.text))
                        .child(text("Feishu Open Platform · 桌面版".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))))
                .child(el().w(460.0).h_full().fill(p.cell_bg).center().child(login::view(s, &p)))
        } else {
            login::view(s, &p)
        }),
        Screen::Main if desktop => {
            body = body.child(desktop_view(s, &p, w, h, system_dark));
        }
        Screen::Main => {
            if let Some(page) = s.page {
                if let Page::ChatInfo = page {
                    if let Some(chat) = &s.selected {
                        body = body.child(chat::info_page(s, &p, chat));
                    }
                } else {
                    body = body.child(match page {
                        Page::Search => pages::search(s, &p),
                        Page::Scan => pages::scan(s, &p, w, h),
                        Page::ContactProfile => pages::contact_profile(s, &p),
                        Page::Settings => me::settings_page(s, &p),
                        Page::General => me::general_page(s, &p, system_dark),
                        Page::About => me::about_page(&p),
                        Page::Connections => me::connections_page(s, &p),
                        Page::Accounts => pages::accounts_page(s, &p),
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
                body = body.child(chat::view(s, &p, kb, w, chat));
            } else {
                let content = match s.tab {
                    Tab::Chats => chats::view(s, &p, w, h),
                    Tab::Contacts => contacts::view(s, &p, w, h),
                    Tab::Workspace => workspace::view(s, &p, w, h),
                    Tab::Me => me::view(s, &p),
                };
                body = body.child(
                    col().w_full().h_full().key("main-shell").child(content).child(tab_bar(s, &p)),
                );
            }
        }
    }
    if s.screen == Screen::Main {
        if s.mock.call.is_some() {
            body = body.child(overlays::call_overlay(s, &p, w, h));
        }
        if let Some(id) = s.mock.view_image.clone() {
            body = body.child(overlays::image_viewer(s, w, h, &id));
        }
    }
    if let Some((msg, _)) = &s.toast {
        let tw = (w - 64.0).min(320.0);
        body = body.child(
            col().absolute(((w - tw) * 0.5).max(12.0), 96.0).w(tw).items_center()
                .child(
                    el().px(14.0).py(10.0).radius(8.0).fill(mix(0, 0, 0, 0.82)).center().shadow(4.0, 12.0, mix(0, 0, 0, 0.25))
                        .child(text(msg.clone()).font(TextStyle::new(13.5, 400.0)).color(Color::WHITE).wrap().max_w_frac(1.0)),
                ),
        );
    }
    let mut root = col().w_full().h_full().fill(p.list_bg).key("feishu-root");
    if show_titlebar {
        root = root.child(desktop_titlebar(s, &p, cx));
    } else if s.screen == Screen::Main {
        // Mobile has no app-drawn titlebar: show the same low-emphasis status line as a thin strip.
        if let Some((hint, _)) = &s.hint {
            root = root.child(hint_strip(hint, &p));
        }
    }
    root.child(body)
}

/// A subtle one-line status used in the desktop titlebar / mobile hint strip.
fn hint_line(hint: &str, p: &Palette) -> El {
    row().items_center().gap(5.0).min_w(0.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(p.text_muted))
        .child(text(hint.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1))
}

fn hint_strip(hint: &str, p: &Palette) -> El {
    row().w_full().h(24.0).px(14.0).center_y().gap(6.0).fill(p.bar_bg)
        .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
        .key("status-hint")
        .child(el().size(6.0, 6.0).radius(3.0).fill(p.text_muted))
        .child(text(hint.to_string()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim).max_lines(1).grow(1.0).min_w(0.0))
}

/// The app-drawn desktop titlebar band: drag region, brand, account and connection mode.
/// Rune draws the window's own caption controls over its trailing edge (insets.trailing).
fn desktop_titlebar(s: &State, p: &Palette, cx: &mut Cx<State>) -> El {
    cx.caption_color(if p.dark { Color::WHITE } else { Color::BLACK });
    cx.titlebar_height(TITLEBAR_H);
    let insets = cx.chrome_insets();
    let acc = s.account.clone().unwrap_or_default();
    let name = if acc.name.is_empty() { "未登录".to_string() } else { acc.name.clone() };
    let mode = match s.auth_mode.as_str() {
        "user_access_token" => "个人身份",
        "tenant_access_token" => "应用身份",
        "demo" => "演示模式",
        _ => "",
    };
    let mut bar = row().w_full().h(TITLEBAR_H).fill(p.bar_bg).center_y().window_drag()
        .key("desktop-titlebar")
        .pl(insets.leading + 12.0).pr(insets.trailing + 8.0).gap(8.0)
        .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
        .child(el().size(20.0, 20.0).radius(5.0).fill(p.accent).center().child(icon(&icons::LOGO, 13.0).color(Color::WHITE)))
        .child(text("飞书".to_string()).font(TextStyle::new(13.0, 600.0)).color(p.text));
    // The add-bot form opened over a running session keeps that session, so its account stays.
    if s.screen == Screen::Main || s.login_add_from_main {
        bar = bar
            .child(el().w(0.5).h(14.0).fill(p.border))
            .child(text(name).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1))
            .child(el().grow(1.0));
        if let Some((hint, _)) = &s.hint {
            bar = bar.child(hint_line(hint, p)).child(el().w(4.0));
        }
        if !mode.is_empty() {
            bar = bar.child(
                el().px(6.0).py(2.0).radius(4.0).fill(mix(51, 112, 255, 0.10))
                    .child(text(mode.to_string()).font(TextStyle::new(10.5, 500.0)).color(p.accent)),
            );
        }
        if s.demo {
            bar = bar.child(
                el().px(6.0).py(2.0).radius(4.0).fill(mix(0, 0, 0, 0.04))
                    .child(text("离线示例数据".to_string()).font(TextStyle::new(10.5, 400.0)).color(p.text_muted)),
            );
        }
    } else {
        bar = bar.child(el().grow(1.0));
    }
    // Leave a small gap before the Rune-drawn caption buttons on Windows.
    bar.child(el().size(4.0, 1.0))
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


fn desktop_view(s: &State, p: &Palette, w: f32, h: f32, system_dark: bool) -> El {
    let list_w = 312.0;
    let rail_w = 68.0;
    let pane_w = (w - rail_w - list_w).max(200.0);
    let content_list = match s.tab {
        Tab::Chats => chats::view(s, p, list_w, h),
        Tab::Contacts => contacts::view(s, p, list_w, h),
        Tab::Workspace => workspace::view(s, p, list_w, h),
        Tab::Me => me::view(s, p),
    };
    let pane = if let Some(page) = s.page {
        if let Page::ChatInfo = page {
            match &s.selected {
                Some(chat) => chat::info_page(s, p, chat),
                None => desktop_placeholder(s, p, pane_w, h),
            }
        } else {
            match page {
                Page::Search => pages::search(s, p),
                Page::Scan => pages::scan(s, p, pane_w, h),
                Page::ContactProfile => pages::contact_profile(s, p),
                Page::Settings => me::settings_page(s, p),
                Page::General => me::general_page(s, p, system_dark),
                Page::About => me::about_page(p),
                Page::Connections => me::connections_page(s, p),
                Page::Accounts => pages::accounts_page(s, p),
                Page::DocViewer => pages::doc_viewer(s, p),
                Page::AppCalendar => pages::app_calendar(p),
                Page::AppTask => pages::app_task(s, p),
                Page::AppApproval => pages::app_approval(s, p),
                Page::AppAttendance => pages::app_attendance(s, p),
                Page::AppBitable => pages::app_bitable(p),
                Page::AppDoc => pages::app_doc(p),
                Page::AppGeneric => pages::app_generic(s, p),
                Page::ChatInfo => unreachable!(),
            }
        }
    } else if let Some(chat) = &s.selected {
        chat::view(s, p, 0.0, pane_w, chat)
    } else {
        desktop_placeholder(s, p, pane_w, h)
    };
    row().w_full().h_full().fill(p.list_bg).key("desktop-shell")
        .child(desktop_rail(s, p))
        .child(
            col().w(list_w).h_full().fill(p.list_bg).border_sides([0.0, 0.5, 0.0, 0.0], p.border)
                .key("desktop-list-col").child(content_list),
        )
        .child(
            col().grow(1.0).min_w(0.0).h_full().min_h(0.0).fill(p.chat_bg).key("desktop-content").child(pane),
        )
}

fn desktop_placeholder(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let hint = match s.tab {
        Tab::Chats => "选择一个会话开始聊天",
        Tab::Contacts => "选择一位联系人查看名片",
        Tab::Workspace => "从左侧工作台打开一个应用",
        Tab::Me => "在左侧选择设置或账号信息",
    };
    col().absolute(0.0, 0.0).w(w).h(h).fill(p.chat_bg).items_center().justify_center().gap(12.0).key("desktop-placeholder")
        .child(el().size(64.0, 64.0).radius(16.0).fill(mix(51, 112, 255, 0.12)).center().child(icon(&icons::LOGO, 34.0).color(p.accent)))
        .child(text("飞书".to_string()).font(TextStyle::new(20.0, 700.0)).color(p.text))
        .child(text(hint.to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
        .child(text("服务器接口：open.feishu.cn/open-apis".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted))
}

fn desktop_rail(s: &State, p: &Palette) -> El {
    let acc = s.account.clone().unwrap_or_default();
    let name = if acc.name.is_empty() { "未登录".to_string() } else { acc.name.clone() };
    let total_unread: u32 = s.chats.iter().map(|c| c.unread).sum();
    let mut rail = col().w(68.0).h_full().fill(p.bar_bg).items_center().pt(14.0).pb(10.0).gap(4.0)
        .border_sides([0.0, 0.5, 0.0, 0.0], p.border).key("desktop-rail");
    rail = rail
        .child(
            avatar(&acc.open_id, &name, 38.0, 10.0).key("rail-avatar")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.set_tab(Tab::Me, tx)),
        )
        .child(el().h(6.0))
        .child(rail_round(&icons::SEARCH, p, "rail-search").on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Search)))
        .child(
            rail_round(&icons::PLUS, p, "rail-plus").on_press(|st: &mut State, tx: &mut rune::Tx| {
                st.set_tab(Tab::Chats, tx);
                st.chat_plus_open = !st.chat_plus_open;
            }),
        )
        .child(el().h(4.0));

    let nav: [(&'static Icon, &'static Icon, &str, u8, u32); 7] = [
        (&icons::TAB_MSG, &icons::TAB_MSG_FILL, "消息", 0, total_unread),
        (&icons::TAB_CONTACTS, &icons::TAB_CONTACTS_FILL, "通讯录", 1, 0),
        (&icons::CALENDAR, &icons::CALENDAR, "日历", 2, 0),
        (&icons::DOC, &icons::DOC, "云文档", 3, 0),
        (&icons::TABLE, &icons::TABLE, "多维表格", 4, 0),
        (&icons::TAB_APPS, &icons::TAB_APPS_FILL, "工作台", 5, 0),
        (&icons::TAB_ME, &icons::TAB_ME_FILL, "我的", 6, 0),
    ];
    for (i, (outline, filled, label, action, badge)) in nav.iter().enumerate() {
        let active = match action {
            0 => s.tab == Tab::Chats && s.page.is_none(),
            1 => s.tab == Tab::Contacts && s.page.is_none(),
            2 => matches!(s.page, Some(crate::Page::AppCalendar)),
            3 => matches!(s.page, Some(crate::Page::AppDoc | crate::Page::DocViewer)),
            4 => matches!(s.page, Some(crate::Page::AppBitable)),
            5 => s.tab == Tab::Workspace && s.page.is_none(),
            _ => s.tab == Tab::Me && s.page.is_none(),
        };
        let tint = if active { p.accent } else { p.tab_inactive };
        let mut icon_wrap = el().size(28.0, 26.0).center()
            .child(icon(if active { filled } else { outline }, 22.0).color(tint));
        if *badge > 0 {
            let n = (*badge).min(99);
            icon_wrap = icon_wrap.child(
                el().h(15.0).min_w(15.0).px(4.0).radius(7.5).fill(p.badge).center().absolute(14.0, -3.0)
                    .child(text(n.to_string()).font(TextStyle::new(9.5, 600.0)).color(Color::WHITE)),
            );
        }
        let action = *action;
        rail = rail.child(
            col().w(56.0).h(54.0).radius(10.0).items_center().justify_center().gap(2.0)
                .fill(if active { mix(51, 112, 255, 0.12) } else { Color::TRANSPARENT })
                .hover_fill(p.hover).press_fill(p.active)
                .key(format!("rail-nav-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| match action {
                    0 => { st.page = None; st.set_tab(Tab::Chats, tx); }
                    1 => { st.page = None; st.set_tab(Tab::Contacts, tx); }
                    2 => { st.tab = Tab::Workspace; st.open_app("calendar"); tx.wake_after(std::time::Duration::from_millis(30)); }
                    3 => { st.tab = Tab::Workspace; st.open_app("doc"); tx.wake_after(std::time::Duration::from_millis(30)); }
                    4 => { st.tab = Tab::Workspace; st.open_app("bitable"); tx.wake_after(std::time::Duration::from_millis(30)); }
                    5 => { st.page = None; st.set_tab(Tab::Workspace, tx); }
                    _ => { st.page = None; st.set_tab(Tab::Me, tx); }
                })
                .child(icon_wrap)
                .child(text(label.to_string()).font(TextStyle::new(10.0, if active { 600.0 } else { 400.0 })).color(tint)),
        );
    }
    rail
}

fn rail_round(ic: &'static Icon, p: &Palette, key: &str) -> El {
    el().size(38.0, 38.0).radius(19.0).fill(p.input_bg).center().hover_fill(p.active).press_fill(p.active).key(key.to_string())
        .child(icon(ic, 18.0).color(p.text_dim))
}
