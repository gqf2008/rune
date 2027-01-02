//! Outlined cold branches of `paint_leaf_text_inner` (reflow-opening translation/underlay and
//! single-line editable input scrolling) so profile-guided wasm splits can keep them out of main.

use super::*;

/// Computes the reflow-opening horizontal shift and optional [`Opening`] descriptor when a wrapped
/// in-flow text leaf's parent is animating its frame without rewrapping.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_reflow_opening_cold(
    core: &RuntimeCore,
    i: usize,
    node_id: NodeId,
    b: &LeafBox,
    (nw, nh): (f32, f32),
    (s, tk): (f32, f32),
    align: Align,
    flow_dir: crate::el::Flow,
    x0: &mut f32,
) -> (f32, Option<Opening>, bool) {
    let n = core.tree.node(i);
    let Some(p) = n.parent() else { return (0.0, None, false) };
    if core.tree.node(p).vis.clip.is_none()
        || !(core.scene.store().is_reflowing(node_id, prop::FRAME)
            || (n.in_row() == RowLayout::Horizontal
                && n.animated_changes()
                && core.scene.store().is_animating(node_id, prop::FRAME)))
        || core.motion.reflow_widths.contains_key(&node_id)
    {
        return (0.0, None, false);
    }
    // Parley aligned the lines at the target width. Translate
    // that origin to follow the moving edge, without rewrapping.
    use crate::el::Flow;
    let anchor = match (align, flow_dir) {
        (Align::Center, _) => 0.5,
        (Align::End, Flow::Ltr) | (Align::Start, Flow::Rtl) => 1.0,
        _ => 0.0,
    };
    let [w, h] = b.raw_size;
    let dw = (nw - w) * s;
    let dx = core.motion.wrap_glides.get(&node_id).and_then(|g| g.line_shift()).unwrap_or(-dw * anchor);
    if b.snaps && dw != 0.0 && tk == 1.0 && b.scale_motion == ScaleMotion::Still {
        // Follow the same exact sample as the width. The snapped box
        // eases between two rounding corrections during reflow.
        *x0 = b.r_exact[0] + (b.rigid_shift[0] - b.rigid[0]);
    }
    if dw != 0.0 || h < nh {
        // Left, right and bottom clearance gained by landing,
        // relative to the translated ink, in layout pixels.
        // A rounded mask can carry the rectangular cut on a layer.
        let clip = core.paint.inh_clip_of(&core.paint.inh_scratch[p]);
        let rtl_opening = flow_dir == Flow::Rtl && dw + dx != 0.0;
        (dx, Some(Opening { gain: [-dx, dw + dx, (nh - h) * s], clip, words: Vec::new() }), rtl_opening)
    } else {
        (dx, None, false)
    }
}

/// Resolves horizontal scroll and overflow for a single-line editable text input.
#[cold]
#[inline(never)]
pub(super) fn resolve_single_line_scroll_cold(
    core: &mut RuntimeCore,
    i: usize,
    s: f32,
    tk: f32,
    (x0, x1): (f32, f32),
) -> Option<(f32, bool)> {
    let keep_unfocused = core.tree.node(i)
        .input
        .as_ref()
        .is_some_and(|inp| inp.single_line && !inp.edit.focused)
        && core.input_shows_selection(i);
    let n = core.tree.node(i);
    if let (Some(spec), Some(laid), Some(inp)) = (&n.text(), &n.text_layout(), n.input.as_ref().filter(|inp| inp.single_line))
        && (laid.single().is_some() || laid.custom().is_some())
    {
        let flow = laid.view();
        let redacted = spec.redacted || core.tree.node_is_secure(i);
        let raw_scroll = crate::runtime::hooks::single_line_scroll(
            &mut core.edit, &core.text, &n.path, inp, spec.display_str(Some(inp)),
            laid, redacted, keep_unfocused, s, (x1 - x0) / tk.max(1e-4),
        );
        Some((raw_scroll, flow.full_width() * tk > x1 - x0 || raw_scroll.abs() > 0.0))
    } else {
        None
    }
}

/// Splices reflow-opening decorations underneath already-emitted foreground glyphs.
#[cold]
#[inline(never)]
pub(super) fn paint_opening_decorations_underlay_cold(
    core: &mut RuntimeCore,
    leaf: &mut TextLeaf,
    base: [f32; 2],
    open: &Opening,
    start: usize,
) {
    // Only the glyph pass knows each word's ink. Keep the foreground
    // in the unused quad-cache scratch while painting its underlay.
    core.paint.quad_inst_scratch.clear();
    core.paint.quad_inst_scratch.extend(core.instances.drain(start..));
    core.paint_text_decorations(leaf, base, Some(open));
    core.paint.shift_selection_rect_indices_from(start, core.instances.len() - start);
    core.instances.append(&mut core.paint.quad_inst_scratch);
}
