export {};
declare global {
  interface Window { satexEsc(s: unknown): string }
  var satexEsc: Window['satexEsc'];
  interface Window { satexPlace(path: string, line?: number): string }
  var satexPlace: Window['satexPlace'];
}
self.satexEsc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c as '&']);

// TeX Live's repository as cgit shows it: every browser gets it, tug.org's own viewer turns Chrome away
const TREE = 'https://git.texlive.info/texlive/tree/Master/texmf-dist/';

/** A line of a file, `path` as under `texmf-dist`, linked to the source. A file from elsewhere has no link. */
self.satexPlace = (path, line) => {
  const file = `${path.slice(path.lastIndexOf('/') + 1)}${line ? `:${line}` : ''}`;
  if (!path.startsWith('tex/')) return satexEsc(file);
  const at = `${TREE}${encodeURI(path)}${line ? `#n${line}` : ''}`;
  return `<a href="${satexEsc(at)}" target="_blank" rel="noopener" title="${satexEsc(path)}, as TeX Live has it today">${satexEsc(file)}</a>`;
};
