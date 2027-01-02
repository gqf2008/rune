//! Login screen: pick a saved bot, connect a new bot with App ID / App Secret, complete a
//! Feishu OAuth authorization login, or try the offline demo.

use rune::{Align, Color, El, ScrollSpec, TextStyle, col, el, icon, row, text, text_input};

use crate::State;
use crate::icons;
use crate::theme::{Palette, mix};
use crate::ui::common::{avatar, unread_badge};

pub fn view(s: &State, p: &Palette) -> El {
    if !s.accounts.is_empty() && !s.login_show_add {
        return chooser_view(s, p);
    }
    form_view(s, p)
}

fn chooser_view(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().items_center().pt(40.0).pb(28.0).gap(0.0);
    root = root
        .child(
            el().size(70.0, 70.0).radius(18.0).fill(p.accent).center()
                .child(icon(&icons::LOGO, 40.0).color(Color::WHITE)),
        )
        .child(text("飞书".to_string()).font(TextStyle::new(26.0, 700.0)).color(p.text).mt(12.0))
        .child(text("选择要登录的机器人".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).mt(4.0));

    let mut card = col().w(326.0).mt(22.0).radius(12.0).fill(p.list_bg).border(1.0, p.border).py(4.0);
    for (i, acc) in s.accounts.iter().enumerate() {
        if i > 0 {
            card = card.child(el().w_full().h(0.5).fill(p.border));
        }
        let key = acc.key.clone();
        let active = s.active_key == acc.key;
        let mode = if acc.is_oauth() { "个人身份 · OAuth" } else { "应用身份 · Bot" };
        card = card.child(
            row().w_full().h(62.0).px(12.0).center_y().gap(10.0).key(format!("chooser-{i}"))
                .hover_fill(p.hover).press_fill(p.cell_press)
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.choose_account(&key, tx))
                .child(avatar(&acc.key, &acc.name, 40.0, 10.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(
                            row().items_center().gap(6.0)
                                .child(text(acc.name.clone()).font(TextStyle::new(15.5, 600.0)).color(p.text).max_lines(1))
                                .child(if active {
                                    el().px(5.0).py(1.5).radius(3.0).fill(mix(0, 179, 101, 0.14))
                                        .child(text("当前".to_string()).font(TextStyle::new(9.5, 600.0)).color(p.accent))
                                } else { el().size(0.0, 0.0) }),
                        )
                        .child(text(format!("{mode} · {}", acc.app_id)).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(unread_badge_opt(acc.unread, p))
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        );
    }
    root = root.child(card);

    if let Some(err) = &s.login_error {
        root = root.child(
            row().w(326.0).mt(10.0).items_start().gap(6.0).px(10.0).py(8.0).radius(6.0).fill(mix(245, 74, 69, 0.10))
                .child(icon(&icons::CLOSE, 14.0).color(p.danger).mt(1.0))
                .child(text(err.clone()).font(TextStyle::new(12.0, 500.0)).color(p.danger).wrap().grow(1.0).min_w(0.0)),
        );
    }
    if s.login_busy {
        root = root.child(text("正在连接所选机器人…".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.accent).mt(12.0));
    }
    root = root.child(
        el().w(326.0).h(42.0).mt(14.0).radius(8.0).fill(p.input_bg).hover_fill(p.active).press_fill(p.active).center()
            .key("chooser-add")
            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                st.login_error = None;
                st.login_show_add = true;
                tx.wake_after(std::time::Duration::from_millis(30));
            })
            .child(text("添加 / 授权新 bot".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
    );
    root = root.child(
        el().w(326.0).h(42.0).mt(10.0).radius(8.0).fill(p.input_bg).hover_fill(p.active).press_fill(p.active).center()
            .key("login-demo")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.enter_demo(tx))
            .child(text("先体验演示界面（无需登录）".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
    );
    root = root.child(el().h(20.0)).child(
        text("飞书开放平台 · 消息 / 通讯录 / 云文档 / 审批 · Rune 全平台示例".to_string())
            .font(TextStyle::new(11.0, 400.0)).color(p.text_muted),
    );
    col().w_full().h_full().fill(p.cell_bg).key("login-shell")
        .child(root.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full())
}

fn unread_badge_opt(n: u32, p: &Palette) -> El {
    if n > 0 {
        unread_badge(n, p)
    } else {
        el().size(0.0, 0.0)
    }
}

fn form_view(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().items_center().pt(40.0).pb(28.0).gap(0.0);
    root = root
        .child(
            el().size(70.0, 70.0).radius(18.0).fill(p.accent).center()
                .child(icon(&icons::LOGO, 40.0)).color(Color::WHITE),
        )
        .child(text("飞书".to_string()).font(TextStyle::new(26.0, 700.0)).color(p.text).mt(12.0))
        .child(text("Feishu Open Platform · Rune".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.text_muted).mt(3.0));

    let mut card = col().w(326.0).mt(20.0).px(20.0).py(18.0).radius(12.0)
        .fill(p.list_bg).border(1.0, p.border).gap(9.0);

    card = card
        .child(field_label("App ID", p))
        .child(input_field(&s.login_app_id, "cli_xxxxxxxx", "login-app-id", p))
        .child(field_label("App Secret", p))
        .child(input_field(&s.login_app_secret, "应用凭证 App Secret", "login-app-secret", p))
        .child(field_label("User Access Token（可选）", p))
        .child(input_field(&s.login_user_token, "u-xxxxxxxx（个人身份令牌，可留空）", "login-user-token", p));

    if let Some(err) = &s.login_error {
        card = card.child(
            row().w_full().items_start().gap(6.0).px(10.0).py(8.0).radius(6.0).fill(mix(245, 74, 69, 0.10))
                .child(icon(&icons::CLOSE, 14.0).color(p.danger).mt(1.0))
                .child(text(err.clone()).font(TextStyle::new(12.0, 500.0)).color(p.danger).wrap().grow(1.0).min_w(0.0)),
        );
    }

    let label = if s.login_busy { "正在连接飞书开放平台…" } else { "连接飞书开放平台（Bot）" };
    card = card.child(
        el().w_full().h(44.0).radius(8.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
            .key("login-connect")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.connect(tx))
            .child(text(label.to_string()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)),
    );
    root = root.child(card);

    // ---- Feishu OAuth authorization login ----
    let oauth = col().w(326.0).mt(12.0).px(20.0).py(16.0).radius(12.0)
        .fill(p.list_bg).border(1.0, p.border).gap(8.0)
        .child(text("飞书授权登录（OAuth · 个人身份）".to_string()).font(TextStyle::new(14.0, 600.0)).color(p.text))
        .child(
            text("先在开放平台「安全设置 → 重定向 URL」添加回调地址；点「打开授权页」在浏览器中授权，再把回调地址里的 code 粘贴到这里。".to_string())
                .font(TextStyle::new(11.0, 400.0)).color(p.text_muted).wrap().max_w_frac(1.0),
        )
        .child(field_label("重定向 URL（Redirect URI）", p))
        .child(input_field(&s.oauth_redirect, "https://your-app.example/oauth/callback", "oauth-redirect", p))
        .child(
            el().w_full().h(38.0).radius(8.0).fill(p.input_bg).hover_fill(p.active).press_fill(p.active).center()
                .key("oauth-open")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.oauth_begin(tx))
                .child(text("打开飞书授权页".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
        )
        .child(field_label("授权码（code）", p))
        .child(input_field(&s.oauth_code, "粘贴回调地址中的 code 参数", "oauth-code", p))
        .child(
            el().w_full().h(40.0).radius(8.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
                .key("oauth-finish")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.oauth_finish(tx))
                .child(text("完成授权并登录".to_string()).font(TextStyle::new(14.5, 600.0)).color(Color::WHITE)),
        );
    root = root.child(oauth);

    if !s.accounts.is_empty() {
        root = root.child(
            el().w(326.0).h(40.0).mt(12.0).radius(8.0).fill(p.cell_bg).border(1.0, p.border).center()
                .key("login-back-accounts")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.back_to_accounts(tx))
                .child(text(format!("返回已保存的机器人（{}）", s.accounts.len())).font(TextStyle::new(13.5, 500.0)).color(p.text_dim)),
        );
    }
    root = root.child(
        el().w(326.0).h(42.0).mt(12.0).radius(8.0).fill(p.input_bg).hover_fill(p.active).press_fill(p.active).center()
            .key("login-demo")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.enter_demo(tx))
            .child(text("先体验演示界面（无需登录）".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
    );
    root = root.child(el().h(20.0)).child(
        text("飞书开放平台 · 消息 / 通讯录 / 云文档 / 审批 · Rune 全平台示例".to_string())
            .font(TextStyle::new(11.0, 400.0)).color(p.text_muted),
    );
    col().w_full().h_full().fill(p.cell_bg).key("login-shell")
        .child(root.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full())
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
                    "login-user-token" => &mut st.login_user_token,
                    "oauth-redirect" => &mut st.oauth_redirect,
                    _ => &mut st.oauth_code,
                }),
        )
}
