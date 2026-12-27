// The library search (search.ts): names ranked as the user types, with typos, parts, initials and the manuals' words.
import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const S = self.satexSearch;
const ROWS = [
  { name: 'section', kind: 'command', files: ['article.cls'], usage: '\\section{⟨title⟩}' },
  { name: 'sectionmark', kind: 'command', files: ['article.cls'] },
  { name: 'includegraphics', kind: 'command', files: ['graphics.sty'], text: 'Include a graphics file.' },
  { name: 'FancyQrLoad', kind: 'command', files: ['fancyqr.sty'] },
  { name: 'fancyqr', kind: 'command', files: ['fancyqr.sty'] },
  { name: 'KOMAoptions', kind: 'command', files: ['scrkbase.sty'] },
  { name: 'figure', kind: 'environment', files: ['article.cls'] },
  { name: 'Figure', kind: 'command', files: ['foo.sty'] },
  { name: 'tl_set:Nn', kind: 'command', files: ['expl3-code.tex'], text: 'Sets ⟨tl var⟩ to contain ⟨tokens⟩.' },
  { name: '/pingu/hat', kind: 'key', files: ['tikzpingus.sty'] },
  { name: 'pgfsetlinewidth', kind: 'command', files: ['pgfcore.code.tex'], text: 'Sets the line width for subsequent strokes.' },
];
const ix = S.prepare(ROWS), first = (q, kind) => S.rank(ix, q, kind)[0]?.r.name;

// Intuition: the name typed is first, a prefix next; a backslash or `\begin{…}` around it changes nothing but the kind.
// Pins `\section` ranked below `\sectionmark`, `\begin{figure}` finding the command `\Figure`.
test('search: exact, prefix, environments', () => {
  assert.equal(first('section'), 'section');
  assert.equal(first('\\sectionm'), 'sectionmark');
  assert.equal(first('\\begin{figure}'), 'figure');
  assert.equal(first('fig', 'command'), 'Figure');
});

// Intuition: what a user half-remembers still finds it: a typo, letters in order, a part of a camel-case name, the initials.
// Pins `\includegraphcs`, `inclgr`, `QrLoad` and `kop` finding nothing.
test('search: typos, letters, parts, initials', () => {
  assert.equal(first('secton'), 'section');
  assert.equal(first('includegraphcs'), 'includegraphics');
  assert.equal(first('inclgr'), 'includegraphics');
  assert.equal(first('qrload'), 'FancyQrLoad');
  assert.equal(first('load'), 'FancyQrLoad');
  assert.equal(first('options'), 'KOMAoptions');
  assert.equal(first('fql'), 'FancyQrLoad');
  assert.equal(first('hat'), '/pingu/hat');
});

// Intuition: words that are no name search the manuals' text; a package's name lists its names.
// Pins `line width` finding nothing because no name holds a space.
test('search: the manuals and packages', () => {
  assert.equal(first('line width'), 'pgfsetlinewidth');
  assert.equal(first('graphics file'), 'includegraphics');
  assert.deepEqual(S.rank(ix, 'fancyqr').map((h) => h.r.name).sort(), ['FancyQrLoad', 'fancyqr']);
  assert.deepEqual(S.rank(ix, ''), []);
});

// Intuition: a query with no hit must say so. A bare "0 of N names" read as a page that failed to load (a user
// typed a manual's word and saw nothing), so the line names the query and what this index is.
test('search page: a query without hit says nothing was found', async () => {
  const el = (extra = {}) => ({ textContent: '', innerHTML: '', value: '', addEventListener() {}, querySelectorAll: () => [], focus() {}, ...extra });
  const nodes = { '#ls-search': el(), '#ls-list': el(), '#ls-total': el(), '#ls-kinds': el() };
  const root = { querySelector: (q) => nodes[q] };
  Object.assign(globalThis, { fetch: async () => ({ ok: true, json: async () => ROWS }), history: { replaceState() {} }, location: { href: 'http://x/search/' } });
  await S.page({ root, index: ['rows'], params: new URLSearchParams('q=zzqqxx') });
  assert.match(nodes['#ls-total'].textContent, /no name matches “zzqqxx”/);
  assert.equal(nodes['#ls-list'].innerHTML, '');
});

// Pins `*nombre*` shown with its stars.
test('search: emphasis renders, the stars of TeX stay', () => {
  assert.equal(S.markup('un *nombre* et **un `*x*`**'), 'un <em>nombre</em> et **un <code>*x*</code>**');
  assert.equal(S.markup('**bold**, \\section* and \\chapter*, 2 * 3 * 4'), '<strong>bold</strong>, \\section* and \\chapter*, 2 * 3 * 4');
});

// Pins `no name matches “"lint”`.
test('search: a quoted query is not quoted again', () => {
  assert.equal(S.nothing('lint'), 'no name matches “lint”');
  assert.equal(S.nothing('"lint'), 'no name matches "lint');
});
