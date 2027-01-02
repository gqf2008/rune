//! Detection for unsplit `rune split --instrument` recording modules on `wasm32`.
//!
//! An instrumented build is a single unsplit module that still contains every `#[rune::split]`
//! body and exports `__rune_profile_len` (preserved by `wasm-bindgen --keep-lld-exports`). When
//! `window.__runeSplitLoad` is absent, the browser split runtime resolves loads in-module so
//! custom host pages do not need a stand-in JS hook during startup recording.

use std::cell::Cell;

use wasm_bindgen::{JsCast, JsValue};

use super::loader::is_valid_build_id;

const PROFILE_LEN_EXPORT: &str = "__rune_profile_len";
const PROFILE_HASH_LO_EXPORT: &str = "__rune_profile_hash_lo";
const PROFILE_HASH_HI_EXPORT: &str = "__rune_profile_hash_hi";
const FALLBACK_BUILD_ID: &str = "0000000000000000";

rune_core::tls::thread_local! {
    static CACHED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Returns `true` when the running Wasm instance exports `__rune_profile_len` from
/// `rune split --instrument`.
pub(super) fn is_instrumented() -> bool {
    if let Some(val) = CACHED.with(Cell::get) {
        return val;
    }
    let exports = wasm_bindgen::exports();
    let present = exports.is_object()
        && js_sys::Reflect::get(&exports, &JsValue::from_str(PROFILE_LEN_EXPORT))
            .ok()
            .is_some_and(|v| v.is_function());
    CACHED.with(|c| c.set(Some(present)));
    present
}

/// Returns a valid 16-char lowercase hex build ID for an in-module instrumented split load.
///
/// Reuses `expected` when the host page already set a valid build ID; otherwise formats the
/// module's 64-bit `__rune_profile_hash_{hi,lo}` export (falling back to all zeros).
pub(super) fn build_id(expected: Option<&str>) -> Box<str> {
    if let Some(id) = expected.filter(|id| is_valid_build_id(id)) {
        return Box::from(id);
    }
    let exports = wasm_bindgen::exports();
    if let (Some(hi), Some(lo)) = (
        call_u32_export(&exports, PROFILE_HASH_HI_EXPORT),
        call_u32_export(&exports, PROFILE_HASH_LO_EXPORT),
    ) {
        return format!("{hi:08x}{lo:08x}").into_boxed_str();
    }
    Box::from(FALLBACK_BUILD_ID)
}

fn call_u32_export(exports: &JsValue, name: &str) -> Option<u32> {
    let func = js_sys::Reflect::get(exports, &JsValue::from_str(name))
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    let val = func.call0(&JsValue::UNDEFINED).ok()?.as_f64()?;
    if (f64::from(i32::MIN)..=f64::from(u32::MAX)).contains(&val) {
        Some((val as i64) as u32)
    } else {
        None
    }
}
