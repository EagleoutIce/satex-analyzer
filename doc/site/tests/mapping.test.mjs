import assert from 'node:assert/strict';
import { test, rng, apply } from './harness.mjs';
import { source } from './gen.mjs';

const E = self.satexPdfEdit, F = self.satexViews.forest;
const DOCS = Array.from({ length: 30 }, (_, k) => source(rng(500 + k)));

test('aligned: monotone, in range, identity on equal lists', () => {
  const R = rng(11), W = ['a', 'lorem', 'ipsum', 'dolor', 'sit', 'consec-', 'tetur', 'here.', '1', 'x'];
  for (let k = 0; k < 400; k++) {
    const toks = Array.from({ length: R.int(12) }, () => R.pick(W)), words = toks.filter(() => R.chance(0.8));
    for (let j = 0; j < R.int(3); j++) words.splice(R.int(words.length + 1), 0, R.pick(W));
    const out = E.aligned(toks, words), got = out.filter((j) => j >= 0);
    assert.equal(out.length, toks.length);
    assert.ok(got.every((j, i) => j < words.length && (i === 0 || j > got[i - 1])), `${toks} | ${words} -> ${out}`);
    assert.deepEqual(E.aligned(toks, toks), toks.map((_, i) => i));
  }
});

test('aligned: a word set in capitals pairs with its source', () => {
  assert.deepEqual(E.aligned(['Plain', 'Title', 'Quokka', 'Words'], ['PLAIN', 'TITLE', 'QUOKKA', 'WORDS']), [0, 1, 2, 3]);
});

test('aligned: a formula glyph never takes a later word', () => {
  const text = 'cost \\(x_{1}\\) and \\(a+b\\) or x more', toks = E.tokens(text, 0, text.length).map((t) => t.t);
  assert.deepEqual(toks, ['cost', 'x1', 'and', 'a+b', 'or', 'x', 'more']);
  assert.deepEqual(E.aligned(toks, ['cost', 'x', '1', 'and', 'a', '+', 'b', 'or', 'x', 'more']), [0, -1, 3, -1, 7, 8, 9]);
  assert.deepEqual(E.aligned(['of', 'x+2y', 'or', 'x'], ['of', 'x', 'y', '2', 'or', 'x']), [0, -1, 4, 5]);
});

test('changed: the longest common start and end, never overlapping', () => {
  const R = rng(12);
  for (let k = 0; k < 500; k++) {
    const was = Array.from({ length: R.int(8) }, () => R.pick('ab')).join(''), a = R.int(was.length + 1), b = Math.min(was.length, a + R.int(3));
    const now = apply(was, [a, b, Array.from({ length: R.int(3) }, () => R.pick('ab')).join('')]);
    const [p, q] = E.changed(was, now), m = Math.min(was.length, now.length);
    assert.ok(p + q <= m);
    assert.equal(was.slice(0, p), now.slice(0, p));
    assert.equal(was.slice(was.length - q), now.slice(now.length - q));
    assert.ok(p === m || was[p] !== now[p], 'the start is longest');
    assert.ok(p + q === m || was[was.length - 1 - q] !== now[now.length - 1 - q], 'the end is longest');
  }
});

test('paragraph: holds the offset, no blank line inside', () => {
  const R = rng(13);
  for (const doc of DOCS) for (let k = 0; k < 40; k++) {
    const at = R.int(doc.length + 1), [p0, p1] = E.paragraph(doc, at);
    if (/^[ \t]*\n/.test(doc.slice(at)) && /\n[ \t]*$/.test(doc.slice(0, at))) continue;
    assert.ok(0 <= p0 && p0 <= at && at <= p1 && p1 <= doc.length, `${p0} ${at} ${p1}`);
    assert.ok(!/\n[ \t]*\n/.test(doc.slice(p0, p1)), JSON.stringify(doc.slice(p0, p1)));
  }
  const t = '\\section{Intro}\nText one.\n\\begin{figure}\n\\caption{Cap}\n\\end{figure}\nAfter.';
  assert.equal(t.slice(...E.paragraph(t, t.indexOf('one'))), 'Text one.', 'between a heading and a float');
  assert.equal(t.slice(...E.paragraph(t, t.indexOf('Intro'))), '\\section{Intro}', 'a heading is its own');
});

test('tokens: ordered, in range, no command names', () => {
  for (const doc of DOCS) {
    const ts = E.tokens(doc, 0, doc.length);
    ts.forEach((t, i) => {
      assert.ok(0 <= t.s && t.s < t.e && t.e <= doc.length && (i === 0 || ts[i - 1].e <= t.s));
      assert.ok(t.t && !/[\\{}$\s]/.test(t.t), JSON.stringify(t));
    });
    assert.ok(!ts.some((t) => /^(emph|textbf|bfseries|footnote|section|begin|end|item)$/.test(t.t)), 'no command names');
  }
  assert.deepEqual(E.tokens('\\label{k} a \\section[S]{L}', 0, 26).map((t) => t.t), ['a', 'L']);
});

test('boundaries: monotone from left to right, a click to the nearest', () => {
  const R = rng(14), width = (s) => [...s].reduce((n, c) => n + (c === 'm' ? 3 : c === 'i' ? 0.5 : 1), 0);
  for (let k = 0; k < 200; k++) {
    const w = Array.from({ length: 1 + R.int(8) }, () => R.pick('mixa')).join(''), l = R.int(100), r = l + 1 + R.int(80);
    const xs = E.boundaries(w, l, r, width);
    assert.equal(xs.length, w.length + 1);
    assert.ok(Math.abs(xs[0] - l) < 1e-9 && Math.abs(xs.at(-1) - r) < 1e-9);
    assert.ok(xs.every((x, i) => i === 0 || x >= xs[i - 1]));
    const x = l + R.float() * (r - l), b = E.boundaryAt(xs, x);
    assert.ok(xs.every((y) => Math.abs(y - x) >= Math.abs(xs[b] - x)));
    const ink = Array.from({ length: 30 }, () => R.int(3)), reach = 1 + R.int(4), at = R.float() * 30;
    const s = E.inkSnap(at, ink, reach);
    assert.ok(s === at || Math.abs(s - at) <= reach + 0.5, `snapped ${at} to ${s} beyond ${reach}`);
  }
});

test('locate: the run found spells the row', () => {
  const R = rng(15), W = ['Hello,', 'world!', 'x', 'ab', 'abc', 'the', 'cat'];
  for (let k = 0; k < 300; k++) {
    const texts = Array.from({ length: 1 + R.int(8) }, () => R.pick(W)), row = texts.join(''), a = R.int(row.length), b = a + R.int(Math.min(5, row.length - a));
    const got = E.locate(texts, row, a, b);
    if (got) assert.equal(got.map(([i, p, q]) => texts[i].slice(p, q)).join(''), row.slice(a, b + 1));
  }
});

test('wordAt and spans: whole words around the caret', () => {
  const R = rng(16);
  for (const doc of DOCS.slice(0, 10)) for (let k = 0; k < 50; k++) {
    const at = R.int(doc.length + 1), w = E.wordAt(doc, at);
    if (!w) continue;
    assert.ok(w[0] <= at && at <= w[0] + w[1].length && /^[\p{L}\p{N}]+$/u.test(w[1]) && doc.startsWith(w[1], w[0]));
    for (const [p, q] of E.spans(doc, w[1])) assert.equal(doc.slice(p, q), w[1]);
  }
});

test('treeNodes: the forest model\'s nodes, level by level', () => {
  const R = rng(17), W = ['A', 'B', 'NP', 'VP', '{x, y}', '$x$', 'the cat'];
  for (let k = 0; k < 100; k++) {
    const t = F.parse('\n[R]\n'), all = [t.root];
    for (let j = 0; j < 1 + R.int(8); j++) { const c = F.addChild(R.pick(all)); c.content = R.pick(W); all.push(c); }
    F.settle(t);
    const body = F.emit(t), doc = `x\n\\begin{forest}${body}\\end{forest}\n`;
    const bfs = [], q = [[t.root, 0]];
    const levels = [];
    const walk = (n, d) => { (levels[d] ??= []).push(n.content.replace(/^\{(.*)\}$/, '$1')); n.children.forEach((c) => walk(c, d + 1)); };
    walk(t.root, 0);
    bfs.push(...levels.flat());
    assert.deepEqual(E.treeNodes(doc, doc.indexOf('\\end{forest}')).map(([a, b]) => doc.slice(a, b)), bfs, body);
    void q;
  }
});

test('shortTitle and bothTitles round-trip', () => {
  const R = rng(18), parts = ['A', ' b', '[x]', '{y}', ']', '\\emph{z}', ' and'];
  for (let k = 0; k < 200; k++) {
    const title = Array.from({ length: 1 + R.int(4) }, () => R.pick(parts)).join(''), cmd = R.pick(['section', 'subsection', 'caption', 'chapter']);
    const text = `x \\${cmd}{${title}} y`, head = 2, st = E.shortTitle(text, head, R.int(title.length + 1));
    assert.ok(st, text);
    const two = apply(text, st);
    assert.equal(E.shortTitle(two, head, 0), null, 'one short title only');
    assert.ok(st[0] + st[3] >= st[0] && st[0] + st[3] <= st[0] + st[2].length, 'the caret in the copy');
    assert.equal(apply(two, E.bothTitles(two, head)), text, two);
    const [[, a, b]] = E.entries({ 'm.tex': two }, 'm.tex', cmd === 'caption' ? 'none' : 'toc').concat([[0, 0, 0]]);
    if (cmd !== 'caption') assert.equal(two.slice(a, b), st[2].slice(1, -1));
  }
});

test('entries: reading order across files', () => {
  const texts = {
    'main.tex': '\\section{One}\n\\input{a}\n% \\section{Gone}\n\\section*{Star}\n\\include{b}\n\\section{Four}\n\\input{a}',
    'a.tex': '\\subsection{Two}\n\\begin{table}\\caption{T}\\end{table}', 'b.tex': '\\section[Short]{Three}\n\\verb|\\section{v}|',
  };
  const got = (k) => E.entries(texts, 'main.tex', k).map(([f, a, b]) => `${f}:${texts[f].slice(a, b)}`);
  assert.deepEqual(got('toc'), ['main.tex:One', 'a.tex:Two', 'b.tex:Short', 'main.tex:Four'], 'a file read twice lists once');
  assert.deepEqual(got('lot'), ['a.tex:T']);
  assert.deepEqual(E.entries(texts, 'missing.tex', 'toc'), []);
});

test('renamed and leaders: idempotent, one line a setting', () => {
  const pre = '\\documentclass{article}\n\\begin{document}\nx\n\\end{document}';
  for (const lang of ['', 'ngerman']) for (const name of ['\\contentsname', '\\listfigurename', '\\figurename']) {
    const once = apply(pre, E.renamed(pre, name, 'V1', lang)), twice = apply(once, E.renamed(once, name, 'V1', lang));
    assert.equal(twice, once, `${name} ${lang}`);
    const other = apply(once, E.renamed(once, name, 'V2', lang));
    assert.equal(other.replace('V2', 'V1'), once);
  }
  for (const kind of ['toc', 'lof', 'lot']) for (const tocloft of [false, true]) for (const what of ['none', '3', 'nopage']) {
    const e = E.leaders(pre, kind, what, tocloft, true);
    if (!e) continue;
    const once = apply(pre, e), again = E.leaders(once, kind, what, tocloft, true);
    assert.equal(apply(once, again), once, `${kind} ${what} ${tocloft}`);
    assert.equal(once.split('\n').length, pre.split('\n').length + 1, 'one line');
  }
});

test('respec: alignment kept, array when used', () => {
  const T = self.satexDialogs.table;
  for (const a of 'lcrpmbXS') for (const w of ['3cm', '.3\\linewidth']) {
    const r = E.respec(a, w);
    if ('XS'.includes(a)) { assert.equal(r, null); continue; }
    assert.ok(r.body.endsWith(`{${w}}`));
    assert.equal(r.array, /[>]|^[mb]/.test(r.body), r.body);
    assert.equal(T.alignOf(r.body), 'lcr'.includes(a) ? 'p' : a);
  }
});

test('snapWidth and resized: snapped, readable, near the drop', () => {
  const R = rng(19), MM = 72 / 25.4, line = 345;
  for (let k = 0; k < 500; k++) {
    const now = 5 + R.float() * 400, fine = R.chance(0.3), was = R.pick([null, '20mm', '3cm', '.3\\linewidth', '2in']);
    const out = E.snapWidth(was, 50, now, line, fine);
    assert.ok(out && E.form(out), `${was} -> ${out}`);
    const bp = E.widthBp(out, line);
    if (was == null || /cm|mm/.test(was)) assert.ok(Math.abs(bp - now) <= (fine ? 0.05 : 0.5) * MM + 1e-6, `${now} -> ${out} (${bp})`);
    if (was && !/linewidth/.test(out)) assert.equal(E.form(out).unit ?? '', E.form(was).unit ?? '', 'the unit kept');
  }
  for (const w of ['3cm', '30mm', '.3\\linewidth', '2in', '12pt']) {
    const up = E.stepped(w, 1, false), down = E.stepped(w, -1, false);
    assert.ok(E.widthBp(up, line) > E.widthBp(w, line) && E.widthBp(down, line) < E.widthBp(w, line), `${down} < ${w} < ${up}`);
    assert.equal(E.stepped(E.stepped(w, 1, true), -1, true), w.replace(/^\./, '.'), 'a fine step there and back');
  }
});

test('tokens: a line break and a control space set no word', () => {
  assert.deepEqual(E.tokens(String.raw`a \\ b\\ \LaTeX\ c`, 0, 99).map((t) => t.t), ['a', 'b', 'c']);
  assert.deepEqual(E.tokens(String.raw`die Stra\ss e da`, 4, 16).map((t) => [t.s, t.e, t.t]), [[4, 13, 'Straße'], [14, 16, 'da']]);
});
test('options: a braced `]` does not end the short title', () => {
  const t = '\\section[{a]b}]{Long}';
  assert.deepEqual(E.entries({ 'm.tex': t }, 'm.tex', 'toc').map(([, a, b]) => t.slice(a, b)), ['{a]b}']);
  assert.equal(apply(t, E.bothTitles(t, 0)), '\\section{a]b}');
  assert.equal(apply('\\section[{y}]{L}', E.bothTitles('\\section[{y}]{L}', 0)), '\\section{{y}}', 'braces no wrap needed stay');
});

test('offsetAt: LSP positions clamp to their line', () => {
  const t = 'ab\ncde\n\nf';
  assert.deepEqual([[0, 0], [0, 2], [0, 9], [1, 1], [1, 3], [2, 0], [2, 5], [3, 1], [3, 9], [9, 0]].map(([line, character]) => E.offsetAt(t, { line, character })), [0, 2, 2, 4, 6, 7, 7, 9, 9, 9]);
  const R = rng(20);
  for (const doc of DOCS.slice(0, 10)) for (let k = 0; k < 50; k++) {
    const at = R.int(doc.length + 1), before = doc.slice(0, at), line = before.split('\n').length - 1, character = at - before.lastIndexOf('\n') - 1;
    assert.equal(E.offsetAt(doc, { line, character }), at, 'offset → position → offset');
  }
});
test('units: words split where math meets text', () => {
  const t = 'Let x42Generally go', math = (i) => i >= 4 && i < 7;
  assert.deepEqual(E.units(t, math).map((m) => [m[0], m.index]), [['Let', 0], ['x42', 4], ['Generally', 7], ['go', 17]]);
  assert.deepEqual(E.units('a b', () => false).map((m) => m[0]), ['a', 'b']);
  assert.deepEqual(E.units('1Quokkas1', () => false, (i) => i === 1 || i === 8).map((m) => [m[0], m.index]), [['1', 0], ['Quokkas', 1], ['1', 8]]);
});
// Intuition: a paragraph whose rows end short of the edge is set ragged. A subscript stands lower than its row, and taken
// for the row after it, it made its own row, the paragraph's last, a short one: the typed line broke too early.
test('textRows: a script is no row of its own', () => {
  const word = (t, y, tall = 10) => ({ w: [1, 0, y - tall, 5, y, t] }), spelled = (toks) => E.textRows(toks).map((r) => r.map((t) => t.w[5]).join(' '));
  assert.deepEqual(spelled([word('by', 40), word('∑', 40), word('i', 43, 7), word('x', 40)]), ['by ∑ x']);
  assert.deepEqual(spelled([word('a', 40), word('i', 43, 7), word('b', 52), word('2', 48, 7), word('c', 64)]), ['a', 'b', 'c']);
});
// Intuition: the build sets the caret in a script as low and as tall as the script, so the preview does too: else the
// caret moved by itself as the build landed.
test('scriptCaret: in a typed formula the caret stands at its script', () => {
  const metric = () => [0.5, 0.4, 0, 0], M = { metric };
  const caret = (src) => {
    const at = src.indexOf('|'), text = src.replace('|', ''), run = E.formulaAt(text, at);
    const pieces = self.satexMath.parts(self.satexMath.layout(text.slice(run.b, run.be), metric)).map((p, i) => ({ math: p.box, M, mg: i > 0 }));
    return E.scriptCaret(text, at, [{}, ...pieces], pieces.length);
  };
  const low = caret('so $\\sum_{i|}$'), high = caret('so $x^{2|}$'), SIZE = 0.7;
  assert.ok(low.y < 0 && high.y > 0, 'lowered in a subscript, raised in a superscript');
  assert.ok(Math.abs(low.size - SIZE) < 1e-9 && Math.abs(high.size - SIZE) < 1e-9, 'as tall as the script');
  assert.ok(caret('$a = x_{ij|}$').x > caret('$a = x_{i|j}$').x, 'after the letter before it');
  assert.equal(caret('$a = x_{i|}$').ix, 3, 'in the piece after the relation');
  for (const src of ['$x|_{i}$', '$x_{i} + y|$', '$\\sum|$']) assert.equal(caret(src), null, `${src}: on the row`);
});
// Intuition: after a formula's closer the caret stands at the formula's end, not at the next word: the preview has it there.
test('inlineEnd: right after a closed inline formula only', () => {
  const at = (src) => E.inlineEnd(src.replace('|', ''), src.indexOf('|'));
  for (const src of ['a $x$| b', 'a \\(x_{1}\\)|  b', '$x$|', '$a$ and $b$|c']) assert.equal(at(src), true, src);
  for (const src of ['a $x|$ b', 'a $|x$ b', 'a |$x$ b', 'a $x$ |b', 'a b|', '$$x$$|', '\\[x\\]|', 'a \\$|', '$a$ and $b|']) assert.equal(at(src), false, src);
});
test('glyphsAt: page glyphs paired with their source', () => {
  const read = (src, glyphs) => E.glyphsAt(src, 0, src.length, [...glyphs]).map((g) => g && src.slice(g[0], g[1]));
  assert.deepEqual(read('a^2 + b_{10} \\leq c', 'a2+b10≤c'), ['a', '2', '+', 'b', '1', '0', '\\leq', 'c']);
  assert.deepEqual(read('\\frac{x}{y}-1', 'xy−1'), ['x', 'y', '-', '1'], 'the page\'s minus is the hyphen typed');
  assert.deepEqual(read('\\begin{equation}E=mc\\end{equation}', 'E=mc(1)').slice(0, 7), ['E', '=', 'm', 'c', null, null, null]);
  const acc = E.glyphsAt('M\\"uller', 0, 8, [...'Müller']);
  assert.deepEqual(acc.map((g) => g[2]), [true, true, true, true, true, true]);
  const R = rng(7), pool = ['x', 'y', '1', '+', '\\alpha', '\\leq', '=', '{z}'];
  for (let k = 0; k < 60; k++) {
    const src = Array.from({ length: 1 + R.int(12) }, () => pool[R.int(pool.length)]).join(' '), got = E.glyphsAt(src, 0, src.length, [...src.replace(/\\alpha/g, 'α').replace(/\\leq/g, '≤').replace(/[ {}]/g, '')]);
    assert.ok(got.every(Boolean), src);
    assert.ok(got.every((g, i) => !i || g[0] >= got[i - 1][1]), src);
  }
});

test('spans: a word written with accent commands is found, a count of letters shown read into its source', () => {
  const line = 'Schr\\"odinger and caf\\\'e au lait.';
  for (const [word, written, units] of [
    ['Schrödinger', 'Schr\\"odinger', ['S', 'c', 'h', 'r', '\\"o', 'd', 'i', 'n', 'g', 'e', 'r']],
    ['café', 'caf\\\'e', ['c', 'a', 'f', '\\\'e']],
    ['lait.', 'lait', ['l', 'a', 'i', 't']],
  ]) {
    const [[p, q]] = E.spans(line, word);
    assert.equal(line.slice(p, q), written);
    assert.equal(E.editable(line, p, q, []), null, written);
    for (let k = 0; k <= units.length; k++) assert.equal(written.slice(0, E.readOffset(written, k)), units.slice(0, k).join(''));
  }
});
