# SPS — Sized Progressive Stream

> Format d'image progressif concu et implemente from scratch, en Rust + WebAssembly.

### Decodage progressif par couches

![Progressive layers](screenshots/progressive-layers.png)

L'image arrive par couches : un apercu flou en < 100ms (4 KB), puis les details se raffinent progressivement jusqu'a l'image complete.

## Concept

Les formats d'image classiques chargent l'image d'un bloc. **SPS** decoupe l'image en couches de resolution croissante. Chaque couche est un segment binaire independant, compatible avec les HTTP Range Requests pour fetch uniquement la resolution necessaire.

### Ce que SPS apporte

- **Format binaire custom** — Header 18 octets + index + layers, spec lisible
- **Codec complet** — Transformee en ondelettes + codage entropique, code de zero
- **Progressif natif** — Couche DC (apercu ~32px) puis details du grossier au fin
- **Integrite** — Hash XXH3-64 par couche
- **Web natif** — Web Component `<spng-image>` + Worker + Wasm 45 KB
- **Build tool** — Plugin Vite avec `?sps` imports

## Demo

![Demo page](screenshots/demo-fullpage.png)

## Architecture

```
Rust Crates (Workspace)
  |-- libsps-core       Format binaire, DWT CDF 9/7, rANS, couleur
  |-- libsps-encode     CLI encodeur (PNG/JPG -> .sps)
  |-- libsps-decode     Decodeur natif Rust + outil d'export par couches
  |-- libsps-wasm       Binding WebAssembly (45 KB)

Web
  |-- <spng-image>      Web Component (Shadow DOM, lazy load, Worker)
  |-- worker.js         Decodage off-main-thread

Vite Plugin
  |-- import hero from './hero.png?sps'   Conversion build-time
```

## Fonctionnement technique

| Etape | Description |
|-------|-------------|
| **DWT CDF 9/7** | Transformee en ondelettes — 95% de l'energie compactee dans la couche basse |
| **Quantification** | DC fin (step x 0.25), details grossiers — les zeros sont "gratuits" |
| **DPCM** | Encodage differentiel des coefficients DC |
| **rANS** | Codage entropique quasi-optimal (compression fractionnelle par symbole) |
| **Progressif** | Couche DC (apercu ~32px) + details du plus grossier au plus fin |

## Format binaire

```
[SPS\0]  [Header 18B]  [Index Table]  [Layers...]
  Magic    Version,       Offset/size    rANS compresse
           dimensions,    par couche     + hash XXH3-64
           qualite,
           mode couleur
```

**Modes couleur** : YCbCr 4:2:0 (photos) | RGB (graphiques + alpha)

## Benchmarks (256x256, YCbCr)

| Qualite | Taille | Ratio | DC Layer |
|---------|--------|-------|----------|
| q=50 | 8.9 KB | 4.5% | 2.1 KB |
| **q=85** | **18.3 KB** | **9.5%** | **3.6 KB** |
| q=100 | 68.1 KB | 35.5% | 7.5 KB |

**Client total** : Wasm 45 KB + JS 7 KB = **~52 KB** (gzip ~15 KB)

## Utilisation

### Encoder
```bash
cargo build -p libsps-encode --release
./target/release/sps-encode photo.jpg -q 85 -o photo.sps
```

### Exporter les couches en PNG
```bash
cargo build -p libsps-decode --release --bin sps-layers
./target/release/sps-layers image.sps -o output/
```

### Web Component
```html
<spng-image src="photo.sps" alt="Description" width="800" height="600">
  <noscript><img src="fallback.webp" alt="Description"></noscript>
</spng-image>
<script type="module" src="spng-image.js"></script>
```

### Plugin Vite
```javascript
// vite.config.js
import sps from 'vite-plugin-sps';
export default { plugins: [sps({ quality: 85 })] };

// En code
import hero from './hero.png?sps';
```

### Demo locale
```bash
wasm-pack build --target web crates/libsps-wasm --out-dir ../../web/pkg
cd web && python3 -m http.server 8765
# -> http://localhost:8765/demo.html
```

## Tests

**42/42 tests pass** :
- `libsps-core` (36) : format, DWT, rANS, couleur, PSNR > 30dB
- `libsps-decode` (3) : full decode, DC-only, MSE progressive
- `libsps-encode` (3) : integration, XXH3 verify, layer decompress

```bash
cargo test --workspace
```

## Stack

- **Rust** — Core codec, CLI, decodeur
- **WebAssembly** — wasm-pack, 45 KB optimise
- **Web Components** — Shadow DOM, IntersectionObserver, OffscreenCanvas
- **Vite** — Plugin build-time avec manifest

## Licence

Apache 2.0 — Voir [LICENSE](LICENSE)
