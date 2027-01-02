//! JSPI promising-turn bridge for profile-split web builds (`#14103`).
//!
//! When `scripts/web-chunk-loader.mjs` binds a profile-split `main.wasm` in a browser supporting
//! `WebAssembly.Suspending` and `WebAssembly.promising`, it wraps the exported
//! `__rune_split_promising_entry` function with `WebAssembly.promising` and installs
//! `window.__runeSplitRunPromising`, `window.__runeSplitSetPromising`, and
//! `window.__runeSplitInhibitSuspend`.
//!
//! Entering `rune-window` turns through [`run_in_promising_turn`] runs the turn synchronously on
//! the hot path (no cold stub hit), while allowing a cold placeholder stub to suspend cleanly on
//! the loader's async `fetch` + compile instead of blocking the main thread on a synchronous XHR.
//! When `jspi` is disabled, `target_feature = "atomics"` is enabled, JSPI is unavailable, or the
//! build is not code-split, every turn runs inline synchronously with no suspension.

#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
use std::cell::RefCell;

#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
use wasm_bindgen::{JsCast, JsValue};

#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
crate::tls::thread_local! {
    static PENDING_TURN: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
fn lookup_js_fn(name: &str) -> Option<(web_sys::Window, js_sys::Function)> {
    let window = web_sys::window()?;
    let prop = js_sys::Reflect::get(&window, &JsValue::from_str(name)).ok()?;
    let func = prop.dyn_into::<js_sys::Function>().ok()?;
    Some((window, func))
}

#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
fn set_split_promising(active: bool) {
    if let Some((window, func)) = lookup_js_fn("__runeSplitSetPromising") {
        drop(func.call1(&window, &JsValue::from_bool(active)));
    }
}

/// Raw WebAssembly entry point wrapped by `WebAssembly.promising` in `chunk-loader.js`.
///
/// Kept exported on `--split` builds via `wasm-bindgen --keep-lld-exports` so there are no
/// intervening JS frames between the `WebAssembly.promising` boundary and the loader bridge's
/// `WebAssembly.Suspending` import.
#[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
#[allow(unsafe_code)]
// SAFETY: `__rune_split_promising_entry` is a unique Rune-internal symbol with C ABI `() -> ()`
// and no raw-pointer arguments or callers assuming any other signature.
#[unsafe(export_name = "__rune_split_promising_entry")]
pub extern "C" fn __rune_split_promising_entry() {
    struct ExitGuard;
    impl Drop for ExitGuard {
        fn drop(&mut self) {
            set_split_promising(false);
        }
    }
    let _guard = ExitGuard;
    let work = PENDING_TURN.with(|slot| slot.borrow_mut().take());
    if let Some(work) = work {
        work();
    }
}

/// Runs `f` inside `chunk-loader.js`'s `WebAssembly.promising` entry when JSPI split-chunk
/// suspension is active, or inline synchronously otherwise.
///
/// When `f` hits no unloaded cold stub, `WebAssembly.promising` runs `f` to completion before
/// this function returns. When `f` suspends on an async chunk load, this function returns
/// immediately and `f` resumes once the chunk is instantiated.
#[inline(never)]
pub fn run_in_promising_turn(f: impl FnOnce() + 'static) {
    #[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
    {
        std::hint::black_box(__rune_split_promising_entry as extern "C" fn());
        let Some((window, runner)) = lookup_js_fn("__runeSplitRunPromising") else {
            f();
            return;
        };
        PENDING_TURN.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(f));
        });
        drop(runner.call0(&window));
        // If the loader declined to enter (e.g. before `bindMain` or with JSPI disabled), run the
        // turn inline so it is never dropped.
        if let Some(leftover) = PENDING_TURN.with(|slot| slot.borrow_mut().take()) {
            leftover();
        }
    }
    #[cfg(any(target_feature = "atomics", not(feature = "jspi")))]
    {
        f();
    }
}

/// RAII guard that temporarily disables JSPI cold-stub suspension (falling back to `loadSync`),
/// for example while a `requestAnimationFrame`-scoped WebGPU swapchain texture is held.
pub struct SplitSuspendGuard {
    #[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
    active: bool,
}

impl Drop for SplitSuspendGuard {
    fn drop(&mut self) {
        #[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
        if self.active
            && let Some((window, func)) = lookup_js_fn("__runeSplitInhibitSuspend")
        {
            drop(func.call1(&window, &JsValue::from_f64(-1.0)));
        }
    }
}

/// Inhibits JSPI cold-stub suspension until the returned [`SplitSuspendGuard`] is dropped.
#[must_use]
pub fn inhibit_split_suspend() -> SplitSuspendGuard {
    #[cfg(all(not(target_feature = "atomics"), feature = "jspi"))]
    {
        let active = lookup_js_fn("__runeSplitInhibitSuspend")
            .is_some_and(|(window, func)| func.call1(&window, &JsValue::from_f64(1.0)).is_ok());
        SplitSuspendGuard { active }
    }
    #[cfg(any(target_feature = "atomics", not(feature = "jspi")))]
    {
        SplitSuspendGuard {}
    }
}
