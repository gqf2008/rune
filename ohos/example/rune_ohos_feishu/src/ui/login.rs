//! Login screen: connect to the Feishu Open Platform with an app or user token, or try the
//! offline demo.

use rune::{Align, Color, El, TextStyle, col, el, icon, row, text, text_input};

use crate::State;
use crate::icons;
use crate::theme::{Palette, mix};

pub fn view(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.cell_bg).items_center().pt(46.0).pb(22.0).gap(0.0);
    root = root
        .child(
            el().size(74.0, 74.0).radius(20.0).fill(p.accent).center()
                .child(icon(&icons::LOGO, 44.0).color(Color::WHITE)),
        )
        .child(text("飞书".to_string()).font(TextStyle::new(26.0, 700.0)).color(p.text).mt(12.0))
        .child(text("Feishu Open Platform · Rune".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.text_muted).mt(3.0));

    let mut card = col().w(326.0).mt(24.0).px(20.0).py(20.0).radius(12.0)
        .fill(p.list_bg).border(1.0, p.border).gap(10.0);

    card = card
        .child(field_label("App ID", p))
        .child(input_field(&s.login_app_id, "cli_xxxxxxxx", "login-app-id", p))
        .child(field_label("App Secret", p))
        .child(input_field(&s.login_app_secret, "应用凭证 App Secret", "login-app-secret", p))
        .child(field_label("User Access Token（可选，优先使用）", p))
        .child(input_field(&s.login_user_token, "u-xxxxxxxx（个人身份 OAuth 令牌）", "login-user-token", p))
        .child(
            text("填写 User Access Token 以个人身份调用；仅填 App ID / App Secret 时以应用（机器人）身份获取 tenant_access_token。".to_string())
                .font(TextStyle::new(11.5, 400.0)).color(p.text_muted).wrap().max_w_frac(1.0),
        )
        .child(
            row().w_full().gap(6.0).center_y()
                .child(icon(&icons::SHIELD, 12.0).color(p.text_muted))
                .child(text("服务器接口：open.feishu.cn/open-apis".to_string()).font(TextStyle::new(11.0, 400.0)).color(p.text_muted).grow(1.0).min_w(0.0)),
        );

    if let Some(err) = &s.login_error {
        card = card.child(
            row().w_full().items_start().gap(6.0).px(10.0).py(8.0).radius(6.0).fill(mix(245, 74, 69, 0.10))
                .child(icon(&icons::CLOSE, 14.0).color(p.danger).mt(1.0))
                .child(text(err.clone()).font(TextStyle::new(12.0, 500.0)).color(p.danger).wrap().grow(1.0).min_w(0.0)),
        );
    }

    let label = if s.login_busy { "正在连接飞书开放平台…" } else { "连接飞书开放平台" };
    card = card.child(
        el().w_full().h(44.0).radius(8.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
            .key("login-connect")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.connect(tx))
            .child(text(label.to_string()).font(TextStyle::new(15.5, 600.0)).color(Color::WHITE)),
    );
    root = root.child(card);

    root = root.child(
        el().w(326.0).h(42.0).mt(14.0).radius(8.0).fill(p.input_bg).hover_fill(p.active).press_fill(p.active).center()
            .key("login-demo")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.enter_demo(tx))
            .child(text("先体验演示界面（无需登录）".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
    );
    root = root.child(rune::spacer());
    root = root.child(
        text("飞书开放平台 · 消息 / 通讯录 / 云文档 / 审批 · Rune 全平台示例".to_string())
            .font(TextStyle::new(11.0, 400.0)).color(p.text_muted),
    );
    root
}

fn field_label(label: &str, p: &Palette) -> El {
    text(label.to_string()).font(TextStyle::new(12.5, 500.0)).color(p.text_dim).w_full()
}

fn input_field(edit: &rune::TextEdit, placeholder: &str, key: &'static str, p: &Palette) -> El {
    row().w_full().h(40.0).radius(7.0).fill(p.cell_bg).border(1.0, p.border).px(10.0).center_y().key(key.to_string())
        .child(
            text_input(edit, TextStyle::new(14.5, 400.0)).key(format!("{key}-input")).label(placeholder)
                .grow(1.0).min_w(0.0).h(38.0).align_y(Align::Center).color(p.text)
                .on_edit(move |st: &mut State| match key {
                    "login-app-id" => &mut st.login_app_id,
                    "login-app-secret" => &mut st.login_app_secret,
                    _ => &mut st.login_user_token,
                }),
        )
}
