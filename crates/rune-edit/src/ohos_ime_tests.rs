use super::*;
use crate::TextEdit;

fn apply(edit: &mut TextEdit, effects: Effects<Action>) -> Vec<Action> {
    let actions: Vec<Action> = effects.into_iter().collect();
    for action in &actions {
        match action {
            Action::Ime(ev) => {
                edit.ime(ev);
            }
            Action::Key(ev) => {
                edit.key(ev, None);
            }
        }
    }
    actions
}

fn preedit_event(text: &str, cursor: Option<(usize, usize)>) -> Event {
    Event::Preedit { text: text.to_owned(), cursor }
}

#[test]
fn idle_noop_events_emit_no_actions_and_stay_idle() {
    let mut state = State::default();
    let noop_events = [
        Event::FinishComposing,
        Event::Cancel,
        Event::ClearPreedit,
        Event::Commit(String::new()),
        preedit_event("", None),
        preedit_event("", Some((0, 0))),
        Event::DeleteSurroundingText { before: 0, after: 0 },
        Event::DeleteSurroundingText { before: -3, after: -1 },
    ];
    for ev in noop_events {
        let out = state.step(ev);
        assert!(out.is_empty(), "expected no-op, got {out:?}");
        assert_eq!(state, State::Idle);
    }
}

#[test]
fn preedit_updates_replace_each_other_without_touching_committed_text() {
    let mut state = State::default();
    let mut edit = TextEdit::new("前缀 ");
    edit.set_caret(edit.text.len());
    let doc_len = edit.text.len();

    let out = state.step(preedit_event("ni", Some((2, 2))));
    assert_eq!(state.preedit(), Some("ni"));
    assert!(state.is_composing());
    assert_eq!(out.clone().into_iter().count(), 1);
    assert!(matches!(
        out.into_iter().next(),
        Some(Action::Ime(Ime::Preedit(ref s, Some((2, 2)), _))) if s == "ni"
    ));
    apply(&mut edit, state.step(preedit_event("ni", Some((2, 2)))));
    assert_eq!(edit.text, "前缀 ");
    assert_eq!(edit.preedit(), Some(("ni", Some((2, 2)))));

    apply(&mut edit, state.step(preedit_event("你好", Some((6, 6)))));
    assert_eq!(edit.text, "前缀 ", "repeated preedit never duplicates into committed text");
    assert_eq!(edit.text.len(), doc_len);
    assert_eq!(edit.preedit(), Some(("你好", Some((6, 6)))));
    assert_eq!(state.preedit(), Some("你好"));

    // Byte cursor positions inside multi-byte codepoints snap to char boundaries in order.
    let out = state.step(preedit_event("你好", Some((4, 1))));
    assert_eq!(
        out.into_iter().collect::<Vec<_>>(),
        vec![Action::Ime(Ime::Preedit("你好".into(), Some((0, 3)), Vec::new()))],
    );
    let out = state.step(preedit_event("你好", Some((50, 99))));
    assert!(matches!(
        out.into_iter().next(),
        Some(Action::Ime(Ime::Preedit(_, Some((6, 6)), _)))
    ));
}

#[test]
fn commit_replaces_active_preedit_and_finishes_composition() {
    let mut state = State::default();
    let mut edit = TextEdit::new("hello ");
    edit.set_caret(edit.text.len());

    apply(&mut edit, state.step(preedit_event("world", Some((5, 5)))));
    assert_eq!(edit.text, "hello ");
    assert_eq!(edit.preedit(), Some(("world", Some((5, 5)))));

    let out = state.step(Event::Commit("世界".into()));
    assert_eq!(out.clone().into_iter().count(), 1);
    assert!(matches!(
        out.clone().into_iter().next(),
        Some(Action::Ime(Ime::Commit(ref s))) if s == "世界"
    ));
    assert_eq!(state, State::Idle);
    apply(&mut edit, out);
    assert_eq!(edit.text, "hello 世界");
    assert!(!edit.is_composing());
    assert_eq!(edit.preedit(), None);

    // Committing directly from Idle inserts at the caret normally.
    apply(&mut edit, state.step(Event::Commit("!".into())));
    assert_eq!(edit.text, "hello 世界!");
}

#[test]
fn finish_composing_commits_preview_text_and_idle_finish_is_noop() {
    let mut state = State::default();
    let mut edit = TextEdit::new("A");
    edit.set_caret(1);

    apply(&mut edit, state.step(preedit_event("かんじ", Some((9, 9)))));
    assert!(edit.is_composing());
    let out = state.step(Event::FinishComposing);
    assert_eq!(state, State::Idle);
    assert_eq!(
        out.clone().into_iter().collect::<Vec<_>>(),
        vec![Action::Ime(Ime::Commit("かんじ".into()))],
    );
    apply(&mut edit, out);
    assert_eq!(edit.text, "Aかんじ");
    assert!(!edit.is_composing());
    assert!(state.step(Event::FinishComposing).is_empty());
}

#[test]
fn cancel_clear_and_empty_updates_discard_preedit_without_committing() {
    for ev in [
        Event::Cancel,
        Event::ClearPreedit,
        Event::Commit(String::new()),
        preedit_event("", Some((1, 1))),
    ] {
        let mut state = State::default();
        let mut edit = TextEdit::new("keep");
        edit.set_caret(4);
        apply(&mut edit, state.step(preedit_event("临时", Some((6, 6)))));
        assert!(edit.is_composing());

        let out = state.step(ev.clone());
        assert_eq!(state, State::Idle);
        assert_eq!(
            out.clone().into_iter().collect::<Vec<_>>(),
            vec![Action::Ime(Ime::Preedit(String::new(), None, Vec::new()))],
            "{ev:?} should emit a single empty preedit to close the field composition",
        );
        apply(&mut edit, out);
        assert_eq!(edit.text, "keep", "{ev:?} must not commit discarded preedit");
        assert!(!edit.is_composing(), "{ev:?} must end field composition");
    }
}

#[test]
fn surrounding_delete_range_counts_unicode_scalars_not_bytes() {
    // Scalars: 'a'(0..1), 'é'(1..3), '🦀'(3..7), '字'(7..10), 'b'(10..11).
    let text = "aé🦀字b";
    assert_eq!(surrounding_delete_range(text, 7, 2, 1), 1..10);
    assert_eq!(surrounding_delete_range(text, 7, 1, 1), 3..10);
    assert_eq!(surrounding_delete_range(text, 7, 0, 2), 7..11);
    assert_eq!(surrounding_delete_range(text, 7, 10, 10), 0..11);
    assert_eq!(surrounding_delete_range(text, 0, 1, 1), 0..1);
    assert_eq!(surrounding_delete_range(text, 0, 0, 1), 0..1);
    assert_eq!(surrounding_delete_range(text, 3, 0, 1), 3..7);
    assert_eq!(surrounding_delete_range(text, 99, 1, 0), 10..11);
    assert_eq!(surrounding_delete_range(text, 0, 0, 0), 0..0);

    // Mid-codepoint caret floors to the preceding char boundary instead of splitting.
    let r = surrounding_delete_range(text, 4, 1, 1);
    assert_eq!((r.start, r.end), (1, 7));

    let mut out = String::from(text);
    out.replace_range(surrounding_delete_range(text, 7, 2, 1), "");
    assert_eq!(out, "ab");
}

#[test]
fn delete_surrounding_emits_scalar_count_backspaces_and_deletes() {
    let mut state = State::default();
    let mut edit = TextEdit::new("aé🦀字b");
    edit.set_caret(7); // right after '🦀' (4 bytes for '🦀', not 1)

    let out = state.step(Event::DeleteSurroundingText { before: 2, after: 1 });
    let actions: Vec<Action> = out.clone().into_iter().collect();
    assert_eq!(actions.len(), 3, "2 scalars + 1 scalar, never UTF-8 byte counts");
    assert_eq!(
        actions,
        vec![
            Action::Key(KeyEvent::from(Key::Backspace)),
            Action::Key(KeyEvent::from(Key::Backspace)),
            Action::Key(KeyEvent::from(Key::Delete)),
        ],
    );
    for action in &actions {
        if let Action::Key(ev) = action {
            edit.key(ev, None);
        }
    }
    assert_eq!(edit.text, "ab");
    assert_eq!(state, State::Idle);

    // Pathological counts are capped at MAX_DELETE_SURROUNDING.
    let out = state.step(Event::DeleteSurroundingText {
        before: i32::MAX,
        after: 1,
    });
    let count = out.into_iter().count();
    assert_eq!(count, MAX_DELETE_SURROUNDING + 1);
}

#[test]
fn delete_surrounding_during_composition_closes_preedit_and_never_resurrects_it() {
    let mut state = State::default();
    let mut edit = TextEdit::new("hello ");
    edit.set_caret(6);
    apply(&mut edit, state.step(preedit_event("ni", Some((2, 2)))));
    assert!(edit.is_composing());
    assert!(state.is_composing());

    let out = state.step(Event::DeleteSurroundingText { before: 1, after: 0 });
    assert_eq!(state, State::Idle, "state leaves Composing together with TextEdit");
    assert_eq!(
        out.clone().into_iter().next(),
        Some(Action::Ime(Ime::Preedit(String::new(), None, Vec::new()))),
        "preedit is explicitly cleared before Backspace edits committed text",
    );
    apply(&mut edit, out);
    assert!(!edit.is_composing());
    assert_eq!(edit.text, "hello", "one Backspace deletes one committed char, no preedit commit");

    assert!(
        state.step(Event::FinishComposing).is_empty(),
        "a later finish must not commit the discarded preedit",
    );
    assert_eq!(edit.text, "hello");
}

#[test]
fn preedit_then_commit_ordering_across_batched_events_is_preserved() {
    let mut state = State::default();
    let mut edit = TextEdit::new("X");
    edit.set_caret(1);

    // Host drains two IME callbacks into one batch before delivering to the runtime.
    let mut batch = Vec::new();
    batch.extend(state.step(preedit_event("zhong", Some((5, 5)))));
    batch.extend(state.step(preedit_event("中国", Some((6, 6)))));
    batch.extend(state.step(Event::Commit("中国".into())));
    batch.extend(state.step(Event::Commit(" ".into())));
    batch.extend(state.step(preedit_event("rén", Some((3, 3)))));
    batch.extend(state.step(Event::FinishComposing));

    assert_eq!(batch.len(), 6);
    for action in batch {
        match action {
            Action::Ime(ev) => {
                edit.ime(&ev);
            }
            Action::Key(ev) => {
                edit.key(&ev, None);
            }
        }
    }
    assert_eq!(edit.text, "X中国 rén");
    assert!(!edit.is_composing());
    assert_eq!(state, State::Idle);
}

#[test]
fn select_reconversion_maps_to_ime_select_without_dropping_composition() {
    let mut state = State::default();
    assert_eq!(
        state.step(Event::Select(3..9)).into_iter().collect::<Vec<_>>(),
        vec![Action::Ime(Ime::Select(3..9))],
    );
    apply_preedit(&mut state, " abc ");
    assert_eq!(state.preedit(), Some(" abc "));
    assert_eq!(
        state.step(Event::Select(0..3)).into_iter().collect::<Vec<_>>(),
        vec![Action::Ime(Ime::Select(0..3))],
    );
    assert_eq!(state.preedit(), Some(" abc "), "reconversion select keeps composition state");
}

fn apply_preedit(state: &mut State, text: &str) {
    let out = state.step(preedit_event(text, Some((text.len(), text.len()))));
    assert!(!out.is_empty());
}

#[test]
fn enter_key_sends_enter_when_idle_and_commits_preedit_when_composing() {
    let mut st = State::Idle;
    let fx: Vec<Action> = step(&mut st, Event::EnterKey).into_iter().collect();
    assert_eq!(fx, vec![Action::Key(KeyEvent::from(Key::Enter))]);
    assert_eq!(st, State::Idle);

    step(&mut st, Event::Preedit { text: "nihao".to_owned(), cursor: None });
    assert!(st.is_composing());
    let fx: Vec<Action> = step(&mut st, Event::EnterKey).into_iter().collect();
    assert_eq!(fx, vec![Action::Ime(Ime::Commit("nihao".to_owned()))]);
    assert_eq!(st, State::Idle);
}
