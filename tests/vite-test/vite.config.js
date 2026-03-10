import { defineConfig } from 'vite';
import { resolve } from 'node:path';
import sps from '../../vite-plugin-sps/index.js';

export default defineConfig({
  plugins: [
    sps({
      quality: 85,
      encoder: resolve(import.meta.dirname, '../../target/release/sps-encode'),
    }),
  ],
});
