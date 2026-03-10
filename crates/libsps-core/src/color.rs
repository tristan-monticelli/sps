//! Color space conversion and chroma subsampling.
//!
//! - YCbCr 4:2:0 mode (photos): RGB → YCbCr, chroma subsampled 2× in each axis before DWT
//! - RGB direct mode (graphics/alpha): no conversion, DWT on each channel independently

/// RGB → YCbCr (BT.601). Output range: Y [0,255], Cb/Cr [~-128,~127].
#[inline]
pub fn rgb_to_ycbcr(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    let cb = -0.168736 * r - 0.331264 * g + 0.5 * b;
    let cr = 0.5 * r - 0.418688 * g - 0.081312 * b;
    (y, cb, cr)
}

/// YCbCr → RGB (BT.601).
#[inline]
pub fn ycbcr_to_rgb(y: f32, cb: f32, cr: f32) -> (f32, f32, f32) {
    let r = y + 1.402 * cr;
    let g = y - 0.344136 * cb - 0.714136 * cr;
    let b = y + 1.772 * cb;
    (r, g, b)
}

/// Clamp a value to [0, 255] and round to u8.
#[inline]
pub fn clamp_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Split interleaved RGBA u8 pixels into separate f32 channel planes.
///
/// Returns (R, G, B, A) planes. If `has_alpha` is false, the A plane is empty.
pub fn deinterleave_rgba(
    pixels: &[u8],
    width: usize,
    height: usize,
    has_alpha: bool,
) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let n = width * height;
    let mut r = Vec::with_capacity(n);
    let mut g = Vec::with_capacity(n);
    let mut b = Vec::with_capacity(n);
    let mut a = if has_alpha {
        Vec::with_capacity(n)
    } else {
        Vec::new()
    };

    for i in 0..n {
        r.push(pixels[i * 4] as f32);
        g.push(pixels[i * 4 + 1] as f32);
        b.push(pixels[i * 4 + 2] as f32);
        if has_alpha {
            a.push(pixels[i * 4 + 3] as f32);
        }
    }

    (r, g, b, a)
}

/// Recombine separate f32 channel planes into interleaved RGBA u8 pixels.
///
/// If `alpha` is empty, writes 255 for the alpha channel.
pub fn interleave_rgba(
    r: &[f32],
    g: &[f32],
    b: &[f32],
    alpha: &[f32],
    width: usize,
    height: usize,
) -> Vec<u8> {
    let n = width * height;
    let has_alpha = !alpha.is_empty();
    let mut out = vec![0u8; n * 4];

    for i in 0..n {
        out[i * 4] = clamp_u8(r[i]);
        out[i * 4 + 1] = clamp_u8(g[i]);
        out[i * 4 + 2] = clamp_u8(b[i]);
        out[i * 4 + 3] = if has_alpha {
            clamp_u8(alpha[i])
        } else {
            255
        };
    }

    out
}

/// Convert RGB planes to YCbCr planes (in-place, overwrites r/g/b with y/cb/cr).
pub fn planes_rgb_to_ycbcr(r: &mut [f32], g: &mut [f32], b: &mut [f32]) {
    for i in 0..r.len() {
        let (y, cb, cr) = rgb_to_ycbcr(r[i], g[i], b[i]);
        r[i] = y;
        g[i] = cb;
        b[i] = cr;
    }
}

/// Convert YCbCr planes back to RGB (in-place, overwrites y/cb/cr with r/g/b).
pub fn planes_ycbcr_to_rgb(y: &mut [f32], cb: &mut [f32], cr: &mut [f32]) {
    for i in 0..y.len() {
        let (r, g, b) = ycbcr_to_rgb(y[i], cb[i], cr[i]);
        y[i] = r;
        cb[i] = g;
        cr[i] = b;
    }
}

/// Downsample a plane by 2× in each axis (4:2:0 chroma subsampling).
///
/// Uses box filter (average of 2×2 block). Output size: ceil(w/2) × ceil(h/2).
pub fn downsample_2x(plane: &[f32], width: usize, height: usize) -> (Vec<f32>, usize, usize) {
    let out_w = (width + 1) / 2;
    let out_h = (height + 1) / 2;
    let mut out = Vec::with_capacity(out_w * out_h);

    for oy in 0..out_h {
        for ox in 0..out_w {
            let sy = oy * 2;
            let sx = ox * 2;

            let mut sum = 0.0f32;
            let mut count = 0u32;

            for dy in 0..2 {
                for dx in 0..2 {
                    let y = sy + dy;
                    let x = sx + dx;
                    if y < height && x < width {
                        sum += plane[y * width + x];
                        count += 1;
                    }
                }
            }

            out.push(sum / count as f32);
        }
    }

    (out, out_w, out_h)
}

/// Upsample a plane by 2× in each axis (reverse of 4:2:0 subsampling).
///
/// Uses bilinear interpolation. Output size: target_w × target_h.
pub fn upsample_2x(
    plane: &[f32],
    in_w: usize,
    in_h: usize,
    target_w: usize,
    target_h: usize,
) -> Vec<f32> {
    let mut out = vec![0.0f32; target_w * target_h];

    for oy in 0..target_h {
        for ox in 0..target_w {
            // Map output pixel to input coordinates (center-aligned)
            let fx = (ox as f32 + 0.5) * in_w as f32 / target_w as f32 - 0.5;
            let fy = (oy as f32 + 0.5) * in_h as f32 / target_h as f32 - 0.5;

            let x0 = (fx.floor() as isize).clamp(0, in_w as isize - 1) as usize;
            let y0 = (fy.floor() as isize).clamp(0, in_h as isize - 1) as usize;
            let x1 = (x0 + 1).min(in_w - 1);
            let y1 = (y0 + 1).min(in_h - 1);

            let wx = fx - fx.floor();
            let wy = fy - fy.floor();

            let v00 = plane[y0 * in_w + x0];
            let v10 = plane[y0 * in_w + x1];
            let v01 = plane[y1 * in_w + x0];
            let v11 = plane[y1 * in_w + x1];

            let v = v00 * (1.0 - wx) * (1.0 - wy)
                + v10 * wx * (1.0 - wy)
                + v01 * (1.0 - wx) * wy
                + v11 * wx * wy;

            out[oy * target_w + ox] = v;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ycbcr_roundtrip_pure_colors() {
        // Test pure R, G, B, white, black
        let test_cases = [
            (255.0, 0.0, 0.0),
            (0.0, 255.0, 0.0),
            (0.0, 0.0, 255.0),
            (255.0, 255.0, 255.0),
            (0.0, 0.0, 0.0),
            (128.0, 128.0, 128.0),
        ];

        for (r, g, b) in test_cases {
            let (y, cb, cr) = rgb_to_ycbcr(r, g, b);
            let (r2, g2, b2) = ycbcr_to_rgb(y, cb, cr);
            assert!(
                (r - r2).abs() < 0.01 && (g - g2).abs() < 0.01 && (b - b2).abs() < 0.01,
                "roundtrip failed for ({r},{g},{b}): got ({r2},{g2},{b2})"
            );
        }
    }

    #[test]
    fn ycbcr_gray_has_zero_chroma() {
        let (y, cb, cr) = rgb_to_ycbcr(128.0, 128.0, 128.0);
        assert!((y - 128.0).abs() < 0.01);
        assert!(cb.abs() < 0.01);
        assert!(cr.abs() < 0.01);
    }

    #[test]
    fn planes_conversion_roundtrip() {
        let n = 100;
        let orig_r: Vec<f32> = (0..n).map(|i| (i * 3 % 256) as f32).collect();
        let orig_g: Vec<f32> = (0..n).map(|i| (i * 7 % 256) as f32).collect();
        let orig_b: Vec<f32> = (0..n).map(|i| (i * 11 % 256) as f32).collect();

        let mut r = orig_r.clone();
        let mut g = orig_g.clone();
        let mut b = orig_b.clone();

        planes_rgb_to_ycbcr(&mut r, &mut g, &mut b);
        planes_ycbcr_to_rgb(&mut r, &mut g, &mut b);

        for i in 0..n {
            assert!(
                (r[i] - orig_r[i]).abs() < 0.01,
                "R mismatch at {i}: {} vs {}",
                r[i],
                orig_r[i]
            );
            assert!(
                (g[i] - orig_g[i]).abs() < 0.01,
                "G mismatch at {i}: {} vs {}",
                g[i],
                orig_g[i]
            );
            assert!(
                (b[i] - orig_b[i]).abs() < 0.01,
                "B mismatch at {i}: {} vs {}",
                b[i],
                orig_b[i]
            );
        }
    }

    #[test]
    fn deinterleave_interleave_roundtrip() {
        let width = 4;
        let height = 3;
        let pixels: Vec<u8> = (0..48).collect();

        let (r, g, b, a) = deinterleave_rgba(&pixels, width, height, true);
        let result = interleave_rgba(&r, &g, &b, &a, width, height);
        assert_eq!(result, pixels);
    }

    #[test]
    fn deinterleave_no_alpha() {
        let width = 2;
        let height = 2;
        let pixels = vec![
            10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
        ];

        let (r, g, b, a) = deinterleave_rgba(&pixels, width, height, false);
        assert_eq!(r, vec![10.0, 40.0, 70.0, 100.0]);
        assert_eq!(g, vec![20.0, 50.0, 80.0, 110.0]);
        assert_eq!(b, vec![30.0, 60.0, 90.0, 120.0]);
        assert!(a.is_empty());

        let result = interleave_rgba(&r, &g, &b, &a, width, height);
        assert_eq!(result, pixels);
    }

    #[test]
    fn downsample_even() {
        // 4×4 → 2×2
        #[rustfmt::skip]
        let plane = vec![
            1.0, 2.0, 3.0, 4.0,
            5.0, 6.0, 7.0, 8.0,
            9.0, 10.0, 11.0, 12.0,
            13.0, 14.0, 15.0, 16.0,
        ];
        let (down, w, h) = downsample_2x(&plane, 4, 4);
        assert_eq!((w, h), (2, 2));
        // Top-left block: avg(1,2,5,6) = 3.5
        assert!((down[0] - 3.5).abs() < 0.01);
        // Top-right: avg(3,4,7,8) = 5.5
        assert!((down[1] - 5.5).abs() < 0.01);
        // Bottom-left: avg(9,10,13,14) = 11.5
        assert!((down[2] - 11.5).abs() < 0.01);
        // Bottom-right: avg(11,12,15,16) = 13.5
        assert!((down[3] - 13.5).abs() < 0.01);
    }

    #[test]
    fn downsample_odd() {
        // 3×3 → 2×2
        #[rustfmt::skip]
        let plane = vec![
            10.0, 20.0, 30.0,
            40.0, 50.0, 60.0,
            70.0, 80.0, 90.0,
        ];
        let (down, w, h) = downsample_2x(&plane, 3, 3);
        assert_eq!((w, h), (2, 2));
        // Top-left: avg(10,20,40,50) = 30
        assert!((down[0] - 30.0).abs() < 0.01);
        // Top-right: avg(30,60) = 45 (only 2 pixels, column 2 has no pair)
        assert!((down[1] - 45.0).abs() < 0.01);
    }

    #[test]
    fn downsample_upsample_preserves_dc() {
        // The average (DC) of the plane should be approximately preserved
        let width = 16;
        let height = 16;
        let plane: Vec<f32> = (0..256).map(|i| (i % 200) as f32).collect();
        let dc_orig: f32 = plane.iter().sum::<f32>() / plane.len() as f32;

        let (down, dw, dh) = downsample_2x(&plane, width, height);
        let up = upsample_2x(&down, dw, dh, width, height);
        let dc_up: f32 = up.iter().sum::<f32>() / up.len() as f32;

        assert!(
            (dc_orig - dc_up).abs() < 2.0,
            "DC shift: orig={dc_orig}, after up={dc_up}"
        );
    }

    #[test]
    fn upsample_constant_plane() {
        // Upsampling a constant plane should stay constant
        let plane = vec![42.0; 4];
        let up = upsample_2x(&plane, 2, 2, 4, 4);
        for &v in &up {
            assert!((v - 42.0).abs() < 0.01);
        }
    }

    #[test]
    fn full_420_pipeline() {
        // RGBA → deinterleave → YCbCr → downsample Cb/Cr → upsample → RGB → interleave
        let width = 64;
        let height = 64;
        let n = width * height;

        // Generate smooth gradient test pixels (low chroma frequency)
        let mut pixels = vec![0u8; n * 4];
        for i in 0..n {
            let x = (i % width) as f32 / width as f32;
            let y = (i / width) as f32 / height as f32;
            pixels[i * 4] = (x * 200.0 + 20.0) as u8;
            pixels[i * 4 + 1] = (y * 180.0 + 30.0) as u8;
            pixels[i * 4 + 2] = ((x + y) * 100.0 + 10.0) as u8;
            pixels[i * 4 + 3] = 255;
        }

        let (mut r, mut g, mut b, _a) = deinterleave_rgba(&pixels, width, height, false);

        // RGB → YCbCr
        planes_rgb_to_ycbcr(&mut r, &mut g, &mut b);
        let y_plane = r;
        let cb_plane = g;
        let cr_plane = b;

        // Downsample chroma
        let (cb_down, cb_w, cb_h) = downsample_2x(&cb_plane, width, height);
        let (cr_down, cr_w, cr_h) = downsample_2x(&cr_plane, width, height);

        assert_eq!((cb_w, cb_h), (32, 32));
        assert_eq!((cr_w, cr_h), (32, 32));

        // Upsample chroma back
        let cb_up = upsample_2x(&cb_down, cb_w, cb_h, width, height);
        let cr_up = upsample_2x(&cr_down, cr_w, cr_h, width, height);

        // YCbCr → RGB
        let mut r_out = y_plane;
        let mut g_out = cb_up;
        let mut b_out = cr_up;
        planes_ycbcr_to_rgb(&mut r_out, &mut g_out, &mut b_out);

        let result = interleave_rgba(&r_out, &g_out, &b_out, &[], width, height);

        // Lossy pipeline — chroma subsampling introduces error, especially on small images.
        // Check average error (PSNR-like) rather than peak.
        let mut sum_sq_err = 0.0f64;
        let total = n * 3; // RGB channels only
        for i in 0..n {
            for c in 0..3 {
                let diff = result[i * 4 + c] as f64 - pixels[i * 4 + c] as f64;
                sum_sq_err += diff * diff;
            }
        }
        let mse = sum_sq_err / total as f64;
        let psnr = 10.0 * (255.0f64 * 255.0 / mse).log10();
        assert!(
            psnr > 30.0,
            "4:2:0 pipeline PSNR {psnr:.1} dB (expected > 30 dB)"
        );
    }
}
