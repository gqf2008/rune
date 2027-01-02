//! Message list tab: header actions, search, filter chips and the conversation list.

use rune::{Color, El, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::theme::{Palette, mix};
use crate::ui::common::{avatar, hairline, icon_button, red_dot, unread_badge};
use crate::{ChatFilter, Page, Tab};

pub fn view(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let total_unread: u32 = s.chats.iter().map(|c| c.unread).sum();
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg).key("chats-tab");

    // ---- header ----
    let mut title_row = row().w_full().h(56.0).px(16.0).center_y().gap(8.0).fill(p.bar_bg)
        .child(text("消息".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text));
    if s.demo {
        title_row = title_row.child(
            el().px(6.0).py(2.0).radius(4.0).fill(mix(51, 112, 255, 0.12))
                .child(text("演示".to_string()).font(TextStyle::new(10.5, 600.0)).color(p.accent)),
        );
    }
    if total_unread > 0 {
        title_row = title_row.child(
            text(format!("{total_unread} 条未读")).font(TextStyle::new(12.0, 500.0)).color(p.text_dim).mt(4.0),
        );
    }
    title_row = title_row
        .child(el().grow(1.0))
        .child(
            icon_button(&icons::SCAN, 21.0, p.text, p).key("chats-scan")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Scan)),
        )
        .child(
            icon_button(&icons::PLUS, 23.0, p.text, p).key("chats-plus")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    st.chat_plus_open = !st.chat_plus_open;
                    tx.wake_after(std::time::Duration::from_millis(30));
                }),
        );
    root = root.child(title_row);

    // ---- search bar ----
    root = root.child(
        row().w_full().px(16.0).pb(8.0).fill(p.bar_bg)
            .child(
                row().w_full().h(36.0).radius(18.0).fill(p.input_bg).center_y().gap(6.0).px(12.0)
                    .hover_fill(p.active).press_fill(p.active).key("chats-search")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Search))
                    .child(icon(&icons::SEARCH, 15.0).color(p.text_muted))
                    .child(text("搜索".to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_muted)),
            ),
    );

    // ---- filter chips ----
    let filters = [
        (ChatFilter::All, "全部"),
        (ChatFilter::Unread, "未读"),
        (ChatFilter::P2p, "单聊"),
        (ChatFilter::Group, "群组"),
    ];
    let mut chips = row().w_full().px(16.0).pb(8.0).gap(8.0).fill(p.bar_bg)
        .border_sides([0.0, 0.0, 0.5, 0.0], p.border);
    for (f, label) in filters {
        let active = s.mock.filter == f;
        chips = chips.child(
            el().h(30.0).px(14.0).radius(15.0)
                .fill(if active { p.accent } else { p.input_bg })
                .center().key(format!("chats-filter-{}", label))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.mock.filter = f;
                    tx.wake_after(std::time::Duration::from_millis(30));
                })
                .child(
                    text(label.to_string()).font(TextStyle::new(13.0, if active { 600.0 } else { 400.0 }))
                        .color(if active { Color::WHITE } else { p.text_dim }),
                ),
        );
    }
    root = root.child(chips);

    // ---- list ----
    let mut chats: Vec<&crate::model::Chat> = s
        .chats
        .iter()
        .filter(|c| match s.mock.filter {
            ChatFilter::All => true,
            ChatFilter::Unread => c.unread > 0,
            ChatFilter::P2p => !c.is_group(),
            ChatFilter::Group => c.is_group(),
        })
        .collect();
    chats.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.time_ms.cmp(&a.time_ms)));

    let mut list = col().w_full().grow(1.0).min_h(0.0).fill(p.cell_bg).key("chats-list");
    if code_is_empty(s, &chats) {
        let hint = if s.chats_loaded { "暂无会话" } else { "正在加载会话…" };
        list = list.child(
            col().w_full().py(70.0).items_center().gap(8.0)
                .child(icon(&icons::CHAT, 34.0).color(p.text_muted))
                .child(text(hint.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim)),
        );
    } else {
        for c in chats {
            list = list.child(chat_row(c, p)).child(hairline(p, 72.0));
        }
    }
    root = root.child(list.scroll(rune::ScrollSpec::default()));

    if s.chat_plus_open {
        root = root.child(plus_menu(p, w, h));
    }
    root
}

fn code_is_empty(s: &State, chats: &[&crate::model::Chat]) -> bool {
    chats.is_empty() && !(!s.chats_loaded && s.demo)
}

fn chat_row(c: &crate::model::Chat, p: &Palette) -> El {
    let id = c.id.clone();
    let name = c.name.clone();
    let preview = if c.preview.is_empty() { c.description.clone() } else { c.preview.clone() };
    let mut top = row().items_center().gap(6.0)
        .child(text(c.name.clone()).font(TextStyle::new(16.0, 500.0)).color(p.text).max_lines(1).grow(1.0).min_w(0.0));
    if c.bot {
        top = top.child(
            el().px(5.0).py(1.5).radius(3.0).fill(mix(51, 112, 255, 0.12))
                .child(text("机器人".to_string()).font(TextStyle::new(9.5, 600.0)).color(p.accent)),
        );
    }
    top = top.child(text(c.time.clone()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted));

    let mut bottom = row().items_center().gap(6.0)
        .child(
            text(preview).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).max_lines(1).grow(1.0).min_w(0.0),
        );
    if c.muted {
        bottom = bottom.child(icon(&icons::MUTE, 13.0).color(p.text_muted));
    }
    if c.unread > 0 {
        bottom = bottom.child(unread_badge(c.unread, p));
    } else if c.bot && c.id.ends_with("helper") {
        bottom = bottom.child(red_dot(p));
    }
    if c.pinned && c.unread == 0 {
        bottom = bottom.child(icon(&icons::PIN, 12.0).color(p.text_muted));
    }

    row().w_full().h(70.0).px(14.0).center_y().gap(12.0)
        .fill(if c.pinned { p.pinned_bg } else { p.cell_bg })
        .hover_fill(p.hover).press_fill(p.cell_press)
        .key(format!("chat-row-{id}"))
        .on_press(move |st: &mut State, tx: &mut rune::Tx| {
            st.chat_plus_open = false;
            st.select_chat(id.clone(), tx);
        })
        .child(if c.bot {
            el().size(46.0, 46.0).radius(11.0).fill(p.accent).center()
                .child(icon(&icons::ROBOT, 26.0).color(Color::WHITE))
        } else {
            avatar(&c.id, &name, 46.0, 11.0)
        })
        .child(
            col().grow(1.0).min_w(0.0).gap(5.0).child(top).child(bottom),
        )
}

fn plus_menu(p: &Palette, w: f32, h: f32) -> El {
    let menu_w = 184.0;
    let item = |ic: &'static rune::Icon, label: &str, key: &str| -> El {
        row().w_full().h(44.0).px(14.0).center_y().gap(10.0)
            .hover_fill(p.hover).press_fill(p.active).key(key.to_string())
            .child(icon(ic, 18.0).color(p.text_dim))
            .child(text(label.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.menu_text))
    };
    let panel = col().w(menu_w).radius(10.0).fill(p.menu_bg).border(0.5, p.border)
        .shadow(10.0, 22.0, mix(0, 0, 0, 0.18)).py(4.0).key("chats-plus-menu")
        .child(
            item(&icons::USERS, "发起群聊", "menu-group")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    st.chat_plus_open = false;
                    if st.demo {
                        st.show_toast("发起群聊 · 请在演示通讯录中勾选成员", tx);
                        st.set_tab(Tab::Contacts, tx);
                    } else {
                        st.show_toast("请在飞书客户端或工作台创建群聊", tx);
                    }
                }),
        )
        .child(
            item(&icons::USER_PLUS, "添加联系人", "menu-add")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    st.chat_plus_open = false;
                    st.set_tab(Tab::Contacts, tx);
                }),
        )
        .child(
            item(&icons::SCAN, "扫一扫", "menu-scan")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| {
                    st.chat_plus_open = false;
                    st.open_page(Page::Scan);
                }),
        )
        .child(
            item(&icons::CALENDAR, "我的日程", "menu-calendar")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| {
                    st.chat_plus_open = false;
                    st.tab = Tab::Workspace;
                    st.open_app("calendar");
                }),
        );
    // Transparent full-screen scrim catches taps outside the popup.
    el().absolute(0.0, 0.0).w(w).h(h).key("chats-plus-scrim")
        .on_background_press(|st: &mut State, tx: &mut rune::Tx| {
            st.chat_plus_open = false;
            tx.wake_after(std::time::Duration::from_millis(30));
        })
        .child(
            col().absolute(w - menu_w - 10.0, 52.0).w(menu_w).child(
                el().w_full().h(0.0),
            ).child(panel),
        )
}
