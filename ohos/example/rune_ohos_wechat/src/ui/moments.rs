//! 朋友圈 feed, article reader and search pages.

use rune::{Align, El, ScrollSpec, TextStyle, col, el, icon, row, text, text_input};

use crate::State;
use crate::icons;
use crate::mock_data;
use crate::theme::{Palette, avatar_colors, hx, mix};
use crate::ui::common::{avatar, back_title_bar, hairline, icon_button, tile};

fn photo_tile(seed: &str, w: f32, h: f32, radius: f32) -> El {
    let (c1, c2) = avatar_colors(seed);
    el().w(w).h(h).radius(radius).clip_rounded(radius).linear_gradient(0.8, [(0.0, c1), (1.0, c2)]).center()
        .child(icon(&icons::IMAGE, (w.min(h) * 0.28).max(16.0)).color(mix(255, 255, 255, 0.82)))
}

pub fn moments_page(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    let cover = el().w_full().h(232.0).linear_gradient(0.7, [(0.0, hx("#3D8BFD")), (1.0, hx("#1E5BB8"))])
        .child(
            row().absolute(0.0, 8.0).w_full().px(4.0).center_y()
                .child(
                    icon_button(&icons::BACK, 22.0, rune::Color::WHITE, p).key("moments-back")
                        .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page()),
                )
                .child(el().grow(1.0))
                .child(
                    icon_button(&icons::CAMERA, 22.0, rune::Color::WHITE, p).key("moments-post")
                        .on_press(|st: &mut State, tx: &mut rune::Tx| st.show_toast("发表朋友圈（演示）", tx)),
                ),
        )
        .child(
            row().absolute(18.0, 118.0).items_center().gap(12.0)
                .child(
                    el().size(70.0, 70.0).radius(8.0).border(2.0, rune::Color::WHITE).clip_rounded(8.0)
                        .child(avatar("me-avatar", "演示账号", 66.0, 6.0)),
                )
                .child(text("演示账号".to_string()).font(TextStyle::new(18.0, 600.0)).color(rune::Color::WHITE)),
        );
    root = root.child(cover);

    let mut feed = col().w_full().key("moments-feed");
    for (i, post) in mock_data::POSTS.iter().enumerate() {
        let liked = s.mock.liked_posts.contains(&i);
        let mut card = row().w_full().items_start().px(16.0).py(14.0).gap(10.0).fill(p.cell_bg)
            .child(avatar(post.author_id, post.author, 42.0, 4.0));
        let mut body = col().grow(1.0).min_w(0.0).gap(7.0)
            .child(text(post.author.to_string()).font(TextStyle::new(15.5, 600.0)).color(p.link))
            .child(text(post.text.to_string()).font(TextStyle::new(15.5, 400.0).lh(22.0)).color(p.text).wrap().max_w_frac(1.0));
        if post.images == 1 {
            body = body.child(
                el().key(format!("moments-img-{i}"))
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        st.mock.article = i;
                        st.show_toast(format!("{}：查看图片（演示）", post.author), tx);
                    })
                    .child(photo_tile(&format!("{}-{i}", post.author_id), 196.0, 132.0, 4.0)),
            );
        } else if post.images > 1 {
            let mut grid = row().gap(4.0);
            for k in 0..post.images.min(9) {
                grid = grid.child(photo_tile(&format!("{}-{i}-{k}", post.author_id), 78.0, 78.0, 3.0));
            }
            body = body.child(grid);
        }
        // time + like
        let mut meta = row().w_full().center_y().gap(6.0)
            .child(text(post.time.to_string()).font(TextStyle::new(12.0, 400.0)).color(p.text_muted))
            .child(el().grow(1.0));
        meta = meta.child(
            el().px(8.0).py(3.0).radius(4.0).hover_fill(p.hover).press_fill(p.cell_press).key(format!("moments-like-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.toggle_like(i);
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(
                    text(if liked { "已赞".to_string() } else { "赞".to_string() })
                        .font(TextStyle::new(12.5, 500.0)).color(if liked { p.accent } else { p.link }),
                ),
        );
        // comment action
        meta = meta.child(
            el().px(8.0).py(3.0).radius(4.0).hover_fill(p.hover).press_fill(p.cell_press).key(format!("moments-comment-{i}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| st.show_toast("评论（演示）：点个赞吧", tx))
                .child(text("评论".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.link)),
        );
        body = body.child(meta);

        let mut likes: Vec<&str> = post.likes.to_vec();
        if liked && !likes.contains(&"我") {
            likes.push("我");
        }
        if !likes.is_empty() || !post.comments.is_empty() {
            let mut box_el = col().w_full().fill(p.pinned_bg).radius(4.0).px(8.0).py(6.0).gap(4.0);
            if !likes.is_empty() {
                box_el = box_el.child(
                    row().items_start().gap(4.0)
                        .child(text("♥".to_string()).font(TextStyle::new(12.5, 500.0)).color(p.danger))
                        .child(text(likes.join("，")).font(TextStyle::new(13.0, 400.0)).color(p.link).wrap().max_w_frac(1.0)),
                );
            }
            for (who, what) in post.comments {
                box_el = box_el.child(
                    text(format!("{who}：{what}")).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap().max_w_frac(1.0),
                );
            }
            body = body.child(box_el);
        }
        card = card.child(body);
        feed = feed.child(card).child(hairline(p, 0.0));
    }
    root = root.child(feed.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}

pub fn article_page(s: &State, p: &Palette) -> El {
    let art = &mock_data::ARTICLES[s.mock.article.min(mock_data::ARTICLES.len() - 1)];
    let mut root = col().w_full().h_full().fill(p.cell_bg);
    root = root.child(back_title_bar("文章", p, |st| st.close_page()));
    let mut body = col().w_full().px(18.0).py(16.0).gap(12.0).key(format!("article-{}", s.mock.article));
    body = body
        .child(text(art.title.to_string()).font(TextStyle::new(20.5, 700.0).lh(28.0)).color(p.text).wrap().max_w_frac(1.0))
        .child(
            row().items_center().gap(8.0)
                .child(text(art.source.to_string()).font(TextStyle::new(13.0, 500.0)).color(p.link))
                .child(text(art.time.to_string()).font(TextStyle::new(12.5, 400.0)).color(p.text_muted)),
        );
    let (c1, c2) = (hx(art.color), mix(30, 30, 60, 0.9));
    body = body.child(
        el().w_full().h(150.0).radius(8.0).linear_gradient(0.9, [(0.0, c1), (1.0, c2)]).center()
            .child(icon(&icons::EYE, 44.0).color(mix(255, 255, 255, 0.82))),
    );
    body = body.child(text(art.summary.to_string()).font(TextStyle::new(14.0, 500.0).lh(22.0)).color(p.text_dim).wrap().max_w_frac(1.0));
    for para in art.body.split("\n\n") {
        body = body.child(text(para.to_string()).font(TextStyle::new(15.5, 400.0).lh(25.0)).color(p.text).wrap().max_w_frac(1.0));
    }
    let idx = s.mock.article;
    let liked = s.mock.liked_posts.contains(&(10000 + idx));
    body = body.child(
        row().w_full().py(18.0).justify_center().gap(24.0)
            .child(
                el().px(14.0).py(8.0).radius(6.0).fill(if liked { p.accent } else { p.input_bg }).key("article-like")
                    .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                        st.toggle_like(10000 + idx);
                        tx.wake_after(std::time::Duration::from_millis(40));
                    })
                    .child(text(if liked { "已赞" } else { "点赞" }.to_string()).font(TextStyle::new(14.0, 500.0)).color(if liked { rune::Color::WHITE } else { p.text })),
            )
            .child(
                el().px(14.0).py(8.0).radius(6.0).fill(p.input_bg).key("article-share")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| st.show_toast("已转发给朋友（演示）", tx))
                    .child(text("转发给朋友".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.text)),
            ),
    );
    root = root.child(body.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}

pub fn search_field(s: &State, p: &Palette) -> El {
    row().grow(1.0).min_w(0.0).h(36.0).radius(6.0).fill(p.input_bg).px(10.0).center_y().gap(6.0)
        .child(icon(&icons::SEARCH, 15.0).color(p.text_muted))
        .child(
            text_input(&s.mock.search_query, TextStyle::new(15.0, 400.0)).key("search-input").label("搜索")
                .grow(1.0).min_w(0.0).h(36.0).align_y(Align::Center).color(p.text)
                .on_edit(|st: &mut State| &mut st.mock.search_query),
        )
}

fn result_row(key: String, av: El, title: String, sub: String, p: &Palette) -> El {
    row().w_full().h(60.0).px(14.0).center_y().gap(10.0).fill(p.cell_bg)
        .hover_fill(p.hover).press_fill(p.cell_press).key(key)
        .child(av)
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(text(title).font(TextStyle::new(15.5, 500.0)).color(p.text).max_lines(1))
                .child(text(sub).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
        )
}

pub fn search_page(s: &State, p: &Palette) -> El {
    let mut root = col().w_full().h_full().fill(p.list_bg);
    root = root.child(
        row().w_full().h(54.0).px(8.0).center_y().gap(8.0).fill(p.bar_bg)
            .border_sides([0.0, 0.0, 0.5, 0.0], p.border)
            .child(search_field(s, p))
            .child(
                el().px(6.0).py(8.0).key("search-cancel")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.close_page())
                    .child(text("取消".to_string()).font(TextStyle::new(15.0, 400.0)).color(p.text)),
            ),
    );
    let q = s.mock.search_query.text.trim().to_lowercase();
    let mut list = col().w_full().key(format!("search-results-{q}"));
    if q.is_empty() {
        list = list.child(
            col().w_full().px(16.0).pt(16.0).gap(10.0)
                .child(text("搜索指定内容".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)),
        );
        let chips: [(&str, u8); 6] = [("朋友圈", 1), ("文章", 2), ("公众号", 3), ("小程序", 4), ("表情", 5), ("视频号", 6)];
        let mut grid = col().w_full().px(16.0).pt(6.0).gap(4.0);
        for chunk in chips.chunks(3) {
            let mut r = row().w_full().gap(8.0).py(4.0);
            for &(label, kind) in chunk {
                r = r.child(
                    el().grow(1.0).h(36.0).radius(6.0).fill(p.cell_bg).center().key(format!("search-chip-{label}"))
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| match kind {
                            1 => st.open_page(crate::Page::Moments),
                            2 => { st.mock.search_query.insert("摄影"); tx.wake_after(std::time::Duration::from_millis(40)); }
                            3 => st.open_page(crate::Page::OfficialAccounts),
                            4 => st.open_page(crate::Page::MiniPrograms),
                            5 => st.open_page(crate::Page::Stickers),
                            _ => st.open_page(crate::Page::Channels),
                        })
                        .child(text(label.to_string()).font(TextStyle::new(14.0, 400.0)).color(p.link)),
                );
            }
            grid = grid.child(r);
        }
        list = list.child(grid);
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        list = list.child(
            col().w_full().px(16.0).pt(14.0).pb(8.0)
                .child(text("搜索热词".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)),
        );
        for art in mock_data::ARTICLES.iter().take(5) {
            let title = art.title;
            let mut r = row().w_full().h(44.0).px(16.0).center_y().gap(8.0).fill(p.cell_bg).key(format!("hot-{title}"))
                .on_press(move |st: &mut State, tx: &mut rune::Tx| {
                    st.mock.search_query.insert(title);
                    tx.wake_after(std::time::Duration::from_millis(40));
                })
                .child(icon(&icons::SEARCH, 14.0).color(p.text_muted))
                .child(text(title.to_string()).font(TextStyle::new(14.5, 400.0)).color(p.link).max_lines(1).grow(1.0).min_w(0.0));
            r = r.key(format!("hot-row-{title}"));
            list = list.child(r);
        }
    } else {
        let mut hits = 0;
        // Contacts
        let contacts: Vec<_> = s.contacts.iter().filter(|c| c.name.to_lowercase().contains(&q) || c.alias.as_deref().unwrap_or("").to_lowercase().contains(&q)).take(5).collect();
        if !contacts.is_empty() {
            list = list.child(col().w_full().px(16.0).py(8.0).child(text("联系人".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)));
            let mut card = col().w_full().fill(p.cell_bg);
            for (i, c) in contacts.iter().enumerate() {
                if i > 0 { card = card.child(hairline(p, 58.0)); }
                let id = c.id.clone();
                let alias = c.alias.clone().unwrap_or_default();
                card = card.child(
                    result_row(format!("sr-contact-{}", c.id), avatar(&c.id, &c.name, 40.0, 4.0), c.name.clone(), format!("微信号：{alias}"), p)
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| { st.open_contact(id.clone()); tx.wake_after(std::time::Duration::from_millis(40)); }),
                );
                hits += 1;
            }
            list = list.child(card).child(el().h(8.0).w_full().fill(p.list_bg));
        }
        // Chats
        let threads: Vec<_> = s.threads.iter().filter(|t| t.name.to_lowercase().contains(&q) || t.preview.to_lowercase().contains(&q)).take(5).collect();
        if !threads.is_empty() {
            list = list.child(col().w_full().px(16.0).py(8.0).child(text("聊天".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)));
            let mut card = col().w_full().fill(p.cell_bg);
            for (i, t) in threads.iter().enumerate() {
                if i > 0 { card = card.child(hairline(p, 58.0)); }
                let id = t.id.clone();
                card = card.child(
                    result_row(format!("sr-thread-{}", t.id), avatar(&t.id, &t.name, 40.0, 4.0), t.name.clone(), t.preview.clone(), p)
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.select_thread(id.clone(), tx)),
                );
                hits += 1;
            }
            list = list.child(card).child(el().h(8.0).w_full().fill(p.list_bg));
        }
        // Chat history hits (demo data)
        let mut history_rows = Vec::new();
        for t in &s.threads {
            for m in crate::demo::messages(&t.id) {
                if m.body.to_lowercase().contains(&q) && history_rows.len() < 6 {
                    history_rows.push((t.id.clone(), t.name.clone(), m.body.clone()));
                }
            }
        }
        if !history_rows.is_empty() {
            list = list.child(col().w_full().px(16.0).py(8.0).child(text("聊天记录".to_string()).font(TextStyle::new(13.0, 500.0)).color(p.text_dim)));
            let mut card = col().w_full().fill(p.cell_bg);
            for (i, (tid, name, body)) in history_rows.into_iter().enumerate() {
                if i > 0 { card = card.child(hairline(p, 58.0)); }
                let id = tid.clone();
                card = card.child(
                    result_row(format!("sr-msg-{i}"), tile(&icons::CHAT, 38.0, hx("#07C160"), 5.0), name, body, p)
                        .on_press(move |st: &mut State, tx: &mut rune::Tx| st.select_thread(id.clone(), tx)),
                );
                hits += 1;
            }
            list = list.child(card);
        }
        if hits == 0 {
            list = list.child(
                col().w_full().py(50.0).items_center()
                    .child(text("没有找到相关结果".to_string()).font(TextStyle::new(14.0, 400.0)).color(p.text_dim)),
            );
        }
    }
    root = root.child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full());
    root
}
