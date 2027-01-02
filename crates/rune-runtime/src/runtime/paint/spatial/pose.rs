//! Temporary flattened [`SpatialNode`] pose override for hit-testing queued pointer input against
//! a frame presented off-thread while the app thread was blocked.

#![forbid(unsafe_code)]

use rune_motion::NodeId;
use rune_paint::{MAX_SPATIAL_NODES, SPATIAL_FLAG_EXEMPT_FADE, SpatialNode};

use super::{SPATIAL_COMPILED, SpatialKind, SpatialTree, translate_clip};
use crate::runtime::RuntimeCore;

/// Identity of the committed `SpatialTree` frame that a temporary hit-test pose was captured from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct SpatialPoseStamp {
    pub build_gen: u64,
    pub hit_geom_gen: u64,
    pub content_hash: u64,
    pub nodes_len: usize,
    pub scale_bits: u32,
}

/// Stable per-row identity used to match a retired stall-frame spatial pose onto a newer
/// main-thread `SpatialTree` after a slow handler or `view()` finishes drawing before queued
/// pointer events from the stall are dispatched.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct SpatialPoseRowKey {
    pub node_id: NodeId,
    pub parent_node_id: NodeId,
    pub kind: SpatialKind,
    pub offset_owned: bool,
    /// Baseline layout origin (points) for `RigidTranslate` scopes; `[0.0; 2]` otherwise.
    pub base_pos_pt: [f32; 2],
    /// Baseline layout size (points) for `RigidTranslate` scopes; `[0.0; 2]` otherwise.
    pub base_size_pt: [f32; 2],
}

impl SpatialPoseRowKey {
    #[doc(hidden)]
    pub const IDENTITY: Self = Self {
        node_id: NodeId(0),
        parent_node_id: NodeId(0),
        kind: SpatialKind::Scroll,
        offset_owned: false,
        base_pos_pt: [0.0; 2],
        base_size_pt: [0.0; 2],
    };

    #[inline]
    fn matches_at_scale(self, other: Self, scale: f32) -> bool {
        if self.node_id == NodeId(0)
            || self.node_id != other.node_id
            || self.parent_node_id != other.parent_node_id
            || self.kind != other.kind
            || self.offset_owned != other.offset_owned
        {
            return false;
        }
        if self.kind != SpatialKind::RigidTranslate {
            return true;
        }
        // Tolerate sub-pixel `f32` rounding from `rect - own_offset` when a scope re-opens after
        // a rebuild, while rejecting genuine layout moves or resizes (and `NaN` sentinels).
        const BASE_TOL_PX: f32 = 0.5;
        let close = |a: f32, b: f32| {
            a.is_finite() && b.is_finite() && ((a - b) * scale).abs() <= BASE_TOL_PX
        };
        close(self.base_pos_pt[0], other.base_pos_pt[0])
            && close(self.base_pos_pt[1], other.base_pos_pt[1])
            && close(self.base_size_pt[0], other.base_size_pt[0])
            && close(self.base_size_pt[1], other.base_size_pt[1])
    }
}

#[inline]
fn row_key_of(sp: &SpatialTree, sid: usize) -> SpatialPoseRowKey {
    if sid == 0 {
        return SpatialPoseRowKey::IDENTITY;
    }
    let e = &sp.entries[sid];
    let p_idx = usize::from(e.parent).min(sid - 1);
    let parent_node_id = if p_idx == 0 {
        NodeId(0)
    } else {
        sp.entries[p_idx].node_id
    };
    let (offset_owned, base_pos_pt, base_size_pt) = if e.kind == SpatialKind::RigidTranslate {
        match sp.rigid.scopes.iter().find(|r| r.sid == sid as u16) {
            Some(rs) => (rs.offset_owned, rs.base_pos_pt, rs.base_layout_sz_pt),
            None => (false, [f32::NAN; 2], [f32::NAN; 2]),
        }
    } else {
        (false, [0.0; 2], [0.0; 2])
    };
    SpatialPoseRowKey {
        node_id: e.node_id,
        parent_node_id,
        kind: e.kind,
        offset_owned,
        base_pos_pt,
        base_size_pt,
    }
}

#[inline]
fn mask_contains(mask: [u64; 4], sid: usize) -> bool {
    sid < MAX_SPATIAL_NODES && ((mask[sid / 64] >> (sid % 64)) & 1) != 0
}

#[inline]
fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

#[inline]
fn with_current_fade_meta(cur: SpatialNode, offset: [f32; 2], clip: [f32; 4], opacity: f32) -> SpatialNode {
    // Keep the current tree's `fade` and `fade_parent` slot index so shifted `sid` numbering
    // across a rebuild never leaves a dangling parent slot in `meta`.
    let mut next = SpatialNode {
        offset,
        opacity,
        meta: cur.meta & (SPATIAL_FLAG_EXEMPT_FADE | 0xFF00),
        clip,
        fade: cur.fade,
    };
    next.meta = next.effective_meta();
    next
}

/// Committed `SpatialTree` node and logical-offset slices saved while a temporary pose is active.
#[doc(hidden)]
pub struct SavedSpatialPose {
    nodes: Vec<SpatialNode>,
    offsets_pt: Vec<[f32; 2]>,
    stamp: SpatialPoseStamp,
}

impl RuntimeCore {
    /// Returns the [`SpatialPoseStamp`] of the currently painted spatial tree when active.
    #[inline]
    #[doc(hidden)]
    pub fn spatial_pose_stamp(&self) -> Option<SpatialPoseStamp> {
        let sp = &self.paint.spatial;
        if !SPATIAL_COMPILED || !sp.is_active() {
            return None;
        }
        let scale = self.env.scale;
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        Some(SpatialPoseStamp {
            build_gen: self.tree.build_gen,
            hit_geom_gen: self.tree.hit_geom_gen,
            content_hash: sp.content_hash(),
            nodes_len: sp.nodes.len(),
            scale_bits: scale.to_bits(),
        })
    }

    /// Captures stable per-row keys for the currently painted `SpatialTree` so a retired stall
    /// pose can be matched onto a later main-thread frame.
    #[doc(hidden)]
    pub fn spatial_pose_row_keys(&self) -> Vec<SpatialPoseRowKey> {
        let sp = &self.paint.spatial;
        if !SPATIAL_COMPILED || !sp.is_active() || sp.entries.len() < sp.nodes.len() {
            return Vec::new();
        }
        let len = sp.nodes.len().min(MAX_SPATIAL_NODES);
        (0..len).map(|sid| row_key_of(sp, sid)).collect()
    }

    /// Temporarily replaces flattened `SpatialTree` nodes (and shifted logical `offsets_pt`) with
    /// `nodes` so pointer hit-testing and `to_local` read the pose that was actually on screen.
    ///
    /// Returns `None` without allocating when `self` no longer matches `expected`, when lengths
    /// disagree, or when `nodes` is byte-identical to the committed pose. Callers must pass any
    /// returned [`SavedSpatialPose`] back to [`Self::restore_temp_spatial_pose`] before painting
    /// or stepping the runtime.
    #[doc(hidden)]
    pub fn apply_temp_spatial_pose(
        &mut self,
        expected: SpatialPoseStamp,
        nodes: &[SpatialNode],
    ) -> Option<SavedSpatialPose> {
        if !SPATIAL_COMPILED || self.spatial_pose_stamp() != Some(expected) {
            return None;
        }
        let scale = self.env.scale;
        let sp = &mut self.paint.spatial;
        if nodes.len() != expected.nodes_len || sp.offsets_pt.len() != nodes.len() {
            return None;
        }
        if bytemuck::cast_slice::<SpatialNode, u8>(&sp.nodes)
            == bytemuck::cast_slice::<SpatialNode, u8>(nodes)
        {
            return None;
        }
        let saved = SavedSpatialPose {
            nodes: sp.nodes.clone(),
            offsets_pt: sp.offsets_pt.clone(),
            stamp: expected,
        };
        for (sid, &next) in nodes.iter().enumerate().skip(1) {
            let prev_off = sp.nodes[sid].offset;
            sp.nodes[sid] = next;
            // Preserve exact unsnapped `offsets_pt` on stationary rows (such as unrelated
            // scrollports) while keeping shifted rows aligned with their presented device offset.
            if prev_off.map(f32::to_bits) != next.offset.map(f32::to_bits) {
                sp.offsets_pt[sid] = [next.offset[0] / scale + 0.0, next.offset[1] / scale + 0.0];
            }
        }
        self.pointer.clear_hover_cache();
        Some(saved)
    }

    /// Temporarily applies the moved rows of an earlier frame's flattened `SpatialTree` pose onto
    /// the current frame by matching [`SpatialPoseRowKey`]s (same `NodeId`, parent, kind, and
    /// `RigidTranslate` layout baseline) at the same display scale.
    ///
    /// Only rows marked in `moved_mask` (moving scopes and their descendants in the captured
    /// snapshot) are matched; unmatched descendants under a shifted parent inherit the parent's
    /// translation delta, and unrelated scopes stay untouched. Returns `None` without allocating
    /// when scale differs, nothing matches, or the resulting pose is unchanged.
    #[doc(hidden)]
    pub fn apply_temp_spatial_pose_by_key(
        &mut self,
        expected_scale_bits: u32,
        keys: &[SpatialPoseRowKey],
        moved_mask: [u64; 4],
        nodes: &[SpatialNode],
    ) -> Option<SavedSpatialPose> {
        if !SPATIAL_COMPILED
            || moved_mask == [0; 4]
            || keys.len() <= 1
            || keys.len() != nodes.len()
        {
            return None;
        }
        let cur_stamp = self.spatial_pose_stamp()?;
        if cur_stamp.scale_bits != expected_scale_bits || cur_stamp.nodes_len > MAX_SPATIAL_NODES {
            return None;
        }
        let scale = self.env.scale;
        let cur_len = cur_stamp.nodes_len;
        let sp = &self.paint.spatial;
        if sp.entries.len() < cur_len || sp.offsets_pt.len() != cur_len {
            return None;
        }

        let mut next_nodes = [SpatialNode::IDENTITY; MAX_SPATIAL_NODES];
        let mut shift = [[0.0f32; 2]; MAX_SPATIAL_NODES];
        let mut any_changed = false;

        for cur_sid in 1..cur_len {
            let cur = sp.nodes[cur_sid];
            let p_idx = usize::from(sp.entries[cur_sid].parent).min(cur_sid - 1);
            let cur_key = row_key_of(sp, cur_sid);
            let matchable = matches!(cur_key.kind, SpatialKind::RigidTranslate | SpatialKind::Scroll);
            let matched_old = matchable.then(|| {
                (1..keys.len()).find(|&old_sid| {
                    mask_contains(moved_mask, old_sid)
                        && keys[old_sid].matches_at_scale(cur_key, scale)
                })
            }).flatten();

            let next = if let Some(old_sid) = matched_old {
                let old = nodes[old_sid];
                let d = [old.offset[0] - cur.offset[0], old.offset[1] - cur.offset[1]];
                if d[0].is_finite() && d[1].is_finite() {
                    shift[cur_sid] = d;
                    with_current_fade_meta(cur, old.offset, old.clip, old.opacity)
                } else {
                    cur
                }
            } else if shift[p_idx] != [0.0, 0.0] {
                let d = shift[p_idx];
                shift[cur_sid] = d;
                let offset = [cur.offset[0] + d[0] + 0.0, cur.offset[1] + d[1] + 0.0];
                let clip = intersect_rect(next_nodes[p_idx].clip, translate_clip(cur.clip, d));
                with_current_fade_meta(cur, offset, clip, cur.opacity)
            } else {
                cur
            };

            if bytemuck::bytes_of(&next) != bytemuck::bytes_of(&cur) {
                any_changed = true;
            }
            next_nodes[cur_sid] = next;
        }

        if !any_changed {
            return None;
        }
        self.apply_temp_spatial_pose(cur_stamp, &next_nodes[..cur_len])
    }

    /// Restores the committed `SpatialTree` pose saved by [`Self::apply_temp_spatial_pose`] or
    /// [`Self::apply_temp_spatial_pose_by_key`].
    ///
    /// Leaves the tree untouched if a newer paint replaced it in the meantime.
    #[doc(hidden)]
    pub fn restore_temp_spatial_pose(&mut self, saved: SavedSpatialPose) {
        if !SPATIAL_COMPILED || self.spatial_pose_stamp() != Some(saved.stamp) {
            return;
        }
        let sp = &mut self.paint.spatial;
        if sp.nodes.len() != saved.nodes.len() || sp.offsets_pt.len() != saved.offsets_pt.len() {
            return;
        }
        sp.nodes.copy_from_slice(&saved.nodes);
        sp.offsets_pt.copy_from_slice(&saved.offsets_pt);
        self.pointer.clear_hover_cache();
    }
}
