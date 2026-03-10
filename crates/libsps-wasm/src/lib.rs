use libsps_core::format::{Header, SpsFile};
use libsps_decode::Decoder;
use wasm_bindgen::prelude::*;

/// Decoded header info exposed to JS.
#[wasm_bindgen]
pub struct SpsHeader {
    pub width: u32,
    pub height: u32,
    pub num_layers: u16,
    pub num_levels: u8,
    pub quality: u8,
}

/// Opaque decoder handle. Holds state for progressive decoding.
#[wasm_bindgen]
pub struct SpsDecoder {
    inner: Decoder,
}

#[wasm_bindgen]
impl SpsDecoder {
    /// Parse header + index from the first bytes of an SPS file.
    /// Returns a decoder ready to receive layers.
    #[wasm_bindgen(constructor)]
    pub fn new(file_data: &[u8]) -> Result<SpsDecoder, JsError> {
        let sps = SpsFile::read_from(&mut &file_data[..])
            .map_err(|e| JsError::new(&format!("parse error: {e}")))?;

        // Feed all layers at once for now (full-file mode)
        let mut decoder = Decoder::new(sps.header, sps.index);
        if !sps.layers.is_empty() {
            decoder.decode_dc(&sps.layers[0].data);
        }
        for i in 1..sps.layers.len() {
            decoder.decode_detail(i - 1, &sps.layers[i].data);
        }

        Ok(SpsDecoder { inner: decoder })
    }

    /// Get decoded header info.
    pub fn header(&self) -> SpsHeader {
        SpsHeader {
            width: self.inner.header.width,
            height: self.inner.header.height,
            num_layers: self.inner.header.num_layers,
            num_levels: self.inner.header.num_levels,
            quality: self.inner.header.quality,
        }
    }

    /// Reconstruct RGBA pixels. Returns a flat Uint8Array (width * height * 4).
    pub fn reconstruct(&self) -> Vec<u8> {
        self.inner.reconstruct()
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.inner.header.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.inner.header.height
    }
}

/// One-shot decode: full SPS file bytes → RGBA pixels.
#[wasm_bindgen]
pub fn decode_sps(data: &[u8]) -> Result<Vec<u8>, JsError> {
    let sps = SpsFile::read_from(&mut &data[..])
        .map_err(|e| JsError::new(&format!("parse error: {e}")))?;
    Ok(libsps_decode::decode_full(&sps))
}

/// Parse only the header from SPS bytes.
#[wasm_bindgen]
pub fn decode_header(data: &[u8]) -> Result<SpsHeader, JsError> {
    let header = Header::read_from(&mut &data[..])
        .map_err(|e| JsError::new(&format!("header parse error: {e}")))?;
    Ok(SpsHeader {
        width: header.width,
        height: header.height,
        num_layers: header.num_layers,
        num_levels: header.num_levels,
        quality: header.quality,
    })
}
