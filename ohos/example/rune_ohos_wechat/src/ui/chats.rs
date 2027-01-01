//! 微信 tab: chat list header, search field, thread rows and the "+" popup menu.

use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::backend::ThreadInfo;
use crate::icons;
use crate::theme::{Palette, mix};
use crate::ui::common::{avatar, hairline, icon_button, search_bar, unread_badge};
use crate::State;

pub fn view(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg);

    let mut header = row().w_full().h(52.0).px(16.0).center_y().fill(p.bar_bg).gap(0.0)
        .child(text("微信".to_string()).font(TextStyle::new(21.0, 700.0)).color(p.text));
    if s.demo {
        header = header.child(
            el().ml(6.0).px(5.0).py(1.5).radius(4.0).fill(mix(7, 193, 96, 0.14)).center()
                .child(text("演示").font(TextStyle::new(10.0, 600.0)).color(p.accent)),
        );
    }
    header = header
        .child(el().grow(1.0))
        .child(
            icon_button(&icons::SEARCH, 21.0, p.text, p).key("chats-search")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::Search)),
        )
        .child(
            icon_button(&icons::PLUS, 23.0, p.text, p).key("chats-plus")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| {
                    st.chat_plus_open = !st.chat_plus_open;
                }),
        );
    root = root.child(header);
    root = root.child(
        row().w_full().fill(p.bar_bg)
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::Search))
            .child(search_bar(p, "搜索")),
    );

    if s.threads.is_empty() {
        let hint = if s.threads_loaded { "暂无会话" } else { "正在同步会话…" };
        root = root.child(
            col().w_full().grow(1.0).min_h(0.0).fill(p.cell_bg).items_center().justify_center().gap(10.0)
                .child(el().size(64.0, 64.0).radius(16.0).fill(p.hover).center()
                    .child(icon(&icons::TAB_CHAT, 30.0).color(p.text_muted)))
                .child(text(hint.to_string()).font(TextStyle::new(15.0, 500.0)).color(p.text_dim))
                .child(text("新消息到达后会自动出现在这里".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
        );
    } else {
        let mut list = col().w_full().key("thread-list");
        for t in &s.threads {
            list = list.child(thread_row(t, p));
        }
        root = root.child(
            list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() })
                .grow(1.0).min_h(0.0).w_full(),
        );
    }

    if s.chat_plus_open {
        root = root.child(
            el().absolute(0.0, 0.0).w(w).h(h).fill(mix(0, 0, 0, 0.0)).key("plus-scrim")
                .on_background_press(|st: &mut State, _tx: &mut rune::Tx| st.chat_plus_open = false),
        );
        root = root.child(plus_menu(p, w));
    }
    root
}

fn plus_menu(p: &Palette, w: f32) -> El {
    let items: [(&'static rune::Icon, &str, crate::Page); 4] = [
        (&icons::USERS, "发起群聊", crate::Page::GroupCreate),
        (&icons::USER_PLUS, "添加朋友", crate::Page::AddFriend),
        (&icons::SCAN, "扫一扫", crate::Page::Scan),
        (&icons::WALLET, "收付款", crate::Page::PayQr),
    ];
    let mut menu = col().absolute((w - 164.0).max(8.0), 56.0).w(156.0).radius(6.0).fill(p.menu_bg)
        .shadow(3.0, 10.0, mix(0, 0, 0, 0.25)).key("plus-menu");
    for (i, &(ic, label, page)) in items.iter().enumerate() {
        if i > 0 {
            menu = menu.child(el().h(0.5).w_full().fill(p.menu_divider));
        }
        menu = menu.child(
            row().w_full().h(48.0).px(18.0).center_y().gap(12.0).key(format!("plus-item-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| {
                    if st.chat_plus_open {
                        st.chat_plus_open = false;
                    }
                    st.open_page(page);
                })
                .child(icon(ic, 19.0).color(p.menu_text))
                .child(text(label.to_string()).font(TextStyle::new(15.0, 400.0)).color(p.menu_text)),
        );
    }
    menu
}

fn thread_row(t: &ThreadInfo, p: &Palette) -> El {
    let tid = t.id.clone();
    let bg = if t.pinned { p.pinned_bg } else { p.cell_bg };
    let top = row().w_full().items_center().gap(6.0)
        .child(text(t.name.clone()).font(TextStyle::new(16.5, 500.0)).color(p.text).max_lines(1).grow(1.0).min_w(0.0))
        .child(text(t.time.clone()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted).shrink());
    let mut bottom = row().w_full().items_center().gap(4.0)
        .child(text(t.preview.clone()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim).max_lines(1).grow(1.0).min_w(0.0));
    if t.muted {
        bottom = bottom.child(icon(&icons::MUTE, 12.0).color(p.text_muted));
    }
    if t.unread > 0 {
        bottom = bottom.child(unread_badge(t.unread, p));
    }
    let body = col().grow(1.0).min_w(0.0).gap(4.0).child(top).child(bottom);
    let row_el = row().w_full().h(68.0).px(12.0).fill(bg).items_center().gap(10.0)
        .hover_fill(p.hover).press_fill(p.cell_press)
        .key(format!("thread-{}", t.id))
        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.select_thread(tid.clone(), tx))
        .child(avatar(&t.id, &t.name, 48.0, 5.0))
        .child(body);
    col().w_full().fill(bg).child(row_el).child(hairline(p, 70.0)).key(format!("thread-wrap-{}", t.id))
}
