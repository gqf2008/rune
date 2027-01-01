//! Full-screen overlays for the demo: simulated voice/video call and image viewer.

use rune::{Color, El, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::theme::{Palette, avatar_colors, hx, mix};
use crate::ui::common::avatar;

pub fn call_overlay(s: &State, _p: &Palette, w: f32, h: f32) -> El {
    let Some(call) = s.mock.call.as_ref() else {
        return el().size(0.0, 0.0);
    };
    let status = if call.connected_at.is_some() {
        format!("通话中 {:02}:{:02}", call.elapsed / 60, call.elapsed % 60)
    } else {
        "正在呼叫…".to_string()
    };
    let btn_bg = mix(255, 255, 255, 0.14);
    let round = |ic: &'static rune::Icon, active: bool, bg: Color, key: &str| -> El {
        el().size(64.0, 64.0).radius(32.0).fill(bg).center().key(key.to_string())
            .child(icon(ic, 28.0).color(if active { Color::WHITE } else { mix(255, 255, 255, 0.92) }))
    };
    let body = col().w_full().h_full().items_center()
        .child(el().pt(70.0))
        .child(avatar(&call.thread, &call.name, 104.0, 12.0))
        .child(el().h(18.0))
        .child(text(call.name.clone()).font(TextStyle::new(25.0, 600.0)).color(Color::WHITE))
        .child(el().h(8.0))
        .child(text(status).font(TextStyle::new(15.0, 400.0)).color(mix(255, 255, 255, 0.72)))
        .child(el().h(6.0))
        .child(text(if call.video { "视频通话（演示）" } else { "语音通话（演示）" }.to_string()).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.45)))
        .child(el().grow(1.0))
        .child(
            row().w_full().justify_center().items_center().gap(34.0).pb(74.0)
                .child(
                    col().items_center().gap(8.0)
                        .child(
                            round(&icons::MIC, s.mock.call_muted, if s.mock.call_muted { mix(250, 81, 81, 0.92) } else { btn_bg }, "call-mute")
                                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                    st.mock.call_muted = !st.mock.call_muted;
                                    tx.wake_after(std::time::Duration::from_millis(40));
                                }),
                        )
                        .child(text(if s.mock.call_muted { "取消静音" } else { "静音" }.to_string()).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.75))),
                )
                .child(
                    col().items_center().gap(8.0)
                        .child(
                            round(&icons::PLAY, s.mock.call_speaker, if s.mock.call_speaker { mix(7, 193, 96, 0.95) } else { btn_bg }, "call-speaker")
                                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                    st.mock.call_speaker = !st.mock.call_speaker;
                                    tx.wake_after(std::time::Duration::from_millis(40));
                                }),
                        )
                        .child(text("扬声器".to_string()).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.75))),
                )
                .child(
                    col().items_center().gap(8.0)
                        .child(round(&icons::CLOSE, true, hx("#FA5151"), "call-hangup")
                            .on_press(|st: &mut State, tx: &mut rune::Tx| st.hangup(tx)))
                        .child(text("挂断".to_string()).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.75))),
                ),
        );
    col().absolute(0.0, 0.0).w(w).h(h).fill(hx("#1B1B1B")).key("call-overlay").child(body)
}

pub fn image_viewer(s: &State, w: f32, h: f32, msg_id: &str) -> El {
    let msg = s.messages.iter().find(|m| m.id == msg_id);
    let (caption, kind) = match msg {
        Some(m) => (m.body.clone(), m.kind.clone()),
        None => (String::new(), crate::backend::MsgKind::Image),
    };
    let (c1, c2) = avatar_colors(msg_id);
    let card_w = (w - 64.0).max(120.0);
    let card_h = if kind == crate::backend::MsgKind::Video { card_w * 0.62 } else { card_w * 0.86 };
    let mut body = col().w_full().h_full().items_center().justify_center().gap(18.0)
        .child(
            el().w(card_w).h(card_h).radius(10.0).clip_rounded(10.0).linear_gradient(0.8, [(0.0, c1), (1.0, c2)]).center()
                .child(icon(if kind == crate::backend::MsgKind::Video { &icons::PLAY } else { &icons::IMAGE }, 64.0).color(mix(255, 255, 255, 0.88))),
        );
    if !caption.is_empty() {
        body = body.child(
            text(caption).font(TextStyle::new(15.0, 500.0)).color(Color::WHITE).wrap().max_w(card_w),
        );
    }
    body = body.child(text("点击任意处关闭".to_string()).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.55)));
    el().absolute(0.0, 0.0).w(w).h(h).fill(mix(8, 8, 8, 0.96)).key("image-viewer")
        .on_background_press(|st: &mut State, tx: &mut rune::Tx| {
            st.mock.view_image = None;
            tx.wake_after(std::time::Duration::from_millis(40));
        })
        .child(body)
}
