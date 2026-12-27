//! Server rail, channel sidebar, user panel and member list.

use rune::{El, ScrollSpec, TextStyle, col, el, row, text};

use crate::{ChannelRt, Drawer, ME, Pop, State, Status, avatar, icon_tint, status_label};
use crate::icons;
use crate::theme::{Palette, hx, mix_alpha};

pub fn divider(p: Palette) -> El {
    el().w_full().h(1.0).fill(p.divider)
}

pub fn badge(text_val: impl Into<String>, bg: rune::Color) -> El {
    el().min_w(17.0).h(17.0).px(4.0).radius(8.5).fill(bg).center()
        .child(text(text_val.into()).font(TextStyle::new(10.5, 700.0)).color(rune::Color::WHITE))
}

pub fn server_rail(s: &State, p: Palette, _drawer: bool) -> El {
    let mut rail = col().w(68.0).h_full().fill(p.bg_rail).items_center().pt(12.0).gap(8.0);

    // Home / Clyde button.
    let home_btn = el().key("home-clyde").size(46.0, 46.0).radius(15.0).fill(p.blurp)
        .center()
        .child(icon_tint(&icons::CLYDE, 28.0, rune::Color::WHITE))
        .hover(p.blurp_hover).press_fill(p.blurp_hover)
        .on_press(|s: &mut State, _tx: &mut rune::Tx| {
            s.pop = if s.pop == Pop::Settings { Pop::None } else { Pop::Settings };
            s.drawer = Drawer::None;
        });
    rail = rail.child(
        el().w_full().h(46.0).child(home_btn.absolute(11.0, 0.0))
            .child(el().w(4.0).h(26.0).radius(2.0).fill(p.pill_on_dark).absolute(0.0, 10.0)),
    );
    rail = rail.child(el().w(32.0).h(2.0).radius(1.0).fill(p.divider).my(2.0));

    // Server buttons.
    for (si, srv) in s.servers.iter().enumerate() {
        let active = s.server == si;
        let total_unread: u32 = srv.channels.iter().map(|c| if c.kind == crate::ChanKind::Voice { 0 } else { c.unread }).sum();
        let ic_fill = el()
            .key(format!("srv-icon-{si}"))
            .size(46.0, 46.0)
            .radius(if active { 15.0 } else { 23.0 })
            .gradient(hx(&format!("{:06X}", srv.c1)), hx(&format!("{:06X}", srv.c2)))
            .center()
            .child(icon_tint(srv.icon, 25.0, rune::Color::WHITE))
            .hover_fill(p.blurp)
            .motion(rune::tok::motion::SNAPPY)
            .on_press(move |s: &mut State, _tx: &mut rune::Tx| s.switch_server(si));

        let mut wrap = el().w_full().h(48.0)
            .child(ic_fill.absolute(11.0, 1.0));
        let pill_h = if active { 28.0 } else if total_unread > 0 { 10.0 } else { 0.0 };
        if pill_h > 0.0 {
            wrap = wrap.child(el().w(4.0).h(pill_h).radius(2.0).fill(p.pill_on_dark).absolute(0.0, (48.0 - pill_h) * 0.5));
        }
        if total_unread > 0 && !active {
            wrap = wrap.child(badge(total_unread.min(99).to_string(), p.red).absolute(47.0, 30.0));
        }
        rail = rail.child(wrap);
    }

    // Add server & discover buttons.
    rail = rail.child(
        el().key("add-server").size(46.0, 46.0).radius(23.0).fill(p.bg_sidebar).center()
            .child(icon_tint(&icons::PLUS, 22.0, p.green))
            .hover(p.green)
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.show_toast("社区服务器邀请已复制到剪贴板 🎉", tx)),
    );
    rail = rail.child(
        el().key("explore-servers").size(46.0, 46.0).radius(23.0).fill(p.bg_sidebar).center()
            .child(icon_tint(&icons::COMPASS, 22.0, p.green))
            .on_press(|s: &mut State, tx: &mut rune::Tx| s.show_toast("探索更多公开社区 ✨", tx)),
    );

    rail = rail.child(rune::spacer());
    rail = rail.child(
        el().size(36.0, 36.0).radius(18.0).fill(p.bg_sidebar).center().mb(14.0)
            .child(icon_tint(&icons::SPARKLES, 18.0, hx("#F0B232")))
            .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::Settings)),
    );
    rail
}

pub fn channel_sidebar(s: &State, p: Palette, width: f32, is_drawer: bool) -> El {
    let srv = s.cur_server();
    let mut root = col().w(width).h_full().fill(p.bg_sidebar).shrink();

    // Server header (dropdown trigger).
    let mut hdr = row().key("server-header").w_full().h(48.0).px(13.0).center_y().justify_between()
        .border(1.0, p.border).hover_fill(p.bg_hover)
        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::ServerMenu));
    let mut title_row = row().center_y().gap(6.0).shrink();
    title_row = title_row.child(text(srv.name).font(TextStyle::new(14.5, 650.0)).color(p.text).max_lines(1));
    if srv.community {
        title_row = title_row.child(icon_tint(&icons::VERIFIED, 15.0, p.green));
    }
    hdr = hdr.child(title_row).child(icon_tint(&icons::CHEVRON_DOWN, 18.0, p.text));
    root = root.child(hdr);

    // Scrollable channel list with community banner.
    let mut list = col().w_full().gap(1.0).pt(8.0).pb(12.0);
    if srv.community {
        list = list.child(el().w_full().px(9.0).mb(4.0).child(banner_card_inner(s, p)));
    }

    // Group channels by category in first-seen order.
    let mut cats: Vec<String> = Vec::new();
    for ch in &srv.channels {
        if !cats.contains(&ch.category) { cats.push(ch.category.clone()); }
    }
    for cat in cats {
        let cat_for_add = cat.clone();
        let hdr_row = row().w_full().px(10.0).pt(12.0).pb(4.0).center_y().gap(3.0)
            .child(icon_tint(&icons::CHEVRON_DOWN, 12.0, p.text_dim))
            .child(text(cat.clone()).font(TextStyle::new(11.5, 600.0).tracking(0.5)).color(p.text_dim).grow(1.0))
            .child(
                el().size(24.0, 24.0).center()
                    .child(icon_tint(&icons::PLUS, 15.0, p.text_dim))
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| s.add_channel(cat_for_add.clone(), tx)),
            );
        list = list.child(hdr_row);

        for (ci, ch) in srv.channels.iter().enumerate().filter(|(_, c)| c.category == cat) {
            list = list.child(channel_row(s, p, ci, ch, is_drawer));
            if s.voice == Some((s.server, ci)) {
                for &mi in &[2usize, 3, 5] {
                    list = list.child(
                        row().w_full().pl(38.0).pr(14.0).py(3.0).center_y().gap(8.0)
                            .child(avatar(s, p, mi, 22.0, p.bg_sidebar, true))
                            .child(text(s.members[mi].name).font(TextStyle::new(12.0, 500.0)).color(p.text_dim)),
                    );
                }
            }
        }
    }

    root = root.child(
        list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );

    if let Some((v_si, v_ci)) = s.voice {
        let ch_name = s.servers[v_si].channels[v_ci].name.clone();
        root = root.child(voice_panel(s, p, ch_name));
    }
    root = root.child(user_panel(s, p));
    root
}

fn banner_card_inner(s: &State, p: Palette) -> El {
    let srv = s.cur_server();
    col().w_full().radius(8.0).clip_rounded(8.0).fill(p.bg_embed)
        .child(
            el().w_full().h(50.0).linear_gradient(1.1, [(0.0, hx(&format!("{:06X}", srv.c1))), (1.0, hx(&format!("{:06X}", srv.c2)))])
                .child(text(srv.short).font(TextStyle::new(18.0, 800.0).tracking(0.5)).color(mix_alpha(255, 255, 255, 0.94)).absolute(12.0, 12.0)),
        )
        .child(
            col().w_full().padding(11.0).gap(7.0)
                .child(
                    row().center_y().gap(5.0)
                        .child(icon_tint(&icons::SHIELD_CHECK, 15.0, p.green))
                        .child(text("社区服务器").font(TextStyle::new(13.0, 600.0)).color(p.text)),
                )
                .child(text("欢迎加入！和全球开发者一起构建漂亮的 GPU UI。").font(TextStyle::new(11.5, 400.0)).color(p.text_dim).wrap())
                .child(
                    col().gap(4.0).pt(2.0)
                        .child(el().w_full().h(4.0).radius(2.0).fill(p.bg_input).child(el().w(112.0).h(4.0).radius(2.0).fill(hx("#F47B7B"))))
                        .child(text("✨ 助力等级 3 · 14 次助力").font(TextStyle::new(10.5, 500.0)).color(p.text_dim)),
                ),
        )
}

fn channel_row(s: &State, p: Palette, ci: usize, ch: &ChannelRt, _is_drawer: bool) -> El {
    let active = ch.kind != crate::ChanKind::Voice && ci == s.active_channel_idx();
    let connected_voice = s.voice == Some((s.server, ci));
    let bg = if active { p.bg_active } else { p.bg_sidebar.alpha(0.0) };
    let name_c = if active { p.text } else if ch.unread > 0 { p.text_muted } else { p.text_dim };
    let icon_c = if active || connected_voice { p.text } else { p.text_dim };
    let ic = match ch.kind {
        crate::ChanKind::Voice => &icons::VOLUME,
        crate::ChanKind::Announcement => &icons::MEGAPHONE,
        crate::ChanKind::Text => &icons::HASH_BOLD,
    };

    let mut r = row().key(format!("chan-{ci}")).w_full().h(33.0).px(8.0).center_y().gap(7.0).radius(4.0)
        .fill(bg).hover_fill(p.bg_hover).press_fill(p.bg_active)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.select_channel(ci, tx))
        .child(icon_tint(ic, 18.0, icon_c))
        .child(text(ch.name.clone()).font(TextStyle::new(13.5, 500.0)).color(name_c).grow(1.0).min_w(0.0).max_lines(1));
    if connected_voice {
        r = r.child(icon_tint(&icons::PHONE, 14.0, p.green));
    } else if ch.unread > 0 && !active {
        r = r.child(badge(ch.unread.to_string(), p.red));
    }
    r
}

fn voice_panel(s: &State, p: Palette, ch_name: String) -> El {
    let speaking = s.voice_ui.speaking;
    let net = rune::network_info::status();
    let net_line = format!("{ch_name} · {}", crate::voice::machine::voice_network_summary(net));
    col().w_full().px(8.0).pt(8.0).pb(6.0).gap(6.0).fill(p.bg_user)
        .child(
            row().w_full().center_y().gap(8.0).px(4.0).key("voice-open-stage").hover_fill(p.bg_hover).radius(6.0)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.voice_ui.room_view = true)
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0).py(2.0)
                        .child(
                            row().center_y().gap(5.0)
                                .child(icon_tint(&icons::VOLUME, 14.0, p.green))
                                .child(text("语音已连接 · 点进语音房").font(TextStyle::new(12.0, 700.0)).color(p.green).max_lines(1)),
                        )
                        .child(text(net_line).font(TextStyle::new(11.5, 500.0)).color(if net.online { p.text_dim } else { p.red }).max_lines(1)),
                )
                .child(
                    el().key("sidebar-disconnect-voice").size(32.0, 32.0).radius(6.0).center()
                        .child(icon_tint(&icons::PHONE_OFF, 19.0, p.text_dim))
                        .hover_fill(p.red.alpha(0.18))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.leave_voice(tx)),
                ),
        )
        .child(
            row().w_full().px(6.0).center_y().gap(6.0)
                .child(icon_tint(if s.mic_muted { &icons::MIC_OFF } else { &icons::MIC }, 13.0, if s.mic_muted { p.red } else if speaking { p.green } else { p.text_dim }))
                .child(
                    el().grow(1.0).h(5.0).radius(2.5).fill(p.bg_composer).child(
                        el().w(if s.mic_muted { 2.0 } else { (s.voice_ui.mic_level * 160.0).clamp(2.0, 160.0) }).h(5.0).radius(2.5).fill(if speaking { p.green } else { p.blurp })
                    )
                )
                .child(text(if speaking { "说话中" } else { "真实麦" }).font(TextStyle::new(10.0, 600.0)).color(if speaking { p.green } else { p.text_dim })),
        )
        .child(
            row().w_full().gap(8.0).px(2.0)
                .child(
                    el().key("voice-panel-stage").grow(1.0).h(32.0).radius(6.0).fill(p.bg_composer).center()
                        .child(text("🎙️ 语音房").font(TextStyle::new(12.0, 600.0)).color(p.text))
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.voice_ui.room_view = true),
                )
                .child(
                    el().key("voice-panel-loopback").grow(1.0).h(32.0).radius(6.0).fill(if s.voice_ui.call_loopback() { p.green } else { p.bg_composer }).center()
                        .child(text(if s.voice_ui.call_loopback() { "🔈 回听中" } else { "🔈 回听" }).font(TextStyle::new(12.0, 600.0)).color(if s.voice_ui.call_loopback() { rune::Color::WHITE } else { p.text }))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.toggle_loopback(tx)),
                ),
        )
}

fn user_panel(s: &State, p: Palette) -> El {
    let me = &s.members[ME];
    let status_txt = if s.mic_muted { "麦克风已静音" } else { status_label(me.status) };
    row().w_full().h(52.0).px(8.0).center_y().gap(6.0).fill(p.bg_user)
        .child(
            row().grow(1.0).min_w(0.0).center_y().gap(8.0).py(4.0).radius(4.0).hover_fill(p.bg_hover)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::Profile(ME)))
                .child(avatar(s, p, ME, 32.0, p.bg_user, true))
                .child(
                    col().min_w(0.0).gap(1.0)
                        .child(text(me.name).font(TextStyle::new(12.5, 600.0)).color(p.text).max_lines(1))
                        .child(text(status_txt).font(TextStyle::new(11.0, 400.0)).color(p.text_dim).max_lines(1)),
                ),
        )
        .child(
            el().key("mic-toggle").size(30.0, 30.0).radius(5.0).center()
                .child(icon_tint(if s.mic_muted { &icons::MIC_OFF } else { &icons::MIC }, 18.0, if s.mic_muted { p.red } else { p.text_dim }))
                .hover_fill(p.bg_hover)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.set_mic_muted(!s.mic_muted, tx)),
        )
        .child(
            el().key("deafen-toggle").size(30.0, 30.0).radius(5.0).center()
                .child(icon_tint(&icons::HEADPHONES, 18.0, if s.deafened { p.red } else { p.text_dim }))
                .hover_fill(p.bg_hover)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.set_deafened(!s.deafened, tx);
                }),
        )
        .child(
            el().key("user-settings").size(30.0, 30.0).radius(5.0).center()
                .child(icon_tint(&icons::SETTINGS, 18.0, p.text_dim))
                .hover_fill(p.bg_hover)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.toggle_pop(Pop::Settings)),
        )
}

pub fn member_sidebar(s: &State, p: Palette, is_drawer: bool) -> El {
    let mut col_root = col().w(if is_drawer { 280.0 } else { 240.0 }).h_full().fill(p.bg_sidebar);
    if is_drawer {
        col_root = col_root.child(
            row().w_full().h(48.0).px(16.0).center_y().justify_between().border(1.0, p.border)
                .child(text("成员列表").font(TextStyle::new(15.0, 650.0)).color(p.text))
                .child(
                    el().size(32.0, 32.0).center().child(icon_tint(&icons::CLOSE, 18.0, p.text_dim))
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.drawer = Drawer::None),
                ),
        );
    }

    let online: Vec<usize> = (0..s.members.len()).filter(|&i| s.members[i].status != Status::Offline).collect();
    let offline: Vec<usize> = (0..s.members.len()).filter(|&i| s.members[i].status == Status::Offline).collect();

    let mut list = col().w_full().px(8.0).pb(20.0).gap(2.0);
    list = list.child(section_label(&format!("在线 — {}", online.len()), p));
    for &mi in &online {
        list = list.child(member_row(s, p, mi, false));
    }
    list = list.child(section_label(&format!("离线 — {}", offline.len()), p));
    for &mi in &offline {
        list = list.child(member_row(s, p, mi, true));
    }

    col_root.child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full())
}

fn section_label(label: &str, p: Palette) -> El {
    text(label.to_string()).font(TextStyle::new(11.0, 600.0).tracking(0.6)).color(p.text_dim).px(8.0).pt(18.0).pb(6.0)
}

fn member_row(s: &State, p: Palette, mi: usize, offline: bool) -> El {
    let m = &s.members[mi];
    let name_c = if offline { p.text_dim } else { m.role_color.map(|c| hx(&format!("{c:06X}"))).unwrap_or(p.text) };
    let mut name_row = row().center_y().gap(5.0).shrink()
        .child(text(m.name).font(TextStyle::new(13.5, 500.0)).color(name_c).max_lines(1));
    if let Some(b) = m.badge {
        name_row = name_row.child(
            el().h(15.0).px(4.0).radius(3.0).fill(p.blurp).center()
                .child(text(b).font(TextStyle::new(9.0, 700.0)).color(rune::Color::WHITE)),
        );
    }
    let right = col().grow(1.0).min_w(0.0).gap(2.0).items_start()
        .child(name_row)
        .child(text(m.activity).font(TextStyle::new(11.0, 400.0)).color(p.text_dim).max_lines(1));
    row().key(format!("member-{mi}")).w_full().h(44.0).px(8.0).center_y().gap(10.0).radius(4.0)
        .hover_fill(p.bg_hover).press_fill(p.bg_active)
        .on_press(move |s: &mut State, _tx: &mut rune::Tx| {
            s.drawer = Drawer::None;
            s.pop = Pop::Profile(mi);
        })
        .child(avatar(s, p, mi, 32.0, if offline { p.bg_sidebar } else { p.bg_sidebar }, true))
        .child(right)
}
