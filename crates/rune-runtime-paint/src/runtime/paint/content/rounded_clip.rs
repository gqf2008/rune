//! Rounded-clip corner pruning for instances: conservative drawn bounds, clearing ancestor corner
//! radii the instance cannot touch, and promoting flush corner radii onto plain rects.

#[allow(unused_imports)]
use crate::runtime::paint::paint_ext::*;
use super::clip::{clamp_signed_radii, corner_deltas, corner_fits_cut, corner_point_clear};
use super::*;

/// Returns the conservative device-pixel bounding box `[x0, y0, x1, y1]` covering every pixel
/// `inst` can rasterize (before intersecting with `inst.clip`), or `None` for kinds/modes whose
/// bounds cannot be tightly proven.
#[inline(always)]
pub(super) fn instance_draw_edges(inst: &Instance) -> Option<[f32; 4]> {
    let [x, y, w, h] = inst.rect;
    if !(w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) {
        return None;
    }
    let kind = inst.kind()?;
    let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = match kind {
        crate::render::Kind::Rect => {
            if !inst.params[2].is_finite() { return None; }
            let pad = inst.params[2].max(0.0) * 2.0 + 1.0;
            if !pad.is_finite() { return None; }
            (x - pad, y - pad, x + w + pad, y + h + pad)
        }
        crate::render::Kind::Shadow => {
            if !inst.params[2].is_finite() { return None; }
            let grow = inst.params[2].max(0.0) * 3.0 + 1.0;
            if !grow.is_finite() { return None; }
            (x - grow, y - grow, x + w + grow, y + h + grow)
        }
        crate::render::Kind::Glyph | crate::render::Kind::Image => {
            if inst.params[0] != 0.0 { return None; }
            (x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0)
        }
        crate::render::Kind::Gradient
        | crate::render::Kind::Radial
        | crate::render::Kind::Dashed
        | crate::render::Kind::Inset => {
            if !inst.params[2].is_finite() { return None; }
            let pad = inst.params[2].max(0.0) * 2.0 + 1.0;
            if !pad.is_finite() { return None; }
            (x - pad, y - pad, x + w + pad, y + h + pad)
        }
        _ => return None,
    };
    if matches!(kind, crate::render::Kind::Rect | crate::render::Kind::Shadow) && inst.uv[2] < 0.0 {
        if !inst.uv.iter().all(|v| v.is_finite()) { return None; }
        // Clamp to banded `uv` window (`[x0, y0, -x1, y1]` relative to `rect.xy`) with 0.5 px slack.
        lo_x = lo_x.max(x + inst.uv[0] - 0.5);
        lo_y = lo_y.max(y + inst.uv[1] - 0.5);
        hi_x = hi_x.min(x - inst.uv[2] + 0.5);
        hi_y = hi_y.min(y + inst.uv[3] + 0.5);
    }
    if !(lo_x.is_finite() && lo_y.is_finite() && hi_x.is_finite() && hi_y.is_finite()) {
        return None;
    }
    Some([lo_x, lo_y, hi_x, hi_y])
}

/// Clears individual corners of `clip_radii` whose curved cutout inside `clip_edges` cannot touch
/// any pixel in `draw_edges ∩ clip_edges` (including a `0.5` px AA band via `corner_point_clear`).
/// Returns `None` when no corner radius remains active.
#[doc(hidden)] pub fn clear_untouched_clip_corners(
    draw_edges: [f32; 4],
    clip_edges: [f32; 4],
    clip_radii: [f32; 4],
) -> Option<[f32; 4]> {
    if !(clip_edges[2] > clip_edges[0]
        && clip_edges[3] > clip_edges[1]
        && draw_edges.iter().all(|v| v.is_finite())
        && clip_edges.iter().all(|v| v.is_finite()))
    {
        return Some(clip_radii);
    }
    let cr = clamp_signed_radii(clip_edges, clip_radii);
    if cr == [0.0; 4] {
        return None;
    }
    let cut = intersect(draw_edges, clip_edges);
    if !(cut[2] > cut[0] && cut[3] > cut[1]) {
        return None;
    }
    let mut next = cr;
    let mut changed = false;
    for (k, slot) in next.iter_mut().enumerate() {
        let rk = cr[k];
        if rk == 0.0 {
            continue;
        }
        let (dx, dy) = corner_deltas(cut, clip_edges, k);
        if corner_point_clear(dx, dy, rk) {
            *slot = 0.0;
            changed = true;
        }
    }
    if !changed {
        return Some(clip_radii);
    }
    if next == [0.0; 4] {
        return None;
    }
    let orig_q = crate::render::unpack_clip_radii(crate::render::pack_clip_radii(clip_edges, clip_radii));
    let next_q = crate::render::unpack_clip_radii(crate::render::pack_clip_radii(clip_edges, next));
    if (0..4).all(|k| next[k] == 0.0 || next_q[k] == orig_q[k]) {
        Some(next)
    } else {
        Some(clip_radii)
    }
}

/// True when `box_edges` (expanded by `0.5` px AA slack) intersected with `clip_edges` misses
/// every rounded corner cutout of `(clip_edges, clip_radii)`.
#[inline]
#[doc(hidden)] pub fn box_clear_of_rounded_clip(
    box_edges: [f32; 4],
    clip_edges: [f32; 4],
    clip_radii: [f32; 4],
) -> bool {
    let expanded = [
        box_edges[0] - 0.5,
        box_edges[1] - 0.5,
        box_edges[2] + 0.5,
        box_edges[3] + 0.5,
    ];
    clear_untouched_clip_corners(expanded, clip_edges, clip_radii).is_none()
}

/// When `inst` is a plain, borderless, unfeathered `Kind::Rect` whose edges sit flush on every
/// remaining active corner of `clip_radii` (with exact `pack_clip_radii` round-trip and no
/// clamping or sign mixing), promotes those corner radii into `inst.radii` so `inst.fade[3]` stays
/// `0` and the rect qualifies for `rect_fast.wgsl` and occlusion culling.
#[inline]
pub(super) fn promote_flush_clip_radii(inst: &mut Instance, clip_radii: [f32; 4]) -> bool {
    if inst.kind() != Some(crate::render::Kind::Rect)
        || inst.params[0] != 0.0
        || inst.params[2] != 0.0
        || inst.uv != [0.0; 4]
    {
        return false;
    }
    let [x, y, w, h] = inst.rect;
    if !(w > 0.0
        && h > 0.0
        && inst.rect.iter().all(|v| v.is_finite())
        && inst.clip.iter().all(|v| v.is_finite())
        && inst.clip[2] > inst.clip[0]
        && inst.clip[3] > inst.clip[1])
    {
        return false;
    }
    let cr = clamp_signed_radii(inst.clip, clip_radii);
    if cr == [0.0; 4] {
        return true;
    }
    let orig_q = crate::render::unpack_clip_radii(crate::render::pack_clip_radii(inst.clip, clip_radii));
    let shape_edges = [x, y, x + w, y + h];
    let cut = intersect(shape_edges, inst.clip);
    if !(cut[2] > cut[0] && cut[3] > cut[1]) {
        return false;
    }
    let half_s = (w * 0.5).min(h * 0.5);
    let cut_half_w = (cut[2] - cut[0]) * 0.5;
    let cut_half_h = (cut[3] - cut[1]) * 0.5;
    let same_x = shape_edges[0] == inst.clip[0] && shape_edges[2] == inst.clip[2];
    let same_y = shape_edges[1] == inst.clip[1] && shape_edges[3] == inst.clip[3];
    let mut has_pos = inst.radii.iter().any(|&v| v > 0.0);
    let mut has_neg = inst.radii.iter().any(|&v| v < 0.0);
    let mut next = inst.radii;
    for (k, &rk) in cr.iter().enumerate() {
        if rk == 0.0 {
            continue;
        }
        if inst.radii[k] != 0.0
            || rk.abs() > half_s
            || rk != orig_q[k]
            || (rk > 0.0 && has_neg)
            || (rk < 0.0 && has_pos)
        {
            return false;
        }
        let (dx, dy) = corner_deltas(shape_edges, inst.clip, k);
        // For continuous corners (`corner_extent(rk) > |rk|`), keep the curve from crossing past
        // `clip`'s midpoint into an adjacent corner when the rect extends beyond `clip` on that axis.
        let e = crate::render::corner_extent(rk);
        let fits_shape = (e + 1e-4 <= cut_half_w || same_x) && (e + 1e-4 <= cut_half_h || same_y);
        if dx.abs() > 1e-4 || dy.abs() > 1e-4 || !corner_fits_cut(cut, inst.clip, rk) || !fits_shape {
            return false;
        }
        if rk > 0.0 { has_pos = true; } else { has_neg = true; }
        next[k] = rk;
    }
    inst.radii = next;
    true
}
