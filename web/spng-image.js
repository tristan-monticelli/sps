/**
 * <spng-image> — Web Component for .sps progressive images.
 *
 * Usage:
 *   <spng-image src="photo.sps" alt="Description" width="800" height="600">
 *     <template><img src="fallback.webp" alt="Description" loading="lazy"></template>
 *     <noscript><img src="fallback.webp" alt="Description"></noscript>
 *   </spng-image>
 */

const STYLES = `/* inline critical styles */
:host{display:inline-block;position:relative;overflow:hidden}
canvas{display:block;width:100%;height:100%;object-fit:contain}
.sps-dl{position:absolute;bottom:8px;right:8px;width:32px;height:32px;border:none;border-radius:6px;background:rgba(0,0,0,.55);color:#fff;cursor:pointer;opacity:0;transition:opacity .2s;display:flex;align-items:center;justify-content:center;padding:0;font-size:16px}
:host(:hover) .sps-dl,.sps-dl:focus-visible{opacity:1}
.sps-spin{position:absolute;inset:0;display:flex;align-items:center;justify-content:center;pointer-events:none;transition:opacity .3s}
.sps-spin[hidden]{opacity:0}`;

let sharedWorker = null;
let msgId = 0;
const pending = new Map();

function getWorker() {
  if (!sharedWorker) {
    // Resolve worker.js relative to this script
    const base = new URL('.', import.meta.url);
    sharedWorker = new Worker(new URL('worker.js', base), { type: 'module' });
    sharedWorker.onmessage = (e) => {
      const { id } = e.data;
      const resolve = pending.get(id);
      if (resolve) {
        pending.delete(id);
        resolve(e.data);
      }
    };
  }
  return sharedWorker;
}

function postToWorker(type, data, transfer = []) {
  return new Promise((resolve) => {
    const id = ++msgId;
    pending.set(id, resolve);
    getWorker().postMessage({ id, type, data }, transfer);
  });
}

class SpngImage extends HTMLElement {
  static observedAttributes = ['src', 'alt', 'width', 'height'];

  #canvas = null;
  #ctx = null;
  #shadow = null;
  #observer = null;
  #loaded = false;
  #abortCtrl = null;

  constructor() {
    super();
    this.#shadow = this.attachShadow({ mode: 'open' });
  }

  connectedCallback() {
    // Build Shadow DOM
    const style = document.createElement('style');
    style.textContent = STYLES;

    this.#canvas = document.createElement('canvas');
    this.#canvas.setAttribute('role', 'img');
    this.#canvas.setAttribute('aria-label', this.getAttribute('alt') || '');

    const dlBtn = document.createElement('button');
    dlBtn.className = 'sps-dl';
    dlBtn.setAttribute('aria-label', 'Download image');
    dlBtn.textContent = '\u2913'; // ⤓
    dlBtn.addEventListener('click', () => this.#download());

    this.#shadow.append(style, this.#canvas, dlBtn);

    // IntersectionObserver: lazy load
    this.#observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting && !this.#loaded) {
            this.#load();
          }
        }
      },
      { rootMargin: '200px' }
    );
    this.#observer.observe(this);
  }

  disconnectedCallback() {
    this.#observer?.disconnect();
    this.#abortCtrl?.abort();
  }

  attributeChangedCallback(name, _old, val) {
    if (name === 'alt' && this.#canvas) {
      this.#canvas.setAttribute('aria-label', val || '');
    }
    if (name === 'src' && this.#loaded) {
      this.#loaded = false;
      this.#load();
    }
  }

  async #load() {
    const src = this.getAttribute('src');
    if (!src) return;

    this.#loaded = true;
    this.#abortCtrl?.abort();
    this.#abortCtrl = new AbortController();

    try {
      const resp = await fetch(src, { signal: this.#abortCtrl.signal });
      if (!resp.ok) throw new Error(`fetch ${src}: ${resp.status}`);
      const buffer = await resp.arrayBuffer();

      const result = await postToWorker('decode', buffer, [buffer]);

      if (result.type === 'error') {
        console.error(`[spng-image] decode error: ${result.error}`);
        this.#showFallback();
        return;
      }

      const { width, height } = result;
      this.#canvas.width = width;
      this.#canvas.height = height;

      if (!this.#ctx) {
        this.#ctx = this.#canvas.getContext('2d');
      }

      if (result.type === 'bitmap') {
        this.#ctx.drawImage(result.bitmap, 0, 0);
        result.bitmap.close();
      } else {
        // Pipeline B: raw pixels
        const imgData = new ImageData(
          new Uint8ClampedArray(result.pixels),
          width,
          height
        );
        this.#ctx.putImageData(imgData, 0, 0);
      }

      this.dispatchEvent(new Event('load'));
    } catch (err) {
      if (err.name !== 'AbortError') {
        console.error(`[spng-image] ${err}`);
        this.#showFallback();
      }
    }
  }

  #showFallback() {
    // Activate the <template> fallback if present
    const tpl = this.querySelector('template');
    if (tpl) {
      const clone = tpl.content.cloneNode(true);
      this.appendChild(clone);
    }
  }

  #download() {
    if (!this.#canvas) return;
    this.#canvas.toBlob((blob) => {
      if (!blob) return;
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = (this.getAttribute('src') || 'image').replace(/\.sps$/, '.png');
      a.click();
      URL.revokeObjectURL(url);
    }, 'image/png');
  }
}

if (!customElements.get('spng-image')) {
  customElements.define('spng-image', SpngImage);
}

export default SpngImage;
