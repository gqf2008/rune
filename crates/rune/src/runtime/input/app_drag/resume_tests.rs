use super::*;
use crate::app_drag::{
    DragPayload, PayloadDragOutcome, alloc_drag_id, alloc_window_id, reset_global_for_test,
};
use crate::{Cx, DragItem, DragOutcome, El, Env, Runtime, col, el};

struct Guard;

impl Guard {
    fn acquire() -> Self {
        reset_global_for_test();
        Self
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        reset_global_for_test();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DocId(u32);

#[derive(Default)]
struct ResumeApp {
    mount_source: bool,
    within_app: bool,
    handoff_on_hover: bool,
    log: Vec<String>,
    payload_ends: Vec<PayloadDragOutcome>,
    drag_out_ends: Vec<DragOutcome>,
    drops: Vec<u32>,
}

impl ResumeApp {
    fn new() -> Self {
        Self { mount_source: true, ..Self::default() }
    }
}

fn resume_view(s: &ResumeApp, _: &mut Cx<ResumeApp>) -> El {
    let mut root = col().w_full().h_full();
    if s.mount_source {
        let src = el()
            .key("doc")
            .absolute(10.0, 10.0)
            .size(80.0, 40.0)
            .on_drag_payload(|_: &ResumeApp| Some(DragPayload::new(DocId(7))))
            .drag_preview_label("Doc #7")
            .on_payload_drag_start(|st: &mut ResumeApp, p, _| {
                if let Some(id) = p.downcast_ref::<DocId>() {
                    st.log.push(format!("app-start {}", id.0));
                }
            })
            .on_payload_drag_end(|st: &mut ResumeApp, o, _| {
                st.payload_ends.push(o);
                st.log.push(format!("app-end {o:?}"));
            })
            .drag_out(|st: &ResumeApp| {
                let mut item = DragItem::new().text("doc.txt").resume_in_app();
                if st.within_app {
                    item = item.within_app();
                }
                Some(item)
            })
            .on_drag_start(|st: &mut ResumeApp, _| {
                st.log.push("os-start".into());
            })
            .on_drag_end(|st: &mut ResumeApp, o, _| {
                st.drag_out_ends.push(o);
                st.log.push(format!("os-end {o:?}"));
            });
        root = root.child(src);
    }
    root.child(
        el().key("folder")
            .absolute(100.0, 10.0)
            .size(80.0, 80.0)
            .accepts_payload(|_: &ResumeApp, p| p.is::<DocId>())
            .on_payload_hover(|st: &mut ResumeApp, h, tx| {
                st.log.push(format!("hover {:?}", h.phase()));
                if st.handoff_on_hover && h.entered() {
                    tx.handoff_drag_out(DragItem::new().text("exported").resume_in_app());
                }
            })
            .on_payload_drop_as(|st: &mut ResumeApp, doc: &DocId, _, _| {
                st.drops.push(doc.0);
                st.log.push(format!("drop {}", doc.0));
            }),
    )
}

fn make_rt(state: ResumeApp, resume_supported: bool) -> Runtime<ResumeApp> {
    let mut rt = Runtime::new(state, resume_view, (200.0, 200.0), Env::new(true, 1.0));
    rt.core_mut().set_os_drag(true);
    rt.core_mut().set_os_drag_resume(resume_supported);
    rt.frame(0.0);
    rt
}

#[test]
fn step_app_drag_suspend_resume_and_finish_transitions() {
    let mut phase = AppDragPhase::Idle;
    let id = alloc_drag_id();
    let win = alloc_window_id();
    let _ = step_app_drag(
        &mut phase,
        AppDragEvent::Arm { path: "doc".into(), origin: (10.0, 10.0), threshold: 4.0 },
    );
    let _ = step_app_drag(
        &mut phase,
        AppDragEvent::Started { id, payload: DragPayload::new(DocId(1)), source_window: win },
    );

    // Suspend emits no Finish and ignores pointer cancel/escape/release while OS owns the drag.
    assert!(step_app_drag(&mut phase, AppDragEvent::Suspend).is_empty());
    assert!(matches!(phase, AppDragPhase::Suspended { id: cur, .. } if cur == id));
    for ev in [AppDragEvent::Cancel, AppDragEvent::Escape, AppDragEvent::Release] {
        assert!(step_app_drag(&mut phase, ev).is_empty());
        assert!(matches!(phase, AppDragPhase::Suspended { id: cur, .. } if cur == id));
    }

    // Resume returns to Dragging with the same id and no NotifyStart.
    assert!(step_app_drag(&mut phase, AppDragEvent::Resume).is_empty());
    assert!(matches!(phase, AppDragPhase::Dragging { id: cur, .. } if cur == id));

    // Re-suspend then external Handoff ends once with HandedOff.
    assert!(step_app_drag(&mut phase, AppDragEvent::Suspend).is_empty());
    let done: Vec<_> = step_app_drag(&mut phase, AppDragEvent::Handoff).into_iter().collect();
    assert!(matches!(phase, AppDragPhase::Idle));
    assert!(matches!(
        done.as_slice(),
        [AppDragEffect::Finish { id: cur, outcome: PayloadDragOutcome::HandedOff, .. }] if *cur == id
    ));

    // A new Arm while Suspended cancels the stale suspended session cleanly.
    let id2 = alloc_drag_id();
    phase = AppDragPhase::Suspended {
        id: id2,
        source_path: "doc".into(),
        payload: DragPayload::new(DocId(2)),
        source_window: win,
    };
    let armed: Vec<_> = step_app_drag(
        &mut phase,
        AppDragEvent::Arm { path: "other".into(), origin: (0.0, 0.0), threshold: 4.0 },
    )
    .into_iter()
    .collect();
    assert!(matches!(phase, AppDragPhase::Pending { .. }));
    assert!(matches!(
        armed.as_slice(),
        [AppDragEffect::Finish { id: cur, outcome: PayloadDragOutcome::Cancelled, .. }] if *cur == id2
    ));
}

#[test]
fn dual_drag_suspends_resumes_same_id_and_drops_in_app() {
    let _g = Guard::acquire();
    let mut rt = make_rt(ResumeApp::new(), true);

    rt.pointer_down(25.0, 25.0);
    rt.pointer_move(120.0, 40.0);
    rt.frame(1.0 / 60.0);
    let orig_id = rt.active_app_drag().expect("active drag").id;
    assert_eq!(rt.app_drag_hovered().as_deref(), Some("folder"));

    // Exit window -> suspends in-app drag instead of finishing with HandedOff.
    rt.pointer_move(240.0, 50.0);
    assert!(!rt.is_app_dragging());
    assert!(rt.core().has_suspended_app_drag());
    assert_eq!(rt.core().suspended_app_drag_started_outside(), Some(true));
    let start = rt.take_drag_out().expect("OS drag armed");
    assert!(start.item.resumes_in_app());

    // Capture loss / cancel_pointer while OS owns the drag must not cancel the suspended session.
    rt.core_mut().cancel_pointer();
    assert!(rt.core().has_suspended_app_drag());

    rt.frame(2.0 / 60.0);
    assert!(rt.app_drag_preview_rect().is_none());
    assert!(rt.state.payload_ends.is_empty());
    assert_eq!(rt.state.log, ["app-start 7", "hover Enter", "hover Leave", "os-start"]);

    // OS drag ends with Resumed -> same AppDragId, no second app-start.
    rt.drag_end_sink().borrow_mut().push((start.path, DragOutcome::Resumed));
    rt.frame(3.0 / 60.0);
    assert!(rt.is_app_dragging());
    assert!(!rt.core().has_suspended_app_drag());
    assert_eq!(rt.active_app_drag().expect("resumed drag").id, orig_id);
    assert_eq!(rt.state.drag_out_ends, [DragOutcome::Resumed]);
    assert!(rt.state.payload_ends.is_empty());

    // Move back over folder and drop -> single on_payload_drag_end(Dropped).
    rt.pointer_move(130.0, 40.0);
    rt.frame(4.0 / 60.0);
    assert_eq!(rt.app_drag_hovered().as_deref(), Some("folder"));
    rt.pointer_up(130.0, 40.0);
    rt.frame(5.0 / 60.0);

    assert!(!rt.is_app_dragging());
    assert_eq!(rt.state.drops, [7]);
    assert_eq!(rt.state.payload_ends, [PayloadDragOutcome::Dropped]);
    assert_eq!(
        rt.state.log,
        [
            "app-start 7",
            "hover Enter",
            "hover Leave",
            "os-start",
            "os-end Resumed",
            "hover Enter",
            "drop 7",
            "hover Leave",
            "app-end Dropped",
        ]
    );
}

#[test]
fn dual_drag_re_hands_off_on_second_exit_and_finishes_externally_once() {
    let _g = Guard::acquire();
    let mut rt = make_rt(ResumeApp::new(), true);

    rt.pointer_down(25.0, 25.0);
    rt.pointer_move(60.0, 25.0);
    rt.frame(1.0 / 60.0);
    let orig_id = rt.active_app_drag().expect("active drag").id;

    // First exit + eager host resume + immediate second exit before frame drains first Resumed.
    rt.pointer_move(240.0, 25.0);
    let first = rt.take_drag_out().expect("first OS drag");
    rt.frame(2.0 / 60.0);

    rt.drag_end_sink().borrow_mut().push((first.path, DragOutcome::Resumed));
    assert!(rt.core_mut().resume_suspended_app_drag_eager());
    assert!(rt.core_mut().take_needs_host_resume());
    assert_eq!(rt.active_app_drag().expect("resumed").id, orig_id);

    // Second exit before frame() drains the first DragOutcome::Resumed.
    rt.pointer_move(250.0, 25.0);
    let second = rt.take_drag_out().expect("second OS drag");
    assert!(rt.core().has_suspended_app_drag());

    rt.frame(3.0 / 60.0);
    assert!(
        rt.core().has_suspended_app_drag(),
        "stale first DragOutcome::Resumed must not resume the second OS excursion"
    );
    assert!(!rt.is_app_dragging());
    assert_eq!(rt.state.drag_out_ends, [DragOutcome::Resumed]);
    assert!(rt.state.payload_ends.is_empty());

    // Second OS excursion finishes externally -> single HandedOff.
    rt.drag_end_sink().borrow_mut().push((second.path, DragOutcome::Copied));
    rt.frame(4.0 / 60.0);
    assert!(!rt.core().has_suspended_app_drag());
    assert_eq!(rt.state.drag_out_ends, [DragOutcome::Resumed, DragOutcome::Copied]);
    assert_eq!(rt.state.payload_ends, [PayloadDragOutcome::HandedOff]);
    assert_eq!(
        rt.state.log,
        ["app-start 7", "os-start", "os-end Resumed", "os-start", "os-end Copied", "app-end HandedOff"]
    );
}

#[test]
fn unmounted_source_keeps_fallbacks_across_resume_and_second_exit() {
    let _g = Guard::acquire();
    let mut rt = make_rt(ResumeApp::new(), true);

    rt.pointer_down(25.0, 25.0);
    rt.pointer_move(60.0, 25.0);
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.mount_source = false);
    rt.frame(2.0 / 60.0);
    assert!(rt.find("doc").is_none());

    rt.pointer_move(240.0, 25.0);
    let first = rt.take_drag_out().expect("first OS drag from unmounted source");
    rt.frame(2.0 / 60.0);
    rt.drag_end_sink().borrow_mut().push((first.path, DragOutcome::Resumed));
    rt.frame(3.0 / 60.0);
    assert!(rt.is_app_dragging());

    rt.pointer_move(240.0, 25.0);
    let second = rt.take_drag_out().expect("second OS drag from unmounted source");
    rt.frame(4.0 / 60.0);
    rt.drag_end_sink().borrow_mut().push((second.path, DragOutcome::Cancelled));
    rt.frame(5.0 / 60.0);

    assert_eq!(rt.state.drag_out_ends, [DragOutcome::Resumed, DragOutcome::Cancelled]);
    assert_eq!(rt.state.payload_ends, [PayloadDragOutcome::HandedOff]);
    assert_eq!(
        rt.state.log.iter().filter(|s| s.as_str() == "os-start").count(),
        2
    );
}

#[test]
fn explicit_handoff_inside_viewport_records_started_outside_false() {
    let _g = Guard::acquire();
    let mut state = ResumeApp::new();
    state.handoff_on_hover = true;
    let mut rt = make_rt(state, true);

    rt.pointer_down(25.0, 25.0);
    rt.pointer_move(120.0, 40.0);
    rt.frame(1.0 / 60.0);

    assert!(rt.core().has_suspended_app_drag());
    assert_eq!(rt.core().suspended_app_drag_started_outside(), Some(false));
    assert!(rt.state.payload_ends.is_empty());

    // Leaving the request untaken cancels it on the next frame and settles the suspended drag.
    rt.frame(2.0 / 60.0);
    assert!(!rt.core().has_suspended_app_drag());
    assert_eq!(rt.state.drag_out_ends, [DragOutcome::Cancelled]);
    assert_eq!(rt.state.payload_ends, [PayloadDragOutcome::HandedOff]);
}

#[test]
fn unsupported_platform_and_within_app_stay_one_way_handed_off() {
    let _g = Guard::acquire();

    // Unsupported platform (e.g. macOS / Wayland explicit handoff / iOS).
    let mut rt = make_rt(ResumeApp::new(), false);
    rt.pointer_down(25.0, 25.0);
    rt.pointer_move(60.0, 25.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(240.0, 25.0);
    assert!(!rt.core().has_suspended_app_drag());
    let _ = rt.take_drag_out().expect("OS drag armed");
    rt.frame(2.0 / 60.0);
    assert_eq!(rt.state.payload_ends, [PayloadDragOutcome::HandedOff]);

    // `within_app()` overrides `resume_in_app()`.
    let mut state = ResumeApp::new();
    state.within_app = true;
    let mut rt2 = make_rt(state, true);
    rt2.pointer_down(25.0, 25.0);
    rt2.pointer_move(60.0, 25.0);
    rt2.frame(1.0 / 60.0);
    rt2.pointer_move(240.0, 25.0);
    assert!(!rt2.core().has_suspended_app_drag());
    let start = rt2.take_drag_out().expect("OS drag armed");
    assert!(!start.item.resumes_in_app());
    rt2.frame(2.0 / 60.0);
    assert_eq!(rt2.state.payload_ends, [PayloadDragOutcome::HandedOff]);
}
