import { load } from './harness.mjs';

/** site.js on a page with nothing on it, once: the page's own wiring fails without a page, its tables and cards are set before it. */
export function loadSite() {
  if (self.satexCards) return;
  const inert = new Proxy(function () {}, { get: (t, k) => (k === Symbol.iterator ? [][Symbol.iterator] : k === 'length' ? 0 : inert), apply: () => inert });
  globalThis.document ??= { documentElement: { dataset: {} }, getElementById: () => null, querySelector: () => ({ dataset: {}, getAttribute: () => null }), querySelectorAll: () => [], addEventListener() {}, createElement: () => inert, head: inert, body: inert };
  globalThis.matchMedia ??= () => ({ matches: false, addEventListener() {} });
  globalThis.location ??= { href: 'http://localhost/' };
  try { load('./site.js'); } catch {}
}
