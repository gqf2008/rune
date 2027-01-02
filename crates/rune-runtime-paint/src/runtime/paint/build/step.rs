//! Outlined per-node style/scale resolution and emit/finish stages of `RuntimeCore::build`,
//! keeping the main paint loop function compact so fat LTO and `wasm-opt` do not produce a single
//! oversized launch-time function in `main`.

use super::*;

pub(super) struct NodeStyleScale {
    pub pmod_turn: u32,
    pub mark: u32,
    pub group_hidden: bool,
    pub base_opacity: f32,
    pub hover_owner: bool,
    pub group: f32,
    pub pressed: f32,
    pub press_to: Option<Color>,
    pub clip: [f32; 4],
    pub fade: [f32; 4],
    pub fade_origin: [f32; 4],
    pub rounded: Option<([f32; 4], [f32; 4])>,
    pub base_own: f32,
    pub has_loop: bool,
    pub lnow: f64,
    pub loop_value: Option<f32>,
    pub loop_held: bool,
    pub loop_still: bool,
    pub effective_opacity: f32,
    pub hit_opacity: f32,
    pub dissolve: bool,
    pub additive_parent: bool,
    pub paint_own: f32,
    pub size_frac: [Option<f32>; 2],
    pub row_h: f32,
    pub shape_size: [f32; 2],
    pub cycle_iso: bool,
    pub has_children: bool,
    pub isolate: bool,
    pub press_k: f32,
    pub press_xy: Option<[f32; 2]>,
    pub own_rotate_x: f32,
    pub own_rotate_y: f32,
    pub own_has_3d: bool,
    pub gpu_presence_k: Option<f32>,
    pub own_scale_moving: bool,
    pub own_sc: f32,
    pub sc: f32,
    pub scale_motion: ScaleMotion,
    pub screen_box: bool,
    pub screen_text: bool,
    pub screen_cancel: bool,
    pub scale_lands_at_one: bool,
    pub p_scale_tracked: bool,
    pub scale_target: f32,
    pub press_off_by: [f32; 2],
    pub hit_press_off: [f32; 2],
    pub vis_origin: Option<[f32; 2]>,
    pub centre_to: [f32; 2],
    pub anchor: [f32; 2],
    pub anchor_to: [f32; 2],
    pub press_anchor: [f32; 2],
    pub blur: f32,
    pub filter_margin: f32,
}

pub(super) struct EmitNodeCtx<'a> {
    pub i: usize,
    pub node_id: NodeId,
    pub n_nodes: usize,
    pub next: Option<usize>,
    pub s: f32,
    pub now: f64,
    pub p: &'a rune_motion::Presented,
    pub pinh: &'a Inh,
    pub pinh_clips: ([f32; 4], [f32; 4]),
    pub pcold_buf: Option<InhCold>,
    pub parent_cold: u32,
    pub parent_clip_id: u16,
    pub st: NodeStyleScale,
    pub r: [f32; 4],
    pub r_exact: [f32; 4],
    pub r_paint_exact: [f32; 4],
    pub raw_edges: [f32; 4],
    pub rect_pt: [f32; 4],
    pub node_vp: [f32; 4],
    pub pivot_y_px: Option<f32>,
    pub exact_anchor: Option<[f64; 2]>,
    pub pc_growth_bottom: Option<f32>,
    pub hairline_alpha: f32,
    pub unclamped_r3: f32,
    pub kids_fade: f32,
    pub flight_dest: Option<crate::runtime::motion::tracks::FlightDest>,
    pub cover: Option<(f32, [f32; 2])>,
    pub counter_slide_parent: Option<usize>,
    pub snap_rest: Option<pixel_snap::Parent>,
    pub off_d_rest: [f32; 2],
    pub snap_layer: u32,
    pub has_loops: bool,
    pub is_snapshot: bool,
    pub is_flight: bool,
    pub raised: bool,
    pub snaps: bool,
    pub can_snap: bool,
    pub snap_disabled: bool,
    pub opens_snap_layer: bool,
    pub steps: bool,
    pub unscaled: bool,
    pub gliding: bool,
    pub pos_gliding: bool,
    pub own_offset_snapped: bool,
    pub no_off_snap: bool,
    pub marquee_snap: bool,
    pub default_ring: Option<usize>,
    pub paint_state_hash: u64,
    pub video_clock: finish::VideoClock,
    pub sel_ranges: &'a [(usize, usize, usize)],
    pub mark_ranges: &'a [(usize, usize, usize)],
    pub sel_lookup: paint_content::SelRanges<'a>,
    pub slide_outer: &'a mut Option<(usize, [f32; 4], [f32; 4])>,
    pub ambient: &'a mut Option<f64>,
    pub layers: &'a mut Vec<(usize, usize, usize)>,
    pub active_cache: &'a mut Option<ActiveCache>,
    pub video_signature: &'a mut u64,
    pub glyph_count: &'a mut usize,
}

pub(super) trait BuildStepExt {
    #[allow(clippy::too_many_arguments)]
    fn resolve_node_style_scale(
        &mut self,
        i: usize,
        next: Option<usize>,
        s: f32,
        p: &rune_motion::Presented,
        pinh: &mut Inh,
        pinh_paint_clip: [f32; 4],
        pcold_buf: &mut Option<InhCold>,
        flags: (bool, bool, bool, bool),
        has_static_scales: &mut bool,
    ) -> NodeStyleScale;

    fn emit_and_finish_node(&mut self, ctx: EmitNodeCtx<'_>);
}

impl BuildStepExt for RuntimeCore {
    #[inline(never)]
    fn resolve_node_style_scale(
        &mut self,
        i: usize,
        next: Option<usize>,
        s: f32,
        p: &rune_motion::Presented,
        pinh: &mut Inh,
        pinh_paint_clip: [f32; 4],
        pcold_buf: &mut Option<InhCold>,
        (has_loops, is_cpu, is_snapshot, is_flight): (bool, bool, bool, bool),
        has_static_scales: &mut bool,
    ) -> NodeStyleScale {
        let pmod = *self.paint.inh_mod_of(pinh);
        let n = self.tree.node(i);
        let vc = n.vis.cold.get();
        let vr = vc.and_then(|c| c.rare.get());
        let vre = vr.and_then(|r| r.extra.get());
        let mark = match vre.map_or(0, |e| e.mark) { 0 => pmod.mark, m => m };
        let mut own = p.opacity;
        // An actively running presence entrance (not delayed or frozen) takes hits at its
        // pre-entrance opacity from frame 0, while visual paint still fades from 0.
        let entering_own = if p.phase == rune_motion::Phase::Entering { cold::entering_hit_opacity_cold(&self.scene, n, own) } else { own };
        let g_hov = group_factor(&self.scene, self.kbd.focus.keyboard(), self.kbd.focus.path(), n, 1.0);
        let g_now = group_factor(&self.scene, self.kbd.focus.keyboard(), self.kbd.focus.path(), n, group_lit(&self.scene, n, pmod.group));
        let mut hit_own = entering_own * g_hov;
        own *= g_now;
        let pcold_in = pcold_buf.as_ref().unwrap_or_else(|| self.paint.inh_cold_of(pinh));
        let group_hidden = pcold_in.group_hidden || g_now < g_hov;
        let base_opacity = (own * pinh.opacity).clamp(0.0, 1.0);
        let hover_owner = n.vis.tracks_hover_paint() || n.vis_flags.hover_group();
        let group = if hover_owner {
            self.scene_get(n.id, P_HOVER).unwrap_or(0.0).clamp(0.0, 1.0)
        } else {
            pmod.group
        };
        let (pressed, press_to) = match vre.and_then(|e| e.press_color) {
            Some(c) => (self.scene_get(n.id, P_PRESS).unwrap_or(0.0).clamp(0.0, 1.0), Some(c)),
            None => (pcold_in.pressed, pcold_in.press_to),
        };
        let (clip, fade) = (pinh_paint_clip, pcold_in.paint_fade);
        let fade_origin = pcold_in.paint_fade_origin;
        let rounded = pcold_in.rounded;
        // Loops and reveals run on the node's clock (`El::time_scale`).
        let base_own = own;
        let motion_cold::NodeLoopSample {
            has_loop,
            lnow,
            loop_value,
            loop_held,
            loop_still,
            loop_scale,
            own_loop_scaling,
        } = if has_loops
            && let Some(track) = self.motion.loop_track(n.id)
        {
            motion_cold::sample_node_loop_cold(track, &self.scene, n, self.clock, self.reduced_motion, &mut own, &mut hit_own)
        } else {
            motion_cold::NodeLoopSample::none(self.t, self.reduced_motion)
        };
        let effective_opacity = (own * pinh.opacity).clamp(0.0, 1.0);
        let hit_opacity = (hit_own * pmod.hit_opacity).clamp(0.0, 1.0);
        let dissolve = self.tree.has_dissolve && self.paint.dissolve_scratch[i];
        let additive_parent = self.tree.has_dissolve && n.parent().is_some_and(|p| self.paint.dissolve_scratch[p]);
        // `El::layer_opacity` fades paint only; hit testing and `ElementInfo::opacity` keep
        // `own` (`ElementInfo::layer_opacity` reports the composed static fade separately).
        let paint_own = own * vr.map_or(1.0, |r| r.layer_opacity);
        let size_frac = pose::size_frac(&self.scene, n);
        let row_h = self.paint.row_h_at(i);
        let shape_size = [
            p.rect.w.max(0.0) * size_frac[0].unwrap_or(1.0),
            if row_h >= 0.0 { row_h.max(0.0) } else { p.rect.h.max(0.0) }
                * size_frac[1].unwrap_or(1.0),
        ];
        // A fading node with children, or a shape whose pieces overlap, takes its opacity
        // once as a layer rather than each primitive taking it over the ones beneath. So
        // does a layer opacity over two paints of the node's own (a label on its fill).
        let cycle_iso = paint_keep::cycle::cycle_isolates(n, loop_held, loop_value);
        let has_children = next.is_some_and(|j| self.tree.node(j).parent() == Some(i));
        let isolate = effective_opacity > 0.001 && (p.blur > 0.0 || dissolve || additive_parent
            || (paint_own > 0.001 && (paint_own < 1.0 || cycle_iso) && (has_children || cold::faded_leaf_isolates_cold(self, n, shape_size, s))));
        let nt = self.node_target(i);
        let (press_k, state_scale_end, state_scale_anim) = pose::interaction_scales(&self.scene, n, nt);
        let press_xy = presented_press_scale_xy(&self.scene, n, nt);
        let (press_off, press_target, own_press_by) = if n.handlers.get().is_some_and(|h| h.press_offset.is_some()) { cold::resolve_press_offset_cold(&self.scene, n.id) } else { ([0.0; 2], [0.0; 2], [0.0; 2]) };
        let xy_uniform = n.vis.uniform_scale_xy();
        let static_k = (if n.scale_track() { self.scene_get(n.id, P_SCALE).unwrap_or(n.static_scale) } else { n.static_scale }) * xy_uniform;
        let own_sc_rest = p.transform.scale.x * press_k * loop_scale.unwrap_or(1.0);
        let own_sc = own_sc_rest * static_k;
        // An `El::scale` or `El::live_scale` an app drives from a slider, wheel or pinch
        // counts as moving until it holds still, then rasterizes crisp at its resting scale.
        // When Rune's own `P_SCALE` track drives the scale (without `live_scale`), the target
        // is known ahead of time: record `Still(target)` while it animates so the landing frame
        // rests immediately without starting a `STATIC_SCALE_SETTLE` tail.
        let has_live_scale = n.live.iter().any(|b| b.property == crate::live::Property::Scale);
        let tracked_scale = if has_live_scale { static_k * p.transform.scale.x } else { static_k };
        let store = self.scene.store();
        let p_scale_anim = n.scale_track() && store.is_animating(n.id, P_SCALE);
        let (p_scale_target, scale_settling) = if p_scale_anim || tracked_scale != 1.0 || has_live_scale || *has_static_scales {
            cold::update_scale_settling_cold(&mut self.paint, &self.scene, n.id, (p_scale_anim, has_live_scale, tracked_scale, xy_uniform, self.t, self.settled), has_static_scales)
        } else { (None, false) };
        let own_scale_anim = state_scale_anim || p_scale_anim || own_loop_scaling;
        let presence_anim = store.is_animating(n.id, prop::PRESENCE);
        let presence_scales = presence_anim && self.scene.presence_scales(n.id);
        let prop_scale_anim = store.is_animating(n.id, prop::SCALE);
        let (own_rotate_x, own_rotate_y) = (presented_rotate_x(&self.scene, n), presented_rotate_y(&self.scene, n));
        let own_has_3d = own_rotate_x != 0.0 || own_rotate_y != 0.0 || n.vis.has_transform_3d();
        let other_scale_active = prop_scale_anim || own_scale_anim || scale_settling || has_live_scale
            || (static_k - 1.0).abs() > 1e-5 || (press_k - 1.0).abs() > 1e-5 || press_xy.is_some() || loop_scale.is_some();
        let pcold_sc = pcold_buf.as_ref().unwrap_or_else(|| self.paint.inh_cold_of(pinh));
        let gpu_presence_k = if presence_scales && !other_scale_active && !is_cpu && !is_snapshot && isolate && has_children {
            crate::runtime::turn::gpu_presence_scale_tree(
                &self.tree, i, p, pinh, pcold_sc, is_cpu, is_snapshot,
                isolate, has_children, presence_scales, other_scale_active, dissolve, additive_parent, is_flight, own_has_3d,
            )
        } else {
            None
        };
        let (own_sc_rest, own_sc, cpu_presence_scales, cpu_pres_scale) = if gpu_presence_k.is_some() {
            (1.0, 1.0, false, 1.0)
        } else {
            (own_sc_rest, own_sc, presence_scales, p.transform.scale.x)
        };
        let scale_animating = prop_scale_anim || cpu_presence_scales || own_scale_anim;
        let own_scale_moving = cpu_presence_scales || own_scale_anim;
        let own_scale_lands_at_one = pose::own_scale_lands_at_one(
            store, n.id, p.phase, own_loop_scaling, scale_settling, state_scale_end,
            p_scale_target.unwrap_or(static_k), loop_scale, cpu_presence_scales, prop_scale_anim, cpu_pres_scale,
        );
        let own_motion = if !has_live_scale && (scale_animating || scale_settling) {
            ScaleMotion::Moving
        } else if has_live_scale && (scale_settling || scale_animating) {
            ScaleMotion::Live
        } else {
            ScaleMotion::Still
        };
        let (screen_fit, own_sc, sc, scale_motion) = pose::resolve_screen_scale(
            n, n.vis.resolve_screen_units(pcold_sc.screen_units), is_flight, pmod.scale, own_sc, pinh.scale_motion.max(own_motion), own_motion,
        );
        let (screen_box, screen_text, screen_cancel) = (screen_fit == pose::ScreenFit::Box, screen_fit == pose::ScreenFit::Text, screen_fit != pose::ScreenFit::Scaled);
        let scale_lands_at_one = match screen_fit {
            pose::ScreenFit::Text => true,
            pose::ScreenFit::Box => own_scale_lands_at_one,
            pose::ScreenFit::Scaled => pcold_sc.scale_lands_at_one && own_scale_lands_at_one,
        };
        let p_scale_tracked = match screen_fit {
            pose::ScreenFit::Scaled => !has_live_scale && pinh.scale_motion != ScaleMotion::Live && (p_scale_target.is_some() || pinh.scale_tracked()),
            pose::ScreenFit::Box => !has_live_scale && p_scale_target.is_some(),
            pose::ScreenFit::Text => false,
        };
        let scale_target = if p_scale_tracked { (if screen_box { 1.0 } else { pcold_sc.scale_target }) * own_sc_rest * p_scale_target.unwrap_or(static_k) } else { sc };
        let press_off_by = [pcold_sc.press_off_by[0] + own_press_by[0], pcold_sc.press_off_by[1] + own_press_by[1]];
        let (in_anchor, in_anchor_to, in_blur) = (pcold_sc.anchor, pcold_sc.anchor_to, pcold_sc.blur);
        let hit_press_off = [press_off[0] * pmod.scale, press_off[1] * pmod.scale];
        if press_off != [0.0; 2] {
            pinh.dx += press_off[0];
            pinh.dy += press_off[1];
        }
        if press_target != [0.0; 2] {
            pinh.set_snap_shifted(true);
        }
        let vis_origin = vr.and_then(|r| r.origin);
        let pivot = match vis_origin {
            Some([ox, oy]) => [p.rect.x + ox * p.rect.w, p.rect.y + oy * p.rect.h],
            None => [p.anchor.x, p.anchor.y],
        };
        let centre = [pivot[0] + pinh.dx, pivot[1] + pinh.dy];
        let centre_to = [in_anchor_to[0] + (centre[0] - in_anchor[0]) * pmod.scale,
            in_anchor_to[1] + (centre[1] - in_anchor[1]) * pmod.scale];
        let (anchor, anchor_to) = if screen_box { cold::rebase_screen_box_cold(&mut self.paint, pinh, pcold_buf, centre, centre_to, sc) } else if (own_sc - 1.0).abs() > 1e-5 { (centre, centre_to) } else { (in_anchor, in_anchor_to) };
        // A pressed element still hits at its resting size, so a press near its edge stays inside.
        let press_anchor = centre_to;
        let blur = in_blur + p.blur * sc;
        // An effect slot's, text stroke/shadow/line-fill's or outer box-shadow's bleed can reach into view.
        let text_bleed = n.text_spec().map_or(0.0, TextSpec::paint_bleed_pt);
        let shadow_margin = self.shadow_bleed_px(n.id, vr.map_or(&[][..], |r| &r.shadows[..]), 1.5, false, sc * s);
        let mb_margin = if !self.reduced_motion && (vc.is_some() || n.cold.get().is_some()) {
            motion_cold::motion_blur_margin_cold(n, sc, s)
        } else {
            0.0
        };
        let filter_margin = blur * s * 3.0 + shadow_margin + mb_margin + (vre.and_then(|e| e.effect).map_or(0.0, |e| e.bleed) + text_bleed) * sc * s;

        NodeStyleScale {
            pmod_turn: pmod.turn, mark, group_hidden, base_opacity, hover_owner, group, pressed, press_to,
            clip, fade, fade_origin, rounded, base_own, has_loop, lnow, loop_value, loop_held, loop_still,
            effective_opacity, hit_opacity, dissolve, additive_parent, paint_own, size_frac, row_h, shape_size,
            cycle_iso, has_children, isolate, press_k, press_xy, own_rotate_x, own_rotate_y, own_has_3d,
            gpu_presence_k, own_scale_moving, own_sc, sc, scale_motion, screen_box, screen_text, screen_cancel,
            scale_lands_at_one, p_scale_tracked, scale_target, press_off_by, hit_press_off, vis_origin,
            centre_to, anchor, anchor_to, press_anchor, blur, filter_margin,
        }
    }

    #[inline(never)]
    fn emit_and_finish_node(&mut self, ctx: EmitNodeCtx<'_>) {
        let EmitNodeCtx {
            i, node_id, n_nodes, next, s, now, p, pinh, mut pinh_clips, mut pcold_buf,
            parent_cold, parent_clip_id, st, r, r_exact, r_paint_exact, raw_edges, rect_pt,
            node_vp, pivot_y_px, exact_anchor, pc_growth_bottom, hairline_alpha, unclamped_r3,
            kids_fade, flight_dest, cover, counter_slide_parent, snap_rest, off_d_rest, snap_layer,
            has_loops, is_snapshot, is_flight, raised, snaps, can_snap, snap_disabled,
            opens_snap_layer, steps, unscaled, gliding, pos_gliding, own_offset_snapped,
            no_off_snap, marquee_snap, default_ring, paint_state_hash, video_clock, sel_ranges,
            mark_ranges, sel_lookup, slide_outer, ambient, layers, active_cache, video_signature,
            glyph_count,
        } = ctx;
        let NodeStyleScale {
            mark, group_hidden, base_opacity, hover_owner, group, pressed, press_to,
            mut clip, mut fade, mut fade_origin, mut rounded, base_own, has_loop, lnow,
            loop_value, loop_held, loop_still, effective_opacity, hit_opacity, dissolve,
            additive_parent, paint_own, shape_size, cycle_iso, mut isolate, press_k, press_xy,
            own_rotate_x, own_rotate_y, own_has_3d, gpu_presence_k, own_scale_moving, sc,
            scale_motion, screen_text, scale_lands_at_one, p_scale_tracked, scale_target,
            press_off_by, hit_press_off, centre_to, anchor, anchor_to, press_anchor, blur,
            filter_margin, ..
        } = st;
        let (w, h) = ((r[2] - r[0]).max(0.0), (r[3] - r[1]).max(0.0));
        // `El::rotate`: this subtree draws into a layer turned about its origin.
        // The layer takes the clips from above; the node's own clips apply inside, upright.
        let n = self.tree.node(i);
        let own_turn = if gpu_presence_k.is_some() || p.transform.rotate != 0.0 || own_has_3d || press_xy.is_some() || n.vis.has_layer_affine() {
            cold::resolve_own_turn_cold(n, p, (flight_dest, gpu_presence_k, own_rotate_x, own_rotate_y, press_xy), (rect_pt, centre_to, pivot_y_px, sc, s))
        } else { None };
        let row_mask = self.paint.row_mask_at(i);
        let slow_paths::TurnBuildResult { node_turn, turn_index, direct_shape_turn, turned_layer_idx } = if self.paint.inh_mod_of(pinh).turn == 0 && own_turn.is_none() {
            slow_paths::TurnBuildResult::NONE
        } else {
            cold::apply_node_turn_wrapper_cold(self, cold::TurnNodeArgs { i, next, p, pinh, rect_s: (r, w, h, s), own_turn, gpu_presence_k, row_mask, hairline_alpha, default_ring, effective_opacity, paint_own, is_flight }, &mut pinh_clips, &mut pcold_buf, (&mut clip, &mut fade, &mut fade_origin, &mut rounded, &mut isolate), layers)
        };
        // Where the node shows on screen, upright: the turned box's bounds.
        let mut screen_r = [r_exact[0], r_exact[1], r_exact[2].max(r_exact[0]), r_exact[3].max(r_exact[1])];
        if let Some(t) = node_turn { screen_r = t.bbox(screen_r); }
        self.paint.drawn[i] = [screen_r[0] / s, screen_r[1] / s, (screen_r[2] - screen_r[0]) / s, (screen_r[3] - screen_r[1]) / s];
        // Record the enclosing spatial scope before `paint_content` so `drawn_box` (used by
        // `link_fx` -> `link_at`) maps content-local `drawn[i]` into window points during paint.
        let cur_sid = self.paint.spatial.cur_sid();
        if cur_sid != 0 && !self.paint.spatial.needs_retry { self.paint.spatial.record_node_sid(i, n_nodes, cur_sid); }
        if cover.is_none() { self.paint.set_drawn_scale(i, sc, n_nodes); }
        let radii = p.radius.0.map(|v| v * sc * s);

        let mut growth_bottom = pc_growth_bottom;
        let mixed_mask_fade = if !p.mask.is_none() || row_mask >= 0.0 {
            self.apply_node_mask_and_row_fade(i, p, r, sc * s, row_mask, &mut growth_bottom, (&mut clip, &mut fade, &mut fade_origin))
        } else { None };
        let m = filter_margin + 2.0;
        let n = self.tree.node(i);
        let vis_r = paint_content::clip::expand_text_line_layout_x(n, self.tree.geom(&self.commit.layout).inset(n), screen_r, sc, s);
        let eff_vp = node_vp;
        let visible = match node_turn {
            None => {
                let vis_clip = if pinh.in_cache() { intersect(pinh_clips.0, clip) } else { clip };
                // Under a clip with no area nothing draws, however near its edge.
                vis_clip[2] > vis_clip[0] && vis_clip[3] > vis_clip[1]
                    && vis_r[2] >= vis_clip[0].max(eff_vp[0]) - m
                    && vis_r[0] <= vis_clip[2].min(eff_vp[2]) + m
                    && vis_r[3] >= vis_clip[1].max(eff_vp[1]) - m
                    && vis_r[1] <= vis_clip[3].min(eff_vp[3]) + m
            }
            Some(t) => motion_cold::turned_node_visible_cold(t, direct_shape_turn.is_some(), pinh_clips.0, clip, r, screen_r, node_vp, m),
        };
        self.paint.seen.set(i, visible);

        // A loop at its brightest under one 8-bit step can't be seen: let it sleep.
        let loop_vis = if has_loops || n.looping.is_some() || node_turn.is_some() {
            cold::eval_loop_visibility_and_wake_cold(self, &cold::LoopWakeArgs { i, node_id, flags: [has_loops, has_loop, loop_held, direct_shape_turn.is_some()], counter_slide_parent, r, clip, pinh_clip: pinh_clips.0, node_vp, filter_margin, s, base_opacity, lnow, now, node_turn }, slide_outer, ambient)
        } else {
            clip[2] > clip[0] && clip[3] > clip[1] && r[2] > clip[0].max(node_vp[0] - filter_margin) && r[0] < clip[2].min(node_vp[2] + filter_margin) && r[3] > clip[1].max(node_vp[1] - filter_margin) && r[1] < clip[3].min(node_vp[3] + filter_margin)
        };
        let layers::LayerScope {
            o, skip_paint, in_cache, open_cache, blur_hole, effect_emitted, glyphs_clear,
            mut hit_clip, hit_fade, hit_origin, primitive_start, surface_start, own_round, layer_round,
        } = self.open_node_layers(layers::NodeLayers {
            i, s, now, p, pinh, pinh_clips, pcold_buf: pcold_buf.as_ref(), r, r_exact: r_paint_exact, radii, w, h, sc,
            scale_target: p_scale_tracked.then_some(scale_target),
            m, base_own, base_opacity, effective_opacity, paint_own, loop_value, loop_vis, hairline_alpha, mark, visible, dissolve,
            additive_parent, is_flight, allow_cache: !is_snapshot, own_turn, gpu_presence_k, turned_layer_idx,
            node_turn: node_turn.as_ref(), next, scale_motion, vp: node_vp, paint_state_hash, glyph_count: *glyph_count,
            clip: &mut clip, fade: &mut fade, fade_origin: &mut fade_origin, rounded: &mut rounded,
            isolate: &mut isolate, mixed_mask_fade: mixed_mask_fade.as_ref(), layers, active_cache,
        });
        if row_mask >= 0.0 { hit_clip[3] = hit_clip[3].min(r[3]); }
        let first_instance = self.instances.len();
        // Native input readiness follows focus, not entrance opacity. An input
        // mounting at opacity zero still needs its IME area in this frame.
        let input_caret = if self.tree.node(i).input.is_some() || self.tree.node(i).ime_cursor() {
            self.resolve_node_ime_caret_cold(i, r, sc, s, now, gliding, node_turn)
        } else {
            None
        };
        let n = self.tree.node(i);
        let paint_visible = clip[2] > clip[0] && clip[3] > clip[1] && if in_cache {
            motion_cold::in_cache_paint_visible_cold(n, self.tree.geom(&self.commit.layout).inset(n), r, w, h, sc, s, clip, filter_margin, direct_shape_turn)
        } else {
            visible
        };
        let painted = !skip_paint && effective_opacity > 0.001 && o > 0.001 && paint_visible;
        let loop_drawn = has_loop && (((visible || loop_vis) && (base_opacity >= 1.0 / 255.0 || painted)) || in_cache || self.paint.keep.or_init().cycles.open_slide_owns(i));
        if loop_drawn && !loop_still { self.paint.keep.or_insert().cycles.note_drawn_loop(i); }
        if painted && (n.looping.is_some() || loop_value.is_some()) { self.paint.fast.or_insert().had_painted_loop = true; }
        debug_assert!(!pinh.anchor_hidden(), "anchored overlay {:?} reached paint without a resolved anchor", n.path);
        // Unpulled out of sight, a video still counts, so a scroll across a clip edge doesn't commit.
        #[cfg(feature = "media")]
        if !painted && let Some((surface, _)) = n.vis.cold.rare_extra_get().and_then(|e| e.surface.as_ref()) { *video_signature = cold::fold_unpulled_video_cold(*video_signature, surface); }
        self.paint.node_animated_icon = false;
        self.paint.node_image = paint_keep::NodeImage::None;
        let un_snapped_offset = n.vis.cold.rare_get().is_some_and(|r| r.offset != [0.0; 2]) && !own_offset_snapped && !no_off_snap;
        let shape_origin = if off_d_rest == [0.0; 2] {
            [rect_pt[0], rect_pt[1]]
        } else {
            [r_paint_exact[0] / s, r_paint_exact[1] / s]
        };
        if marquee_snap && loop_drawn && !loop_still {
            let mq_ok = can_snap && !snap_disabled && !gliding && !isolate && !skip_paint && !in_cache && unscaled && own_offset_snapped && node_turn.is_none();
            self.note_marquee_for_build_cold(i, s, pinh, pcold_buf.as_ref(), mq_ok, [clip, fade, fade_origin]);
        }
        let (faded_slot, text_start, border_inset) = if painted {
            let leaf_vp = node_vp;
            snapshot::paint_or_snapshot_node_box_with(self, primitives::NodePaint {
                i, s, now, pinh, pinh_clip: pinh_clips.0, pcold_buf: pcold_buf.as_ref(), r, r_exact: r_paint_exact, raw_edges,
                shape: (snaps, shape_origin, shape_size),
                radii, w, h, sc, scale_ratio: 1.0, baked_stroke_scale: 1.0,
                o: o * hairline_alpha,
                base_own, hairline_alpha, effective_opacity, base_opacity,
                draw: p.draw,
                m, clip, hit_clip, fade, fade_origin, rounded, vp: leaf_vp, pressed, press_to, loop_value, blur_hole,
                effect_emitted, cover, scale_motion, scale_lands_at_one,
                snap_rest: snap_rest.as_ref(),
                next, default_ring, primitive_start, mark, isolate, in_cache, skip_paint, in_open_layer: !layers.is_empty(),
                loop_vis, gliding, pos_gliding, unscaled, un_snapped_offset, turn_index, direct_shape_turn,
                // An inactive window's field keeps its focus and its IME area but draws no
                // caret, as a native field and a browser's: keys go to another window.
                caret: input_caret.map(|(caret, _)| caret).filter(|_| self.caret_window_focused()),
                video_clock, sel_ranges, mark_ranges, video_signature, glyph_count,
            }, sel_lookup)
        } else {
            (None, None, [0.0; 4])
        };
        self.finish_node_paint(finish::NodeFinish {
            i, n_nodes, s, p, pinh, pinh_clip: pinh_clips.0, pcold_buf: pcold_buf.as_ref(), parent_cold, parent_clip_id, first_instance,
            primitive_start, surface_start, faded_slot, text_start, border_inset, glyphs_clear, r, r_exact,
            r_paint_exact, rect_pt, screen_r, sc, scale_target, scale_lands_at_one, p_scale_tracked, unscaled,
            can_snap, gliding, pos_gliding, steps, snap_disabled, opens_snap_layer, snap_layer, snap_rest,
            off_d_rest, un_snapped_offset, direct_shape_turn, clip, fade, fade_origin, rounded, own_round, layer_round,
            hit_clip, hit_fade, hit_origin, mark, o, effective_opacity, hit_opacity, kids_fade,
            group, hover_owner, group_hidden, pressed, press_to, press_k: if screen_text { 1.0 } else { press_k }, press_xy, press_anchor,
            hit_press_off, press_off_by, anchor, anchor_to,
            exact_anchor, blur, m, visible, isolate,
            in_cache, open_cache, skip_paint, is_flight, raised, own_scale_moving,
            scale_motion, cover, own_turn, node_turn, turn_index, growth_bottom, unclamped_r3,
            in_open_layer: !layers.is_empty(), own_faded: paint_own < 1.0 || cycle_iso, loop_drawn, layers,
        });
    }
}
