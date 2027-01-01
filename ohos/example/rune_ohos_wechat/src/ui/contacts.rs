//! 通讯录 tab: function entries, alphabetical contact list and the index rail.

use std::collections::BTreeMap;

use rune::{El, ScrollSpec, TextStyle, col, el, row, text};

use crate::backend::ContactInfo;
use crate::icons;
use crate::theme::{Palette, hx};
use crate::ui::common::{avatar, hairline, icon_button, search_bar, tile};
use crate::State;

pub fn view(s: &State, p: &Palette, w: f32, _h: f32) -> El {
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg);

    root = root.child(
        row().w_full().h(52.0).px(16.0).center_y().fill(p.bar_bg)
            .child(text("通讯录".to_string()).font(TextStyle::new(21.0, 700.0)).color(p.text))
            .child(el().grow(1.0))
            .child(
                icon_button(&icons::USER_PLUS, 21.0, p.text, p).key("contacts-add")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::AddFriend)),
            ),
    );
    root = root.child(
        row().w_full().fill(p.bar_bg)
            .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::Search))
            .child(search_bar(p, "搜索")),
    );

    let mut list = col().w_full().key("contacts-list");
    if !s.contacts_loaded && s.contacts.is_empty() {
        list = list.child(
            col().w_full().py(60.0).items_center().gap(8.0)
                .child(text("正在加载通讯录…".to_string()).font(TextStyle::new(14.0, 500.0)).color(p.text_dim)),
        );
    } else {
        list = list.child(entries(p));
        list = list.child(el().h(8.0).w_full().fill(p.list_bg));

        let mut groups: BTreeMap<char, Vec<&ContactInfo>> = BTreeMap::new();
        for c in &s.contacts {
            groups.entry(letter_for(&c.name)).or_default().push(c);
        }
        for (letter, items) in &groups {
            list = list.child(
                row().w_full().h(30.0).px(16.0).center_y().fill(p.list_bg)
                    .child(text(letter.to_string()).font(TextStyle::new(13.5, 500.0)).color(p.text_dim)),
            );
            let mut card = col().w_full().fill(p.cell_bg).key(format!("contact-group-{letter}"));
            for (i, c) in items.iter().enumerate() {
                if i > 0 {
                    card = card.child(hairline(p, 66.0));
                }
                card = card.child(contact_row(c, p));
            }
            list = list.child(card);
            list = list.child(el().h(8.0).w_full().fill(p.list_bg));
        }
    }
    root = root.child(
        list.scroll(ScrollSpec { stick_bottom: false, ..Default::default() })
            .grow(1.0).min_h(0.0).w_full(),
    );

    // Alphabet index rail on the right edge.
    let letters: Vec<char> = {
        let mut set = std::collections::BTreeSet::new();
        for c in &s.contacts {
            set.insert(letter_for(&c.name));
        }
        set.into_iter().collect()
    };
    if !letters.is_empty() {
        let top = 52.0 + 50.0 + 30.0 + 8.0 + 6.0;
        let mut rail = col().absolute((w - 22.0).max(0.0), top).w(18.0).items_center().gap(1.0).key("contacts-index");
        for l in letters {
            rail = rail.child(
                el().size(16.0, 16.0).center()
                    .child(text(l.to_string()).font(TextStyle::new(10.0, 600.0)).color(p.link)),
            );
        }
        root = root.child(rail);
    }
    root
}

fn entries(p: &Palette) -> El {
    let items: [(&'static rune::Icon, &str, &str, crate::Page); 5] = [
        (&icons::USER_PLUS, "新的朋友", "#FA9D3B", crate::Page::NewFriends),
        (&icons::CHAT, "仅聊天的朋友", "#07C160", crate::Page::OnlyChats),
        (&icons::USERS, "群聊", "#07C160", crate::Page::Groups),
        (&icons::TAG, "标签", "#3D8BFD", crate::Page::Tags),
        (&icons::OFFICIAL, "公众号", "#3D8BFD", crate::Page::OfficialAccounts),
    ];
    let mut card = col().w_full().fill(p.cell_bg).key("contact-entries");
    for (i, &(ic, label, color, page)) in items.iter().enumerate() {
        if i > 0 {
            card = card.child(hairline(p, 64.0));
        }
        card = card.child(
            row().w_full().h(56.0).px(16.0).center_y().gap(12.0).hover_fill(p.hover).press_fill(p.cell_press)
                .key(format!("contact-entry-{i}"))
                .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_page(page))
                .child(tile(ic, 38.0, hx(color), 6.0))
                .child(text(label.to_string()).font(TextStyle::new(16.5, 400.0)).color(p.text)),
        );
    }
    card
}

fn contact_row(c: &ContactInfo, p: &Palette) -> El {
    let id = c.id.clone();
    row().w_full().h(60.0).px(12.0).center_y().gap(10.0).hover_fill(p.hover).press_fill(p.cell_press)
        .key(format!("contact-{}", c.id))
        .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_contact(id.clone()))
        .child(avatar(&c.id, &c.name, 42.0, 5.0))
        .child(text(c.name.clone()).font(TextStyle::new(16.5, 400.0)).color(p.text).grow(1.0).min_w(0.0).max_lines(1))
}

/// Pinyin initial for the common surnames used by the sample data, ASCII letter otherwise, '#' fallback.
fn letter_for(name: &str) -> char {
    let first = match name.chars().next() {
        Some(c) => c,
        None => return '#',
    };
    if first.is_ascii_alphabetic() {
        return first.to_ascii_uppercase();
    }
    match first {
        '爸' => 'B',
        '陈' => 'C',
        '文' => 'F',
        '李' | '刘' => 'L',
        '妈' => 'M',
        '孙' => 'S',
        '王' | '微' | '吴' => 'W',
        '张' | '赵' | '周' => 'Z',
        '高' => 'G',
        '何' => 'H',
        '林' => 'L',
        '马' => 'M',
        '徐' => 'X',
        '杨' => 'Y',
        '朱' => 'Z',
        _ => '#',
    }
}
