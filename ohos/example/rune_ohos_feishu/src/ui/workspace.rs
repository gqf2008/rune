//! Workspace tab: connected-app shortcuts and the Feishu app grid grouped by category.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row, text};

use crate::State;
use crate::icons;
use crate::mock_data::{self, AppDef};
use crate::theme::{Palette, hx, mix};
use crate::ui::common::icon_by_name;

pub fn view(s: &State, p: &Palette, _w: f32, _h: f32) -> El {
    let mut root = col().w_full().grow(1.0).min_h(0.0).fill(p.list_bg).key("workspace-tab");
    root = root.child(
        row().w_full().h(56.0).px(16.0).center_y().gap(8.0).fill(p.bar_bg)
            .child(text("工作台".to_string()).font(TextStyle::new(24.0, 700.0)).color(p.text))
            .child(el().grow(1.0))
            .child(
                el().size(36.0, 36.0).radius(8.0).center().hover_fill(p.hover).press_fill(p.active).key("workspace-search")
                    .on_press(|st: &mut State, _tx: &mut rune::Tx| st.open_page(crate::Page::Search))
                    .child(icon(&icons::SEARCH, 21.0).color(p.text)),
            ),
    );

    let mut content = col().w_full().gap(8.0).pb(24.0);

    // Connection card
    let mode_label = match s.auth_mode.as_str() {
        "user_access_token" => "个人身份",
        "tenant_access_token" => "应用身份",
        "demo" => "演示模式",
        _ => "未连接",
    };
    let who = s.account.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| "未登录".to_string());
    content = content.child(
        col().w_full().px(16.0).pt(12.0)
            .child(
                col().w_full().radius(12.0).px(16.0).py(14.0).gap(6.0)
                    .linear_gradient(0.9, [(0.0, hx("#3370FF")), (1.0, hx("#5B8DFF"))])
                    .key("workspace-banner")
                    .child(row().items_center().gap(8.0)
                        .child(icon(&icons::LOGO, 22.0).color(Color::WHITE))
                        .child(text("飞书开放平台".to_string()).font(TextStyle::new(17.0, 700.0)).color(Color::WHITE))
                        .child(el().grow(1.0))
                        .child(text(mode_label.to_string()).font(TextStyle::new(11.0, 500.0)).color(mix(255, 255, 255, 0.86))))
                    .child(text(format!("open.feishu.cn/open-apis · {who}")).font(TextStyle::new(11.5, 400.0)).color(mix(255, 255, 255, 0.86)).max_lines(1))
                    .child(text(match s.ws_state {
                        1 => "实时消息：已连接".to_string(),
                        2 => format!("实时消息：连接失败 · {}", s.ws_detail),
                        _ => if s.demo { "实时消息：演示模式".to_string() } else { "实时消息：未连接".to_string() },
                    }).font(TextStyle::new(10.5, 400.0)).color(mix(255, 255, 255, 0.78)).max_lines(1)),
            ),
    );

    // Quick access
    let quick = ["doc", "calendar", "approval", "task"];
    let mut qrow = row().w_full().px(12.0);
    for id in quick {
        if let Some(app) = mock_data::app_def(id) {
            qrow = qrow.child(app_tile(app, p));
        }
    }
    content = content.child(
        col().w_full().gap(6.0).pt(6.0)
            .child(text("常用".to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0))
            .child(el().w_full().fill(p.cell_bg).radius(12.0).py(12.0).child(qrow)),
    );

    for group in ["效率", "管理", "工具"] {
        let apps: Vec<&AppDef> = mock_data::APPS.iter().filter(|a| a.group == group && !quick.contains(&a.id)).collect();
        if apps.is_empty() {
            continue;
        }
        let mut grid = col().w_full().px(12.0).py(10.0).gap(14.0);
        for chunk in apps.chunks(4) {
            let mut r = row().w_full();
            for a in chunk {
                r = r.child(app_tile(a, p));
            }
            for _ in chunk.len()..4 {
                r = r.child(el().grow(1.0));
            }
            grid = grid.child(r);
        }
        content = content.child(
            col().w_full().gap(6.0)
                .child(text(group.to_string()).font(TextStyle::new(12.5, 600.0)).color(p.text_dim).px(16.0))
                .child(el().w_full().fill(p.cell_bg).radius(12.0).child(grid)),
        );
    }

    root = root.child(content.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0).w_full());
    root
}

fn app_tile(a: &AppDef, p: &Palette) -> El {
    let id = a.id.to_string();
    col().grow(1.0).items_center().gap(6.0).py(4.0).key(format!("ws-app-{}", a.id))
        .on_press(move |st: &mut State, tx: &mut rune::Tx| {
            st.open_app(&id);
            tx.wake_after(std::time::Duration::from_millis(30));
        })
        .child(
            el().size(54.0, 54.0).radius(14.0).fill(hx(a.color)).center()
                .child(icon(icon_by_name(a.icon), 27.0).color(Color::WHITE)),
        )
        .child(text(a.name.to_string()).font(TextStyle::new(11.5, 400.0)).color(p.text).max_lines(1))
}
