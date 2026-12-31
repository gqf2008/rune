//! Login screen: QR sign-in through the embedded hub, plus the offline demo entry.

use rune::{Color, El, SurfaceFit, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, mix};
use crate::State;

pub fn view(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg).items_center().pt(54.0).pb(24.0).gap(0.0);
    root = root
        .child(
            el().size(68.0, 68.0).radius(18.0).fill(p.accent).center()
                .child(icon(&icons::CHAT, 36.0).color(Color::WHITE)),
        )
        .child(text("微信".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text).mt(12.0))
        .child(text("OpenHarmony · Rune".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.text_muted).mt(3.0));

    let mut card = col().w(320.0).min_h(330.0).mt(28.0).px(22.0).py(24.0).radius(12.0)
        .fill(p.cell_bg).border(1.0, p.border).items_center().justify_center().gap(12.0);

    let stalled = s.op_state == "succeeded" && s.recheck_left == 0;
    let failed = s.login_error.is_some() || stalled;
    let awaiting_approval = s.op_state == "awaiting_approval";
    if failed {
        let (title, detail) = if stalled {
            ("账号尚未就绪".to_string(), "登录已完成但同步未开始，请重试".to_string())
        } else {
            ("登录失败".to_string(), s.login_error.clone().unwrap_or_default())
        };
        card = card
            .child(el().size(52.0, 52.0).radius(26.0).fill(mix(250, 81, 81, 0.14)).center()
                .child(icon(&icons::CLOSE, 24.0).color(p.danger)))
            .child(text(title).font(TextStyle::new(16.5, 700.0)).color(p.text))
            .child(text(detail).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0))
            .child(primary_button("重新获取二维码", p).key("login-retry")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.retry_login(tx)));
    } else if awaiting_approval {
        card = card
            .child(el().size(52.0, 52.0).radius(26.0).fill(mix(7, 193, 96, 0.16)).center()
                .child(icon(&icons::CHECK, 26.0).color(p.accent)))
            .child(text("已扫码".to_string()).font(TextStyle::new(17.0, 700.0)).color(p.text))
            .child(text("请在手机上确认登录".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
            .child(text("确认后会自动进入微信".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted));
    } else if s.op_state == "succeeded" {
        card = card
            .child(el().size(52.0, 52.0).radius(26.0).fill(mix(7, 193, 96, 0.16)).center()
                .child(icon(&icons::CHECK, 26.0).color(p.accent)))
            .child(text("登录成功".to_string()).font(TextStyle::new(17.0, 700.0)).color(p.text))
            .child(text("正在同步会话…".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim));
    } else {
        let mut qr_box = el().size(216.0, 216.0).radius(8.0).fill(Color::WHITE).border(1.0, p.border).center();
        if let Some(img) = &s.qr {
            qr_box = qr_box.child(el().size(200.0, 200.0).pixels_fit(img.pixels(), SurfaceFit::Fit));
        } else {
            qr_box = qr_box.child(text("正在生成二维码…".to_string()).font(TextStyle::new(13.0, 500.0)).color(mix(127, 127, 127, 1.0)));
        }
        card = card
            .child(qr_box)
            .child(
                text(if s.op_id.is_some() { "使用手机微信扫一扫登录" } else { "正在连接微信服务器…" }.to_string())
                    .font(TextStyle::new(14.0, 500.0)).color(p.text),
            )
            .child(text("登录即表示同意在本机保存会话凭据".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted));
    }
    root = root.child(card);

    let can_refresh = s.op_id.is_some()
        && !awaiting_approval
        && !matches!(s.op_state.as_str(), "succeeded" | "cancelled" | "failed" | "expired" | "rejected" | "needs_login");
    if !failed && can_refresh {
        root = root.child(
            ghost_button(if s.op_state == "cancelling" { "正在刷新二维码…" } else { "刷新二维码" }, p).mt(18.0).key("login-refresh")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.retry_login(tx)),
        );
    }
    root = root.child(
        ghost_button("先体验演示界面（无需登录）", p).mt(12.0).key("login-demo")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.enter_demo(tx)),
    );
    root = root.child(rune::spacer());
    root = root.child(
        row().gap(6.0).center_y().items_center()
            .child(icon(&icons::SHIELD, 12.0).color(p.text_muted))
            .child(text("协议后端 agent-wechat · 会话与消息仅保存在本机".to_string()).font(TextStyle::new(11.0, 400.0)).color(p.text_muted)),
    );
    root
}

fn primary_button(label: &str, p: &Palette) -> El {
    el().h(40.0).px(22.0).radius(6.0).fill(p.accent).center().hover_fill(p.accent_press).press_fill(p.accent_press)
        .child(text(label.to_string()).font(TextStyle::new(14.0, 600.0)).color(Color::WHITE))
}

fn ghost_button(label: &str, p: &Palette) -> El {
    el().h(38.0).px(18.0).radius(6.0).fill(p.cell_bg).border(1.0, p.border).center().hover_fill(p.hover).press_fill(p.active)
        .child(text(label.to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text))
}
