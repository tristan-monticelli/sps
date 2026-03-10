use libsps_core::format::SpsFile;
use std::fs;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn sps_file_readable_and_valid() {
    let path = fixture("test_256_ycbcr.sps");
    if !path.exists() {
        eprintln!("Skipping: {path:?} not found (run sps-encode first)");
        return;
    }

    let data = fs::read(&path).unwrap();
    let sps = SpsFile::read_from(&mut &data[..]).unwrap();

    assert_eq!(sps.header.width, 256);
    assert_eq!(sps.header.height, 256);
    assert_eq!(
        sps.header.color_mode,
        libsps_core::format::ColorMode::YCbCr420
    );
    assert_eq!(sps.header.quality, 85);
    assert_eq!(sps.header.num_levels, 3);
    assert_eq!(sps.header.num_layers as usize, sps.layers.len());

    // XXH3 integrity
    assert!(sps.verify_all().is_none(), "XXH3 check failed");

    // Index sanity
    assert_eq!(sps.index.len(), sps.layers.len());
    for (i, entry) in sps.index.iter().enumerate() {
        assert!(entry.target_width > 0, "layer {i}: zero target width");
        assert!(entry.length > 8, "layer {i}: implausible length");
    }

    // Monotonically non-decreasing target widths
    for i in 1..sps.index.len() {
        assert!(sps.index[i].target_width >= sps.index[i - 1].target_width);
    }
}

#[test]
fn dc_layer_decompresses() {
    let path = fixture("test_256_ycbcr.sps");
    if !path.exists() {
        return;
    }

    let data = fs::read(&path).unwrap();
    let sps = SpsFile::read_from(&mut &data[..]).unwrap();

    let dc = &sps.layers[0];
    assert!(dc.verify());

    let coeffs = libsps_core::rans::decompress(&dc.data);
    assert!(!coeffs.is_empty());

    // YCbCr: 3 channels. LL at 3 levels from 256×256:
    // Y: 32×32=1024, Cb: 16×16=256, Cr: 16×16=256 → total 1536
    assert_eq!(coeffs.len(), 1536, "unexpected DC coefficient count");
}

#[test]
fn all_detail_layers_decompress() {
    let path = fixture("test_256_ycbcr.sps");
    if !path.exists() {
        return;
    }

    let data = fs::read(&path).unwrap();
    let sps = SpsFile::read_from(&mut &data[..]).unwrap();

    for (i, layer) in sps.layers.iter().enumerate() {
        assert!(layer.verify(), "layer {i} XXH3 mismatch");
        let coeffs = libsps_core::rans::decompress(&layer.data);
        assert!(!coeffs.is_empty(), "layer {i} decompressed to empty");
    }
}
