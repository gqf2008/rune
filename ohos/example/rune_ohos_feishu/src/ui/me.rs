//! Me tab and settings/about/connection pages.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::theme::{Palette, mix};
use crate::ui::common::{avatar, back_title_bar, chevron_row, hairline, page_shell, switch};
use crate::Page;

pub fn view(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg).key("me-tab");
    root = root.child(
        row().w_full().h(56.0).px(16.0).center_y().fill(p.bar_bg)
            .child(text("我的".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text)),
    );
    let mut content = col().w_full().gap(8.0).pb(24.0);
    content = content.child(profile_card(s, p));

    let mut section = col().w_full().fill(p.cell_bg);
    section = section
        .child(
            chevron_row("账号与连接", Some(auth_summary(s)), p, "me-connections")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Connections)),
        )
        .child(hairline(p, 16.0))
        .child(
            chevron_row("设置", None, p, "me-settings")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Settings)),
        )
        .child(hairline(p, 16.0))
        .child(
            chevron_row("通用", None, p, "me-general")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::General)),
        )
        .child(hairline(p, 16.0))
        .child(
            chevron_row("关于飞书", Some("Rune 示例".to_string()), p, "me-about")
                .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::About)),
        );
    content = content.child(section);

    // dark mode quick switch
    let dark = s.dark_override;
    content = content.child(
        row().w_full().h(54.0).px(16.0).center_y().fill(p.cell_bg).key("me-dark")
            .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                st.dark_override = match st.dark_override {
                    Some(_) => None,
                    None => Some(true),
                };
                tx.wake_after(std::time::Duration::from_millis(40));
            })
            .child(text("深色模式".to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
            .child(text(if dark.is_some() { "已开启" } else { "跟随系统" }.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_muted).mr(8.0))
            .child(switch(dark.unwrap_or(false), p)),
    );

    content = content.child(
        row().w_full().px(16.0).pt(8.0)
            .child(
                el().w_full().h(46.0).radius(8.0).fill(p.cell_bg).center().key("me-logout")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.logout(tx))
                    .child(text("退出登录".to_string()).font(TextStyle::new(16.0, 500.0)).color(p.danger)),
            ),
    );
    content = content.child(
        text("飞书开放平台 · 消息 / 通讯录 / 云文档 / 审批 · Rune 全平台示例".to_string())
            .font(TextStyle::new(11.0, 400.0)).color(p.text_muted).px(16.0).pt(12.0),
    );
    root = root.child(content.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full());
    root
}

fn auth_summary(s: &State) -> String {
    match s.auth_mode.as_str() {
        "user_access_token" => "个人身份".to_string(),
        "tenant_access_token" => "应用身份".to_string(),
        "demo" => "演示模式".to_string(),
        _ => "未连接".to_string(),
    }
}

fn profile_card(s: &State, p: &Palette) -> El {
    let acc = s.account.clone().unwrap_or_default();
    let name = if acc.name.is_empty() { "未登录".to_string() } else { acc.name.clone() };
    let sub = acc
        .email
        .clone()
        .filter(|e| !e.is_empty())
        .or_else(|| acc.en_name.clone())
        .unwrap_or_else(|| match s.auth_mode.as_str() {
            "demo" => "演示账号 · 本地示例数据".to_string(),
            "user_access_token" => "飞书开放平台 · 个人身份".to_string(),
            "tenant_access_token" => "飞书开放平台 · 应用身份".to_string(),
            _ => "未连接".to_string(),
        });
    row().w_full().px(16.0).py(16.0).center_y().gap(14.0).fill(p.cell_bg).key("me-profile")
        .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Connections))
        .child(avatar(&acc.open_id, &name, 62.0, 16.0))
        .child(
            col().grow(1.0).min_w(0.0).gap(4.0)
                .child(
                    row().items_center().gap(6.0)
                        .child(text(name).font(TextStyle::new(20.0, 700.0)).color(p.text).max_lines(1))
                        .child(el().size(8.0, 8.0).radius(4.0).fill(mix(0, 179, 101, 1.0))),
                )
                .child(text(sub).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
        )
        .child(icon(&icons::CHEVRON, 16.0).color(p.text_muted))
}

pub fn settings_page(s: &State, p: &Palette) -> El {
    let _ = s;
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(24.0);
    let mut section = col().w_full().fill(p.cell_bg);
    section = section
        .child(chevron_row("账号与连接", None, p, "set-connections").on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Connections)))
        .child(hairline(p, 16.0))
        .child(chevron_row("通用", None, p, "set-general").on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::General)))
        .child(hairline(p, 16.0))
        .child(chevron_row("关于飞书", None, p, "set-about").on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::About)));
    content = content.child(el().pt(8.0).w_full().h(0.0)).child(section);
    content = content.child(
        row().w_full().px(16.0).pt(8.0)
            .child(
                el().w_full().h(46.0).radius(8.0).fill(p.cell_bg).center().key("set-logout")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.logout(tx))
                    .child(text("退出登录".to_string()).font(TextStyle::new(16.0, 500.0)).color(p.danger)),
            ),
    );
    page_shell("设置", p, content, "settings-scroll")
}

pub fn general_page(s: &State, p: &Palette, _system_dark: bool) -> El {
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(24.0);
    content = content.child(text("外观".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0).pt(12.0));
    let modes = [(None, "跟随系统"), (Some(false), "浅色模式"), (Some(true), "深色模式")];
    let mut appearance = col().w_full().fill(p.cell_bg);
    for (i, (mode, label)) in modes.iter().enumerate() {
        let mode = *mode;
        let active = s.dark_override == mode;
        if i > 0 {
            appearance = appearance.child(hairline(p, 16.0));
        }
        appearance = appearance.child(
            row().w_full().h(52.0).px(16.0).center_y().key(format!("general-mode-{label}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.dark_override = mode;
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(text(label.to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
                .child(if active { icon(&icons::CHECK, 18.0).color(p.accent) } else { el().size(18.0, 18.0) }),
        );
    }
    content = content.child(appearance);

    content = content.child(text("通知".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0).pt(10.0));
    let mut notif = col().w_full().fill(p.cell_bg);
    let rows = [("新消息通知", s.mock.notify_on, "general-notify"), ("声音提醒", s.mock.sound, "general-sound"), ("震动提醒", s.mock.vibrate, "general-vibrate")];
    for (i, (label, on, key)) in rows.iter().enumerate() {
        let key = *key;
        if i > 0 {
            notif = notif.child(hairline(p, 16.0));
        }
        notif = notif.child(
            row().w_full().h(52.0).px(16.0).center_y().key(key.to_string())
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    match key {
                        "general-notify" => st.mock.notify_on = !st.mock.notify_on,
                        "general-sound" => st.mock.sound = !st.mock.sound,
                        _ => st.mock.vibrate = !st.mock.vibrate,
                    }
                    tx.wake_after(std::time::Duration::from_millis(30));
                })
                .child(text(label.to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
                .child(switch(*on, p)),
        );
    }
    content = content.child(notif);
    content = content.child(
        text("通知开关为界面演示状态；实际消息提醒由系统通知设置控制。".to_string())
            .font(TextStyle::new(11.5, 400.0)).color(p.text_muted).px(16.0).pt(6.0),
    );
    page_shell("通用", p, content, "general-scroll")
}

pub fn connections_page(s: &State, p: &Palette) -> El {
    let acc = s.account.clone().unwrap_or_default();
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(24.0);
    content = content.child(
        col().w_full().px(16.0).pt(12.0).gap(8.0)
            .child(profile_card(s, p).fill(p.cell_bg).radius(12.0)),
    );

    let mut section = col().w_full().fill(p.cell_bg);
    let ws_text = match s.ws_state {
        1 => format!("已连接（长连接）· 收到 {} 帧 / {} 消息事件", s.ws_frames, s.ws_events),
        2 => format!("连接失败：{}", s.ws_detail),
        _ => if s.demo { "演示模式未连接".to_string() } else { "未连接".to_string() },
    };
    let rows: [(&str, String); 8] = [
        ("连接方式", auth_summary(s)),
        ("实时消息", ws_text),
        ("名称", nonempty_or(&acc.name, "—")),
        ("邮箱", acc.email.clone().unwrap_or_else(|| "—".to_string())),
        ("手机", acc.mobile.clone().unwrap_or_else(|| "—".to_string())),
        ("Open ID", nonempty_or(&acc.open_id, "—")),
        ("User ID", acc.user_id.clone().unwrap_or_else(|| "—".to_string())),
        ("Tenant Key", acc.tenant_key.clone().unwrap_or_else(|| "—".to_string())),
    ];
    for (i, (label, value)) in rows.iter().enumerate() {
        if i > 0 {
            section = section.child(hairline(p, 16.0));
        }
        section = section.child(
            row().w_full().min_h(50.0).px(16.0).py(10.0).center_y().gap(10.0)
                .child(text(label.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_dim))
                .child(text(value.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).grow(1.0).min_w(0.0).wrap().max_lines(1)),
        );
    }
    content = content.child(section);
    content = content.child(
        row().w_full().px(16.0).pt(8.0)
            .child(
                el().w_full().h(44.0).radius(8.0).fill(p.cell_bg).center().key("conn-accounts")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Accounts))
                    .child(row().items_center().gap(8.0)
                        .child(icon(&icons::USERS, 18.0).color(p.accent))
                        .child(text(format!("切换 / 添加机器人（{} 个已保存）", s.accounts.len())).font(TextStyle::new(15.0, 500.0)).color(p.accent))),
            ),
    );
    content = content.child(
        text("接口基址：https://open.feishu.cn/open-apis · User Access Token 由飞书 OAuth 授权获得；App ID / App Secret 用于获取 tenant_access_token。".to_string())
            .font(TextStyle::new(11.5, 400.0)).color(p.text_muted).px(16.0).pt(4.0).wrap().max_w_frac(1.0),
    );
    content = content.child(
        row().w_full().px(16.0).pt(8.0)
            .child(
                el().w_full().h(46.0).radius(8.0).fill(p.cell_bg).center().key("conn-logout")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.logout(tx))
                    .child(text("退出登录".to_string()).font(TextStyle::new(16.0, 500.0)).color(p.danger)),
            ),
    );
    page_shell("账号与连接", p, content, "connections-scroll")
}

fn nonempty_or(s: &str, fallback: &str) -> String {
    if s.trim().is_empty() { fallback.to_string() } else { s.to_string() }
}

pub fn about_page(p: &Palette) -> El {
    let mut content = col().w_full().items_center().fill(p.list_bg).pt(36.0).pb(28.0).gap(10.0).px(24.0);
    content = content
        .child(el().size(76.0, 76.0).radius(20.0).fill(p.accent).center().child(icon(&icons::LOGO, 44.0).color(Color::WHITE)))
        .child(text("飞书".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text))
        .child(text("Rune 全平台示例 · 版本 0.1.0".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
        .child(el().h(10.0))
        .child(
            col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(14.0).gap(8.0)
                .child(text("关于本示例".to_string()).font(TextStyle::new(15.0, 600.0)).color(p.text))
                .child(text("用 Rune 编写的飞书风格客户端示例：底部四个标签页（消息 / 通讯录 / 工作台 / 我的）、会话与消息气泡、工作台应用、设置与深色模式。".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
        )
        .child(
            col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(14.0).gap(6.0)
                .child(text("服务器与设备".to_string()).font(TextStyle::new(15.0, 600.0)).color(p.text))
                .child(text("服务器接口走飞书开放平台（消息、通讯录）；OpenHarmony 上扫码、相册、相机、麦克风、扬声器与摄像头为真实设备能力。".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
        )
        .child(
            el().h(42.0).px(20.0).radius(8.0).fill(p.cell_bg).border(1.0, p.border).center().key("about-open")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    if tx.open_url("https://www.feishu.cn/").is_err() {
                        st.show_toast("无法打开浏览器", tx);
                    }
                })
                .child(text("访问飞书官网".to_string()).font(TextStyle::new(14.5, 500.0)).color(p.accent)),
        );
    let mut root = col().w_full().h_full().fill(p.list_bg).key("about-page");
    root = root.child(back_title_bar("关于飞书", p, |st| st.close_page()));
    root = root.child(content.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full());
    root
}
