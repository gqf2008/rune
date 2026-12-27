//! Chat column: channel header, rich message stream, reactions and composer.

use rune::{Color, Cx, El, EnterKeyHint, Span, TextStyle, col, el, rich, row, text, text_input};

use crate::{Attachment, ChanKind, Message, Pop, State, icon_tint, avatar};
use crate::icons;
use crate::sidebar::divider;
use crate::theme::{Palette, hx, mix_alpha};

pub const PICKER_EMOJIS: &[&str] = &[
    "😀", "😂", "😊", "😍", "😎", "🤩", "🥳",
    "😭", "😅", "🤔", "🙌", "👍", "👏", "❤️",
    "💜", "🔥", "✨", "🎉", "🚀", "💯", "👀",
    "🙏", "💪", "🦀", "🌙", "🌸", "🎮", "☕",
    "🍕", "🌈", "🤖", "✅", "❌", "💀", "😆",
];

/// Parses `**bold**`, `` `code` ``, `@mentions` and URLs into styled spans over clean text.
pub(crate) fn format_body(raw: &str, p: Palette) -> (String, Vec<Span>) {
    let mut out = String::with_capacity(raw.len());
    let mut spans = Vec::new();
    let mut rest = raw;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                let start = out.len();
                out.push_str(&after[..end]);
                let e = out.len();
                spans.push(Span::new(start, e).bold());
                rest = &after[end + 2..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                let start = out.len();
                out.push_str(&after[..end]);
                let e = out.len();
                spans.push(Span::new(start, e).mono().size(13.5).color(p.mention_text).bg(p.bg_code, 3.0));
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after_at) = rest.strip_prefix('@') {
            const KNOWN: [&str; 10] = ["crab_ferris", "RuneBot", "Rune Dev", "ZeroCool", "kagami", "Mochi", "luna", "阿凯", "像素猫", "Nova"];
            let matched = KNOWN.iter().find(|n| after_at.starts_with(**n)).copied();
            let take = matched.map(|m| m.len()).or_else(|| {
                let t = after_at.find(|c: char| c.is_whitespace() || matches!(c, '，' | '。' | '！' | '?' | '？' | ',' | '!' | ':' | '：' | ')' | '）')).unwrap_or(after_at.len());
                if t > 0 { Some(t) } else { None }
            });
            if let Some(t) = take {
                let len = 1 + t;
                let start = out.len();
                out.push_str(&rest[..len]);
                let e = out.len();
                spans.push(Span::new(start, e).weight(600.0).color(p.mention_text).bg(p.mention_bg, 2.0));
                rest = &rest[len..];
                continue;
            }
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
            let start = out.len();
            out.push_str(&rest[..end]);
            let e = out.len();
            spans.push(Span::new(start, e).color(p.link).underline(p.link));
            rest = &rest[end..];
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    (out, spans)
}

pub fn channel_column(s: &State, cx: &mut Cx<State>, p: Palette, narrow: bool, kb: f32) -> El {
    if s.sip.p2p_stage && s.sip.call.is_busy() {
        return crate::sip::stage::p2p_stage_view(s, p, narrow, kb);
    }
    if s.voice.is_some() && s.voice_ui.room_view {
        return crate::voice::ui::stage_view(s, cx, p, narrow, kb);
    }
    let ch = s.cur_channel();
    let mut col_root = col().key("chat-column-root").grow(1.0).min_w(0.0).h_full().fill(p.bg_chat);

    col_root = col_root.child(channel_header(s, p, narrow));
    if s.search_open {
        col_root = col_root.child(search_bar(s, p));
    }

    // Build message list.
    let query = if s.search_open { s.search.text.trim().to_lowercase() } else { String::new() };
    let msgs: Vec<&Message> = ch
        .msgs
        .iter()
        .filter(|m| query.is_empty() || m.body.to_lowercase().contains(&query) || m.attachment.is_some())
        .collect();

    let mut list = col().w_full().key(format!("msg-stream-{}-{}", s.server, ch.id)).gap(if s.compact { 0.0 } else { 2.0 }).pt(8.0).pb(12.0);

    if query.is_empty() {
        list = list.child(welcome_hero(s, p, ch.icon_or_hash(), &ch.name, &ch.topic, ch.kind));
    } else {
        list = list.child(
            row().w_full().px(16.0).pt(14.0).pb(6.0).center_y().gap(8.0)
                .child(text(format!("搜索到 {} 条结果", msgs.len())).font(TextStyle::new(12.5, 600.0)).color(p.text_muted))
                .child(icon_tint(&icons::SEARCH, 14.0, p.text_dim)),
        );
    }

    for (i, m) in msgs.iter().enumerate() {
        let prev = if i > 0 { Some(msgs[i - 1]) } else { None };
        let grouped = !s.compact
            && prev.map(|pm| pm.author == m.author && m.reply_to.is_none() && m.attachment.is_none()).unwrap_or(false);
        list = list.child(message_item(s, p, m, grouped, narrow));
    }

    if let Some(ta) = s.typing_author {
        list = list.child(typing_indicator(s, p, ta));
    }

    col_root = col_root.child(
        list.scroll(rune::ScrollSpec { stick_bottom: true, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );
    if s.voice.is_some() {
        col_root = col_root.child(connected_voice_bar(s, p));
    }
    col_root = col_root.child(composer(s, p, narrow, kb));
    col_root
}

// Helper on ChannelRt for header/hero icon.
trait ChannelIcon {
    fn icon_or_hash(&self) -> &'static rune::Icon;
}

impl ChannelIcon for crate::ChannelRt {
    fn icon_or_hash(&self) -> &'static rune::Icon {
        match self.kind {
            ChanKind::Voice => &icons::VOLUME,
            ChanKind::Announcement => &icons::MEGAPHONE,
            ChanKind::Text => &icons::HASH_BOLD,
        }
    }
}

fn icon_btn(ic: &'static rune::Icon, size: f32, tint: Color, hover_bg: Color) -> El {
    el().size(32.0, 32.0).radius(5.0).center().child(icon_tint(ic, size, tint)).hover_fill(hover_bg)
}

fn channel_header(s: &State, p: Palette, narrow: bool) -> El {
    let ch = s.cur_channel();
    let pinned_n = ch.msgs.iter().filter(|m| m.pinned).count();

    let mut hdr = row().w_full().h(50.0).px(if narrow { 8.0 } else { 14.0 }).center_y().gap(if narrow { 8.0 } else { 10.0 })
        .fill(p.bg_chat).border_sides([0.0, 0.0, 1.0, 0.0], p.border);

    if narrow {
        hdr = hdr.child(
            icon_btn(&icons::MENU, 22.0, p.text_muted, p.bg_hover).key("nav-drawer-open")
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.drawer = crate::Drawer::Nav),
        );
    }

    hdr = hdr.child(icon_tint(ch.icon_or_hash(), 21.0, p.text_dim));
    hdr = hdr.child(text(ch.name.clone()).font(TextStyle::new(15.5, 700.0)).color(p.text).max_lines(1));

    if narrow {
        // Server badge chip so mobile users see which server they're in.
        hdr = hdr.child(
            text(s.cur_server().short).font(TextStyle::new(10.5, 600.0)).color(p.text_dim)
                .max_lines(1).shrink(),
        );
        hdr = hdr.child(rune::spacer());
    } else {
        hdr = hdr.child(el().w(1.0).h(20.0).fill(p.divider).my(0.0));
        hdr = hdr.child(text(ch.topic.clone()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).max_lines(1).shrink());
        hdr = hdr.child(rune::spacer());
    }

    hdr = hdr.child(icon_btn(&icons::PHONE, 19.0, p.text_muted, p.bg_hover).key("header-call-btn")
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            let target = crate::sip::p2p_target_for_channel(&s.cur_channel().id);
            s.sip_start_p2p_call(target, tx);
        }));
    if !narrow {
        hdr = hdr.child(icon_btn(if s.notifs_muted { &icons::BELL_OFF } else { &icons::BELL }, 19.0, p.text_muted, p.bg_hover).on_press(|s: &mut State, _tx: &mut rune::Tx| s.notifs_muted = !s.notifs_muted));
    }

    let mut pin_wrap = el().size(32.0, 32.0).center().hover_fill(p.bg_hover).radius(5.0)
        .child(icon_tint(&icons::PIN_PUSH, 18.0, if s.pop == Pop::Pinned { p.text } else { p.text_muted }))
        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::Pinned));
    if pinned_n > 0 {
        pin_wrap = pin_wrap.child(el().size(7.0, 7.0).radius(4.0).fill(p.blurp).absolute(22.0, 5.0));
    }
    hdr = hdr.child(pin_wrap);

    hdr = hdr.child(icon_btn(&icons::SEARCH, 19.0, if s.search_open { p.text } else { p.text_muted }, p.bg_hover).key("header-search").on_press(|s: &mut State, _tx: &mut rune::Tx| {
        s.search_open = !s.search_open;
        if !s.search_open { s.search.clear(); }
    }));

    hdr = hdr.child(
        icon_btn(&icons::USERS, 20.0, if s.members_visible { p.text } else { p.text_muted }, p.bg_hover).key("member-list-toggle")
            .on_press(move |s: &mut State, _tx: &mut rune::Tx| {
                if narrow {
                    s.drawer = if s.drawer == crate::Drawer::Members { crate::Drawer::None } else { crate::Drawer::Members };
                } else {
                    s.members_visible = !s.members_visible;
                }
            }),
    );
    hdr
}

fn search_bar(s: &State, p: Palette) -> El {
    row().w_full().h(46.0).px(14.0).center_y().gap(8.0).fill(p.bg_sidebar)
        .child(icon_tint(&icons::SEARCH, 16.0, p.text_dim))
        .child(
            text_input(&s.search, TextStyle::new(13.5, 400.0)).key("channel-search").label("频道消息搜索")
                .grow(1.0).min_w(0.0).h(30.0).color(p.text)
                .placeholder("搜索当前频道的消息内容…", p.text_dim)
                .on_edit(|s: &mut State| &mut s.search),
        )
        .child(
            el().size(26.0, 26.0).center().radius(13.0).hover_fill(p.bg_hover)
                .child(icon_tint(&icons::CLOSE, 15.0, p.text_dim))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| { s.search.clear(); s.search_open = false; }),
        )
}

fn welcome_hero(_s: &State, p: Palette, ic: &'static rune::Icon, name: &str, topic: &str, kind: ChanKind) -> El {
    let mut wrap = col().w_full().px(16.0).pt(22.0).pb(18.0).gap(7.0);
    wrap = wrap.child(
        el().size(66.0, 66.0).radius(33.0).fill(p.bg_active).center().mb(4.0)
            .child(icon_tint(ic, 36.0, p.text)),
    );
    let title = if kind == ChanKind::Announcement { format!("欢迎来到 #{name}") } else { format!("这就是 #{name} 的全部！") };
    wrap = wrap.child(text(title).font(TextStyle::new(23.0, 750.0)).color(p.text).wrap());
    wrap = wrap.child(text(topic.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim).wrap());
    wrap = wrap.child(divider(p).mt(8.0));
    wrap
}

fn message_item(s: &State, p: Palette, m: &Message, grouped: bool, narrow: bool) -> El {
    let author = &s.members[m.author];
    let body_col = message_body_col(s, p, m, narrow);

    if s.compact {
        let time = text(m.time.clone()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim);
        return row().w_full().px(14.0).py(2.0).gap(10.0).items_start()
            .fill(if m.highlight { p.yellow_bg } else { p.bg_chat.alpha(0.0) })
            .hover_fill(p.bg_hover)
            .child(time.w(40.0))
            .child(text(author.name).font(TextStyle::new(12.5, 600.0)).color(author.role_color.map(|c| hx(&format!("{c:06X}"))).unwrap_or(p.text)).w(68.0).max_lines(1))
            .child(body_col);
    }

    if grouped {
        return col().w_full().px(14.0).py(1.5).pl(66.0)
            .fill(if m.highlight { p.yellow_bg } else { Color::srgba_u8(0, 0, 0, 0) })
            .hover_fill(p.bg_hover)
            .child(body_col);
    }

    row().w_full().px(14.0).py(6.0).gap(12.0).items_start()
        .fill(if m.highlight { p.yellow_bg } else { Color::srgba_u8(0, 0, 0, 0) })
        .hover_fill(p.bg_hover)
        .child(avatar(s, p, m.author, 40.0, p.bg_chat, false))
        .child(body_col)
}

fn message_body_col(s: &State, p: Palette, m: &Message, narrow: bool) -> El {
    let author = &s.members[m.author];
    let mut c = col().grow(1.0).min_w(0.0).gap(2.0);

    if let Some((ra, snippet)) = &m.reply_to {
        let r_author = &s.members[(*ra).min(s.members.len() - 1)];
        let rail = el().w(24.0).h(9.0).radius(5.0).border(2.0, p.divider).fill(Color::srgba_u8(0, 0, 0, 0));
        c = c.child(
            row().w_full().h(20.0).center_y().gap(6.0).mb(1.0)
                .child(rail)
                .child(el().size(14.0, 14.0).radius(7.0).fill(hx(&format!("{:06X}", r_author.av1))).center().child(text(r_author.glyph).font(TextStyle::new(8.0, 700.0)).color(Color::WHITE)))
                .child(text(format!("@{}", r_author.name)).font(TextStyle::new(11.5, 600.0)).color(p.text_muted).max_lines(1))
                .child(text(snippet.clone()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1).shrink().min_w(0.0)),
        );
    }

    let mut header = row().center_y().gap(7.0);
    let name_c = author.role_color.map(|c| hx(&format!("{c:06X}"))).unwrap_or(p.text);
    header = header.child(text(author.name).font(TextStyle::new(14.5, 650.0)).color(name_c).max_lines(1));
    if let Some(b) = author.badge {
        header = header.child(el().h(15.0).px(4.0).radius(3.0).fill(p.blurp).center().child(text(b).font(TextStyle::new(9.5, 700.0)).color(Color::WHITE)));
    }
    header = header.child(text(m.time.clone()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim));
    if m.highlight {
        header = header.child(el().px(5.0).py(1.0).radius(3.0).fill(mix_alpha(240, 178, 50, 0.18)).child(text("提到了你").font(TextStyle::new(9.5, 600.0)).color(p.yellow)));
    }
    c = c.child(header);

    if m.body.starts_with("📞 本地通话记录") {
        let detail = m.body.trim_start_matches("📞 本地通话记录 · ");
        c = c.child(
            row().w_full().max_w(if narrow { 320.0 } else { 360.0 }).mt(2.0).px(12.0).py(10.0).gap(10.0).center_y()
                .radius(8.0).fill(p.bg_embed).border(1.0, p.divider)
                .key(format!("call-record-bubble-{}", m.id))
                .child(
                    el().size(34.0, 34.0).radius(17.0).fill(mix_alpha(35, 165, 89, 0.18)).center()
                        .child(icon_tint(&icons::PHONE, 18.0, p.green)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(detail.to_string()).font(TextStyle::new(13.5, 600.0)).color(p.text).wrap())
                        .child(text("本地通话记录（不上传 Discord）").font(TextStyle::new(10.5, 400.0)).color(p.text_dim)),
                ),
        );
    } else if !m.body.is_empty() {
        let (clean, spans) = format_body(&m.body, p);
        c = c.child(
            rich(clean, spans)
                .font(TextStyle::new(if narrow { 15.0 } else { 14.5 }, 400.0).lh(if narrow { 22.0 } else { 21.0 }))
                .color(p.text)
                .span_radius(4.0)
                .wrap()
                .w_full(),
        );
    }

    if let Some(att) = &m.attachment {
        match att {
            Attachment::Voice { duration_ms, peaks, demo, seed } => {
                c = c.child(crate::voice::ui::voice_bubble(s, p, m.id, *duration_ms, peaks, *demo, *seed));
            }
            _ => c = c.child(attachment_view(p, m.id, att, s.copied_id == Some(m.id), narrow)),
        }
    }

    if !m.reactions.is_empty() {
        c = c.child(reactions_row(m, p));
    }
    c
}

fn attachment_view(p: Palette, mid: u64, att: &Attachment, copied: bool, narrow: bool) -> El {
    let max_w = if narrow { 999.0 } else { 440.0 };
    match att {
        Attachment::Voice { .. } => el(),
        Attachment::Code { lang, code } => {
            let code_owned = code.to_string();
            col().w_full().max_w(max_w).mt(4.0).radius(8.0).clip_rounded(8.0).fill(p.bg_input).border(1.0, p.divider)
                .child(
                    row().w_full().h(34.0).px(12.0).center_y().justify_between().fill(p.bg_embed)
                        .child(text(lang.to_string()).font(TextStyle::new(11.0, 600.0)).color(p.text_dim))
                        .child(
                            text(if copied { "✓ 已复制" } else { "复制代码" }).font(TextStyle::new(11.5, 600.0))
                                .color(if copied { p.green } else { p.link })
                                .px(6.0).py(3.0)
                                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                    tx.copy(code_owned.clone());
                                    s.copied_id = Some(mid);
                                    s.copied_until = tx.clock + 1.8;
                                    tx.wake_at(s.copied_until);
                                }),
                        ),
                )
                .child(
                    text(code.to_string()).font(TextStyle::new(12.5, 400.0).mono().lh(19.0))
                        .color(if p.dark { hx("#D5F5E3") } else { p.text }).wrap().w_full().padding(12.0),
                )
        }
        Attachment::Link { site, title, desc, accent, url } => {
            col().w_full().max_w(max_w).mt(4.0).radius(4.0).fill(p.bg_embed)
                .border_sides([0.0, 0.0, 0.0, 4.0], hx(&format!("{accent:06X}")))
                .child(
                    col().w_full().padding(12.0).gap(6.0)
                        .child(
                            row().center_y().gap(6.0)
                                .child(el().size(18.0, 18.0).radius(9.0).fill(p.blurp).center().child(text("R").font(TextStyle::new(10.0, 800.0)).color(Color::WHITE)))
                                .child(text(site.to_string()).font(TextStyle::new(12.0, 600.0)).color(p.text)),
                        )
                        .child(text(title.to_string()).font(TextStyle::new(15.0, 650.0)).color(p.link).wrap())
                        .child(text(desc.to_string()).font(TextStyle::new(13.0, 400.0).lh(19.0)).color(p.text_muted).wrap())
                        .child(text(url.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
        }
        Attachment::Art { title, size, c1, c2, caption } => {
            col().w_full().max_w(if narrow { max_w } else { 420.0 }).mt(4.0).radius(10.0).clip_rounded(10.0).fill(p.bg_embed).border(1.0, p.divider)
                .child(
                    el().w_full().h(164.0)
                        .linear_gradient(2.25, [(0.0, hx(&format!("{c1:06X}"))), (1.0, hx(&format!("{c2:06X}")))])
                        .child(el().size(110.0, 110.0).radius(55.0).fill(mix_alpha(255, 255, 255, 0.16)).border(1.5, mix_alpha(255, 255, 255, 0.35)).absolute(178.0, 26.0))
                        .child(el().size(72.0, 72.0).radius(36.0).fill(mix_alpha(255, 255, 255, 0.22)).absolute(214.0, 44.0))
                        .child(el().size(140.0, 140.0).radius(70.0).border(1.5, mix_alpha(255, 255, 255, 0.25)).absolute(150.0, 10.0))
                        .child(text("✨").font(TextStyle::new(28.0, 400.0)).absolute(26.0, 34.0))
                        .child(text(caption.to_string()).font(TextStyle::new(14.0, 700.0)).color(Color::WHITE).absolute(26.0, 112.0)),
                )
                .child(
                    row().w_full().h(40.0).px(12.0).center_y().justify_between()
                        .child(text(title.to_string()).font(TextStyle::new(12.0, 500.0)).color(p.text_muted).max_lines(1).shrink())
                        .child(text(size.to_string()).font(TextStyle::new(11.0, 400.0)).color(p.text_dim)),
                )
        }
        Attachment::File { name, size, ext } => {
            row().w_full().max_w(340.0).mt(4.0).radius(8.0).fill(p.bg_embed).border(1.0, p.divider).padding(12.0).center_y().gap(12.0)
                .child(
                    el().size(38.0, 42.0).radius(6.0).fill(p.blurp).center()
                        .child(text(ext.to_string()).font(TextStyle::new(10.0, 800.0)).color(Color::WHITE)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(name.to_string()).font(TextStyle::new(13.0, 600.0)).color(p.link).max_lines(1))
                        .child(text(size.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_dim)),
                )
                .child(icon_tint(&icons::FILE_TEXT, 18.0, p.text_dim))
        }
    }
}

fn reactions_row(m: &Message, p: Palette) -> El {
    let mid = m.id;
    let mut rr = row().w_full().flex_wrap().gap(5.0).pt(4.0);
    for r in &m.reactions {
        let emoji = r.emoji;
        let bg = if r.me { p.blurp_soft } else { p.bg_embed };
        let border_c = if r.me { p.blurp } else { p.divider };
        let num_c = if r.me { p.mention_text } else { p.text_muted };
        rr = rr.child(
            el().key(format!("rx-{mid}-{}", r.emoji)).h(25.0).px(8.0).radius(6.0).center_y().gap(5.0)
                .fill(bg).border(1.0, border_c).hover_fill(p.blurp_soft)
                .on_press(move |s: &mut State, _tx: &mut rune::Tx| s.toggle_reaction(mid, emoji))
                .child(text(emoji).font(TextStyle::new(13.0, 400.0)))
                .child(text(r.count.to_string()).font(TextStyle::new(11.5, 600.0)).color(num_c)),
        );
    }
    rr.child(
        el().h(25.0).w(30.0).radius(6.0).fill(p.bg_embed).center().hover_fill(p.blurp_soft)
            .child(icon_tint(&icons::SMILE, 14.0, p.text_dim))
            .on_press(move |s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::MessageEmoji(mid))),
    )
}

fn typing_indicator(s: &State, p: Palette, ta: usize) -> El {
    let m = &s.members[ta.min(s.members.len() - 1)];
    row().w_full().px(16.0).pt(8.0).pb(6.0).center_y().gap(6.0)
        .child(
            el().h(20.0).px(7.0).radius(10.0).fill(p.bg_embed).center_y().gap(3.0)
                .child(el().size(5.0, 5.0).radius(3.0).fill(p.blurp))
                .child(el().size(5.0, 5.0).radius(3.0).fill(p.blurp.alpha(0.7)))
                .child(el().size(5.0, 5.0).radius(3.0).fill(p.blurp.alpha(0.45))),
        )
        .child(text(m.name).font(TextStyle::new(12.0, 600.0)).color(p.text))
        .child(text("正在输入…").font(TextStyle::new(12.0, 400.0)).color(p.text_dim))
}


/// Discord-style persistent voice connection bar above the composer (visible in text chat while
/// staying connected to a voice channel). Tap the label to return to the voice stage.
fn connected_voice_bar(s: &State, p: Palette) -> El {
    let speaking = s.voice_ui.speaking;
    let net = rune::network_info::status();
    let bar_color = if !net.online { p.yellow } else if s.mic_muted { p.yellow } else { p.green };
    let title = if net.online { "语音已连接".to_string() } else { "语音连接 · 网络断开".to_string() };
    let subtitle = format!("{} · {}", s.voice_channel_name(), crate::voice::machine::voice_network_summary(net));
    row().w_full().key("compact-voice-bar").h(42.0).px(12.0).center_y().gap(10.0)
        .fill(p.bg_sidebar).border_sides([1.0, 0.0, 0.0, 0.0], p.divider)
        .child(
            row().grow(1.0).min_w(0.0).center_y().gap(8.0).radius(6.0).key("voice-open-stage").hover_fill(p.bg_hover)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.voice_ui.room_view = true)
                .child(icon_tint(&icons::VOLUME, 17.0, bar_color))
                .child(
                    col().gap(1.0).min_w(0.0)
                        .child(text(title).font(TextStyle::new(12.5, 700.0)).color(bar_color))
                        .child(text(subtitle).font(TextStyle::new(11.0, 500.0)).color(if net.online { p.text_dim } else { p.red }).max_lines(1)),
                )
                .child(el().size(6.0, 6.0).radius(3.0).fill(if speaking { p.green } else { p.text_dim })),
        )
        .child(
            el().h(28.0).px(9.0).radius(6.0).center().key("voice-bar-mute").hover_fill(p.bg_hover)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.set_mic_muted(!s.mic_muted, tx))
                .child(icon_tint(if s.mic_muted { &icons::MIC_OFF } else { &icons::MIC }, 17.0, if s.mic_muted { p.red } else { p.text })),
        )
        .child(
            el().h(28.0).w(30.0).radius(6.0).center().key("disconnect-voice").hover_fill(p.red.alpha(0.18))
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.leave_voice(tx))
                .child(icon_tint(&icons::PHONE_OFF, 18.0, p.red)),
        )
}

fn composer(s: &State, p: Palette, narrow: bool, kb: f32) -> El {
    if s.voice_ui.is_recording() {
        return crate::voice::ui::recording_composer(s, p, narrow, kb);
    }
    let ch = s.cur_channel();
    let placeholder = format!("给 #{} 发消息", ch.name);
    let has_draft = !s.draft.text.trim().is_empty();
    let side = if narrow { 10.0 } else { 16.0 };
    let bottom_pad = if kb > 0.0 { kb + 4.0 } else { if narrow { 10.0 } else { 16.0 } };

    let mut row_in = row().w_full().min_h(46.0).px(10.0).py(5.0).center_y().gap(10.0);

    row_in = row_in.child(
        el().size(30.0, 30.0).radius(15.0).fill(p.text_dim).center().key("composer-plus")
            .child(icon_tint(&icons::PLUS, 20.0, p.bg_composer))
            .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::AttachMenu)),
    );

    row_in = row_in.child(
        text_input(&s.draft, TextStyle::new(14.5, 400.0)).key("composer-input").label("消息输入框")
            .grow(1.0).min_w(0.0).h(32.0).color(p.text)
            .placeholder(placeholder, p.text_dim)
            .enter_key_hint(EnterKeyHint::Send)
            .on_edit(|s: &mut State| &mut s.draft)
            .on_submit(|s: &mut State, tx: &mut rune::Tx| s.send_message(tx)),
    );

    row_in = row_in.child(
        icon_btn(&icons::GIFT, 20.0, p.text_dim, p.bg_composer.alpha(0.0)).on_press(|s: &mut State, tx: &mut rune::Tx| {
            let _ = s.draft;
            s.show_toast("🎁 会员礼物已加入今日小惊喜", tx);
        }),
    );

    row_in = row_in.child(
        el().w(28.0).h(22.0).radius(4.0).fill(p.text_dim).center()
            .child(text("GIF").font(TextStyle::new(10.0, 800.0)).color(p.bg_composer))
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.send_attach(1, tx)),
    );

    row_in = row_in.child(
        icon_btn(&icons::SMILE, 21.0, if s.pop == Pop::ComposerEmoji { p.blurp } else { p.text_dim }, p.bg_composer.alpha(0.0)).key("composer-emoji")
            .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::ComposerEmoji)),
    );

    row_in = row_in.child(
        icon_btn(&icons::MIC, 20.0, p.text_dim, p.bg_composer.alpha(0.0)).key("composer-mic").label("录制语音消息")
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.start_voice_recording(tx)),
    );

    if has_draft {
        row_in = row_in.child(
            el().size(32.0, 32.0).radius(16.0).fill(p.blurp).center().key("composer-send")
                .child(icon_tint(&icons::SEND, 16.0, Color::WHITE))
                .hover_fill(p.blurp_hover)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.send_message(tx)),
        );
    }

    col().w_full().px(side).pt(4.0).pb(bottom_pad)
        .child(col().w_full().fill(p.bg_composer).radius(10.0).child(row_in))
}

pub(crate) fn emoji_picker(_s: &State, p: Palette, target_msg: Option<u64>, width: f32) -> El {
    let w = width.min(348.0);
    let mut grid = col().w_full().gap(2.0);
    for row_chunk in PICKER_EMOJIS.chunks(7) {
        let mut rr = row().w_full().gap(2.0);
        for &emoji in row_chunk {
            let cell = el().w((w - 20.0 - 12.0) / 7.0).h(36.0).radius(6.0).center()
                .child(text(emoji).font(TextStyle::new(21.0, 400.0)))
                .hover_fill(p.bg_hover)
                .on_press(move |s: &mut State, _tx: &mut rune::Tx| match target_msg {
                    Some(mid) => { s.toggle_reaction(mid, emoji); s.pop = Pop::None; }
                    None => s.insert_emoji(emoji),
                });
            rr = rr.child(cell);
        }
        grid = grid.child(rr);
    }

    let title = if target_msg.is_some() { "添加表情回复" } else { "常用表情" };
    col().w(w).fill(p.bg_floating).radius(12.0).clip_rounded(12.0).border(1.0, p.divider)
        .shadow(8.0, 24.0, mix_alpha(0, 0, 0, 0.45))
        .child(
            row().w_full().h(42.0).px(14.0).center_y().justify_between().border(1.0, p.border)
                .child(text(title).font(TextStyle::new(13.0, 650.0)).color(p.text))
                .child(
                    icon_btn(&icons::CLOSE, 16.0, p.text_dim, p.bg_hover)
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::None),
                ),
        )
        .child(el().w_full().padding(10.0).child(grid))
}
