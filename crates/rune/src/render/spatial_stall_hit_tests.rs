//! Hit-testing tests for temporary spatial-node pose overrides (used when queued pointer input
//! arrives after off-thread stall redraw has moved a `RigidTranslate` scope on screen).

#![forbid(unsafe_code)]

use rune_runtime::runtime::paint::spatial::{SpatialKind, with_spatial_nodes_enabled};

use crate::{Cx, El, Env, FontSmoothing, Live, Runtime, Spring, Tx, col, el, text};

struct RowList {
    off: Live<[f32; 2]>,
    pressed: Vec<(usize, Option<[f32; 2]>)>,
}

const ROW_H: f32 = 24.0;
const ROW_COUNT: usize = 10;

fn view(s: &RowList, _: &mut Cx<RowList>) -> El {
    let rows = (0..ROW_COUNT).map(|i| {
        el().key(format!("r{i}"))
            .size(200.0, ROW_H)
            .on_press(move |st: &mut RowList, tx: &mut Tx| {
                st.pressed.push((i, tx.press_point().map(|p| [p.x, p.y])));
            })
            .child(text(format!("row {i} harbor")))
    });
    let list = col()
        .key("list")
        .size(200.0, ROW_H * ROW_COUNT as f32)
        .live_offset(s.off.smooth(Spring::new(0.4, 0.0)))
        .children(rows);
    el().size(240.0, 200.0)
        .child(el().absolute(0.0, 0.0).size(200.0, 200.0).clip_y().child(list))
}

fn find_list_sid(rt: &Runtime<RowList>) -> u16 {
    let core = rt.core();
    core.paint
        .spatial
        .entries
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(sid, e)| {
            (e.kind == SpatialKind::RigidTranslate).then_some(sid as u16)
        })
        .expect("gliding live_offset row list should open a RigidTranslate scope")
}

#[test]
fn temp_spatial_pose_routes_press_to_presented_row_and_restores_committed_pose() {
    with_spatial_nodes_enabled(true, || {
        let scale = 2.0f32;
        let mut rt = Runtime::new(
            RowList {
                off: Live::new([0.0, 0.0]),
                pressed: Vec::new(),
            },
            view,
            (240.0, 200.0),
            Env::new(true, scale),
        );
        rt.set_font_smoothing(FontSmoothing::On);
        rt.frame(0.0);
        rt.state.off.set([0.0, -96.0]);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);

        let sid = find_list_sid(&rt);
        let stamp = rt.core().spatial_pose_stamp().expect("active spatial pose stamp");
        let committed_nodes = rt.core().paint.spatial.nodes().to_vec();
        let committed_off_pt = rt.core().paint.spatial.exact_offset_pt(sid);

        // Identical pose is a zero-allocation no-op.
        assert!(rt.core_mut().apply_temp_spatial_pose(stamp, &committed_nodes).is_none());

        // Simulate a stall frame that shifted the list upward by 2 full rows (48 pt = 96 px)
        // relative to the committed pose.
        let base_y_pt = committed_nodes[usize::from(sid)].offset[1] / scale;
        let click_y = 36.0f32; // inside row 1 at offset 0
        let pre_stall_row = ((click_y - base_y_pt) / ROW_H).floor() as usize;

        let mut presented_nodes = committed_nodes.clone();
        presented_nodes[usize::from(sid)].offset[1] -= 48.0 * scale;
        let presented_y_pt = presented_nodes[usize::from(sid)].offset[1] / scale;
        let expected_row = ((click_y - presented_y_pt) / ROW_H).floor() as usize;
        assert_eq!(expected_row, pre_stall_row + 2);

        // Dispatch move, down, and up as separate host events, restoring the committed pose
        // between each event just like `Host` does.
        let saved = rt
            .core_mut()
            .apply_temp_spatial_pose(stamp, &presented_nodes)
            .expect("shifted pose applies");
        rt.pointer_move(100.0, click_y);
        rt.core_mut().restore_temp_spatial_pose(saved);

        let saved = rt
            .core_mut()
            .apply_temp_spatial_pose(stamp, &presented_nodes)
            .expect("shifted pose applies for down");
        rt.pointer_down(100.0, click_y);
        rt.core_mut().restore_temp_spatial_pose(saved);

        // Committed pose is restored bit-for-bit between events.
        assert_eq!(rt.core().paint.spatial.nodes(), committed_nodes.as_slice());
        assert_eq!(
            rt.core().paint.spatial.exact_offset_pt(sid).map(f32::to_bits),
            committed_off_pt.map(f32::to_bits),
        );

        let saved = rt
            .core_mut()
            .apply_temp_spatial_pose(stamp, &presented_nodes)
            .expect("shifted pose applies for up");
        rt.pointer_up(100.0, click_y);
        rt.core_mut().restore_temp_spatial_pose(saved);

        assert_eq!(rt.core().paint.spatial.nodes(), committed_nodes.as_slice());
        assert_eq!(
            rt.core().paint.spatial.exact_offset_pt(sid).map(f32::to_bits),
            committed_off_pt.map(f32::to_bits),
        );

        // Deliver queued press action on the next frame.
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pressed.len(), 1, "click should fire once");
        let (hit_row, local) = rt.state.pressed[0];
        assert_eq!(hit_row, expected_row, "press must hit the presented row, not row {pre_stall_row}");
        let expected_local_y = (click_y - presented_y_pt) - (expected_row as f32 * ROW_H);
        if let Some([_, ly]) = local {
            assert!(
                (ly - expected_local_y).abs() <= 0.5,
                "local y {ly} should match presented row offset {expected_local_y}",
            );
        }

        // Once a newer frame paints, the old stamp is rejected.
        assert!(rt.core_mut().apply_temp_spatial_pose(stamp, &presented_nodes).is_none());
    });
}

#[test]
fn temp_spatial_pose_by_key_routes_queued_press_after_view_rebuild_and_advance() {
    with_spatial_nodes_enabled(true, || {
        let scale = 2.0f32;
        let mut rt = Runtime::new(
            RowList {
                off: Live::new([0.0, 0.0]),
                pressed: Vec::new(),
            },
            view,
            (240.0, 200.0),
            Env::new(true, scale),
        );
        rt.set_font_smoothing(FontSmoothing::On);
        rt.frame(0.0);
        rt.state.off.set([0.0, -144.0]);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);

        // Capture F0's spatial keys and simulate a stall frame presented at +48 pt upward shift.
        let sid0 = find_list_sid(&rt);
        let stamp0 = rt.core().spatial_pose_stamp().expect("F0 stamp");
        let keys0 = rt.core().spatial_pose_row_keys();
        let mut moved_mask = [0u64; 4];
        moved_mask[usize::from(sid0) / 64] |= 1u64 << (usize::from(sid0) % 64);
        let mut stall_nodes = rt.core().paint.spatial.nodes().to_vec();
        stall_nodes[usize::from(sid0)].offset[1] = -48.0 * scale;

        // Simulate a slow handler/view: invalidate to force a rebuild and advance 150 ms.
        rt.invalidate();
        rt.frame(0.15);

        let sid1 = find_list_sid(&rt);
        let stamp1 = rt.core().spatial_pose_stamp().expect("F1 stamp");
        assert_ne!(stamp0, stamp1, "F1 must have a new stamp");
        let f1_nodes = rt.core().paint.spatial.nodes().to_vec();
        let f1_off_pt = rt.core().paint.spatial.exact_offset_pt(sid1);
        let f1_y_pt = f1_nodes[usize::from(sid1)].offset[1] / scale;

        let click_y = 36.0f32;
        let expected_row = ((click_y - (-48.0)) / ROW_H).floor() as usize;
        let f1_row = ((click_y - f1_y_pt) / ROW_H).floor() as usize;
        assert_ne!(expected_row, f1_row, "F1 should have moved past the stall row");

        // Exact-stamp apply rejects F0's stamp; mismatched scale and shifted baseline also reject.
        assert!(rt.core_mut().apply_temp_spatial_pose(stamp0, &stall_nodes).is_none());
        assert!(
            rt.core_mut()
                .apply_temp_spatial_pose_by_key(1.0f32.to_bits(), &keys0, moved_mask, &stall_nodes)
                .is_none()
        );
        let mut shifted_keys = keys0.clone();
        shifted_keys[usize::from(sid0)].base_pos_pt[1] += 20.0;
        assert!(
            rt.core_mut()
                .apply_temp_spatial_pose_by_key(
                    stamp0.scale_bits,
                    &shifted_keys,
                    moved_mask,
                    &stall_nodes,
                )
                .is_none()
        );

        // Key-matched apply routes move/down/up to the row shown during the stall and restores F1.
        for step in 0..3 {
            let saved = rt
                .core_mut()
                .apply_temp_spatial_pose_by_key(
                    stamp0.scale_bits,
                    &keys0,
                    moved_mask,
                    &stall_nodes,
                )
                .expect("key-matched stall pose applies to F1");
            match step {
                0 => rt.pointer_move(100.0, click_y),
                1 => rt.pointer_down(100.0, click_y),
                _ => rt.pointer_up(100.0, click_y),
            }
            rt.core_mut().restore_temp_spatial_pose(saved);
            assert_eq!(rt.core().paint.spatial.nodes(), f1_nodes.as_slice());
            assert_eq!(
                rt.core().paint.spatial.exact_offset_pt(sid1).map(f32::to_bits),
                f1_off_pt.map(f32::to_bits),
            );
        }

        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pressed.len(), 1, "queued click should fire once");
        assert_eq!(
            rt.state.pressed[0].0, expected_row,
            "queued click must hit stall row {expected_row}, not F1 row {f1_row}",
        );
    });
}
