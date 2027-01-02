//! Secondary pages: search, scan, contact profile, docs and workspace apps.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text, text_input, Align};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::model::Contact;
use crate::theme::{Palette, hx, mix};
use crate::ui::common::{avatar, hairline, icon_button, icon_by_name, page_shell, tile, unread_badge};


// ---- Search ----

pub fn search(s: &State, p: &Palette) -> El {
    let q = s.mock.search_query.text.trim().to_lowercase();
    let mut root = col().w_full().h_full().fill(p.list_bg).key("search-page");
    root = root.child(
        row().w_full().h(52.0).px(4.0).center_y().gap(4.0).fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(icon_button(&icons::BACK, 22.0, p.text, p).key("search-back").on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page()))
            .child(
                row().grow(1.0).min_w(0.0).h(36.0).radius(18.0).fill(p.input_bg).px(10.0).center_y().gap(6.0)
                    .child(icon(&icons::SEARCH, 15.0).color(p.text_muted))
                    .child(
                        text_input(&s.mock.search_query, TextStyle::new(15.0, 400.0)).key("search-input").label("搜索")
                            .grow(1.0).min_w(0.0).h(34.0).align_y(Align::Center).color(p.text)
                            .on_edit(|st: &mut State| &mut st.mock.search_query),
                    ),
            )
            .child(el().size(8.0, 36.0)),
    );

    let mut results = col().w_full().gap(0.0).pb(30.0);
    let mut any_results = false;
    if q.is_empty() {
        results = results.child(
            col().w_full().px(16.0).pt(16.0).gap(10.0)
                .child(text("热门搜索".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim))
                .child(
                    row().gap(8.0).child(
                        el().h(30.0).px(12.0).radius(15.0).fill(p.input_bg).center().key("hot-1")
                            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                st.mock.search_query.clear();
                                st.mock.search_query.insert("产品");
                                tx.wake_after(std::time::Duration::from_millis(30));
                            })
                            .child(text("产品".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim)),
                    ).child(
                        el().h(30.0).px(12.0).radius(15.0).fill(p.input_bg).center().key("hot-2")
                            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                st.mock.search_query.clear();
                                st.mock.search_query.insert("审批");
                                tx.wake_after(std::time::Duration::from_millis(30));
                            })
                            .child(text("审批".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim)),
                    ).child(
                        el().h(30.0).px(12.0).radius(15.0).fill(p.input_bg).center().key("hot-3")
                            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                st.mock.search_query.clear();
                                st.mock.search_query.insert("日历");
                                tx.wake_after(std::time::Duration::from_millis(30));
                            })
                            .child(text("日历".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim)),
                    ),
                ),
        );
    } else {
        let chats: Vec<&crate::model::Chat> = s.chats.iter().filter(|c| c.name.to_lowercase().contains(&q)).collect();
        if !chats.is_empty() {
            any_results = true;
            results = results.child(section_label("会话", p));
            for c in chats {
                let id = c.id.clone();
                results = results.child(
                    row().w_full().h(58.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
                        .hover_fill(p.hover).press_fill(p.cell_press).key(format!("search-chat-{id}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                            st.page = None;
                            st.select_chat(id.clone(), tx);
                        })
                        .child(avatar(&c.id, &c.name, 38.0, 9.0))
                        .child(text(c.name.clone()).font(TextStyle::new(15.5, 500.0)).color(p.text).grow(1.0)),
                ).child(hairline(p, 66.0));
            }
        }
        let contacts: Vec<&Contact> = s.contacts.iter().filter(|c| {
            c.name.to_lowercase().contains(&q)
                || c.en_name.as_deref().unwrap_or("").to_lowercase().contains(&q)
                || c.department.to_lowercase().contains(&q)
        }).collect();
        if !contacts.is_empty() {
            any_results = true;
            results = results.child(section_label("联系人", p));
            for c in contacts {
                let id = c.id.clone();
                results = results.child(
                    row().w_full().h(58.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
                        .hover_fill(p.hover).press_fill(p.cell_press).key(format!("search-contact-{id}"))
                        .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_contact(id.clone()))
                        .child(avatar(&c.id, &c.name, 38.0, 9.0))
                        .child(
                            col().grow(1.0).gap(2.0)
                                .child(text(c.name.clone()).font(TextStyle::new(15.5, 500.0)).color(p.text))
                                .child(text(format!("{} · {}", c.department, c.title)).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                        ),
                ).child(hairline(p, 66.0));
            }
        }
        let apps: Vec<&mock_data::AppDef> = mock_data::APPS.iter().filter(|a| a.name.contains(&q) || a.desc.contains(&q)).collect();
        if !apps.is_empty() {
            any_results = true;
            results = results.child(section_label("工作台应用", p));
            for a in apps {
                let id = a.id.to_string();
                results = results.child(
                    row().w_full().h(56.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
                        .hover_fill(p.hover).press_fill(p.cell_press).key(format!("search-app-{}", a.id))
                        .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_app(&id))
                        .child(tile(icon_by_name(a.icon), 32.0, hx(a.color), 8.0))
                        .child(
                            col().grow(1.0).gap(2.0)
                                .child(text(a.name.to_string()).font(TextStyle::new(15.5, 500.0)).color(p.text))
                                .child(text(a.desc.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim).max_lines(1)),
                        ),
                ).child(hairline(p, 60.0));
            }
        }
        let docs: Vec<(usize, &mock_data::Doc)> = mock_data::DOCS.iter().enumerate()
            .filter(|(_, d)| d.title.to_lowercase().contains(&q) || d.body.iter().any(|b| b.to_lowercase().contains(&q)))
            .collect();
        if !docs.is_empty() {
            any_results = true;
            results = results.child(section_label("云文档", p));
            for (i, d) in docs {
                results = results.child(
                    row().w_full().h(56.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
                        .hover_fill(p.hover).press_fill(p.cell_press).key(format!("search-doc-{i}"))
                        .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_doc(i))
                        .child(tile(&icons::DOC, 32.0, p.accent, 8.0))
                        .child(text(d.title.to_string()).font(TextStyle::new(15.0, 500.0)).color(p.text).grow(1.0).min_w(0.0).max_lines(1))
                        .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
                ).child(hairline(p, 60.0));
            }
        }
        if !any_results {
            results = results.child(
                col().w_full().py(60.0).items_center().gap(8.0)
                    .child(icon(&icons::SEARCH, 30.0).color(p.text_muted))
                    .child(text(format!("未找到与“{}”相关的内容", s.mock.search_query.text.trim())).font(TextStyle::new(13.5, 400.0)).color(p.text_dim)),
            );
        }
    }
    root = root.child(results.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full());
    root
}

fn section_label(label: &str, p: &Palette) -> El {
    col().w_full().px(16.0).pt(12.0).pb(6.0)
        .child(text(label.to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim))
}

// ---- Scan (real camera on OpenHarmony through the device bridge) ----

pub fn scan(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let _ = (w, h);
    let mut root = col().w_full().h_full().fill(hx("#101114")).key("scan-page");
    root = root.child(
        row().w_full().h(52.0).px(4.0).center_y()
            .child(icon_button(&icons::BACK, 22.0, Color::WHITE, p).key("scan-back").on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page()))
            .child(el().grow(1.0).center().child(text("扫一扫".to_string()).font(TextStyle::new(17.0, 600.0)).color(Color::WHITE)))
            .child(el().size(36.0, 36.0)),
    );
    let mut body = col().w_full().grow(1.0).items_center().pt(64.0).gap(18.0);
    if s.mock.scan_state == 2 {
        body = body
            .child(
                el().size(240.0, 240.0).radius(14.0).border(2.0, p.accent).center()
                    .child(icon(&icons::SCAN, 110.0).color(mix(255, 255, 255, 0.55))),
            )
            .child(text("正在打开相机…".to_string()).font(TextStyle::new(15.0, 500.0)).color(Color::WHITE))
            .child(text("请将二维码/条码放入取景框内".to_string()).font(TextStyle::new(13.0, 400.0)).color(mix(255, 255, 255, 0.7)));
    } else if s.mock.scan_state == 0 {
        body = body
            .child(
                el().size(240.0, 240.0).radius(14.0).border(2.0, p.accent).center()
                    .child(icon(&icons::SCAN, 110.0).color(mix(255, 255, 255, 0.35))),
            )
            .child(text("使用相机扫描二维码/条码，或从相册选取".to_string()).font(TextStyle::new(13.5, 400.0)).color(mix(255, 255, 255, 0.78)))
            .child(
                el().h(44.0).px(26.0).radius(8.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center().key("scan-run")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.start_scan(false, tx))
                    .child(text("开始扫描".to_string()).font(TextStyle::new(15.5, 600.0)).color(Color::WHITE)),
            )
            .child(
                el().px(8.0).py(6.0).key("scan-album")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.start_scan(true, tx))
                    .child(text("从相册选取".to_string()).font(TextStyle::new(14.0, 400.0)).color(mix(255, 255, 255, 0.7))),
            );
    } else {
        let value = s.mock.scan_result.clone().unwrap_or_default();
        body = body.child(
            col().w(304.0).radius(10.0).fill(p.cell_bg).px(18.0).py(16.0).gap(10.0).items_center().key("scan-result")
                .child(
                    row().items_center().gap(8.0)
                        .child(icon(&icons::CHECK, 20.0).color(p.accent))
                        .child(text("扫描成功".to_string()).font(TextStyle::new(17.0, 600.0)).color(p.text)),
                )
                .child(text(value).font(TextStyle::new(13.5, 400.0)).color(p.link).wrap().max_w_frac(1.0))
                .child(
                    el().h(38.0).px(18.0).radius(6.0).fill(p.accent).center().key("scan-open")
                        .on_press(|st: &mut State, tx: &mut rune::Tx| {
                            let url = st.mock.scan_result.clone().unwrap_or_default();
                            if url.starts_with("http://") || url.starts_with("https://") {
                                if tx.open_url(&url).is_err() {
                                    st.show_toast("无法打开链接", tx);
                                }
                            } else {
                                st.show_toast(format!("扫描内容：{url}"), tx);
                            }
                        })
                        .child(text("打开链接".to_string()).font(TextStyle::new(14.0, 600.0)).color(Color::WHITE)),
                )
                .child(
                    el().h(36.0).px(16.0).radius(6.0).fill(p.input_bg).center().key("scan-again")
                        .on_press(|st: &mut State, tx: &mut rune::Tx| {
                            st.mock.scan_result = None;
                            st.start_scan(false, tx);
                        })
                        .child(text("再扫一次".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.text)),
                ),
        );
    }
    root = root.child(body);
    root
}

// ---- Contact profile ----

pub fn contact_profile(s: &State, p: &Palette) -> El {
    let id = s.selected_contact.clone().unwrap_or_default();
    let contact = s.contacts.iter().find(|c| c.id == id).cloned().unwrap_or_else(|| Contact {
        id: id.clone(),
        name: s.thread_name(&id),
        en_name: None,
        department: String::new(),
        title: String::new(),
        email: None,
        mobile: None,
        avatar_url: None,
    });
    let name = contact.name.clone();
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(28.0);
    content = content.child(
        col().w_full().items_center().fill(p.cell_bg).pt(26.0).pb(20.0).gap(8.0)
            .child(
                row().items_start().gap(14.0).px(20.0)
                    .child(avatar(&contact.id, &name, 76.0, 18.0))
                    .child(
                        col().grow(1.0).min_w(0.0).gap(4.0).pt(6.0)
                            .child(text(name.clone()).font(TextStyle::new(21.0, 700.0)).color(p.text).max_lines(1))
                            .child(
                                text(if contact.title.is_empty() { contact.department.clone() } else { format!("{} · {}", contact.department, contact.title) })
                                    .font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0),
                            )
                            .child(
                                row().items_center().gap(5.0).mt(2.0)
                                    .child(el().size(8.0, 8.0).radius(4.0).fill(hx("#00B365")))
                                    .child(text("在线".to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                            ),
                    ),
            )
            .child(el().h(6.0))
            .child(
                row().w_full().px(20.0).gap(10.0)
                    .child(
                        el().grow(1.0).h(40.0).radius(8.0).fill(p.accent).center().key("cp-message")
                            .on_press(|st: &mut State, _tx: &mut rune::Tx| {
                                let cid = st.selected_contact.clone().unwrap_or_default();
                                if let Some(chat) = st.chats.iter().find(|c| c.id == cid || c.name == st.thread_name(&cid)).map(|c| c.id.clone()) {
                                    st.page = None;
                                    st.select_chat(chat, _tx);
                                } else if st.demo {
                                    let name = st.thread_name(&cid);
                                    let new_id = format!("oc_direct_{cid}");
                                    if !st.chats.iter().any(|c| c.id == new_id) {
                                        st.chats.insert(0, crate::model::Chat {
                                            id: new_id.clone(), kind: "p2p".to_string(), name, description: String::new(),
                                            preview: String::new(), time: String::new(), time_ms: crate::model::now_ms(),
                                            unread: 0, pinned: false, muted: false, bot: false, members: 0, from_event: false,
                                        });
                                    }
                                    st.page = None;
                                    st.select_chat(new_id, _tx);
                                } else {
                                    st.show_toast("仅支持打开已有会话；真实模式请从消息列表进入", _tx);
                                }
                            })
                            .child(row().items_center().gap(6.0)
                                .child(icon(&icons::CHAT, 17.0).color(Color::WHITE))
                                .child(text("发消息".to_string()).font(TextStyle::new(14.5, 600.0)).color(Color::WHITE))),
                    )
                    .child(
                        el().grow(1.0).h(40.0).radius(8.0).fill(p.input_bg).center().key("cp-call")
                            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                                let cid = st.selected_contact.clone().unwrap_or_default();
                                if !st.demo {
                                    st.show_toast("演示模式或示例通话支持本地音视频", tx);
                                    return;
                                }
                                st.page = None;
                                st.call_contact(cid, tx);
                            })
                            .child(row().items_center().gap(6.0)
                                .child(icon(&icons::CALL, 17.0).color(p.accent))
                                .child(text("音视频通话".to_string()).font(TextStyle::new(14.5, 600.0)).color(p.accent))),
                    ),
            ),
    );
    let rows: Vec<(&str, String)> = vec![
        ("部门", contact.department.clone()),
        ("职位", if contact.title.is_empty() { "—".into() } else { contact.title.clone() }),
        ("邮箱", contact.email.clone().unwrap_or_else(|| "—".into())),
        ("手机", contact.mobile.clone().unwrap_or_else(|| "—".into())),
        ("Open ID", contact.id.clone()),
    ];
    let mut info = col().w_full().fill(p.cell_bg);
    for (i, (label, value)) in rows.iter().enumerate() {
        if i > 0 {
            info = info.child(hairline(p, 16.0));
        }
        info = info.child(
            row().w_full().min_h(50.0).px(16.0).py(10.0).center_y().gap(12.0)
                .child(text(label.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_dim).w(60.0))
                .child(text(value.clone()).font(TextStyle::new(14.5, 500.0)).color(p.text).grow(1.0).min_w(0.0).wrap()),
        );
    }
    content = content.child(info);
    page_shell("个人名片", p, content, "contact-profile-scroll")
}

// ---- Docs ----

pub fn doc_viewer(s: &State, p: &Palette) -> El {
    let d = &mock_data::DOCS[s.mock.selected_doc.min(mock_data::DOCS.len() - 1)];
    let mut content = col().w_full().fill(p.cell_bg).px(18.0).py(18.0).gap(12.0);
    content = content
        .child(text(d.title.to_string()).font(TextStyle::new(21.0, 700.0)).color(p.text).wrap().max_w_frac(1.0))
        .child(text(format!("{} · 更新于 {}", d.owner, d.updated)).font(TextStyle::new(12.0, 400.0)).color(p.text_muted));
    for para in d.body {
        content = content.child(text(para.to_string()).font(TextStyle::new(15.0, 400.0).lh(23.0)).color(p.text).wrap().max_w_frac(1.0));
    }
    content = content.child(el().h(8.0)).child(
        row().w_full().gap(10.0)
            .child(
                el().grow(1.0).h(40.0).radius(8.0).fill(p.accent).center().key("doc-open-web")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| {
                        if tx.open_url("https://www.feishu.cn/product/docs").is_err() {
                            st.show_toast("无法打开链接", tx);
                        }
                    })
                    .child(text("在飞书文档中打开".to_string()).font(TextStyle::new(14.0, 600.0)).color(Color::WHITE)),
            )
            .child(
                el().grow(1.0).h(40.0).radius(8.0).fill(p.input_bg).center().key("doc-share")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| {
                        if let Some(chat) = st.selected.clone() {
                            let _ = st.push_outgoing_to(&chat, crate::model::MsgKind::Link, d.title.to_string(), tx);
                            st.show_toast("已发送到当前会话", tx);
                        } else {
                            st.show_toast("已复制文档链接（演示）", tx);
                        }
                    })
                    .child(text("分享到会话".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.accent)),
            ),
    );
    page_shell("云文档", p, content, "doc-scroll")
}

// ---- Workspace apps ----

pub fn app_calendar(p: &Palette) -> El {
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(28.0);
    content = content.child(
        col().w_full().px(16.0).pt(14.0).gap(8.0)
            .child(text("今天 · 日程".to_string()).font(TextStyle::new(13.0, 600.0)).color(p.text_dim))
            .child(
                col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(12.0).gap(6.0)
                    .child(row().items_center().gap(8.0)
                        .child(icon(&icons::CALENDAR, 18.0).color(p.accent))
                        .child(text("下午 15:00 产品评审会".to_string()).font(TextStyle::new(16.0, 600.0)).color(p.text)))
                    .child(text("3F 会议室 · 张伟、陈默、苏晴等 6 人".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
            ),
    );
    let mut list = col().w_full().px(12.0).fill(p.cell_bg);
    for (i, e) in mock_data::EVENTS.iter().enumerate() {
        if i > 0 {
            list = list.child(hairline(p, 74.0));
        }
        list = list.child(
            row().w_full().h(66.0).px(12.0).center_y().gap(12.0).key(format!("cal-event-{i}"))
                .child(
                    col().w(48.0).items_center().gap(2.0)
                        .child(text(e.time.to_string()).font(TextStyle::new(15.0, 600.0)).color(p.text))
                        .child(text(e.end.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text_muted)),
                )
                .child(el().w(3.0).h(34.0).radius(1.5).fill(hx("#3370FF")))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(e.title.to_string()).font(TextStyle::new(15.5, 500.0)).color(p.text))
                        .child(text(e.place.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        );
    }
    content = content.child(
        col().w_full().gap(8.0).pt(8.0).px(16.0)
            .child(text("全部日程".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim))
            .child(list.radius(12.0)),
    );
    page_shell("日历", p, content, "calendar-scroll")
}

pub fn app_task(s: &State, p: &Palette) -> El {
    let done = s.mock.tasks_done.len();
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(28.0);
    content = content.child(
        col().w_full().px(16.0).pt(14.0).gap(6.0)
            .child(text(format!("待办任务 · {done}/{} 已完成", mock_data::TASKS.len())).font(TextStyle::new(13.0, 600.0)).color(p.text_dim))
            .child(
                el().w_full().h(6.0).radius(3.0).fill(p.input_bg)
                    .child(el().w((360.0 * done as f32 / mock_data::TASKS.len() as f32).max(0.0)).h(6.0).radius(3.0).fill(p.accent)),
            ),
    );
    let mut list = col().w_full().px(12.0).fill(p.cell_bg);
    for (i, (title, due, _)) in mock_data::TASKS.iter().enumerate() {
        let checked = s.mock.tasks_done.contains(&i);
        if i > 0 {
            list = list.child(hairline(p, 62.0));
        }
        list = list.child(
            row().w_full().h(58.0).px(12.0).center_y().gap(10.0).key(format!("task-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if let Some(pos) = st.mock.tasks_done.iter().position(|&x| x == i) {
                        st.mock.tasks_done.remove(pos);
                    } else {
                        st.mock.tasks_done.push(i);
                    }
                    tx.wake_after(std::time::Duration::from_millis(30));
                })
                .child(
                    el().size(22.0, 22.0).radius(11.0)
                        .fill(if checked { p.accent } else { p.input_bg })
                        .border(1.5, if checked { p.accent } else { p.border }).center()
                        .child(if checked { icon(&icons::CHECK, 14.0).color(Color::WHITE) } else { el().size(0.0, 0.0) }),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(
                            text(title.to_string()).font(TextStyle::new(15.5, if checked { 400.0 } else { 500.0 }))
                                .color(if checked { p.text_muted } else { p.text }).max_lines(1),
                        )
                        .child(text(due.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                ),
        );
    }
    content = content.child(list.radius(12.0));
    page_shell("任务", p, content, "task-scroll")
}

pub fn app_approval(s: &State, p: &Palette) -> El {
    let mut content = col().w_full().fill(p.list_bg).px(12.0).pt(12.0).gap(10.0).pb(28.0);
    for (i, a) in mock_data::APPROVALS.iter().enumerate() {
        let approved = s.mock.approved.contains(&i);
        let state = if approved { "已通过" } else { a.state };
        let state_color = if state == "已通过" { hx("#00B365") } else { hx("#FF8800") };
        let mut card = col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(14.0).gap(8.0).key(format!("approval-{i}"))
            .child(
                row().items_center().gap(10.0)
                    .child(tile(&icons::APPROVAL, 36.0, hx("#F54A45"), 9.0))
                    .child(
                        col().grow(1.0).min_w(0.0).gap(2.0)
                            .child(text(a.title.to_string()).font(TextStyle::new(15.5, 600.0)).color(p.text).max_lines(1))
                            .child(text(format!("申请人：{}", a.applicant)).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                    )
                    .child(el().px(8.0).py(3.0).radius(4.0).fill(mix(0, 0, 0, 0.04))
                        .child(text(state.to_string()).font(TextStyle::new(11.5, 600.0)).color(state_color))),
            )
            .child(text(a.detail.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim));
        if state == "待审批" && !approved {
            card = card.child(
                row().w_full().gap(10.0).pt(2.0)
                    .child(
                        el().grow(1.0).h(36.0).radius(8.0).fill(p.input_bg).center().key(format!("approval-reject-{i}"))
                            .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                                st.show_toast("已拒绝（演示）", tx);
                            })
                            .child(text("拒绝".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.text_dim)),
                    )
                    .child(
                        el().grow(1.0).h(36.0).radius(8.0).fill(p.accent).center().key(format!("approval-ok-{i}"))
                            .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                                st.mock.approved.push(i);
                                st.show_toast("已通过审批", tx);
                            })
                            .child(text("通过".to_string()).font(TextStyle::new(14.0, 600.0)).color(Color::WHITE)),
                    ),
            );
        }
        content = content.child(card);
    }
    page_shell("审批", p, content, "approval-scroll")
}

pub fn app_attendance(s: &State, p: &Palette) -> El {
    let now = model_hm();
    let now_press = now.clone();
    let mut content = col().w_full().items_center().fill(p.list_bg).pt(26.0).pb(28.0).gap(10.0).px(16.0);
    content = content
        .child(text("今日考勤".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim))
        .child(text(now.clone()).font(TextStyle::new(44.0, 700.0)).color(p.text))
        .child(
            el().size(160.0, 160.0).radius(80.0).mt(14.0)
                .fill(if s.mock.checked_in { mix(0, 179, 101, 0.14) } else { mix(51, 112, 255, 0.12) })
                .center().key("attendance-punch")
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    if st.mock.checked_in {
                        st.show_toast("今日已打卡，无需重复打卡", tx);
                    } else {
                        st.mock.checked_in = true;
                        st.show_toast(format!("打卡成功 · {now_press}"), tx);
                    }
                })
                .child(
                    col().items_center().gap(6.0)
                        .child(icon(if s.mock.checked_in { &icons::CHECK } else { &icons::ATTENDANCE }, 54.0)
                            .color(if s.mock.checked_in { hx("#00B365") } else { p.accent }))
                        .child(text(if s.mock.checked_in { "已打卡" } else { "点击打卡" }.to_string())
                            .font(TextStyle::new(17.0, 600.0)).color(if s.mock.checked_in { hx("#00B365") } else { p.accent })),
                ),
        )
        .child(text(if s.mock.checked_in { "上班打卡成功，下班记得打卡" } else { "尚未打卡" }.to_string())
            .font(TextStyle::new(13.0, 400.0)).color(p.text_dim))
        .child(el().h(8.0))
        .child(
            col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(12.0).gap(4.0)
                .child(text("考勤组 · 产品研发部".to_string()).font(TextStyle::new(14.5, 600.0)).color(p.text))
                .child(text("工作时间 09:30 - 18:30 · 地点：公司办公区".to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
        );
    page_shell("考勤", p, content, "attendance-scroll")
}

fn model_hm() -> String {
    crate::model::hm_from_ms(crate::model::now_ms())
}

pub fn app_bitable(p: &Palette) -> El {
    let rows = [
        ("星河科技", "王磊", "跟进中", "¥ 120,000"),
        ("云杉网络", "张伟", "已签约", "¥ 86,000"),
        ("晨光制造", "李娜", "待报价", "¥ 45,000"),
        ("蓝鲸传媒", "苏晴", "跟进中", "¥ 60,000"),
    ];
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(28.0);
    content = content.child(
        text("客户反馈与商机 · 多维表格".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0).pt(12.0),
    );
    let mut table = col().w_full().fill(p.cell_bg);
    table = table.child(
        row().w_full().h(40.0).px(12.0).center_y().fill(p.input_bg)
            .child(text("客户".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).w(104.0))
            .child(text("负责人".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).w(64.0))
            .child(text("状态".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).w(64.0))
            .child(text("金额".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).grow(1.0)),
    );
    for (i, (client, owner, state, amount)) in rows.iter().enumerate() {
        if i > 0 {
            table = table.child(hairline(p, 12.0));
        }
        let state_color = match *state { "已签约" => hx("#00B365"), "待报价" => hx("#FF8800"), _ => p.accent };
        table = table.child(
            row().w_full().h(46.0).px(12.0).center_y()
                .child(text(client.to_string()).font(TextStyle::new(13.5, 500.0)).color(p.text).w(104.0).max_lines(1))
                .child(text(owner.to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).w(64.0))
                .child(text(state.to_string()).font(TextStyle::new(12.5, 600.0)).color(state_color).w(64.0))
                .child(text(amount.to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text).grow(1.0)),
        );
    }
    content = content.child(table.radius(12.0));
    page_shell("多维表格", p, content, "bitable-scroll")
}

pub fn app_doc(p: &Palette) -> El {
    let mut content = col().w_full().fill(p.list_bg).pb(28.0);
    content = content.child(text("最近文档".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0).pt(12.0).pb(6.0));
    let mut list = col().w_full().fill(p.cell_bg);
    for (i, d) in mock_data::DOCS.iter().enumerate() {
        if i > 0 {
            list = list.child(hairline(p, 64.0));
        }
        let owner = d.owner.to_string();
        let updated = d.updated.to_string();
        list = list.child(
            row().w_full().h(62.0).px(16.0).center_y().gap(12.0).key(format!("app-doc-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_doc(i))
                .child(tile(&icons::DOC, 38.0, hx("#3370FF"), 9.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(d.title.to_string()).font(TextStyle::new(15.0, 500.0)).color(p.text).max_lines(1))
                        .child(text(format!("{owner} · {updated}")).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                )
                .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
        );
    }
    content = content.child(list);
    page_shell("云文档", p, content, "app-doc-scroll")
}

pub fn app_generic(s: &State, p: &Palette) -> El {
    let app = mock_data::app_def(&s.mock.app).unwrap_or(&mock_data::APPS[0]);
    let mut content = col().w_full().items_center().fill(p.list_bg).pt(36.0).pb(28.0).gap(10.0).px(24.0);
    content = content
        .child(el().size(72.0, 72.0).radius(18.0).fill(hx(app.color)).center().child(icon(icon_by_name(app.icon), 38.0).color(Color::WHITE)))
        .child(text(app.name.to_string()).font(TextStyle::new(22.0, 700.0)).color(p.text))
        .child(text(app.desc.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0))
        .child(el().h(10.0))
        .child(
            col().w_full().radius(12.0).fill(p.cell_bg).px(16.0).py(14.0).gap(6.0)
                .child(text("示例入口".to_string()).font(TextStyle::new(14.5, 600.0)).color(p.text))
                .child(text(format!("「{}」是飞书工作台中的开放应用。本示例展示工作台的应用入口与页面框架，具体业务在飞书开放平台对应应用中完成。", app.name)).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
        )
        .child(
            el().h(44.0).px(22.0).radius(8.0).fill(p.accent).center().mt(8.0).key("app-open-web")
                .on_press(|st: &mut State, tx: &mut rune::Tx| {
                    if tx.open_url("https://www.feishu.cn/").is_err() {
                        st.show_toast("无法打开链接", tx);
                    }
                })
                .child(text("打开飞书网页版".to_string()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)),
        );
    page_shell(app.name, p, content, "app-generic-scroll")
}



// ---- Saved bot accounts (multi-bot chooser) ----

pub fn accounts_page(s: &State, p: &Palette) -> El {
    let mut content = col().w_full().fill(p.list_bg).gap(8.0).pb(28.0);
    content = content.child(
        text("已保存的机器人 · 点击切换登录".to_string())
            .font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0).pt(12.0),
    );
    let mut list = col().w_full().fill(p.cell_bg);
    if s.accounts.is_empty() {
        list = list.child(
            row().w_full().px(16.0).py(18.0)
                .child(text("还没有保存的机器人".to_string()).font(TextStyle::new(14.0, 400.0)).color(p.text_dim)),
        );
    }
    for (i, acc) in s.accounts.iter().enumerate() {
        if i > 0 {
            list = list.child(hairline(p, 68.0));
        }
        let key = acc.key.clone();
        let key_remove = acc.key.clone();
        let active = s.active_key == acc.key;
        let mode = if acc.is_oauth() { "个人身份 · OAuth" } else { "应用身份 · Bot" };
        let sub = format!("{mode} · {}", acc.app_id);
        list = list.child(
            row().w_full().h(68.0).px(16.0).center_y().gap(12.0).key(format!("account-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.choose_account(&key, tx))
                .child(avatar(&acc.key, &acc.name, 42.0, 10.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(
                            row().items_center().gap(6.0)
                                .child(text(acc.name.clone()).font(TextStyle::new(15.5, 500.0)).color(p.text).max_lines(1))
                                .child(if active {
                                    el().px(5.0).py(1.5).radius(3.0).fill(mix(0, 179, 101, 0.14))
                                        .child(text("当前登录".to_string()).font(TextStyle::new(9.5, 600.0)).color(hx("#00B365")))
                                } else { el().size(0.0, 0.0) }),
                        )
                        .child(text(sub).font(TextStyle::new(11.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(
                    el().px(8.0).py(4.0).radius(6.0).key(format!("account-remove-{i}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.remove_account(&key_remove, tx))
                        .child(text("移除".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.danger)),
                ),
        );
    }
    content = content.child(list);
    content = content.child(
        row().w_full().px(16.0).pt(8.0)
            .child(
                el().w_full().h(44.0).radius(8.0).fill(p.accent).center().key("accounts-add")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| {
                        st.logout(tx);
                        st.login_show_add = true;
                    })
                    .child(text("添加 / 授权新 bot".to_string()).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)),
            ),
    );
    content = content.child(
        text("每个 bot 使用各自的 App ID / App Secret（应用身份）或飞书授权登录（个人身份 OAuth）。切换 bot 会断开当前 bot 并连接所选 bot。".to_string())
            .font(TextStyle::new(11.5, 400.0)).color(p.text_muted).px(16.0).pt(6.0).wrap().max_w_frac(1.0),
    );
    page_shell("机器人与账号", p, content, "accounts-scroll")
}
