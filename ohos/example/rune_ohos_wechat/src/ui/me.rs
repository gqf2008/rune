//! 我 tab and the pages it opens: 设置, 通用, 关于微信, 个人信息.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, hx};
use crate::ui::common::{avatar, back_title_bar, chevron_row, hairline, switch, tile};
use crate::{Page, State};

fn account_name(s: &State) -> String {
    s.account
        .as_ref()
        .and_then(|a| a.alias.clone().or_else(|| a.own_username.clone()))
        .unwrap_or_else(|| "微信用户".to_string())
}

fn account_wxid(s: &State) -> String {
    s.account
        .as_ref()
        .and_then(|a| a.own_username.clone().or_else(|| a.alias.clone()))
        .unwrap_or_else(|| "wxid_demo".to_string())
}

pub fn view(s: &State, p: &Palette) -> El {
    let name = account_name(s);
    let wxid = account_wxid(s);
    let mut list = col().w_full().key("me-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        row().w_full().px(20.0).py(22.0).fill(p.cell_bg).items_center().gap(14.0)
            .hover_fill(p.hover).press_fill(p.cell_press).key("me-profile")
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Profile))
            .child(avatar("me-avatar", &name, 64.0, 6.0))
            .child(
                col().grow(1.0).min_w(0.0).gap(5.0)
                    .child(text(name.clone()).font(TextStyle::new(21.0, 700.0)).color(p.text).max_lines(1))
                    .child(
                        row().gap(4.0).items_center()
                            .child(text(format!("微信号：{wxid}")).font(TextStyle::new(13.5, 400.0)).color(p.text_dim).max_lines(1))
                            .child(icon(&icons::QR, 13.0).color(p.text_muted)),
                    ),
            )
            .child(el().center().child(icon(&icons::CHEVRON, 15.0).color(p.text_muted))),
    );

    let items: [(&'static rune::Icon, &'static str, &'static str, Page); 5] = [
        (&icons::WALLET, "服务", "#07C160", Page::Services),
        (&icons::STAR, "收藏", "#F5C02B", Page::Favorites),
        (&icons::MOMENTS, "朋友圈", "#3D8BFD", Page::Moments),
        (&icons::CARD, "卡包", "#3D8BFD", Page::Cards),
        (&icons::SMILE, "表情", "#F5C02B", Page::Stickers),
    ];
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(me_card(&items, p));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));

    list = list.child(
        row().w_full().h(56.0).px(16.0).fill(p.cell_bg).center_y().gap(12.0)
            .hover_fill(p.hover).press_fill(p.cell_press).key("me-settings")
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Settings))
            .child(tile(&icons::SETTINGS, 26.0, hx("#3D8BFD"), 6.0))
            .child(text("设置".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
    );
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    if s.demo {
        list = list.child(
            row().w_full().justify_center().py(18.0)
                .child(text("演示模式 · 本地示例数据，未连接微信".to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted)),
        );
    }

    col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg)
        .child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full())
}

fn me_card(items: &[(&'static rune::Icon, &'static str, &'static str, Page)], p: &Palette) -> El {
    let mut card = col().w_full().fill(p.cell_bg).key("me-card");
    for (i, &(ic, label, color, page)) in items.iter().enumerate() {
        if i > 0 {
            card = card.child(hairline(p, 54.0));
        }
        card = card.child(
            row().w_full().h(56.0).px(16.0).center_y().gap(12.0).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("me-item-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_page(page))
                .child(tile(ic, 26.0, hx(color), 6.0))
                .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0)),
        );
    }
    card
}

fn group(rows: Vec<(&'static str, Option<Page>, bool)>, p: &Palette, prefix: &str) -> El {
    let mut card = col().w_full().fill(p.cell_bg).key(format!("{prefix}-group"));
    for (i, (label, target, is_toast)) in rows.iter().enumerate() {
        if i > 0 {
            card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
        }
        let label = *label;
        let target = *target;
        let mut r = chevron_row(label, None, p, format!("{prefix}-row-{i}"));
        if let Some(page) = target {
            r = r.on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_page(page));
        } else {
            let _ = is_toast;
            r = r.on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("{label}（演示模式）"), tx));
        }
        card = card.child(r);
    }
    card
}

pub fn settings_page(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("设置", p, |st| st.close_page()));
    let mut list = col().w_full().key("settings-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(group(vec![("账号与安全", Some(Page::AccountSecurity), false)], p, "set1"));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(group(
        vec![
            ("新消息通知", Some(Page::NotifySettings), false),
            ("聊天", Some(Page::ChatSettings), false),
            ("通用", Some(Page::General), false),
        ],
        p,
        "set2",
    ));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(group(vec![("隐私", Some(Page::Privacy), false)], p, "set3"));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(group(
        vec![
            ("帮助与反馈", Some(Page::Help), false),
            ("关于微信", Some(Page::About), false),
        ],
        p,
        "set4",
    ));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        row().w_full().h(54.0).fill(p.cell_bg).center().key("settings-logout")
            .hover_fill(p.hover).press_fill(p.cell_press)
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.logout(tx))
            .child(
                text(if s.demo { "退出演示模式".to_string() } else { "退出登录".to_string() })
                    .font(TextStyle::new(16.5, 500.0)).color(p.danger),
            ),
    );
    list = list.child(el().h(16.0).w_full().fill(p.list_bg));
    root = root.child(
        list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );
    root
}

pub fn general_page(s: &State, p: &Palette, system_dark: bool) -> El {
    let dark_now = s.dark_override.unwrap_or(system_dark);
    let follow = s.dark_override.is_none();
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("通用", p, |st| st.close_page()));
    let mut list = col().w_full().key("general-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        col().w_full().fill(p.cell_bg)
            .child(
                row().w_full().h(54.0).px(16.0).center_y().fill(p.cell_bg).key("general-follow")
                    .hover_fill(p.hover).press_fill(p.cell_press)
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.dark_override = None)
                    .child(text("跟随系统".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
                    .child(switch(follow, p)),
            )
            .child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)))
            .child(
                row().w_full().h(54.0).px(16.0).center_y().fill(p.cell_bg).key("general-dark")
                    .hover_fill(p.hover).press_fill(p.cell_press)
                    .on_press(move |st: &mut State, _tx: &mut rune::Tx| {
                        st.dark_override = Some(!dark_now);
                    })
                    .child(text("深色模式".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
                    .child(switch(dark_now, p)),
            ),
    );
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        col().w_full().px(16.0).py(12.0).gap(8.0)
            .child(text("关闭「跟随系统」后可手动切换深色模式。".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim))
            .child(text("深色模式同时作用于会话列表、聊天页、发现页与「我」页。".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
    );
    root = root.child(
        list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );
    root
}

pub fn about_page(p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("关于微信", p, |st| st.close_page()));
    let mut body = col().w_full().items_center().pt(44.0).gap(10.0).key("about-body");
    body = body
        .child(
            el().size(74.0, 74.0).radius(18.0).fill(p.accent).center()
                .child(icon(&icons::CHAT, 38.0).color(Color::WHITE)),
        )
        .child(text("微信".to_string()).font(TextStyle::new(21.0, 700.0)).color(p.text))
        .child(text("Version 0.1.0 · Rune · OpenHarmony".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim))
        .child(el().h(26.0))
        .child(
            col().w_full().px(28.0).gap(8.0)
                .child(text("用 Rune 编写的 OpenHarmony 微信客户端界面示例。".to_string()).font(TextStyle::new(13.5, 500.0)).color(p.text))
                .child(text("协议层来自 agent-wechat（wechat-hub / wechat-protocol），内嵌在本机回环地址；会话与消息只保存在本机。".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0))
                .child(text("演示模式使用本地示例数据，不会连接微信服务器，也不需要扫码登录。".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
        );
    root = root.child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}

pub fn profile_page(s: &State, p: &Palette) -> El {
    let name = account_name(s);
    let wxid = account_wxid(s);
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("个人信息", p, |st| st.close_page()));
    let rows: Vec<(&'static str, String)> = vec![
        ("昵称", name.clone()),
        ("微信号", wxid.clone()),
        ("地区", "中国大陆".to_string()),
        ("个性签名", if s.demo { "演示模式体验中".to_string() } else { String::new() }),
    ];
    let mut card = col().w_full().fill(p.cell_bg).key("profile-card");
    card = card.child(
        row().w_full().h(74.0).px(16.0).center_y().gap(12.0)
            .child(text("头像".to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
            .child(avatar("me-avatar", &name, 56.0, 6.0))
            .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
    );
    for (label, value) in &rows {
        card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border)));
        card = card.child(
            row().w_full().min_h(54.0).px(16.0).py(10.0).center_y().gap(12.0)
                .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text))
                .child(text(value.clone()).font(TextStyle::new(16.5, 400.0)).color(p.text_dim).grow(1.0).max_lines(2))
                .child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))),
        );
    }
    root = root.child(el().h(8.0));
    root = root.child(card);
    if s.demo {
        root = root.child(
            col().w_full().pt(22.0).px(24.0).items_center()
                .child(text("演示账号：以上为示例资料".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
        );
    }
    root.child(el().grow(1.0))
}
