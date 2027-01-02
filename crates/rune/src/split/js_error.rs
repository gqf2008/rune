//! JS value decoding and error classification for the browser `wasm32` split-chunk bridge.

use wasm_bindgen::JsValue;

use super::error::SplitError;
use super::loader::validate_chunk_build_id;
use super::web::read_main_build_id;

/// Extracts and validates the 16-char lowercase ASCII hex `buildId` returned by
/// `window.__runeSplitLoad` (`{ exports, buildId }` from `#7574`'s `web-chunk-loader.mjs`, or a
/// bare 16-char lowercase hex string).
///
/// Any missing, malformed, or mismatched `buildId` fails closed with [`SplitError::Stale`].
pub(super) fn extract_build_id(
    val: &JsValue,
    expected_build_id: Option<&str>,
) -> Result<Box<str>, SplitError> {
    if val.is_undefined() || val.is_null() {
        return validate_chunk_build_id(expected_build_id, None);
    }
    if let Some(s) = val.as_string() {
        return validate_chunk_build_id(expected_build_id, Some(&s));
    }
    if val.is_object() {
        let mut prop = js_sys::Reflect::get(val, &JsValue::from_str("buildId"))
            .map_err(|_| SplitError::Compile)?;
        if prop.is_undefined() || prop.is_null() {
            prop = js_sys::Reflect::get(val, &JsValue::from_str("build_id"))
                .map_err(|_| SplitError::Compile)?;
        }
        if prop.is_undefined() || prop.is_null() {
            return validate_chunk_build_id(expected_build_id, None);
        }
        let found = prop.as_string();
        return validate_chunk_build_id(expected_build_id, found.as_deref());
    }
    Err(SplitError::Compile)
}

fn classify_fetch_status(status: u16) -> SplitError {
    if matches!(status, 404 | 410) {
        SplitError::Stale {
            expected: read_main_build_id().unwrap_or_default(),
            found: format!("http-{status}").into_boxed_str(),
        }
    } else {
        SplitError::Fetch(status)
    }
}

pub(super) fn classify_js_error(err: &JsValue) -> SplitError {
    if err.is_object() {
        // Align with `#7574`'s `web-chunk-loader.mjs` (`{ code: "stale", expected, found }`)
        // as well as `{ kind: "fetch" | "compile" | "timeout" | "stale", ... }`.
        let tag = read_opt_str_prop(err, "code").or_else(|| read_opt_str_prop(err, "kind"));
        if let Some(tag) = tag {
            match tag.to_ascii_lowercase().as_str() {
                "fetch" => return classify_fetch_status(read_u16_prop(err, "status")),
                "compile" => return SplitError::Compile,
                "timeout" => return SplitError::Timeout,
                "stale" => {
                    return SplitError::Stale {
                        expected: read_str_prop(err, "expected"),
                        found: read_str_prop(err, "found"),
                    };
                }
                _ => {}
            }
        }
        if let Some(status) = try_read_u16_prop(err, "status") {
            return classify_fetch_status(status);
        }
        if let Some(name) = read_opt_str_prop(err, "name") {
            match name.as_str() {
                "CompileError" | "LinkError" | "RuntimeError" => return SplitError::Compile,
                "TimeoutError" | "AbortError" => return SplitError::Timeout,
                "StaleError" | "SplitStaleError" => {
                    return SplitError::Stale {
                        expected: read_str_prop(err, "expected"),
                        found: read_str_prop(err, "found"),
                    };
                }
                _ => {}
            }
        }
    }
    SplitError::Fetch(0)
}

fn try_read_u16_prop(obj: &JsValue, key: &str) -> Option<u16> {
    let num = js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_f64())?;
    if num.is_finite() && (0.0..=f64::from(u16::MAX)).contains(&num) {
        Some(num as u16)
    } else {
        None
    }
}

fn read_u16_prop(obj: &JsValue, key: &str) -> u16 {
    try_read_u16_prop(obj, key).unwrap_or(0)
}

pub(super) fn read_opt_str_prop(obj: &JsValue, key: &str) -> Option<String> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_string())
}

fn read_str_prop(obj: &JsValue, key: &str) -> Box<str> {
    read_opt_str_prop(obj, key)
        .unwrap_or_default()
        .into_boxed_str()
}
