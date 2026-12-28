import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test, load } from './harness.mjs';

const SITE = new URL('../', import.meta.url);
test("the layers of both viewers: one catalogue, grouped alike, kept per viewer", async () => {
load('./layers.js');
const layers = self.satexLayers;
const TYPESET = ['envs', 'keys', 'boxes', 'glue', 'ligs', 'findings', 'maybe'], PDF = ['envs', 'keys', 'glue', 'geometry', 'figures', 'findings', 'bad'];
assert.deepEqual(layers.groups(TYPESET), [['structure', 'Structure', ['envs', 'keys']], ['layout', 'Layout', ['boxes', 'glue', 'ligs']], ['analysis', 'Analysis', ['findings', 'maybe']]]);
for (const k of TYPESET.filter((k) => PDF.includes(k))) {
  const where = (ids) => layers.groups(ids).find((g) => g[2].includes(k))[0];
  assert.equal(where(TYPESET), where(PDF), k);
}
assert.deepEqual(layers.groups(['maybe', 'envs']).map((g) => g[0]), ['structure', 'analysis'], 'an empty group is left out');
const about = Object.fromEntries(PDF.map((k) => [k, `about ${k}`]));
const markup = layers.html(about, { glue: true }, { prefix: 'pdf-layer', facets: new Set(['glue']) });
assert.deepEqual([...markup.matchAll(/class="layer-label">(\w+)</g)].map((m) => m[1]), ['Structure', 'Layout', 'Analysis']);
assert.deepEqual([...markup.matchAll(/id="pdf-layer-(\w+)"/g)].map((m) => m[1]), ['envs', 'keys', 'glue', 'geometry', 'figures', 'findings', 'bad']);
assert.match(markup, /id="pdf-layer-glue" data-layer="glue" checked/);
assert.doesNotMatch(markup, /id="pdf-layer-envs" data-layer="envs" checked/);
assert.deepEqual([...markup.matchAll(/data-fold="(\w+)"/g)].map((m) => m[1]), ['glue']);
const kept = new Map(), store = { get: (k) => kept.get(k) ?? null, set: (k, v) => kept.set(k, v) };
const on = layers.state('typeset', { glue: false, maybe: true, keys: false }, store, { keys: true });
assert.deepEqual(on, { glue: false, maybe: true, keys: true });
let applied = null;
const root = { addEventListener: (_, f) => { root.fire = f; } };
layers.wire(root, 'typeset', on, store, (k) => { applied = k; });
root.fire({ target: { dataset: { layer: 'glue' }, checked: true } });
root.fire({ target: { dataset: { layer: 'nothing' }, checked: true } });
assert.equal(applied, 'glue');
assert.deepEqual(kept.get('layers-typeset'), { glue: true, maybe: true, keys: true });
assert.equal(kept.get('layers-pdf'), undefined);
assert.deepEqual(layers.state('typeset', { glue: false, maybe: true, keys: false }, store, { keys: false, glue: false }), { glue: true, maybe: true, keys: true }, 'the store wins over older keys');
assert.deepEqual(layers.length(' 1in'), { pt: 72.27, num: 1, unit: 'in' });
assert.equal(layers.length('2pc').pt, 24);
assert.equal(layers.length('1em'), null);
assert.equal(layers.length('1.5em', { em: 10 }).pt, 15);
assert.deepEqual([layers.length('0cm'), layers.length('cm'), layers.length('-1pt')], [null, null, null]);
assert.deepEqual(layers.groups(['grid', 'glue', 'geometry']), [['layout', 'Layout', ['glue', 'geometry', 'grid']]]);
});
test('the Typeset Show menu: switches to classes', async () => {
  const L = self.satexLayers, d = L.showDefaults();
  assert.deepEqual(Object.keys(d), Object.keys(L.SHOW));
  assert.equal(d.parskip, true, 'on by default');
  assert.equal(d.indent, true, 'the run reports each paragraph\'s indent: on');
  assert.equal(d.index, false, 'not reported by the run yet: off');
  assert.deepEqual(L.showClasses(d), Object.keys(L.SHOW).filter((k) => L.SHOW[k][2] && L.SHOW[k][3]).map((k) => `ts-show-${k}`));
  assert.deepEqual(L.showClasses({ ...d, parskip: false, justify: true, numbers: true }).filter((c) => /parskip|justify|numbers/.test(c)), ['ts-show-justify'], 'off drops its class, a switch not ready never adds one');
  const store = new Map(), S = { get: (k) => store.get(k), set: (k, v) => store.set(k, v) };
  store.set('layers-typeset-show', { colors: false });
  assert.equal(L.state('typeset-show', d, S).colors, false, 'kept per viewer');
  const h = L.showHtml(d);
  assert.equal((h.match(/role="switch"/g) ?? []).length, Object.keys(L.SHOW).length);
  assert.ok(/id="typeset-show-numbers"[^>]*disabled/.test(h), 'a switch not ready is disabled');
});
test('the Typeset indent comes from the row facts', async () => {
  const L = self.satexLayers;
  assert.equal(L.indentOf({ indented: true, indent: 12, parindent: 15 }), 12, 'what was set wins');
  assert.equal(L.indentOf({ indented: true, parindent: 15 }), 15, 'else \\parindent');
  assert.equal(L.indentOf({ indented: false, parindent: 15 }), 0, '\\noindent and after a heading: none');
  assert.equal(L.indentOf({ parindent: 15 }), null, 'not known: no indent drawn');
});
test('glue labels: short form', async () => {
  const L = self.satexLayers;
  assert.equal(L.glueShort('3.33333pt plus 1.66667pt minus 1.11111pt'), '3.33+1.67−1.11pt');
  assert.equal(L.glueShort('0pt plus 1fil'), '0pt+1fil', 'units differ: each said');
  assert.equal(L.glueShort('12.0pt'), '12pt');
  assert.equal(L.glueShort('2pt minus 1pt'), '2−1pt');
  assert.equal(L.glueShort('end · 253.6pt'), 'end · 253.6pt');
  assert.equal(L.glueShort('centred · 12.345pt each side'), 'centred · 12.35pt each side');
});
test('glue labels: collisions moved or elided', async () => {
  const L = self.satexLayers, R = (l, t, r, b) => ({ l, t, r, b });
  assert.deepEqual(L.fitLabels([R(0, 10, 50, 20), R(40, 10, 90, 20)], [], []), [0, 10], 'the second moves a height down');
  assert.deepEqual(L.fitLabels([R(0, 10, 50, 20)], [], [R(0, 10, 50, 20), R(0, 20, 50, 30)]), [-10], 'above: the spot over no ink');
  assert.deepEqual(L.fitLabels([R(0, 10, 50, 20)], [R(0, 0, 50, 40)], []), [null], 'no free spot: elided');
  assert.deepEqual(L.fitLabels([R(0, 10, 50, 20), R(0, 10, 50, 20), R(0, 10, 50, 20), R(0, 10, 50, 20), R(0, 10, 50, 20)], [], []), [0, 10, -10, 20, null]);
});
test('math layer: spans from the SyncTeX math records', async () => {
  const L = self.satexLayers, B = (kind, x, y, w = 0, h = 0, d = 0) => ({ page: 1, file: 'a.tex', line: 3, kind, x, y, w, h, d });
  const boxes = [B('(', 70, 100, 300, 7, 2), B('(', 70, 112, 300, 7, 2), B('$', 100, 100), B('$', 130, 100), B('$', 340, 100), B('$', 90, 112)];
  assert.deepEqual(L.mathSpans(boxes).map((s) => [s.l, s.r, s.t, s.d]), [[100, 130, 93, 102], [340, 370, 93, 102], [70, 90, 105, 114]]);
  assert.deepEqual(L.mathSpans([B('$', 10, 50)]), [], 'an unpaired record: no span');
  assert.deepEqual(L.mathSpans([B('$', 200, 150), B('(', 200, 150, 120, 8, 3), B('$', 320, 150)]), []);
  const D = (x, y, w, line) => ({ page: 2, file: 'ch/a.tex', line, kind: '(', x, y, w, h: 8, d: 3 });
  assert.deepEqual(L.mathSpans([D(70, 200, 300, 33), D(150, 200, 100, 33), D(160, 195, 20, 33), D(70, 300, 300, 40)], [['a.tex', 31, 33]]).map((s) => [s.page, s.l, s.r, s.t, s.d]), [[2, 150, 250, 187, 203]]);
});
test('every layer has a themed swatch', async () => {
  const css = readFileSync(new URL('style.css', SITE), 'utf8');
  for (const k of Object.keys(self.satexLayers.LAYERS)) {
    const rule = new RegExp(`\\.sw-${k} \\{([^}]*)\\}`).exec(css);
    assert.ok(rule, `.sw-${k} missing`);
    assert.doesNotMatch(rule[1], /#[0-9a-f]{3,8}\b/i, `.sw-${k} names a bare colour, not a token`);
  }
});
test('runs of one key', async () => {
  const L = self.satexLayers;
  assert.deepEqual(L.runsBy(['inline', 'inline', null, 'display', 'display', 'inline'], (x) => x), [['inline', 0, 1], ['display', 3, 4], ['inline', 5, 5]]);
  assert.deepEqual(L.runsBy([null, ''], (x) => x), []);
});
test('a line of one text in another: above, below and inside an edit', async () => {
  const { lineMap } = self.satexLayers, text = (...l) => l.join('\n');
  const from = text('a', 'b', 'c', 'd', 'e'), same = lineMap(from, from);
  assert.deepEqual([1, 3, 5].map((n) => [same(n), same.changed(n)]), [[1, false], [3, false], [5, false]], 'the same text: every line its own');
  const grown = lineMap(from, text('a', 'b', 'c typed', 'and wrapped', 'd', 'e'));
  assert.deepEqual([1, 2, 3, 4, 5].map(grown), [1, 2, 3, 5, 6]);
  assert.deepEqual([1, 2, 3, 4, 5].map(grown.changed), [false, false, true, false, false]);
  const cut = lineMap(from, text('a', 'e'));
  assert.deepEqual([1, 2, 3, 4, 5].map(cut), [1, 2, 2, 2, 2]);
  assert.deepEqual([1, 2, 3, 4, 5].map(cut.changed), [false, true, true, true, false]);
  const typed = lineMap(from, text('a', 'b', 'c!', 'd', 'e'));
  assert.deepEqual([2, 3, 4].map((n) => [typed(n), typed.changed(n)]), [[2, false], [3, true], [4, false]]);
  const rep = lineMap(text('x', 'x', 'x'), text('x', 'x', 'x', 'x'));
  assert.ok([1, 2, 3].every((n) => rep(n) >= n && rep(n) <= n + 1), 'a line among equals stays or moves by the one added');
});

{
  const L = self.satexLayers, R = (l, t, r, b) => ({ l, t, r, b });
  assert.equal(L.fitChip(R(0, 10, 50, 20), [], []), 0);
  assert.equal(L.fitChip(R(0, 10, 50, 20), [], [R(0, 10, 50, 20)]), -10, 'a word under it: up');
  assert.equal(L.fitChip(R(0, 10, 50, 20), [R(0, 0, 50, 20)], [R(0, -10, 50, 10)]), -30, 'a chip and a word above: past both');
}
