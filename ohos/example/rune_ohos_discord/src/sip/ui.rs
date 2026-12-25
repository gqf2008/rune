//! RuneCord SIP views:
//! - `sip_modal_layer` (`Pop::Sip`): clean dialer + quick conference + in-call panel (no account inputs).
//! - `sip_account_layer` (`Pop::SipAccount`): secondary "设置 → SIP 电话服务" account & registration page.
//! - `append_overlays`: global incoming-call banner and active-call floating pill.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, row, text, text_input};

use crate::theme::{Palette, mix_alpha};
use crate::{Pop, State, icon_tint, icons};

use super::machine::SipCallState;
use super::friendly_peer_label;

fn label(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into()).font(TextStyle::new(size, weight)).color(color)
}

fn meter_bar(frac: f32, fg: Color, track: Color, height: f32) -> El {
    let f = frac.clamp(0.0, 1.0);
    row().w_full().h(height).radius(height / 2.0).clip_rounded(height / 2.0)
        .child(el().grow(f).h(height).fill(fg))
        .child(el().grow(1.0 - f).h(height).fill(track))
}

fn chip(key: &str, text_str: &str, bg: Color, fg: Color, on: fn(&mut State, &mut rune::Tx)) -> El {
    el().key(key.to_string()).px(10.0).h(34.0).center().radius(7.0).fill(bg)
        .child(label(text_str, 12.5, 600.0, fg))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| on(s, tx))
}

fn field_row(
    key: &'static str,
    label_str: &'static str,
    value: &rune::TextEdit,
    placeholder: &'static str,
    on_edit: fn(&mut State) -> &mut rune::TextEdit,
    p: Palette,
) -> El {
    let input = text_input(value, TextStyle::new(14.0, 400.0))
        .key(key).label(label_str)
        .grow(1.0).min_w(0.0).h(40.0).px(10.0).py(8.0).radius(7.0).fill(p.bg_input)
        .color(p.text)
        .placeholder(placeholder, p.text_muted)
        .single_line()
        .on_edit(on_edit);
    row().w_full().gap(10.0).center_y()
        .child(label(label_str, 13.0, 500.0, p.text_dim).w(64.0))
        .child(input)
}

fn fmt_mm_ss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn modal_shell(
    s: &State,
    p: Palette,
    w: f32,
    h: f32,
    kb: f32,
    title: &str,
    title_key: &str,
    trailing: El,
    body: El,
    on_back: fn(&mut State, &mut rune::Tx),
) -> El {
    let _ = s;
    let cw = (w - 24.0).min(500.0);
    let top = if kb > 0.0 { 8.0 } else { 24.0 };
    let ch = (h - kb - top - 14.0).clamp(320.0, 690.0);
    let card = col().w(cw).h(ch).fill(p.bg_floating).radius(12.0).clip_rounded(12.0).border(1.0, p.divider)
        .child(
            row().w_full().h(48.0).px(14.0).center_y().gap(8.0)
                .child(
                    el().key(title_key.to_string()).h(32.0).px(6.0).center().radius(6.0).hover_fill(p.bg_hover)
                        .child(label(format!("‹ {title}"), 16.0, 700.0, p.text))
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| on_back(s, tx)),
                )
                .child(rune::spacer())
                .child(trailing)
                .child(
                    el().key("sip-close").size(32.0, 32.0).center().radius(8.0).hover_fill(p.bg_hover)
                        .child(label("×", 18.0, 600.0, p.text_dim))
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::None),
                ),
        )
        .child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    el().absolute(0.0, 0.0).w(w).h(h).key("sip-modal-scrim")
        .child(el().absolute(0.0, 0.0).w(w).h(h).fill(p.scrim))
        .child(card.absolute(((w - cw) * 0.5).max(8.0), top).modal(true, |s: &mut State| s.pop = Pop::None))
}

/// Clean dialer modal (`Pop::Sip`) — deliberately contains zero account/IP/password text inputs
/// so opening SIP never summons the IME keyboard or exposes credentials.
pub fn sip_modal_layer(s: &State, p: Palette, w: f32, h: f32, kb: f32) -> El {
    let reg_col = if s.sip.reg_ok { p.green } else { p.yellow };
    let gear = el().key("sip-open-account").size(32.0, 32.0).center().radius(8.0).hover_fill(p.bg_hover)
        .child(icon_tint(&icons::SETTINGS, 19.0, p.text_muted))
        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::SipAccount);

    let mut status = col().w_full().padding(10.0).gap(3.0).radius(8.0).fill(p.bg_input)
        .child(
            row().w_full().center_y().gap(8.0)
                .child(el().size(8.0, 8.0).radius(4.0).fill(reg_col))
                .child(label(&s.sip.reg_text, 12.5, 600.0, reg_col).grow(1.0))
                .child(label(if s.sip.speaker_on { "免提" } else { "听筒" }, 11.0, 500.0, p.text_dim)),
        );
    if !s.sip.notice.is_empty() {
        status = status.child(label(&s.sip.notice, 11.5, 500.0, p.red));
    }

    let mut b = col().w_full().px(14.0).py(8.0).gap(10.0).child(status);

    if !s.sip.cfg.is_configured() {
        b = b.child(
            el().key("sip-empty-config-btn").w_full().h(42.0).center().radius(8.0).fill(mix_alpha(88, 101, 242, 0.22))
                .border(1.0, p.blurp)
                .child(label("⚙️ 尚未配置 SIP 电话服务，点此前往设置", 12.5, 600.0, p.text))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::SipAccount),
        );
    }

    b = b
        .child(label("点对点呼叫 / 电话会议", 12.5, 700.0, p.text_dim))
        .child(
            row().w_full().gap(8.0).center_y()
                .child(
                    text_input(&s.sip.target_edit, TextStyle::new(15.0, 500.0))
                        .key("sip-target-input").label("拨打号码")
                        .grow(1.0).min_w(0.0).h(42.0).px(10.0).py(8.0).radius(7.0).fill(p.bg_input)
                        .color(p.text)
                        .placeholder("分机号 / 3000 会议室 / 9196 回声", p.text_muted)
                        .single_line()
                        .on_edit(|s: &mut State| &mut s.sip.target_edit),
                )
                .child(el().key("sip-call-btn").w(72.0).h(40.0).center().radius(7.0).fill(p.green).hover_fill(p.green.alpha(0.85))
                    .child(label("呼叫", 14.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        let target = s.sip.target_edit.text.clone();
                        s.sip_dial_target(target, tx);
                    })),
        )
        .child(
            row().w_full().gap(8.0)
                .child(chip("sip-quick-echo", "9196 回声测试", p.blurp, p.text, |s, tx| s.sip_dial_target("9196".to_string(), tx)))
                .child(chip("sip-quick-conf", "3000 电话会议", p.blurp, p.text, |s, tx| s.sip_dial_target("3000".to_string(), tx)))
                .child(chip("sip-quick-ext", "1001 分机", p.bg_input, p.text_dim, |s, tx| s.sip_dial_target("1001".to_string(), tx))),
        );

    if s.sip.call.is_busy() || matches!(s.sip.call, SipCallState::Failed { .. }) || s.sip.stats.rx_packets > 0 {
        b = b.child(call_panel(s, p));
    }

    let pad_hint = if s.sip.call.is_busy() { "通话键盘：发送 RFC 4733 DTMF 按键音" } else { "拨号键盘（点击数字填入号码）" };
    let mut pad = col().w_full().gap(5.0).child(label(pad_hint, 11.0, 400.0, p.text_muted));
    for row_chars in [[('1', "1"), ('2', "2"), ('3', "3")], [('4', "4"), ('5', "5"), ('6', "6")], [('7', "7"), ('8', "8"), ('9', "9")], [('*', "star"), ('0', "0"), ('#', "hash")]] {
        let mut r = row().w_full().gap(8.0);
        for (ch, suffix) in row_chars {
            let key = format!("sip-pad-{suffix}");
            r = r.child(
                el().key(key).grow(1.0).h(38.0).center().radius(7.0).fill(p.bg_input).hover_fill(p.bg_hover)
                    .child(label(ch.to_string(), 15.0, 600.0, p.text))
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| s.sip_pad_key(ch, tx)),
            );
        }
        pad = pad.child(r);
    }
    pad = pad.child(
        row().w_full().gap(8.0)
            .child(chip("sip-pad-back", "⌫ 退格", p.bg_input, p.text_dim, |s, _tx| s.sip_target_backspace()))
            .child(chip("sip-pad-clear", "清空号码", p.bg_input, p.text_dim, |s, _tx| s.sip_clear_target()))
            .child(if s.sip.call.is_busy() {
                chip("sip-dialpad-hangup", "挂断通话", p.red, Color::WHITE, |s: &mut State, tx| s.sip_hangup_call(tx))
            } else {
                chip("sip-dialpad-tip", "对称 RTP · Opus/G.711", p.bg_input, p.text_muted, |_s, _tx| {})
            }),
    );
    b = b.child(pad);

    modal_shell(
        s, p, w, h, kb, "SIP 电话", "sip-modal-back", gear, b,
        |s, _tx| s.pop = Pop::None,
    )
}

/// Secondary account & registration settings page (`Pop::SipAccount`).
pub fn sip_account_layer(s: &State, p: Palette, w: f32, h: f32, kb: f32) -> El {
    let reg_col = if s.sip.reg_ok { p.green } else { p.yellow };
    let reg_badge = if s.sip.cfg.register_enabled { "自动注册: 开" } else { "自动注册: 关" };
    let aa_badge = if s.sip.cfg.auto_answer { "自动接听: 开" } else { "自动接听: 关" };

    let mut b = col().w_full().px(14.0).py(10.0).gap(10.0)
        .child(
            col().w_full().padding(10.0).gap(4.0).radius(8.0).fill(p.bg_input)
                .child(label(&s.sip.reg_text, 12.5, 600.0, reg_col))
                .child(label(if s.sip.stack_info.is_empty() { "开启自动注册后，App 启动即后台注册，无需每次打开拨号页。" } else { &s.sip.stack_info }, 11.0, 400.0, p.text_muted))
                .child(label("账号密码仅保存在本机应用沙盒中。", 10.5, 400.0, p.text_dim)),
        )
        .child(label("SIP 分机与服务器设置（修改后点「保存并连接」生效）", 11.5, 600.0, p.text_muted))
        .child(field_row("sip-server-input", "服务器", &s.sip.server_edit, "FreeSWITCH 公网 IP 或域名", |s| &mut s.sip.server_edit, p))
        .child(field_row("sip-port-input", "SIP 端口", &s.sip.port_edit, "5060 (UDP)", |s| &mut s.sip.port_edit, p))
        .child(field_row("sip-user-input", "分机号", &s.sip.user_edit, "例如 1000", |s| &mut s.sip.user_edit, p))
        .child(field_row("sip-pass-input", "密码", &s.sip.pass_edit, "SIP 分机密码（本地保存）", |s| &mut s.sip.pass_edit, p))
        .child(field_row("sip-display-input", "显示名", &s.sip.display_edit, "RuneCord", |s| &mut s.sip.display_edit, p))
        .child(field_row("sip-extip-input", "公网 IP", &s.sip.external_edit, "可选：NAT 外网 IP（默认 rport 自动学习）", |s| &mut s.sip.external_edit, p))
        .child(
            row().w_full().gap(8.0)
                .child(chip("sip-reg-toggle", reg_badge, p.bg_input, p.text, |s, _tx| s.sip.cfg.register_enabled = !s.sip.cfg.register_enabled))
                .child(chip("sip-autoanswer-toggle", aa_badge, p.bg_input, p.text, |s, _tx| s.sip.cfg.auto_answer = !s.sip.cfg.auto_answer)),
        )
        .child(
            row().w_full().gap(8.0)
                .child(el().grow(1.0).key("sip-save-btn").h(38.0).center().radius(7.0).fill(p.green)
                    .child(label("保存并连接", 14.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_save_config(tx)))
                .child(el().key("sip-stop-btn").px(14.0).h(38.0).center().radius(7.0).fill(p.bg_input)
                    .child(label("断开", 13.0, 600.0, p.text_dim))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_disconnect(tx))),
        );

    if !s.sip.notice.is_empty() {
        b = b.child(label(&s.sip.notice, 11.5, 500.0, p.red));
    }

    b = b.child(crate::periph_diag::card(s, p));

    modal_shell(
        s, p, w, h, kb, "SIP 电话服务", "sip-account-back",
        el().w(1.0).h(1.0), b,
        |s, _tx| s.pop = Pop::Settings,
    )
}

fn call_panel(s: &State, p: Palette) -> El {
    let c = &s.sip.call;
    let st_col = match c {
        SipCallState::Active { .. } => p.green,
        SipCallState::Failed { .. } => p.red,
        SipCallState::IncomingRinging { .. } => p.yellow,
        _ => p.blurp,
    };
    let mut panel = col().w_full().padding(10.0).gap(7.0).radius(9.0).fill(p.bg_input).border(1.0, p.divider)
        .child(
            row().w_full().center_y()
                .child(label(c.short_status(), 14.0, 700.0, st_col).grow(1.0))
                .child(label(if s.sip.call_started_at.is_some() { fmt_mm_ss(s.sip.call_elapsed_secs) } else { String::new() }, 14.0, 600.0, p.text)),
        )
        .child(label(format!("对方：{}", friendly_peer_label(&c.peer_label())), 12.5, 500.0, p.text))
        .child(label("本端麦克风", 10.5, 400.0, p.text_muted))
        .child(meter_bar(s.sip.meter_local_pct as f32 / 100.0, p.green, p.bg_sidebar, 7.0))
        .child(label("远端声音", 10.5, 400.0, p.text_muted))
        .child(meter_bar(s.sip.meter_remote_pct as f32 / 100.0, p.blurp, p.bg_sidebar, 7.0));

    if matches!(c, SipCallState::Failed { .. }) {
        return panel;
    }
    if let Some(ch) = s.sip.last_dtmf {
        panel = panel.child(label(format!("最近收到按键：{ch}"), 11.5, 600.0, p.yellow));
    }

    if s.sip.diag_open {
        let latch_text = if s.sip.stats.latched { "对称RTP 已锁定来源" } else { "对称RTP 等待对端 RTP" };
        let target_txt = if s.sip.stats.remote_target.is_empty() { "远端媒体地址待定".to_string() } else { format!("远端 RTP {}", s.sip.stats.remote_target) };
        panel = panel
            .child(label(format!("RTP 收 {} · 发 {} · 丢 {}", s.sip.stats.rx_packets, s.sip.stats.tx_packets, s.sip.stats.lost_packets), 11.0, 400.0, p.text_dim))
            .child(label(latch_text, 11.0, 600.0, if s.sip.stats.latched { p.green } else { p.yellow }))
            .child(label(target_txt, 10.5, 400.0, p.text_muted));
    }

    if matches!(c, SipCallState::IncomingRinging { .. }) {
        panel = panel.child(
            row().w_full().gap(8.0)
                .child(el().key("sip-panel-answer-btn").grow(1.0).h(34.0).center().radius(7.0).fill(p.green)
                    .child(label("接听", 13.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_answer_call(tx)))
                .child(el().key("sip-panel-reject-btn").grow(1.0).h(34.0).center().radius(7.0).fill(p.red)
                    .child(label("拒接", 13.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_reject_call(tx))),
        );
    } else if matches!(c, SipCallState::Dialing { .. }) {
        panel = panel.child(
            row().w_full().gap(8.0)
                .child(el().key("sip-panel-cancel-btn").grow(1.0).h(34.0).center().radius(7.0).fill(p.red)
                    .child(label("取消呼叫", 13.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_hangup_call(tx))),
        );
    } else if matches!(c, SipCallState::Active { .. } | SipCallState::RingingOut { .. }) {
        let mute_txt = if s.sip.muted { "取消静音" } else { "静音" };
        let hold_txt = if s.sip.hold { "恢复送话" } else { "暂停送话" };
        let diag_txt = if s.sip.diag_open { "收起诊断" } else { "通话诊断" };
        panel = panel
            .child(
                row().w_full().gap(6.0)
                    .child(chip("sip-mute-btn", mute_txt, if s.sip.muted { p.red } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_mute(tx)))
                    .child(chip("sip-deafen-btn", if s.sip.deafened { "取消禁听" } else { "禁听" }, if s.sip.deafened { p.red } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_deafen(tx)))
                    .child(chip("sip-speaker-btn", if s.sip.speaker_on { "切听筒" } else { "切免提" }, if s.sip.speaker_on { p.blurp } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_speaker(tx)))
                    .child(el().key("sip-end-call-btn").grow(1.0).h(34.0).center().radius(7.0).fill(p.red)
                        .child(label("挂断", 13.0, 700.0, Color::WHITE))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_hangup_call(tx))),
            )
            .child(
                row().w_full().gap(8.0)
                    .child(chip("sip-hold-btn", hold_txt, if s.sip.hold { p.yellow } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_hold(tx)))
                    .child(chip("sip-diag-btn", diag_txt, if s.sip.diag_open { p.blurp } else { p.bg_sidebar }, p.text, |s, _tx| s.sip.diag_open = !s.sip.diag_open)),
            );
    }
    panel
}

/// Appends global SIP banners on top of the root column (in-call pill and incoming-call card).
pub fn append_overlays(s: &State, mut root: El, p: Palette, w: f32, _h: f32, _kb: f32) -> El {
    if s.pop == Pop::Sip || s.pop == Pop::SipAccount {
        return root;
    }
    if let SipCallState::IncomingRinging { from_uri, from_display } = &s.sip.call {
        let cw = (w - 32.0).min(380.0);
        let caller = if from_display.trim().is_empty() {
            friendly_peer_label(from_uri)
        } else {
            from_display.clone()
        };
        let card = col().w(cw).padding(14.0).gap(10.0).radius(12.0).fill(p.bg_floating).border(1.0, p.green)
            .shadow(6.0, 24.0, mix_alpha(0, 0, 0, 0.4))
            .key("sip-incoming-banner")
            .child(label(format!("📞 {caller}"), 15.0, 700.0, p.text))
            .child(label("SIP 语音来电 · 本地铃声提醒中", 12.0, 400.0, p.text_dim))
            .child(
                row().w_full().gap(10.0)
                    .child(el().key("sip-answer-btn").grow(1.0).h(40.0).center().radius(8.0).fill(p.green)
                        .child(label("接听", 14.0, 700.0, Color::WHITE))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_answer_call(tx)))
                    .child(el().key("sip-reject-btn").grow(1.0).h(40.0).center().radius(8.0).fill(p.red)
                        .child(label("拒接", 14.0, 700.0, Color::WHITE))
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_reject_call(tx))),
            );
        return root.child(card.absolute(((w - cw) * 0.5).max(16.0), 108.0).on_press(|_: &mut State, _: &mut rune::Tx| {}));
    }
    if s.sip.call.is_busy() {
        // Full-screen stages and the compact voice bar already carry voice status/controls; avoid stacking pills.
        let voice_stage_shown = s.sip.voice_room.is_some() && s.voice_ui.room_view;
        let p2p_stage_shown = s.sip.p2p_stage;
        if voice_stage_shown || p2p_stage_shown || s.voice.is_some() {
            return root;
        }
        let cw = (w - 32.0).min(360.0);
        let txt = format!("{} · {}", s.sip.call.short_status(), friendly_peer_label(&s.sip.call.peer_label()));
        let pill = row().w(cw).px(12.0).h(42.0).gap(8.0).center_y().radius(21.0).fill(p.bg_floating)
            .border(1.0, p.green)
            .shadow(4.0, 16.0, mix_alpha(0, 0, 0, 0.35))
            .child(label(txt, 12.5, 600.0, p.green).grow(1.0))
            .child(label(fmt_mm_ss(s.sip.call_elapsed_secs), 12.5, 600.0, p.text))
            .child(
                el().key("sip-pill-hangup").px(10.0).h(30.0).center().radius(15.0).fill(p.red)
                    .child(label("挂断", 11.5, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_hangup_call(tx)),
            );
        root = root.child(
            el().key("sip-active-pill").w(cw).h(42.0)
                .child(pill)
                .on_press(|s: &mut State, _tx: &mut rune::Tx| {
                    s.pop = Pop::None;
                    if let Some(room) = s.sip.voice_room {
                        s.voice = Some(room);
                        s.voice_ui.room_view = true;
                    } else {
                        s.sip.p2p_stage = true;
                    }
                })
                .absolute(((w - cw) * 0.5).max(16.0), 106.0),
        );
    }
    root
}
