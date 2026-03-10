//! rANS (range Asymmetric Numeral Systems) entropy coding.
//!
//! Fast decoder, suitable for client-side Wasm. Compresses quantized DWT
//! coefficients using adaptive frequency tables stored per-layer.

const PROB_BITS: u32 = 12;
const PROB_SCALE: u32 = 1 << PROB_BITS;
const RANS_L: u32 = 1 << 23;

// ── Zigzag encoding (signed → unsigned) ─────────────────────────────────

/// Zigzag-encode a signed integer: 0→0, -1→1, 1→2, -2→3, 2→4, ...
#[inline]
pub fn zigzag_encode(n: i32) -> u32 {
    ((n << 1) ^ (n >> 31)) as u32
}

/// Zigzag-decode back to signed.
#[inline]
pub fn zigzag_decode(n: u32) -> i32 {
    ((n >> 1) as i32) ^ -((n & 1) as i32)
}

// ── Frequency table ─────────────────────────────────────────────────────

struct FreqTable {
    freqs: Vec<u32>,
    cdfs: Vec<u32>,
}

impl FreqTable {
    /// Build from raw symbol counts. Normalizes so freqs sum to PROB_SCALE.
    /// Every non-zero count gets at least freq=1.
    fn from_counts(counts: &[u64]) -> Self {
        let num = counts.len();
        assert!(num > 0 && num <= PROB_SCALE as usize);
        let total: u64 = counts.iter().sum();
        assert!(total > 0);

        let mut freqs: Vec<u32> = counts
            .iter()
            .map(|&c| {
                if c == 0 {
                    0
                } else {
                    (c * PROB_SCALE as u64 / total).max(1) as u32
                }
            })
            .collect();

        // Adjust sum to exactly PROB_SCALE
        loop {
            let sum: u32 = freqs.iter().sum();
            match sum.cmp(&PROB_SCALE) {
                std::cmp::Ordering::Equal => break,
                std::cmp::Ordering::Greater => {
                    // Decrease the largest freq > 1
                    let idx = freqs
                        .iter()
                        .enumerate()
                        .filter(|&(_, f)| *f > 1)
                        .max_by_key(|&(_, f)| *f)
                        .unwrap()
                        .0;
                    freqs[idx] -= 1;
                }
                std::cmp::Ordering::Less => {
                    // Increase the largest freq
                    let idx = freqs
                        .iter()
                        .enumerate()
                        .max_by_key(|&(_, f)| *f)
                        .unwrap()
                        .0;
                    freqs[idx] += 1;
                }
            }
        }

        let mut cdfs = Vec::with_capacity(num + 1);
        cdfs.push(0);
        for &f in &freqs {
            cdfs.push(cdfs.last().unwrap() + f);
        }

        Self { freqs, cdfs }
    }

    /// Rebuild from deserialized frequencies (skips normalization).
    fn from_freqs(freqs: Vec<u32>) -> Self {
        let mut cdfs = Vec::with_capacity(freqs.len() + 1);
        cdfs.push(0);
        for &f in &freqs {
            cdfs.push(cdfs.last().unwrap() + f);
        }
        Self { freqs, cdfs }
    }

    /// Find symbol for a cumulative frequency slot (binary search).
    fn find_symbol(&self, slot: u32) -> usize {
        let mut lo = 0;
        let mut hi = self.freqs.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.cdfs[mid + 1] <= slot {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
}

// ── Core rANS codec ─────────────────────────────────────────────────────

/// Encode symbol indices (0-based) into a compressed byte stream.
/// Symbols are processed in reverse; output is in decode-ready order.
fn rans_encode(symbols: &[u32], ft: &FreqTable) -> Vec<u8> {
    let mut state: u32 = RANS_L;
    let mut renorm: Vec<u8> = Vec::new();

    for &sym in symbols.iter().rev() {
        let freq = ft.freqs[sym as usize];
        let cdf = ft.cdfs[sym as usize];

        // Renormalize: emit bytes while state is too large
        let max_state = ((RANS_L >> PROB_BITS) << 8) * freq;
        while state >= max_state {
            renorm.push((state & 0xFF) as u8);
            state >>= 8;
        }

        state = ((state / freq) << PROB_BITS) + (state % freq) + cdf;
    }

    // Output: [state LE 4 bytes][renorm bytes reversed]
    let mut output = Vec::with_capacity(4 + renorm.len());
    output.extend_from_slice(&state.to_le_bytes());
    renorm.reverse();
    output.extend_from_slice(&renorm);
    output
}

/// Decode `count` symbol indices from a compressed byte stream.
fn rans_decode(data: &[u8], count: usize, ft: &FreqTable) -> Vec<u32> {
    let mut state = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let mut pos: usize = 4;
    let mut result = Vec::with_capacity(count);

    for _ in 0..count {
        let slot = state & (PROB_SCALE - 1);
        let sym = ft.find_symbol(slot);

        state = ft.freqs[sym] * (state >> PROB_BITS) + slot - ft.cdfs[sym];

        // Renormalize: pull in bytes while state is too small
        while state < RANS_L && pos < data.len() {
            state = (state << 8) | data[pos] as u32;
            pos += 1;
        }

        result.push(sym as u32);
    }

    result
}

// ── DPCM (Differential Pulse-Code Modulation) ───────────────────────────

/// Encode coefficients as differences: out[0] = in[0], out[i] = in[i] - in[i-1].
/// Produces values centered around 0 for smooth signals → better rANS compression.
pub fn dpcm_encode(coeffs: &[i32]) -> Vec<i32> {
    if coeffs.is_empty() {
        return vec![];
    }
    let mut out = Vec::with_capacity(coeffs.len());
    out.push(coeffs[0]);
    for i in 1..coeffs.len() {
        out.push(coeffs[i] - coeffs[i - 1]);
    }
    out
}

/// Decode DPCM: undo the differential encoding.
pub fn dpcm_decode(diffs: &[i32]) -> Vec<i32> {
    if diffs.is_empty() {
        return vec![];
    }
    let mut out = Vec::with_capacity(diffs.len());
    out.push(diffs[0]);
    for i in 1..diffs.len() {
        out.push(out[i - 1] + diffs[i]);
    }
    out
}

// ── Public API ──────────────────────────────────────────────────────────

/// Compress quantized i32 DWT coefficients to a self-contained byte stream.
///
/// Wire format:
/// ```text
/// [count: u32 LE]             — number of coefficients
/// [alphabet: u16 LE]          — number of unique symbols
/// [values: alphabet × u32 LE] — zigzag-encoded unique values (sorted)
/// [freqs: alphabet × u16 LE]  — normalized frequencies (sum = 4096)
/// [payload]                   — rANS compressed data
/// ```
pub fn compress(coefficients: &[i32]) -> Vec<u8> {
    let count = coefficients.len();
    if count == 0 {
        return 0u32.to_le_bytes().to_vec();
    }

    // Zigzag encode
    let zigzag: Vec<u32> = coefficients.iter().map(|&c| zigzag_encode(c)).collect();

    // Build compact alphabet (sorted unique values → indices)
    let mut unique: Vec<u32> = zigzag.clone();
    unique.sort_unstable();
    unique.dedup();
    let alphabet = unique.len();
    assert!(
        alphabet <= PROB_SCALE as usize,
        "alphabet ({alphabet}) exceeds {PROB_BITS}-bit precision ({PROB_SCALE})"
    );

    // Map values to compact indices
    let symbols: Vec<u32> = zigzag
        .iter()
        .map(|&v| unique.binary_search(&v).unwrap() as u32)
        .collect();

    // Count frequencies
    let mut counts = vec![0u64; alphabet];
    for &s in &symbols {
        counts[s as usize] += 1;
    }

    let ft = FreqTable::from_counts(&counts);
    let payload = rans_encode(&symbols, &ft);

    // Serialize
    let mut output = Vec::with_capacity(6 + alphabet * 6 + payload.len());
    output.extend_from_slice(&(count as u32).to_le_bytes());
    output.extend_from_slice(&(alphabet as u16).to_le_bytes());
    for &v in &unique {
        output.extend_from_slice(&v.to_le_bytes());
    }
    for &f in &ft.freqs {
        output.extend_from_slice(&(f as u16).to_le_bytes());
    }
    output.extend_from_slice(&payload);
    output
}

/// Decompress a byte stream back to i32 DWT coefficients.
pub fn decompress(data: &[u8]) -> Vec<i32> {
    let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
    if count == 0 {
        return vec![];
    }
    let mut pos: usize = 4;

    let alphabet = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as usize;
    pos += 2;

    let mut unique = Vec::with_capacity(alphabet);
    for _ in 0..alphabet {
        unique.push(u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()));
        pos += 4;
    }

    let mut freqs = Vec::with_capacity(alphabet);
    for _ in 0..alphabet {
        freqs.push(u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as u32);
        pos += 2;
    }

    let ft = FreqTable::from_freqs(freqs);
    let indices = rans_decode(&data[pos..], count, &ft);

    indices
        .iter()
        .map(|&idx| zigzag_decode(unique[idx as usize]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigzag_roundtrip() {
        for n in -1000..=1000 {
            assert_eq!(zigzag_decode(zigzag_encode(n)), n);
        }
        assert_eq!(zigzag_encode(0), 0);
        assert_eq!(zigzag_encode(-1), 1);
        assert_eq!(zigzag_encode(1), 2);
        assert_eq!(zigzag_encode(-2), 3);
        assert_eq!(zigzag_encode(i32::MIN), u32::MAX);
        assert_eq!(zigzag_decode(u32::MAX), i32::MIN);
    }

    #[test]
    fn compress_empty() {
        let data: Vec<i32> = vec![];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_single_value() {
        let data = vec![42];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_constant() {
        // All same value → maximum compression (just state + overhead)
        let data = vec![7; 10000];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
        // Should be very small: 4 (count) + 2 (alphabet=1) + 4 (value) + 2 (freq) + 4 (state) = 16
        assert!(compressed.len() <= 20, "constant data compressed to {} bytes", compressed.len());
    }

    #[test]
    fn compress_small_array() {
        let data = vec![0, 1, -1, 2, -2, 0, 0, 1, -1, 3];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_negative_values() {
        let data = vec![-100, -50, -1, 0, 1, 50, 100];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_laplacian_distribution() {
        // Simulate typical DWT coefficient distribution (heavy tail around 0)
        let mut data = Vec::with_capacity(5000);
        let mut rng_state: u64 = 12345;
        for _ in 0..5000 {
            // Simple LCG for deterministic pseudo-random
            rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let u = (rng_state >> 33) as i32;
            // Approximate Laplacian: most values near 0
            let val = if u % 100 < 60 {
                0
            } else if u % 100 < 85 {
                (u % 5) - 2
            } else if u % 100 < 95 {
                (u % 21) - 10
            } else {
                (u % 201) - 100
            };
            data.push(val);
        }

        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);

        // Should achieve decent compression (raw = 20000 bytes)
        let ratio = compressed.len() as f64 / (data.len() * 4) as f64;
        assert!(
            ratio < 0.3,
            "expected <30% compression ratio, got {:.1}%",
            ratio * 100.0
        );
    }

    #[test]
    fn compress_two_symbols() {
        let data = vec![0, 1, 0, 1, 0, 1, 0, 1];
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn compress_large_range() {
        let data: Vec<i32> = (-500..500).collect();
        let compressed = compress(&data);
        let decompressed = decompress(&compressed);
        assert_eq!(decompressed, data);
    }

    #[test]
    fn freq_table_sums_to_scale() {
        let counts = vec![100, 200, 50, 1, 1, 300, 10, 5];
        let ft = FreqTable::from_counts(&counts);
        let sum: u32 = ft.freqs.iter().sum();
        assert_eq!(sum, PROB_SCALE);
        assert_eq!(ft.cdfs.last(), Some(&PROB_SCALE));
    }

    #[test]
    fn dpcm_roundtrip() {
        let data = vec![120, 122, 121, 123, 125, 124, 126];
        let encoded = dpcm_encode(&data);
        assert_eq!(encoded, vec![120, 2, -1, 2, 2, -1, 2]);
        let decoded = dpcm_decode(&encoded);
        assert_eq!(decoded, data);
    }

    #[test]
    fn dpcm_empty() {
        assert_eq!(dpcm_encode(&[]), vec![]);
        assert_eq!(dpcm_decode(&[]), vec![]);
    }

    #[test]
    fn dpcm_improves_compression() {
        // Smooth DC-like signal: values close to each other
        let data: Vec<i32> = (0..500).map(|i| 100 + (i % 30) - 15).collect();
        let raw_size = compress(&data).len();
        let dpcm_size = compress(&dpcm_encode(&data)).len();
        assert!(
            dpcm_size < raw_size,
            "DPCM should improve compression: {dpcm_size} >= {raw_size}"
        );
    }

    #[test]
    fn freq_table_nonzero_preserved() {
        // Every non-zero count should get at least freq=1
        let counts = vec![1, 1000000, 1, 1, 1];
        let ft = FreqTable::from_counts(&counts);
        for (i, &c) in counts.iter().enumerate() {
            if c > 0 {
                assert!(ft.freqs[i] >= 1, "symbol {i} has freq 0 despite count {c}");
            }
        }
    }
}
