pub mod format;

pub mod dwt;

pub mod rans;

pub mod color;

/// Convert quality (1-100) to quantization step. Used by both encoder and decoder.
pub fn quality_to_step(quality: u8) -> f32 {
    let q = quality.clamp(1, 100) as f32;
    (101.0 - q) / 10.0
}

/// Compute DWT decomposition levels from image dimensions.
pub fn compute_levels(width: usize, height: usize) -> usize {
    let min_dim = width.min(height);
    if min_dim < 4 {
        return 1;
    }
    let l = (min_dim as f64).log2().floor() as usize;
    l.saturating_sub(5).max(1).min(10)
}
