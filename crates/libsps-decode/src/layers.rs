use clap::Parser;
use image::{ImageBuffer, Rgba};
use libsps_core::format::SpsFile;
use std::path::PathBuf;

mod lib;
use lib::Decoder;

#[derive(Parser)]
#[command(name = "sps-layers", about = "Export each progressive layer of an SPS file as PNG")]
struct Args {
    /// Input .sps file
    input: PathBuf,

    /// Output directory
    #[arg(short, long, default_value = ".")]
    output: PathBuf,
}

fn save_rgba(pixels: &[u8], width: u32, height: u32, path: &std::path::Path) {
    let img: ImageBuffer<Rgba<u8>, _> =
        ImageBuffer::from_raw(width, height, pixels.to_vec()).expect("buffer size mismatch");
    img.save(path).expect("failed to save PNG");
}

fn main() {
    let args = Args::parse();

    let data = std::fs::read(&args.input).expect("failed to read input");
    let sps = SpsFile::read_from(&mut &data[..]).expect("failed to parse SPS");

    let w = sps.header.width;
    let h = sps.header.height;
    let num_layers = sps.layers.len();
    let stem = args.input.file_stem().unwrap().to_str().unwrap();

    std::fs::create_dir_all(&args.output).ok();

    let mut decoder = Decoder::new(sps.header.clone(), sps.index.clone());

    // Layer 0: DC only (blurry preview)
    decoder.decode_dc(&sps.layers[0].data);
    let pixels = decoder.reconstruct();
    let path = args.output.join(format!("{}_layer0_dc.png", stem));
    save_rgba(&pixels, w, h, &path);
    println!("Layer 0 (DC preview) -> {}", path.display());

    // Detail layers 1..N
    for i in 1..num_layers {
        decoder.decode_detail(i - 1, &sps.layers[i].data);
        let pixels = decoder.reconstruct();
        let path = args.output.join(format!("{}_layer{}_{}.png", stem, i,
            if i == num_layers - 1 { "full" } else { "detail" }));
        save_rgba(&pixels, w, h, &path);
        println!("Layer {} ({}/{}) -> {}", i, i + 1, num_layers, path.display());
    }

    println!("\nDone: {} layers exported for {}x{} image", num_layers, w, h);
}
