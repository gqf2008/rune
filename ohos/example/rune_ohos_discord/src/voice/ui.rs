//! Declarative Rune views for RuneCord voice: room stage, recording composer bar, voice-note
//! waveform bubbles and voice settings controls.

use rune::network_info;
use rune::{Color, Cx, El, Phase, TextStyle, col, el, row, text};

use crate::icons;
use crate::theme::{Palette, mix_alpha};
use crate::{Drawer, ME, State, avatar, icon_tint};

use super::machine::{PlaybackState, WAVE_BARS, format_duration_ms, voice_network_summary};

const REMOTE_ROOM_MEMBERS: [usize; 3] = [2, 3, 5];

fn label(text_str: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(text_str.into()).font(TextStyle::new(size, weight)).color(color)
}

/// Proportional horizontal meter using flex-grow weights (adapts to any card width).
fn meter_bar(frac: f32, fg: Color, track: Color, height: f32) -> El {
    let f = frac.clamp(0.0, 1.0);
    row().w_full().h(height).radius(height / 2.0).clip_rounded(height / 2.0)
        .child(el().grow(f).h(height).fill(fg))
        .child(el().grow(1.0 - f).h(height).fill(track))
}

fn slider_row(
    key_prefix: &str,
    title: &str,
    value_pct_label: String,
    frac: f32,
    p: Palette,
    on_frac: fn(&mut State, f32, &mut rune::Tx),
) -> El {
    let track = row().w_full().h(24.0).center_y()
        .child(meter_bar(frac, p.blurp, p.bg_input, 6.0));

    col().w_full().py(8.0).gap(4.0)
        .child(
            row().w_full().center_y().justify_between()
                .child(label(title, 13.0, 600.0, p.text))
                .child(label(value_pct_label, 12.0, 600.0, p.blurp)),
        )
        .child(
            el().w_full().h(24.0).key(format!("{key_prefix}-track")).child(track)
                .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| {
                    if d.w > 0.0 {
                        let f = (d.x / d.w).clamp(0.0, 1.0);
                        on_frac(s, f, tx);
                    }
                }),
        )
}

fn chip_button(
    key_val: &str,
    caption: &str,
    icon_el: Option<El>,
    active: bool,
    p: Palette,
    f: fn(&mut State, &mut rune::Tx),
) -> El {
    let bg = if active { p.blurp } else { p.bg_composer };
    let fg = if active { Color::WHITE } else { p.text_muted };
    let mut inner = row().center_y().gap(5.0);
    if let Some(ic) = icon_el {
        inner = inner.child(ic);
    }
    inner = inner.child(label(caption, 12.0, 600.0, fg));
    el().key(key_val.to_string())
        .grow(1.0).min_w(0.0).h(38.0).radius(7.0).fill(bg).center().hover_fill(if active { p.blurp_hover } else { p.bg_hover })
        .on_press(move |s: &mut State, tx: &mut rune::Tx| f(s, tx))
        .child(inner)
}

pub fn stage_view(s: &State, _cx: &mut Cx<State>, p: Palette, narrow: bool, kb: f32) -> El {
    if s.sip.voice_room.is_some() {
        return crate::sip::stage::voice_stage_view(s, p, narrow, kb);
    }
    let v = &s.voice_ui;
    let in_mic_test = v.is_mic_test();
    let title = if in_mic_test {
        "麦克风测试".to_string()
    } else {
        format!("🔊 {}", s.voice_channel_name())
    };
    let signal_c = if s.mic_muted || v.ptt_mode && !v.ptt_held { p.yellow } else { p.green };
    let net = network_info::status();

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
        .child(label(title, 15.5, 700.0, p.text).max_lines(1))
        .child(
            el().h(20.0).px(6.0).radius(4.0).key("voice-conn-chip")
                .fill(if net.online { mix_alpha(35, 165, 89, 0.16) } else { mix_alpha(242, 63, 67, 0.18) }).center()
                .child(label(
                    if !net.online { "网络断开" } else if in_mic_test { "回听测试" } else { "语音已连接" },
                    10.0, 700.0,
                    if net.online { signal_c } else { p.red },
                )),
        )
        .child(rune::spacer());
    if !in_mic_test {
        hdr = hdr.child(
            el().h(30.0).px(10.0).radius(6.0).center().key("voice-back-chat").hover_fill(p.bg_hover)
                .child(label("文字聊天", 12.0, 600.0, p.text_muted))
                .on_press(|s: &mut State, _tx: &mut rune::Tx| s.voice_ui.room_view = false),
        );
    }
    hdr = hdr.child(
        el().size(32.0, 32.0).radius(5.0).center().key("voice-mic-test-close").hover_fill(p.bg_hover)
            .child(icon_tint(&icons::SETTINGS, 18.0, p.text_muted))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                if in_mic_test { s.toggle_mic_test(tx); } else { s.show_toast("下方可调整麦克风音量、灵敏度与回听", tx); }
            }),
    );

    let mut root = col().key("voice-stage-root").grow(1.0).min_w(0.0).h_full().fill(p.bg_chat).child(hdr);

    // Permission denied friendly retry banner.
    if let super::machine::CallState::PermissionDenied { .. } = v.call {
        root = root.child(
            row().w_full().px(12.0).py(8.0).center_y().gap(10.0).fill(mix_alpha(242, 63, 67, 0.14))
                .child(icon_tint(&icons::MIC_OFF, 20.0, p.red))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(label("未获得麦克风权限", 13.0, 700.0, p.text))
                        .child(label("请在系统弹窗或系统设置中允许麦克风后重试", 11.5, 400.0, p.text_dim)),
                )
                .child(
                    el().h(30.0).px(10.0).radius(6.0).fill(p.red).center().key("voice-perm-retry")
                        .child(label("重新申请", 12.0, 700.0, Color::WHITE))
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            let perm = crate::voice::mic_perm_ok();
                            if in_mic_test {
                                s.run_call_event(super::machine::CallEvent::MicTestRequested { perm_granted: perm, now: tx.clock }, tx);
                            } else if let Some(room) = s.voice {
                                s.run_call_event(super::machine::CallEvent::JoinRequested { room, perm_granted: perm, now: tx.clock }, tx);
                            } else {
                                s.toggle_mic_test(tx);
                            }
                        }),
                ),
        );
    }

    if !net.online {
        root = root.child(
            row().w_full().px(12.0).py(8.0).center_y().gap(10.0).fill(mix_alpha(240, 178, 50, 0.16)).key("voice-offline-banner")
                .child(icon_tint(&icons::SIGNAL, 18.0, p.yellow))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(label("网络已断开，语音连接可能中断", 13.0, 700.0, p.text))
                        .child(label("恢复 Wi-Fi 或蜂窝数据后会自动继续", 11.5, 400.0, p.text_dim)),
                ),
        );
    }

    let mut body = col().w_full().px(if narrow { 12.0 } else { 22.0 }).pt(14.0).pb(14.0).gap(12.0);

    // Status & honesty note card.
    body = body.child(
        col().w_full().radius(10.0).fill(p.bg_sidebar).border(1.0, p.divider).padding(12.0).gap(6.0)
            .child(
                row().center_y().gap(7.0)
                    .child(icon_tint(&icons::SIGNAL, 16.0, if net.online { p.green } else { p.red }))
                    .child(label(v.engine.backend_label(), 12.5, 700.0, p.text))
                    .child(label(format!("48 kHz · 增益 {}%", v.gain_pct), 11.5, 500.0, p.text_dim)),
            )
            .child(
                row().center_y().gap(6.0).key("voice-net-status")
                    .child(label(format!("网络：{}", voice_network_summary(net)), 11.5, 600.0, if net.online { p.text_dim } else { p.red })),
            )
            .child(label(
                if narrow {
                    "真实麦克风采集 · 48 kHz；房间内其他成员为演示。"
                } else {
                    "本机麦克风为真实采集：绿色说话圈、音量条与按键发言都随你的真实声音变化。房间内的其他成员与远端通话链路为界面演示。"
                },
                11.5, 400.0, p.text_dim,
            ).wrap().w_full()),
    );

    // Participant grid (local real-mic card + simulated remote cards).
    let cols: usize = if narrow { 2 } else { 3 };
    let mut grid = col().w_full().gap(10.0);
    let mut all_cards: Vec<(usize, bool)> = vec![(ME, true)];
    for &mi in &REMOTE_ROOM_MEMBERS {
        all_cards.push((mi, false));
    }
    for chunk in all_cards.chunks(cols) {
        let mut rr = row().w_full().gap(10.0);
        for &(mi, is_me) in chunk {
            rr = rr.child(participant_card(s, p, mi, is_me));
        }
        // Fill trailing cells so grid rows stay aligned.
        for _ in chunk.len()..cols {
            rr = rr.child(el().grow(1.0).min_w(0.0));
        }
        grid = grid.child(rr);
    }
    body = body.child(grid);

    // Voice preferences card.
    body = body.child(prefs_card_inner(s, p, !narrow));

    let bottom_pad = if kb > 0.0 { kb + 8.0 } else { if narrow { 10.0 } else { 14.0 } };
    root = root.child(
        body.scroll(rune::ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full(),
    );

    let mut controls = col().w_full().px(if narrow { 10.0 } else { 18.0 }).pt(8.0).pb(bottom_pad).gap(8.0).fill(p.bg_sidebar)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.border);

    if v.ptt_mode {
        let held = v.ptt_held;
        controls = controls.child(
            el().w_full().h(46.0).radius(8.0).center().key("voice-ptt-hold")
                .fill(if held { p.green } else { p.bg_active })
                .child(label(
                    if held { "🎙️ 正在发言（松开闭麦）" } else { "按住这里说话（Push-to-Talk）" },
                    13.5, 700.0, if held { Color::WHITE } else { p.text },
                ))
                .on_drag(|s: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| match d.phase {
                    Phase::Down => s.set_ptt_held(true, tx),
                    Phase::Up => s.set_ptt_held(false, tx),
                    Phase::Move => {}
                }),
        );
    }

    let mic_on = !s.mic_muted && !(v.ptt_mode && !v.ptt_held);
    controls = controls.child(
        row().w_full().center_y().gap(8.0)
            .child(
                control_btn("voice-mic-btn", if s.mic_muted { &icons::MIC_OFF } else { &icons::MIC }, if mic_on { "麦克风开" } else { "已静音" }, if mic_on { p.blurp } else { p.red }, p, |s: &mut State, tx: &mut rune::Tx| {
                    s.set_mic_muted(!s.mic_muted, tx);
                }),
            )
            .child(
                control_btn("voice-deafen-btn", &icons::HEADPHONES, if s.deafened { "已静音耳机" } else { "耳机" }, if s.deafened { p.red } else { p.bg_active }, p, |s: &mut State, tx: &mut rune::Tx| {
                    s.set_deafened(!s.deafened, tx);
                }),
            )
            .child(
                control_btn("voice-loopback-btn", &icons::VOLUME, if v.call_loopback() { "回听中" } else { "回听" }, if v.call_loopback() { p.green } else { p.bg_active }, p, |s: &mut State, tx: &mut rune::Tx| {
                    s.toggle_loopback(tx);
                }),
            )
            .child(
                el().size(52.0, 52.0).radius(26.0).fill(p.red).center().key("voice-end-btn").hover_fill(p.red.alpha(0.85))
                    .child(icon_tint(&icons::PHONE_OFF, 24.0, Color::WHITE))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        if s.voice_ui.is_mic_test() {
                            s.toggle_mic_test(tx);
                        } else {
                            s.leave_voice(tx);
                        }
                    }),
            ),
    );
    root.child(controls)
}

fn control_btn(
    key_val: &str,
    ic: &'static rune::Icon,
    caption: &str,
    bg: Color,
    p: Palette,
    f: fn(&mut State, &mut rune::Tx),
) -> El {
    col().grow(1.0).min_w(0.0).h(52.0).radius(10.0).fill(bg).center().gap(2.0).key(key_val.to_string())
        .hover_fill(p.bg_hover)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| f(s, tx))
        .child(icon_tint(ic, 20.0, Color::WHITE))
        .child(label(caption, 10.0, 600.0, Color::WHITE))
}

fn participant_card(s: &State, p: Palette, mi: usize, is_me: bool) -> El {
    let v = &s.voice_ui;
    let m = &s.members[mi.min(s.members.len() - 1)];
    let simulated_active = !is_me && s.typing_author == Some(mi);
    let ring_on = if is_me { v.speaking } else { simulated_active };

    let avatar_box = el().size(76.0, 76.0).radius(38.0).center()
        .border(3.0, if ring_on { p.green } else { mix_alpha(255, 255, 255, 0.10) })
        .child(avatar(s, p, mi, 64.0, p.bg_embed, false));

    let name = if is_me { format!("{}（我）", m.name) } else { m.name.to_string() };
    let status_line = if is_me {
        if s.deafened { "耳机已静音".to_string() }
        else if s.mic_muted { "麦克风已静音".to_string() }
        else if v.ptt_mode { if v.ptt_held { "按键发言中".to_string() } else { "松开闭麦中".to_string() } }
        else if v.speaking { "正在说话（真实麦克风）".to_string() }
        else { "麦克风待命 · 真实采集".to_string() }
    } else if simulated_active {
        "正在发言（模拟演示）".to_string()
    } else {
        "语音演示成员".to_string()
    };

    let mic_ic = if is_me && (s.mic_muted || (v.ptt_mode && !v.ptt_held)) { &icons::MIC_OFF } else { &icons::MIC };
    let mic_c = if is_me && (s.mic_muted || s.deafened) { p.red } else { p.green };

    let mut card = col().key(if is_me { "voice-card-me".to_string() } else { format!("voice-card-{mi}") })
        .grow(1.0).min_w(0.0).radius(12.0).fill(p.bg_embed).border(1.0, p.divider).padding(12.0).items_center().gap(8.0)
        .child(avatar_box)
        .child(label(name, 13.0, 700.0, p.text).max_lines(1))
        .child(label(status_line, 10.5, 500.0, if ring_on { p.green } else { p.text_dim }).max_lines(1))
        .child(
            row().w_full().center_y().gap(6.0)
                .child(icon_tint(mic_ic, 13.0, mic_c)),
        );
    if is_me {
        let meter_c = if meter_hot(s) { p.yellow } else { p.green };
        let meter_frac = if s.mic_muted || s.deafened { 0.0 } else { ((v.mic_level - 0.004).max(0.0) * 4.5).sqrt().min(1.0) };
        card = card.child(meter_bar(meter_frac, meter_c, p.bg_input, 6.0).key("voice-live-meter"));
    } else {
        card = card.child(label("SIM", 9.0, 700.0, p.text_dim));
    }
    card
}

fn meter_hot(s: &State) -> bool {
    s.voice_ui.mic_level > 0.72
}

pub fn prefs_card(s: &State, p: Palette) -> El {
    prefs_card_inner(s, p, true)
}

fn prefs_card_inner(s: &State, p: Palette, show_loopback_chip: bool) -> El {
    let v = &s.voice_ui;
    let gain_frac = (v.gain_pct.saturating_sub(10)) as f32 / 190.0;
    let sens_frac = v.sens_pct as f32 / 100.0;
    let mut chips = row().w_full().pt(6.0).gap(8.0)
        .child(chip_button("voice-ptt-mode-btn", if v.ptt_mode { "PTT 开" } else { "按键发言" }, None, v.ptt_mode, p, |s, tx| {
            let next = !s.voice_ui.ptt_mode;
            s.set_ptt_mode(next);
            tx.wake_at(tx.clock + 0.05);
        }));
    if show_loopback_chip {
        chips = chips.child(chip_button("voice-loopback-chip", "麦克风回听", None, v.call_loopback(), p, |s, tx| s.toggle_loopback(tx)));
    }
    chips = chips
        .child(chip_button("voice-mic-test-chip", if v.is_mic_test() { "结束测试" } else { "麦克风测试" }, None, v.is_mic_test(), p, |s, tx| s.toggle_mic_test(tx)))
        .child(chip_button("voice-perm-req-btn", "权限", None, false, p, |s, tx| {
            rune::mic_permission::request();
            s.show_toast(&format!("麦克风权限：{}", s.voice_ui.permission_label()), tx);
        }));
    col().w_full().radius(12.0).fill(p.bg_sidebar).border(1.0, p.divider).padding(14.0).gap(4.0)
        .child(
            row().w_full().center_y().justify_between()
                .child(label("🎙️ 语音与麦克风设置", 13.5, 700.0, p.text))
                .child(label(format!("权限：{}", v.permission_label()), 10.5, 500.0, p.text_dim)),
        )
        .child(slider_row("voice-gain", "输入音量增益", format!("{}%", v.gain_pct), gain_frac, p, |s, f, _tx| {
            s.set_gain_pct(10 + (f * 190.0).round() as u32);
        }))
        .child(slider_row("voice-sens", "输入灵敏度（VAD 说话门限）", format!("{}%", v.sens_pct), sens_frac, p, |s, f, _tx| {
            s.set_sens_pct((f * 100.0).round() as u32);
        }))
        .child(chips)

        .child(
            row().w_full().pt(6.0).gap(8.0)
                .child(el().key("voice-sip-btn").grow(1.0).h(36.0).center().radius(7.0).fill(p.blurp)
                    .child(label("📞 SIP 电话 / FreeSWITCH 会议（P2P · 3000）", 12.5, 600.0, p.text))
                    .on_press(|s: &mut State, _tx: &mut rune::Tx| s.sip_open_modal())),
        )
}

pub fn voice_settings_extra(s: &State, p: Palette) -> El {
    prefs_card(s, p)
}

pub fn recording_composer(s: &State, p: Palette, narrow: bool, kb: f32) -> El {
    let side = if narrow { 10.0 } else { 16.0 };
    let bottom_pad = if kb > 0.0 { kb + 4.0 } else { if narrow { 10.0 } else { 16.0 } };
    let elapsed_ms = s.voice_recorder_elapsed_ms(s.voice_ui.last_poll_now);
    let ch_name = match s.voice_ui.recorder {
        super::machine::RecorderState::Recording { channel, .. } => {
            s.servers.get(channel.0).and_then(|sv| sv.channels.get(channel.1)).map(|c| c.name.clone()).unwrap_or_else(|| s.cur_channel().name.clone())
        }
        _ => s.cur_channel().name.clone(),
    };

    let mut wave = row().h(30.0).center_y().gap(2.0);
    for &b in &s.voice_ui.engine.rec_bars {
        let h = 4.0 + (b as f32 / 100.0) * 24.0;
        wave = wave.child(el().w(3.0).h(h).radius(2.0).fill(p.red));
    }

    col().w_full().px(side).pt(4.0).pb(bottom_pad)
        .child(
            row().w_full().h(56.0).px(12.0).center_y().gap(10.0).fill(p.bg_composer).radius(12.0).border(1.0, p.red.alpha(0.5))
                .child(el().size(10.0, 10.0).radius(5.0).fill(p.red).key("voice-rec-dot"))
                .child(
                    col().w(58.0).gap(1.0)
                        .child(label(format_duration_ms(elapsed_ms), 14.0, 700.0, p.text))
                        .child(label("录音中", 10.0, 600.0, p.red)),
                )
                .child(el().grow(1.0).min_w(0.0).h(32.0).center().key("voice-rec-wave").child(wave))
                .child(label(ch_name, 11.0, 500.0, p.text_dim).max_lines(1).w(if narrow { 46.0 } else { 72.0 }))
                .child(
                    el().h(36.0).px(10.0).radius(8.0).center().key("voice-rec-cancel").hover_fill(p.bg_hover)
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.cancel_voice_recording(tx))
                        .child(label("取消", 13.0, 600.0, p.red)),
                )
                .child(
                    el().size(38.0, 38.0).radius(19.0).fill(p.blurp).center().key("voice-rec-send").hover_fill(p.blurp_hover)
                        .on_press(|s: &mut State, tx: &mut rune::Tx| s.send_voice_recording(tx))
                        .child(icon_tint(&icons::SEND, 17.0, Color::WHITE)),
                ),
        )
}

pub fn voice_bubble(s: &State, p: Palette, note_id: u64, duration_ms: u64, peaks: &[u8], demo: bool, seed: u64) -> El {
    let (pos_ms, dur, is_playing) = s.voice_note_progress(note_id);
    let total_dur = if dur > 0 { dur } else { duration_ms };
    let pos_ratio = if total_dur > 0 { (pos_ms as f32 / total_dur as f32).clamp(0.0, 1.0) } else { 0.0 };
    let lit_bars = (pos_ratio * peaks.len() as f32).round() as usize;
    let active_row = matches!(s.voice_ui.playback, PlaybackState::Playing { note_id: n, .. } | PlaybackState::Paused { note_id: n, .. } if n == note_id);
    let played = s.voice_ui.is_note_played(note_id);
    let (state_txt, state_col, state_key) = if active_row && is_playing {
        ("正在播放", p.blurp, format!("voice-note-playing-{note_id}"))
    } else if active_row {
        ("已暂停", p.blurp, format!("voice-note-paused-{note_id}"))
    } else if played {
        ("✓ 已听", p.green, format!("voice-note-heard-{note_id}"))
    } else {
        ("点击播放", p.text_dim, format!("voice-note-unplayed-{note_id}"))
    };

    let play_icon: &'static rune::Icon = if is_playing { &icons::PAUSE } else { &icons::PLAY };
    let mut wave_row = row().w_full().h(34.0).center_y().gap(2.0);
    for (i, &pk) in peaks.iter().enumerate().take(WAVE_BARS) {
        let h = 5.0 + (pk as f32 / 100.0) * 27.0;
        let c = if active_row && i < lit_bars { p.blurp } else if active_row { p.blurp.alpha(0.38) } else { p.blurp.alpha(0.65) };
        wave_row = wave_row.child(el().grow(1.0).min_w(1.0).h(h).radius(2.0).fill(c));
    }

    let meta_left = if active_row {
        format!("{} / {}", format_duration_ms(pos_ms), format_duration_ms(duration_ms))
    } else {
        format!("{} · {}", format_duration_ms(duration_ms), if demo { "合成示例" } else { "真实录音" })
    };

    col().w_full().max_w(348.0).mt(4.0).radius(12.0).fill(p.bg_embed).border(1.0, p.divider).padding(12.0).gap(8.0)
        .child(
            row().w_full().center_y().gap(8.0)
                .child(label(if demo { "🎵 语音消息" } else { "🎙️ 语音消息" }, 13.0, 700.0, p.text))
                .child(rune::spacer())
                .child(label(state_txt, 11.0, 600.0, state_col).key(state_key)),
        )
        .child(
            row().w_full().center_y().gap(12.0)
                .child(
                    el().size(42.0, 42.0).radius(21.0).fill(p.blurp).center().hover_fill(p.blurp_hover)
                        .key(format!("voice-play-{note_id}"))
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.toggle_voice_note(note_id, duration_ms, demo, seed, tx);
                        })
                        .child(icon_tint(play_icon, 20.0, Color::WHITE)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(4.0)
                        .child(
                            el().w_full().h(34.0).key(format!("voice-wave-{note_id}")).child(wave_row)
                                .on_drag(move |s: &mut State, d: &mut rune::Drag, tx: &mut rune::Tx| {
                                    if d.w > 0.0 && matches!(d.phase, Phase::Down | Phase::Move | Phase::Up) {
                                        s.seek_voice_note(note_id, duration_ms, d.x / d.w, tx);
                                    }
                                }),
                        )
                        .child(label(meta_left, 11.0, 500.0, p.text_dim)),
                ),
        )
}


