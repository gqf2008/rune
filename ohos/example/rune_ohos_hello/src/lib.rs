//! Minimal OpenHarmony Rune demo app with a counter button and reactive label.

#![forbid(unsafe_code)]

use rune::tok::{self, type_};
use rune::{App, AppSpec, Cx, El, col, el, text};

struct State {
    count: u32,
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let label = text(format!("Count: {}", s.count)).color(t.text).font(type_::TITLE);
    let hint = text("Tap the button to increment")
        .color(t.text_secondary)
        .font(type_::BODY);
    let button = el()
        .key("counter-button")
        .role("button")
        .label("Increment")
        .focusable(true)
        .h(56.0)
        .w(220.0)
        .center()
        .radius(12.0)
        .fill(if s.count % 2 == 0 { tok::accent(0, dark) } else { t.card })
        .on_press(|s: &mut State| s.count += 1)
        .child(
            text(format!("Increment ({})", s.count))
                .color(t.text)
                .font(type_::BODY),
        );
    col()
        .w_full()
        .h_full()
        .center()
        .gap(20.0)
        .fill(t.bg)
        .child(label)
        .child(button)
        .child(hint)
}

pub fn start() {
    App::new(AppSpec::new("Rune OHOS Hello", (360.0, 800.0), || State { count: 0 }, view)).run();
}

rune::rune_ohos_main!(start);
