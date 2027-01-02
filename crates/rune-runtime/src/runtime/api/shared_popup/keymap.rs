//! Keymap inheritance and unhandled action/key bubbling from shared-state popup `RuntimeCore`s
//! (`PopupHost::open_shared`) to their owning parent window (#14086).

use crate::input::keymap::ActionScope;
use crate::runtime::RuntimeCore;
use crate::runtime::driver::AppDriver;
use crate::runtime::input::KeyOutcome;
use crate::runtime::input::action::queue::merge;
use crate::runtime::input::keymap::TriedKeymapHandlers;
use crate::{KeyEvent, KeyModifierState, PhysicalKeyCode, Tx};

/// Upper bound on unhandled actions or keymap keys buffered between shared-popup sync turns.
#[doc(hidden)]
pub const MAX_PENDING_SHARED_KEYMAP: usize = 64;

/// A key press that a focused shared popup did not consume (and did not use to dismiss itself on
/// `Escape` or explicitly unbind), forwarded to be matched against the owning window's [`Keymap`].
#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct ForwardedKeymapKey {
    pub ev: KeyEvent,
    pub physical_key: Option<PhysicalKeyCode>,
    pub key_base: Option<char>,
    pub modifier_state: KeyModifierState,
    pub repeat: bool,
    pub editable: bool,
}

/// Appends `item` to `dst`, dropping the oldest entry once [`MAX_PENDING_SHARED_KEYMAP`] is reached.
#[doc(hidden)]
pub fn push_bounded_keymap<T>(dst: &mut Vec<T>, item: T) {
    if dst.len() >= MAX_PENDING_SHARED_KEYMAP {
        dst.remove(0);
    }
    dst.push(item);
}

impl RuntimeCore {
    /// Records an action dispatched via `Tx::dispatch_action` that no element in this shared popup
    /// handled, so the owning window receives it on the next sync.
    #[inline]
    pub(crate) fn record_unhandled_shared_popup_action(&mut self, id: &str) {
        let Some(sp) = self.kbd.shared_popup.as_deref_mut() else { return };
        if !sp.forward_requests || id.is_empty() {
            return;
        }
        push_bounded_keymap(&mut sp.unhandled_actions, vec![id.to_owned()]);
    }

    /// Records the ordered action candidates of a completed multi-keystroke chord that no element
    /// in this shared popup handled (stopping before any explicit unbind `None`). Returns `true`
    /// when at least one candidate was queued for the owning window.
    pub(crate) fn record_unhandled_shared_popup_candidates(
        &mut self,
        candidates: &[Option<String>],
    ) -> bool {
        let Some(sp) = self.kbd.shared_popup.as_deref_mut() else { return false };
        if !sp.forward_requests {
            return false;
        }
        let mut ids = Vec::new();
        for candidate in candidates {
            let Some(id) = candidate.as_deref() else { break };
            if !id.is_empty() {
                ids.push(id.to_owned());
            }
        }
        if ids.is_empty() {
            return false;
        }
        push_bounded_keymap(&mut sp.unhandled_actions, ids);
        true
    }

    /// Marks the currently routed key press as explicitly unbound by this shared popup's key
    /// context so it is not forwarded to the owning window's keymap.
    #[inline]
    pub(crate) fn note_shared_popup_key_unbound(&mut self) {
        if let Some(sp) = self.kbd.shared_popup.as_deref_mut()
            && sp.forward_requests
        {
            sp.last_key_unbound = true;
        }
    }

    /// Takes any unhandled action candidate lists recorded on this shared popup since the last
    /// drain.
    #[inline]
    #[doc(hidden)]
    pub fn take_unhandled_shared_popup_actions(&mut self) -> Vec<Vec<String>> {
        self.kbd
            .shared_popup
            .as_deref_mut()
            .map_or_else(Vec::new, |sp| std::mem::take(&mut sp.unhandled_actions))
    }

    /// Resets per-key consumption and explicit-unbind markers before dispatching a key press into
    /// a shared popup.
    #[inline]
    #[doc(hidden)]
    pub fn begin_shared_popup_key(&mut self) {
        self.kbd.note_key_consumed(false);
        if let Some(sp) = self.kbd.shared_popup.as_deref_mut() {
            sp.last_key_unbound = false;
        }
    }

    /// Returns `true` when the key press just dispatched into this shared popup was neither
    /// consumed nor explicitly unbound in the popup's key context.
    #[inline]
    #[doc(hidden)]
    pub fn take_shared_popup_key_unhandled(&mut self) -> bool {
        let consumed = self.take_key_consumed();
        let unbound = self
            .kbd
            .shared_popup
            .as_deref_mut()
            .is_some_and(|sp| std::mem::take(&mut sp.last_key_unbound));
        !consumed && !unbound
    }

    /// Dispatches unhandled actions and unhandled key presses bubbled from a shared popup against
    /// this owning window's tree and active [`Keymap`].
    pub(crate) fn apply_shared_popup_keymap_outcome(
        &mut self,
        app: &mut dyn AppDriver,
        actions: Vec<Vec<String>>,
        keys: Vec<ForwardedKeymapKey>,
        tx: &mut Tx,
    ) -> bool {
        let mut changed = false;
        for candidates in actions {
            let layer_scope = self.active_layer_scope();
            for id in candidates {
                if id.is_empty() {
                    continue;
                }
                let mut sub = self.transaction(app);
                sub.clock = tx.clock;
                if self.dispatch_keymap_action(app, &id, &mut sub, layer_scope) {
                    let live_only = std::mem::take(&mut sub.live_only);
                    let _ = std::mem::take(&mut sub.local_only);
                    if live_only {
                        sub.strip_live_only_motion();
                    }
                    merge(tx, sub);
                    changed |= !live_only;
                    break;
                }
            }
        }
        for key in keys {
            if !self.kbd.keymap.is_routing_active() {
                break;
            }
            changed |= self.run_shared_popup_keymap_key(app, &key, tx);
        }
        changed
    }

    fn run_shared_popup_keymap_key(
        &mut self,
        app: &mut dyn AppDriver,
        key: &ForwardedKeymapKey,
        tx: &mut Tx,
    ) -> bool {
        if matches!(key.ev.key, crate::Key::Modifier { .. })
            || (matches!(key.ev.key, crate::Key::Media(_)) && !self.kbd.media_keys)
            || self.composing(app)
            || app.playground_typing()
        {
            return false;
        }
        let mut sub = self.transaction(app);
        sub.by_keys = true;
        sub.key_repeat = key.repeat;
        sub.physical_key = key.physical_key;
        sub.key_base = key.key_base;
        sub.key_modifier_state = key.modifier_state;
        sub.mods = key.ev.mods;
        sub.clock = tx.clock;
        self.refresh_tx_focus(&mut sub);
        let layer_scope = self.active_layer_scope();
        let mut tried = TriedKeymapHandlers::new();
        let outcome = if let Some(outcome) =
            self.route_keymap_key(app, &key.ev, key.repeat, &mut sub, layer_scope, &mut tried)
        {
            outcome
        } else if self.kbd.keymap.is_routing_active()
            && !self.kbd.keymap.is_pending()
            && let Some(outcome) = self.route_keymap_idle_in_scope(
                app,
                &key.ev,
                key.repeat,
                &mut sub,
                layer_scope,
                ActionScope::WindowFallback,
                &mut tried,
                key.editable,
            )
        {
            outcome
        } else {
            KeyOutcome::Ignored
        };
        if !outcome.consumed() {
            return false;
        }
        let live_only = std::mem::take(&mut sub.live_only);
        let _ = std::mem::take(&mut sub.local_only);
        if live_only {
            sub.strip_live_only_motion();
        }
        merge(tx, sub);
        outcome.commits() && !live_only
    }
}
