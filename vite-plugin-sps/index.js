import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, unlinkSync, mkdirSync, rmdirSync } from 'node:fs';
import { resolve, basename, extname, dirname, join } from 'node:path';

/**
 * vite-plugin-sps — Convert images to .sps at build time.
 *
 * Usage in vite.config.js:
 *   import sps from 'vite-plugin-sps';
 *   export default { plugins: [sps({ quality: 85 })] };
 *
 * In source code:
 *   import hero from './hero.png?sps';
 *   // hero === '/assets/hero-abc123.sps' (hashed public URL)
 *
 * @param {object} [options]
 * @param {number} [options.quality=85] - Encoding quality (1-100)
 * @param {string} [options.encoder] - Path to sps-encode binary (auto-detected)
 */
export default function spsPlugin(options = {}) {
  const quality = options.quality ?? 85;
  let encoderPath = options.encoder ?? null;
  let rootDir;
  const manifest = {};

  function findEncoder() {
    if (encoderPath) return encoderPath;

    const candidates = [
      resolve(rootDir, 'target/release/sps-encode'),
      resolve(rootDir, 'target/debug/sps-encode'),
      resolve(rootDir, '../sps/target/release/sps-encode'),
      resolve(rootDir, '../sps/target/debug/sps-encode'),
    ];

    for (const p of candidates) {
      if (existsSync(p)) {
        encoderPath = p;
        return p;
      }
    }

    try {
      const result = execFileSync('which', ['sps-encode'], { encoding: 'utf8' }).trim();
      if (result) {
        encoderPath = result;
        return encoderPath;
      }
    } catch { /* not in PATH */ }

    throw new Error(
      '[vite-plugin-sps] sps-encode not found. Build with: cargo build -p libsps-encode --release'
    );
  }

  function encodeImage(inputPath) {
    const encoder = findEncoder();
    const tmpDir = join(dirname(inputPath), '.sps-tmp');
    mkdirSync(tmpDir, { recursive: true });
    const outName = basename(inputPath, extname(inputPath)) + '.sps';
    const outPath = join(tmpDir, outName);

    execFileSync(encoder, [inputPath, '-q', String(quality), '-o', outPath], {
      stdio: 'pipe',
    });

    const data = readFileSync(outPath);
    unlinkSync(outPath);
    try { rmdirSync(tmpDir); } catch { /* not empty or already gone */ }
    return data;
  }

  const SPS_RE = /\?sps$/;

  return {
    name: 'vite-plugin-sps',
    enforce: 'pre',

    configResolved(config) {
      rootDir = config.root;
    },

    async resolveId(source, importer) {
      if (!SPS_RE.test(source)) return null;

      const cleanPath = source.replace(SPS_RE, '');
      const resolved = await this.resolve(cleanPath, importer, { skipSelf: true });
      if (!resolved) return null;

      return resolved.id + '?sps';
    },

    load(id) {
      if (!SPS_RE.test(id)) return null;

      const imagePath = id.replace(SPS_RE, '');
      if (!existsSync(imagePath)) {
        this.error(`[vite-plugin-sps] Image not found: ${imagePath}`);
        return null;
      }

      let spsData;
      try {
        spsData = encodeImage(imagePath);
      } catch (err) {
        this.error(`[vite-plugin-sps] Encoding failed: ${err.message}`);
        return null;
      }

      const name = basename(imagePath, extname(imagePath)) + '.sps';

      const refId = this.emitFile({
        type: 'asset',
        name,
        source: spsData,
      });

      manifest[basename(imagePath)] = name;

      return {
        code: `export default import.meta.ROLLUP_FILE_URL_${refId};`,
        map: null,
      };
    },

    generateBundle() {
      if (Object.keys(manifest).length > 0) {
        this.emitFile({
          type: 'asset',
          fileName: 'sps-manifest.json',
          source: JSON.stringify(manifest, null, 2),
        });
      }
    },
  };
}
