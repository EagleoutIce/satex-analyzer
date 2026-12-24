// Text as HTML shows it, in an element and in an attribute of either quote: the one function every script of the site and
// of the editors' webviews writes a document's text with. Loaded before them.
export {};
declare global {
  interface Window { satexEsc(s: unknown): string }
  var satexEsc: Window['satexEsc'];
}
self.satexEsc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c as '&']);
