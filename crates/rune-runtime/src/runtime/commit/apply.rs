//! Applying a completed measurement pass to `Scene`, growth stacks, reveals, scroll viewports,
//! live bindings and retained exits.
use super::*;

#[doc(hidden)] pub mod channels;
mod cold;
#[doc(hidden)] pub mod exits;
#[doc(hidden)] pub mod finalize;
#[doc(hidden)] pub mod flying;
#[doc(hidden)] pub mod growth;
#[doc(hidden)] pub use growth::nested::{
    compute_nested_growth_deficit, compute_nested_growth_deficit_tree, mark_growth_shifted_siblings,
    node_stacks_forward_vertically, node_stacks_vertically,
};
#[doc(hidden)] pub use growth::{resolve_margin_len, resolve_stack_margins};
#[doc(hidden)] pub mod keep_epoch;
mod present;
#[doc(hidden)] pub mod reflow;
#[doc(hidden)] pub mod relayout_fast;
#[doc(hidden)] pub mod scan;
#[doc(hidden)] pub mod unkeyed;

#[inline]
fn is_revealed_node(n: &Node) -> bool {
    n.input.as_ref().is_some_and(|input| input.edit.masking() == crate::edit::Masking::Shown)
        || (n.input.is_none() && n.text().is_some_and(|t| t.redacted && t.cold.secure_revealed))
}

#[inline(always)]
fn apply_geom<'a>(tree: &'a types::TreeState, taffy: &'a LayoutEngine) -> types::NodeGeom<'a> {
    types::NodeGeom::curr(taffy, &tree.local_overrides, &tree.exiting_boxes, &[], &tree.root_origins)
}

#[inline]
fn next_present_sibling(tree: &types::TreeState, mut s: usize) -> Option<usize> {
    while let Some(ns) = tree.next_sibling(s) {
        if tree.is_present(ns) { return Some(ns); }
        s = ns;
    }
    None
}

#[inline(always)]
fn next_present_skip_subtree(tree: &types::TreeState, root: usize, mut s: usize) -> Option<usize> {
    while s != root {
        if let Some(ns) = next_present_sibling(tree, s) { return Some(ns); }
        s = tree.parent_of(s)?;
    }
    None
}

#[inline(always)]
fn next_present_preorder(tree: &types::TreeState, root: usize, s: usize) -> Option<usize> {
    tree.first_present_child(s).or_else(|| next_present_skip_subtree(tree, root, s))
}

impl RuntimeCore {
    /// The mutation phase cannot accept an El or an unfinished measurement pass.
    /// Returns whether `sync_modals` or `sync_follows` ran a focus-change callback that dirtied
    /// state (or latched a follow-up focus request), so `commit` can reflect it in the same frame.
    #[doc(hidden)] pub fn apply(&mut self, app: &mut dyn AppDriver, measured: Measured, tx: &Tx) -> bool {
        // Keep deferred exterior anchor skips alive across a retained splice so a same-frame
        // follow-up commit (focus, keymap, selection unfreeze, or mount) can still recapture them
        // against the pre-splice `built_prev_ids` / `paint.drawn` after `finalize_apply` clears `built`.
        if measured.kind != relayout::CommitKind::Retained || !self.tree.built {
            self.scroll.clear_scoped_anchor_skips();
        }
        let _apply_time = crate::runtime::host_hooks::frame_profile_scope(crate::frame::profile::Phase::Apply);
        let Measured { kind, layout: mut taffy, delta, undo, commit_phase, probe_tree, memo_reused_count, reduced_motion, time_scale, defaults, titlebar, caret_read, window_size_read, wm_state_read, window_focused_read, primary_pointer_read, edr_headroom_read, shader_status_reads, shader_reads_epoch, network_status_read, input_source_read, shortcuts_inhibit_status_read, blur_allowed_read, system_screen_reader_read, clock_generation_read, keyboard_inset_read, view_wall_wake, app_drag_read, memo_flattened, above_fit_styles, root_authored_height, carried_non_reused, retained_rebuilt, retained_region_reads, eager_scroll_culls, #[cfg(debug_assertions)] retained_snapshots, .. } = measured;
        if !self.tree.topo_is_synced() { self.tree.mark_topo_synced(); }
        let prev_nodes_gen_before = self.tree.nodes_gen();
        let mut scratch = std::mem::take(&mut self.commit.apply_scratch);
        let mut old_scratch = std::mem::take(&mut scratch.old_tree);
        old_scratch.populate(self.tree.slot_cap(), &undo, &delta.inserted);
        self.tree.flush_pending_scene_unmounts(&mut self.scene);
        if !self.scene.is_empty()
            && (!delta.removed.is_empty() || !delta.updated.is_empty() || !delta.inserted.is_empty() || !delta.unparked.is_empty() || !undo.overwritten_parked.is_empty())
        {
            self.sync_scene_slots_for_delta_cold(&old_scratch, &undo, &delta);
        }
        let rebound_press = if self.pointer.press.held().is_some() || self.pointer.long_press.active_drag_path().is_some() {
            self.rebound_press_path(&self.tree.old_tree_view(&old_scratch, &undo))
        } else {
            None
        };
        let unfroze_ids = std::mem::take(&mut self.edit.selectable.unfroze_ids);
        self.commit.defaults = defaults;
        let reused_count = memo_reused_count;
        if crate::runtime::tooling_hooks::interaction_active() { self.interaction_reused(reused_count); }
        self.edit.caret_watch = caret_read;
        let host_reads = cold::HostReads {
            window_size: window_size_read, wm_state: wm_state_read, window_focused: window_focused_read, primary_pointer: primary_pointer_read, edr_headroom: edr_headroom_read,
            shader_status: shader_status_reads, shader_epoch: shader_reads_epoch, network_status: network_status_read, input_source: input_source_read, shortcuts_inhibit_status: shortcuts_inhibit_status_read,
            blur_allowed: blur_allowed_read, system_screen_reader: system_screen_reader_read, clock_generation: clock_generation_read, keyboard_inset: keyboard_inset_read,
            view_wall_wake, app_drag: app_drag_read,
        };
        if host_reads.any() { self.apply_host_reads_cold(host_reads); }
        let reduced_motion_unchanged = reduced_motion == self.reduced_motion && self.scene.store().reduced_motion() == reduced_motion;
        if !reduced_motion_unchanged { self.reduced_motion = reduced_motion; self.scene.set_reduced_motion(reduced_motion); }
        self.time_scale = time_scale;
        if tx.commit.lands() { self.motion.clear_flights(); }
        if tx.commit.lands() || self.reduced_motion { self.motion.launches_mut().clear_recent_sources(); }
        let (scale, tracing) = (self.env.scale, self.tracing());
        // Culling is not a model removal. Retire offscreen scene/growth state immediately;
        // re-entering historical rows mount settled and don't replay streaming words.
        let culled_any = !self.commit.virtual_culled.is_empty();
        if culled_any { self.retire_virtual_culled_cold(&old_scratch, &undo, &mut scratch.culled, tracing); }
        // A path reused by a non-virtual element is no longer a virtual list; drop its stale
        // metadata before `apply` shifts child frames. Lists removed from the tree stay until their
        // exiting node prunes.
        if !self.commit.virtuals.is_empty() {
            self.commit_virtual_lists_cold();
        }
        let committed_items = self.commit.virtual_items.commit_staged();
        if kind == relayout::CommitKind::Retained && committed_items {
            self.commit.virtual_items.reset_fill();
        }
        let prev_summary_valid = undo.saved_valid && scratch.prev_summary.is_ready_for_apply(
            prev_nodes_gen_before,
            undo.saved_present_count,
            undo.saved_live_count,
            undo.saved_slot_len,
        );
        let old_preorder = prev_summary_valid && !scratch.prev_summary.flags.has_non_preorder();
        let prev_inputs_empty = scratch.prev_summary.flags.inputs.is_empty();
        let prev_scale_track_empty = scratch.prev_summary.scale_track.is_empty();
        scan::scan_new_tree(&mut self.tree, &old_scratch, &undo, &delta, &self.scene, prev_summary_valid, !self.commit.virtuals.is_empty(), &mut scratch.prev_summary);
        let mut summary = std::mem::take(&mut scratch.prev_summary);
        let next_has_revealed = !summary.revealed.is_empty();
        let first = self.commit.commits == 0;
        // The first frame's own reads, for the next launch's first view (`layout_seed`).
        if first { self.commit.layout_first = if self.commit.layout_seen.is_empty() { None } else { self.layout_seed() }; }
        self.commit.commits += 1;
        if first || self.commit.watch.cause != CommitWhy::VIRTUAL {
            self.commit.non_virtual_commits += 1;
        }
        self.stats.commits = self.commit.commits;
        match kind {
            relayout::CommitKind::Rebuild => self.stats.rebuilds += 1,
            relayout::CommitKind::Relayout => self.stats.relayouts += 1,
            relayout::CommitKind::Remount | relayout::CommitKind::Retained => self.stats.remounts += 1,
        }
        // Concealing is a security boundary: old geometry must not disclose the revealed
        // line count through a height spring, displaced siblings, or a lingering scroll glide.
        let mut concealed = apply_scratch::take_cleared(&mut scratch.concealed);
        let concealing = if scratch.has_revealed || cfg!(debug_assertions) {
            self.detect_concealing_cold(scratch.has_revealed, kind, &old_scratch, &undo, &mut concealed)
        } else {
            false
        };
        let instant = tx.commit.snaps() || first || concealing;
        // What this commit mounts or unmounts, and rows new to a growth stack, appear and go at
        // once when no input caused it (`Tx::unprompted`); what stays keeps its motion.
        let cut = instant || tx.unprompted;
        if tracing { self.commit.note_commit_kind(tx.commit.trace_name(tx.unprompted)); }
        if tx.commit.snaps() && !first { self.commit.commit_why |= crate::runtime::CommitWhy::INSTANT; }
        if self.commit.watch.cause == 0 || (tx.commit.snaps() && tx.commit != Commit::Unprompted && !first) { self.commit.note_a11y_commit_why(crate::runtime::CommitWhy::INSTANT); }
        // An instant change lands what it changes; motion an earlier change set going keeps on.
        let keeps_flights = tx.commit.snaps() && !tx.commit.lands() && !first && !concealing;
        self.scene.keep_flights(keeps_flights);
        let now = self.t;
        let prev_anchor = self.host.committed_resize_anchor;
        if let Some(a) = tx.cold().and_then(|c| c.resize_anchor) { self.host.resize_anchor = a; }
        let anchor = self.host.resize_anchor;
        let anchor_unchanged = anchor == prev_anchor;
        self.host.committed_resize_anchor = anchor;
        let (fit_ride, old_fit_offset, fit_shift) = if self.host.content_sizing.fits_any() {
            self.fit_content_window_cold(&taffy, &old_scratch, &undo, (prev_anchor, anchor), tx, first)
        } else { (0.0, 0.0, 0.0) };
        scratch.old_finder.reset();
        let mut held = std::mem::take(&mut scratch.held);
        let animated_holds = !instant && !tx.relayout && !tx.window_step;
        let holds = if animated_holds && !self.reduced_motion && !summary.hold_landing.is_empty() {
            self.compute_landing_holds_cold(&taffy, &old_scratch, &undo, &summary, &mut held)
        } else { held.clear(); Vec::new() };

        // What drew nothing last frame has no exit to show (`unseen_presence.rs`).
        let any_gone = !delta.removed.is_empty() || !delta.parked.is_empty();
        let any_replaced = self.commit.virtuals.values().any(crate::el::virtual_list::VirtualList::replaced_view);
        let mut drew_nothing = apply_scratch::take_cleared(&mut scratch.drew_nothing);
        let mut unseen_ids = std::mem::take(&mut scratch.unseen_ids);
        unseen_ids.clear();
        if any_gone || self.tree.has_exiting() || any_replaced {
            self.collect_unseen_gone_cold(&old_scratch, &undo, any_replaced, &mut drew_nothing, &mut unseen_ids);
        }

        let (mut live_by_id, mut exit_parents) = (std::mem::take(&mut scratch.live_by_id), std::mem::take(&mut scratch.exit_parents));
        debug_assert!(live_by_id.is_empty() && exit_parents.is_empty());
        // Growth stacks: rows of a stack that existed before grow; a new stack mounts settled.
        if !summary.growth.is_empty() {
            self.apply_growth_stacks(
                &summary.growth, &taffy, &old_scratch, &undo, tx, &mut scratch, &held, &drew_nothing,
                first, concealing, instant, cut, now, scale, &mut live_by_id, &mut exit_parents,
            );
        }

        // Put nodes on their subtree's clock before this commit animates them.
        let time_scaled = self.motion.time_scaled() || !summary.time_scale.is_empty();
        let mut time_scales = apply_scratch::take_cleared(&mut scratch.time_scales);
        if time_scaled { self.sync_time_scales_cold(&mut time_scales); }

        let can_skip_apply = !first && !concealing && reduced_motion_unchanged && anchor_unchanged && !self.scene.tracing();
        if !scratch.entering_ids.is_empty() {
            scratch.entering_ids.retain(|&id| matches!(self.scene.phase(id), Some(p) if p != PresencePhase::Present));
        }
        // Matching `last_apply_scene_gen` proves no presence-mutating `Scene` call (including
        // external mutations through `Runtime::scene`) occurred since the previous `apply`.
        let assume_old_present = prev_summary_valid
            && !culled_any
            && scratch.last_apply_scene_gen == Some(self.scene.presence_gen());
        let mut flying_idx = flying::FlyingIndex::new(&self.motion.flying);
        let old_all_present = undo.saved_valid && undo.saved_present_count == undo.saved_live_count;
        let pure_static_relayout = tx.relayout && kind == relayout::CommitKind::Relayout
            && !tracing && !first && !concealing && !any_replaced && assume_old_present && old_all_present
            && !self.tree.has_exiting() && self.tree.present_count() == undo.saved_present_count
            && delta.inserted.is_empty() && delta.removed.is_empty() && delta.topo_changed.is_empty()
            && delta.parked.is_empty() && delta.unparked.is_empty() && undo.exiting_changed.is_empty()
            && self.scene.exiting().is_empty() && self.scene.store().active_len() == 0 && live_by_id.is_empty()
            && summary.instant_animated.is_empty() && summary.reveal_text.is_empty() && summary.growth.is_empty()
            && self.motion.reveals_is_empty() && self.motion.grows.is_empty()
            && self.motion.flying.is_empty() && self.motion.retreating_shadows.is_empty();
        let unseen_needed = !pure_static_relayout
            && (tracing || !instant || !live_by_id.is_empty() || !summary.instant_animated.is_empty()
                || (!summary.reveal_text.is_empty() && !first && !concealing && (matches!(tx.commit, Commit::Unprompted) || (keeps_flights && !self.motion.reveals_is_empty())))
                || (matches!(tx.commit, Commit::Unprompted) && !first && !concealing && !summary.growth.is_empty() && !self.motion.grows.is_empty()));
        let has_above = (summary.flags.flag_bits & prune::flags::F_ABOVE) != 0;
        let mut unseen = self.unseen_state(
            self.tree.old_tree_view(&old_scratch, &undo), self.tree.prev_geom(&taffy), apply_geom(&self.tree, &taffy),
            &delta, unseen_needed, summary.flags.has_non_preorder(), has_above, old_preorder,
            !summary.flags.portal_roots.is_empty(), old_all_present, any_gone, std::mem::take(&mut scratch.unseen),
        );
        let mut unkeyed_snap = apply_scratch::take_cleared(&mut scratch.unkeyed_snap);
        if !first && !matches!(kind, relayout::CommitKind::Relayout) {
            let old_view = self.tree.old_tree_view(&old_scratch, &undo);
            unkeyed::check_unkeyed_shifts_with_summary(
                &old_view, &self.tree, self.tree.prev_geom(&taffy), apply_geom(&self.tree, &taffy),
                &delta, &taffy, &mut self.commit.key_diagnostics.warnings, &mut scratch.unkeyed_touched,
                &mut unkeyed_snap, &summary.unkeyed_out_of_flow,
            );
        }
        // `El::matched` elements of this tree: (id, slot, newly mounted).
        let mut arrivals = apply_scratch::take_cleared(&mut scratch.arrivals);
        let mut mounted = apply_scratch::take_cleared(&mut scratch.mounted);
        let mut whole_mounted = apply_scratch::take_cleared(&mut scratch.whole_mounted);
        if !summary.mount_whole.is_empty() && !first && !concealing && !tx.commit.lands() {
            self.mark_mount_whole_cold(&summary, &mut whole_mounted);
        }
        // A flight this commit would re-aim that has as good as landed lands instead and rides
        // its parent, rather than set off again on a path that doesn't.
        let landing = if self.motion.flying.is_empty() { Vec::new() } else { self.motion.landing_flights(&self.scene, self.env.scale) };
        let mut landed = false;
        // Nodes this commit slid from where they were drawn, or under an ancestor that slid.
        let mut slid = apply_scratch::take_cleared(&mut scratch.slid);
        // How far the top of each node's contents moved down in its growth row (drawn less new).
        let mut top_moved = apply_scratch::take_cleared(&mut scratch.top_moved);
        let has_virtuals = !self.commit.virtuals.is_empty();
        // Bottom/centre-anchored fitted window: children ride their parent's anchored vertical
        // edge recursively so content whose distance to the anchored edge is unchanged stays still.
        let mut rides_y = apply_scratch::take_cleared(&mut scratch.rides_y);
        let mut parent_dh = apply_scratch::take_cleared(&mut scratch.parent_dh);
        if fit_ride != 0.0 || !anchor_unchanged || fit_shift != 0.0 {
            self.sync_fit_ride_cold(&taffy, &old_scratch, &undo, (fit_ride, fit_shift), anchor_unchanged, first, &mut rides_y);
        }
        let mut parent_slots = apply_scratch::take_cleared(&mut scratch.parent_slots);
        let all_new_implicit = self.tree.implicit_static_count() == 0;
        let scene_present_gen = self.scene.present_gen();
        let growth_shifted = if summary.growth.is_empty() || self.motion.stacks.is_empty() { Vec::new() } else { mark_growth_shifted_siblings(&summary.growth, &self.tree, apply_geom(&self.tree, &taffy), &self.commit.virtuals, &self.motion, |nid| self.is_exiting(nid)) };

        let full_walk = first || !can_skip_apply || !assume_old_present || fit_ride != 0.0 || fit_shift != 0.0
            || !anchor_unchanged || !undo.saved_valid || !taffy.boxes_clean_since_apply() || !self.tree.topo_is_synced();
        if !self.paint.deferred_width_rows.is_empty() {
            // A prior commit ran without an intervening paint; downgrade its entries to fallback
            // so stale per-node metadata is never trusted across multiple un-painted commits.
            let end = self.paint.deferred_width_rows.len() as u32;
            self.paint.deferred_width_spans.clear();
            self.paint.deferred_width_spans.push((u32::MAX, 0, 0, end));
        }
        let dirty_epoch = if !full_walk {
            cold::mark_dirty_ancestors(
                &cold::DirtyAncInput {
                    tree: &self.tree, old_scratch: &old_scratch, undo: &undo, delta: &delta, taffy: &taffy,
                    scene: &self.scene, motion: &self.motion, summary: &summary, entering_ids: &scratch.entering_ids,
                    unfroze_ids: &unfroze_ids, live_by_id: &live_by_id, whole_mounted: &whole_mounted,
                    holds: &holds, held: &held, unkeyed_snap: &unkeyed_snap, growth_shifted: &growth_shifted,
                    unseen_ids: &unseen_ids, eager_culls: eager_scroll_culls.as_deref().unwrap_or(&[]),
                },
                self.paint.keep.as_slot().is_some().then_some((
                    &mut self.paint.deferred_width_rows,
                    &mut self.paint.deferred_width_spans,
                )),
                &mut scratch.dirty_anc_gen,
                &mut scratch.dirty_anc_epoch,
            )
        } else { 0 };

        let cap = self.tree.slot_cap();
        let root_opt = self.tree.root_slot().filter(|&r| self.tree.is_present(r));
        if let Some(root_slot) = root_opt {
            let mut cur = if pure_static_relayout
                && can_skip_apply && !has_virtuals && !has_above
                && !any_gone && !time_scaled && fit_ride == 0.0 && fit_shift == 0.0 && !tx.commit.lands()
                && scratch.entering_ids.is_empty() && holds.is_empty() && held.is_empty()
                && unfroze_ids.is_empty() && whole_mounted.is_empty() && growth_shifted.is_empty()
            {
                debug_assert!(arrivals.is_empty() && mounted.is_empty() && slid.is_empty() && top_moved.is_empty() && rides_y.is_empty() && parent_dh.is_empty() && parent_slots.is_empty() && unkeyed_snap.is_empty() && unseen_ids.is_empty());
                self.apply_pure_static_relayout(
                    &taffy, &old_scratch, &undo, &delta, &summary,
                    prev_inputs_empty, prev_scale_track_empty, root_slot,
                    full_walk, &scratch.dirty_anc_gen, dirty_epoch,
                )
            } else {
                Some(root_slot)
            };
            let apply_scratch::ApplyScratch { old_finder: last, entering_ids, dirty_anc_gen, departing_glides, .. } = &mut scratch;
            last.rewind();
            let mut live_row: Option<(usize, row_reorder::LiveRow)> = None;
            while let Some(i) = cur {
                if live_row.is_some_and(|(root, _)| !self.tree.contains_descendant(root, i)) {
                    live_row = None;
                }
                let parent = self.tree.parent_of(i);
                let parent_slid = !slid.is_empty() && parent.is_some_and(|p| slid[p]);
                let parent_top_moved = !top_moved.is_empty()
                    && parent.is_some_and(|p| top_moved[p].abs() > 1.0 / 64.0);
                if !full_walk && !parent_slid && !parent_top_moved && live_row.is_none() && dirty_anc_gen.get(i).copied() != Some(dirty_epoch) {
                    cur = next_present_skip_subtree(&self.tree, root_slot, i);
                    continue;
                }
                cur = next_present_preorder(&self.tree, root_slot, i);
                let id = self.tree.node(i).id;
                let node_local = apply_geom(&self.tree, &taffy).local_tree(&self.tree, i);
                let mut scene_rect = node_local;
                let parent_virtual = if has_virtuals {
                    parent
                        .filter(|&p| self.tree.node(p).virtual_list())
                        .and_then(|p| self.commit.virtuals.get(self.tree.node(p).path.as_str()))
                } else {
                    None
                };
                let (has_parent_virtual, parent_uses_growth) = (
                    parent_virtual.is_some(),
                    parent_virtual.is_none_or(crate::el::virtual_list::VirtualList::uses_growth_rows),
                );
                let parent_virtual_uses_growth = parent_virtual.is_some_and(crate::el::virtual_list::VirtualList::uses_growth_rows);
                let parent_virtual_replaced = parent_virtual.is_some_and(crate::el::virtual_list::VirtualList::replaced_view);
                if let Some(v) = parent_virtual && v.uses_growth_rows() { scene_rect.y = v.scene_y(scene_rect.y); }
                if !live_by_id.is_empty() && let Some(&row) = live_by_id.get(&id) { live_row = Some((i, row)); }
                let shift = live_row.and_then(|(_, row)| row.shift);
                let instant_changes = self.tree.node(i).instant_changes();
                let riding = live_row.is_some_and(|(_, row)| row.ink && row.shift.is_some()) && !instant_changes;
                // An inked live row carries its contents' exits whether it moves or only changes in
                // place (a Pending label leaving a row a new neighbour joins); geometry alone lands them.
                if live_row.is_some_and(|(_, row)| row.ink) && !instant_changes && self.tree.node(i).vis.child_exit.is_some() {
                    exit_parents.insert(id);
                }
                let old = {
                    let old_view = self.tree.old_tree_view(&old_scratch, &undo);
                    last.find_old(&old_view, Some(i), id)
                };
                let old_drawn = old;
                if can_skip_apply
                    && !parent_slid
                    && !parent_top_moved
                    && {
                        let old_view = self.tree.old_tree_view(&old_scratch, &undo);
                        paint_tracks::unchanged_node_resting(
                            &self.tree, &old_view, &self.scene, &self.motion, apply_geom(&self.tree, &taffy),
                            self.tree.prev_geom(&taffy), i, old, scene_rect, parent_virtual,
                            || self.reorder_jump(self.tree.slots_slice(), i),
                        )
                    }
                {
                    continue;
                }
                let (is_virtual, parent_id, node_motion, in_growth, in_row, enter_in_instant, hidden_now, instant_entrances, virtual_mount, in_flow, reflow_motion, reflow_turn, ride_trailing, live_rect, frame_motion, animated_changes, width_leads, lead, has_above_node, rides_bottom, has_text, has_shape_builder, has_live_opacity, static_scale, rotate_y, rotate_x) = {
                    let (n, pn) = (self.tree.node(i), parent.map(|p| self.tree.node(p)));
                    (
                        has_virtuals && n.virtual_list() && self.commit.virtuals.contains_key(n.path.as_str()),
                        pn.map(|p| p.id), self.tree.tables.node_motion(n), pn.is_some_and(|p| p.growth.is_some()),
                        n.in_row(), n.enter_in_instant, n.hidden(), n.instant_entrances(), n.virtual_mount(),
                        n.in_flow(), n.vis.reflow_motion, n.vis.reflow_turn.as_deref().copied(),
                        n.vis_flags.ride_trailing(), n.has_live_rect(), n.frame_motion(), n.animated_changes(),
                        n.width_leads(), n.lead, n.above.is_some(),
                        n.cold.get().is_some_and(|c| c.ride_bottom.is_some()), n.has_text(),
                        n.vis.cold.get().is_some_and(|c| c.shape_builder.is_some()),
                        n.live.iter().any(|b| b.property == crate::live::Property::Opacity),
                        n.static_scale, n.vis.rotate_y, n.vis.rotate_x,
                    )
                };
                let (spring_l, anim_l) = tx.motion.map_or_else(
                    || (node_motion, node_motion.into()),
                    |m| (m.spring(), m.anim()),
                );
                let spring_c = tx.color_motion.unwrap_or(node_motion);
                let spring_tc = if spring_c == Spring::NONE { spring_c } else { Spring::new((spring_c.duration * 0.5).max(0.1), spring_c.bounce) };
                let row_like = in_row == RowLayout::Snaps || in_growth || has_parent_virtual;
                let live_growing = in_growth && self.motion.grows.get(&id).is_some_and(|g| g.moving());
                let cut_for_enter = if enter_in_instant { first || concealing || tx.commit.lands() || (tx.unprompted && !live_growing) }
                    else if live_growing { first || concealing || (tx.commit.snaps() && tx.commit != Commit::Unprompted) } else { cut };
                let (old_hidden, old_reflow_turn, old_deferred_or_first_child) = match old {
                    Some(o) => {
                        let old_view = self.tree.old_tree_view(&old_scratch, &undo);
                        let on = old_view.old_node(o);
                        (
                            on.is_some_and(Node::hidden),
                            on.and_then(|n| n.vis.reflow_turn.as_deref().copied()),
                            on.is_some_and(Node::deferred_offscreen)
                                || old_view.old_first_present_child(o).and_then(|c| old_view.old_node(c)).is_some_and(Node::deferred_offscreen),
                        )
                    }
                    None => (false, None, false),
                };
                let hidden_snap = hidden_now || old_hidden;
                let instant_child_enter = parent.is_some_and(|p| self.tree.node(p).instant_changes()) && instant_changes;
                let enters_at_once = cut_for_enter || hidden_snap || instant_child_enter;
                let can_reflow = !tx.commit.lands() && !first && !concealing && !hidden_snap && !self.reduced_motion && !instant_changes;
                let reflow = reflow_motion && can_reflow;
                let turn = reflow_turn.filter(|axes| reflow && old_reflow_turn.is_some_and(|prev| prev != *axes));
                let lands = instant || instant_changes || hidden_snap;
                let layout_instant = lands || row_like || tx.relayout || is_virtual
                    || old_deferred_or_first_child
                    || (!self.tree.aspect_snap.is_empty() && self.tree.aspect_snap.contains(&id));

                let is_implicit = self.tree.is_implicit_static(i);
                let was_unparked_scene = !is_implicit
                    && self.scene.has_parked()
                    && self.scene.is_parked_slot(i as u32)
                    && self.scene.external_slot_id(i as u32) == Some(id);
                if was_unparked_scene {
                    self.unpark_scene_node_cold(&taffy, &old_scratch, &undo, i, parent);
                }
                let mut existing_slot = if is_implicit {
                    None
                } else {
                    let raw = self.scene.slot_raw(i as u32);
                    if raw != rune_motion::SCENE_NONE {
                        Some(raw)
                    } else if let Some(s) = self.scene.slot_of(id) {
                        self.scene.set_external_slot(id, i as u32);
                        Some(s)
                    } else {
                        None
                    }
                };
                if is_implicit {
                    let horiz_stream = in_row == RowLayout::Horizontal
                        && animated_changes && !instant_changes && !tx.commit.lands()
                        && !first && !self.reduced_motion;
                    let frame_instant_ok = (tx.relayout || tx.window_step || (lands && !horiz_stream))
                        && !in_growth;
                    let can_check = !tracing
                        && (enters_at_once || unseen_ids.is_empty() || !unseen_ids.contains(&id))
                        && !parent_slid && top_moved.is_empty() && live_row.is_none()
                        && !ride_trailing && !live_rect && !reflow && !has_shape_builder && !has_above_node
                        && fit_ride == 0.0 && fit_shift == 0.0 && anchor_unchanged
                        && holds.is_empty() && !held.get(i).copied().unwrap_or(false)
                        && !parent_virtual_uses_growth && !parent_virtual_replaced && !time_scaled;
                    if self.try_keep_implicit_static(present::ImplicitStayCtx {
                        taffy: &taffy, old_scratch: &old_scratch, undo: &undo, i, id, parent_id,
                        old, scene_rect, instant, frame_instant_ok, can_check,
                    }) {
                        continue;
                    }
                    existing_slot = self.scene.slot_of(id);
                }
                let was_present = existing_slot.is_some();
                let was_exiting = was_present && self.is_exiting(id);
                let keep_flight = keeps_flights && was_present && !was_exiting && !hidden_snap && !self.reduced_motion;
                if was_present && !was_exiting && !enters_at_once && !unseen_ids.is_empty() {
                    self.reenter_unseen_row(i, &unseen_ids);
                    if self.scene.phase(id) != Some(PresencePhase::Present) { entering_ids.insert(id); }
                }
                if !hidden_now && let Some((key, _)) = &self.tree.node(i).matched {
                    arrivals.push((key.clone(), i, !was_present || was_exiting));
                }
                let mount_whole_now = whole_mounted.get(i).copied().unwrap_or(false);
                if !was_present || was_exiting {
                    if !was_present {
                        if mounted.is_empty() { mounted.resize(cap, false); }
                        mounted[i] = true;
                    }
                    let rides_row = row_like || (in_row == RowLayout::Horizontal && parent.is_some_and(|p| mounted.get(p).copied().unwrap_or(false)));
                    let quiet_row = rides_row
                        && self.tree.node(i).transition().is_none_or(|t| t.insertion == rune_motion::Effect::IDENTITY)
                        && !was_exiting && !self.reduced_motion;
                    let already_initial = enters_at_once || instant_entrances || mount_whole_now || virtual_mount || quiet_row;
                    let enters_unseen = if !already_initial || (tracing && !first) {
                        self.mounts_unseen_at(&mut unseen, self.tree.old_tree_view(&old_scratch, &undo), self.tree.prev_geom(&taffy), apply_geom(&self.tree, &taffy), &delta, i, old)
                    } else { false };
                    let mount = if already_initial || enters_unseen { Mount::Initial } else { Mount::Animated };
                    if tracing && !first && (enters_unseen || instant_child_enter || mount_whole_now) {
                        self.motion.landed.note(id, rune_motion::Intent::TRANSITION | rune_motion::Intent::OPACITY);
                    }
                    let join_edge = reflow && !was_present && !tx.relayout && !has_parent_virtual && !virtual_mount;
                    if !was_present && old.is_none() && mount == Mount::Initial && self.motion.flying.is_empty()
                        && holds.is_empty() && !self.motion.has_retreating_shadows(id) && !self.motion.has_reveal(id) && apply_scratch::is_plain_resting_mount(self.tree.node(i))
                        && !(reflow && !tx.relayout && !has_parent_virtual && in_flow && apply_scratch::precedes_reflowing_sibling(&self.tree, apply_geom(&self.tree, &taffy), i, &self.scene))
                    {
                        let rv = if fit_ride != 0.0 && rides_y.get(i).copied().unwrap_or(false) { fit_ride } else { 0.0 };
                        let n = self.tree.node(i);
                        let can_implicit = !tracing
                            && !join_edge
                            && !reflow
                            && !live_rect
                            && !ride_trailing
                            && rv == 0.0
                            && n.matched.is_none()
                            && !n.geom_flags.is_exiting()
                            && n.transition().is_none()
                            && !parent_virtual_uses_growth
                            && !n.geom_flags.has_local_override()
                            && !has_above_node
                            && n.time_scale == 1.0
                            && !self.scene.store().has_node_tracks(id);
                        if can_implicit {
                            self.scene.clear_transition_motion(id);
                            self.scene.clear_transition_opacity_motion(id);
                            self.scene.clear_external_slot(i as u32);
                            self.tree.set_implicit_static(i, true);
                            self.tree.mark_implicit_unpresented(i, scene_present_gen, all_new_implicit);
                            if parent_slid { slid[i] = true; }
                            continue;
                        }
                        if let Some(p) = parent && self.tree.is_implicit_static(p) {
                            scene_access::ensure_scene_mounted_in_apply(
                                &mut self.tree, &mut self.scene, &taffy, &old_scratch, &undo, p, true,
                            );
                        }
                        apply_scratch::mount_resting_child(&mut self.scene, &mut parent_slots, &self.tree, i, scene_rect, fit_ride, &rides_y, self.commit.defaults.default_transition);
                        if join_edge { self.join_reflow_edge(&taffy, &old_scratch, &undo, i); }
                        if parent_slid { slid[i] = true; }
                        continue;
                    }
                    if let Some(p) = parent && self.tree.is_implicit_static(p) {
                        scene_access::ensure_scene_mounted_in_apply(
                            &mut self.tree, &mut self.scene, &taffy, &old_scratch, &undo, p, true,
                        );
                    }
                    self.mount_animated_node_cold(i, parent_id, scene_rect, was_exiting, mount);
                    if join_edge { self.join_reflow_edge(&taffy, &old_scratch, &undo, i); }
                    if self.scene.phase(id) != Some(PresencePhase::Present) { entering_ids.insert(id); }
                } else if tx.commit.lands() {
                    self.scene.enter_now(id);
                } else if was_unparked_scene
                    && !enters_at_once && !instant_entrances && !mount_whole_now && !virtual_mount
                    && !self.mounts_unseen_at(&mut unseen, self.tree.old_tree_view(&old_scratch, &undo), self.tree.prev_geom(&taffy), apply_geom(&self.tree, &taffy), &delta, i, old)
                {
                    exits::sync_default_exit_transition(&mut self.scene, self.tree.node(i), self.commit.defaults.default_transition); self.scene.reenter(id);
                    if self.scene.phase(id) != Some(PresencePhase::Present) { entering_ids.insert(id); }
                }
                if self.tree.first_present_child(i).is_some()
                    && let Some(slot) = existing_slot.or_else(|| self.scene.slot_of(id))
                {
                    apply_scratch::push_parent_slot_if_needed(&mut parent_slots, &self.tree, i, slot);
                }
                self.scene.set_ride_trailing(id, ride_trailing);
                let rides_i = rides_y.get(i).copied().unwrap_or(false);
                if fit_ride != 0.0 || !anchor_unchanged { self.scene.set_ride_vertical(id, if rides_i { fit_ride } else { 0.0 }); }
                if rides_i && flying_idx.contains(id) { self.shift_flying_ride_cold(id, parent, &parent_dh, fit_ride); }
                let (mut row_jump, mut reorder_jump) = (0.0, 0.0);
                if was_present && !was_exiting && !lands && flying_idx.contains(id) && landing.contains(&id) {
                    landed |= self.maybe_land_flight_cold(id, parent, node_local, &slid, &mut flying_idx, tracing);
                }
                let mut land_reflow = !can_reflow || !was_present || was_exiting;
                if was_present {
                    self.apply_present_node(present::PresentNodeCtx {
                        unseen: &mut unseen, taffy: &taffy, old_scratch: &old_scratch, undo: &undo,
                        delta: &delta, tx, flying_idx: &flying_idx, departing_glides,
                        held: &held, unkeyed_snap: &unkeyed_snap, growth_shifted: &growth_shifted,
                        slid: &mut slid, top_moved: &mut top_moved, parent_dh: &mut parent_dh,
                        cap, root_slot, i, id, parent, old, old_drawn, node_local, scene_rect,
                        live_row, shift, in_row, frame_motion, turn, lead, spring_l, anim_l, fit_ride,
                        was_exiting, was_unparked_scene, in_growth, parent_uses_growth, is_virtual,
                        in_flow, instant, first, concealing, tracing, instant_changes,
                        animated_changes, width_leads, hidden_snap, lands, layout_instant,
                        keeps_flights, keep_flight, reflow, riding, rides_i, rides_bottom,
                        parent_slid, live_rect, has_above_node, has_text, has_live_opacity,
                        unfroze: !unfroze_ids.is_empty() && unfroze_ids.contains(&id),
                        land_reflow: &mut land_reflow, row_jump: &mut row_jump,
                        reorder_jump: &mut reorder_jump,
                    });
                }
                if old.is_some_and(|o| {
                    let old_view = self.tree.old_tree_view(&old_scratch, &undo);
                    old_view.old_node(o).is_some_and(|on| on.vis.origin != self.tree.node(i).vis.origin)
                }) {
                    exits::cancel_origin_springs(&mut self.scene, id);
                }
                let rest_base_quiet = (lands && !riding) || hidden_snap || !was_present || was_exiting;
                let transform_quiet = rest_base_quiet && (!reflow || !was_present || was_exiting);
                if has_shape_builder {
                    let snap = land_reflow && (reflow || self.scene.store().is_reflowing(id, P_SHAPE_MIX));
                    self.retarget_shape_old(i, &old_scratch, &undo, old, transform_quiet || snap, keep_flight && !land_reflow);
                }
                let rest_quiet = rest_base_quiet || self.reduced_motion;
                if parent_slid { slid[i] = true; }
                let (sequence_rest, sequence_playing) = self.apply_node_offset_at(
                    apply_scratch::OffsetApply {
                        id, idx: i, node_count: cap, tracing, first, was_present, was_exiting,
                        riding, transform_quiet, rest_base_quiet, row_jump, reorder_jump, turn, spring_l, anim_l,
                    },
                    &holds,
                    &mut slid,
                );
                let fade = {
                    let Self { tree, scene, reduced_motion, .. } = self;
                    let n = tree.node(i);
                    let group_quiet = rest_quiet && !(n.opacity_in_unprompted && n.opacity_motion().is_some() && tx.commit == Commit::Unprompted && !first && !concealing && !instant_changes && !hidden_snap && was_present && !was_exiting && !*reduced_motion);
                    set_group_rest(scene, id, n.vis.group_opacity, n.opacity_motion(), spring_l, group_quiet, keep_flight)
                };
                if self.tree.node(i).group_fade() != fade {
                    self.tree.node_mut(i).set_group_fade(fade);
                }
                let prev_scale_track = old.map_or_else(
                    || was_present && self.scene.store().has(id, P_SCALE),
                    |o| self.tree.old_tree_view(&old_scratch, &undo).old_node(o).is_some_and(Node::scale_track),
                );
                let tracked = static_scale != 1.0 || prev_scale_track;
                if self.tree.node(i).scale_track() != tracked {
                    self.tree.node_mut(i).set_scale_track(tracked);
                }
                summary.set_scale_track(i, tracked);
                if tracked {
                    self.apply_scale_track_cold(i, static_scale, transform_quiet, spring_l);
                }
                let rot = self.tree.node(i).vis.rotate + sequence_rest.map_or(0.0, |b| b.rotate);
                if (!sequence_playing && (rot != 0.0 || (was_present && self.scene.store().has(id, prop::ROTATION))))
                    || rotate_y != 0.0 || rotate_x != 0.0
                    || (was_present && (self.scene.store().has(id, P_ROTATE_Y) || self.scene.store().has(id, P_ROTATE_X)))
                {
                    self.apply_rotations_cold(i, rot, sequence_playing, was_present, rest_base_quiet, spring_l);
                }
                self.apply_visual_channels(channels::VisualChannelCtx {
                    unseen: &mut unseen, taffy: &taffy, old_scratch: &old_scratch, undo: &undo, delta: &delta,
                    i, old, id, was_present, instant, riding, hidden_snap,
                    mount_whole_enter: mount_whole_now && (!was_present || was_exiting),
                    first, concealing, keeps_flights, reflow, time_scaled, now,
                    spring_l, spring_c, spring_tc, tx_commit: tx.commit, tx_unprompted: tx.unprompted,
                });
            }
        }

        let mut flights_may_have_changed = !arrivals.is_empty() || self.motion.has_matched();
        if flights_may_have_changed {
            self.match_elements_cold(&taffy, &old_scratch, &undo, &arrivals, tx, instant, old_fit_offset);
        }
        arrivals.clear();
        if self.motion.launches().pending() && self.prepare_launch_text_layouts_tree(&mut taffy) {
            self.launch_elements_cold(&taffy, &old_scratch, &undo, tx, instant, now, tracing);
            flights_may_have_changed = true;
        }
        if flights_may_have_changed && (any_gone || self.tree.has_exiting()) {
            flying_idx.rebuild(&self.motion.flying);
        }

        // Scroll viewports: a new sticky viewport opens at the end.
        if !summary.scroll.is_empty() { scan::sync_scroll_viewports(&mut self.scroll.scrolls, &self.tree, &summary.scroll, &summary.growth, &concealed, self.viewport, tx); }
        if self.pointer.touch_scroll().is_some() {
            self.clear_hidden_touch_scroll_cold(&summary.scroll);
        }

        live_by_id.clear();
        unseen_ids.clear();
        parent_slots.clear();
        whole_mounted.clear();
        scratch.old_tree = old_scratch;
        (scratch.concealed, scratch.arrivals, scratch.mounted, scratch.unseen_ids, scratch.parent_slots) = (concealed, arrivals, mounted, unseen_ids, parent_slots);
        (scratch.slid, scratch.top_moved, scratch.rides_y, scratch.parent_dh, scratch.whole_mounted) = (slid, top_moved, rides_y, parent_dh, whole_mounted);
        scratch.unseen = unseen.into_scratch();
        (scratch.held, scratch.unkeyed_snap, scratch.has_revealed, scratch.live_by_id) = (held, unkeyed_snap, next_has_revealed, live_by_id);
        self.finalize_apply(app, tx, finalize::FinalizeApply {
            kind, taffy, delta, undo, commit_phase, probe_tree, titlebar, memo_flattened, reused_count,
            above_fit_styles, root_authored_height, carried_non_reused, retained_rebuilt,
            retained_region_reads, eager_scroll_culls,
            #[cfg(debug_assertions)] retained_snapshots,
            rebound_press, scratch, summary, first, instant, tracing, prev_summary_valid, any_gone,
            drew_nothing, exit_parents, time_scaled, time_scales, landed, flying_idx,
        })
    }
}
