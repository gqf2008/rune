use super::*;

#[test]
fn pack_i420_planar_and_nv21_strided_into_nv12() {
    // 4x4 luma, 2x2 chroma planar with padding row_stride.
    let y_raw: Vec<u8> = vec![
        1, 2, 3, 4, 99, 99,
        5, 6, 7, 8, 99, 99,
        9, 10, 11, 12, 99, 99,
        13, 14, 15, 16, 99, 99,
    ];
    let u_raw = [10, 20, 88, 30, 40, 88];
    let v_raw = [50, 60, 77, 70, 80, 77];
    let (mut y_out, mut uv_out) = (vec![0u8; 16], vec![0u8; 8]);
    let ok = pack_yuv420_nv12_into(
        &mut y_out,
        &mut uv_out,
        4,
        4,
        &PlaneView { data: &y_raw, row_stride: 6, pixel_stride: 1 },
        &PlaneView { data: &u_raw, row_stride: 3, pixel_stride: 1 },
        &PlaneView { data: &v_raw, row_stride: 3, pixel_stride: 1 },
    );
    assert!(ok);
    assert_eq!(y_out, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    assert_eq!(uv_out, vec![10, 50, 20, 60, 30, 70, 40, 80]);

    // Semi-planar storage: U points to NV12 buffer (U at even offsets, V at odd), V to offset+1.
    let nv12 = [0u8; 16];
    let mut nv12_full = nv12.to_vec();
    nv12_full.extend_from_slice(&[10, 50, 20, 60, 30, 70, 40, 80]);
    let mut y2 = vec![0u8; 16];
    let mut uv2 = vec![0u8; 8];
    assert!(pack_yuv420_nv12_into(
        &mut y2, &mut uv2, 4, 4,
        &PlaneView { data: &nv12_full[..16], row_stride: 4, pixel_stride: 1 },
        &PlaneView { data: &nv12_full[16..], row_stride: 4, pixel_stride: 2 },
        &PlaneView { data: &nv12_full[17..], row_stride: 4, pixel_stride: 2 },
    ));
    assert_eq!(uv2, uv_out);

    // Undersized slice fails closed without panicking.
    assert!(!pack_yuv420_nv12_into(&mut [0u8; 4], &mut [0u8; 8], 4, 4,
        &PlaneView { data: &y_raw, row_stride: 6, pixel_stride: 1 },
        &PlaneView { data: &u_raw, row_stride: 3, pixel_stride: 1 },
        &PlaneView { data: &v_raw, row_stride: 3, pixel_stride: 1 }));
}

#[test]
fn pack_bgra_from_rgba_and_bgra_rows() {
    let rgba = [10, 20, 30, 0, 40, 50, 60, 0, 99, 99];
    let mut out = [0u8; 8];
    assert!(pack_opaque_bgra_into(&mut out, &rgba, 2, 1, 10, 4, false));
    assert_eq!(out, [30, 20, 10, 255, 60, 50, 40, 255]);

    let bgra = [7, 8, 9, 123, 1, 2, 3, 4];
    assert!(pack_opaque_bgra_into(&mut out, &bgra, 2, 1, 8, 4, true));
    assert_eq!(out, [7, 8, 9, 255, 1, 2, 3, 255]);

    // Too-short input returns false without panic.
    assert!(!pack_opaque_bgra_into(&mut out, &[0u8; 7], 2, 1, 8, 4, false));
}
