//! Conversation view: header, message stream with bubbles, composer and panels.

use std::f32::consts::FRAC_PI_4;

use rune::{Align, Color, El, ScrollSpec, TextStyle, col, el, icon, row, text, text_input, EnterKeyHint};

use crate::backend::{MessageInfo, MsgKind};
use crate::icons;
use crate::theme::Palette;
use crate::ui::common::{avatar, back_title_bar, icon_button};
use crate::{Page, Panel, State};

/// Display name for a conversation: thread title, else contact name, else the id.
pub fn chat_title(s: &State, id: &str) -> String {
    if let Some(t) = s.threads.iter().find(|t| t.id == id) {
        return t.name.clone();
    }
    if let Some(c) = s.contacts.iter().find(|c| c.id == id) {
        return c.name.clone();
    }
    id.to_string()
}

pub fn view(s: &State, p: &Palette, kb: f32, w: f32, thread_id: &str) -> El {
    let name = chat_title(s, thread_id);
    let max_text = (w * 0.70 - 20.0).max(80.0);
    let is_group = s
        .threads
        .iter()
        .find(|t| t.id == thread_id)
        .map(|t| t.kind == "group")
        .unwrap_or_else(|| thread_id.ends_with("@chatroom"));

    let mut root = col().w_full().h_full().fill(p.chat_bg);

    // ---- header ----
    root = root.child(
        row().w_full().h(52.0).px(4.0).center_y().fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(
                icon_button(&icons::BACK, 22.0, p.text, p).key("chat-back")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_thread()),
            )
            .child(
                el().grow(1.0).min_w(0.0).center()
                    .child(text(name.clone()).font(TextStyle::new(17.0, 600.0)).color(p.text).max_lines(1)),
            )
            .child(
                icon_button(&icons::MORE, 22.0, p.text, p).key("chat-more")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::ChatInfo)),
            ),
    );

    // ---- message stream ----
    let mut stream = col().w_full().px(10.0).py(10.0).gap(10.0).key(format!("msg-stream-{thread_id}"));
    if s.messages.is_empty() {
        stream = stream.child(
            col().w_full().py(40.0).items_center().gap(6.0)
                .child(text("暂无消息".to_string()).font(TextStyle::new(13.5, 500.0)).color(p.text_dim)),
        );
    } else {
        let mut prev_hm: Option<String> = None;
        for (i, m) in s.messages.iter().enumerate() {
            if i == 0 || time_gap(prev_hm.as_deref(), &m.time) {
                if !m.time.is_empty() {
                    stream = stream.child(
                        row().w_full().justify_center().py(2.0)
                            .child(text(m.time.clone()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                    );
                }
            }
            prev_hm = Some(m.time.clone());
            stream = stream.child(message_row(s, m, p, is_group, &name, max_text));
        }
    }
    root = root.child(
        stream.scroll(ScrollSpec { stick_bottom: true, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );

    // ---- composer ----
    let bottom = if kb > 0.0 { kb + 6.0 } else { 8.0 };
    let has_draft = !s.draft.text.trim().is_empty();
    let mut bar = row().w_full().px(8.0).pt(8.0).pb(bottom).fill(p.composer_bg).center_y().gap(6.0)
        .border_sides([0.5, 0.0, 0.0, 0.0], p.border)
        .child(
            icon_button(&icons::MIC, 24.0, p.text, p).key("composer-mic")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.show_toast("按住 说话（演示模式）", tx)),
        )
        .child(
            row().grow(1.0).min_w(0.0).h(38.0).radius(6.0).fill(p.input_bg).px(10.0).center_y().key("composer-box")
                .child(
                    text_input(&s.draft, TextStyle::new(16.0, 400.0)).key("composer-input").label("消息输入框")
                        .grow(1.0).min_w(0.0).h(38.0).align_y(Align::Center).color(p.text)
                        .enter_key_hint(EnterKeyHint::Send)
                        .on_edit(|st: &mut State| &mut st.draft)
                        .on_submit(|st: &mut State, tx: &mut rune::Tx| st.send_draft(tx)),
                ),
        );
    if has_draft {
        bar = bar.child(
            el().h(32.0).px(12.0).radius(5.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
                .key("composer-send")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.send_draft(tx))
                .child(text("发送".to_string()).font(TextStyle::new(14.5, 600.0)).color(Color::WHITE)),
        );
    } else {
        bar = bar
            .child(
                icon_button(&icons::SMILE, 24.0, p.text, p).key("composer-emoji")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.toggle_panel(Panel::Emoji)),
            )
            .child(
                icon_button(&icons::PLUS_CIRCLE, 24.0, p.text, p).key("composer-plus")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.toggle_panel(Panel::Plus)),
            );
    }
    root = root.child(bar);

    match s.panel {
        Panel::None => {}
        Panel::Plus => root = root.child(plus_panel(p)),
        Panel::Emoji => root = root.child(emoji_panel(p)),
    }
    root
}

fn plus_panel(p: &Palette) -> El {
    let items: [(&'static rune::Icon, &str); 8] = [
        (&icons::IMAGE, "相册"),
        (&icons::CAMERA, "拍摄"),
        (&icons::VIDEO, "视频通话"),
        (&icons::LOCATION, "位置"),
        (&icons::RED_PACKET, "红包"),
        (&icons::TRANSFER, "转账"),
        (&icons::MIC, "语音输入"),
        (&icons::STAR, "收藏"),
    ];
    let mut grid = col().w_full().h(228.0).fill(p.panel_bg).px(12.0).pt(20.0).gap(14.0).key("plus-panel");
    for chunk in items.chunks(4) {
        let mut r = row().w_full();
        for &(ic, label) in chunk {
            r = r.child(
                col().grow(1.0).items_center().gap(6.0).key(format!("plus-panel-{label}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("{label}（演示模式）"), tx))
                    .child(
                        el().size(58.0, 58.0).radius(14.0).fill(p.input_bg).center()
                            .child(icon(ic, 28.0).color(p.text)),
                    )
                    .child(text(label.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
            );
        }
        grid = grid.child(r);
    }
    grid
}

fn emoji_panel(p: &Palette) -> El {
    const EMOJIS: [&str; 40] = [
        "😀", "😄", "😁", "😂", "😊", "😍", "😘", "😎",
        "🤔", "😅", "🙃", "😉", "😋", "😴", "😡", "😭",
        "😱", "👍", "👌", "👏", "🙏", "❤️", "🎉", "🌹",
        "🍺", "🔥", "💯", "🤝", "😮", "😢", "🥰", "😜",
        "🤗", "😏", "😌", "🤤", "😷", "🤔", "💪", "✨",
    ];
    let mut grid = col().w_full().h(240.0).fill(p.panel_bg).px(6.0).pt(8.0).gap(0.0).key("emoji-panel");
    for chunk in EMOJIS.chunks(8) {
        let mut r = row().w_full().h(44.0);
        for &emoji in chunk {
            r = r.child(
                el().grow(1.0).h(44.0).radius(6.0).center().hover_fill(p.hover).press_fill(p.active)
                    .key(format!("emoji-{emoji}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| st.insert_draft(emoji, tx))
                    .child(text(emoji.to_string()).font(TextStyle::new(25.0, 400.0))),
            );
        }
        grid = grid.child(r);
    }
    grid
}

/// True when two "HH:MM" stamps are far enough apart (or wrapped past midnight) to show a time label.
fn time_gap(prev: Option<&str>, cur: &str) -> bool {
    let (Some(a), Some(b)) = (prev.and_then(parse_hm), parse_hm(cur)) else { return false };
    let mut d = b - a;
    if d < 0 {
        d += 24 * 60;
    }
    d >= 5
}

fn parse_hm(s: &str) -> Option<i32> {
    let (h, m) = s.split_once(':')?;
    Some(h.parse::<i32>().ok()? * 60 + m.parse::<i32>().ok()?)
}

fn message_row(s: &State, m: &MessageInfo, p: &Palette, is_group: bool, thread_name: &str, max_text: f32) -> El {
    if m.kind == MsgKind::System {
        return row().w_full().justify_center().py(2.0)
            .child(
                el().px(6.0).py(3.0).radius(4.0).fill(p.system_bg)
                    .child(
                        text(m.body.clone()).font(TextStyle::new(11.5, 400.0)).color(p.system_text)
                            .wrap().max_w_frac(1.0),
                    )
                    .max_w_frac(0.86),
            );
    }
    if m.outgoing {
        let meta = if m.failed {
            Some(("发送失败", p.danger))
        } else if m.pending {
            Some(("发送中…", p.text_dim))
        } else {
            None
        };
        let mut bubble = col().items_end().gap(3.0)
            .child(bubble_with_tail(&m.body, p.bubble_out, p.bubble_out_text, true, max_text));
        if let Some((label, color)) = meta {
            bubble = bubble.child(text(label.to_string()).font(TextStyle::new(10.5, 500.0)).color(color));
        }
        return row().w_full().justify_end().child(bubble);
    }
    let sender_id = m.sender.clone().unwrap_or_else(|| "peer".to_string());
    let sender_display = s
        .contacts
        .iter()
        .find(|c| c.id == sender_id)
        .map(|c| c.name.clone());
    let mut body = col().items_start().gap(3.0);
    if is_group {
        if let Some(name) = m.sender_name.clone().or(sender_display.clone()).or_else(|| m.sender.clone()) {
            body = body.child(text(name).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1));
        }
    }
    body = body.child(bubble_with_tail(&m.body, p.bubble_in, p.bubble_in_text, false, max_text));
    let avatar_name = sender_display
        .or_else(|| if !is_group || sender_id == thread_id_of(s, m) { Some(thread_name.to_string()) } else { None })
        .unwrap_or_else(|| sender_id.clone());
    row().w_full().items_start().gap(9.0)
        .child(avatar(&sender_id, &avatar_name, 40.0, 4.0))
        .child(body)
}

fn thread_id_of(_s: &State, m: &MessageInfo) -> String {
    m.thread.clone()
}

/// Speech bubble with a small rotated-square tail on its left (incoming) or right (outgoing).
fn bubble_with_tail(body: &str, bg: Color, fg: Color, outgoing: bool, max_text: f32) -> El {
    let tail = el().size(7.0, 7.0).mt(12.5).fill(bg).rotate(FRAC_PI_4);
    let bubble = el().px(10.0).py(8.0).radius(5.0).fill(bg)
        .child(
            text(body.to_string()).font(TextStyle::new(16.0, 400.0).lh(22.0)).color(fg).wrap()
                .max_w(max_text),
        );
    if outgoing {
        row().items_start().child(bubble).child(tail.ml(-5.0))
    } else {
        row().items_start().child(tail.mr(-5.0)).child(bubble)
    }
}

/// Pushed page: chat info (top-right `···`).
pub fn info_page(s: &State, p: &Palette, thread_id: &str) -> El {
    let name = chat_title(s, thread_id);
    let is_group = s
        .threads
        .iter()
        .find(|t| t.id == thread_id)
        .map(|t| t.kind == "group")
        .unwrap_or_else(|| thread_id.ends_with("@chatroom"));
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("聊天信息", p, |st| st.close_page()));
    root = root.child(
        col().w_full().fill(p.cell_bg).py(20.0).gap(8.0).items_center()
            .child(avatar(thread_id, &name, 60.0, 5.0))
            .child(text(name).font(TextStyle::new(18.0, 600.0)).color(p.text))
            .child(
                text(if is_group { "群聊".to_string() } else { "单聊".to_string() })
                    .font(TextStyle::new(12.5, 400.0)).color(p.text_dim),
            ),
    );
    root = root.child(el().h(8.0));
    const ROWS: [&str; 5] = ["查找聊天记录", "消息免打扰", "置顶聊天", "设置备注和标签", "清空聊天记录"];
    let mut card = col().w_full().fill(p.cell_bg).key("chat-info-rows");
    for (i, &label) in ROWS.iter().enumerate() {
        if i > 0 {
            card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
        }
        card = card.child(
            row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("chat-info-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("{label}（演示模式）"), tx))
                .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
                .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
        );
    }
    root = root.child(card);
    root = root.child(
        col().w_full().pt(28.0).px(24.0).items_center()
            .child(
                text(if s.demo { "演示模式：聊天信息页为示例界面".to_string() } else { String::new() })
                    .font(TextStyle::new(12.0, 400.0)).color(p.text_muted),
            ),
    );
    root
}
