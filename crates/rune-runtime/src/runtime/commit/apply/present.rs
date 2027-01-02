//! Outlined subsequent-commit and optional-feature arms of `RuntimeCore::apply` (existing-scene
//! slot cleanup, virtual-list commits, unparking, implicit-static retention, and `was_present`
//! frame/visual retargeting). None of these execute on a plain app's first frame, so keeping them
//! behind `#[inline(never)]` lets profile-guided wasm splits move them into cold chunks.

use super::*;

pub(super) struct ImplicitStayCtx<'a> {
    pub taffy: &'a LayoutEngine,
    pub old_scratch: &'a types::OldTreeScratch,
    pub undo: &'a types::CommitUndo,
    pub i: usize,
    pub id: NodeId,
    pub parent_id: Option<NodeId>,
    pub old: Option<usize>,
    pub scene_rect: MRect,
    pub instant: bool,
    pub frame_instant_ok: bool,
    pub can_check: bool,
}

pub(super) struct PresentNodeCtx<'a> {
    pub unseen: &'a mut crate::runtime::motion::unseen_presence::UnseenState,
    pub taffy: &'a LayoutEngine,
    pub old_scratch: &'a types::OldTreeScratch,
    pub undo: &'a types::CommitUndo,
    pub delta: &'a types::CommitDelta,
    pub tx: &'a Tx,
    pub flying_idx: &'a flying::FlyingIndex,
    pub departing_glides: &'a tracks::DepartingGlides,
    pub held: &'a [bool],
    pub unkeyed_snap: &'a [bool],
    pub growth_shifted: &'a [bool],
    pub slid: &'a mut Vec<bool>,
    pub top_moved: &'a mut Vec<f32>,
    pub parent_dh: &'a mut Vec<f32>,
    pub cap: usize,
    pub root_slot: usize,
    pub i: usize,
    pub id: NodeId,
    pub parent: Option<usize>,
    pub old: Option<usize>,
    pub old_drawn: Option<usize>,
    pub node_local: MRect,
    pub scene_rect: MRect,
    pub live_row: Option<(usize, row_reorder::LiveRow)>,
    pub shift: Option<f32>,
    pub in_row: RowLayout,
    pub frame_motion: Option<Anim>,
    pub turn: Option<[[Spring; 2]; 2]>,
    pub lead: Option<(Spring, Spring)>,
    pub spring_l: Spring,
    pub anim_l: Anim,
    pub fit_ride: f32,
    pub was_exiting: bool,
    pub was_unparked_scene: bool,
    pub in_growth: bool,
    pub parent_uses_growth: bool,
    pub is_virtual: bool,
    pub in_flow: bool,
    pub instant: bool,
    pub first: bool,
    pub concealing: bool,
    pub tracing: bool,
    pub instant_changes: bool,
    pub animated_changes: bool,
    pub width_leads: bool,
    pub hidden_snap: bool,
    pub lands: bool,
    pub layout_instant: bool,
    pub keeps_flights: bool,
    pub keep_flight: bool,
    pub reflow: bool,
    pub riding: bool,
    pub rides_i: bool,
    pub rides_bottom: bool,
    pub parent_slid: bool,
    pub live_rect: bool,
    pub has_above_node: bool,
    pub has_text: bool,
    pub has_live_opacity: bool,
    pub unfroze: bool,
    pub land_reflow: &'a mut bool,
    pub row_jump: &'a mut f32,
    pub reorder_jump: &'a mut f32,
}

impl RuntimeCore {
    #[cold]
    #[inline(never)]
    pub(super) fn sync_scene_slots_for_delta_cold(
        &mut self,
        old_scratch: &types::OldTreeScratch,
        undo: &types::CommitUndo,
        delta: &types::CommitDelta,
    ) {
        if self.scene.has_parked() {
            for &(s, ref old_n, _) in &undo.overwritten_parked {
                if !self.scene.unmount_parked_slot(s as u32) {
                    self.scene.unmount_parked_id(old_n.id);
                }
            }
            for &s in delta.inserted.iter().chain(&delta.updated) {
                if self.tree.is_present(s) {
                    self.scene.unmount_parked_id(self.tree.node(s).id);
                }
            }
            for &s in &delta.unparked {
                if !self.scene.is_parked_slot(s as u32)
                    || self.scene.external_slot_id(s as u32) != Some(self.tree.node(s).id)
                {
                    self.scene.clear_external_slot(s as u32);
                }
            }
        } else {
            for &s in &delta.unparked {
                self.scene.clear_external_slot(s as u32);
            }
        }
        for &s in delta.removed.iter().chain(&delta.inserted) {
            self.scene.clear_external_slot(s as u32);
        }
        if !delta.updated.is_empty() {
            let old_view = self.tree.old_tree_view(old_scratch, undo);
            for &s in &delta.updated {
                if !self.tree.is_alive(s) || old_view.old_node(s).is_none_or(|o| o.id != self.tree.node(s).id) {
                    self.scene.clear_external_slot(s as u32);
                }
            }
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn commit_virtual_lists_cold(&mut self) {
        let Self { commit, tree, .. } = self;
        commit.virtuals.retain(|path, _| {
            !tree.path_ids.get(path.as_str())
                .and_then(|id| tree.node_index.get(id))
                .filter(|&i| tree.is_present(i))
                .is_some_and(|i| !tree.node(i).virtual_list())
        });
        for v in commit.virtuals.values_mut() {
            v.commit_mounted();
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn unpark_scene_node_cold(
        &mut self,
        taffy: &LayoutEngine,
        old_scratch: &types::OldTreeScratch,
        undo: &types::CommitUndo,
        i: usize,
        parent: Option<usize>,
    ) {
        if let Some(p) = parent && self.tree.is_implicit_static(p) {
            scene_access::ensure_scene_mounted_in_apply(
                &mut self.tree, &mut self.scene, taffy, old_scratch, undo, p, true,
            );
        }
        self.scene.unpark_subtree(i as u32, parent.map(|p| p as u32));
    }

    /// Returns `true` when an implicit-static node stayed implicit (caller should `continue`),
    /// otherwise materializes it into `self.scene` and returns `false`.
    #[inline(never)]
    pub(super) fn try_keep_implicit_static(&mut self, ctx: ImplicitStayCtx<'_>) -> bool {
        let ImplicitStayCtx {
            taffy, old_scratch, undo, i, id, parent_id, old, scene_rect,
            instant, frame_instant_ok, can_check,
        } = ctx;
        let stay_frame_changed = {
            let n = self.tree.node(i);
            let eligible = can_check
                && self.motion.flying.is_empty()
                && !self.motion.has_retreating_shadows(id)
                && !self.motion.has_reveal(id)
                && !self.scene.store().has_node_tracks(id)
                && n.time_scale == 1.0
                && n.transition().is_none()
                && n.matched.is_none()
                && !n.geom_flags.has_local_override()
                && apply_scratch::is_plain_resting_mount(n);
            if eligible && old == Some(i) {
                let old_view = self.tree.old_tree_view(old_scratch, undo);
                if old_view.old_is_present(i)
                    && let Some(old_n) = old_view.old_node(i)
                    && old_n.id == id
                    && old_n.is_implicit_static()
                    && !old_n.scale_track()
                    && !old_n.group_fade()
                    && old_n.vis.origin == n.vis.origin
                    && parent_id == old_n.parent().and_then(|p| old_view.old_node(p)).map(|pn| pn.id)
                    && n.vis.opacity.to_bits() == old_n.vis.opacity.to_bits()
                    && n.vis.radii().map(f32::to_bits) == old_n.vis.radii().map(f32::to_bits)
                    && (instant || (memo_reuse::same_visual(&n.vis, &old_n.vis) && paint_tracks::text_color(n) == paint_tracks::text_color(old_n)))
                {
                    let (changed, orig_changed) = if n.geom_flags.0 == 0
                        && old_n.geom_flags.0 == 0
                        && !n.deferred_offscreen()
                        && !old_n.deferred_offscreen()
                        && n.taffy == old_n.taffy
                        && taffy.boxes_clean_since_apply()
                    {
                        if !taffy.is_box_written(n.taffy) {
                            (false, false)
                        } else {
                            let ob = taffy.prev_box_layout(old_n.taffy);
                            let oc = ob.x.to_bits() != scene_rect.x.to_bits()
                                || ob.y.to_bits() != scene_rect.y.to_bits();
                            let ch = oc
                                || ob.w.to_bits() != scene_rect.w.to_bits()
                                || ob.h.to_bits() != scene_rect.h.to_bits();
                            (ch, oc)
                        }
                    } else {
                        let old_rect = scene_access::implicit_local_rect_old(self.tree.prev_geom(taffy), &old_view, old_n);
                        let oc = old_rect.x.to_bits() != scene_rect.x.to_bits()
                            || old_rect.y.to_bits() != scene_rect.y.to_bits();
                        let ch = oc
                            || old_rect.w.to_bits() != scene_rect.w.to_bits()
                            || old_rect.h.to_bits() != scene_rect.h.to_bits();
                        (ch, oc)
                    };
                    if !changed || frame_instant_ok {
                        Some((changed, orig_changed && self.tree.first_present_child(i).is_some()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((frame_changed, orig_changed)) = stay_frame_changed {
            if frame_changed {
                crate::runtime::hooks::paint::record_moved_one(&mut self.paint, id);
                if orig_changed {
                    crate::runtime::hooks::paint::record_origin_moved_one(&mut self.paint, id);
                }
            }
            return true;
        }
        scene_access::ensure_scene_mounted_in_apply(
            &mut self.tree, &mut self.scene, taffy, old_scratch, undo, i, false,
        );
        false
    }

    #[inline(never)]
    pub(super) fn apply_present_node(&mut self, ctx: PresentNodeCtx<'_>) {
        let PresentNodeCtx {
            unseen, taffy, old_scratch, undo, delta, tx, flying_idx, departing_glides,
            held, unkeyed_snap, growth_shifted, slid, top_moved, parent_dh,
            cap, root_slot, i, id, parent, old, old_drawn, node_local, scene_rect,
            live_row, shift, in_row, frame_motion, turn, lead, spring_l, anim_l, fit_ride,
            was_exiting, was_unparked_scene, in_growth, parent_uses_growth, is_virtual, in_flow,
            instant, first, concealing, tracing, instant_changes, animated_changes, width_leads,
            hidden_snap, lands, layout_instant, keeps_flights, keep_flight, reflow, riding,
            rides_i, rides_bottom, parent_slid, live_rect, has_above_node, has_text,
            has_live_opacity, unfroze, land_reflow, row_jump, reorder_jump,
        } = ctx;
        if !was_exiting {
            let Self { tree, scene, commit, .. } = self;
            let n = tree.node(i);
            scene.set_transition(id, exits::effective_transition(n, commit.defaults.default_transition));
            exits::sync_transition_motion(scene, id, n);
        }
        let stack_row = (in_growth && parent_uses_growth)
            || (is_virtual && self.commit.virtuals.get(self.tree.node(i).path.as_str()).is_none_or(crate::el::virtual_list::VirtualList::uses_growth_rows))
            || (in_row == RowLayout::Horizontal && (self.tree.aspect_snap.is_empty() || !self.tree.aspect_snap.contains(&id)));
        let is_flying = flying_idx.contains(id);
        let follows_window = tx.window_step && !is_flying
            && !self.scene.store().is_animating(id, prop::FRAME);
        let out_of_sight = self.tree.node(i).matched.is_none()
            && !is_flying
            && self.is_unseen_at(unseen, self.tree.old_tree_view(old_scratch, undo), self.tree.prev_geom(taffy), apply_geom(&self.tree, taffy), delta, i, old);
        if !out_of_sight && !instant_changes && live_row.is_some_and(|(root, _)| root == i) {
            *reorder_jump = shift.unwrap_or(0.0);
        }
        let horiz_stream = in_row == RowLayout::Horizontal
            && animated_changes
            && !instant_changes
            && !tx.commit.lands()
            && !first
            && !self.reduced_motion;
        let unparked_snap = was_unparked_scene || (!was_exiting && old.is_none() && !delta.unparked.is_empty());
        let snap_frame = out_of_sight || hidden_snap || unparked_snap || held.get(i).copied().unwrap_or(false)
            || unkeyed_snap.get(i).copied().unwrap_or(false) || unfroze;
        *land_reflow |= snap_frame;
        let layout_anim = if snap_frame {
            LayoutAnim::INSTANT
        } else if reflow && !tx.relayout && !follows_window {
            self.reflow_layout_anim_cold(i, frame_motion.unwrap_or(anim_l), turn, old_drawn, (scene_rect.h, instant))
        } else if stack_row && (!lands || horiz_stream) && !tx.relayout && !follows_window {
            if !is_flying {
                if !live_rect && let Some(drawn) = self.scene.get(id, prop::FRAME) { *row_jump = drawn.y - scene_rect.y; }
                *reorder_jump = self.reorder_jump(self.tree.slots_slice(), i);
            }
            if let Some(anim) = frame_motion {
                LayoutAnim::axes(anim, Anim::INSTANT)
            } else {
                let mut la = LayoutAnim::axes(anim_l, Anim::INSTANT);
                if tx.motion.is_none() && width_leads { la = la.width_leads(); }
                la
            }
        } else if layout_instant || follows_window {
            LayoutAnim::INSTANT
        } else if growth_shifted.get(i).copied().unwrap_or(false) {
            LayoutAnim::axes(frame_motion.unwrap_or(anim_l), Anim::INSTANT)
        } else if let Some(anim) = frame_motion {
            LayoutAnim::new(anim)
        } else {
            let mut la = LayoutAnim::new(anim_l);
            if tx.motion.is_none() {
                if let Some((lead, trail)) = lead { la = la.lead(lead, trail); }
                else if width_leads { la = la.width_leads(); }
            }
            la
        };
        let flying = is_flying.then(|| self.find_flying_cold(id, flying_idx, lands, keeps_flights && !instant_changes, node_local)).flatten();
        if in_row == RowLayout::Snaps && !stack_row && !live_rect && (!lands || (shift.is_some() && !instant_changes)) && !tx.relayout && !follows_window && !out_of_sight
            && let Some(p) = parent
        {
            if in_flow && self.tree.first_present_child(p) == Some(i) && flying.is_none() && !rides_bottom && let Some(drawn) = self.scene.get(id, prop::FRAME) {
                let dy = drawn.y - scene_rect.y;
                if dy.abs() > 1.0 / 64.0 {
                    if top_moved.is_empty() { top_moved.resize(cap, 0.0); }
                    top_moved[p] = dy;
                }
            }
            let tm = top_moved.get(p).copied().unwrap_or(0.0);
            if in_flow && tm.abs() > 1.0 / 64.0 && flying.is_none() && !rides_bottom {
                let left = self.motion.slide_with_row(self.tree.slots_slice(), p, id, tm);
                (*row_jump, *reorder_jump) = (left, left);
                if left == 0.0 {
                    if slid.is_empty() { slid.resize(cap, false); }
                    slid[i] = true;
                }
            }
        }
        if let Some(f) = flying {
            self.retarget_flying_cold(f, i, parent_slid, (node_local, scene_rect), (layout_anim, anim_l));
        } else if !live_rect {
            if layout_anim.x != Anim::INSTANT
                && let Some(p) = parent
                && live_size::is_center_clamped(taffy, self.tree.node(i))
            {
                self.rebase_center_clamped_in_apply(id, p, old, taffy, old_scratch, undo, scene_rect);
            }
            let was = self.scene.store().target(id, prop::FRAME).or_else(|| self.scene.get(id, prop::FRAME));
            let mut frame_anim = if has_above_node
                && !self.scene.store().is_animating(id, prop::FRAME)
                && was.is_some_and(|r| r.w == scene_rect.w && r.h == scene_rect.h)
            {
                LayoutAnim::INSTANT
            } else {
                layout_anim
            };
            if frame_anim != LayoutAnim::INSTANT
                && let Some(rare) = self.tree.node(i).cold.get().and_then(|c| c.rare.get())
                && !rare.live.is_empty()
            {
                self.snap_live_size_anim_cold(id, &rare.live, was, scene_rect, &mut frame_anim);
            }
            let is_root = i == root_slot;
            let ry = if fit_ride != 0.0 && (is_root || rides_i) { fit_ride } else { 0.0 };
            if was.is_some_and(|r| {
                (frame_anim.x != Anim::INSTANT && r.x != scene_rect.x)
                    || (frame_anim.y != Anim::INSTANT && if ry == 0.0 {
                        r.y != scene_rect.y
                    } else {
                        ((r.y + r.h * ry) - (scene_rect.y + scene_rect.h * ry)).abs() > 1e-4
                    })
            }) {
                if slid.is_empty() { slid.resize(cap, false); }
                slid[i] = true;
            }
            if fit_ride != 0.0 && (is_root || rides_i) && let Some(prev) = was && prev.h != scene_rect.h {
                if parent_dh.is_empty() { parent_dh.resize(cap, 0.0); }
                parent_dh[i] = scene_rect.h - prev.h;
            }
            if tracing && !first && (out_of_sight || instant_changes) { self.note_landed_frame(id, scene_rect, frame_anim); }
            let reflowing = self.scene.store().is_reflowing(id, prop::FRAME);
            let changed = was.is_none_or(|r| r.edges() != scene_rect.edges());
            if reflowing && *land_reflow {
                self.scene.land_frame(id, scene_rect);
            } else if !reflowing || changed {
                self.scene.set_frame(id, scene_rect, frame_anim);
                if reflow && changed { self.scene.store_mut().mark_reflow(id, prop::FRAME); }
            }
            if (reflow || (reflowing && !*land_reflow)) && has_text {
                self.track_reflow_text(taffy, old_scratch, undo, i, old, reflowing, was, departing_glides);
            }
        }
        let quiet = (lands && !riding) || out_of_sight || hidden_snap;
        let joins = live_row.is_some_and(|(_, row)| row.joins) && !instant_changes;
        if tracing && !first && (out_of_sight || instant_changes) {
            self.note_landed_visuals_at(i, out_of_sight, riding, joins);
        }
        let (radii, opacity, opacity_motion, opacity_unprompted) = {
            let n = self.tree.node(i);
            (n.vis.radii(), n.vis.opacity, n.opacity_motion(), n.opacity_in_unprompted)
        };
        let unprompted_fade = opacity_unprompted && tx.commit == Commit::Unprompted && !first && !concealing && !instant_changes && !out_of_sight && !hidden_snap;
        self.set_or_anim(id, prop::RADIUS, Corners(radii), spring_l, (lands && !riding && !joins) || out_of_sight || hidden_snap);
        if has_live_opacity {
            // The live source owns this property, including across unrelated commits.
        } else if keep_flight && self.scene.store().is_animating(id, prop::OPACITY)
            && self.scene.store().target(id, prop::OPACITY) == Some(opacity)
        {
            // This commit didn't change the running fade.
        } else if (!quiet || unprompted_fade) && let Some(anim) = opacity_motion {
            let rest = self.scene.store().target(id, prop::OPACITY).or_else(|| self.scene.get(id, prop::OPACITY));
            if rest != Some(opacity) {
                self.scene.animate(id, prop::OPACITY, opacity, anim);
            }
        } else {
            self.set_or_anim(id, prop::OPACITY, opacity, spring_l, quiet);
        }
    }
}
