// TikZ frames and names in the page writers (pdfedit.ts `satexTikzMove`): where picture, scope, path and node keys put a
// node on the page, moves that land where the drag went under every frame, and new node names that clash with none.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test, rng, apply } from './harness.mjs';

const T = self.satexTikzMove, PA = self.satexPageActions;
const wrap = (s, o = '') => `\\begin{tikzpicture}${o}\n${s}\n\\end{tikzpicture}`;
const FIX = JSON.parse(readFileSync(new URL('./fixtures/tikz-frames.json', import.meta.url), 'utf8'));
/** Node `n`'s centre on the page in cm from the picture's origin: its point through its frame, then its own keys left
 * to right from the page's frame (its picture's under `transform shape`), a shift moving along the turns before it. */
function centre(n) {
  const p = T.onPage(n.pic, n.at ? [T.cm(n.at[0], n.pic.x), T.cm(n.at[1], n.pic.y)] : [0, 0]), shape = n.opts.includes('transform shape') || n.pic.shape;
  const e = shape ? T.onPage(n.pic, [1, 0], true) : [1, 0], f = shape ? T.onPage(n.pic, [0, 1], true) : [0, 1], t = [0, 0];
  for (const o of n.opts) {
    const [k, v] = o.split('=').map((x) => x.trim());
    if (k === 'rotate') { const a = v * Math.PI / 180, [e0, f0] = [[...e], [...f]]; for (const j of [0, 1]) { e[j] = Math.cos(a) * e0[j] + Math.sin(a) * f0[j]; f[j] = -Math.sin(a) * e0[j] + Math.cos(a) * f0[j]; } }
    if (k === 'xshift' || k === 'yshift') { const d = T.cm(T.len(v), 2.54 / 72.27), b = k === 'xshift' ? e : f; t[0] += d * b[0]; t[1] += d * b[1]; }
  }
  return p && [p[0] + t[0], p[1] + t[1]];
}
const near = (a, b, tol, what) => assert.ok(Math.hypot(a[0] - b[0], a[1] - b[1]) <= tol, `${what}: ${a} vs ${b}`);

// Intuition: a drag writes coordinates in the frame the node stands in; if that frame is wrong, the node lands elsewhere
// with no error. The fixture's centres are pdflatex's own (tikz-frames.gen.mjs): scale, xscale=-1, rotate, shift,
// cm, slants, units, a style, nested scopes, path keys. Pins scopes that hid their first node and frames that read
// only the picture's scale.
test('frames: every node where pdflatex puts it', () => {
  for (const [tex, want] of FIX.cases) {
    const n = T.nodes(`${FIX.style}\n${tex}`).find((m) => m.name === 'n');
    assert.ok(n, `found under its scopes: ${tex}`);
    near(centre(n), want, 2e-3, tex);
  }
});

// Intuition: a move by a page distance lands that far on the page, a move to a place lands there, whatever the frame
// (checked against pdflatex for this family when written: all 320 moves). Pins `[xscale=-1]` moving left for a drag
// right, `scope[scale=2]` moving twice as far, and a shift written after `rotate=20` turning with the node.
test('frames: moves land where asked under every frame', () => {
  const R = rng(1221);
  for (const [tex] of FIX.cases) {
    const text = `${FIX.style}\n${tex}`, n = T.nodes(text).find((m) => m.name === 'n'), stmt = text.slice(n.from, n.to), c0 = centre(n);
    const d = [(R.int(41) - 20) / 10, (R.int(41) - 20) / 10], to = [(R.int(41) - 20) / 10, (R.int(41) - 20) / 10];
    // free: to 0.01 mm in the node's own units, which a frame may stretch up to 3 times here
    for (const [m, aim] of [[{ by: d, free: true }, [c0[0] + d[0], c0[1] + d[1]]], [{ to, free: true }, to]]) {
      const r = T.move(stmt, n.i, n.pic, m), now = text.slice(0, n.from) + r.text + text.slice(n.to), n2 = T.nodes(now).find((q) => q.name === 'n');
      const c = centre(n2);
      near(c, aim, 5e-3, `${JSON.stringify(m)} ${r.text}`);
      near(m.by ? [c0[0] + r.by[0], c0[1] + r.by[1]] : r.by, c, 1e-6, `what it says it did: ${r.text}`);
    }
  }
});

// Intuition: scopes, layers, style sets and loops are no statements of their own: the node after an opener is found,
// and a closed scope's keys stop at its end. Pins `\begin{scope}[…] \node …;` read as one statement that is no node, and
// a loop's body swallowing the node after it.
test('frames: scope openers, layers, style sets and loops are no statements', () => {
  const text = wrap([
    '\\node (a) at (1,0) {A};', '\\begin{scope}[scale=2] \\node (b) at (1,0) {B};', '  \\begin{scope}[shift={(1,0)}] \\node (c) {C}; \\end{scope}',
    '  \\node (d) at (1,0) {D}; \\end{scope}', '{[xshift=1cm] \\node (e) {E};}', '\\begin{pgfonlayer}{background} \\node (f) {F}; \\end{pgfonlayer}',
    '\\tikzset{s/.style={red}} \\node (g) {G};', '\\foreach \\i in {1,2} { \\node at (\\i,3) {\\i}; } \\node (h) at (0,1) {H};',
    '\\foreach \\i in {1,2} \\foreach \\j in {1} \\node at (\\i,\\j) {x}; \\node (k) {K};'].join('\n'));
  const at = Object.fromEntries(T.nodes(text).map((n) => [n.name, centre(n)]));
  assert.deepEqual(Object.keys(at), ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'k']);
  assert.deepEqual([at.a, at.b, at.c, at.d, at.e, at.f, at.h, at.k], [[1, 0], [2, 0], [2, 0], [2, 0], [1, 0], [0, 0], [0, 1], [0, 0]]);
});

// Intuition: a frame the model cannot follow (a macro value, `transform canvas`, a basic-layer transform) must never
// get coordinates computed as if it were plain; the node still moves exactly by a shift, which TikZ reads in the page's
// units. Pins `scale=\s` read as 1.
test('frames: an unknown frame says why and moves by page shifts only', () => {
  for (const [o, why] of [['[scale=\\s]', 'scale=\\s'], ['[transform canvas={scale=2}]', 'transform canvas'], ['[rotate=2*15]', 'rotate']]) {
    const text = wrap(`\\begin{scope}${o}\n\\node (a) at (1,0) {A};\n\\end{scope}`), n = T.nodes(text)[0], stmt = text.slice(n.from, n.to);
    assert.equal(n.pic.tf, null, o);
    assert.match(n.pic.why, new RegExp(why.replace(/[\\*]/g, '\\$&')), o);
    assert.equal(T.move(stmt, 0, n.pic, { by: [0.5, 0] }).text, '\\node[xshift=5mm] (a) at (1,0) {A};', `${o}: a page shift`);
    assert.equal(T.move(stmt, 0, n.pic, { to: [1, 1] }), null, `${o}: no place in an unknown frame`);
    assert.equal(T.move(stmt, 0, { ...n.pic, shape: true }, { by: [0.5, 0] }), null, `${o}: a shift that turns with an unknown frame`);
  }
  const low = T.nodes(wrap('\\pgftransformshift{\\pgfpoint{1cm}{0cm}}\n\\node (a) at (1,0) {A};'))[0];
  assert.equal(low.pic.tf, null, 'a basic-layer transform');
});

// Intuition: a new name must clash with no name the picture can already mean, in any form TikZ declares one, nor with
// another name the same action hands out. Pins `x` given while `\coordinate (x)` exists, and one name for both ends.
test('names: fresh against every declaring form, macros, and the same action', () => {
  const forms = ['\\node (a) {}', '\\coordinate (b) at (1,1)', '\\draw (0,0) coordinate (c) -- (1,0)', '\\node[name=d] {}', '\\node[alias=e] (e0) {}',
    '\\path (0,0) node (f) {}', '\\pic (g) {p}', '\\draw (0,0) node[draw] (h) {} -- (i.east)'];
  const R = rng(1222);
  for (let k = 0; k < 200; k++) {
    const pickd = forms.filter(() => R.chance(0.5)), text = wrap(pickd.map((f) => `${f};`).join('\n')), used = T.names(text);
    const declared = pickd.flatMap((f) => [...f.matchAll(/\((\w+)(?:\.\w+)?\)|(?:name|alias)=(\w+)/g)].map((m) => m[1] ?? m[2]));
    const got = Array.from({ length: 4 }, () => T.fresh(used, R.pick(['a', 'b', 'Node 1', 'x', '', 'e'])));
    for (const g of got) assert.ok(g && !declared.includes(g), `${g} clashes in\n${text}`);
    assert.equal(new Set(got).size, got.length, `one action, distinct names: ${got}`);
  }
  // a loop's names: none from its stem; a name a macro gives whole: none is sure
  assert.doesNotMatch(T.fresh(T.names(wrap('\\foreach \\i in {1,2} \\node (n\\i) at (\\i,0) {};')), 'n'), /^n/);
  assert.equal(T.fresh(T.names(wrap('\\foreach \\i in {a,b} \\node (\\i) {};')), 'a'), null);
  assert.equal(T.fresh(T.names(wrap('\\coordinate (x) at (1,1);')), 'x'), 'x2');
});

// Intuition: "Add edge" between two unnamed nodes names each once, differently, and never as an existing coordinate;
// two ends in one statement get both names in one rewrite. Pins `\draw[->] (node) -- (node);`, an edge from a node
// to itself that pdflatex compiles silently.
test('names: an edge between unnamed nodes gets two new names', () => {
  const ctxOf = (text, other) => { const c = { text, all: text, facts: null, writes: [], toasts: [], write: (e) => c.writes.push(e), toast: (m) => c.toasts.push(m), pick: (_, done) => done(other) }; return c; };
  const edit = (text, edits) => edits.sort((a, b) => b.from - a.from).reduce((t, e) => apply(t, [e.from, e.to, e.now]), text);
  for (const body of ['\\node[draw] at (0,0) {Node 1};\n\\node[draw] at (2,0) {Node 2};\n\\coordinate (node) at (1,1);', '\\draw (0,0) node {Node} -- (2,0) node {Node};']) {
    const text = wrap(body), [n, m] = T.nodes(text), c = ctxOf(text, m);
    PA.groups({ kind: 'tikz-node', n }, c).find((g) => g.title === 'Arrange').items.find((i) => i.label.startsWith('Add edge')).run();
    const now = edit(text, c.writes[0]), [a, b] = T.nodes(now).map((q) => q.name), edge = T.edges(now).at(-1).segs[0];
    assert.ok(a && b && a !== b && !(body.includes('(node)') && [a, b].includes('node')), `${a}, ${b}\n${now}`);
    assert.deepEqual([edge.a, edge.b], [a, b], now);
  }
});

// Intuition: the statement walk runs on every keystroke's text, half-typed pictures included: it must end and never
// throw, whatever is open. Pins loops without a body and unclosed scopes that walked back to the start.
test('frames: half-typed pictures end and parse', () => {
  const R = rng(1223), bits = ['\\begin{scope}[', 'scale=2]', '\\end{scope}', '{', '}', '[', ']', '(', ')', ';', '\\foreach \\i in ', '{1,2}', '\\foreach \\x in \\l ', '\\node (a) at (1,0) {A}', '\\draw (0,0) -- ', 'node {x}', '\\tikzset{', '\\pgftransformshift{', ' in ', '%', '\n'];
  for (let k = 0; k < 2000; k++) {
    const body = Array.from({ length: 1 + R.int(12) }, () => R.pick(bits)).join(' '), text = wrap(body, R.chance(0.3) ? '[rotate=10' : '');
    for (const n of T.nodes(text)) assert.ok(n.from >= 0 && n.to <= text.length && n.from < n.to, body);
    T.edges(text);
  }
});
