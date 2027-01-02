//! Conversation view: header, message stream with bubbles, composer and panels.

use std::f32::consts::FRAC_PI_4;

use rune::{Align, Color, El, ScrollSpec, SurfaceFit, TextStyle, col, el, icon, row, text, text_input, EnterKeyHint};

use crate::backend::{MessageInfo, MsgKind};
use crate::icons;
use crate::mock_data;
use crate::theme::{Palette, avatar_colors, hx, mix};
use crate::ui::common::{avatar, back_title_bar, icon_button, switch, tile};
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
            icon_button(&icons::MIC, 24.0, if s.voice_recording() { hx("#FA5151") } else { p.text }, p).key("composer-mic")
                .on_drag(|st: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| st.mic_drag(d, tx)),
        )
        .child(if s.voice_recording() {
            let secs = s.voice_elapsed() as u32;
            let meter = s.voice_level().clamp(0.0, 1.0);
            row().grow(1.0).min_w(0.0).h(38.0).radius(6.0).fill(p.input_bg).px(10.0).center_y().gap(8.0).key("composer-box")
                .child(el().size(9.0, 9.0).radius(4.5).fill(hx("#FA5151")))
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
            row().grow(1.0).min_w(0.0).h(38.0).radius(6.0).fill(p.input_bg).px(10.0).center_y().key("composer-box")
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
    let items: [(&'static rune::Icon, &str); 10] = [
        (&icons::IMAGE, "相册"),
        (&icons::CAMERA, "拍摄"),
        (&icons::VIDEO, "录像"),
        (&icons::VIDEO, "视频通话"),
        (&icons::MIC, "语音通话"),
        (&icons::LOCATION, "位置"),
        (&icons::RED_PACKET, "红包"),
        (&icons::TRANSFER, "转账"),
        (&icons::MIC, "语音输入"),
        (&icons::STAR, "收藏"),
    ];
    let mut grid = col().w_full().h(292.0).fill(p.panel_bg).px(12.0).pt(20.0).gap(14.0).key("plus-panel");
    for chunk in items.chunks(4) {
        let mut r = row().w_full();
        for &(ic, label) in chunk {
            r = r.child(
                col().grow(1.0).items_center().gap(6.0).key(format!("plus-panel-{label}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| match label {
                "相册" => st.pick_album_photo(tx),
                "拍摄" => st.capture_photo(tx),
                "录像" => st.capture_video(tx),
                "视频通话" => st.start_call(tx),
                "语音通话" => st.start_voice_call(tx),
                "位置" => st.send_mock(MsgKind::Location, "深圳市南山区科技园", tx),
                "红包" => st.send_mock(MsgKind::RedPacket, "恭喜发财，大吉大利", tx),
                "转账" => st.send_mock(MsgKind::Transfer, "¥ 100.00", tx),
                "语音输入" => st.toggle_voice_input(tx),
                "收藏" => st.open_favorites(),
                _ => {}
            })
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
            .child(message_content(s, m, p, max_text, true));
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
    body = body.child(message_content(s, m, p, max_text, false));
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

fn with_tail(content: El, bg: Color, outgoing: bool, tail_mt: f32) -> El {
    let tail = el().size(7.0, 7.0).mt(tail_mt).fill(bg).rotate(FRAC_PI_4);
    if outgoing {
        row().items_start().child(content).child(tail.ml(-5.0))
    } else {
        row().items_start().child(tail.mr(-5.0)).child(content)
    }
}

/// Speech bubble with a small rotated-square tail on its left (incoming) or right (outgoing).
fn bubble_with_tail(body: &str, bg: Color, fg: Color, outgoing: bool, max_text: f32) -> El {
    let bubble = el().px(10.0).py(8.0).radius(5.0).fill(bg)
        .child(
            text(body.to_string()).font(TextStyle::new(16.0, 400.0).lh(22.0)).color(fg).wrap()
                .max_w(max_text),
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

fn durations(m: &MessageInfo) -> u32 {
    if let Some(v) = m.body.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok() {
        if v > 0 {
            return v;
        }
    }
    5
}

fn sticker_emoji(m: &MessageInfo) -> &'static str {
    const SET: [&str; 14] = ["😀", "😂", "🥰", "😎", "😭", "👍", "👏", "🙏", "❤️", "🎉", "🤔", "😡", "😴", "🤝"];
    let body = m.body.trim();
    if !body.is_empty() && !body.starts_with('[') && body.chars().count() <= 4 {
        // Bodies that already carry emoji text are shown as-is.
        if body.chars().next().is_some_and(|c| c as u32 > 0x2000) {
            return SET[(seed_hash(&m.id) as usize) % SET.len()];
        }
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
        card = card.child(icon(&icons::IMAGE, 34.0).color(mix(255, 255, 255, 0.85)));
    }
    if let Some(d) = dur {
        card = card.child(
            el().absolute((w - 50.0).max(4.0), (h - 24.0).max(4.0)).px(5.0).py(1.5).radius(3.0).fill(mix(0, 0, 0, 0.5))
                .child(text(format!("{:02}:{:02}", d / 60, d % 60)).font(TextStyle::new(10.5, 500.0)).color(Color::WHITE)),
        );
    }
    card
}

/// The bubble / card body of a message, covering text and all mock media kinds.
fn message_content(s: &State, m: &MessageInfo, p: &Palette, max_text: f32, outgoing: bool) -> El {
    let fg = if outgoing { p.bubble_out_text } else { p.bubble_in_text };
    let bubble_bg = if outgoing { p.bubble_out } else { p.bubble_in };
    let id = m.id.clone();
    match m.kind {
        MsgKind::Image => {
            let id2 = id.clone();
            let card = if let Some(img) = s.images.get(&id) {
                el().w(186.0).h(132.0).radius(5.0).clip_rounded(5.0).key(format!("msg-image-pixels-{id}"))
                    .child(el().w_full().h_full().pixels_fit(img.pixels(), SurfaceFit::Fill))
            } else {
                photo_card(&id, 186.0, 132.0, 5.0, false, None)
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
            } else {
                8 + (seed_hash(&id) % 50)
            };
            let card = photo_card(&id, 190.0, 122.0, 5.0, true, Some(dur));
            el().key(format!("msg-video-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.open_video(&id2, tx))
                .child(card)
        }
        MsgKind::Sticker => {
            el().px(2.0).py(2.0).child(text(sticker_emoji(m).to_string()).font(TextStyle::new(58.0, 400.0)))
                .key(format!("msg-sticker-{id}"))
        }
        MsgKind::Voice => {
            let d = durations(m);
            let label = format!("{d}″");
            let bubble = el().px(12.0).py(9.0).radius(5.0).fill(bubble_bg)
                .child(
                    row().items_center().gap(8.0)
                        .child(icon(&icons::MIC, 18.0).color(fg))
                        .child(text(label.clone()).font(TextStyle::new(15.0, 500.0)).color(fg)),
                )
                .key(format!("msg-voice-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.play_voice(&id, &label, tx));
            with_tail(bubble, bubble_bg, outgoing, 12.5)
        }
        MsgKind::File => {
            let name = if m.body.is_empty() { "未命名文件".to_string() } else { m.body.clone() };
            let size = ["128 KB", "2.4 MB", "860 KB", "1.2 MB"][(seed_hash(&id) as usize) % 4];
            let name2 = name.clone();
            let bubble = el().w(232.0).radius(5.0).fill(bubble_bg).px(10.0).py(10.0).key(format!("msg-file-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("已打开文件：{name2}（演示）"), tx))
                .child(
                    col().w_full().gap(8.0)
                        .child(
                            row().items_center().gap(10.0)
                                .child(tile(&icons::TAG, 42.0, hx("#3D8BFD"), 6.0))
                                .child(
                                    col().grow(1.0).min_w(0.0).gap(3.0)
                                        .child(text(name).font(TextStyle::new(14.5, 500.0)).color(fg).max_lines(2).wrap().max_w(160.0))
                                        .child(text(format!("{size} · 文件")).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                                ),
                        ),
                );
            with_tail(bubble, bubble_bg, outgoing, 12.5)
        }
        MsgKind::Link => {
            let title = m.body.clone();
            let title_for = title.clone();
            let bubble = el().w(240.0).radius(5.0).fill(bubble_bg).key(format!("msg-link-{id}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| {
                    let idx = mock_data::find_article(&title_for);
                    st.open_article(idx);
                })
                .child(
                    col().w_full().px(11.0).py(9.0).gap(6.0)
                        .child(text(title).font(TextStyle::new(15.0, 500.0).lh(20.0)).color(fg).wrap().max_w(212.0))
                        .child(
                            row().items_center().gap(8.0)
                                .child(
                                    el().size(42.0, 42.0).radius(4.0).fill(mix(61, 139, 253, 0.18)).center()
                                        .child(icon(&icons::EYE, 20.0).color(p.link)),
                                )
                                .child(text("mp.weixin.qq.com".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                        ),
                );
            with_tail(bubble, bubble_bg, outgoing, 14.0)
        }
        MsgKind::Location => {
            let place = m.body.clone();
            let (c1, c2) = avatar_colors(&id);
            let bubble = el().w(226.0).radius(5.0).fill(bubble_bg).key(format!("msg-loc-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("位置：{place}（演示地图）"), tx))
                .child(
                    col().w_full().gap(0.0)
                        .child(
                            col().w_full().h(92.0).linear_gradient(0.9, [(0.0, c1), (1.0, c2)]).center()
                                .child(icon(&icons::LOCATION, 34.0).color(Color::WHITE)),
                        )
                        .child(
                            col().w_full().px(10.0).py(8.0).gap(2.0)
                                .child(text(m.body.clone()).font(TextStyle::new(14.5, 500.0)).color(fg).max_lines(1))
                                .child(text("点击查看位置".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                        ),
                );
            bubble
        }
        MsgKind::RedPacket => {
            let opened = s.mock.opened_packets.iter().any(|x| x == &id);
            let id2 = id.clone();
            let card = el().w(232.0).radius(6.0).linear_gradient(0.6, [(0.0, hx("#F6A04D")), (1.0, hx("#F15B3B"))])
                .key(format!("msg-redpacket-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    let opened = st.mock.opened_packets.iter().any(|x| x == &id2);
                    if !opened {
                        st.mock.opened_packets.push(id2.clone());
                        st.show_toast("已领取红包 ¥8.88（演示）", tx);
                    } else {
                        st.show_toast("已查看红包详情（演示）", tx);
                    }
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(
                    col().w_full()
                        .child(
                            row().items_center().gap(10.0).px(12.0).pt(11.0).pb(10.0)
                                .child(icon(&icons::RED_PACKET, 36.0).color(Color::WHITE))
                                .child(
                                    col().grow(1.0).min_w(0.0).gap(3.0)
                                        .child(text(m.body.clone()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE).max_lines(2).wrap().max_w(150.0))
                                        .child(text("微信红包".to_string()).font(TextStyle::new(11.5, 400.0)).color(mix(255, 255, 255, 0.85))),
                                ),
                        )
                        .child(
                            el().w_full().px(12.0).py(5.0).fill(mix(255, 255, 255, 0.16))
                                .child(
                                    text(if opened { "已领取 ¥8.88".to_string() } else { "点击领取".to_string() })
                                        .font(TextStyle::new(11.5, 500.0)).color(Color::WHITE),
                                ),
                        ),
                );
            card
        }
        MsgKind::Transfer => {
            let received = s.mock.received_transfers.iter().any(|x| x == &id);
            let id2 = id.clone();
            let card = el().w(232.0).radius(6.0).linear_gradient(0.6, [(0.0, hx("#F6A04D")), (1.0, hx("#F15B3B"))])
                .key(format!("msg-transfer-{id}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    let got = st.mock.received_transfers.iter().any(|x| x == &id2);
                    if !got {
                        st.mock.received_transfers.push(id2.clone());
                        st.show_toast("已确认收款 ¥100.00（演示）", tx);
                    } else {
                        st.show_toast("转账已收款（演示）", tx);
                    }
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(
                    row().items_center().gap(12.0).px(12.0).py(12.0)
                        .child(icon(&icons::TRANSFER, 36.0).color(Color::WHITE))
                        .child(
                            col().grow(1.0).min_w(0.0).gap(3.0)
                                .child(text(m.body.clone()).font(TextStyle::new(18.0, 700.0)).color(Color::WHITE))
                                .child(
                                    text(if received { "已收款" } else if outgoing { "转账给朋友" } else { "待确认收款 · 点击确认" }.to_string())
                                        .font(TextStyle::new(11.5, 400.0)).color(mix(255, 255, 255, 0.88)),
                                ),
                        ),
                );
            card
        }
        _ => bubble_with_tail(&m.body, bubble_bg, fg, outgoing, max_text),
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
    let muted = s.threads.iter().find(|t| t.id == thread_id).map(|t| t.muted).unwrap_or(false);
    let pinned = s.threads.iter().find(|t| t.id == thread_id).map(|t| t.pinned).unwrap_or(false);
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
    let tid = thread_id.to_string();
    let tid2 = thread_id.to_string();
    let row_key = |i: usize, label: &str| format!("chat-info-{i}-{label}");
    let mut card = col().w_full().fill(p.cell_bg).key("chat-info-rows");
    // 查找聊天记录
    let tid_search = tid.clone();
    card = card.child(
        row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
            .key(row_key(0, "search"))
            .on_press(move |st: &mut State, _tx: &mut rune::Tx| {
                let _ = &tid_search;
                st.open_page(Page::Search);
            })
            .child(text("查找聊天记录".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
    );
    card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
    // 消息免打扰
    card = card.child(
        row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
            .key(row_key(1, "mute"))
            .on_press(move |st: &mut State, tx: &mut rune::Tx| st.toggle_mute(&tid, tx))
            .child(text("消息免打扰".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(switch(muted, p)),
    );
    card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
    // 置顶聊天
    card = card.child(
        row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
            .key(row_key(2, "pin"))
            .on_press(move |st: &mut State, tx: &mut rune::Tx| st.toggle_pin(&tid2, tx))
            .child(text("置顶聊天".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(switch(pinned, p)),
    );
    card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
    // 设置备注和标签
    card = card.child(
        row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
            .key(row_key(3, "tags"))
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Tags))
            .child(text("设置备注和标签".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
    );
    card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
    // 清空聊天记录
    card = card.child(
        row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press)
            .key(row_key(4, "clear"))
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.clear_chat(tx))
            .child(text("清空聊天记录".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.danger).grow(1.0))
            .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
    );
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
