//! Tests for app-scoped resources on `App`, `Runtime`, `Cx`, and `Tx`.

use std::cell::Cell;
use std::rc::Rc;

use crate::{
    App, AppSpec, Cx, El, Env, Runtime, SharedWindowSpec, Tx, col, el, memo, text,
};

struct Engine {
    ticks: u32,
    local: Rc<Cell<u32>>,
}

struct Config {
    name: &'static str,
}

#[test]
fn el_and_tx_sizes_unchanged() {
    assert_eq!(std::mem::size_of::<El>(), 160);
    assert!(std::mem::size_of::<Tx>() <= 400);
}

#[test]
fn runtime_without_resources_leaves_tx_cold_unallocated() {
    let mut rt = Runtime::new((), |_: &(), cx: &mut Cx<()>| {
        assert!(cx.try_resource::<Config>().is_none());
        el()
    }, (100.0, 100.0), Env::default());
    assert!(rt.try_resource::<Config>().is_none());
    assert!(rt.try_resource_mut::<Config>().is_none());
    rt.frame(0.0);
    rt.update(|_, tx| {
        assert!(tx.try_resource::<Config>().is_none());
        assert!(tx.try_resource_mut::<Config>().is_none());
        assert!(tx.cold().is_none());
    });
}

#[test]
fn runtime_resource_read_in_cx_retype_and_mutate_in_tx() {
    #[derive(Default)]
    struct State {
        seen_ticks: Rc<Cell<u32>>,
        seen_retyped: Rc<Cell<&'static str>>,
    }

    fn sub_view(cx: &Cx<()>) -> &'static str {
        cx.resource::<Config>().name
    }

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        s.seen_ticks.set(cx.resource::<Engine>().ticks);
        let child_cx: Cx<()> = cx.retype();
        s.seen_retyped.set(sub_view(&child_cx));
        cx.absorb(child_cx);
        assert!(cx.try_resource::<u64>().is_none());
        col().size(120.0, 60.0).child(
            el().key("step")
                .size(120.0, 60.0)
                .on_press(|_: &mut State, tx: &mut Tx| {
                    let mut engine = tx.resource_mut::<Engine>();
                    let cfg = tx.resource::<Config>();
                    engine.ticks += if cfg.name == "alpha" { 10 } else { 1 };
                    engine.local.set(engine.ticks);
                }),
        )
    }

    let local = Rc::new(Cell::new(0));
    let mut rt = Runtime::new(State::default(), view, (120.0, 60.0), Env::default())
        .with_resource(Engine { ticks: 2, local: Rc::clone(&local) })
        .with_resource(Config { name: "alpha" });
    rt.frame(0.0);
    assert_eq!(rt.state.seen_ticks.get(), 2);
    assert_eq!(rt.state.seen_retyped.get(), "alpha");

    rt.pointer_move(20.0, 20.0);
    rt.pointer_down(20.0, 20.0);
    rt.pointer_up(20.0, 20.0);
    rt.frame(0.016);
    assert_eq!(rt.state.seen_ticks.get(), 12);
    assert_eq!(local.get(), 12);

    rt.insert_resource(Config { name: "beta" });
    rt.update(|_, tx| {
        assert_eq!(tx.try_resource::<Config>().map(|c| c.name), Some("beta"));
        if let Some(mut engine) = tx.try_resource_mut::<Engine>() {
            engine.ticks += 3;
        }
        assert!(tx.try_resource_mut::<u64>().is_none());
    });
    rt.frame(0.032);
    assert_eq!(rt.state.seen_ticks.get(), 15);
    assert_eq!(rt.state.seen_retyped.get(), "beta");
}

#[test]
fn resource_mutation_is_non_reactive_for_memo() {
    #[derive(Default)]
    struct State {
        version: u32,
        builds: Rc<Cell<u32>>,
    }

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        let builds = Rc::clone(&s.builds);
        let ticks = cx.resource::<Engine>().ticks;
        memo("card", s.version, move || {
            builds.set(builds.get() + 1);
            text(format!("ticks={ticks}"))
        })
    }

    let mut rt = Runtime::new(State::default(), view, (120.0, 40.0), Env::default())
        .with_resource(Engine { ticks: 1, local: Rc::new(Cell::new(0)) });
    rt.frame(0.0);
    assert_eq!(rt.state.builds.get(), 1);

    // Mutating the resource without changing the memo key keeps the cached memo subtree.
    rt.update(|_, tx| {
        tx.resource_mut::<Engine>().ticks = 2;
    });
    rt.frame(0.016);
    assert_eq!(rt.state.builds.get(), 1);

    // Bumping the explicit memo key rebuilds.
    rt.update(|s, _| s.version += 1);
    rt.frame(0.032);
    assert_eq!(rt.state.builds.get(), 2);
}

#[test]
fn app_resource_shared_with_shared_windows_in_either_order() {
    #[derive(Default)]
    struct State {
        main_seen: Rc<Cell<u32>>,
        peer_seen: Rc<Cell<u32>>,
    }

    fn main_view(s: &State, cx: &mut Cx<State>) -> El {
        s.main_seen.set(cx.resource::<Engine>().ticks);
        el()
    }

    fn peer_view(s: &State, cx: &mut Cx<State>) -> El {
        s.peer_seen.set(cx.resource::<Engine>().ticks);
        el()
    }

    let mut app = App::new(AppSpec::new("Main", (200.0, 120.0), State::default, main_view));
    app.shared_window(SharedWindowSpec::new("before", "Before", (200.0, 120.0), peer_view));
    let mut app = app.with_resource(Engine { ticks: 5, local: Rc::new(Cell::new(0)) });
    app.shared_window(SharedWindowSpec::new("after", "After", (200.0, 120.0), peer_view));

    let mut rt = app.headless_runtime((200.0, 120.0), Env::default());
    rt.frame(0.0);
    assert_eq!(rt.state.main_seen.get(), 5);

    rt.with_window("before", |w| {
        w.frame(0.0);
        w.update(|_, tx| tx.resource_mut::<Engine>().ticks = 21);
    });
    assert_eq!(rt.state.peer_seen.get(), 5);

    rt.with_window("after", |w| {
        w.frame(0.016);
    });
    assert_eq!(rt.state.peer_seen.get(), 21);

    rt.update(|_, tx| {
        assert_eq!(tx.resource::<Engine>().ticks, 21);
    });
}

#[test]
fn app_inherit_resources_keeps_child_override_and_shares_rest() {
    let parent = App::new(AppSpec::new("Parent", (100.0, 100.0), || (), |_, _| el()))
        .with_resource(Engine { ticks: 3, local: Rc::new(Cell::new(0)) })
        .with_resource(Config { name: "parent" });
    let mut child = App::new(AppSpec::new("Child", (100.0, 100.0), || (), |_, _| el()))
        .with_resource(Config { name: "child" });
    child.inherit_resources(&parent.runtime.resources);

    let mut parent_rt = parent.headless_runtime((100.0, 100.0), Env::default());
    let mut child_rt = child.headless_runtime((100.0, 100.0), Env::default());

    child_rt.update(|_, tx| {
        assert_eq!(tx.resource::<Config>().name, "child");
        tx.resource_mut::<Engine>().ticks = 77;
    });
    parent_rt.update(|_, tx| {
        assert_eq!(tx.resource::<Config>().name, "parent");
        assert_eq!(tx.resource::<Engine>().ticks, 77);
    });
}

#[test]
fn runtime_resource_lookups_allow_simultaneous_distinct_borrows() {
    struct Renderer {
        frames: u32,
        local: Rc<Cell<u32>>,
    }

    #[derive(Default)]
    struct State {
        seen: Cell<(u32, u32)>,
    }

    let mut rt = Runtime::new(
        State::default(),
        |s: &State, cx: &mut Cx<State>| {
            s.seen.set((cx.resource::<Engine>().ticks, cx.resource::<Renderer>().frames));
            el()
        },
        (100.0, 100.0),
        Env::default(),
    )
    .with_resource(Engine { ticks: 1, local: Rc::new(Cell::new(0)) })
    .with_resource(Renderer { frames: 0, local: Rc::new(Cell::new(0)) })
    .with_resource(Config { name: "compositor" });

    // Mirror `Compositor::render`, which receives `frame.rt: &mut Runtime<S>`.
    let frame_rt: &mut Runtime<State> = &mut rt;
    {
        let mut engine = frame_rt.try_resource_mut::<Engine>().expect("engine registered");
        let mut renderer = frame_rt.try_resource_mut::<Renderer>().expect("renderer registered");
        let cfg = frame_rt.try_resource::<Config>().expect("config registered");
        assert_eq!(cfg.name, "compositor");
        engine.ticks += 4;
        engine.local.set(engine.ticks);
        renderer.frames += 1;
        renderer.local.set(renderer.frames);
        assert!(frame_rt.try_resource::<u64>().is_none());
        assert!(frame_rt.try_resource_mut::<u64>().is_none());
    }
    {
        let mut engine = frame_rt.resource_mut::<Engine>();
        let mut renderer = frame_rt.resource_mut::<Renderer>();
        assert_eq!(frame_rt.resource::<Config>().name, "compositor");
        engine.ticks += 2;
        renderer.frames += 1;
    }

    rt.frame(0.0);
    assert_eq!(rt.state.seen.get(), (7, 2));

    rt.update(|_, tx| {
        assert_eq!(tx.resource::<Engine>().ticks, 7);
        assert_eq!(tx.resource::<Renderer>().frames, 2);
        tx.resource_mut::<Engine>().ticks = 11;
    });
    assert_eq!(rt.resource::<Engine>().ticks, 11);
    assert_eq!(rt.resource::<Engine>().local.get(), 5);
    assert_eq!(rt.resource::<Renderer>().local.get(), 1);
}

#[test]
#[should_panic(expected = "is not registered")]
fn cx_resource_panics_when_missing() {
    let mut rt = Runtime::new((), |_: &(), cx: &mut Cx<()>| {
        let _ = cx.resource::<Config>();
        el()
    }, (100.0, 100.0), Env::default());
    rt.frame(0.0);
}

#[test]
#[should_panic(expected = "is not registered")]
fn runtime_resource_panics_when_missing() {
    let rt = Runtime::new((), |_: &(), _: &mut Cx<()>| el(), (100.0, 100.0), Env::default());
    let _ = rt.resource::<Config>();
}

#[test]
#[should_panic(expected = "is not registered")]
fn runtime_resource_mut_panics_when_missing() {
    let rt = Runtime::new((), |_: &(), _: &mut Cx<()>| el(), (100.0, 100.0), Env::default());
    let _ = rt.resource_mut::<Config>();
}

#[test]
#[should_panic(expected = "already borrowed")]
fn runtime_resource_mut_panics_on_conflicting_borrow() {
    let rt = Runtime::new((), |_: &(), _: &mut Cx<()>| el(), (100.0, 100.0), Env::default())
        .with_resource(Config { name: "only" });
    let _r = rt.resource::<Config>();
    let _w = rt.resource_mut::<Config>();
}
