//! Contacts sub-pages: 新的朋友, 仅聊天的朋友, 群聊, 标签, 公众号, 联系人资料, 添加朋友, 发起群聊, 收付款.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::theme::{Palette, hx};
use crate::ui::common::{avatar, back_title_bar, hairline, page_shell, tile};
use crate::ui::moments::search_field;

fn add_button(id: &'static str, accepted: bool, p: &Palette) -> El {
    if accepted {
        el().h(30.0).px(12.0).radius(5.0).fill(p.hover).center()
            .child(text("已添加".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_muted))
    } else {
        el().h(30.0).px(12.0).radius(5.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center()
            .on_press(move |st: &mut State, tx: &mut rune::Tx| st.accept_friend(id, tx))
            .child(text("接受".to_string()).font(TextStyle::new(13.0, 600.0)).color(Color::WHITE))
    }
}

pub fn new_friends(s: &State, p: &Palette) -> El {
    let mut list = col().w_full().key("newfriends-list");
    list = list.child(
        row().w_full().h(48.0).px(16.0).center_y().fill(p.cell_bg)
            .child(text("好友验证".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim)),
    );
    for req in mock_data::FRIEND_REQUESTS {
        let accepted = s.mock.accepted.iter().any(|a| a == req.id);
        list = list.child(
            row().w_full().h(68.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg)
                .child(avatar(req.id, req.name, 44.0, 5.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(req.name.to_string()).font(TextStyle::new(16.0, 500.0)).color(p.text))
                        .child(text(req.hello.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(add_button(req.id, accepted, p)),
        ).child(hairline(p, 68.0));
    }
    list = list.child(
        col().w_full().px(16.0).py(18.0).items_center()
            .child(text("演示模式：接受请求后联系人会出现在通讯录中".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
    );
    page_shell("新的朋友", p, list, "newfriends-page")
}

pub fn only_chats(s: &State, p: &Palette) -> El {
    let mut list = col().w_full().key("onlychats-list");
    list = list.child(
        col().w_full().px(16.0).py(12.0)
            .child(text("仅聊天的朋友：对方看不到你的朋友圈，也不会收到你的朋友圈更新。".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
    );
    for (i, c) in s.contacts.iter().filter(|c| !c.id.contains("group")).take(4).enumerate() {
        let id = c.id.clone();
        list = list.child(
            row().w_full().h(58.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg)
                .key(format!("onlychat-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_contact(id.clone()))
                .child(avatar(&c.id, &c.name, 40.0, 4.0))
                .child(text(c.name.clone()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0))
                .child(text("仅聊天".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
        ).child(hairline(p, 64.0));
    }
    page_shell("仅聊天的朋友", p, list, "onlychats-page")
}

pub fn groups(s: &State, p: &Palette) -> El {
    let mut list = col().w_full().key("groups-list");
    let mut n = 0;
    for t in s.threads.iter().filter(|t| t.kind == "group" || t.id.ends_with("@chatroom")) {
        n += 1;
        let id = t.id.clone();
        list = list.child(
            row().w_full().h(62.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("group-row-{}", t.id))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.select_thread(id.clone(), tx))
                .child(avatar(&t.id, &t.name, 44.0, 5.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(t.name.clone()).font(TextStyle::new(16.0, 500.0)).color(p.text).max_lines(1))
                        .child(text(t.preview.clone()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
                ),
        ).child(hairline(p, 68.0));
    }
    if n == 0 {
        list = list.child(col().w_full().py(50.0).items_center().child(text("暂无群聊".to_string()).font(TextStyle::new(14.0, 400.0)).color(p.text_dim)));
    }
    page_shell("群聊", p, list, "groups-page")
}

pub fn tags(p: &Palette) -> El {
    let mut list = col().w_full().key("tags-list");
    let colors = ["#3D8BFD", "#07C160", "#FA9D3B", "#8E44AD"];
    for (i, (name, members)) in mock_data::TAGS.iter().enumerate() {
        let label = *name;
        let names = members.join("、");
        let names_for_toast = names.clone();
        list = list.child(
            row().w_full().h(60.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("tag-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("标签「{label}」：{names_for_toast}"), tx))
                .child(tile(&icons::TAG, 34.0, hx(colors[i % colors.len()]), 8.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(format!("{name}（{}）", members.len())).font(TextStyle::new(16.0, 500.0)).color(p.text))
                        .child(text(names).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        ).child(hairline(p, 64.0));
    }
    page_shell("标签", p, list, "tags-page")
}

pub fn official_accounts(p: &Palette) -> El {
    let mut list = col().w_full().key("official-list");
    for (i, (name, last, color)) in mock_data::OFFICIALS.iter().enumerate() {
        let title = (*last).to_string();
        list = list.child(
            row().w_full().h(64.0).px(14.0).center_y().gap(12.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("official-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    let idx = mock_data::find_article(&title);
                    st.open_article(idx);
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(tile(&icons::OFFICIAL, 42.0, hx(color), 21.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(name.to_string()).font(TextStyle::new(16.0, 500.0)).color(p.text))
                        .child(text(format!("最新：{last}")).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        ).child(hairline(p, 68.0));
    }
    page_shell("公众号", p, list, "official-page")
}

pub fn contact_profile(s: &State, p: &Palette) -> El {
    let id = s.selected_contact.clone().unwrap_or_default();
    let contact = s.contacts.iter().find(|c| c.id == id).cloned();
    let req = mock_data::FRIEND_REQUESTS.iter().find(|r| r.id == id);
    let name = contact.as_ref().map(|c| c.name.clone())
        .or_else(|| req.map(|r| r.name.to_string()))
        .unwrap_or_else(|| id.clone());
    let alias = contact.as_ref().and_then(|c| c.alias.clone())
        .or_else(|| req.map(|r| r.alias.to_string()))
        .unwrap_or_default();
    let mut body = col().w_full().key("contact-profile");
    body = body.child(
        col().w_full().fill(p.cell_bg).py(22.0).gap(8.0).items_center()
            .child(avatar(&id, &name, 68.0, 7.0))
            .child(text(name.clone()).font(TextStyle::new(19.0, 600.0)).color(p.text))
            .child(text(format!("微信号：{alias}")).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
            .child(text("地区：广东 深圳".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim)),
    );
    body = body.child(el().h(8.0).w_full().fill(p.list_bg));
    let mut card = col().w_full().fill(p.cell_bg);
    let rows: [(&str, Option<String>); 4] = [
        ("设置备注和标签", None),
        ("朋友权限", Some("聊天、朋友圈、微信运动等".to_string())),
        ("朋友圈", None),
        ("更多信息", None),
    ];
    for (i, (label, value)) in rows.iter().enumerate() {
        if i > 0 { card = card.child(row().w_full().child(el().h(0.5).ml(16.0).grow(1.0).fill(p.border))); }
        let label = *label;
        let mut r = row().w_full().h(54.0).px(16.0).center_y().hover_fill(p.hover).press_fill(p.cell_press).key(format!("cp-row-{i}"))
            .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("{label}（演示）"), tx))
            .child(text(label.to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0));
        if let Some(v) = value {
            r = r.child(text(v.clone()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1));
        }
        card = card.child(r.child(el().ml(4.0).center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))));
    }
    body = body.child(card).child(el().h(18.0).w_full().fill(p.list_bg));
    let id_msg = id.clone();
    let id_call = id.clone();
    body = body.child(
        row().w_full().px(16.0).gap(12.0)
            .child(
                el().grow(1.0).h(44.0).radius(6.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center().key("cp-message")
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        let target = id_msg.clone();
                        st.close_page();
                        if !st.threads.iter().any(|t| t.id == target) {
                            st.threads.insert(0, crate::backend::ThreadInfo {
                                id: target.clone(), kind: "direct".to_string(), name: st.thread_name(&target),
                                preview: String::new(), time: crate::backend::clock_time_now(), unread: 0, pinned: false, muted: false,
                            });
                        }
                        st.select_thread(target, tx);
                    })
                    .child(
                        row().gap(6.0).items_center()
                            .child(icon(&icons::CHAT, 18.0).color(Color::WHITE))
                            .child(text("发消息".to_string()).font(TextStyle::new(15.5, 600.0)).color(Color::WHITE)),
                    ),
            )
            .child(
                el().grow(1.0).h(44.0).radius(6.0).fill(p.input_bg).hover_fill(p.hover).press_fill(p.cell_press).center().key("cp-call")
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        let target = id_call.clone();
                        st.call_contact(target, tx);
                    })
                    .child(
                        row().gap(6.0).items_center()
                            .child(icon(&icons::VIDEO, 18.0).color(p.accent))
                            .child(text("音视频通话".to_string()).font(TextStyle::new(15.5, 600.0)).color(p.accent)),
                    ),
            ),
    );
    page_shell("详细资料", p, body, "contact-profile-page")
}

pub fn add_friend(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(
        row().w_full().h(54.0).px(8.0).center_y().gap(8.0).fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(search_field(s, p))
            .child(
                el().px(6.0).py(8.0).key("addfriend-cancel")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page())
                    .child(text("取消".to_string()).font(TextStyle::new(15.0, 400.0)).color(p.text)),
            ),
    );
    let q = s.mock.search_query.text.trim().to_lowercase();
    let mut list = col().w_full().key(format!("addfriend-{q}"));
    if q.is_empty() {
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        list = list.child(
            col().w_full().fill(p.cell_bg)
                .child(
                    row().w_full().h(58.0).px(16.0).center_y().key("af-pay")
                        .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::PayQr))
                        .child(tile(&icons::WALLET, 28.0, hx("#07C160"), 6.0))
                        .child(text("收付款".to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0).ml(12.0))
                        .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
                )
                .child(hairline(p, 56.0))
                .child(
                    row().w_full().h(58.0).px(16.0).center_y().key("af-scan")
                        .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::Scan))
                        .child(tile(&icons::SCAN, 28.0, hx("#3D8BFD"), 6.0))
                        .child(text("扫一扫".to_string()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0).ml(12.0))
                        .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
                ),
        );
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        list = list.child(
            row().w_full().h(64.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
                .child(text("我的微信号".to_string()).font(TextStyle::new(15.5, 400.0)).color(p.text).grow(1.0))
                .child(text("wxid_demo".to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_dim)),
        );
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        list = list.child(col().w_full().px(16.0).py(8.0).child(text("可能认识的人".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)));
    }
    let mut shown = 0;
    for req in mock_data::FRIEND_REQUESTS {
        let accepted = s.mock.accepted.iter().any(|a| a == req.id);
        if q.is_empty() && accepted { continue; }
        if !q.is_empty() && !req.name.to_lowercase().contains(&q) && !req.alias.to_lowercase().contains(&q) && !req.hello.to_lowercase().contains(&q) { continue; }
        shown += 1;
        list = list.child(
            row().w_full().h(62.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg)
                .child(avatar(req.id, req.name, 42.0, 4.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(req.name.to_string()).font(TextStyle::new(15.5, 500.0)).color(p.text))
                        .child(text(format!("{} · {}", req.hello, req.alias)).font(TextStyle::new(12.0, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(add_button(req.id, accepted, p)),
        ).child(hairline(p, 66.0));
    }
    if !q.is_empty() && shown == 0 {
        list = list.child(col().w_full().py(44.0).items_center().child(text("没有找到该用户".to_string()).font(TextStyle::new(14.0, 400.0)).color(p.text_dim)));
    }
    root = root.child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}

pub fn group_create(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(back_title_bar("发起群聊", p, |st| st.close_page()));
    let mut list = col().w_full().key("groupcreate-list");
    for c in &s.contacts {
        let picked = s.mock.group_pick.iter().any(|id| id == &c.id);
        let id = c.id.clone();
        let mark = if picked {
            el().size(22.0, 22.0).radius(11.0).fill(p.accent).center().child(icon(&icons::CHECK, 14.0).color(Color::WHITE))
        } else {
            el().size(22.0, 22.0).radius(11.0).border(1.5, p.text_muted)
        };
        list = list.child(
            row().w_full().h(58.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("gc-{}", c.id))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if let Some(pos) = st.mock.group_pick.iter().position(|x| x == &id) {
                        st.mock.group_pick.remove(pos);
                    } else {
                        st.mock.group_pick.push(id.clone());
                    }
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(avatar(&c.id, &c.name, 40.0, 4.0))
                .child(text(c.name.clone()).font(TextStyle::new(16.0, 400.0)).color(p.text).grow(1.0).max_lines(1))
                .child(mark),
        ).child(hairline(p, 64.0));
    }
    root = root.child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    let n = s.mock.group_pick.len();
    root = root.child(
        row().w_full().h(64.0).px(16.0).center_y().fill(p.bar_bg).border_sides([0.5, 0.0, 0.0, 0.0], p.border)
            .child(
                el().grow(1.0).h(42.0).radius(6.0).fill(if n == 0 { p.switch_off } else { p.accent }).center().key("gc-done")
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        if !st.mock.group_pick.is_empty() {
                            st.create_group(tx);
                        }
                    })
                    .child(text(format!("完成（{n}）")).font(TextStyle::new(15.5, 600.0)).color(Color::WHITE)),
            ),
    );
    root
}

pub fn pay_qr(s: &State, p: &Palette) -> El {
    let mut body = col().w_full().px(18.0).pt(18.0).gap(12.0).items_center().key("payqr-page");
    let mut card = col().w_full().radius(12.0).fill(p.cell_bg).py(24.0).px(16.0).gap(12.0).items_center();
    card = card
        .child(avatar("me-avatar", "演示账号", 52.0, 6.0))
        .child(text("演示账号".to_string()).font(TextStyle::new(16.5, 600.0)).color(p.text))
        .child(
            el().size(176.0, 176.0).radius(10.0).fill(Color::WHITE).border(1.0, p.border).center()
                .child(icon(&icons::QR, 140.0).color(hx("#07C160"))),
        )
        .child(text("向商家付款 · 演示二维码".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
        .child(
            el().h(42.0).px(22.0).radius(6.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center().key("payqr-get")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    st.mock.pay_qr = true;
                    st.show_toast("收款成功 ¥8.88（演示）", tx);
                })
                .child(text("模拟收款 ¥8.88".to_string()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)),
        );
    if s.mock.pay_qr {
        card = card.child(text("已收款 ¥8.88 · 已存入零钱（演示）".to_string()).font(TextStyle::new(13.5, 500.0)).color(p.accent));
    }
    card = card.child(
        el().h(38.0).px(18.0).radius(6.0).fill(p.input_bg).center().key("payqr-switch")
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.show_toast("已切换到收款码（演示）", tx))
            .child(text("切换为收款码".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.text)),
    );
    body = body.child(card).child(
        text("演示模式：二维码为示意图形，不会产生真实交易。".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted).wrap().max_w_frac(1.0),
    );
    page_shell("收付款", p, body, "payqr-shell")
}
