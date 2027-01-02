//! Frame paint pass: `Scene` presented poses, clips, layers and text → GPU `Instance`s.
#[allow(unused_imports)]
use crate::runtime::paint::paint_ext::*;
use super::*;

#[doc(hidden)] pub mod cold;
#[doc(hidden)] pub mod drag_preview;
#[doc(hidden)] pub mod finish;
#[doc(hidden)] pub use finish::StickyFrameTable;
#[doc(hidden)] pub mod hit_geom;
#[doc(hidden)] pub mod layers;
#[doc(hidden)] pub mod motion_cold;
#[doc(hidden)] pub mod pose;
#[doc(hidden)] pub mod primitives;
#[doc(hidden)] pub mod scaled;
#[doc(hidden)] pub mod scroll_pose;
#[doc(hidden)] pub mod slow_paths;
#[cfg(all(
    any(feature = "headless", feature = "devtools", feature = "tooling", test, feature = "test-helpers"),
    not(all(target_arch = "wasm32", target_os = "unknown", not(debug_assertions), not(test), not(feature = "test-helpers"))),
))]
#[doc(hidden)] pub mod snapshot;
#[cfg(any(
    not(any(feature = "headless", feature = "devtools", feature = "tooling", test, feature = "test-helpers")),
    all(target_arch = "wasm32", target_os = "unknown", not(debug_assertions), not(test), not(feature = "test-helpers")),
))]
#[path = "build/snapshot"]
#[doc(hidden)] pub mod snapshot {
    #[path = "stub.rs"]
    #[doc(hidden)] pub mod stub;
    #[doc(hidden)] pub use rune_runtime::runtime::paint::build::snapshot::types;
    pub use types::{
        CaretKind, FrameSnapshot, PaintCluster, PaintCommand, PaintTextRun, RoundedBox,
        SnapshotFrame, UnsupportedPaint,
    };
    #[doc(hidden)] pub use stub::SnapshotRecorder;
    #[doc(hidden)] pub use stub::open_turned_or_snapshot;
    pub(crate) use stub::paint_or_snapshot_node_box_with;
}
#[cfg(any(feature = "retained-paint", test, feature = "test-helpers"))]
#[doc(hidden)] pub mod spatial_scope;
#[cfg(not(any(feature = "retained-paint", test, feature = "test-helpers")))]
#[path = "build/spatial_scope/stub.rs"]
#[doc(hidden)] pub mod spatial_scope;
mod step;
use step::BuildStepExt as _;
#[doc(hidden)] pub mod subtree;

impl PaintBuildCoreExt for RuntimeCore {
    fn build(&mut self) -> bool {
        let (_paint_time, _blend) = (crate::runtime::host_hooks::frame_profile_scope(crate::frame::profile::Phase::Paint), crate::theme::scope(self.paint.srgb_blend));
        self.motion.landed.flush_pending();
        let s = self.env.scale;
        if !self.paint.spatial.disabled && spatial::spatial_nodes_enabled() && self.paint.spatial.pure_scroll_stamp.is_some()
            && !self.paint.is_masked_snapshot_pass()
            && let Some(anim) = cold::try_spatial_pure_scroll_frame(self, s)
        { return anim; }
        let snap_scale = rune_motion::snap::SnapScale::new(s);
        let (snap_px, mut retry) = (|v: f32| snap_scale.grid(v) * s, false);
        loop {
        let finish::PaintFrameInit {
            video_clock, mut video_signature, n_nodes, sel_ranges, mark_ranges,
            now, vp, mut glyph_count, mut ambient, mut layers,
            paint_state_hash, flying, tree_order, default_ring, build_guard: _build_guard, mut active_cache,
        } = self.begin_paint_frame(s, retry);
        let sel_sorted = crate::runtime::selectable::SortedSelectionRanges::from_slice(&sel_ranges);
        debug_assert!(sel_sorted.is_some());
        let sel_lookup = sel_sorted.map_or(paint_content::SelRanges::Unsorted(&sel_ranges), paint_content::SelRanges::Sorted);
        // One past the subtree the last one copied from the last paint.
        let (has_loops, blur_allowed) = (!self.motion.loops_is_empty(), self.host.blur_allowed());
        let is_snapshot = self.paint.is_snapshot();
        let has_snapshot = is_snapshot && self.paint.fast.get().is_some_and(|fast| fast.snapshot.is_some());
        let is_cpu = self.host.renderer_kind.is_cpu();
        let cohort_ok = !is_snapshot && !is_cpu && blur_allowed;
        let mut has_static_scales = self.paint.static_scales.get().is_some_and(|scales| !scales.is_empty());
        let mut slide_outer = None::<(usize, [f32; 4], [f32; 4])>;
        let mut origin_stack = pose::PresentedOriginStack::new();
        let mut offscreen_fail = pose::OffscreenFail::NONE;
        let flying_set = if flying && !self.tree.is_empty() { super::cache_layer::FlyingSet::from_flying(&self.motion.flying) } else { super::cache_layer::FlyingSet::Empty };
        let order_len = if tree_order { self.paint.layer_paint_order.len() } else { 0 };
        let mut slots = (!tree_order).then(|| AllSlots::new(&self.tree));
        let mut paint_index = 0usize;
        while let Some(i) = if let Some(ref mut cur) = slots {
            cur.next(&self.tree)
        } else {
            (paint_index < order_len).then(|| self.paint.layer_paint_order[paint_index] as usize)
        } {
            let cur_paint_index = paint_index;
            paint_index += 1;
            if self.paint.paint_rank.is_some() { self.record_paint_rank_cold(n_nodes, i, cur_paint_index); }
            let node_id = self.tree.node(i).id;
            let node_parent = self.tree.node(i).parent();
            // A lifted flight paints outside every ancestor's layer, above the whole window.
            // `El::matched_in_place` keeps the flight in its destination's paint order and layers.
            let is_flight = flying_set.contains(node_id);
            let flight_in_place = is_flight && self.tree.node(i).vis.cold.rare_extra_get().is_some_and(|e| e.flight_in_place) && !self.motion.launches().launched(node_id);
            let lift = is_flight && !flight_in_place;
            let raised = (self.tree.node(i).vis_flags.raise() || (tree_order && self.paint.is_lifted_anchor(i))) && !lift;
            if lift || raised { cold::close_all_for_lifted_cold(self, &mut layers, &mut active_cache, &mut glyph_count); }
            self.keep_close(Some(node_parent), &mut layers, &mut active_cache, &mut glyph_count);
            self.close_layers_for_node(i, node_parent, &mut layers, &mut active_cache, &mut glyph_count);
            if (lift || raised) && (self.paint.spatial.has_open() || self.paint.spatial.is_active_entries()) {
                cold::close_spatial_scopes_lifted_cold(self, node_parent);
            } else if self.paint.spatial.has_open() { self.close_spatial_scopes_for_node(node_parent, false); }
            if self.paint.spatial.needs_retry { break; }
            if !tree_order && !self.commit.eager_scroll_cull.is_empty() && !lift && !raised
                && let Some(len) = self.try_skip_deferred_cull_run(i, node_parent, vp, tree_order)
            {
                if let Some(ref mut cur) = slots {
                    #[cfg(any(feature = "retained-paint", any(test, feature = "test-helpers")))]
                    let lens = self.paint.keep.get().map_or(&[][..], |k| k.subtree_len.as_slice());
                    #[cfg(not(any(feature = "retained-paint", any(test, feature = "test-helpers"))))]
                    let lens: &[u32] = &[];
                    cur.skip_after_current(&self.tree, i, len, lens);
                }
                paint_index = cur_paint_index + len.max(1);
                continue;
            }
            self.keep_open(i, glyph_count);
            let mut pinh = node_parent.map_or_else(|| self.root_inh(), |pr| self.paint.inh_scratch[pr]);
            if self.tree.node(i).hidden() {
                self.skip_hidden_paint_node(i, pinh);
                continue;
            }
            let n = self.tree.node(i);
            if n.material.is_some() { self.paint.has_materials = true; }
            if n.vis.cold.get().is_some_and(|c| c.has_surface()) { self.paint.fast.or_insert().had_any_surface = true; }
            let next = if let Some(ref cur) = slots {
                cur.peek(&self.tree)
            } else {
                self.paint.layer_paint_order.get(paint_index).map(|&idx| idx as usize)
            };
            let next_is_child = next.is_some_and(|j| self.tree.node(j).parent() == Some(i));
            let Some((mut p, implicit_pose)) = origin_stack.get_for_build(self.scene_ctx(), i, node_id, node_parent, next_is_child) else { continue };
            let raw_blur = p.blur; if !blur_allowed { p.blur = 0.0; }
            let snap_disabled = pinh.snap_off() || n.vis_flags.no_pixel_snap();
            let masked_exact = if has_snapshot || snap_disabled { cold::apply_masked_or_exact_pose_cold(self, i, node_id, (has_snapshot, snap_disabled), &mut p) } else { None };
            let presented_y = p.rect.y;
            let parent_cold = pinh.cold;
            let parent_clip_id = pinh.clip_id;
            if pinh.anchor_hidden() || super::super::commit::inline::is_elided_inline_child_tree(&self.tree, self.tree.geom(&self.commit.layout), i) {
                self.skip_hidden_paint_node(i, pinh);
                continue;
            }
            let sticky_reveal = n.sticky.as_ref().and_then(|s| s.reveal);
            let mut pinh_clips = self.paint.inh_clips_of(&pinh);
            let mut pcold_buf: Option<InhCold> = None;
            // A stuck header's title (its first child) fades as the next header comes up.
            if parent_cold != 0 && self.paint.inh_cold_of(&pinh).first_fade < 1.0 {
                self.apply_sticky_first_fade_cold(i, node_parent, &mut pinh, &mut pcold_buf);
            }
            // `El::stuck_reveal`: shown as far as its sticky parent has held.
            if let Some(span) = sticky_reveal
                && let Some(pr) = node_parent
            {
                self.apply_sticky_reveal_cold(pr, span, &mut pinh);
            }
            self.apply_row_pose(i, &mut pinh, &mut pcold_buf, s);
            if self.tree.node(i).above.is_some() && !self.apply_anchored_overlay_cold(i, node_id, parent_cold, &p, &mut pinh, &mut pcold_buf) { continue; }
            let mut p0_ok = !has_snapshot && !snap_disabled && raw_blur == 0.0;
            if self.paint.spatial.needs_promoted_scope_check() { p0_ok = false; cold::try_open_spatial_promoted_cold(self, (i, is_flight, raised, s), &mut p, &mut pinh, &mut pinh_clips, &mut pcold_buf, &layers); }
            let kids_fade = if self.tree.has_sticky { self.apply_sticky_inh(i, node_parent, &p, &mut pinh, &mut pinh_clips, &mut pcold_buf, &layers) } else { 1.0 };
            let node_vp = self.paint.spatial.active_cull_vp(vp);
            #[cfg(any(feature = "retained-paint", any(test, feature = "test-helpers")))]
            if tree_order { self.paint.keep.or_insert().cur_paint_index = cur_paint_index; }
            let p0_hint = p0_ok.then(|| (&p, origin_stack.top_origin_if(i)));
            if let Some(len) = self.keep_or_paint(i, p0_hint, &pinh, pinh_clips, pcold_buf.as_ref(), &mut glyph_count, tree_order)
                .or_else(|| (!self.paint.spatial.is_owner_of_top(i)).then(|| self.try_skip_offscreen_subtree(i, &p, raw_blur, &mut origin_stack, &pinh, pinh_clips, pcold_buf.as_ref(), parent_cold, parent_clip_id, node_vp, s, snap_scale, tree_order, &mut offscreen_fail)).flatten())
            {
                if let Some(ref mut cur) = slots {
                    #[cfg(any(feature = "retained-paint", any(test, feature = "test-helpers")))]
                    let lens = self.paint.keep.get().map_or(&[][..], |k| k.subtree_len.as_slice());
                    #[cfg(not(any(feature = "retained-paint", any(test, feature = "test-helpers"))))]
                    let lens: &[u32] = &[];
                    cur.skip_after_current(&self.tree, i, len, lens);
                }
                paint_index = cur_paint_index + len.max(1);
                continue;
            }
            if raised {
                self.reopen_raised_for_build_cold(node_parent, &mut pinh, &mut pinh_clips, &mut pcold_buf, &mut layers, s);
            }
            let flight_dest = if is_flight {
                self.resolve_flight_inh_cold(i, node_id, node_parent, flight_in_place, presented_y, s, &mut pinh, &mut pinh_clips, &mut pcold_buf)
            } else {
                None
            };
            let mut st = self.resolve_node_style_scale(
                i, next, s, &p, &mut pinh, pinh_clips.1, &mut pcold_buf,
                (has_loops, is_cpu, is_snapshot, is_flight), &mut has_static_scales,
            );
            let step::NodeStyleScale {
                pmod_turn, clip, has_loop, effective_opacity, size_frac, row_h, has_children,
                press_xy, own_has_3d, gpu_presence_k, own_sc, sc, screen_box, screen_cancel,
                press_off_by, vis_origin, anchor, anchor_to, filter_margin, ..
            } = st;
            let n = self.tree.node(i);
            let vc = n.vis.cold.get();
            let vr = vc.and_then(|c| c.rare.get());
            let vre = vr.and_then(|r| r.extra.get());

            let mut raw_edges = p.rect.edges();
            raw_edges[0] += pinh.dx;
            raw_edges[2] += pinh.dx;
            raw_edges[1] += pinh.dy;
            raw_edges[3] += pinh.dy;
            if row_h >= 0.0 {
                raw_edges[3] = raw_edges[1] + row_h;
            }
            if self.tree.has_sticky {
                pose::update_sticky_frame(&mut self.scroll.sticky_frame, i, n, self.tree.geom(&self.commit.layout).inset(n), raw_edges);
            }
            let base_edges = raw_edges;
            raw_edges = pose::apply_size_frac(raw_edges, vis_origin, size_frac);
            // `build()` runs after `Scene` presentation refreshes `Presented.phase` from
            // `presence_public(i)` (resting nodes report `Phase::Present` and `active_presence_blur == 0`).
            if cohort_ok && matches!(p.phase, rune_motion::Phase::Entering | rune_motion::Phase::Exiting { .. }) {
                cold::record_presence_blur_cold(&mut self.paint, &self.tree, &self.scene, i, (&pinh, pcold_buf.as_ref()), (raw_edges, clip, vp, s, p.blur));
            } else if cohort_ok {
                debug_assert!({ let b = self.scene.active_presence_blur(node_id); !(b > 0.0 && b.is_finite()) }, "Presented.phase must stay synchronized with active_presence_blur during paint");
            }
            // A product of 1 (0.5 inside 2.0) can still move the box.
            let mut rect_pt = if let Some(dest) = flight_dest {
                motion_cold::flight_frame_cold(&self.scene, n, &p, own_sc, row_h, dest, Some(self.pointer.flight_rests_mut()))
            } else if (sc - 1.0).abs() > 1e-5 || anchor != anchor_to {
                [
                    anchor_to[0] + (raw_edges[0] - anchor[0]) * sc,
                    anchor_to[1] + (raw_edges[1] - anchor[1]) * sc,
                    anchor_to[0] + (raw_edges[2] - anchor[0]) * sc,
                    anchor_to[1] + (raw_edges[3] - anchor[1]) * sc,
                ]
            } else {
                raw_edges
            };
            // Land a sub-quantum size residual before snapping both edges. Otherwise a
            // translating/scaling box can alternate between neighbouring widths at rest.
            if !snap_disabled {
                for (axis, target) in { let (nw, nh) = self.tree.geom(&self.commit.layout).size(n); [nw * size_frac[0].unwrap_or(1.0), nh * size_frac[1].unwrap_or(1.0)] }.into_iter().enumerate() {
                    let target = snap_scale.grid(target);
                    if ((rect_pt[axis + 2] - rect_pt[axis]) - target).abs() * s < 1.0 / 32.0 {
                        rect_pt[axis + 2] = rect_pt[axis] + target;
                    }
                }
            }
            // A matched flight scales its laid-out content uniformly to cover the moving rect,
            // centred: `k` and the centring offset in points. A launch flies at its own size.
            let cover = if is_flight && { let (nw, nh) = self.tree.geom(&self.commit.layout).size(n); nw > 0.0 && nh > 0.0 } {
                motion_cold::flight_cover_cold(self.motion.launches(), node_id, n, self.tree.geom(&self.commit.layout).size(n), rect_pt, sc)
            } else { None };
            let mut r_exact = if snap_disabled { rect_pt.map(|v| v * s) } else { rect_pt.map(snap_px) };
            let base_can_snap = !snap_disabled && p.transform.rotate == 0.0 && !own_has_3d && !n.vis.has_layer_affine() && press_xy.is_none();
            let (counter_slide_parent, can_snap) = if has_loops { cold::resolve_slide_snap_cold(&self.tree, &self.motion, self.reduced_motion, i, base_can_snap) } else { (None, base_can_snap) };
            let snap_vp = node_vp;
            let snaps = can_snap && (pinh.in_cache() || n.vis_flags.cache() || {
                let m = filter_margin + 2.0;
                r_exact[2].max(r_exact[0]) >= clip[0].max(snap_vp[0]) - m && r_exact[0] <= clip[2].min(snap_vp[2]) + m
                    && r_exact[3].max(r_exact[1]) >= clip[1].max(snap_vp[1]) - m && r_exact[1] <= clip[3].min(snap_vp[3]) + m
            });
            let unscaled = (sc - 1.0).abs() <= 1e-5 && anchor == anchor_to;
            let animating = p.flags & (rune_motion::flags::ANIMATED | rune_motion::flags::ANCESTOR_ANIMATED) != 0
                && implicit_pose.is_none_or(|ip| ip.anc_moving);
            let opens_snap_layer = !screen_cancel && ((own_sc - 1.0).abs() > 1e-5 || (n.above.is_some() && !unscaled));
            let steps = pinh.snap_steps() || vre.is_some_and(|e| e.motion_snaps);
            let in_offset_rigid = self.paint.spatial.active_rigid_sid().is_some_and(|sid| self.paint.spatial.rigid.is_offset_scope(sid));
            let rest = if snaps && animating && !steps && !in_offset_rigid {
                match implicit_pose {
                    Some(ip) => {
                        let in_scroll = pcold_buf.as_ref().unwrap_or_else(|| self.paint.inh_cold_of(&pinh)).in_scroll;
                        pose::implicit_animating_rest_cold(ip, self.scene.presented_snap(), in_scroll, s)
                    }
                    None => cold::resolve_animating_rest_cold(self, n.id, s, &pinh, pcold_buf.as_ref()),
                }
            } else {
                None
            };
            let press_gliding = snaps && !steps && press_off_by != [0.0; 2];
            let frac_rest_edges = if snaps && !steps { pose::frac_rest_edges(&self.scene, n, base_edges, raw_edges, size_frac) } else { None };
            let pos_gliding = snaps && (rest.is_some() || press_gliding || frac_rest_edges.is_some());
            let gliding = pos_gliding || (!screen_cancel && snaps && !unscaled);
            let mut self_origin_state = if n.above.is_some() || is_flight || self.paint.self_origin_delta.is_empty() {
                ([0.0; 2], [0.0; 2])
            } else {
                node_parent.map_or(([0.0; 2], [0.0; 2]), |p| self.paint.self_origin_delta[p])
            };
            let (pc_snap_offset, pc_snap_layer, pc_anchor_eq) = {
                let pc = pcold_buf.as_ref().unwrap_or_else(|| self.paint.inh_cold_of(&pinh));
                (pc.snap_offset, pc.snap_layer, pc.anchor == pc.anchor_to)
            };
            let mut off_d_rest = if !base_can_snap || is_flight || n.above.is_some() {
                [0.0; 2]
            } else {
                pc_snap_offset
            };
            let (mut off_d_now, mut off_travel) = if !base_can_snap || is_flight || n.above.is_some() {
                ([0.0; 2], [0.0; 2])
            } else if self.paint.offset_snap_now.is_empty() {
                (off_d_rest, [0.0; 2])
            } else {
                node_parent.and_then(|p| self.paint.offset_snap_now[p]).unwrap_or((off_d_rest, [0.0; 2]))
            };
            let (mut parent_off_shift, mut parent_off_travel) = ([off_d_now[0] - off_d_rest[0], off_d_now[1] - off_d_rest[1]], off_travel);
            let mut own_offset_snapped = false;
            let mut self_contained = false;
            if can_snap && !is_flight
                && vre.and_then(|e| e.paint_contain) == Some(crate::el::PaintContain::SelfOrigin)
                && cold::try_self_origin_contain_cold(self, i, (s, animating, steps, pc_snap_layer, pc_anchor_eq), (rest, raw_edges, press_off_by), &mut pinh, &mut pcold_buf, &mut self_origin_state)
            {
                (off_d_rest, off_d_now, off_travel, parent_off_shift, parent_off_travel) = ([0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]);
                (own_offset_snapped, self_contained) = (true, true);
            }
            let cur_pinh_scale = self.paint.inh_mod_of(&pinh).scale;
            let no_off_snap = vr.is_some_and(|r| r.no_offset_snap)
                && can_snap && !is_flight && unscaled && pc_snap_layer == 0 && (cur_pinh_scale - 1.0).abs() <= 1e-5 && pc_anchor_eq;
            let marquee_snap = n.looping.is_some() && paint_state::PaintState::marquee_snaps(&self.tree, &self.motion, self.reduced_motion, i);
            if in_offset_rigid && self.paint.spatial.is_owner_of_top(i) {
                own_offset_snapped = true;
            } else if !self_contained && !no_off_snap && can_snap && !is_flight
                && unscaled
                && pc_snap_layer == 0
                && (cur_pinh_scale - 1.0).abs() <= 1e-5
                && pc_anchor_eq
                && (n.looping.is_none() || marquee_snap)
                && let Some(off_now) = self.scene_get(n.id, prop::OFFSET)
            {
                motion_cold::apply_offset_snap_cold(&self.scene, n.id, n.above.is_some(), off_now, s, &mut off_d_rest, &mut off_d_now, &mut off_travel);
                own_offset_snapped = true;
            }
            if self_origin_state != ([0.0; 2], [0.0; 2]) && cover.is_none() {
                motion_cold::store_self_origin_delta_cold(&mut self.paint.self_origin_delta, n_nodes, i, self_origin_state);
            }
            if (off_d_now != off_d_rest || off_travel != [0.0; 2]) && cover.is_none() {
                motion_cold::store_offset_snap_now_cold(&mut self.paint.offset_snap_now, n_nodes, i, (off_d_now, off_travel));
            }
            let pcold_snap: &InhCold = pcold_buf.as_ref().unwrap_or_else(|| {
                pinh.cold.checked_sub(1).and_then(|k| self.paint.inh_cold.get(k as usize)).unwrap_or(&InhCold::DEFAULT)
            });
            let rigid = [pixel_snap::quantize_px(pinh.rigid[0] * s), scroll_pose::quantize_rigid_y(pinh.rigid[1], pcold_snap.scroll_rigid_err, pcold_snap.snap_phase, pcold_snap.snap_phase_err, s)];
            let eff_shift = pixel_snap::rigid_shift_px(rigid, pcold_snap.rigid_corr, pcold_snap.rigid_gliding);
            let exact_snap = !snap_disabled && (off_d_rest != [0.0; 2] || pcold_snap.in_scroll);
            let sz = { let (nw, nh) = self.tree.geom(&self.commit.layout).size(n); [nw * size_frac[0].unwrap_or(1.0), nh * size_frac[1].unwrap_or(1.0)] };
            let exact_hint = match (masked_exact, implicit_pose) {
                (Some(r), _) => Some((r, f64::from(r.y), None)),
                (None, Some(ip)) => Some((MRect::new(ip.origin[0] as f32, ip.origin[1] as f32, ip.size[0], ip.size[1]), ip.origin[1], Some(0.5))),
                (None, None) => None,
            };
            let sp = scroll_pose::resolve_scroll_pose_y_hint(
                self.scene_ctx(), n.id, exact_hint, r_exact, raw_edges.map(snap_px), [pinh.dx, pinh.dy], row_h,
                vis_origin, size_frac, sz, off_d_rest, &pinh, cur_pinh_scale, pcold_snap, rigid[1],
                self.paint.pixel_snap.or_init().layer_rigid_y(pcold_snap.snap_layer), if screen_box { sc } else { own_sc }, sc, unscaled, snap_disabled, is_flight, s,
            );
            let mut r_paint_exact = sp.r_paint_exact;
            let (self_origin_px, self_delta_px) = (self_origin_state.0.map(|v| v * s), self_origin_state.1.map(|v| v * s));
            let snap_layer = if can_snap && opens_snap_layer { cold::open_snap_layer_cold(&mut self.paint.pixel_snap, n.id, (r_paint_exact, sp.unscaled_px, sc), rigid, eff_shift, pcold_snap.snap_shift_int, pinh.in_cache() || n.vis_flags.cache() || pixel_snap::layer::enclosing_scroll_moving(&self.tree, &self.scroll.scrolls, i)) } else { pcold_snap.snap_layer };
            let cap_thin = !n.in_flow();
            let (mut r, snap_rest) = if !snaps {
                (r_paint_exact, None)
            } else if rest.is_none() && !press_gliding && frac_rest_edges.is_none() && unscaled {
                // Resting invisible nodes outside cache capture never paint; keep `at_rest_shifted`
                // when the node can supply `next_snap_parent` (`finish.rs:315-331`) or when
                // downstream clip, scroll, IME, turn, loop, or growth-card logic reads `r`.
                if effective_opacity <= 0.001
                    && !pinh.in_cache()
                    && !n.vis_flags.cache()
                    && !is_snapshot
                    && !is_flight
                    && !has_loop
                    && n.looping.is_none()
                    && pmod_turn == 0
                    && gpu_presence_k.is_none()
                    && p.mask.is_none()
                    && !n.collapsing()
                    && !n.ime_cursor()
                    && n.input.is_none()
                    && n.scroll.is_none()
                    && !n.scroll_axes.x()
                    && vc.is_none_or(|c| c.clip.is_none() && c.clip_radius.is_none())
                    && vre.is_none_or(|e| e.clip_corners.is_none() && e.growth_card.is_none())
                    && self.paint.row_mask_at(i) < 0.0
                    && !(pixel_snap::frames(&n.vis)
                        && tree_has_any_child(&self.tree, &self.scene, i, None))
                {
                    (r_paint_exact, None)
                } else {
                    self.paint.pixel_snap.or_insert().at_rest_shifted(n.id, r_paint_exact, rigid, eff_shift, pcold_snap.snap_parent.filter(|_| !marquee_snap), cap_thin)
                }
            } else {
                let sctx = scene_access::SceneReadCtx::new(&self.tree, &self.commit.layout, &self.scene);
                motion_cold::snap_moving_node(
                    self.paint.pixel_snap.or_insert(), sctx, n, &p,
                    motion_cold::MovingSnapArgs {
                        row_h, exact_snap, unscaled, is_flight, flight_dest_none: flight_dest.is_none(),
                        has_children, rest, size_frac, off_d_rest, off_d_now, off_travel,
                        parent_off_shift, parent_off_travel, pinh: &pinh, pcold: pcold_snap, s, rigid, eff_shift,
                        r_paint_exact: &mut r_paint_exact, sp_unscaled_px: sp.unscaled_px, raw_edges, press_off_by,
                        frac_rest_edges, self_origin_px, self_delta_px, cap_thin, snap_layer, sc, marquee_snap,
                    },
                )
            };
            let pc_growth_bottom = pcold_snap.growth_bottom;
            if row_h >= 0.0 && snaps && unscaled && !snap_disabled && snap_layer == 0 && !is_flight && n.above.is_none()
                && size_frac[1].is_none() && !press_gliding && frac_rest_edges.is_none()
                && let Some(b) = self.growth_row_snapped_bottom_for(
                    i, masked_exact, rest, presented_y, r_paint_exact[3],
                    row_h, off_d_rest[1], &pinh, pcold_snap, rigid[1], s,
                )
            {
                r[3] = b;
            }
            let (hairline_alpha, covers_growth_edge, unclamped_r3) = if vc.is_some() {
                motion_cold::apply_hairline_and_growth_card_cold(n, r_paint_exact, pc_growth_bottom, sc, s, &mut r, &mut r_exact)
            } else {
                (1.0, false, r[3])
            };
            // Keep the rim opaque even when only the growth feather reaches it.
            // A closer viewport fade and the ancestor clip still belong to the caller.
            if covers_growth_edge && let Some(gb) = pc_growth_bottom
                && (st.fade_origin[3] - gb).abs() < 0.5
            {
                st.fade[3] = 0.0;
                st.fade_origin[3] = NO_CLIP[3];
            }
            self.emit_and_finish_node(step::EmitNodeCtx {
                i, node_id, n_nodes, next, s, now, p: &p, pinh: &pinh, pinh_clips, pcold_buf,
                parent_cold, parent_clip_id, st, r, r_exact, r_paint_exact, raw_edges, rect_pt,
                node_vp, pivot_y_px: sp.pivot_y_px,
                exact_anchor: sp.has_exact_anchor.then_some([sp.exact_anchor_y, sp.exact_anchor_to_y]),
                pc_growth_bottom, hairline_alpha, unclamped_r3, kids_fade, flight_dest, cover,
                counter_slide_parent, snap_rest, off_d_rest, snap_layer, has_loops, is_snapshot,
                is_flight, raised, snaps, can_snap, snap_disabled, opens_snap_layer, steps,
                unscaled, gliding, pos_gliding, own_offset_snapped, no_off_snap, marquee_snap,
                default_ring, paint_state_hash, video_clock, sel_ranges: &sel_ranges,
                mark_ranges: &mark_ranges, sel_lookup, slide_outer: &mut slide_outer,
                ambient: &mut ambient, layers: &mut layers, active_cache: &mut active_cache,
                video_signature: &mut video_signature, glyph_count: &mut glyph_count,
            });
            if self.paint.spatial.needs_retry { break; }
        }
        if !layers.is_empty() && self.paint.spatial.has_open() && !self.paint.spatial.needs_retry {
            cold::close_all_for_lifted_cold(self, &mut layers, &mut active_cache, &mut glyph_count);
        }
        if self.paint.spatial.needs_retry && cold::should_retry_paint_frame_cold(self, &mut layers, &mut active_cache) { retry = true; continue; }
        break self.finish_paint_frame(layers, active_cache, glyph_count, video_signature, ambient);
        }
    }
}

#[allow(dead_code, clippy::too_many_arguments, clippy::type_complexity)]
#[doc(hidden)] pub trait PaintBuildCoreExt {
    fn build(&mut self) -> bool;
}

/// Maps a logical-point `[x, y, w, h]` IME area through `node_turn` (device-pixel edges) at `s`.
#[doc(hidden)] pub fn transform_ime_area(area: [f32; 4], node_turn: Option<Turn>, s: f32) -> [f32; 4] {
    if !(s.is_finite() && s > 0.0) { return [0.0; 4]; }
    match node_turn {
        Some(t) => transform_ime_px([area[0] * s, area[1] * s, (area[0] + area[2].max(0.0)) * s, (area[1] + area[3].max(0.0)) * s], Some(t), s),
        None if area.iter().all(|v| v.is_finite()) => area,
        None => [0.0; 4],
    }
}

/// Maps device-pixel edges `r` through `node_turn` into a finite logical-point `[x, y, w, h]` IME area.
#[doc(hidden)] pub fn transform_ime_px(r: [f32; 4], node_turn: Option<Turn>, s: f32) -> [f32; 4] {
    if !(s.is_finite() && s > 0.0) { return [0.0; 4]; }
    let r_px = [r[0], r[1], r[2].max(r[0]), r[3].max(r[1])];
    let b = node_turn.map_or(r_px, |t| t.bbox(r_px));
    let out = app_ime::area([b[0], b[1], b[2].max(b[0]), b[3].max(b[1])], s);
    if out.iter().all(|v| v.is_finite()) { out } else { [0.0; 4] }
}
