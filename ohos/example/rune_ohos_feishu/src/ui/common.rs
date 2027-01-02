//! Shared widgets: avatars, hairline dividers, badges, search bar, icon buttons.

use rune::{Color, El, Icon, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, avatar_colors, initial, mix};

/// Rounded gradient avatar with the contact's first glyph.
pub fn avatar(id: &str, name: &str, size: f32, radius: f32) -> El {
    let (c1, c2) = avatar_colors(id);
    el().size(size, size).radius(radius).clip_rounded(radius).center()
        .linear_gradient(1.0, [(0.0, c1), (1.0, c2)])
        .child(
            text(initial(name)).font(TextStyle::new((size * 0.42).max(10.0), 600.0))
                .color(mix(255, 255, 255, 0.96)),
        )
}

/// 36x36 icon-only tap target.
pub fn icon_button(ic: &'static Icon, icon_size: f32, tint: Color, p: &Palette) -> El {
    el().size(36.0, 36.0).radius(6.0).center().hover_fill(p.hover).press_fill(p.active)
        .child(icon(ic, icon_size).color(tint))
}

/// Full-width hairline divider starting `left` points in.
pub fn hairline(p: &Palette, left: f32) -> El {
    row().w_full().child(el().h(0.5).ml(left).grow(1.0).fill(p.border))
}

/// Red unread bubble (caps at 99+).
pub fn unread_badge(n: u32, p: &Palette) -> El {
    let label = if n > 99 { "99+".to_string() } else { n.to_string() };
    el().h(18.0).min_w(18.0).px(5.0).radius(9.0).fill(p.badge).center()
        .child(text(label).font(TextStyle::new(11.0, 600.0)).color(Color::WHITE))
}

/// Small red dot for new-content markers.
pub fn red_dot(p: &Palette) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(p.danger)
}

/// Feishu search field row (non-interactive placeholder).
pub fn search_bar(p: &Palette, placeholder: &str) -> El {
    row().w_full().px(8.0).py(8.0).fill(p.bar_bg)
        .child(
            row().w_full().h(34.0).radius(6.0).fill(p.input_bg).items_center().gap(6.0).px(8.0)
                .child(icon(&icons::SEARCH, 15.0).color(p.text_muted))
                .child(text(placeholder.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_muted)),
        )
}

/// Top bar with a back chevron on the left and a centered title.
pub fn back_title_bar(title: &str, p: &Palette, on_back: impl Fn(&mut crate::State) + 'static) -> El {
    row().w_full().h(52.0).px(4.0).fill(p.bar_bg).center_y()
        .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
        .child(
            icon_button(&icons::BACK, 22.0, p.text, p).key("page-back")
                .on_press(move |st: &mut crate::State, _tx: &mut rune::Tx| on_back(st)),
        )
        .child(el().grow(1.0).min_w(0.0).center().child(text(title.to_string()).font(TextStyle::new(17.0, 600.0)).color(p.text)))
        .child(el().size(36.0, 36.0))
}

/// Coloured rounded-square icon tile used by contacts / discover / me rows.
pub fn tile(ic: &'static Icon, size: f32, bg: Color, radius: f32) -> El {
    el().size(size, size).radius(radius).fill(bg).center()
        .child(icon(ic, size * 0.62).color(Color::WHITE))
}

/// White settings-style row: label on the left, optional value, chevron on the right.
pub fn chevron_row(label: &str, value: Option<String>, p: &Palette, key: impl Into<String>) -> El {
    let mut r = row().w_full().h(54.0).px(16.0).fill(p.cell_bg).center_y().key(key.into()).hover_fill(p.hover).press_fill(p.cell_press);
    r = r.child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0).min_w(0.0));
    if let Some(v) = value {
        r = r.child(text(v).font(TextStyle::new(14.5, 400.0)).color(p.text_dim));
    }
    r.child(el().ml(4.0).center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)))
}

/// Rounded "on" switch.
pub fn switch(on: bool, p: &Palette) -> El {
    el().w(44.0).h(26.0).radius(13.0).fill(if on { p.accent } else { p.switch_off })
        .child(el().size(22.0, 22.0).radius(11.0).fill(Color::WHITE).absolute(if on { 19.0 } else { 2.0 }, 2.0))
}

/// Full-screen pushed page: back-title bar on top, scrolling content below.
pub fn page_shell(title: &str, p: &Palette, content: El, key: &str) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar(title, p, |st| st.close_page()));
    root = root.child(content.scroll(rune::ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full().key(key.to_string()));
    root
}

/// Resolves a mock-data icon name to one of the bundled stroke icons.
pub fn icon_by_name(name: &str) -> &'static Icon {
    match name {
        "doc" => &icons::DOC,
        "calendar" => &icons::CALENDAR,
        "task" => &icons::TASK,
        "meeting" => &icons::MEETING,
        "mail" => &icons::MAIL,
        "book" => &icons::BOOK,
        "approval" => &icons::APPROVAL,
        "attendance" => &icons::ATTENDANCE,
        "expense" => &icons::EXPENSE,
        "target" => &icons::TARGET,
        "chart" => &icons::CHART,
        "users" => &icons::USERS,
        "table" => &icons::TABLE,
        "robot" => &icons::ROBOT,
        "survey" => &icons::SURVEY,
        "file" => &icons::FILE,
        "check" => &icons::CHECK,
        "wallet" => &icons::WALLET,
        "card" => &icons::CARD,
        "location" => &icons::LOCATION,
        "shield" => &icons::SHIELD,
        "play" => &icons::PLAY,
        "star" => &icons::STAR,
        "chat" => &icons::CHAT,
        "image" => &icons::IMAGE,
        "link" => &icons::EYE,
        "settings" => &icons::SETTINGS,
        "bot" => &icons::ROBOT,
        "phone" => &icons::CALL,
        "bell" => &icons::BELL,
        _ => &icons::CHAT,
    }
}

/// A full-width tappable row with icon tile, title, optional subtitle and a trailing chevron.
pub fn entry_row(ic: &'static Icon, color: &str, title: String, sub: Option<String>, p: &Palette, key: String) -> El {
    let mut r = row().w_full().h(56.0).px(16.0).center_y().gap(12.0).hover_fill(p.hover).press_fill(p.cell_press).key(key)
        .child(tile(ic, 28.0, crate::theme::hx(color), 6.0))
        .child(text(title).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0).min_w(0.0).max_lines(1));
    if let Some(s) = sub {
        r = r.child(text(s).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1));
    }
    r.child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)))
}
