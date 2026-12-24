//! RuneCord SIP / FreeSWITCH views: account & dial settings modal, global incoming-call banner
//! and active-call floating pill. Pure declarative builders over `SipUi` + `step_call_ui`.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, row, text, text_input};

use crate::theme::{Palette, mix_alpha};
use crate::{Pop, State};

use super::machine::SipCallState;

fn label(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into()).font(TextStyle::new(size, weight)).color(color)
}

fn meter_bar(frac: f32, fg: Color, track: Color, height: f32) -> El {
    let f = frac.clamp(0.0, 1.0);
    row().w_full().h(height).radius(height / 2.0).clip_rounded(height / 2.0)
        .child(el().grow(f).h(height).fill(fg))
        .child(el().grow(1.0 - f).h(height).fill(track))
}

fn chip(key: &str, text_str: &str, bg: Color, fg: Color, on: impl Fn(&mut State, &mut rune::Tx) + 'static) -> El {
    el().key(key.to_string()).px(12.0).h(34.0).center().radius(7.0).fill(bg)
        .child(label(text_str, 13.0, 600.0, fg))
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

/// Full-screen modal layer for `Pop::Sip` (keyboard-aware height, interior taps stay modal).
pub fn sip_modal_layer(s: &State, p: Palette, w: f32, h: f32, kb: f32) -> El {
    let cw = (w - 24.0).min(500.0);
    let top = if kb > 0.0 { 8.0 } else { 24.0 };
    let ch = (h - kb - top - 14.0).clamp(320.0, 690.0);
    let body = modal_body(s, p);
    let card = col().w(cw).h(ch).fill(p.bg_floating).radius(12.0).clip_rounded(12.0).border(1.0, p.divider)
        .child(
            row().w_full().h(48.0).px(14.0).center_y().gap(8.0)
                .child(label("SIP 电话 · FreeSWITCH", 16.0, 700.0, p.text).grow(1.0))
                .child(
                    el().key("sip-close").size(32.0, 32.0).center().radius(8.0).hover_fill(p.blurp)
                        .child(label("×", 18.0, 600.0, p.text_dim))
                        .on_press(|s: &mut State, _tx: &mut rune::Tx| s.pop = Pop::None),
                ),
        )
        .child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    el().absolute(0.0, 0.0).w(w).h(h).key("sip-modal-scrim")
        .child(el().absolute(0.0, 0.0).w(w).h(h).fill(p.scrim))
        .child(card.absolute(((w - cw) * 0.5).max(8.0), top).modal(true, |s: &mut State| s.pop = Pop::None))
}

fn modal_body(s: &State, p: Palette) -> El {
    let reg_col = if s.sip.reg_ok { p.green } else { p.yellow };
    let reg_badge = if s.sip.cfg.register_enabled { "自动注册: 开" } else { "自动注册: 关" };
    let aa_badge = if s.sip.cfg.auto_answer { "自动接听: 开" } else { "自动接听: 关" };
    let call_busy = s.sip.call.is_busy();

    let mut status = col().w_full().padding(8.0).gap(3.0).radius(8.0).fill(p.bg_input)
        .child(label(&s.sip.reg_text, 12.5, 600.0, reg_col));
    if !s.sip.stack_info.is_empty() {
        status = status.child(label(&s.sip.stack_info, 11.0, 400.0, p.text_muted));
    }
    if !s.sip.notice.is_empty() {
        status = status.child(label(&s.sip.notice, 11.5, 500.0, p.red));
    }

    let mut b = col().w_full().px(14.0).py(8.0).gap(8.0)
        .child(status)
        // Dial / conference first so phone users reach it without scrolling.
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
                .child(el().key("sip-call-btn").w(72.0).h(40.0).center().radius(7.0).fill(p.green)
                    .child(label("呼叫", 14.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        let target = s.sip.target_edit.text.clone();
                        s.sip_dial_target(target, tx);
                    })),
        )
        .child(
            row().w_full().gap(8.0)
                .child(chip("sip-quick-echo", "9196 回声测试", p.blurp, p.text, |s, tx| {
                    s.sip_dial_target("9196".to_string(), tx);
                }))
                .child(chip("sip-quick-conf", "3000 电话会议", p.blurp, p.text, |s, tx| {
                    s.sip_dial_target("3000".to_string(), tx);
                }))
                .child(chip("sip-quick-ext", "1001 分机", p.bg_input, p.text_dim, |s, tx| {
                    s.sip_dial_target("1001".to_string(), tx);
                })),
        );

    if call_busy || matches!(s.sip.call, SipCallState::Failed { .. }) || s.sip.stats.rx_packets > 0 {
        b = b.child(call_panel(s, p));
    }

    // DTMF dial pad
    let pad_hint = if call_busy { "通话键盘：发送 RFC 4733 DTMF 按键音" } else { "拨号键盘（点击数字填入号码）" };
    let mut pad = col().w_full().gap(5.0).child(label(pad_hint, 11.0, 400.0, p.text_muted));
    for row_chars in [[('1', "1"), ('2', "2"), ('3', "3")], [('4', "4"), ('5', "5"), ('6', "6")], [('7', "7"), ('8', "8"), ('9', "9")], [('*', "star"), ('0', "0"), ('#', "hash")]] {
        let mut r = row().w_full().gap(8.0);
        for (ch, suffix) in row_chars {
            let key = format!("sip-pad-{suffix}");
            r = r.child(
                el().key(key).grow(1.0).h(38.0).center().radius(7.0).fill(p.bg_input).hover_fill(p.blurp)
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
            .child(if call_busy {
                chip("sip-dialpad-hangup", "挂断通话", p.red, Color::WHITE, |s: &mut State, tx| s.sip_hangup_call(tx))
            } else {
                chip("sip-dialpad-tip", "对称 RTP · G.711", p.bg_input, p.text_muted, |_s, _tx| {})
            }),
    );
    b = b.child(pad);

    // Account settings below dial pad.
    b = b.child(el().w_full().h(1.0).fill(p.divider))
        .child(label("SIP 分机与服务器设置（修改后点「保存并连接」生效）", 11.5, 600.0, p.text_muted))
        .child(field_row("sip-server-input", "服务器", &s.sip.server_edit, "FreeSWITCH 公网 IP 或域名", |s| &mut s.sip.server_edit, p))
        .child(field_row("sip-port-input", "SIP 端口", &s.sip.port_edit, "5060 (UDP)", |s| &mut s.sip.port_edit, p))
        .child(field_row("sip-user-input", "分机号", &s.sip.user_edit, "例如 1000", |s| &mut s.sip.user_edit, p))
        .child(field_row("sip-pass-input", "密码", &s.sip.pass_edit, "SIP 分机密码（本地保存）", |s| &mut s.sip.pass_edit, p))
        .child(field_row("sip-display-input", "显示名", &s.sip.display_edit, "RuneCord", |s| &mut s.sip.display_edit, p))
        .child(field_row("sip-extip-input", "公网 IP", &s.sip.external_edit, "可选：NAT 外网 IP（默认 rport 自动学习）", |s| &mut s.sip.external_edit, p))
        .child(
            row().w_full().gap(8.0)
                .child(chip("sip-reg-toggle", reg_badge, p.bg_input, p.text, |s, _tx| {
                    s.sip.cfg.register_enabled = !s.sip.cfg.register_enabled;
                }))
                .child(chip("sip-autoanswer-toggle", aa_badge, p.bg_input, p.text, |s, _tx| {
                    s.sip.cfg.auto_answer = !s.sip.cfg.auto_answer;
                })),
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
    b
}

fn call_panel(s: &State, p: Palette) -> El {
    let c = &s.sip.call;
    let st_col = match c {
        SipCallState::Active { .. } => p.green,
        SipCallState::Failed { .. } => p.red,
        SipCallState::IncomingRinging { .. } => p.yellow,
        _ => p.blurp,
    };
    let latch_text = if s.sip.stats.latched { "对称RTP 已锁定来源" } else { "对称RTP 等待对端 RTP" };
    let latch_col = if s.sip.stats.latched { p.green } else { p.yellow };
    let target_txt = if s.sip.stats.remote_target.is_empty() { "远端媒体地址待定".to_string() } else { format!("远端 RTP {}", s.sip.stats.remote_target) };
    let mut panel = col().w_full().padding(10.0).gap(7.0).radius(9.0).fill(p.bg_input).border(1.0, p.divider)
        .child(
            row().w_full().center_y()
                .child(label(c.short_status(), 14.0, 700.0, st_col).grow(1.0))
                .child(label(if s.sip.call_started_at.is_some() { fmt_mm_ss(s.sip.call_elapsed_secs) } else { String::new() }, 14.0, 600.0, p.text)),
        )
        ;
    if matches!(c, SipCallState::Failed { .. }) {
        return panel;
    }
    panel = panel
        .child(label(format!("对方：{}", c.peer_label()), 12.5, 500.0, p.text))
        .child(label("本端麦克风", 10.5, 400.0, p.text_muted))
        .child(meter_bar(s.sip.meter_local_pct as f32 / 100.0, p.green, p.bg_sidebar, 7.0))
        .child(label("远端声音", 10.5, 400.0, p.text_muted))
        .child(meter_bar(s.sip.meter_remote_pct as f32 / 100.0, p.blurp, p.bg_sidebar, 7.0))
        .child(label(
            format!("RTP 收 {} · 发 {} · 丢 {}", s.sip.stats.rx_packets, s.sip.stats.tx_packets, s.sip.stats.lost_packets),
            11.0, 400.0, p.text_dim,
        ))
        .child(label(latch_text, 11.0, 600.0, latch_col))
        .child(label(target_txt, 10.5, 400.0, p.text_muted));
    if let Some(ch) = s.sip.last_dtmf {
        panel = panel.child(label(format!("最近收到按键：{ch}"), 11.5, 600.0, p.yellow));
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
        panel = panel.child(
            row().w_full().gap(8.0)
                .child(chip("sip-mute-btn", mute_txt, if s.sip.muted { p.red } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_mute(tx)))
                .child(chip("sip-hold-btn", hold_txt, if s.sip.hold { p.yellow } else { p.bg_sidebar }, p.text, |s, tx| s.sip_toggle_hold(tx)))
                .child(el().key("sip-end-call-btn").grow(1.0).h(34.0).center().radius(7.0).fill(p.red)
                    .child(label("挂断", 13.0, 700.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| s.sip_hangup_call(tx))),
        );
    }
    panel
}

/// Appends global SIP banners on top of the root column (in-call pill and incoming-call card).
pub fn append_overlays(s: &State, mut root: El, p: Palette, w: f32, _h: f32, _kb: f32) -> El {
    if s.pop == Pop::Sip {
        return root;
    }
    if let SipCallState::IncomingRinging { from_uri, from_display } = &s.sip.call {
        let cw = (w - 32.0).min(380.0);
        let name = if from_display.trim().is_empty() { from_uri } else { from_display };
        let card = col().w(cw).padding(14.0).gap(10.0).radius(12.0).fill(p.bg_floating).border(1.0, p.green)
            .shadow(6.0, 24.0, mix_alpha(0, 0, 0, 0.4))
            .key("sip-incoming-banner")
            .child(label(format!("📞 SIP 来电：{name}"), 15.0, 700.0, p.text))
            .child(label(from_uri.clone(), 12.0, 400.0, p.text_dim))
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
        let cw = (w - 32.0).min(360.0);
        let txt = format!("{} · {}", s.sip.call.short_status(), s.sip.call.peer_label());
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
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.sip_open_modal())
                .absolute(((w - cw) * 0.5).max(16.0), 106.0),
        );
    }
    root
}
