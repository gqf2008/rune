//! Pure camera profile selection and position mapping (host unit-testable, no FFI).

use crate::camera::CameraPosition;

/// Picks the preview profile whose size best matches the requested dimensions.
///
/// Falls back to a sensible `1280x720` target when both dimensions are omitted. Ties break by
/// smaller area (less bandwidth).
pub(crate) fn choose_profile_index(
    candidates: &[(u32, u32)],
    want_w: Option<u32>,
    want_h: Option<u32>,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let target_w = want_w.or(want_h.map(|h| h * 16 / 9)).unwrap_or(1280) as i64;
    let target_h = want_h.or(want_w.map(|w| w * 9 / 16)).unwrap_or(720) as i64;
    candidates
        .iter()
        .enumerate()
        .min_by_key(|(_, (w, h))| {
            let dw = (*w as i64 - target_w).abs();
            let dh = (*h as i64 - target_h).abs();
            // Penalize aspect distortion, then absolute dimension mismatch, then pixel count.
            let area = (*w as i64) * (*h as i64);
            (dw + dh, area)
        })
        .map(|(idx, _)| idx)
}

/// Maps CameraKit `Camera_Position` to the cross-platform position enum.
pub(crate) fn position_from_raw(raw: i32) -> CameraPosition {
    match raw {
        1 => CameraPosition::Back,
        2 => CameraPosition::Front,
        _ => CameraPosition::Unknown,
    }
}

/// Picks the default camera row: first rear camera, else first front, else first entry.
pub(crate) fn default_device_index(positions: &[i32]) -> Option<usize> {
    positions
        .iter()
        .position(|&p| p == 1)
        .or_else(|| positions.iter().position(|&p| p == 2))
        .or(if positions.is_empty() { None } else { Some(0) })
}
