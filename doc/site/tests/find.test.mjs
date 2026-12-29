import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { load, test } from './harness.mjs';

const DOCS = [['guide.html#label', 'Docs', 'Labels', 'how \\label writes the number'], ['wiki/lints.html#unused-label', 'Lint rules', 'unused-label', 'a \\label nobody asks for']];
const FOUND = {
  commands: [{ name: '\\labelsep', by: ['latex'] }, { name: '\\Label', by: ['x'] }, { name: '\\label', by: ['latex', 'a', 'b', 'c', 'd'] }, { name: 'env:label', by: ['y'] }, { name: 'key:/x/label', by: ['z'] }],
  packages: [{ name: 'latex', short: 'the kernel' }],
};
const tick = async () => { for (let i = 0; i < 5; i++) await new Promise((ok) => setTimeout(ok)); };

/** The site's script on a page of its own, only as much of one as the search touches. */
function site({ database = true, find = async () => FOUND, docs = true } = {}) {
  const inert = new Proxy(function () {}, { get: (t, k) => (k === Symbol.iterator ? [][Symbol.iterator] : k === 'length' ? 0 : inert), apply: () => inert });
  const heard = (o) => Object.assign(o, { on: {}, addEventListener(k, f) { (this.on[k] ??= []).push(f); }, say(k, e = {}) { for (const f of this.on[k] ?? []) f(e); } });
  let links = [], html = '';
  const gone = [];
  const hits = heard({
    querySelector: (q) => (q.includes('aria-selected') ? links.find((a) => a.picked) : links[0]) ?? null, querySelectorAll: () => links,
    get innerHTML() { return html; },
    set innerHTML(v) {
      html = v;
      links = [...v.matchAll(/<a role="option" id="([^"]+)" href="([^"]+)"/g)].map(([, id, href]) => ({ id, picked: false, getAttribute: () => href.replaceAll('&amp;', '&'), setAttribute(_, on) { this.picked = on === 'true'; }, scrollIntoView() {}, click: () => gone.push(href) }));
    },
  });
  const input = heard({ value: '', selectionStart: 0, selectionEnd: 0, setAttribute() {}, removeAttribute() {}, select() {}, focus() {} });
  const box = heard({ open: false, setAttribute() {}, querySelector: (q) => (q === 'input' ? input : hits), showModal() { this.open = true; }, close() { this.open = false; } });
  const button = heard({});
  const real = {
    querySelector: (q) => (q.includes('satex-docs') ? { content: 'http://x/docs.json' } : q.includes('db/index.html') ? database ? { href: 'http://x/db/index.html' } : null : q.startsWith('meta') || q.startsWith('.') || q.startsWith('#') ? null : inert),
    querySelectorAll: (q) => (q === '[data-docs-search]' ? [button] : []), createElement: (t) => (t === 'dialog' ? box : inert),
    getElementById: () => null, addEventListener() {}, currentScript: { src: 'http://x/site.js' },
  };
  const keep = ['document', 'window', 'fetch', 'addEventListener', 'sessionStorage', 'matchMedia', 'location'].map((k) => [k, globalThis[k]]), find_ = self.satexTexlive.find_;
  const asked = [];
  Object.assign(globalThis, {
    document: new Proxy(real, { get: (t, k) => t[k] ?? inert }), window: globalThis, addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }),
    sessionStorage: { getItem: () => null, removeItem() {}, setItem() {} }, location: { href: 'http://x/', pathname: '/', hash: '' },
    fetch: async (u) => { asked.push(String(u)); return { ok: docs || !String(u).endsWith('docs.json'), json: async () => String(u).endsWith('now.json') ? { data: 'data/a.json', scripts: [] } : DOCS }; },
  });
  self.satexTexlive.find_ = () => find;
  try { load('./site.js'); } catch { }
  const done = () => { for (const [k, v] of keep) globalThis[k] = v; self.satexTexlive.find_ = find_; };
  const type = async (q) => { input.value = q; input.selectionStart = input.selectionEnd = q.length; input.say('input'); await tick(); };
  const key = (k) => box.say('keydown', { key: k, target: input, preventDefault() {} });
  const chosen = () => links.find((a) => a.picked)?.getAttribute();
  return { input, box, button, type, key, chosen, asked, gone, html: () => html, links: () => links.map((a) => a.getAttribute()), done };
}

test('site search: nothing of the database is read before a search, groups and order', async () => {
  const s = site();
  try {
    assert.deepEqual(s.asked, []);
    s.button.say('click');
    await s.type('\\label');
    const titles = [...s.html().matchAll(/class="docs-group">([^<]+)</g)].map((m) => m[1]);
    assert.deepEqual(titles, ['Commands', 'Environments', 'Keys and functions', 'Packages', 'Docs', 'Lint rules']);
    assert.deepEqual(s.links().slice(0, 3), ['\\label', '\\Label', '\\labelsep'].map((n) => `http://x/db/index.html#q=${encodeURIComponent(n)}`));
    assert.match(s.html(), /\\begin\{/);
    assert.match(s.html(), /from latex, a, b, c and 1 more/);
  } finally { s.done(); }
});

test('site search: keyboard, and a choice stays when the database comes later', async () => {
  let give;
  const s = site({ find: () => new Promise((ok) => { give = ok; }) });
  try {
    s.button.say('click');
    await s.type('label');
    assert.match(s.html(), /Looking in the database/);
    assert.equal(s.chosen(), 'http://x/guide.html#label');
    s.key('ArrowDown');
    assert.equal(s.chosen(), 'http://x/wiki/lints.html#unused-label');
    give(FOUND);
    await tick();
    assert.equal(s.chosen(), 'http://x/wiki/lints.html#unused-label');
    s.key('Enter');
    assert.deepEqual(s.gone, ['http://x/wiki/lints.html#unused-label']);
    s.input.selectionStart = 0;
    s.key('ArrowUp');
    assert.equal(s.chosen(), s.links().at(-2));
  } finally { s.done(); }
});

test('site search: without a database, or without the docs index', async () => {
  const none = site({ database: false });
  try {
    none.button.say('click');
    await none.type('label');
    assert.doesNotMatch(none.html(), /database|Commands|Packages/);
    assert.deepEqual(none.asked.filter((u) => u.includes('db/')), []);
  } finally { none.done(); }
  const lost = site({ docs: false });
  try {
    lost.button.say('click');
    await lost.type('label');
    assert.match(lost.html(), /search index could not be loaded/);
    assert.match(lost.html(), /Commands/);
  } finally { lost.done(); }
});

test('site frame: every page with a body of its own takes the header and footer', () => {
  const read = (f) => readFileSync(new URL(`../${f}`, import.meta.url), 'utf8');
  for (const f of ['draw.html', 'search.html', 'texlive.html']) for (const part of ['{{header}}', '{{footer}}', 'name="satex-docs"']) assert.ok(read(f).includes(part), `${f} lacks ${part}`);
  assert.match(read('template.html'), /<nav id="site-nav"[^]*\{\{texlivenav\}\}[^]*<\/nav>/);
  assert.doesNotMatch(read('build.py'), /if name == "draw\/index.html"/);
});
