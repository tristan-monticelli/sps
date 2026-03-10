//! CDF 9/7 Discrete Wavelet Transform (lifting scheme).
//!
//! Wavelet-based lossy compression. Operates on f32 coefficients.
//! After a 2D forward transform, the data is arranged in subbands:
//!
//! ```text
//! ┌────┬────┐
//! │ LL │ HL │   LL = approximation, HL = horizontal detail
//! ├────┼────┤   LH = vertical detail, HH = diagonal detail
//! │ LH │ HH │
//! └────┴────┘
//! ```

/// CDF 9/7 lifting coefficients.
const ALPHA: f32 = -1.586134342;
const BETA: f32 = -0.052980118;
const GAMMA: f32 = 0.882911075;
const DELTA: f32 = 0.443506852;
const K: f32 = 1.230174105;

/// Forward 1D CDF 9/7 DWT (lifting scheme, in-place).
///
/// After transform, `data[..n_low]` contains low-pass and `data[n_low..]` contains high-pass,
/// where `n_low = (n + 1) / 2`.
fn forward_1d(data: &mut [f32], tmp: &mut [f32]) {
    let n = data.len();
    if n < 2 {
        return;
    }

    let n_low = (n + 1) / 2;
    let n_high = n / 2;

    // Deinterleave: even → low, odd → high
    for i in 0..n_low {
        tmp[i] = data[2 * i];
    }
    for i in 0..n_high {
        tmp[n_low + i] = data[2 * i + 1];
    }

    let (low, rest) = tmp.split_at_mut(n_low);
    let high = &mut rest[..n_high];

    // Lifting step 1 (predict)
    for i in 0..n_high {
        high[i] += ALPHA * (low[i] + low[(i + 1).min(n_low - 1)]);
    }
    // Lifting step 2 (update)
    for i in 0..n_low {
        let left = if i > 0 { high[i - 1] } else { high[0] };
        let right = high[i.min(n_high - 1)];
        low[i] += BETA * (left + right);
    }
    // Lifting step 3 (predict)
    for i in 0..n_high {
        high[i] += GAMMA * (low[i] + low[(i + 1).min(n_low - 1)]);
    }
    // Lifting step 4 (update)
    for i in 0..n_low {
        let left = if i > 0 { high[i - 1] } else { high[0] };
        let right = high[i.min(n_high - 1)];
        low[i] += DELTA * (left + right);
    }
    // Scale
    for v in low.iter_mut() {
        *v /= K;
    }
    for v in high.iter_mut() {
        *v *= K;
    }

    data[..n].copy_from_slice(&tmp[..n]);
}

/// Inverse 1D CDF 9/7 DWT (lifting scheme, in-place).
///
/// Expects `data[..n_low]` = low-pass, `data[n_low..]` = high-pass.
/// Reconstructs the interleaved signal.
fn inverse_1d(data: &mut [f32], tmp: &mut [f32]) {
    let n = data.len();
    if n < 2 {
        return;
    }

    let n_low = (n + 1) / 2;
    let n_high = n / 2;

    tmp[..n].copy_from_slice(&data[..n]);

    let (low, rest) = tmp.split_at_mut(n_low);
    let high = &mut rest[..n_high];

    // Undo scale
    for v in low.iter_mut() {
        *v *= K;
    }
    for v in high.iter_mut() {
        *v /= K;
    }
    // Undo step 4
    for i in 0..n_low {
        let left = if i > 0 { high[i - 1] } else { high[0] };
        let right = high[i.min(n_high - 1)];
        low[i] -= DELTA * (left + right);
    }
    // Undo step 3
    for i in 0..n_high {
        high[i] -= GAMMA * (low[i] + low[(i + 1).min(n_low - 1)]);
    }
    // Undo step 2
    for i in 0..n_low {
        let left = if i > 0 { high[i - 1] } else { high[0] };
        let right = high[i.min(n_high - 1)];
        low[i] -= BETA * (left + right);
    }
    // Undo step 1
    for i in 0..n_high {
        high[i] -= ALPHA * (low[i] + low[(i + 1).min(n_low - 1)]);
    }

    // Reinterleave
    for i in 0..n_low {
        data[2 * i] = low[i];
    }
    for i in 0..n_high {
        data[2 * i + 1] = high[i];
    }
}

/// Forward 2D DWT for a single level on the top-left (w x h) region.
/// `stride` is the full row width of the buffer.
fn forward_2d_level(
    data: &mut [f32],
    stride: usize,
    w: usize,
    h: usize,
    tmp: &mut [f32],
    col_buf: &mut [f32],
) {
    // Transform rows
    for row in 0..h {
        let start = row * stride;
        forward_1d(&mut data[start..start + w], tmp);
    }
    // Transform columns
    for col in 0..w {
        for row in 0..h {
            col_buf[row] = data[row * stride + col];
        }
        forward_1d(&mut col_buf[..h], tmp);
        for row in 0..h {
            data[row * stride + col] = col_buf[row];
        }
    }
}

/// Inverse 2D DWT for a single level on the top-left (w x h) region.
fn inverse_2d_level(
    data: &mut [f32],
    stride: usize,
    w: usize,
    h: usize,
    tmp: &mut [f32],
    col_buf: &mut [f32],
) {
    // Inverse columns first
    for col in 0..w {
        for row in 0..h {
            col_buf[row] = data[row * stride + col];
        }
        inverse_1d(&mut col_buf[..h], tmp);
        for row in 0..h {
            data[row * stride + col] = col_buf[row];
        }
    }
    // Inverse rows
    for row in 0..h {
        let start = row * stride;
        inverse_1d(&mut data[start..start + w], tmp);
    }
}

/// Compute the LL (approximation) subband size after `levels` of decomposition.
pub fn ll_size(width: usize, height: usize, levels: usize) -> (usize, usize) {
    let mut w = width;
    let mut h = height;
    for _ in 0..levels {
        w = (w + 1) / 2;
        h = (h + 1) / 2;
    }
    (w, h)
}

/// Forward multi-level 2D CDF 9/7 DWT.
///
/// `data` is a row-major f32 buffer of size `width * height`.
/// After transform, the LL subband occupies the top-left `ll_size(width, height, levels)` region,
/// with detail subbands (LH, HL, HH) at each level surrounding it.
pub fn forward(data: &mut [f32], width: usize, height: usize, levels: usize) {
    assert_eq!(data.len(), width * height);
    if levels == 0 {
        return;
    }

    let max_dim = width.max(height);
    let mut tmp = vec![0.0f32; max_dim];
    let mut col_buf = vec![0.0f32; max_dim];

    let mut w = width;
    let mut h = height;
    for _ in 0..levels {
        if w < 2 && h < 2 {
            break;
        }
        forward_2d_level(data, width, w, h, &mut tmp, &mut col_buf);
        w = (w + 1) / 2;
        h = (h + 1) / 2;
    }
}

/// Inverse multi-level 2D CDF 9/7 DWT.
///
/// Reconstructs the original signal from wavelet coefficients.
pub fn inverse(data: &mut [f32], width: usize, height: usize, levels: usize) {
    assert_eq!(data.len(), width * height);
    if levels == 0 {
        return;
    }

    let max_dim = width.max(height);
    let mut tmp = vec![0.0f32; max_dim];
    let mut col_buf = vec![0.0f32; max_dim];

    // Collect level sizes (largest first)
    let mut sizes = Vec::with_capacity(levels);
    let mut w = width;
    let mut h = height;
    for _ in 0..levels {
        if w < 2 && h < 2 {
            break;
        }
        sizes.push((w, h));
        w = (w + 1) / 2;
        h = (h + 1) / 2;
    }

    // Inverse from smallest level to largest
    for &(w, h) in sizes.iter().rev() {
        inverse_2d_level(data, width, w, h, &mut tmp, &mut col_buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn max_abs_error(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b.iter())
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn roundtrip_1d_even() {
        let original = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let mut data = original.clone();
        let mut tmp = vec![0.0f32; 8];

        forward_1d(&mut data, &mut tmp);
        // Coefficients should differ from original
        assert!(data != original);
        inverse_1d(&mut data, &mut tmp);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-5, "roundtrip error: {err}");
    }

    #[test]
    fn roundtrip_1d_odd() {
        let original = vec![10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0];
        let mut data = original.clone();
        let mut tmp = vec![0.0f32; 7];

        forward_1d(&mut data, &mut tmp);
        inverse_1d(&mut data, &mut tmp);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-5, "roundtrip error: {err}");
    }

    #[test]
    fn roundtrip_1d_small() {
        // Length 2
        let original = vec![3.0, 7.0];
        let mut data = original.clone();
        let mut tmp = vec![0.0f32; 2];
        forward_1d(&mut data, &mut tmp);
        inverse_1d(&mut data, &mut tmp);
        assert!(max_abs_error(&data, &original) < 1e-5);

        // Length 3
        let original = vec![1.0, 2.0, 3.0];
        let mut data = original.clone();
        let mut tmp = vec![0.0f32; 3];
        forward_1d(&mut data, &mut tmp);
        inverse_1d(&mut data, &mut tmp);
        assert!(max_abs_error(&data, &original) < 1e-5);

        // Length 1 (no-op)
        let original = vec![42.0];
        let mut data = original.clone();
        let mut tmp = vec![0.0f32; 1];
        forward_1d(&mut data, &mut tmp);
        assert_eq!(data[0], 42.0);
    }

    #[test]
    fn roundtrip_2d_square() {
        let width = 8;
        let height = 8;
        let original: Vec<f32> = (0..64).map(|i| i as f32).collect();
        let mut data = original.clone();

        forward(&mut data, width, height, 1);
        assert!(data != original);
        inverse(&mut data, width, height, 1);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-4, "2D roundtrip error: {err}");
    }

    #[test]
    fn roundtrip_2d_nonsquare() {
        let width = 10;
        let height = 7;
        let original: Vec<f32> = (0..70).map(|i| (i as f32) * 0.5).collect();
        let mut data = original.clone();

        forward(&mut data, width, height, 1);
        inverse(&mut data, width, height, 1);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-4, "non-square roundtrip error: {err}");
    }

    #[test]
    fn roundtrip_multilevel() {
        let width = 32;
        let height = 32;
        let original: Vec<f32> = (0..1024).map(|i| ((i * 7 + 13) % 256) as f32).collect();
        let mut data = original.clone();

        forward(&mut data, width, height, 4);
        inverse(&mut data, width, height, 4);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-3, "multilevel roundtrip error: {err}");
    }

    #[test]
    fn roundtrip_large_odd() {
        let width = 137;
        let height = 93;
        let n = width * height;
        let original: Vec<f32> = (0..n).map(|i| ((i * 31 + 5) % 1000) as f32 / 10.0).collect();
        let mut data = original.clone();

        forward(&mut data, width, height, 3);
        inverse(&mut data, width, height, 3);

        let err = max_abs_error(&data, &original);
        assert!(err < 1e-2, "large odd roundtrip error: {err}");
    }

    #[test]
    fn ll_size_computation() {
        assert_eq!(ll_size(1920, 1080, 1), (960, 540));
        assert_eq!(ll_size(1920, 1080, 2), (480, 270));
        assert_eq!(ll_size(1920, 1080, 5), (60, 34));
        // Odd dimensions
        assert_eq!(ll_size(7, 5, 1), (4, 3));
        assert_eq!(ll_size(7, 5, 2), (2, 2));
    }

    #[test]
    fn energy_compaction() {
        // A smooth signal should concentrate energy in the LL subband
        let width = 16;
        let height = 16;
        let mut data: Vec<f32> = (0..256)
            .map(|i| {
                let x = (i % width) as f32 / width as f32;
                let y = (i / width) as f32 / height as f32;
                100.0 * x + 50.0 * y
            })
            .collect();

        forward(&mut data, width, height, 1);

        // LL subband (top-left 8x8) should have most energy
        let (ll_w, ll_h) = ll_size(width, height, 1);
        let mut ll_energy = 0.0f32;
        for r in 0..ll_h {
            for c in 0..ll_w {
                ll_energy += data[r * width + c].powi(2);
            }
        }
        let total_energy: f32 = data.iter().map(|v| v.powi(2)).sum();

        let ratio = ll_energy / total_energy;
        assert!(
            ratio > 0.95,
            "LL should contain >95% of energy for smooth signal, got {:.1}%",
            ratio * 100.0
        );
    }
}
