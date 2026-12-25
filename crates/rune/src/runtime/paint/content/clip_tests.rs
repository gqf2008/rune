use crate::render::{Instance, KIND_RECT, KIND_SHADOW, pack_clip_radii, unpack_clip_radii};

fn plain_rect(rect: [f32; 4], clip: [f32; 4]) -> Instance {
    Instance {
        rect,
        radii: [0.0; 4],
        fill: [1.0, 1.0, 1.0, 1.0],
        border: [0.0; 4],
        params: [0.0, KIND_RECT, 0.0, 1.0],
        uv: [0.0; 4],
        clip,
        fade: [0; 4],
    }
}

#[test]
fn clear_untouched_clip_corners_respects_aa_slack_mixed_radii_and_quantization() {
    let clip = [0.0, 0.0, 200.0, 200.0];

    // Touching top-left only clears the other 3 corners when quantization round-trips cleanly.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([0.0, 0.0, 40.0, 40.0], clip, [16.0; 4]),
        Some([16.0, 0.0, 0.0, 0.0]),
    );
    // Centered box well clear of all four r=16 corners clears the rounded clip completely.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([20.0, 20.0, 180.0, 180.0], clip, [16.0; 4]),
        None,
    );
    // 0.5 px AA boundary: for r=16, inset (6.0, 6.0) has hypot(10.5, 10.5) = 14.85 <= 15.5 (clear),
    // while (5.5, 5.5) has hypot(11.0, 11.0) = 15.56 > 15.5 (must keep corner).
    assert_eq!(
        super::clip::clear_untouched_clip_corners([6.0, 6.0, 194.0, 194.0], clip, [16.0; 4]),
        None,
    );
    assert_eq!(
        super::clip::clear_untouched_clip_corners([5.5, 5.5, 190.0, 190.0], clip, [16.0; 4]),
        Some([16.0, 0.0, 0.0, 0.0]),
    );
    assert!(super::clip::box_clear_of_rounded_clip([6.1, 6.1, 193.9, 193.9], clip, [16.0; 4]));
    assert!(!super::clip::box_clear_of_rounded_clip([6.0, 6.0, 194.0, 194.0], clip, [16.0; 4]));

    // Mixed corners preserve untouched exact radii and drop only clear corners.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([0.0, 160.0, 200.0, 200.0], clip, [12.0, 16.0, 20.0, 0.0]),
        Some([0.0, 0.0, 20.0, 0.0]),
    );

    // Uniform fractional radius (10.3) cannot switch to 0.5 px mixed encoding without changing value:
    // keep the original uniform slice untouched when only a subset of corners is cleared.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([0.0, 0.0, 40.0, 40.0], clip, [10.3; 4]),
        Some([10.3; 4]),
    );
    // Coarse-to-fine rounding drift: [100.0, 11.0, 0, 0] packs 11.0 as 12.0 at 2 px step;
    // dropping 100.0 (while TR=11.0 stays touched) would re-encode 11.0 at 0.5 px step, so keep original.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([220.0, 0.0, 240.0, 20.0], [0.0, 0.0, 240.0, 240.0], [100.0, 11.0, 0.0, 0.0]),
        Some([100.0, 11.0, 0.0, 0.0]),
    );

    // Continuous corners (`< 0`) stay protected across their full `corner_extent` reach.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([0.0, 22.0, 40.0, 80.0], clip, [-16.0; 4]),
        Some([-16.0, 0.0, 0.0, 0.0]),
    );

    // Non-finite inputs fail closed by returning original `clip_radii`.
    assert_eq!(
        super::clip::clear_untouched_clip_corners([f32::NAN, 0.0, 40.0, 40.0], clip, [16.0; 4]),
        Some([16.0; 4]),
    );
}

#[test]
fn promote_flush_clip_radii_promotes_exact_fits_and_rejects_unsafe_cases() {
    let clip = [0.0, 0.0, 100.0, 100.0];

    // Exact flush circular corners promote into `inst.radii`, leaving `fade[3] == 0`.
    let mut flush = plain_rect([0.0, 0.0, 100.0, 100.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut flush, [0.0, 0.0, 16.0, 16.0]);
    assert_eq!(flush.fade[3], 0);
    assert_eq!(flush.radii, [0.0, 0.0, 16.0, 16.0]);

    // Exact flush continuous corners on matching rect == clip also promote cleanly.
    let mut flush_cont = plain_rect([0.0, 0.0, 100.0, 100.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut flush_cont, [-40.0, 0.0, 0.0, 0.0]);
    assert_eq!(flush_cont.fade[3], 0);
    assert_eq!(flush_cont.radii, [-40.0, 0.0, 0.0, 0.0]);

    // Regression: continuous corner whose `corner_extent` (`40 * 1.5287 ≈ 61.15`) exceeds `clip`'s
    // half-height (50) must NOT promote onto a taller rect `[0, 0, 100, 200]` (which would move the
    // quadrant midpoint down to y=100 and over-clip pixels in y ∈ [50, 61.15]).
    let mut taller_cont = plain_rect([0.0, 0.0, 100.0, 200.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut taller_cont, [-40.0, 0.0, 0.0, 0.0]);
    assert_eq!(taller_cont.radii, [0.0; 4]);
    assert_eq!(unpack_clip_radii(taller_cont.fade[3]), [-40.0, 0.0, 0.0, 0.0]);

    // Symmetric x-axis regression: wider rect `[0, 0, 200, 100]` must NOT promote continuous TL.
    let mut wider_cont = plain_rect([0.0, 0.0, 200.0, 100.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut wider_cont, [-40.0, 0.0, 0.0, 0.0]);
    assert_eq!(wider_cont.radii, [0.0; 4]);
    assert_eq!(unpack_clip_radii(wider_cont.fade[3]), [-40.0, 0.0, 0.0, 0.0]);

    // Unsafe promotion cases must keep `fade[3] != 0`:
    // 1. Non-flush edge (> 1e-4).
    let mut offset = plain_rect([0.0, 0.0, 99.0, 100.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut offset, [0.0, 16.0, 0.0, 0.0]);
    assert_eq!(offset.radii, [0.0; 4]);
    assert_ne!(offset.fade[3], 0);

    // 2. Target slot already holds a non-zero smaller radius.
    let mut occupied = Instance { radii: [0.0, 8.0, 0.0, 0.0], ..plain_rect([0.0, 0.0, 100.0, 100.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut occupied, [0.0, 16.0, 0.0, 0.0]);
    assert_eq!(occupied.radii, [0.0, 8.0, 0.0, 0.0]);
    assert_ne!(occupied.fade[3], 0);

    // 3. Radius exceeds rect's `half_s` clamping limit.
    let mut clamped = plain_rect([0.0, 0.0, 100.0, 20.0], clip);
    super::clip::apply_rounded_clip_to_instance(&mut clamped, [16.0, 0.0, 0.0, 0.0]);
    assert_eq!(clamped.radii, [0.0; 4]);
    assert_ne!(clamped.fade[3], 0);

    // 4. Mixing circular and continuous signs across corners.
    let mut mixed_sign = Instance { radii: [8.0, 0.0, 0.0, 0.0], ..plain_rect([0.0, 0.0, 100.0, 100.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut mixed_sign, [0.0, 0.0, -16.0, 0.0]);
    assert_eq!(mixed_sign.radii, [8.0, 0.0, 0.0, 0.0]);
    assert_ne!(mixed_sign.fade[3], 0);

    // 5. Non-zero `uv`, border (`params[0]`), or feather (`params[2]`).
    let mut with_uv = Instance { uv: [1.0, 0.0, 0.0, 0.0], ..plain_rect([0.0, 0.0, 100.0, 100.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut with_uv, [0.0, 0.0, 16.0, 16.0]);
    assert_eq!(with_uv.radii, [0.0; 4]);
    assert_ne!(with_uv.fade[3], 0);

    let mut with_border = Instance { params: [2.0, KIND_RECT, 0.0, 1.0], ..plain_rect([0.0, 0.0, 100.0, 100.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut with_border, [0.0, 0.0, 16.0, 16.0]);
    assert_eq!(with_border.radii, [0.0; 4]);
    assert_ne!(with_border.fade[3], 0);

    let mut with_feather = Instance { params: [0.0, KIND_RECT, 2.0, 1.0], ..plain_rect([0.0, 0.0, 100.0, 100.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut with_feather, [0.0, 0.0, 16.0, 16.0]);
    assert_eq!(with_feather.radii, [0.0; 4]);
    assert_ne!(with_feather.fade[3], 0);

    // 6. Non-exact quantization for mixed radii.
    let mut non_exact = plain_rect([0.0, 0.0, 100.0, 100.0], clip);
    let raw_r = [0.0, 0.0, 10.3, 10.3];
    super::clip::apply_rounded_clip_to_instance(&mut non_exact, raw_r);
    assert_eq!(non_exact.radii, [0.0; 4]);
    assert_eq!(non_exact.fade[3], pack_clip_radii(clip, raw_r));

    // 7. Non-finite `params[2]` fails closed in `instance_draw_edges` without dropping clip radii.
    let mut nan_feather = Instance { params: [0.0, KIND_RECT, f32::NAN, 1.0], ..plain_rect([40.0, 40.0, 20.0, 20.0], clip) };
    super::clip::apply_rounded_clip_to_instance(&mut nan_feather, [16.0; 4]);
    assert_eq!(nan_feather.fade[3], pack_clip_radii(clip, [16.0; 4]));

    // 8. Banded shadow (`uv.z < 0`) drops untouched corners outside its active strip window.
    let mut band_clear = Instance {
        rect: [0.0, 0.0, 100.0, 100.0],
        radii: [0.0; 4],
        fill: [0.0, 0.0, 0.0, 0.5],
        border: [0.0; 4],
        params: [0.0, KIND_SHADOW, 4.0, 1.0],
        uv: [30.0, 30.0, -70.0, 70.0],
        clip,
        fade: [0; 4],
    };
    super::clip::apply_rounded_clip_to_instance(&mut band_clear, [16.0; 4]);
    assert_eq!(band_clear.fade[3], 0);
}
