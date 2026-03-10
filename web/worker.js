// SPS decode worker — loads Wasm, decodes .sps bytes, returns ImageBitmap or raw RGBA.

let wasm = null;

async function initWasm() {
  if (wasm) return;
  const mod = await import('./pkg/libsps_wasm.js');
  await mod.default();
  wasm = mod;
}

self.onmessage = async (e) => {
  const { id, type, data } = e.data;

  try {
    await initWasm();

    if (type === 'decode') {
      const bytes = new Uint8Array(data);
      const decoder = new wasm.SpsDecoder(bytes);
      const width = decoder.width();
      const height = decoder.height();
      const rgba = decoder.reconstruct();

      // Try Pipeline A: OffscreenCanvas + ImageBitmap
      if (typeof OffscreenCanvas !== 'undefined') {
        const osc = new OffscreenCanvas(width, height);
        const ctx = osc.getContext('2d');
        const imgData = new ImageData(new Uint8ClampedArray(rgba), width, height);
        ctx.putImageData(imgData, 0, 0);
        const bitmap = osc.transferToImageBitmap();
        self.postMessage({ id, type: 'bitmap', bitmap, width, height }, [bitmap]);
      } else {
        // Pipeline B: transfer raw pixels
        const buffer = rgba.buffer;
        self.postMessage(
          { id, type: 'pixels', pixels: rgba, width, height },
          [buffer]
        );
      }

      decoder.free();
    } else if (type === 'header') {
      const bytes = new Uint8Array(data);
      const header = wasm.decode_header(bytes);
      self.postMessage({
        id,
        type: 'header',
        width: header.width,
        height: header.height,
        num_layers: header.num_layers,
        num_levels: header.num_levels,
        quality: header.quality,
      });
    }
  } catch (err) {
    self.postMessage({ id, type: 'error', error: err.message || String(err) });
  }
};
