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

#[test]
fn semiplanar_nv12_and_nv21_pack_into_nv12_with_stride_and_alignment() {
    let (w, h, stride) = (4usize, 4usize, 6usize);
    let total = stride * h + (w / 2) * 2 * (h / 2);
    let mut src = vec![0u8; total + 512];
    for row in 0..h {
        for x in 0..w {
            src[row * stride + x] = (row * 10 + x + 1) as u8;
        }
    }
    // NV21 chroma at offset stride*h: V,U pairs
    let chroma_off = stride * h;
    let vu: [u8; 8] = [90, 80, 91, 81, 92, 82, 93, 83];
    src[chroma_off..chroma_off + 8].copy_from_slice(&vu);
    let mut y = vec![0u8; w * h];
    let mut uv = vec![0u8; (w / 2) * (h / 2) * 2];
    assert!(pack_semiplanar_yuv_into(
        &mut y,
        &mut uv,
        w as u32,
        h as u32,
        stride,
        &src,
        true,
    ));
    assert_eq!(y[0..4], [1, 2, 3, 4]);
    assert_eq!(y[12..16], [31, 32, 33, 34]);
    assert_eq!(uv[0..4], [80, 90, 81, 91]);
    assert_eq!(uv[4..8], [82, 92, 83, 93]);
    // Too-small backing buffer must refuse without panicking.
    assert!(!pack_semiplanar_yuv_into(
        &mut y,
        &mut uv,
        w as u32,
        h as u32,
        stride,
        &src[..chroma_off + 3],
        false,
    ));
}
