//! Tests that `PopupHost::open_shared` inherits the owning window's [`Keymap`] and bubbles
//! unhandled `Tx::dispatch_action` calls and unused keymap-bound keys to the owning window without
//! double-firing handled actions/keys or breaking `Escape` dismissal (#14086).

use crate::{
    App, AppSpec, Cx, El, Env, Key, KeyEvent, Keymap, Mods, Runtime, SharedWindowSpec, TextEdit,
    TextStyle, Tx, col, el, text_input,
};

use super::super::super::{PopupHost, PopupId, PopupOutcome, PopupPlacement, PopupSpec};

fn settle<S: 'static>(rt: &mut Runtime<S>) {
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn key_text(s: &str) -> KeyEvent {
    KeyEvent { key: Key::Text(s.into()), mods: Mods::default() }
}

fn popup_spec() -> PopupSpec {
    PopupSpec::new(PopupPlacement::at_point(20.0, 20.0, (200.0, 200.0)))
        .dismiss_on_outside_click(false)
        .dismiss_on_parent_deactivate(false)
}

fn open_popup<S: 'static>(
    rt: &mut Runtime<S>,
    get_host: fn(&mut S) -> &mut PopupHost,
    spec: PopupSpec,
    view: fn(&S, &mut Cx<S>) -> El,
) -> PopupId {
    let mut opened = None;
    rt.update(|s, _| {
        let PopupOutcome::Native(h) = get_host(s).open_shared(&spec, view) else {
            panic!("expected simulated native popup");
        };
        opened = Some(h.id());
    });
    settle(rt);
    opened.expect("popup id")
}

#[test]
fn shared_popup_bubbles_unhandled_dispatch_action_and_keymap_key() {
    #[derive(Default)]
    struct State {
        host: PopupHost,
        pressed: u32,
        copied: u32,
        top: u32,
    }

    fn win_view(_: &State, _: &mut Cx<State>) -> El {
        el().w_full()
            .h_full()
            .on_action_id("copy", |s: &mut State, _: &mut Tx| {
                s.copied += 1;
                true
            })
            .on_action_id("top", |s: &mut State, _: &mut Tx| {
                s.top += 1;
                true
            })
    }

    fn popup_view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("popup-item")
                    .role("button")
                    .label("popup-item")
                    .w(160.0)
                    .h(24.0)
                    .focusable(true)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.pressed += 1;
                        tx.dispatch_action("copy");
                    }),
            )
            .child(
                el().key("missing")
                    .role("button")
                    .label("missing")
                    .w(160.0)
                    .h(24.0)
                    .on_press(|_: &mut State, tx: &mut Tx| {
                        tx.dispatch_action("no-such-action");
                    }),
            )
            .child(
                el().key("close-and-copy")
                    .role("button")
                    .label("close-and-copy")
                    .w(160.0)
                    .h(24.0)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.pressed += 1;
                        tx.dispatch_action("copy");
                        tx.close_window();
                    }),
            )
    }

    let app = App::new(AppSpec::new("main", (300.0, 300.0), State::default, win_view))
        .keymap(Keymap::new().bind("j", "copy").bind("g g", "top"))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((300.0, 300.0), Env::default());
    settle(&mut rt);

    let id = open_popup(&mut rt, |s| &mut s.host, popup_spec(), popup_view);

    // Click inside popup calling `tx.dispatch_action("copy")`.
    rt.state.host.simulate_click_key(id, "popup-item").expect("click popup-item");
    settle(&mut rt);
    assert_eq!((rt.state.pressed, rt.state.copied), (1, 1));

    // Action with no handler anywhere is ignored cleanly.
    rt.state.host.simulate_click_key(id, "missing").expect("click missing");
    settle(&mut rt);
    assert_eq!(rt.state.copied, 1);

    // Focused popup element receiving key via parent window (ForwardInput path).
    rt.update(|_, tx| tx.focus("popup-item", true));
    settle(&mut rt);
    rt.key(key_text("j"));
    settle(&mut rt);
    assert_eq!(rt.state.copied, 2);

    // Focused popup element receiving key directly from popup backend (grabbing path).
    assert!(rt.state.host.simulate_key(id, key_text("j")));
    settle(&mut rt);
    assert_eq!(rt.state.copied, 3);

    // Multi-keystroke chord bound in the app's keymap bubbles once completed and unused.
    rt.key(key_text("g"));
    settle(&mut rt);
    assert_eq!(rt.state.top, 0);
    rt.key(key_text("g"));
    settle(&mut rt);
    assert_eq!(rt.state.top, 1);

    // Same-handler `tx.close_window()` closes only the popup and still delivers the action.
    rt.state.host.simulate_click_key(id, "close-and-copy").expect("click close-and-copy");
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.take_shell_request(), None);
    assert_eq!((rt.state.pressed, rt.state.copied), (2, 4));
}

#[test]
fn shared_popup_inherits_keymap_and_does_not_double_fire_handled_input() {
    #[derive(Default)]
    struct State {
        host: PopupHost,
        field: TextEdit,
        win_copy: u32,
        popup_copy: u32,
        win_decline: u32,
        popup_decline: u32,
        win_other: u32,
        popup_key: u32,
        last_label: Option<String>,
    }

    fn win_view(_: &State, _: &mut Cx<State>) -> El {
        el().w_full()
            .h_full()
            .on_action_id("copy", |s: &mut State, _: &mut Tx| {
                s.win_copy += 1;
                true
            })
            .on_action_id("decline", |s: &mut State, _: &mut Tx| {
                s.win_decline += 1;
                true
            })
            .on_action_id("other", |s: &mut State, _: &mut Tx| {
                s.win_other += 1;
                true
            })
    }

    fn popup_view(s: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .on_action_id("copy", |s: &mut State, _: &mut Tx| {
                s.popup_copy += 1;
                true
            })
            .on_action_id("decline", |s: &mut State, _: &mut Tx| {
                s.popup_decline += 1;
                false
            })
            .child(
                el().key("item")
                    .role("button")
                    .label("item")
                    .w(160.0)
                    .h(24.0)
                    .focusable(true)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.last_label = tx.shortcut_label("copy");
                        tx.dispatch_action("copy");
                        tx.dispatch_action("decline");
                    })
                    .on_key(|s: &mut State, ev, _| {
                        if ev.key == Key::Text("k".into()) {
                            s.popup_key += 1;
                            true
                        } else {
                            false
                        }
                    }),
            )
            .child(
                text_input(&s.field, TextStyle::new(14.0, 400.0))
                    .key("field")
                    .label("field")
                    .single_line()
                    .w(160.0)
                    .h(28.0)
                    .on_edit(|s: &mut State| &mut s.field),
            )
    }

    let app = App::new(AppSpec::new("main", (300.0, 300.0), State::default, win_view))
        .keymap(Keymap::new().bind("j", "copy").bind("k", "other"))
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((300.0, 300.0), Env::default());
    settle(&mut rt);

    let id = open_popup(&mut rt, |s| &mut s.host, popup_spec(), popup_view);

    // Popup handles "copy" (no bubble) and declines "decline" (bubbles to window).
    rt.state.host.simulate_click_key(id, "item").expect("click item");
    settle(&mut rt);
    assert_eq!((rt.state.popup_copy, rt.state.win_copy), (1, 0));
    assert_eq!((rt.state.popup_decline, rt.state.win_decline), (1, 1));
    assert!(rt.state.last_label.is_some(), "popup inherits app keymap shortcut labels");

    // Inherited keymap routes `j` to the popup's own `on_action_id("copy")` without double-firing.
    rt.update(|_, tx| tx.focus("item", true));
    settle(&mut rt);
    rt.key(key_text("j"));
    settle(&mut rt);
    assert_eq!((rt.state.popup_copy, rt.state.win_copy), (2, 0));

    // Popup's `on_key` consumes `k`, so the window's "other" binding does not fire.
    rt.key(key_text("k"));
    settle(&mut rt);
    assert_eq!((rt.state.popup_key, rt.state.win_other), (1, 0));

    // Focused popup text input consumes `k`, so the window's "other" binding does not fire.
    rt.update(|_, tx| tx.focus("field", true));
    settle(&mut rt);
    rt.key(key_text("k"));
    settle(&mut rt);
    assert_eq!(rt.state.field.text, "k");
    assert_eq!(rt.state.win_other, 0);

    // Live `Tx::set_keymap` updates on the parent window sync to the open popup.
    rt.update(|_, tx| {
        tx.set_keymap(Keymap::new().bind("l", "copy"));
        tx.focus("item", true);
    });
    settle(&mut rt);
    rt.key(key_text("l"));
    settle(&mut rt);
    assert_eq!((rt.state.popup_copy, rt.state.win_copy), (3, 0));
}

#[test]
fn shared_popup_escape_dismiss_and_explicit_unbind_do_not_leak_to_window() {
    #[derive(Default)]
    struct State {
        host: PopupHost,
        copied: u32,
        win_esc: u32,
    }

    fn win_view(_: &State, _: &mut Cx<State>) -> El {
        el().w_full()
            .h_full()
            .on_action_id("copy", |s: &mut State, _: &mut Tx| {
                s.copied += 1;
                true
            })
            .on_action_id("win_esc", |s: &mut State, _: &mut Tx| {
                s.win_esc += 1;
                true
            })
    }

    fn popup_view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().key_context("menu").child(
            el().key("item").w(160.0).h(24.0).focusable(true),
        )
    }

    let app = App::new(AppSpec::new("main", (300.0, 300.0), State::default, win_view))
        .keymap(
            Keymap::new()
                .bind("j", "copy")
                .unbind_when("j", "menu")
                .bind("escape", "win_esc"),
        )
        .popup_host(|s| &mut s.host);
    let mut rt = app.headless_runtime((300.0, 300.0), Env::default());
    settle(&mut rt);

    let spec = popup_spec().dismiss_on_escape(true);
    let _id = open_popup(&mut rt, |s| &mut s.host, spec, popup_view);
    rt.update(|_, tx| tx.focus("item", true));
    settle(&mut rt);

    // Explicitly unbound in the popup's `menu` context: must not bubble to window.
    rt.key(key_text("j"));
    settle(&mut rt);
    assert_eq!(rt.state.copied, 0);

    // Plain Escape dismisses the popup and does not fire the window's `escape` binding.
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.host.has_live_popups());
    assert_eq!(rt.state.win_esc, 0);
}

#[test]
fn shared_window_popup_host_bubbles_actions_to_owning_window() {
    #[derive(Default)]
    struct Multi {
        hosts: [PopupHost; 2],
        first_hits: u32,
        second_hits: u32,
        popup: Option<PopupId>,
    }

    fn first_view(_: &Multi, _: &mut Cx<Multi>) -> El {
        el().w_full().h_full().on_action_id("copy", |s: &mut Multi, _: &mut Tx| {
            s.first_hits += 1;
            true
        })
    }

    fn second_view(_: &Multi, _: &mut Cx<Multi>) -> El {
        el().w_full().h_full().on_action_id("copy", |s: &mut Multi, _: &mut Tx| {
            s.second_hits += 1;
            true
        })
    }

    fn sec_popup(_: &Multi, _: &mut Cx<Multi>) -> El {
        col().w_full().h_full().child(
            el().key("item")
                .role("button")
                .label("item")
                .w(160.0)
                .h(24.0)
                .focusable(true)
                .on_press(|_: &mut Multi, tx: &mut Tx| tx.dispatch_action("copy")),
        )
    }

    let mut app = App::new(AppSpec::new("first", (300.0, 300.0), Multi::default, first_view))
        .keymap(Keymap::new().bind("j", "copy"))
        .popup_host(|s| &mut s.hosts[0]);
    let _second = app.shared_window(
        SharedWindowSpec::new("second", "Second", (300.0, 300.0), second_view)
            .popup_host(|s| &mut s.hosts[1]),
    );
    let mut rt = app.headless_runtime((300.0, 300.0), Env::default());
    settle(&mut rt);
    rt.with_window("second", settle).expect("second window");

    rt.update(|s, _| {
        let PopupOutcome::Native(h) = s.hosts[1].open_shared(&popup_spec(), sec_popup) else {
            panic!("expected simulated native popup");
        };
        s.popup = Some(h.id());
    });
    rt.with_window("second", |w| {
        settle(w);
        let id = w.state.popup.expect("popup id");
        w.state.hosts[1].simulate_click_key(id, "item").expect("click item");
        settle(w);
        w.update(|_, tx| tx.focus("item", true));
        settle(w);
        w.key(key_text("j"));
        settle(w);
    })
    .expect("second window");
    assert_eq!((rt.state.first_hits, rt.state.second_hits), (0, 2));
}
