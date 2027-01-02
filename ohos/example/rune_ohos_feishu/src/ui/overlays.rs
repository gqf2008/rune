//! Full-screen overlays: voice/video call (real mic loopback + live camera preview) and image viewer.

use rune::{Color, El, SurfaceFit, TextStyle, col, el, icon, row, text};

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
    let camera_live = call.video && s.call_camera.is_some();
    let mut bg = el().absolute(0.0, 0.0).w(w).h(h).fill(hx("#1B1B1B"));
    if camera_live {
        if let Some(cam) = &s.call_camera {
            bg = el().absolute(0.0, 0.0).w(w).h(h).fill(hx("#000000"))
                .child(el().w_full().h_full().native_surface(cam.surface(), SurfaceFit::Fill));
        }
    }
    let subtitle = if call.video {
        if camera_live {
            "视频通话 · 实时摄像头".to_string()
        } else if let Some(err) = &s.call_camera_failed {
            format!("视频通话 · {err}")
        } else {
            "视频通话 · 正在打开摄像头…".to_string()
        }
    } else {
        "语音通话 · 实时麦克风采集中".to_string()
    };
    let level = if s.mock.call_muted { 0.0 } else { s.call_mic_level.clamp(0.0, 1.0) };
    let mut info = col().w_full().items_center();
    if camera_live {
        info = info.child(el().pt(46.0))
            .child(text(call.name.clone()).font(TextStyle::new(25.0, 600.0)).color(Color::WHITE))
            .child(el().h(6.0))
            .child(text(status.clone()).font(TextStyle::new(15.0, 400.0)).color(mix(255, 255, 255, 0.85)));
    } else {
        info = info.child(el().pt(70.0))
            .child(avatar(&call.thread, &call.name, 104.0, 12.0))
            .child(el().h(18.0))
            .child(text(call.name.clone()).font(TextStyle::new(25.0, 600.0)).color(Color::WHITE))
            .child(el().h(8.0))
            .child(text(status.clone()).font(TextStyle::new(15.0, 400.0)).color(mix(255, 255, 255, 0.72)));
    }
    info = info.child(el().h(8.0))
        .child(text(subtitle).font(TextStyle::new(12.0, 400.0)).color(mix(255, 255, 255, 0.55)));
    if let Some(err) = &s.call_audio_error {
        info = info.child(el().h(4.0))
            .child(text(format!("音频：{err}")).font(TextStyle::new(11.0, 400.0)).color(mix(250, 81, 81, 0.9)));
    }
    info = info.child(el().h(10.0))
        .child(
            el().w(160.0).h(5.0).radius(2.5).fill(mix(255, 255, 255, 0.2))
                .child(el().w((160.0 * level.max(0.04)).min(160.0)).h(5.0).radius(2.5).fill(hx("#07C160"))),
        );
    let body = col().w_full().h_full().items_center()
        .child(info)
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
    col().absolute(0.0, 0.0).w(w).h(h).key("call-overlay").child(bg).child(body)
}

pub fn image_viewer(s: &State, w: f32, h: f32, msg_id: &str) -> El {
    let msg = s.messages.iter().find(|m| m.id == msg_id);
    let (caption, kind) = match msg {
        Some(m) => (m.body.clone(), m.kind.clone()),
        None => (String::new(), crate::model::MsgKind::Image),
    };
    let (c1, c2) = avatar_colors(msg_id);
    let card_w = (w - 64.0).max(120.0);
    let card_h = if kind == crate::model::MsgKind::Video { card_w * 0.62 } else { card_w * 0.86 };
    let picture = if kind == crate::model::MsgKind::Image {
        s.images.get(msg_id).map(|img| {
            el().w(card_w).h(card_h).radius(10.0).clip_rounded(10.0).key("viewer-pixels")
                .child(el().w_full().h_full().pixels_fit(img.pixels(), SurfaceFit::Fit))
        })
    } else {
        None
    };
    let mut body = col().w_full().h_full().items_center().justify_center().gap(18.0)
        .child(picture.unwrap_or_else(|| {
            el().w(card_w).h(card_h).radius(10.0).clip_rounded(10.0).linear_gradient(0.8, [(0.0, c1), (1.0, c2)]).center()
                .child(icon(if kind == crate::model::MsgKind::Video { &icons::PLAY } else { &icons::IMAGE }, 64.0).color(mix(255, 255, 255, 0.88)))
        }));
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
