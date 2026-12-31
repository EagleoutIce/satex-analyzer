import assert from 'node:assert/strict';
import { test, rng } from './harness.mjs';

const E = self.satexPdfEdit;
// A missing `reflow` is reported as skipped, never passed silently.
const spec = (name, f) => test(name, () => {
  if (typeof E.reflow !== 'function') { console.log(`  skipped (no pdfedit reflow yet): ${name}`); return; }
  f();
});
const p = (n, gap = 3, extra = {}) => ({ n, gap, ...extra });
const LINE = { right: 100, left: 0, indent: 15, skip: 12, parskip: 0, rows: [] };
const shape = (flow) => flow.rows.map((r) => `${r.from}@${r.x}:${r.out.map((o) => o.x).join(',')}${r.par ? ' par' : ''}${r.dy ? ` dy${r.dy}` : ''}`);

spec('exact fit stays on the row', () => {
  assert.deepEqual(shape(E.reflow([p(47, 0), p(50)], 0, LINE)), ['-2@0:0,50']);
});
spec('overflow starts a new row', () => {
  assert.deepEqual(shape(E.reflow([p(47, 0), p(51)], 0, LINE)), ['-2@0:0', '-1@0:0 dy12']);
});
spec('overflow runs into the next page row', () => {
  const line = { ...LINE, rows: [{ x: 5, pieces: [p(20), p(20)] }] };
  const f = E.reflow([p(60, 0), p(39)], 0, line);
  assert.deepEqual(shape(f), ['-2@0:0', '0@5:5,47,70']);
  assert.deepEqual(f.freed, []);
});
spec('display: the short skip after a short row', () => {
  const d = (x) => ({ n: 20, gap: 0, disp: 8, dshort: 0, ...x });
  assert.deepEqual(shape(E.reflow([p(10, 0), d()], 0, LINE)), ['-2@0:0', '-1@40:40 dy12']);
  assert.deepEqual(shape(E.reflow([p(95, 0), d()], 0, LINE)), ['-2@0:0', '-1@40:40 dy20']);
});
spec('Enter: a new indented paragraph', () => {
  const f = E.reflow([p(10, 0), p(10, 3, { par: true }), p(10)], 0, { ...LINE, parskip: 4 });
  assert.deepEqual(shape(f), ['-2@0:0', '-1@15:15,28 par dy16']);
});
spec('a piece wider than the line stands alone', () => {
  assert.deepEqual(shape(E.reflow([p(10, 0), p(150), p(10)], 0, LINE)), ['-2@0:0', '-1@0:0 dy12', '-1@0:0 dy12']);
});
spec('a zero-width piece never breaks', () => {
  assert.deepEqual(shape(E.reflow([p(100, 0), p(0, 0)], 0, LINE)), ['-2@0:0,100']);
});
spec('pull: words move up after a deletion, emptied rows freed', () => {
  const line = { ...LINE, pull: true, rows: [{ x: 0, pieces: [p(30), p(30)] }, { x: 0, pieces: [p(90)] }] };
  const f = E.reflow([p(20, 0)], 0, line);
  assert.deepEqual(shape(f), ['-2@0:0,23,56']);
  assert.deepEqual(f.freed, [0], 'the first page row emptied, the second untouched (90 does not fit)');
});
spec('centered: half the growth for a centered row only', () => {
  assert.equal(E.centered([0, 100], [20, 80], 10), 5);
  assert.equal(E.centered([0, 100], [0, 80], 10), 0, 'flush left');
  assert.equal(E.centered([0, 100], [3, 97], 10), 0, 'a full row: no room to tell');
  assert.equal(E.centered([0, 100], [20, 70], 10), 0, 'off centre');
});

spec('properties: order, spacing, edges, idempotence', () => {
  const R = rng(31);
  for (let k = 0; k < 300; k++) {
    const pieces = Array.from({ length: 1 + R.int(20) }, (_, i) => ({ id: i, n: R.chance(0.1) ? 0 : 1 + R.int(40), gap: i ? 2 + R.int(4) : 0, par: i > 0 && R.chance(0.05) }));
    const line = { right: 60 + R.int(100), left: R.int(10), indent: R.int(15), skip: 12, parskip: R.int(5), rows: [] };
    const f = E.reflow(pieces, line.left, line), out = f.rows.flatMap((r) => r.out);
    assert.deepEqual(out.map((o) => o.id), pieces.map((q) => q.id), 'all, in order');
    for (const r of f.rows) {
      r.out.forEach((o, j) => { if (j) assert.equal(o.x, r.out[j - 1].x + r.out[j - 1].n + o.gap, 'spaced by its gap'); });
      assert.equal(r.out[0].x, r.x, 'a row starts at its left edge');
      const ink = r.out.filter((o) => o.n > 0);
      if (ink.length > 1) assert.ok(ink.at(-1).x + ink.at(-1).n <= line.right + 0.5, `within the edge: ${JSON.stringify([line, r])}`);
    }
    const [first, ...rest] = f.rows;
    if (rest.some((r) => r.par)) continue;
    const again = E.reflow(first.out.map(({ x, ...q }) => q), first.x, { ...line, rows: rest.map((r) => ({ x: r.x, pieces: r.out.map(({ x, ...q }) => q) })) });
    assert.deepEqual(again.rows.map((r) => r.out.map((o) => [o.id, o.x])), [first.out.map((o) => [o.id, o.x])], 'idempotent: a laid-out row spills nothing');
  }
});

spec('shrink keeps a piece a full row holds with shrunk spaces', () => {
  const f = E.reflow([p(40, 0), p(28), p(28)], 0, { ...LINE, shrink: 1 / 3 });
  assert.equal(f.rows.length, 1, 'one row: 102 natural, 100 with the spaces shrunk by 2');
  const last = f.rows[0].out.at(-1);
  assert.ok(Math.abs(last.x + last.n - 100) < 1e-9, 'set to the edge');
  assert.equal(E.reflow([p(40, 0), p(28), p(28)], 0, LINE).rows.length, 2, 'without shrink it breaks');
});
spec('justify sets a broken row to the edge, never the first or the last', () => {
  const f = E.reflow([p(60, 0), p(50), p(30), p(50)], 0, { ...LINE, justify: true });
  assert.deepEqual(f.rows.map((r) => r.out.length), [1, 2, 1]);
  const end = (r) => r.out.at(-1).x + r.out.at(-1).n;
  assert.ok(Math.abs(end(f.rows[1]) - 100) < 1e-9, 'the middle row reaches the edge');
  assert.equal(end(f.rows[2]), 50, 'the last row ragged');
  assert.equal(end(f.rows[0]), 60, 'the first row as laid');
});
const prose = (raw) => E.prose(raw).map((q) => `${q.par ? '¶' : ''}${q.gap ? '_' : ''}${q.t}${q.ctx ? `:${q.ctx}` : ''}`).join(' ');
test('prose: plain words, the empty first and last piece', () => {
  assert.equal(prose(' Quokka'), ' _Quokka');
  assert.equal(prose('a \\foo  b '), 'a _b:foo _:foo');
  assert.equal(prose('x\n\ny'), 'x ¶_y');
  assert.equal(prose('50\\% off % gone'), '50% _off _');
});
test('prose: the context of a command argument or a group declaration', () => {
  assert.equal(prose(' \\textbf{Quokka} x'), ' _Quokka:textbf _x');
  // (no gap before Big: TeX skips the space after `\\bfseries`)
  assert.equal(prose('{\\bfseries Big} small'), 'Big:bfseries _small');
  assert.equal(prose('Q\\textbf{uo}kka'), 'Q uo:textbf kka');
  assert.equal(prose('{a \\bfseries b} c'), 'a _b:bfseries _c');
  assert.equal(prose('a \\foo b'), 'a _b:foo');
});
test('prose: an environment\'s arguments set nothing', () => {
  assert.equal(prose('runs.\n\\begin{table}[ht]\n\\centering\n\\begin{tabular}{l>{\\raggedleft\\arraybackslash}p{3.9cm}r}\nDoc'), 'runs. _Doc:centering');
  assert.equal(prose('\\begin{center} x \\end{center}'), ' _x _');
});
// Intuition: TeX skips the spaces after a control word (one line end too, never a blank line), and a symbol command
// sets its glyph. Pins title-markup: ` a\S $x_1` echoed as `a x` (a space, no §), the caret 6 px short of the build's.
test('prose: a control word eats its spaces, a symbol sets its glyph', () => {
  const sym = (n) => ({ S: '§' })[n];
  const p = (raw) => E.prose(raw, undefined, [], sym).map((q) => `${q.par ? '¶' : ''}${q.gap ? '_' : ''}${q.t}`).join(' ');
  assert.equal(p(' a\\S x'), ' _a§x');
  assert.equal(p('a\\foo\n b'), 'a b');
  assert.equal(p('a\\foo\n\nb'), 'a ¶_b');
});
test('prose: a command set as a box is a piece of its own', () => {
  const box = { w: 1.6 }, sym = (n) => (n === 'TeX' ? { t: 'TEX', box } : undefined);
  const q = E.prose('a \\TeX{} b', undefined, [], sym);
  assert.deepEqual(q.map((x) => `${x.gap ? '_' : ''}${x.t}${x.box ? '#' : ''}`), ['a', '_TEX#', '_b']);
  assert.equal(q[1].box, box);
});
test('prose: \\begin and \\end set no word', () => {
  assert.equal(prose(' \\begin{center}\nQuokka\n\\end{center} more'), ' _Quokka _more');
});
test('hunks: each place typed is its own edit of whole words', () => {
  const was = 'Another line of plain prose follows it.';
  assert.deepEqual(E.hunks(was, 'Another line of plainxq prose follows it.'), [[16, 21, 'plainxq']]);
  assert.deepEqual(E.hunks(was, 'Another line of plainxq prose fyy follows it.'), [[16, 21, 'plainxq'], [22, 27, 'prose fyy']]);
  assert.deepEqual(E.hunks(was, 'Another line of plainxq xqprose follows it.'), [[16, 27, 'plainxq xqprose']]);
  assert.deepEqual(E.hunks(was, 'Xx Another line of plain prose follows it.'), [[0, 7, 'Xx Another']]);
  assert.deepEqual(E.hunks(was, was), []);
  for (const [w, n] of [[was, 'Another plain prose it.'], ['a b c', 'x a y b z c w'], ['one two', 'one three two four']]) {
    let out = w;
    for (const [f, t, x] of [...E.hunks(w, n)].reverse()) out = out.slice(0, f) + x + out.slice(t);
    assert.equal(out, n, `${w} -> ${n}`);
  }
});

test('prose and reflow: a forced line break', () => {
  const brk = (raw) => E.prose(raw).map((q) => `${q.brk ? '↵' : ''}${q.gap ? '_' : ''}${q.t}`).join(' ');
  assert.equal(brk('second\\\\\nQuokka'), 'second ↵_Quokka');
  assert.equal(brk('a\\\\*[2pt] b'), 'a ↵_b');
  assert.equal(brk('a\\\\\\\\ b'), 'a ↵ ↵_b', 'two breaks: an empty row between');
  assert.ok(!E.prose('a \\, b').some((q) => q.brk), 'a thin space is no break');
  assert.deepEqual(shape(E.reflow([p(10, 0), p(10, 3, { brk: true })], 0, { ...LINE, parskip: 4 })), ['-2@0:0', '-1@0:0 dy12']);
});
spec('a typed last paragraph takes the total fit', () => {
  const pieces = [p(30, 0), p(44, 3, { par: true }), { gap: 3, n: 10, pen: 700 }, { gap: 2, n: 10, pen: 700, mg: true, st: 1, sh: 2 }, { gap: 2, n: 16, pen: 500, mg: true, st: 1, sh: 2 }, { gap: 3, n: 10, mg: true, st: 3, sh: 0 }, p(20)];
  const f = E.reflow(pieces, 30, { ...LINE, rows: [], fit: true });
  assert.equal(f.rows.length, 3, 'the old row, then the paragraph in two rows');
  assert.equal(f.rows[1].out.at(-1).pen, 500, 'its first row ends after the relation');
  const end = (r) => r.out.at(-1).x + r.out.at(-1).n;
  assert.ok(Math.abs(end(f.rows[1]) - 100) < 1e-9, 'justified to the edge');
});
test('prose: the groups the typed text starts in', () => {
  const ctx = (raw, outer) => E.prose(raw, undefined, outer).map((q) => `${q.t}:${q.ctx}`).join(' ');
  assert.equal(ctx('ld}\n\nNext', ['textbf']), 'ld:textbf Next:');
  assert.equal(ctx('more', ['emph']), 'more:emph');
});

test('a display takes the room TeX gives it', () => {
  const em = 10, at = { ...LINE, right: 345, skip: 12 }, shapes = { plain: [0.69, 0.2], fraction: [1.107, 0.69] };
  const gaps = ([h, d], lead) => {
    const rows = E.reflow([p(lead, 0), p(20, 0, E.displaySpace(h, d, em)), p(10)], 0, at).rows;
    return [rows[1].dy, rows[2].dy];
  };
  const near = (got, want) => assert.ok(got.every((x, i) => Math.abs(x - want[i]) < 0.25), `${got} want ${want}`);
  near(gaps(shapes.plain, 330), [22, 22]);
  near(gaps(shapes.plain, 20), [12, 18]);
  near(gaps(shapes.fraction, 330), [24, 24.8]);
});

test('an item starts a row and breaks one', () => {
  assert.match(prose('\n\\item charlie'), /¶_?charlie$/);
  assert.match(prose('one\n\\item two'), /^one.* ¶_?two$/);
  assert.doesNotMatch(prose('one\n\\item[x] two'), /x|\[/);
  assert.ok(E.breaksRow('a\n\\item b') && E.breaksRow('a\\par b') && E.breaksRow('a\\\\b'));
  assert.ok(!E.breaksRow('a \\itemsep \\parbox b \\end{tabular}'));
  assert.ok(E.breaksRow('a\n\\end{itemize}\nb') && E.breaksRow('a \\subsection{x}'));
});
// The rows the run set for a caption (`satex/otherForm`): latex.ltx's box between two \\hfil, caption3.sty's centred paragraph,
// its hanging one and that with justification=centering.
const NO = [0, 0, 0, 0, 0], FIL = [0, 1, 1, 0, 0], text = 'Figure 1: words';
const boxed = { detail: text, align: [{ at: text.length, mark: 'fill 0.0pt plus 1.0fil' }], shape: { broken: false, left: NO, right: NO, fill: FIL } };
const longer = { detail: text, shape: { broken: true, left: NO, right: NO, fill: FIL, hang: [20.075, 1] } };
const centred = { detail: text, shape: { broken: true, left: FIL, right: FIL, fill: NO, hang: [20.075, 1] } };
spec('form of a run row: a filled box centres, a paragraph as its glue says', () => {
  assert.deepEqual(E.formOf(boxed), { shape: E.MID, box: true });
  assert.deepEqual(E.formOf(longer), { shape: longer.shape, box: false });
  assert.equal(E.formOf({ ...boxed, shape: { ...boxed.shape, broken: true } }).box, false);
  assert.deepEqual(E.skipsOf({ ...longer.shape, left: [72.27, 72.27, 0, 72.27, 0] }).left.map((x) => +x.toFixed(6)), [72, 72, 0, 72, 0]);
});
spec('a line that grew past the edge stands as its longer form: left and hanging, or centred', () => {
  const words = () => [p(20, 0), ...[1, 2, 3].map(() => p(30, 5, { st: 0, sh: 0 }))];
  const rows = (row) => { const { shape: s } = E.formOf(row); return E.reflow(words(), 0, { ...LINE, fit: true, hang: s.hang[0] * 72 / 72.27, skips: E.skipsOf(s), passes: { pretolerance: 100, tolerance: 9999, emergency: 30 } }).rows.map((r) => r.out.map((q) => +q.x.toFixed(1))); };
  assert.deepEqual(rows(longer), [[0, 25, 60], [20]]);
  assert.deepEqual(rows(centred), [[5, 30, 65], [45]]);
});
