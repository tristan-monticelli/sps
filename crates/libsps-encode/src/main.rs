use clap::Parser;
use libsps_core::format::{
    ColorMode, Flags, Header, IndexEntry, LayerChunk, SpsFile, INDEX_ENTRY_SIZE, MAGIC_HEADER_SIZE,
    VERSION,
};
use libsps_core::{color, compute_levels, dwt, quality_to_step, rans};
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "sps-encode", about = "Encode images to .sps format")]
struct Args {
    /// Input image (PNG, JPEG, TIFF)
    input: PathBuf,

    /// Output .sps file
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Quality 1-100 (default 85)
    #[arg(short, long, default_value_t = 85)]
    quality: u8,

    /// Color mode: auto, ycbcr, rgb
    #[arg(short, long, default_value = "auto")]
    color: String,
}

struct ChannelPlane {
    data: Vec<f32>,
    width: usize,
    height: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let quality = args.quality.clamp(1, 100);

    let output = args.output.unwrap_or_else(|| args.input.with_extension("sps"));

    // Load image
    let img = image::open(&args.input)?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);

    // Detect meaningful alpha
    let has_alpha = rgba.pixels().any(|p| p.0[3] != 255);

    // Determine color mode
    let color_mode = match args.color.as_str() {
        "ycbcr" => ColorMode::YCbCr420,
        "rgb" => ColorMode::Rgb,
        _ => {
            // auto: use RGB if alpha, YCbCr otherwise
            if has_alpha {
                ColorMode::Rgb
            } else {
                ColorMode::YCbCr420
            }
        }
    };

    // Deinterleave RGBA → separate planes
    let (mut ch0, mut ch1, mut ch2, alpha_plane) =
        color::deinterleave_rgba(rgba.as_raw(), w, h, has_alpha);

    // Color conversion + build channel list
    let mut channels: Vec<ChannelPlane> = if color_mode == ColorMode::YCbCr420 {
        color::planes_rgb_to_ycbcr(&mut ch0, &mut ch1, &mut ch2);
        let (cb, cb_w, cb_h) = color::downsample_2x(&ch1, w, h);
        let (cr, cr_w, cr_h) = color::downsample_2x(&ch2, w, h);
        vec![
            ChannelPlane { data: ch0, width: w, height: h },
            ChannelPlane { data: cb, width: cb_w, height: cb_h },
            ChannelPlane { data: cr, width: cr_w, height: cr_h },
        ]
    } else {
        vec![
            ChannelPlane { data: ch0, width: w, height: h },
            ChannelPlane { data: ch1, width: w, height: h },
            ChannelPlane { data: ch2, width: w, height: h },
        ]
    };

    if has_alpha {
        channels.push(ChannelPlane {
            data: alpha_plane,
            width: w,
            height: h,
        });
    }

    // DWT levels
    let levels = compute_levels(w, h);

    // Forward DWT on all channels
    for ch in &mut channels {
        dwt::forward(&mut ch.data, ch.width, ch.height, levels);
    }

    // Quantization step
    let step = quality_to_step(quality);
    let dc_step = step * 0.25; // finer quantization for DC preview

    // ── Build layers ────────────────────────────────────────────────────

    let mut layer_data: Vec<Vec<u8>> = Vec::new();

    // Layer 0: DC (LL at deepest level, all channels)
    let mut dc_coeffs: Vec<f32> = Vec::new();
    for ch in &channels {
        let (ll_w, ll_h) = dwt::ll_size(ch.width, ch.height, levels);
        for row in 0..ll_h {
            let start = row * ch.width;
            dc_coeffs.extend_from_slice(&ch.data[start..start + ll_w]);
        }
    }
    let dc_quantized: Vec<i32> = dc_coeffs.iter().map(|&v| (v / dc_step).round() as i32).collect();
    let dc_dpcm = rans::dpcm_encode(&dc_quantized);
    layer_data.push(rans::compress(&dc_dpcm));

    // Detail layers (coarsest level first → finest last)
    for level in (1..=levels).rev() {
        let mut detail_coeffs: Vec<f32> = Vec::new();

        for ch in &channels {
            // Region size processed at this DWT level
            let (rw, rh) = if level == 1 {
                (ch.width, ch.height)
            } else {
                dwt::ll_size(ch.width, ch.height, level - 1)
            };
            let lw = (rw + 1) / 2;
            let lh = (rh + 1) / 2;

            // HL subband: columns [lw..rw], rows [0..lh]
            for row in 0..lh {
                let start = row * ch.width + lw;
                detail_coeffs.extend_from_slice(&ch.data[start..start + (rw - lw)]);
            }
            // LH subband: columns [0..lw], rows [lh..rh]
            for row in lh..rh {
                let start = row * ch.width;
                detail_coeffs.extend_from_slice(&ch.data[start..start + lw]);
            }
            // HH subband: columns [lw..rw], rows [lh..rh]
            for row in lh..rh {
                let start = row * ch.width + lw;
                detail_coeffs.extend_from_slice(&ch.data[start..start + (rw - lw)]);
            }
        }

        let quantized: Vec<i32> = detail_coeffs
            .iter()
            .map(|&v| (v / step).round() as i32)
            .collect();
        layer_data.push(rans::compress(&quantized));
    }

    // ── Build SPS file ──────────────────────────────────────────────────

    let chunks: Vec<LayerChunk> = layer_data.into_iter().map(LayerChunk::new).collect();
    let num_layers = chunks.len() as u16;

    // Target widths: DC → detail levels (coarsest → finest)
    let mut target_widths: Vec<u16> = Vec::with_capacity(chunks.len());
    target_widths.push(dwt::ll_size(w, h, levels).0 as u16); // DC
    for k in 0..levels {
        let remaining = levels - k - 1;
        let tw = if remaining == 0 {
            w
        } else {
            dwt::ll_size(w, h, remaining).0
        };
        target_widths.push(tw as u16);
    }

    // Index entries with byte offsets
    let index_start = MAGIC_HEADER_SIZE as u64 + num_layers as u64 * INDEX_ENTRY_SIZE as u64;
    let mut offset = index_start;
    let index: Vec<IndexEntry> = chunks
        .iter()
        .enumerate()
        .map(|(i, chunk)| {
            let len = (chunk.data.len() + 8) as u32;
            let entry = IndexEntry {
                target_width: target_widths[i],
                offset,
                length: len,
            };
            offset += len as u64;
            entry
        })
        .collect();

    let mut flags = Flags::empty();
    if has_alpha {
        flags |= Flags::ALPHA;
    }

    let header = Header {
        version: VERSION,
        width: w as u32,
        height: h as u32,
        bit_depth: 8,
        color_mode,
        flags,
        num_levels: levels as u8,
        quality,
        num_layers,
    };

    let sps = SpsFile {
        header,
        index,
        layers: chunks,
    };

    let file = File::create(&output)?;
    let mut writer = BufWriter::new(file);
    sps.write_to(&mut writer)?;
    drop(writer);

    // Stats
    let file_size = std::fs::metadata(&output)?.len();
    let input_size = std::fs::metadata(&args.input)?.len();
    let mode = if color_mode == ColorMode::YCbCr420 {
        "YCbCr 4:2:0"
    } else {
        "RGB"
    };

    eprintln!(
        "Encoded {} -> {}",
        args.input.display(),
        output.display()
    );
    eprintln!("  {w}x{h}, {levels} DWT levels, quality {quality}, {mode}");
    eprintln!(
        "  {num_layers} layers, {file_size} bytes (input {input_size} bytes, ratio {:.1}%)",
        file_size as f64 / input_size as f64 * 100.0
    );
    eprintln!(
        "  DC layer: {} bytes (target {}px wide)",
        sps.index[0].length,
        target_widths[0]
    );

    Ok(())
}
