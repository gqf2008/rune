//! Contacts tab: search entry, organization summary and members grouped by department.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::theme::{Palette, mix};
use crate::ui::common::{avatar, hairline, icon_button};
use crate::Page;

pub fn view(s: &State, p: &Palette, w: f32, h: f32) -> El {
    let _ = (w, h);
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg).key("contacts-tab");

    root = root.child(
        row().w_full().h(56.0).px(16.0).center_y().gap(8.0).fill(p.bar_bg)
            .child(text("通讯录".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text))
            .child(el().grow(1.0))
            .child(
                icon_button(&icons::USER_PLUS, 21.0, p.text, p).key("contacts-add")
                    .on_press(|st: &mut State, tx: &mut rune::Tx| {
                        if st.demo {
                            st.open_page(Page::Search);
                        } else {
                            st.show_toast("添加外部联系人请在飞书客户端操作", tx);
                        }
                    }),
            )
            .child(
                icon_button(&icons::SEARCH, 21.0, p.text, p).key("contacts-search-icon")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Search)),
            ),
    );
    root = root.child(
        row().w_full().px(16.0).pb(8.0).fill(p.bar_bg)
            .child(
                row().w_full().h(36.0).radius(18.0).fill(p.input_bg).center_y().gap(6.0).px(12.0)
                    .hover_fill(p.active).press_fill(p.active).key("contacts-search")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(Page::Search))
                    .child(icon(&icons::SEARCH, 15.0).color(p.text_muted))
                    .child(text("搜索联系人、群组".to_string()).font(TextStyle::new(14.5, 400.0)).color(p.text_muted)),
            ),
    );

    let org_name = s
        .account
        .as_ref()
        .and_then(|a| a.tenant_key.clone())
        .filter(|t| !t.is_empty() && t != "demo_tenant")
        .map(|t| format!("企业租户 {t}"))
        .unwrap_or_else(|| "飞书示例企业".to_string());
    root = root.child(
        row().w_full().h(62.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
            .key("contacts-org")
            .child(
                el().size(40.0, 40.0).radius(10.0).fill(p.accent).center()
                    .child(icon(&icons::TAB_APPS, 22.0).color(Color::WHITE)),
            )
            .child(
                col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text("组织架构".to_string()).font(TextStyle::new(16.0, 500.0)).color(p.text))
                    .child(text(format!("{org_name} · {} 位成员", s.contacts.len())).font(TextStyle::new(12.5, 400.0)).color(p.text_dim)),
            )
            .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted)),
    );

    let mut list = col().w_full().grow(1.0).min_h(0.0).fill(p.cell_bg).key("contacts-list");
    if s.contacts.is_empty() {
        let hint = if s.contacts_loaded { "暂无通讯录成员（需通讯录读取权限）" } else { "正在加载通讯录…" };
        list = list.child(
            col().w_full().py(60.0).px(24.0).items_center().gap(8.0)
                .child(icon(&icons::USERS, 34.0).color(p.text_muted))
                .child(text(hint.to_string()).font(TextStyle::new(13.5, 400.0)).color(p.text_dim).wrap().max_w_frac(1.0)),
        );
    } else {
        let mut depts: Vec<String> = Vec::new();
        for d in &s.departments {
            if s.contacts.iter().any(|c| c.department == d.name) && !depts.contains(&d.name) {
                depts.push(d.name.clone());
            }
        }
        for c in &s.contacts {
            if !depts.contains(&c.department) {
                depts.push(c.department.clone());
            }
        }
        for dept in depts {
            let members: Vec<&crate::model::Contact> = s.contacts.iter().filter(|c| c.department == dept).collect();
            if members.is_empty() {
                continue;
            }
            list = list.child(
                row().w_full().px(16.0).pt(14.0).pb(6.0).gap(6.0).center_y()
                    .child(text(dept.clone()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim))
                    .child(text(format!("· {}", members.len())).font(TextStyle::new(12.0, 400.0)).color(p.text_muted)),
            );
            for c in members {
                list = list.child(contact_row(c, p)).child(hairline(p, 64.0));
            }
        }
    }
    root = root.child(list.scroll(ScrollSpec::default()));
    root
}

fn contact_row(c: &crate::model::Contact, p: &Palette) -> El {
    let id = c.id.clone();
    let name = c.name.clone();
    let sub = if c.title.is_empty() { c.department.clone() } else { format!("{} · {}", c.department, c.title) };
    row().w_full().h(62.0).px(16.0).center_y().gap(12.0).fill(p.cell_bg)
        .hover_fill(p.hover).press_fill(p.cell_press).key(format!("contact-row-{id}"))
        .on_press(move |st: &mut State, _tx: &mut rune::Tx| st.open_contact(id.clone()))
        .child(if c.department == "机器人" {
            el().size(42.0, 42.0).radius(10.0).fill(mix(51, 112, 255, 0.12)).center()
                .child(icon(&icons::ROBOT, 23.0).color(p.accent))
        } else {
            avatar(&c.id, &name, 42.0, 10.0)
        })
        .child(
            col().grow(1.0).min_w(0.0).gap(3.0)
                .child(text(c.name.clone()).font(TextStyle::new(15.5, 500.0)).color(p.text).max_lines(1))
                .child(text(sub).font(TextStyle::new(12.5, 400.0)).color(p.text_dim).max_lines(1)),
        )
        .child(icon(&icons::CHEVRON, 14.0).color(p.text_muted))
}
