//! Me sub-pages: 服务, 收藏, 卡包, 表情, 账号与安全, 新消息通知, 聊天, 隐私, 帮助与反馈.

use std::time::Duration;

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::theme::{Palette, hx, mix};
use crate::ui::common::{back_title_bar, entry_row, hairline, icon_by_name, page_shell, switch, tile};

fn switch_row(label: &str, on: bool, p: &Palette, key: &str, f: impl Fn(&mut State, &mut rune::Tx) + 'static) -> El {
    row().w_full().h(54.0).px(16.0).center_y().fill(p.cell_bg).key(key.to_string())
        .hover_fill(p.hover).press_fill(p.cell_press)
        .on_press(move |st: &mut State, tx: &mut rune::Tx| {
            f(st, tx);
            tx.wake_after(Duration::from_millis(40));
        })
        .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0))
        .child(switch(on, p))
}

fn note(p: &Palette, lines: &[&str]) -> El {
    let mut c = col().w_full().px(16.0).py(12.0).gap(6.0);
    for l in lines {
        c = c.child(text(l.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0));
    }
    c
}

fn info_row(label: &str, value: &str, p: &Palette, key: &str, toast: &'static str) -> El {
    let mut r = row().w_full().h(54.0).px(16.0).center_y().fill(p.cell_bg).key(key.to_string())
        .hover_fill(p.hover).press_fill(p.cell_press)
        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(toast, tx))
        .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0));
    if !value.is_empty() {
        r = r.child(text(value.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_dim).max_lines(1));
    }
    r.child(el().ml(4.0).center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)))
}

pub fn services(p: &Palette) -> El {
    let mut list = col().w_full().gap(10.0).pt(10.0).key("services-list");
    for chunk in mock_data::SERVICES.chunks(4) {
        let mut card = col().w_full().fill(p.cell_bg).py(8.0);
        let mut r = row().w_full();
        for &(name, ic, color) in chunk {
            let color_s = color;
            r = r.child(
                col().grow(1.0).items_center().gap(6.0).py(10.0).key(format!("service-{name}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        if name == "收付款" || name == "钱包" {
                            st.open_page(crate::Page::PayQr);
                        } else {
                            st.show_toast(format!("{name}（演示）"), tx);
                        }
                        let _ = color_s;
                    })
                    .child(tile(icon_by_name(ic), 42.0, hx(color), 10.0))
                    .child(text(name.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text).max_lines(1)),
            );
        }
        card = card.child(r);
        list = list.child(card);
    }
    list = list.child(note(p, &["演示模式：以上服务为示例入口，不会产生真实交易。"]));
    page_shell("服务", p, list, "services-page")
}

pub fn favorites(p: &Palette) -> El {
    let mut list = col().w_full().key("favorites-list");
    for (i, f) in mock_data::FAVORITES.iter().enumerate() {
        let title = f.title;
        let is_article = f.kind.contains("链接") || f.kind.contains("文章");
        list = list.child(
            row().w_full().px(14.0).py(12.0).gap(12.0).fill(p.cell_bg).items_center().hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("fav-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if is_article {
                        let idx = mock_data::find_article(title);
                        st.open_article(idx);
                    } else {
                        st.show_toast(format!("打开收藏：{title}（演示）"), tx);
                    }
                })
                .child(tile(icon_by_name(f.icon), 42.0, hx(f.color), 8.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(4.0)
                        .child(text(f.title.to_string()).font(TextStyle::new(15.5, 500.0)).color(p.text).max_lines(2).wrap().max_w_frac(1.0))
                        .child(text(format!("{} · {} · {}", f.kind, f.source, f.time)).font(TextStyle::new(12.0, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        ).child(hairline(p, 68.0));
    }
    page_shell("收藏", p, list, "favorites-page")
}

pub fn cards(p: &Palette) -> El {
    let mut list = col().w_full().px(14.0).pt(14.0).gap(12.0).key("cards-list");
    for (i, c) in mock_data::CARDS.iter().enumerate() {
        let name = c.name;
        let c1 = hx(c.color);
        list = list.child(
            col().w_full().h(104.0).radius(10.0).linear_gradient(0.9, [(0.0, c1), (1.0, mix(25, 25, 55, 0.9))])
                .px(16.0).py(12.0).justify_between()
                .key(format!("card-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("打开卡券：{name}（演示）"), tx))
                .child(
                    row().w_full().items_center().gap(8.0)
                        .child(icon(icon_by_name(c.icon), 20.0).color(Color::WHITE))
                        .child(text(c.name.to_string()).font(TextStyle::new(16.0, 600.0)).color(Color::WHITE).grow(1.0)),
                )
                .child(text(c.detail.to_string()).font(TextStyle::new(13.0, 400.0)).color(mix(255, 255, 255, 0.85))),
        );
    }
    list = list.child(note(p, &["演示模式：卡券为示例数据。"]));
    page_shell("卡包", p, list, "cards-page")
}

pub fn stickers(s: &State, p: &Palette) -> El {
    if let Some(pi) = s.mock.sticker_pack {
        let pack = &mock_data::STICKER_PACKS[pi.min(mock_data::STICKER_PACKS.len() - 1)];
        let mut root = col().w_full().h_full().fill(p.list_bg);
        root = root.child(back_title_bar(pack.name, p, |st| st.mock.sticker_pack = None));
        let mut body = col().w_full().px(10.0).pt(12.0).gap(10.0).key(format!("pack-{pi}"));
        body = body.child(
            col().w_full().px(10.0).gap(4.0)
                .child(text(pack.name.to_string()).font(TextStyle::new(18.0, 600.0)).color(p.text))
                .child(text(format!("{} · {} · 演示表情包", pack.author, pack.count)).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
        );
        for chunk in pack.items.chunks(4) {
            let mut r = row().w_full().gap(8.0).justify_center();
            for &emoji in chunk {
                r = r.child(
                    el().size(74.0, 74.0).radius(10.0).fill(p.cell_bg).center().key(format!("sticker-{emoji}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("已添加表情 {emoji}（演示）"), tx))
                        .child(text(emoji.to_string()).font(TextStyle::new(36.0, 400.0))),
                );
            }
            body = body.child(r);
        }
        body = body.child(
            row().w_full().justify_center().pt(8.0)
                .child(
                    el().h(42.0).px(26.0).radius(6.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center().key("pack-add")
                        .on_press(|st: &mut State, tx: &mut rune::Tx| st.show_toast("已添加整套表情（演示）", tx))
                        .child(text("添加到表情".to_string()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)),
                ),
        );
        root = root.child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
        return root;
    }
    let mut list = col().w_full().key("stickers-list");
    let colors = ["#07C160", "#3D8BFD", "#FA5151", "#FA9D3B"];
    for (i, pack) in mock_data::STICKER_PACKS.iter().enumerate() {
        list = list.child(
            row().w_full().h(64.0).px(14.0).center_y().gap(12.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("pack-row-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.mock.sticker_pack = Some(i);
                    tx.wake_after(Duration::from_millis(40));
                })
                .child(tile(&icons::SMILE, 42.0, hx(colors[i % colors.len()]), 8.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(pack.name.to_string()).font(TextStyle::new(16.0, 500.0)).color(p.text))
                        .child(text(format!("{} · {}", pack.author, pack.count)).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        ).child(hairline(p, 68.0));
    }
    page_shell("表情", p, list, "stickers-page")
}

pub fn account_security(p: &Palette) -> El {
    let mut list = col().w_full().key("security-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    let rows: [(&str, &str, &str, &'static str); 5] = [
        ("微信号", "wxid_demo", "sec-wxid", "微信号：wxid_demo（演示账号）"),
        ("手机号", "138****8888", "sec-phone", "已绑定手机号：138****8888（演示）"),
        ("微信密码", "已设置", "sec-pwd", "修改密码（演示）"),
        ("声音锁", "未设置", "sec-voice", "设置声音锁（演示）"),
        ("登录设备管理", "2 台设备", "sec-devices", "登录设备：本机、Windows 预览宿主（演示）"),
    ];
    for (label, value, key, toast) in rows {
        list = list.child(info_row(label, value, p, key, toast)).child(hairline(p, 16.0));
    }
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(note(p, &["演示模式：账号与安全信息为示例数据。"]));
    page_shell("账号与安全", p, list, "security-page")
}

pub fn notify_settings(s: &State, p: &Palette) -> El {
    let sw = s.mock.switches;
    let mut list = col().w_full().key("notify-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        switch_row("接收新消息通知", sw.new_msg_notify, p, "sw-notify", |st, _| st.mock.switches.new_msg_notify = !st.mock.switches.new_msg_notify),
    ).child(hairline(p, 16.0));
    list = list.child(
        switch_row("通知显示消息详情", sw.notify_detail, p, "sw-detail", |st, _| st.mock.switches.notify_detail = !st.mock.switches.notify_detail),
    ).child(hairline(p, 16.0));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        switch_row("声音", sw.sound, p, "sw-sound", |st, _| st.mock.switches.sound = !st.mock.switches.sound),
    ).child(hairline(p, 16.0));
    list = list.child(
        switch_row("震动", sw.vibrate, p, "sw-vibrate", |st, _| st.mock.switches.vibrate = !st.mock.switches.vibrate),
    );
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(note(p, &["演示模式：开关状态仅在本次运行中保留。", "关闭「接收新消息通知」后，演示里的新消息不会弹出提示。"]));
    page_shell("新消息通知", p, list, "notify-page")
}

pub fn chat_settings(s: &State, p: &Palette) -> El {
    let sw = s.mock.switches;
    let mut list = col().w_full().key("chatset-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        switch_row("使用听筒播放语音", sw.speaker, p, "sw-speaker", |st, _| st.mock.switches.speaker = !st.mock.switches.speaker),
    ).child(hairline(p, 16.0));
    list = list.child(
        switch_row("自动下载与保存媒体", sw.auto_download, p, "sw-download", |st, _| st.mock.switches.auto_download = !st.mock.switches.auto_download),
    ).child(hairline(p, 16.0));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(info_row("回车发送消息", "开启", p, "chatset-enter", "聊天设置：回车发送消息（演示）")).child(hairline(p, 16.0));
    list = list.child(info_row("聊天背景", "默认", p, "chatset-bg", "聊天背景（演示）")).child(hairline(p, 16.0));
    list = list.child(info_row("表情管理", "", p, "chatset-stickers", "表情管理（演示）"));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(note(p, &["演示模式：以上开关为本地模拟。"]));
    page_shell("聊天", p, list, "chatset-page")
}

pub fn privacy(s: &State, p: &Palette) -> El {
    let sw = s.mock.switches;
    let mut list = col().w_full().key("privacy-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(
        switch_row("加我为朋友时需要验证", sw.friend_verify, p, "sw-verify", |st, _| st.mock.switches.friend_verify = !st.mock.switches.friend_verify),
    ).child(hairline(p, 16.0));
    list = list.child(
        switch_row("向我推荐通讯录朋友", sw.recommend_friends, p, "sw-recommend", |st, _| st.mock.switches.recommend_friends = !st.mock.switches.recommend_friends),
    ).child(hairline(p, 16.0));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(info_row("通讯录黑名单", "", p, "privacy-black", "通讯录黑名单（演示）")).child(hairline(p, 16.0));
    list = list.child(info_row("不让他（她）看我的朋友圈", "", p, "privacy-moments", "朋友圈权限（演示）")).child(hairline(p, 16.0));
    list = list.child(info_row("授权管理", "", p, "privacy-auth", "授权管理（演示）"));
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(note(p, &["演示模式：隐私设置为本地模拟。"]));
    page_shell("隐私", p, list, "privacy-page")
}

pub fn help(p: &Palette) -> El {
    let mut list = col().w_full().key("help-list");
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    let items: [(&'static str, &'static str, &'static str); 4] = [
        ("使用帮助", "chat", "#07C160"),
        ("意见反馈", "star", "#FA9D3B"),
        ("在线客服", "shield", "#3D8BFD"),
        ("故障排查", "settings", "#8E44AD"),
    ];
    for (i, (name, ic, color)) in items.iter().enumerate() {
        let name = *name;
        let mut r = entry_row(icon_by_name(ic), color, name.to_string(), None, p, format!("help-{i}"));
        r = r.on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("{name}（演示）"), tx));
        list = list.child(r).child(hairline(p, 56.0));
    }
    list = list.child(el().h(8.0).w_full().fill(p.list_bg));
    list = list.child(note(p, &["演示模式：帮助与反馈内容为示例入口。"]));
    page_shell("帮助与反馈", p, list, "help-page")
}
