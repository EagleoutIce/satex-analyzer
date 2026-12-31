export {};
declare global {
  interface Window { satexEsc(s: unknown): string }
  var satexEsc: Window['satexEsc'];
  interface Window { satexCase(name: string, typed: string): number }
  var satexCase: Window['satexCase'];
  interface Window { satexPlace(path: string, line?: number): string }
  var satexPlace: Window['satexPlace'];
  interface Window { satexLanguageFiles(texts: string[]): string[] }
}
self.satexEsc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c as '&']);

/** How `name` is written like what was typed: 0 as typed, 1 begins so, 2 begins so in another case, 3 neither. */
self.satexCase = (name, typed) => name === typed ? 0 : name.startsWith(typed) ? 1
  : name.toLowerCase().startsWith(typed.toLowerCase()) ? 2 : 3;

// TeX Live's repository as cgit shows it: every browser gets it, tug.org's own viewer turns Chrome away
const TREE = 'https://git.texlive.info/texlive/tree/Master/texmf-dist/';

/** A line of a file, `path` as under `texmf-dist`, linked to the source. A file from elsewhere has no link. */
self.satexPlace = (path, line) => {
  const file = `${path.slice(path.lastIndexOf('/') + 1)}${line ? `:${line}` : ''}`;
  if (!path.startsWith('tex/')) return satexEsc(file);
  const at = `${TREE}${encodeURI(path)}${line ? `#n${line}` : ''}`;
  return `<a href="${satexEsc(at)}" target="_blank" rel="noopener" title="${satexEsc(path)}, as TeX Live has it today">${satexEsc(file)}</a>`;
};

/** The files babel looks for by the names a document's options give (`ngerman.ldf`, `babel-ngerman.tex`, a locale's
 * `.ini`): the playground has their sets on demand (build.py `language_sets`). Any word of an option may be a name,
 * what no set holds is no language. */
self.satexLanguageFiles = (texts: string[]): string[] => {
  if (!texts.some((t) => String(t).includes('babel'))) return [];
  const GIVEN = /\\(?:documentclass|usepackage|RequirePackage|PassOptionsToPackage|babelprovide|babelfont)\*?((?:\s*(?:\[[^\]]*\]|\{[^{}]*\}))+)/g;
  const words = texts.flatMap((t) => [...String(t).matchAll(GIVEN)].flatMap((m) => m[1]!.match(/[A-Za-z][\w-]*/g) ?? []));
  return [...new Set(words)].flatMap((w) => [`${w}.ldf`, `babel-${w}.tex`, `babel-${w}.ini`]);
};
