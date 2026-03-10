use libsps_core::format::{ColorMode, Header, IndexEntry, SpsFile};
use libsps_core::{color, dwt, quality_to_step, rans};

struct ChannelBuf {
    data: Vec<f32>,
    width: usize,
    height: usize,
}

impl ChannelBuf {
    fn new(width: usize, height: usize) -> Self {
        Self {
            data: vec![0.0; width * height],
            width,
            height,
        }
    }
}

/// Progressive SPS decoder. Feed layers incrementally, reconstruct at any point.
pub struct Decoder {
    pub header: Header,
    pub index: Vec<IndexEntry>,
    channels: Vec<ChannelBuf>,
    levels: usize,
    step: f32,
    dc_step: f32,
    decoded_layers: usize,
}

impl Decoder {
    /// Create a decoder from a parsed header and index table.
    pub fn new(header: Header, index: Vec<IndexEntry>) -> Self {
        let w = header.width as usize;
        let h = header.height as usize;
        let levels = header.num_levels as usize;
        let step = quality_to_step(header.quality);
        let dc_step = step * 0.25;

        let mut channels = Vec::new();

        match header.color_mode {
            ColorMode::YCbCr420 => {
                channels.push(ChannelBuf::new(w, h));
                channels.push(ChannelBuf::new((w + 1) / 2, (h + 1) / 2));
                channels.push(ChannelBuf::new((w + 1) / 2, (h + 1) / 2));
            }
            ColorMode::Rgb => {
                channels.push(ChannelBuf::new(w, h));
                channels.push(ChannelBuf::new(w, h));
                channels.push(ChannelBuf::new(w, h));
            }
        }

        if header.has_alpha() {
            channels.push(ChannelBuf::new(w, h));
        }

        Self {
            header,
            index,
            channels,
            levels,
            step,
            dc_step,
            decoded_layers: 0,
        }
    }

    /// Number of layers decoded so far (0 = empty, 1 = DC, 2+ = DC + details).
    pub fn decoded_layers(&self) -> usize {
        self.decoded_layers
    }

    /// Decode the DC layer (layer 0). Call this first.
    pub fn decode_dc(&mut self, data: &[u8]) {
        let dpcm = rans::decompress(data);
        let coeffs = rans::dpcm_decode(&dpcm);
        let mut pos = 0;

        for ch in &mut self.channels {
            let (ll_w, ll_h) = dwt::ll_size(ch.width, ch.height, self.levels);
            for row in 0..ll_h {
                for col in 0..ll_w {
                    ch.data[row * ch.width + col] = coeffs[pos] as f32 * self.dc_step;
                    pos += 1;
                }
            }
        }

        self.decoded_layers = 1;
    }

    /// Decode a detail layer. `detail_index` is 0-based (0 = coarsest detail).
    pub fn decode_detail(&mut self, detail_index: usize, data: &[u8]) {
        let coeffs = rans::decompress(data);
        let dwt_level = self.levels - detail_index;

        let mut pos = 0;
        for ch in &mut self.channels {
            let (rw, rh) = if dwt_level == 1 {
                (ch.width, ch.height)
            } else {
                dwt::ll_size(ch.width, ch.height, dwt_level - 1)
            };
            let lw = (rw + 1) / 2;
            let lh = (rh + 1) / 2;

            // HL: columns [lw..rw], rows [0..lh]
            for row in 0..lh {
                for col in lw..rw {
                    ch.data[row * ch.width + col] = coeffs[pos] as f32 * self.step;
                    pos += 1;
                }
            }
            // LH: columns [0..lw], rows [lh..rh]
            for row in lh..rh {
                for col in 0..lw {
                    ch.data[row * ch.width + col] = coeffs[pos] as f32 * self.step;
                    pos += 1;
                }
            }
            // HH: columns [lw..rw], rows [lh..rh]
            for row in lh..rh {
                for col in lw..rw {
                    ch.data[row * ch.width + col] = coeffs[pos] as f32 * self.step;
                    pos += 1;
                }
            }
        }

        self.decoded_layers = detail_index + 2;
    }

    /// Reconstruct RGBA pixels from the current decoded state.
    /// Can be called after any number of layers — more layers = sharper image.
    pub fn reconstruct(&self) -> Vec<u8> {
        let w = self.header.width as usize;
        let h = self.header.height as usize;

        // Clone for inverse DWT (preserve internal state for incremental decoding)
        let mut planes: Vec<Vec<f32>> = self.channels.iter().map(|c| c.data.clone()).collect();

        for (i, ch) in self.channels.iter().enumerate() {
            dwt::inverse(&mut planes[i], ch.width, ch.height, self.levels);
        }

        match self.header.color_mode {
            ColorMode::YCbCr420 => {
                let mut y = planes.remove(0);
                let cb_data = &planes[0];
                let cr_data = &planes[1];

                let cb_w = self.channels[1].width;
                let cb_h = self.channels[1].height;
                let cr_w = self.channels[2].width;
                let cr_h = self.channels[2].height;

                let mut cb_up = color::upsample_2x(cb_data, cb_w, cb_h, w, h);
                let mut cr_up = color::upsample_2x(cr_data, cr_w, cr_h, w, h);

                color::planes_ycbcr_to_rgb(&mut y, &mut cb_up, &mut cr_up);

                let alpha = if self.header.has_alpha() {
                    &planes[2]
                } else {
                    &[] as &[f32]
                };

                color::interleave_rgba(&y, &cb_up, &cr_up, alpha, w, h)
            }
            ColorMode::Rgb => {
                let alpha = if self.header.has_alpha() {
                    &planes[3] as &[f32]
                } else {
                    &[] as &[f32]
                };

                color::interleave_rgba(&planes[0], &planes[1], &planes[2], alpha, w, h)
            }
        }
    }
}

/// Decode a complete SPS file to RGBA pixels in one shot.
pub fn decode_full(sps: &SpsFile) -> Vec<u8> {
    let mut decoder = Decoder::new(sps.header.clone(), sps.index.clone());

    decoder.decode_dc(&sps.layers[0].data);
    for i in 1..sps.layers.len() {
        decoder.decode_detail(i - 1, &sps.layers[i].data);
    }

    decoder.reconstruct()
}

/// Decode only the DC layer to RGBA pixels (blurry preview).
pub fn decode_dc_only(sps: &SpsFile) -> Vec<u8> {
    let mut decoder = Decoder::new(sps.header.clone(), sps.index.clone());
    decoder.decode_dc(&sps.layers[0].data);
    decoder.reconstruct()
}

#[cfg(test)]
mod tests {
    use super::*;
    use libsps_core::format::SpsFile;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    #[test]
    fn decode_full_produces_correct_size() {
        let path = fixture("test_256_ycbcr.sps");
        if !path.exists() {
            eprintln!("Skipping: fixture not found");
            return;
        }

        let data = std::fs::read(&path).unwrap();
        let sps = SpsFile::read_from(&mut &data[..]).unwrap();
        let pixels = decode_full(&sps);

        // 256×256 RGBA = 262144 bytes
        assert_eq!(pixels.len(), 256 * 256 * 4);
    }

    #[test]
    fn decode_dc_only_produces_valid_pixels() {
        let path = fixture("test_256_ycbcr.sps");
        if !path.exists() {
            return;
        }

        let data = std::fs::read(&path).unwrap();
        let sps = SpsFile::read_from(&mut &data[..]).unwrap();
        let pixels = decode_dc_only(&sps);

        assert_eq!(pixels.len(), 256 * 256 * 4);

        // Pixels should be valid (not all zeros, not all 255)
        let sum: u64 = pixels.iter().map(|&p| p as u64).sum();
        assert!(sum > 0 && sum < 255 * pixels.len() as u64);
    }

    #[test]
    fn progressive_improves_quality() {
        let path = fixture("test_256_ycbcr.sps");
        if !path.exists() {
            return;
        }

        let data = std::fs::read(&path).unwrap();
        let sps = SpsFile::read_from(&mut &data[..]).unwrap();

        // Full decode = reference
        let full = decode_full(&sps);

        // DC only
        let dc = decode_dc_only(&sps);

        // MSE of DC vs full should be > 0 (DC is blurry)
        let mse_dc = mse_rgba(&dc, &full);
        assert!(mse_dc > 0.0, "DC should differ from full decode");

        // Progressive: DC + first detail
        let mut decoder = Decoder::new(sps.header.clone(), sps.index.clone());
        decoder.decode_dc(&sps.layers[0].data);
        decoder.decode_detail(0, &sps.layers[1].data);
        let partial = decoder.reconstruct();

        let mse_partial = mse_rgba(&partial, &full);
        assert!(
            mse_partial < mse_dc,
            "adding detail should reduce error: partial MSE {mse_partial} >= DC MSE {mse_dc}"
        );
    }

    fn mse_rgba(a: &[u8], b: &[u8]) -> f64 {
        let n = a.len() as f64;
        a.iter()
            .zip(b.iter())
            .map(|(&x, &y)| (x as f64 - y as f64).powi(2))
            .sum::<f64>()
            / n
    }
}
