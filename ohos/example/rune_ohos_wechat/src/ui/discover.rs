//! 发现 tab: grouped Discover entries (朋友圈, 视频号, 扫一扫, 小程序 …).

use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::icons;
use crate::theme::{Palette, hx};
use crate::ui::common::{hairline, red_dot, tile};
use crate::State;

struct Item {
    icon: &'static rune::Icon,
    label: &'static str,
    color: &'static str,
    dot: bool,
    page: crate::Page,
}

const fn item(icon: &'static rune::Icon, label: &'static str, color: &'static str, dot: bool, page: crate::Page) -> Item {
    Item { icon, label, color, dot, page }
}

pub fn view(_s: &State, p: &Palette) -> El {
    let mut list = col().w_full().key("discover-list");
    list = list.child(
        row().w_full().h(52.0).px(16.0).center_y().fill(p.bar_bg)
            .child(text("发现".to_string()).font(TextStyle::new(21.0, 700.0)).color(p.text)),
    );

    // 朋友圈 gets the coloured mosaic tile and a new-post dot; the rest are plain rows.
    use crate::Page;
    let groups: [&[Item]; 6] = [
        &[
            item(&icons::MOMENTS, "朋友圈", "#3D8BFD", true, Page::Moments),
            item(&icons::PLAY, "视频号", "#FA9D3B", true, Page::Channels),
            item(&icons::VIDEO, "直播", "#FA5151", false, Page::Live),
        ],
        &[
            item(&icons::SCAN, "扫一扫", "#3D8BFD", false, Page::Scan),
            item(&icons::SHAKE, "摇一摇", "#3D8BFD", false, Page::Shake),
        ],
        &[
            item(&icons::EYE, "看一看", "#FA9D3B", false, Page::Look),
            item(&icons::SEARCH, "搜一搜", "#FA9D3B", false, Page::SearchWeb),
        ],
        &[item(&icons::LOCATION, "附近", "#3D8BFD", false, Page::Nearby)],
        &[
            item(&icons::SHOPPING, "购物", "#FA5151", false, Page::Shopping),
            item(&icons::GAME, "游戏", "#3D8BFD", false, Page::Games),
        ],
        &[item(&icons::MINI, "小程序", "#8E44AD", false, Page::MiniPrograms)],
    ];

    for (g, group) in groups.iter().enumerate() {
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        let mut card = col().w_full().fill(p.cell_bg).key(format!("discover-group-{g}"));
        for (i, it) in group.iter().enumerate() {
            if i > 0 {
                card = card.child(hairline(p, 50.0));
            }
            let page = it.page;
            let mut r = row().w_full().h(56.0).px(16.0).center_y().gap(12.0).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("discover-{g}-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_page(page))
                .child(tile(it.icon, 26.0, hx(it.color), 6.0))
                .child(text(it.label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0).min_w(0.0));
            if it.dot {
                r = r.child(red_dot(p));
            }
            r = r.child(el().center().child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)));
            card = card.child(r);
        }
        list = list.child(card);
    }
    list = list.child(el().h(12.0).w_full().fill(p.list_bg));

    col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg)
        .child(list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() }).grow(1.0).min_h(0.0).w_full())
}
