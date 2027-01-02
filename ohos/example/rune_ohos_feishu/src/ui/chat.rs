//! Conversation view: header, message stream with Feishu-style bubbles, composer and panels.

use rune::{Align, Color, El, ScrollSpec, SurfaceFit, TextStyle, col, el, icon, row, text, text_input, EnterKeyHint};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::model::{Chat, Message, MsgKind};
use crate::theme::{Palette, avatar_colors, mix};
use crate::ui::common::{avatar, back_title_bar, icon_button, hairline, switch};
use crate::{Page, Panel};

pub fn chat_title(s: &State, id: &str) -> String {
    if let Some(c) = s.chats.iter().find(|c| c.id == id) {
        return c.name.clone();
    }
    if let Some(c) = s.contacts.iter().find(|c| c.id == id) {
        return c.name.clone();
    }
    id.to_string()
}

pub fn view(s: &State, p: &Palette, kb: f32, w: f32, thread_id: &str) -> El {
    let name = chat_title(s, thread_id);
    let chat = s.chats.iter().find(|c| c.id == thread_id);
    let is_group = chat.map(Chat::is_group).unwrap_or(false);
    let max_text = (w * 0.68 - 20.0).max(80.0);

    let mut root = col().w_full().h_full().fill(p.chat_bg).key("chat-view");

    // ---- header ----
    let mut title = name.clone();
    if let Some(c) = chat {
        if c.is_group() && c.members > 0 {
            title = format!("{name} ({})", c.members);
        }
    }
    root = root.child(
        row().w_full().h(52.0).px(4.0).center_y().fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(
                icon_button(&icons::BACK, 22.0, p.text, p).key("chat-back")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_thread()),
            )
            .child(
                el().grow(1.0).min_w(0.0).center()
                    .child(text(title).font(TextStyle::new(17.0, 600.0)).color(p.text).max_lines(1)),
            )
            .child(
                icon_button(&icons::MORE, 22.0, p.text, p).key("chat-more")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::ChatInfo)),
            ),
    );

    // ---- message stream ----
    let mut stream = col().w_full().px(12.0).py(10.0).gap(10.0).key(format!("msg-stream-{thread_id}"));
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
                            .child(text(m.time.clone()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted)),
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
            icon_button(&icons::MIC, 24.0, if s.voice_recording() { p.danger } else { p.text }, p).key("composer-mic")
                .on_drag(|st: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| st.mic_drag(d, tx)),
        )
        .child(if s.voice_recording() {
            let secs = s.voice_elapsed() as u32;
            let meter = s.voice_level().clamp(0.0, 1.0);
            row().grow(1.0).min_w(0.0).h(38.0).radius(8.0).fill(p.input_bg).px(10.0).center_y().gap(8.0).key("composer-box")
                .child(el().size(9.0, 9.0).radius(4.5).fill(p.danger))
                .child(text(format!(
                    "录音中 {secs}″ · {}",
                    if s.voice_auto_stop.is_some() { "点语音输入或麦克风发送" } else { "松开发送，上滑取消" }
                )).font(TextStyle::new(13.0, 500.0)).color(p.text))
                .child(el().grow(1.0))
                .child(
                    el().w(46.0).h(6.0).radius(3.0).fill(mix(0, 0, 0, 0.08))
                        .child(el().w((46.0 * meter.max(0.06)).min(46.0)).h(6.0).radius(3.0).fill(p.accent)),
                )
        } else {
            row().grow(1.0).min_w(0.0).h(38.0).radius(8.0).fill(p.input_bg).px(10.0).center_y().key("composer-box")
                .child(
                    text_input(&s.draft, TextStyle::new(16.0, 400.0)).key("composer-input").label("消息输入框")
                        .grow(1.0).min_w(0.0).h(38.0).align_y(Align::Center).color(p.text)
                        .enter_key_hint(EnterKeyHint::Send)
                        .on_edit(|st: &mut State| &mut st.draft)
                        .on_submit(|st: &mut State, tx: &mut rune::Tx| st.send_draft(tx)),
                )
        });
    if has_draft {
        bar = bar.child(
            el().h(32.0).px(12.0).radius(6.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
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

pub fn info_page(s: &State, p: &Palette, thread_id: &str) -> El {
    let name = chat_title(s, thread_id);
    let chat = s.chats.iter().find(|c| c.id == thread_id);
    let is_group = chat.map(Chat::is_group).unwrap_or(false);
    let members: Vec<(String, String)> = if is_group {
        s.contacts.iter().filter(|c| !c.department.contains("机器人")).take(8)
            .map(|c| (c.id.clone(), c.name.clone())).collect()
    } else {
        vec![(thread_id.to_string(), name.clone())]
    };
    let mut content = col().w_full().fill(p.list_bg).pb(24.0);
    // member grid
    let mut grid = col().w_full().px(14.0).py(16.0).fill(p.cell_bg).gap(10.0);
    if is_group {
        grid = grid.child(text(format!("群成员（{}）", chat.map(|c| c.members).unwrap_or(0))).font(TextStyle::new(12.5, 500.0)).color(p.text_dim));
    }
    let mut rows = col().w_full().gap(12.0);
    for chunk in members.chunks(4) {
        let mut r = row().w_full().gap(0.0);
        for (id, n) in chunk {
            let id2 = id.clone();
            r = r.child(
                col().w(25.0).grow(1.0).items_center().gap(5.0).key(format!("info-member-{id}"))
                    .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_contact(id2.clone()))
                    .child(avatar(id, n, 42.0, 10.0))
                    .child(text(n.clone()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1)),
            );
        }
        for _ in chunk.len()..4 {
            r = r.child(el().w(25.0).grow(1.0));
        }
        rows = rows.child(r);
    }
    grid = grid.child(rows);
    content = content.child(grid).child(el().h(8.0).w_full().fill(p.list_bg));

    let cid_toggle = thread_id.to_string();
    let pinned = chat.map(|c| c.pinned).unwrap_or(false);
    let muted = chat.map(|c| c.muted).unwrap_or(false);
    let mut section = col().w_full().fill(p.cell_bg);
    section = section.child(
        switch_row("置顶会话", switch(pinned, p), p, "info-pin", move |st: &mut State, tx: &mut rune::Tx| {
            st.toggle_pin(&cid_toggle, tx);
        }),
    );
    let cid_toggle = thread_id.to_string();
    section = section.child(hairline(p, 16.0)).child(
        switch_row("消息免打扰", switch(muted, p), p, "info-mute", move |st: &mut State, tx: &mut rune::Tx| {
            st.toggle_mute(&cid_toggle, tx);
        }),
    );
    section = section.child(hairline(p, 16.0)).child(
        row().w_full().h(54.0).px(16.0).center_y().gap(10.0).hover_fill(p.hover).press_fill(p.cell_press).key("info-search")
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Search))
            .child(icon(&icons::SEARCH, 18.0).color(p.text_dim))
            .child(text("查找聊天记录".to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
            .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
    );
    section = section.child(hairline(p, 16.0)).child(
        row().w_full().h(54.0).px(16.0).center_y().gap(10.0).hover_fill(p.hover).press_fill(p.cell_press).key("info-clear")
            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                st.messages.clear();
                st.show_toast("已清空聊天记录", tx);
            })
            .child(icon(&icons::CHECK, 18.0).color(p.text_dim))
            .child(text("清空聊天记录".to_string()).font(TextStyle::new(16.0, 400.0)).color(p.danger).grow(1.0)),
    );
    content = content.child(section);

    if let Some(desc) = chat.map(|c| c.description.clone()).filter(|d| !d.is_empty()) {
        content = content.child(el().h(8.0).w_full().fill(p.list_bg)).child(
            col().w_full().px(16.0).py(12.0).fill(p.cell_bg).gap(4.0)
                .child(text("会话描述".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.text_dim))
                .child(text(desc).font(TextStyle::new(14.5, 400.0)).color(p.text).wrap().max_w_frac(1.0)),
        );
    }

    let mut root = col().w_full().h_full().fill(p.list_bg).key("chat-info");
    root = root.child(back_title_bar("会话信息", p, |st| st.close_page()));
    root = root.child(content.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full());
    root
}

fn switch_row(label: &str, sw: El, p: &Palette, key: &str, on_toggle: impl Fn(&mut State, &mut rune::Tx) + 'static) -> El {
    row().w_full().h(54.0).px(16.0).center_y().key(key.to_string())
        .on_press(move |st: &mut State, tx: &mut rune::Tx| on_toggle(st, tx))
        .child(text(label.to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
        .child(sw)
}

fn plus_panel(p: &Palette) -> El {
    let items: [(&'static rune::Icon, &str); 8] = [
        (&icons::IMAGE, "相册"),
        (&icons::CAMERA, "拍摄"),
        (&icons::VIDEO, "录像"),
        (&icons::CALL, "语音通话"),
        (&icons::VIDEO, "视频通话"),
        (&icons::MIC, "语音输入"),
        (&icons::FILE, "文件"),
        (&icons::CALENDAR, "日程"),
    ];
    let mut grid = col().w_full().h(228.0).fill(p.panel_bg).px(12.0).pt(18.0).gap(12.0).key("plus-panel")
        .border_sides([0.5, 0.0, 0.0, 0.0], p.border);
    for chunk in items.chunks(4) {
        let mut r = row().w_full();
        for &(ic, label) in chunk {
            r = r.child(
                col().grow(1.0).items_center().gap(6.0).key(format!("plus-panel-{label}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| match label {
                        "相册" => st.pick_album_photo(tx),
                        "拍摄" => st.capture_photo(tx),
                        "录像" => st.capture_video(tx),
                        "语音通话" => st.start_voice_call(tx),
                        "视频通话" => st.start_call(tx),
                        "语音输入" => st.toggle_voice_input(tx),
                        "文件" => st.send_mock(MsgKind::File, "需求评审纪要.pdf", tx),
                        "日程" => st.send_mock(MsgKind::Card, "产品评审会 · 今天 15:00 · 3F 会议室", tx),
                        _ => {}
                    })
                    .child(
                        el().size(56.0, 56.0).radius(14.0).fill(p.input_bg).center()
                            .child(icon(ic, 26.0).color(p.text)),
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
        "😀", "😄", "😁", "😂", "😊", "😍", "😘", "😎", "🤔", "😅",
        "🙃", "😉", "😋", "😴", "😡", "😭", "😱", "👍", "👌", "👏",
        "🙏", "❤️", "🎉", "🌹", "🍺", "🔥", "💯", "🤝", "😮", "😢",
        "🥰", "😜", "🤗", "😏", "😌", "🤤", "😷", "💪", "✨", "👋",
    ];
    let mut grid = col().w_full().h(240.0).fill(p.panel_bg).px(6.0).pt(8.0).gap(0.0).key("emoji-panel")
        .border_sides([0.5, 0.0, 0.0, 0.0], p.border);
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

fn time_gap(prev: Option<&str>, cur: &str) -> bool {
    let (Some(a), Some(b)) = (prev.and_then(parse_hm), parse_hm(cur)) else {
        return prev != Some(cur) && !cur.is_empty();
    };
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

fn message_row(s: &State, m: &Message, p: &Palette, is_group: bool, thread_name: &str, max_text: f32) -> El {
    if m.kind == MsgKind::System {
        return row().w_full().justify_center().py(2.0)
            .child(
                el().px(8.0).py(3.0).radius(4.0).fill(p.system_bg)
                    .child(text(m.body.clone()).font(TextStyle::new(11.5, 400.0)).color(p.system_text).wrap().max_w_frac(1.0))
                    .max_w_frac(0.86),
            );
    }
    if m.outgoing {
        let meta = if m.failed {
            Some(("发送失败", p.danger))
        } else if m.pending {
            Some(("发送中…", p.text_muted))
        } else {
            None
        };
        let mut bubble = col().items_end().gap(3.0).child(message_content(s, m, p, max_text, true));
        if let Some((label, color)) = meta {
            bubble = bubble.child(text(label.to_string()).font(TextStyle::new(10.5, 500.0)).color(color));
        }
        return row().w_full().justify_end().child(bubble);
    }
    let sender_id = if m.sender_id.is_empty() { "peer".to_string() } else { m.sender_id.clone() };
    let sender_display = s.contacts.iter().find(|c| c.id == sender_id).map(|c| c.name.clone());
    let mut body = col().items_start().gap(3.0);
    if is_group {
        if let Some(name) = m.sender_name.clone().or(sender_display.clone()).or_else(|| (!sender_id.is_empty()).then(|| sender_id.clone())) {
            body = body.child(text(name).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1));
        }
    }
    body = body.child(message_content(s, m, p, max_text, false));
    let avatar_name = sender_display
        .or_else(|| if !is_group { Some(thread_name.to_string()) } else { None })
        .unwrap_or_else(|| sender_id.clone());
    row().w_full().items_start().gap(9.0)
        .child(avatar(&sender_id, &avatar_name, 38.0, 9.0))
        .child(body)
}

fn with_tail(content: El, bg: Color, outgoing: bool, tail_mt: f32) -> El {
    // Feishu bubbles are rounded rectangles without tails; keep the small radius on all corners.
    let _ = (bg, outgoing, tail_mt);
    content
}

fn bubble_text(body: &str, bg: Color, fg: Color, max_text: f32, outgoing: bool) -> El {
    let bubble = el().px(11.0).py(8.0).radius(8.0).fill(bg)
        .child(
            text(body.to_string()).font(TextStyle::new(15.5, 400.0).lh(21.0)).color(fg).wrap().max_w(max_text),
        );
    with_tail(bubble, bg, outgoing, 12.5)
}

fn seed_hash(s: &str) -> u32 {
    let mut h: u32 = 7;
    for b in s.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as u32);
    }
    h
}

fn durations(m: &Message) -> u32 {
    if let Some(ms) = m.duration_ms {
        if ms > 0 {
            return (ms / 1000).max(1);
        }
    }
    if let Some(v) = m.body.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok() {
        if v > 0 {
            return v;
        }
    }
    5
}

fn sticker_emoji(m: &Message) -> &'static str {
    const SET: [&str; 14] = ["😀", "😂", "🥰", "😎", "😭", "👍", "👏", "🙏", "❤️", "🎉", "🤔", "😡", "😴", "🤝"];
    let body = m.body.trim();
    if !body.is_empty() && body.chars().count() <= 4 && body.chars().next().is_some_and(|c| (c as u32) > 0x2000) {
        return SET[(seed_hash(&m.id) as usize) % SET.len()];
    }
    SET[(seed_hash(&m.id) as usize) % SET.len()]
}

fn photo_card(seed: &str, w: f32, h: f32, radius: f32, video: bool, dur: Option<u32>) -> El {
    let (c1, c2) = avatar_colors(seed);
    let mut card = el().w(w).h(h).radius(radius).clip_rounded(radius).linear_gradient(0.85, [(0.0, c1), (1.0, c2)]).center();
    if video {
        card = card.child(
            el().size(44.0, 44.0).radius(22.0).fill(mix(0, 0, 0, 0.35)).center()
                .child(icon(&icons::PLAY, 20.0).color(Color::WHITE)),
        );
    } else {
        card = card.child(icon(&icons::IMAGE, 32.0).color(mix(255, 255, 255, 0.85)));
    }
    if let Some(d) = dur {
        card = card.child(
            el().absolute((w - 50.0).max(4.0), (h - 24.0).max(4.0)).px(5.0).py(1.5).radius(4.0).fill(mix(0, 0, 0, 0.55))
                .child(text(format!("{:02}:{:02}", d / 60, d % 60)).font(TextStyle::new(10.5, 500.0)).color(Color::WHITE)),
        );
    }
    card
}

fn message_content(s: &State, m: &Message, p: &Palette, max_text: f32, outgoing: bool) -> El {
    let fg = if outgoing { p.bubble_out_text } else { p.bubble_in_text };
    let bg = if outgoing { p.bubble_out } else { p.bubble_in };
    let id = m.id.clone();
    match m.kind {
        MsgKind::Image => {
            let id2 = id.clone();
            let card = if let Some(img) = s.images.get(&id) {
                el().w(182.0).h(132.0).radius(8.0).clip_rounded(8.0).key(format!("msg-image-pixels-{id}"))
                    .child(el().w_full().h_full().pixels_fit(img.pixels(), SurfaceFit::Fill))
            } else {
                photo_card(&id, 182.0, 132.0, 8.0, false, None)
            };
            el().key(format!("msg-image-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.view_image(&id2);
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(card)
        }
        MsgKind::Video => {
            let id2 = id.clone();
            let dur = if let Some(clip) = s.videos.get(&id) {
                ((clip.duration_ms + 500) / 1000).max(1)
            } else if let Some(ms) = m.duration_ms {
                (ms / 1000).max(1)
            } else {
                8 + (seed_hash(&id) % 40)
            };
            let card = photo_card(&id, 188.0, 122.0, 8.0, true, Some(dur));
            el().key(format!("msg-video-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.open_video(&id2, tx))
                .child(card)
        }
        MsgKind::Sticker => el().px(2.0).py(2.0).key(format!("msg-sticker-{id}"))
            .child(text(sticker_emoji(m).to_string()).font(TextStyle::new(56.0, 400.0))),
        MsgKind::Voice => {
            let d = durations(m);
            let label = format!("{d}″");
            let label2 = label.clone();
            with_tail(
                el().px(12.0).py(9.0).radius(8.0).fill(bg)
                    .child(
                        row().items_center().gap(8.0)
                            .child(icon(&icons::MIC, 18.0).color(fg))
                            .child(text(label).font(TextStyle::new(15.0, 500.0)).color(fg)),
                    )
                    .key(format!("msg-voice-{id}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| st.play_voice(&id, &label2, tx)),
                bg, outgoing, 12.5,
            )
        }
        MsgKind::File => {
            let name = if m.body.is_empty() { "未命名文件".to_string() } else { m.body.clone() };
            let name2 = name.clone();
            with_tail(
                el().w(230.0).radius(8.0).fill(bg).px(11.0).py(10.0).key(format!("msg-file-{id}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("已打开文件：{name2}（演示）"), tx))
                    .child(
                        row().items_center().gap(10.0)
                            .child(el().size(40.0, 40.0).radius(8.0).fill(if outgoing { mix(255, 255, 255, 0.18) } else { p.input_bg }).center()
                                .child(icon(&icons::FILE, 22.0).color(if outgoing { Color::WHITE } else { p.accent })))
                            .child(
                                col().grow(1.0).min_w(0.0).gap(3.0)
                                    .child(text(name).font(TextStyle::new(14.5, 500.0)).color(fg).max_lines(2).wrap().max_w(150.0))
                                    .child(text("文件 · 点击查看".to_string()).font(TextStyle::new(11.5, 400.0)).color(if outgoing { mix(255, 255, 255, 0.72) } else { p.text_dim })),
                            ),
                    ),
                bg, outgoing, 12.5,
            )
        }
        MsgKind::Link => {
            let title = m.body.clone();
            let title_for = title.clone();
            let bubble = el().w(236.0).radius(8.0).fill(p.cell_bg).border(1.0, p.border).key(format!("msg-link-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if title_for.starts_with("http://") || title_for.starts_with("https://") {
                        if tx.open_url(&title_for).is_err() {
                            st.show_toast("无法打开链接", tx);
                        }
                    } else if let Some(idx) = mock_data::DOCS.iter().position(|d| {
                        title_for.contains(d.title) || d.title.contains(&title_for)
                    }) {
                        st.open_doc(idx);
                    } else if title_for.contains("周报") {
                        st.open_app("task");
                    } else {
                        st.open_doc(0);
                    }
                })
                .child(
                    col().w_full().px(11.0).py(9.0).gap(6.0)
                        .child(text(title).font(TextStyle::new(14.5, 500.0).lh(19.0)).color(p.text).wrap().max_w(210.0))
                        .child(
                            row().items_center().gap(8.0)
                                .child(el().size(34.0, 34.0).radius(6.0).fill(mix(51, 112, 255, 0.12)).center()
                                    .child(icon(&icons::DOC, 18.0).color(p.accent)))
                                .child(text("docs.feishu.cn".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                        ),
                );
            bubble
        }
        MsgKind::Card => {
            let body = m.body.clone();
            let body2 = body.clone();
            let is_approval = body.contains("审批") || body.contains("请假");
            let is_calendar = body.contains("评审会") || body.contains("会议");
            let ic = if is_approval { &icons::APPROVAL } else if is_calendar { &icons::CALENDAR } else { &icons::DOC };
            el().w(236.0).radius(8.0).fill(p.cell_bg).border(1.0, p.border).key(format!("msg-card-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if is_approval {
                        st.open_app("approval");
                    } else if is_calendar {
                        st.open_app("calendar");
                    } else {
                        st.show_toast(format!("飞书卡片：{body2}"), tx);
                    }
                })
                .child(
                    row().items_center().gap(10.0).px(11.0).py(10.0)
                        .child(el().size(36.0, 36.0).radius(8.0).fill(mix(51, 112, 255, 0.12)).center().child(icon(ic, 20.0).color(p.accent)))
                        .child(
                            col().grow(1.0).min_w(0.0).gap(3.0)
                                .child(text(body).font(TextStyle::new(14.0, 500.0)).color(p.text).wrap().max_w(160.0))
                                .child(text(if is_approval { "审批卡片 · 点击查看" } else if is_calendar { "日程卡片 · 点击查看" } else { "飞书卡片" }.to_string())
                                    .font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                        )
                        .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
                )
        }
        _ => bubble_text(&m.body, bg, fg, max_text, outgoing),
    }
}
