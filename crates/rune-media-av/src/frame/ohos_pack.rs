//! Pure, stride-aware pixel packing helpers for OpenHarmony camera and screen capture frames.
//!
//! Handles planar Y/U/V components (where `pixel_stride` can be `1` for planar I420 or `2` for
//! semi-planar NV12/NV21 buffers returned per component) and packs interleaved NV12 planes, or
//! converts packed 4-byte RGBA/RGBX/BGRA/BGRX rows to opaque BGRA. Pure slice code with explicit
//! bounds checks: returns `false` instead of panicking or reading out of bounds.

#![forbid(unsafe_code)]

/// Read-only view of one image plane's memory layout.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlaneView<'a> {
    pub data: &'a [u8],
    pub row_stride: usize,
    pub pixel_stride: usize,
}

#[inline]
fn layout_fits(view: &PlaneView<'_>, cols: usize, rows: usize, bytes_per_sample: usize) -> bool {
    if cols == 0 || rows == 0 || view.pixel_stride == 0 {
        return false;
    }
    let last_row = (rows - 1).saturating_mul(view.row_stride);
    let last_col = (cols - 1).saturating_mul(view.pixel_stride);
    let need = last_row.saturating_add(last_col).saturating_add(bytes_per_sample);
    need <= view.data.len() && view.row_stride >= (cols - 1).saturating_mul(view.pixel_stride) + bytes_per_sample
}

/// Packs Y, U, V component planes into NV12 (`Y` tightly packed + interleaved `[U, V]` chroma).
pub(crate) fn pack_yuv420_nv12_into(
    y_out: &mut [u8],
    uv_out: &mut [u8],
    width: u32,
    height: u32,
    y: &PlaneView<'_>,
    u: &PlaneView<'_>,
    v: &PlaneView<'_>,
) -> bool {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || w % 2 != 0 || h % 2 != 0 {
        return false;
    }
    if y_out.len() < w * h || uv_out.len() < (w / 2) * (h / 2) * 2 {
        return false;
    }
    if !layout_fits(y, w, h, 1) || !layout_fits(u, w / 2, h / 2, 1) || !layout_fits(v, w / 2, h / 2, 1) {
        return false;
    }

    for row in 0..h {
        let src_base = row * y.row_stride;
        let dst = &mut y_out[row * w..(row + 1) * w];
        if y.pixel_stride == 1 {
            dst.copy_from_slice(&y.data[src_base..src_base + w]);
        } else {
            for (x, slot) in dst.iter_mut().enumerate() {
                *slot = y.data[src_base + x * y.pixel_stride];
            }
        }
    }

    let cw = w / 2;
    let ch = h / 2;
    let uv_row_bytes = cw * 2;
    for row in 0..ch {
        let u_base = row * u.row_stride;
        let v_base = row * v.row_stride;
        let dst_row = &mut uv_out[row * uv_row_bytes..(row + 1) * uv_row_bytes];
        if u.pixel_stride == 2 && v.pixel_stride == 2 {
            for (pair, x) in dst_row.chunks_exact_mut(2).zip(0..cw) {
                pair[0] = u.data[u_base + x * 2];
                pair[1] = v.data[v_base + x * 2];
            }
        } else {
            for (pair, x) in dst_row.chunks_exact_mut(2).zip(0..cw) {
                pair[0] = u.data[u_base + x * u.pixel_stride];
                pair[1] = v.data[v_base + x * v.pixel_stride];
            }
        }
    }
    true
}

/// Packs 4-byte pixels into opaque `BGRA`, swapping R/B when `is_bgra == false`.
pub(crate) fn pack_opaque_bgra_into(
    out: &mut [u8],
    data: &[u8],
    width: u32,
    height: u32,
    row_stride: usize,
    pixel_stride: usize,
    is_bgra: bool,
) -> bool {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || pixel_stride == 0 {
        return false;
    }
    if out.len() < w * h * 4 {
        return false;
    }
    let view = PlaneView { data, row_stride, pixel_stride };
    if !layout_fits(&view, w, h, 4) {
        return false;
    }

    for row in 0..h {
        let src_base = row * row_stride;
        let dst_row = &mut out[row * w * 4..(row + 1) * w * 4];
        for (dst, x) in dst_row.chunks_exact_mut(4).zip(0..w) {
            let p = src_base + x * pixel_stride;
            if is_bgra {
                dst[0] = data[p];
                dst[1] = data[p + 1];
                dst[2] = data[p + 2];
            } else {
                dst[0] = data[p + 2];
                dst[1] = data[p + 1];
                dst[2] = data[p];
            }
            dst[3] = 255;
        }
    }
    true
}

#[cfg(test)]
#[path = "ohos_pack_tests.rs"]
mod tests;
