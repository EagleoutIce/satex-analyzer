export {};
declare global {
  interface Window { satexEsc(s: unknown): string }
  var satexEsc: Window['satexEsc'];
}
self.satexEsc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c as '&']);
