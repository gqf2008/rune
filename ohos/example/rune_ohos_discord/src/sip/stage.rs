//! Discord-style voice channel stage and P2P voice call stage backed by the SIP call state.

use rune::{Color, El, TextStyle, col, el, row, text};

use crate::theme::{Palette, mix_alpha};
use crate::{Drawer, ME, State, avatar, icon_tint, icons};

use super::machine::SipCallState;
use super::{friendly_peer_label, voice_channel_sip_target};

fn label(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into()).font(TextStyle::new(size, weight)).color(color)
}

fn fmt_mm_ss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn call_status_line(s: &State) -> (String, Color) {
    match &s.sip.call {
        SipCallState::Dialing { .. } => ("正在呼叫…".to_string(), p_yellow(&s.palette())),
        SipCallState::RingingOut { .. } => ("对方振铃…".to_string(), p_yellow(&s.palette())),
        SipCallState::IncomingRinging { .. } => ("来电振铃…".to_string(), p_yellow(&s.palette())),
        SipCallState::Active { early_media_only: true, .. } => ("正在接通媒体…".to_string(), p_yellow(&s.palette())),
        SipCallState::Active { early_media_only: false, .. } => {
            (format!("通话中 · {}", fmt_mm_ss(s.sip.call_elapsed_secs)), s.palette().green)
        }
        SipCallState::Ending { .. } => ("正在挂断…".to_string(), p_yellow(&s.palette())),
        _ => ("空闲".to_string(), s.palette().text_dim),
    }
}

fn p_yellow(p: &Palette) -> Color {
    p.yellow
}

fn circle_control(
    key_val: &str,
    ic: &'static rune::Icon,
    caption: &str,
    bg: Color,
    icon_color: Color,
    p: Palette,
    f: fn(&mut State, &mut rune::Tx),
) -> El {
    col().items_center().gap(6.0)
        .child(
            el().key(key_val.to_string()).size(62.0, 62.0).radius(31.0).fill(bg).center()
                .hover_fill(p.bg_hover)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| f(s, tx))
                .child(icon_tint(ic, 25.0, icon_color)),
        )
        .child(label(caption, 11.0, 500.0, p.text_muted))
}

fn round_hangup(key_val: &str, p: Palette) -> El {
    col().items_center().gap(6.0)
        .child(
            el().key(key_val.to_string()).size(62.0, 62.0).radius(31.0).fill(p.red).center()
                .hover_fill(p.red.alpha(0.85))
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_leave_stage(tx))
                .child(icon_tint(&icons::PHONE_OFF, 26.0, Color::WHITE)),
        )
        .child(label("挂断", 11.0, 500.0, p.text_muted))
}

fn extra_panel(s: &State, p: Palette, narrow: bool) -> El {
    let mut panel = col().w_full().px(if narrow { 14.0 } else { 22.0 }).pt(8.0).gap(8.0);
    panel = panel.child(
        row().w_full().gap(8.0)
            .child(small_action("sip-menu-hold", if s.sip.hold { "恢复送话" } else { "暂停送话" }, s.sip.hold, p, |s, tx| s.sip_toggle_hold(tx)))
            .child(small_action("sip-menu-diag", if s.sip.diag_open { "收起诊断" } else { "通话诊断" }, s.sip.diag_open, p, |s, _tx| s.sip.diag_open = !s.sip.diag_open))
            .child(small_action("sip-menu-dtmf-open", "按键音", false, p, |s, tx| {
                let ch = '5';
                s.sip_pad_key(ch, tx);
            })),
    );
    // Compact DTMF strip (two rows of 6 keys).
    for row_keys in [[ '1', '2', '3', '4', '5', '6' ], [ '7', '8', '9', '*', '0', '#' ]] {
        let mut rr = row().w_full().gap(6.0);
        for ch in row_keys {
            let key = format!("sip-stage-dtmf-{ch}");
            rr = rr.child(
                el().key(key).grow(1.0).min_w(0.0).h(34.0).center().radius(6.0).fill(p.bg_input).hover_fill(p.bg_hover)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| s.sip_pad_key(ch, tx))
                    .child(label(ch.to_string(), 13.0, 600.0, p.text)),
            );
        }
        panel = panel.child(rr);
    }
    if s.sip.hold {
        panel = panel.child(label("当前为暂停送话（SIP Hold）：对端听不到你的声音", 10.5, 400.0, p.yellow));
    }
    if s.sip.diag_open {
        let latch = if s.sip.stats.latched { "已锁定对称来源" } else { "等待来源锁定" };
        panel = panel.child(
            col().w_full().padding(10.0).gap(4.0).radius(8.0).fill(p.bg_sidebar).border(1.0, p.divider)
                .child(label(format!("RTP 收 {} · 发 {} · 丢 {}", s.sip.stats.rx_packets, s.sip.stats.tx_packets, s.sip.stats.lost_packets), 11.5, 500.0, p.text))
                .child(label(format!("对称 RTP：{} · 远端 {}", latch, s.sip.stats.remote_target), 11.0, 400.0, p.text_dim)),
        );
    }
    panel
}

fn small_action(key_val: &str, caption: &str, active: bool, p: Palette, f: fn(&mut State, &mut rune::Tx)) -> El {
    el().key(key_val.to_string()).grow(1.0).min_w(0.0).h(34.0).center().radius(7.0)
        .fill(if active { p.blurp } else { p.bg_input }).hover_fill(p.bg_hover)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| f(s, tx))
        .child(label(caption, 11.5, 600.0, if active { Color::WHITE } else { p.text }))
}

fn initial_avatar(label_str: &str, size: f32, color: Color, ring: Color, ring_w: f32) -> El {
    let ch: String = label_str.chars().take(1).collect();
    el().size(size, size).radius(size * 0.5).fill(color).center()
        .border(ring_w, ring)
        .child(label(if ch.is_empty() { "?".to_string() } else { ch }, size * 0.38, 700.0, Color::WHITE))
}

fn round_dialer_bar(s: &State, p: Palette, center_gap: f32) -> El {
    let mic_muted = s.sip.muted || s.sip.deafened;
    let mute_bg = if mic_muted { p.red } else { p.bg_input };
    let deaf_bg = if s.sip.deafened { p.red } else { p.bg_input };
    let spk_bg = if s.sip.speaker_on { p.blurp } else { p.bg_input };
    row().w_full().center_y().justify_center().gap(center_gap)
        .child(circle_control(
            "sip-stage-mute",
            if mic_muted { &icons::MIC_OFF } else { &icons::MIC },
            if mic_muted { "已静音" } else { "静音" },
            mute_bg, Color::WHITE, p,
            |s, tx| s.sip_toggle_mute(tx),
        ))
        .child(circle_control(
            "sip-stage-deafen",
            &icons::HEADPHONES,
            if s.sip.deafened { "已禁听" } else { "Deafen" },
            deaf_bg, if s.sip.deafened { Color::WHITE } else { p.text }, p,
            |s, tx| s.sip_toggle_deafen(tx),
        ))
        .child(circle_control(
            "sip-stage-speaker",
            &icons::VOLUME,
            if s.sip.speaker_on { "免提" } else { "听筒" },
            spk_bg, Color::WHITE, p,
            |s, tx| s.sip_toggle_speaker(tx),
        ))
        .child(circle_control(
            "sip-stage-more",
            &icons::SETTINGS,
            if s.sip.hold_menu_open { "收起" } else { "更多" },
            if s.sip.hold_menu_open { p.blurp } else { p.bg_input }, Color::WHITE, p,
            |s, _tx| { s.sip.hold_menu_open = !s.sip.hold_menu_open; },
        ))
        .child(round_hangup("sip-stage-leave", p))
}

/// Voice channel stage: local user card + FreeSWITCH conference mix card (one mixed RTP stream).
pub fn voice_stage_view(s: &State, p: Palette, narrow: bool, kb: f32) -> El {
    let room = s.sip.voice_room.or(s.voice);
    let channel_name = room
        .and_then(|(si, ci)| s.servers.get(si).and_then(|srv| srv.channels.get(ci)))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| s.voice_channel_name());
    let target = room
        .and_then(|(si, ci)| s.servers.get(si).and_then(|srv| srv.channels.get(ci)))
        .map(|c| voice_channel_sip_target(&c.id))
        .unwrap_or_else(|| "3000".to_string());
    let is_conf = target == "3000";
    let (status_txt, status_col) = call_status_line(s);
    let net = rune::network_info::status();

    let mut hdr = row().w_full().h(50.0).px(if narrow { 8.0 } else { 14.0 }).center_y().gap(8.0)
        .fill(p.bg_chat).border_sides([0.0, 0.0, 1.0, 0.0], p.border);
    if narrow {
        hdr = hdr.child(
            el().size(32.0, 32.0).radius(5.0).center().key("voice-stage-drawer").hover_fill(p.bg_hover)
                .child(icon_tint(&icons::MENU, 21.0, p.text_muted))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.drawer = Drawer::Nav),
        );
    }
    hdr = hdr.child(icon_tint(&icons::VOLUME, 20.0, p.green))
        .child(label(&channel_name, 15.5, 700.0, p.text).max_lines(1))
        .child(
            el().h(20.0).px(6.0).radius(4.0).key("voice-conn-chip")
                .fill(if net.online { mix_alpha(35, 165, 89, 0.16) } else { mix_alpha(242, 63, 67, 0.18) }).center()
                .child(label(
                    if !net.online {
                        "网络断开"
                    } else if matches!(s.sip.call, SipCallState::Active { early_media_only: false, .. }) {
                        "语音已连接"
                    } else {
                        "连接中"
                    },
                    10.0, 700.0,
                    if net.online { status_col } else { p.red },
                )),
        )
        .child(rune::spacer())
        .child(
            el().h(30.0).px(10.0).radius(6.0).center().key("voice-back-chat").hover_fill(p.bg_hover)
                .child(label("文字聊天", 12.0, 600.0, p.text_muted))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.voice_ui.room_view = false),
        )
        .child(
            el().size(32.0, 32.0).radius(5.0).center().key("sip-stage-settings").hover_fill(p.bg_hover)
                .child(icon_tint(&icons::SETTINGS, 18.0, p.text_muted))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.sip_open_modal()),
        );

    let me_off = s.sip.muted || s.sip.deafened;
    let me_speaking = !me_off && s.sip.meter_local_pct > 10;
    let remote_speaking = !s.sip.deafened && s.sip.meter_remote_pct > 6;
    let peer_label = if is_conf { "电话会议室".to_string() } else { friendly_peer_label(&s.sip.call.peer_label()) };

    let me_card = col().key("voice-card-me").grow(1.0).min_w(0.0).padding(18.0).radius(14.0).fill(p.bg_embed).border(1.0, p.divider)
        .items_center().gap(10.0)
        .child(
            el().size(100.0, 100.0).radius(50.0).center()
                .border(3.0, if me_speaking { p.green } else { mix_alpha(255, 255, 255, 0.10) })
                .child(avatar(s, p, ME, 88.0, p.bg_embed, false)),
        )
        .child(label(format!("{}（我）", s.members[ME].name), 14.0, 700.0, p.text))
        .child(label(if me_off { if s.sip.deafened { "禁听中" } else { "已静音" } } else if me_speaking { "正在说话" } else { "麦克风待命" }, 11.5, 500.0, if me_speaking { p.green } else { p.text_dim }))
        .child(icon_tint(if me_off { &icons::MIC_OFF } else { &icons::MIC }, 15.0, if me_off { p.red } else { p.green }));

    let remote_ring = if remote_speaking { p.green } else { mix_alpha(255, 255, 255, 0.10) };
    let remote_title = if is_conf { format!("{peer_label}（混音）") } else { peer_label.clone() };
    let remote_sub = if s.sip.deafened {
        "已禁听远端声音".to_string()
    } else if remote_speaking {
        "远端正在发言".to_string()
    } else {
        status_txt.clone()
    };
    let remote_card = col().key("sip-card-remote").grow(1.0).min_w(0.0).padding(18.0).radius(14.0).fill(p.bg_embed).border(1.0, p.divider)
        .items_center().gap(10.0)
        .child(initial_avatar(if is_conf { "会" } else { &peer_label }, 88.0, p.blurp, remote_ring, 3.0))
        .child(label(remote_title, 14.0, 700.0, p.text).max_lines(1))
        .child(label(remote_sub, 11.5, 500.0, if remote_speaking { p.green } else { p.text_dim }).max_lines(1))
        .child(icon_tint(&icons::VOLUME, 15.0, if s.sip.deafened { p.red } else { p.blurp }));

    let mut body = col().w_full().px(if narrow { 12.0 } else { 22.0 }).pt(14.0).pb(14.0).gap(14.0);
    if !net.online {
        body = body.child(
            row().w_full().px(12.0).py(8.0).center_y().gap(10.0).radius(8.0).fill(mix_alpha(240, 178, 50, 0.16)).key("voice-offline-banner")
                .child(icon_tint(&icons::SIGNAL, 18.0, p.yellow))
                .child(label("网络已断开，语音连接可能中断", 13.0, 700.0, p.text).grow(1.0)),
        );
    }
    body = body.child(
        col().w_full().radius(10.0).fill(p.bg_sidebar).border(1.0, p.divider).padding(12.0).gap(4.0)
            .child(
                row().w_full().center_y()
                    .child(label(status_txt, 13.5, 700.0, status_col).grow(1.0))
                    .child(label(if s.sip.speaker_on { "外放扬声器" } else { "听筒模式" }, 11.0, 500.0, p.text_dim)),
            )
            .child(
                row().center_y().gap(6.0).key("voice-net-status")
                    .child(icon_tint(&icons::SIGNAL, 13.0, if net.online { p.green } else { p.red }))
                    .child(label(format!("网络：{}", crate::voice::machine::voice_network_summary(net)), 11.5, 600.0, if net.online { p.text_dim } else { p.red })),
            )
            .child(label(if is_conf { "FreeSWITCH 会议室混音接入（单路混音流，不展示逐人名单）" } else { "SIP 点对点语音 · 对称 RTP" }, 11.0, 400.0, p.text_muted)),
    )
    .child(row().w_full().gap(10.0).child(me_card).child(remote_card));

    if s.sip.last_dtmf.is_some() {
        body = body.child(label(format!("对方按键：{}", s.sip.last_dtmf.unwrap_or(' ')), 11.5, 600.0, p.yellow));
    }

    let bottom_pad = if kb > 0.0 { kb + 8.0 } else if narrow { 12.0 } else { 16.0 };
    let mut root = col().key("voice-stage-root").grow(1.0).min_w(0.0).h_full().fill(p.bg_chat).child(hdr);
    root = root.child(body.scroll(rune::ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    if s.sip.hold_menu_open {
        root = root.child(extra_panel(s, p, narrow).fill(p.bg_sidebar));
    }
    root = root.child(
        el().w_full().pt(12.0).pb(bottom_pad).fill(p.bg_sidebar)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
            .child(round_dialer_bar(s, p, if narrow { 10.0 } else { 22.0 })),
    );
    root
}

/// Full-screen Discord-style P2P voice call page (large avatar, name, status, round icon bar).
pub fn p2p_stage_view(s: &State, p: Palette, narrow: bool, kb: f32) -> El {
    let raw_peer = s.sip.call.peer_label();
    let peer = friendly_peer_label(&raw_peer);
    let (status_txt, status_col) = call_status_line(s);
    let remote_speaking = !s.sip.deafened && s.sip.meter_remote_pct > 6;

    let hdr = row().w_full().h(52.0).px(10.0).center_y().gap(8.0)
        .child(
            el().key("sip-p2p-minimize").h(32.0).px(10.0).center().radius(7.0).hover_fill(p.bg_hover)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.sip.p2p_stage = false)
                .child(label("最小化", 12.0, 600.0, p.text_muted)),
        )
        .child(label("语音通话", 14.0, 600.0, p.text_dim))
        .child(rune::spacer())
        .child(
            el().size(34.0, 34.0).center().radius(8.0).key("sip-p2p-settings").hover_fill(p.bg_hover)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.sip_open_modal())
                .child(icon_tint(&icons::SETTINGS, 19.0, p.text_muted)),
        );

    let ring = if matches!(s.sip.call, SipCallState::Active { early_media_only: false, .. }) {
        if remote_speaking { p.green } else { mix_alpha(35, 165, 89, 0.45) }
    } else {
        p.blurp
    };
    let mid = col().w_full().grow(1.0).min_h(0.0).items_center().justify_center().gap(14.0)
        .child(initial_avatar(&peer, 148.0, p.blurp, ring, 4.0))
        .child(label(&peer, 26.0, 700.0, p.text).max_lines(1))
        .child(label(&status_txt, 14.5, 600.0, status_col))
        .child(label(if s.sip.deafened { "禁听已开启：听不到对方，对方也听不到你" } else if s.sip.speaker_on { "免提外放中" } else { "听筒模式" }, 12.0, 400.0, p.text_muted));

    let mut root = col().key("sip-p2p-stage").grow(1.0).min_w(0.0).h_full().fill(p.bg_chat).child(hdr).child(mid);
    if s.sip.hold_menu_open {
        root = root.child(extra_panel(s, p, narrow).fill(p.bg_chat));
    }
    let bottom_pad = if kb > 0.0 { kb + 10.0 } else if narrow { 28.0 } else { 30.0 };
    root = root.child(
        el().w_full().pt(12.0).pb(bottom_pad).fill(p.bg_chat)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
            .child(round_dialer_bar(s, p, if narrow { 10.0 } else { 18.0 })),
    );
    root
}
