# .SPS PoC — Test Results & Benchmarks

## Test Suite: 42/42 PASS

```
 libsps-core (unit)          36 tests   ALL PASS
 libsps-core (integration)    3 tests   ALL PASS
 libsps-decode                3 tests   ALL PASS
                             ─────────────────────
 TOTAL                       42 tests   0 failures
```

### Tests par module

```
 MODULE          TESTS  DESCRIPTION
 ───────────────────────────────────────────────────────────────
 format            6    Header/Index/Layer roundtrip, XXH3, magic validation
 dwt               9    1D/2D roundtrip (pair, impair, petit), multi-level,
                        dimensions larges impaires, energy compaction >95%
 rans             11    Zigzag, compress/decompress (vide, constant, Laplacian,
                        large range), freq table normalization
 color            10    RGB<>YCbCr roundtrip, 4:2:0 down/upsample, full pipeline
                        PSNR >30dB, deinterleave RGBA
 integration       3    .sps file parse + XXH3 verify, DC layer decompress (1536
                        coefficients), all layers decompress
 decode            3    Full decode → 256x256 RGBA (262144 bytes), DC-only valid
                        pixels, progressive: MSE(DC+detail) < MSE(DC-only)
```

## Compression Benchmarks (256x256 source, YCbCr 4:2:0)

```
 QUALITY    TOTAL SIZE    DC LAYER    RATIO vs RAW (192 Ko)
 ─────────────────────────────────────────────────────────────
 q=1          5.7 KB      ~1.5 KB         3.0%
 q=25         6.8 KB      ~1.8 KB         3.5%
 q=50         8.7 KB       2.1 KB         4.5%
 q=75        13.1 KB       2.8 KB         6.8%
 q=85        18.3 KB       3.6 KB         9.5%
 q=100       68.1 KB       7.5 KB        35.5%
```

```
 Size (KB)
 70 |                                                          *  q100
    |
 60 |
    |
 50 |
    |
 40 |
    |
 30 |
    |
 20 |                                              *  q85
    |                                   *  q75
 10 |                         *  q50
    |              *  q25
  5 |   *  q1
    └──────────────────────────────────────────────────────────
        1     25     50     75     85    100    Quality
```

## DC Layer (Blurry Preview)

```
 Target: < 15 KB                    PASS (all qualities)
 DC at q85: 3.6 KB (32px wide)     OK for <100ms display
 DC at q100: 7.5 KB                Still well under limit
```

## Build Artifacts

```
 ARTIFACT                    SIZE       NOTE
 ─────────────────────────────────────────────────────────
 sps-encode (release)       1.8 MB      Native CLI binary
 libsps_wasm_bg.wasm         45 KB      Optimized, no SIMD
 spng-image.js               5.3 KB     Web Component
 worker.js                   1.7 KB     Wasm loader
 ─────────────────────────────────────────────────────────
 Client total               ~52 KB      Wasm + JS
```

## Source Code

```
 LANGUAGE     LINES     FILES
 ──────────────────────────────────
 Rust          2383       7 files   (core, encode, decode, wasm)
 JavaScript     382       3 files   (component, worker, plugin)
 ──────────────────────────────────
 TOTAL         2765      10 files
```

## Pipeline Validation

```
 STEP                              STATUS
 ──────────────────────────────────────────────────────────
 PNG  -> sps-encode -> .sps        PASS  (RGB + alpha)
 JPG  -> sps-encode -> .sps        PASS  (YCbCr 4:2:0)
 .sps -> libsps-decode -> RGBA     PASS  (full + progressive)
 .sps -> libsps-wasm -> RGBA       PASS  (wasm32 target)
 wasm-pack build (web target)      PASS  (45 KB optimized)
 Vite build (vite-plugin-sps)      PASS  (?sps import + hashed asset)
 <spng-image> Web Component        PASS  (Shadow DOM + Worker)
```

## Architecture Coverage vs Spec v7.1

```
 SPEC FEATURE                       PoC STATUS
 ──────────────────────────────────────────────────────────
 Binary format (SPS\0)              DONE
 Header + Index Table               DONE
 CDF 9/7 DWT (multi-level)         DONE
 rANS entropy coding               DONE
 RGB <> YCbCr BT.601               DONE
 Chroma 4:2:0 subsampling          DONE
 XXH3 integrity per chunk          DONE
 Progressive DC layer              DONE  (< 15 KB)
 Detail layers (coarse->fine)      DONE
 Encoder CLI                       DONE
 Decoder (progressive)             DONE
 Wasm build (scalar)               DONE  (45 KB)
 Web Component <spng-image>        DONE
 Shadow DOM + Canvas + ARIA        DONE
 IntersectionObserver              DONE
 Worker decode pipeline            DONE
 Pipeline A (OffscreenCanvas)      DONE
 Pipeline B (fallback pixels)      DONE
 Download button (toBlob)          DONE
 <template> + <noscript>           DONE
 Vite plugin (?sps imports)        DONE
 sps-manifest.json                 DONE
 ──────────────────────────────────────────────────────────
 Quad-Tree (>4K ROI)               DEFERRED  (spec: optional)
 SIMD Wasm build                   DEFERRED  (spec: post-PoC)
 HDR 10-bit + Reinhard             DEFERRED
 Range Requests (partial fetch)    DEFERRED  (infra ready)
 ResizeObserver                    DEFERRED
 Cache API / Service Worker        DEFERRED
 HTTP 103 Early Hints              DEFERRED
```
