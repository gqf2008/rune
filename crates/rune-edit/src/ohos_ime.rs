//! Pure OpenHarmony / HarmonyOS NEXT input-method composition state machine.
//!
//! Converts the HarmonyOS NDK text-editor proxy callbacks (`insertText` / commit text,
//! `setPreviewText` / composing update, `finishTextPreview`, `deleteSurroundingText`,
//! clear/cancel preview) into ordered Rune [`Ime`] and [`KeyEvent`] actions that a host
//! applies to `Runtime::ime` and `Runtime::key`.
//!
//! Compiles on every target with no OS dependencies so host-side unit tests verify the full
//! composition lifecycle off-device.

use std::ops::Range;

use rune_core::machine::Effects;

use crate::{Ime, Key, KeyEvent};

/// Upper bound on synthetic Backspace/Delete key events emitted by one
/// `deleteSurroundingText` request so a malformed IME count cannot stall the UI thread.
pub const MAX_DELETE_SURROUNDING: usize = 4096;

/// Composition state tracked by the HarmonyOS host for the currently focused text field.
///
/// Preedit text is never part of [`TextEdit::text`](crate::TextEdit::text) until committed;
/// keeping it in `Composing` lets `FinishComposing` commit exactly what the IME last previewed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Composing {
        preedit: String,
        cursor: Option<(usize, usize)>,
    },
}

impl State {
    /// Steps the machine; see [`step`].
    pub fn step(&mut self, event: Event) -> Effects<Action> {
        step(self, event)
    }

    /// Whether an input method composition is currently open.
    pub fn is_composing(&self) -> bool {
        matches!(self, Self::Composing { .. })
    }

    /// The active preedit text, if composing.
    pub fn preedit(&self) -> Option<&str> {
        match self {
            Self::Idle => None,
            Self::Composing { preedit, .. } => Some(preedit.as_str()),
        }
    }
}

/// Input events arriving from the HarmonyOS input method (`InputMethodProxy` callbacks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `insertText` / commit text: inserts `text` at the caret, replacing any active preedit.
    Commit(String),
    /// `setPreviewText` / composing text update. `cursor` is a UTF-8 byte range within
    /// `text` and is clamped to char boundaries.
    Preedit { text: String, cursor: Option<(usize, usize)> },
    /// `finishTextPreview` / finish composing: commits the active preedit as ordinary text.
    FinishComposing,
    /// Input session ended or was canceled: discards the active preedit uncommitted.
    Cancel,
    /// Explicit clear-preview / clear-composing request: discards preedit without committing.
    ClearPreedit,
    /// `deleteSurroundingText(beforeLength, afterLength)` in Backspace/Delete steps around the
    /// caret. Negative counts are treated as zero and each count is capped at
    /// [`MAX_DELETE_SURROUNDING`]. An active preedit is discarded (closed uncommitted) and `state`
    /// returns to [`State::Idle`] before deleting so the machine stays in sync with `TextEdit`,
    /// whose committed-text deletion cancels its composition.
    DeleteSurroundingText { before: i32, after: i32 },
    /// IME requests a byte range of the document to convert (`Ime::Select`).
    Select(Range<usize>),
    /// `sendEnterKey`: Enter when idle, or finishes an active preedit first when composing.
    EnterKey,
}

/// One ordered action a HarmonyOS host performs on its runtime.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Deliver via `LayerHost::runtime_mut().ime(ev)`.
    Ime(Ime),
    /// Deliver via `LayerHost::runtime_mut().key(ev)`.
    Key(KeyEvent),
}

/// Steps `state` by one HarmonyOS input-method `event`, returning the ordered Rune actions
/// to apply. No event touches the OS or performs I/O.
pub fn step(state: &mut State, event: Event) -> Effects<Action> {
    match event {
        Event::Commit(text) if text.is_empty() => match std::mem::take(state) {
            State::Idle => Effects::none(),
            State::Composing { .. } => Effects::one(clear_preedit_action()),
        },
        Event::Commit(text) => {
            *state = State::Idle;
            Effects::one(Action::Ime(Ime::Commit(text)))
        }
        Event::Preedit { text, .. } if text.is_empty() => match std::mem::take(state) {
            State::Idle => Effects::none(),
            State::Composing { .. } => Effects::one(clear_preedit_action()),
        },
        Event::Preedit { text, cursor } => {
            let cursor = sanitize_cursor(&text, cursor);
            *state = State::Composing { preedit: text.clone(), cursor };
            Effects::one(Action::Ime(Ime::Preedit(text, cursor, Vec::new())))
        }
        Event::FinishComposing => match std::mem::take(state) {
            State::Idle => Effects::none(),
            // `Ime::Commit` replaces the field's preedit with committed text, so finishing
            // keeps the previewed text and needs no platform-specific runtime method.
            State::Composing { preedit, .. } => {
                Effects::one(Action::Ime(Ime::Commit(preedit)))
            }
        },
        Event::Cancel | Event::ClearPreedit => match std::mem::take(state) {
            State::Idle => Effects::none(),
            State::Composing { .. } => Effects::one(clear_preedit_action()),
        },
        Event::DeleteSurroundingText { before, after } => {
            let before = clamp_delete_count(before);
            let after = clamp_delete_count(after);
            if before == 0 && after == 0 {
                return Effects::none();
            }
            let backspace = Action::Key(KeyEvent::from(Key::Backspace));
            let delete = Action::Key(KeyEvent::from(Key::Delete));
            let mut out = Vec::with_capacity(before + after + 1);
            if state.is_composing() {
                *state = State::Idle;
                out.push(clear_preedit_action());
            }
            out.resize(out.len() + before, backspace);
            out.resize(out.len() + after, delete);
            Effects::Many(out)
        }
        Event::Select(range) => Effects::one(Action::Ime(Ime::Select(range))),
        Event::EnterKey => match std::mem::take(state) {
            State::Idle => Effects::one(Action::Key(KeyEvent::from(Key::Enter))),
            State::Composing { preedit, .. } => {
                Effects::one(Action::Ime(Ime::Commit(preedit)))
            }
        },
    }
}

fn clear_preedit_action() -> Action {
    Action::Ime(Ime::Preedit(String::new(), None, Vec::new()))
}

fn clamp_delete_count(count: i32) -> usize {
    count.clamp(0, MAX_DELETE_SURROUNDING as i32) as usize
}

fn sanitize_cursor(text: &str, cursor: Option<(usize, usize)>) -> Option<(usize, usize)> {
    cursor.map(|(a, b)| {
        let a = text.floor_char_boundary(a.min(text.len()));
        let b = text.floor_char_boundary(b.min(text.len()));
        (a.min(b), a.max(b))
    })
}

/// Byte range `[start, end)` that deleting `before_chars` Unicode scalars before `caret`
/// and `after_chars` Unicode scalars after `caret` removes from `text`.
///
/// `caret` is clamped to `text.len()` and floored to a UTF-8 char boundary. Callers that
/// only emit Backspace/Delete key events don't need this; it is provided for hosts that
/// compute explicit ranges or test parity.
pub fn surrounding_delete_range(
    text: &str,
    caret: usize,
    before_chars: usize,
    after_chars: usize,
) -> Range<usize> {
    let caret = text.floor_char_boundary(caret.min(text.len()));
    let start = if before_chars == 0 {
        caret
    } else {
        text[..caret]
            .char_indices()
            .rev()
            .take(before_chars)
            .last()
            .map_or(0, |(i, _)| i)
    };
    let end = text[caret..]
        .char_indices()
        .nth(after_chars)
        .map_or(text.len(), |(i, _)| caret + i);
    start..end
}

#[cfg(test)]
#[path = "ohos_ime_tests.rs"]
mod tests;
