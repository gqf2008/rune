//! Discover sub-pages: 扫一扫, 摇一摇, 视频号, 直播, 看一看, 搜一搜, 附近, 购物, 游戏, 小程序.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::theme::{Palette, avatar_colors, hx, mix};
use crate::ui::common::{avatar, hairline, icon_button, page_shell, tile};
use crate::ui::moments::search_field;

pub fn scan(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let mut root = col().w_full().h_full().fill(hx("#101010"));
    root = root.child(
        row().w_full().h(52.0).px(4.0).center_y()
            .child(
                icon_button(&icons::BACK, 22.0, Color::WHITE, p).key("scan-back")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page()),
            )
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
        let url = s.mock.scan_result.clone().unwrap_or_default();
        body = body.child(
            col().w(304.0).radius(10.0).fill(p.cell_bg).px(18.0).py(16.0).gap(10.0).items_center().key("scan-result")
                .child(
                    row().items_center().gap(8.0)
                        .child(icon(&icons::CHECK, 20.0).color(p.accent))
                        .child(text("扫描成功".to_string()).font(TextStyle::new(17.0, 600.0)).color(p.text)),
                )
                .child(text(url).font(TextStyle::new(13.5, 400.0)).color(p.link).wrap().max_w_frac(1.0))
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
    let _ = (w, h);
    root
}

pub fn shake(s: &State, p: &Palette) -> El {
    let mut body = col().w_full().items_center().pt(44.0).px(24.0).gap(16.0);
    body = body
        .child(
            el().size(120.0, 120.0).radius(60.0).fill(mix(61, 139, 253, 0.14)).center()
                .child(icon(&icons::SHAKE, 58.0).color(hx("#3D8BFD"))),
        )
        .child(text("摇一摇，找到附近的人".to_string()).font(TextStyle::new(17.0, 600.0)).color(p.text))
        .child(text("晃动手机（或点击下方按钮）发现此刻也在摇一摇的人".to_string()).font(TextStyle::new(13.0, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0))
        .child(
            el().h(44.0).px(28.0).radius(22.0).fill(p.accent).hover_fill(p.accent_press).press_fill(p.accent_press).center().key("shake-run")
                .on_press(|st: &mut State, tx: &mut rune::Tx| st.mock_shake(tx))
                .child(text("模拟摇动".to_string()).font(TextStyle::new(15.5, 600.0)).color(Color::WHITE)),
        );
    if let Some(i) = s.mock.shake_result {
        let who = &mock_data::NEARBY[i.min(mock_data::NEARBY.len() - 1)];
        body = body.child(
            row().w_full().mt(12.0).px(16.0).py(14.0).radius(8.0).fill(p.cell_bg).center_y().gap(12.0).key(format!("shake-result-{i}"))
                .child(avatar(who.name, who.name, 46.0, 23.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(4.0)
                        .child(text(who.name.to_string()).font(TextStyle::new(16.0, 600.0)).color(p.text))
                        .child(text(who.desc.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
                )
                .child(
                    el().h(32.0).px(12.0).radius(6.0).fill(p.accent).center().key("shake-hi")
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("已向 {} 打招呼（演示）", who.name), tx))
                        .child(text("打招呼".to_string()).font(TextStyle::new(13.5, 600.0)).color(Color::WHITE)),
                ),
        );
    }
    page_shell("摇一摇", p, body, "shake-page")
}

fn video_card(v: &mock_data::Video, idx: usize, p: &Palette, key: &str) -> El {
    let (c1, c2) = (hx(v.color), mix(25, 25, 45, 0.92));
    let title = v.title;
    let is_live = v.live;
    let mut card = col().w_full().fill(p.cell_bg).key(key.to_string());
    card = card.child(
        el().w_full().h(176.0).linear_gradient(0.8, [(0.0, c1), (1.0, c2)]).center()
            .key(format!("{key}-thumb"))
            .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                if is_live { st.show_toast(format!("进入直播间：{title}（演示）"), tx) }
                else { st.show_toast(format!("播放视频：{title}（演示）"), tx) }
            })
            .child(
                el().size(52.0, 52.0).radius(26.0).fill(mix(0, 0, 0, 0.35)).center()
                    .child(icon(if v.live { &icons::VIDEO } else { &icons::PLAY }, 24.0).color(Color::WHITE)),
            ),
    );
    let (av_c1, av_c2) = avatar_colors(v.author);
    card = card.child(
        row().w_full().px(12.0).py(10.0).gap(10.0).items_start()
            .child(
                el().size(34.0, 34.0).radius(17.0).center().linear_gradient(1.0, [(0.0, av_c1), (1.0, av_c2)])
                    .child(text(crate::theme::initial(v.author)).font(TextStyle::new(14.0, 600.0)).color(Color::WHITE)),
            )
            .child(
                col().grow(1.0).min_w(0.0).gap(4.0)
                    .child(
                        row().items_center().gap(6.0)
                            .child(text(v.author.to_string()).font(TextStyle::new(13.5, 600.0)).color(p.text))
                            .child(
                                text(format!("· {}", v.duration)).font(TextStyle::new(12.0, 400.0)).color(p.text_muted),
                            ),
                    )
                    .child(text(v.title.to_string()).font(TextStyle::new(15.0, 400.0).lh(21.0)).color(p.text).wrap().max_w_frac(1.0))
                    .child(
                        row().items_center().gap(4.0)
                            .child(if v.live { icon(&icons::VIDEO, 12.0).color(p.danger) } else { icon(&icons::STAR, 12.0).color(p.danger) })
                            .child(text(if v.live { v.likes.to_string() } else { format!("{} 赞", v.likes) }).font(TextStyle::new(12.0, 400.0)).color(p.text_dim)),
                    ),
            ),
    );
    let _ = idx;
    card
}

fn video_list(title: &str, items: &[mock_data::Video], p: &Palette, key: &str) -> El {
    let mut list = col().w_full().key(key.to_string());
    for (i, v) in items.iter().enumerate() {
        list = list.child(video_card(v, i, p, &format!("{key}-{i}"))).child(el().h(8.0).w_full().fill(p.list_bg));
    }
    page_shell(title, p, list, &format!("{key}-page"))
}

pub fn channels(p: &Palette) -> El {
    video_list("视频号", mock_data::VIDEOS, p, "channels")
}

pub fn live(p: &Palette) -> El {
    video_list("直播", mock_data::LIVES, p, "live")
}

fn article_rows(filter: Option<&str>, p: &Palette, key: &str) -> Vec<El> {
    let q = filter.map(|q| q.to_lowercase());
    let mut rows = Vec::new();
    for (i, art) in mock_data::ARTICLES.iter().enumerate() {
        if let Some(q) = &q {
            if !q.is_empty() && !art.title.to_lowercase().contains(q) && !art.summary.to_lowercase().contains(q) && !art.body.to_lowercase().contains(q) {
                continue;
            }
        }
        let (c1, c2) = (hx(art.color), mix(30, 30, 60, 0.9));
        rows.push(
            row().w_full().px(16.0).py(12.0).gap(10.0).fill(p.cell_bg).items_start()
                .hover_fill(p.hover).press_fill(p.cell_press).key(format!("{key}-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.open_article(i);
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(
                    col().grow(1.0).min_w(0.0).gap(6.0)
                        .child(text(art.title.to_string()).font(TextStyle::new(15.5, 500.0).lh(21.0)).color(p.text).wrap().max_w_frac(1.0))
                        .child(text(art.summary.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(2).wrap().max_w_frac(1.0))
                        .child(
                            row().gap(6.0)
                                .child(text(art.source.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.link))
                                .child(text(art.time.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
                        ),
                )
                .child(
                    el().size(88.0, 66.0).radius(4.0).linear_gradient(0.9, [(0.0, c1), (1.0, c2)]).center()
                        .child(icon(&icons::EYE, 22.0).color(mix(255, 255, 255, 0.8))),
                ),
        );
    }
    rows
}

pub fn look(p: &Palette) -> El {
    let mut list = col().w_full().key("look-list");
    for r in article_rows(None, p, "look") {
        list = list.child(r).child(hairline(p, 0.0));
    }
    page_shell("看一看", p, list, "look-page")
}

pub fn search_web(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(
        row().w_full().h(54.0).px(8.0).center_y().gap(8.0).fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(search_field(s, p))
            .child(
                el().px(6.0).py(8.0).key("searchweb-cancel")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page())
                    .child(text("取消".to_string()).font(TextStyle::new(15.0, 400.0)).color(p.text)),
            ),
    );
    let q = s.mock.search_query.text.trim().to_lowercase();
    let mut list = col().w_full().key(format!("searchweb-{q}"));
    if q.is_empty() {
        list = list.child(col().w_full().px(16.0).pt(14.0).gap(8.0)
            .child(text("搜索指定内容".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)));
        let mut chips = row().w_full().px(16.0).pt(4.0).gap(8.0);
        for hot in ["摄影", "红烧排骨", "OpenHarmony", "周末"] {
            chips = chips.child(
                el().px(12.0).h(32.0).radius(16.0).fill(p.cell_bg).center().key(format!("web-hot-{hot}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        st.mock.search_query.insert(hot);
                        tx.wake_after(std::time::Duration::from_millis(40));
                    })
                    .child(text(hot.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.link)),
            );
        }
        list = list.child(chips).child(el().h(8.0).w_full().fill(p.cell_bg));
    }
    let rows = article_rows(if q.is_empty() { None } else { Some(&q) }, p, "web");
    if rows.is_empty() {
        list = list.child(
            col().w_full().py(50.0).items_center()
                .child(text("没有找到相关结果，换个词试试".to_string()).font(TextStyle::new(14.0, 400.0)).color(p.text_dim)),
        );
    } else {
        for r in rows {
            list = list.child(r).child(hairline(p, 0.0));
        }
    }
    root = root.child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}

pub fn nearby(p: &Palette) -> El {
    let mut list = col().w_full().key("nearby-list");
    for (i, it) in mock_data::NEARBY.iter().enumerate() {
        let name = it.name;
        list = list.child(
            row().w_full().h(62.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("nearby-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("查看附近：{name}（演示）"), tx))
                .child(tile(&icons::LOCATION, 36.0, hx(it.color), 18.0))
                .child(
                    col().grow(1.0).min_w(0.0).gap(3.0)
                        .child(text(it.name.to_string()).font(TextStyle::new(16.0, 500.0)).color(p.text))
                        .child(text(it.desc.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                ),
        ).child(hairline(p, 64.0));
    }
    page_shell("附近", p, list, "nearby-page")
}

pub fn shopping(p: &Palette) -> El {
    let mut list = col().w_full().key("shopping-list");
    for (i, g) in mock_data::GOODS.iter().enumerate() {
        let name = g.name;
        list = list.child(
            row().w_full().px(14.0).py(12.0).gap(12.0).fill(p.cell_bg).items_center().key(format!("good-wrap-{i}"))
                .child(
                    el().size(68.0, 68.0).radius(8.0).fill(hx(g.color)).center()
                        .child(text(g.icon.to_string()).font(TextStyle::new(30.0, 400.0)).color(Color::WHITE)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(5.0)
                        .child(text(g.name.to_string()).font(TextStyle::new(15.5, 500.0)).color(p.text).max_lines(2).wrap().max_w_frac(1.0))
                        .child(text(g.sales.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted))
                        .child(
                            row().items_center().gap(8.0)
                                .child(text(g.price.to_string()).font(TextStyle::new(16.0, 700.0)).color(p.danger).grow(1.0)),
                        ),
                )
                .child(
                    el().h(32.0).px(12.0).radius(16.0).fill(p.accent).center().key(format!("buy-{i}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("已下单：{name}（演示）"), tx))
                        .child(text("购买".to_string()).font(TextStyle::new(13.5, 600.0)).color(Color::WHITE)),
                ),
        ).child(el().h(1.0).w_full().fill(p.border));
    }
    page_shell("购物", p, list, "shopping-page")
}

pub fn games(p: &Palette) -> El {
    let mut list = col().w_full().key("games-list");
    for (i, g) in mock_data::GAMES.iter().enumerate() {
        let name = g.name;
        list = list.child(
            row().w_full().px(14.0).py(12.0).gap(12.0).fill(p.cell_bg).items_center()
                .child(
                    el().size(56.0, 56.0).radius(12.0).fill(hx(g.color)).center()
                        .child(text(g.icon.to_string()).font(TextStyle::new(26.0, 400.0)).color(Color::WHITE)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(4.0)
                        .child(text(g.name.to_string()).font(TextStyle::new(16.0, 600.0)).color(p.text))
                        .child(text(g.sales.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
                )
                .child(
                    el().h(32.0).px(14.0).radius(16.0).fill(mix(7, 193, 96, 0.14)).center().key(format!("play-game-{i}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("开始游戏：{name}（演示）"), tx))
                        .child(text("开始".to_string()).font(TextStyle::new(13.5, 600.0)).color(p.accent)),
                ),
        ).child(hairline(p, 82.0));
    }
    page_shell("游戏", p, list, "games-page")
}

pub fn mini_programs(p: &Palette) -> El {
    let mut list = col().w_full().px(12.0).pt(14.0).gap(6.0).key("mini-list");
    for chunk in mock_data::MINIS.chunks(4) {
        let mut r = row().w_full().pb(6.0);
        for it in chunk {
            let name = it.name;
            r = r.child(
                col().grow(1.0).items_center().gap(6.0).py(6.0).key(format!("mini-{name}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast(format!("打开小程序：{name}（演示）"), tx))
                    .child(
                        el().size(54.0, 54.0).radius(14.0).fill(mix(0, 0, 0, 0.0)).center()
                            .child(
                                el().size(52.0, 52.0).radius(13.0).fill(hx(it.color)).center()
                                    .child(text(it.name.chars().next().unwrap_or('小').to_string()).font(TextStyle::new(20.0, 600.0)).color(Color::WHITE)),
                            ),
                    )
                    .child(text(it.name.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text).max_lines(1)),
            );
        }
        list = list.child(r);
    }
    page_shell("小程序", p, list, "mini-page")
}
