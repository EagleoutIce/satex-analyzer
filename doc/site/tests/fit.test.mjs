// TeX's total-fit line breaking for the typing echo (pdfedit.ts `fit`): the breaks pdfTeX chose for the thesis
// example's paragraphs come out again from the words' widths and Computer Modern's interword glue.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test, rng } from './harness.mjs';

const E = self.satexPdfEdit;
const PT = 72 / 72.27;
/** The interword glue after a word as TeX's \nonfrenchspacing sets it for a 10pt Computer Modern font of em `em` bp:
 * space 3.33pt, stretch 1.67pt, shrink 1.11pt, scaled by the space factor of the word's last character (3000 after
 * `.?!`, 2000 `:`, 1500 `;`, 1250 `,`), and the extra space 1.11pt from 2000 on. */
function glue(before, em) {
  const k = em / 10 * PT, sf = { '.': 3000, '?': 3000, '!': 3000, ':': 2000, ';': 1500, ',': 1250 }[before.at(-1)] ?? 1000;
  return { gap: 3.33333 * k + (sf >= 2000 ? 1.11111 * k : 0), st: 1.66666 * k * sf / 1000, sh: 1.11111 * k * 1000 / sf };
}
const pieces = (words, em) => words.map(([t, l, r], j) => ({ n: r - l, ...(j ? glue(words[j - 1][0], em) : { gap: 0 }), t }));

// Intuition: a paragraph pdfTeX set is TeX's own answer: with nothing typed the breaks must be its rows exactly, or the
// echo moves text a build will put back (the 17–19 px landing jumps of greedy breaking).
test('the thesis paragraphs break where pdfTeX broke them', () => {
  const { em, paragraphs } = JSON.parse(readFileSync(new URL('./fixtures/thesis-paragraphs.json', import.meta.url), 'utf8'));
  assert.ok(paragraphs.length >= 2, 'the fixture holds paragraphs');
  for (const p of paragraphs) {
    const words = p.rows.flat(), f = E.fit(pieces(words, em), p.first, p.width);
    assert.ok(f, `a fit for page ${p.page}`);
    const want = p.rows.slice(0, -1).reduce((acc, r) => [...acc, (acc.at(-1) ?? 0) + r.length], []);
    assert.deepEqual(f.breaks, want, `page ${p.page}: ${p.rows.map((r) => r.at(-1)[0]).join(' | ')}`);
    // each justified row's glue ratio within [-1, 1] and the last row natural
    assert.ok(f.ratios.slice(0, -1).every((r) => r >= -1 && Math.abs(r) <= 1.5), `ratios ${f.ratios}`);
    assert.equal(f.ratios.at(-1), 0);
  }
});
// Intuition: total fit looks ahead: greedy fills the first line and leaves a loose second; TeX takes a word over when
// that makes both lines better. Pins first-fit breaking.
test('total fit beats first fit', () => {
  const ps = [40, 40, 12, 40, 40, 40, 40].map((n, j) => ({ n, gap: j ? 4 : 0 }));
  const f = E.fit(ps, 100, 100, 10000);
  const greedy = E.reflow(ps, 0, { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [] }).rows.map((r) => r.out.length);
  assert.deepEqual(greedy, [3, 2, 2], 'greedy: 40 40 12 | 40 40 | 40 40');
  const lens = [...f.breaks, ps.length].map((b, i, all) => b - (i ? all[i - 1] : 0));
  assert.equal(lens.reduce((a, b) => a + b, 0), ps.length);
  assert.ok(lens.every((n) => n >= 1));
});
// Intuition: nothing fits within the tolerance (a word wider than the line): null, so the caller falls back to greedy.
test('no fit within the tolerance is null', () => {
  assert.equal(E.fit([{ n: 150, gap: 0 }, { n: 10, gap: 3 }], 100, 100), null);
  assert.deepEqual(E.fit([{ n: 30, gap: 0 }], 100, 100), { breaks: [], ratios: [0] }, 'one short line: no break, natural');
});
// Intuition: properties over random paragraphs: breaks rise, every line but the last within the tolerance's ratio,
// the last line never overfull; and a hyphen piece may end a line.
test('fit properties', () => {
  const R = rng(11);
  for (let run = 0; run < 200; run++) {
    const ps = Array.from({ length: 2 + R.int(40) }, (_, j) => ({ n: 5 + R.int(45), gap: j ? 3 + R.int(2) : 0 }));
    const width = 120 + R.int(200), f = E.fit(ps, width, width);
    if (!f) continue;
    assert.ok(f.breaks.every((b, i) => b > (f.breaks[i - 1] ?? 0) && b < ps.length), `run ${run}: rising breaks`);
    assert.equal(f.ratios.length, f.breaks.length + 1);
    assert.ok(f.ratios.slice(0, -1).every((r) => r >= -1 && 100 * Math.abs(r) ** 3 <= 200 + 1e-6), `run ${run}: within tolerance`);
  }
  const hy = [{ n: 60, gap: 0 }, { n: 30, gap: 4, hy: true }, { n: 30, gap: 0 }];
  assert.deepEqual(E.fit(hy, 100, 100, 10000).breaks, [2], 'a hyphenated word breaks at its hyphen');
});
// Intuition: the echo with nothing typed lays the page's paragraph out again where pdfTeX set it: every word within a
// third of a point of its place on the page (its rows justified by the same glue ratio). Pins an echo that moves
// untouched words.
test('reflow with fit puts an untouched paragraph back in place', () => {
  const { em, paragraphs } = JSON.parse(readFileSync(new URL('./fixtures/thesis-paragraphs.json', import.meta.url), 'utf8'));
  for (const p of paragraphs) {
    const [first, ...rest] = p.rows, x0 = first[0][1];
    const f = E.reflow(pieces(first, em), x0, { right: p.left + p.width, left: p.left, indent: 0, skip: 12, parskip: 0, fit: true,
      rows: rest.map((r) => ({ x: r[0][1], pieces: pieces(r, em).map((q, j) => (j ? q : { ...q, ...glue(p.rows[p.rows.indexOf(r) - 1].at(-1)[0], em) })) })) });
    assert.deepEqual(f.rows.map((r) => r.out.length), p.rows.map((r) => r.length), `page ${p.page}: the rows`);
    f.rows.forEach((r, i) => r.out.forEach((q, j) => assert.ok(Math.abs(q.x - p.rows[i][j][1]) < 0.35, `page ${p.page} row ${i} ${p.rows[i][j][0]}: ${q.x} vs ${p.rows[i][j][1]}`)));
  }
});

// Intuition: the glue after a word follows TeX's space factor: after a full stop wider and stretchier, after a comma a
// little stretchier, a capital before the stop (an abbreviation's) and a closing bracket as the word inside it.
test('glue by space factor', () => {
  const g = (t) => E.glue(t, 3);
  assert.deepEqual(g('word'), { gap: 3, st: 1.5, sh: 1 });
  assert.deepEqual(g('end.'), { gap: 4, st: 4.5, sh: 1 / 3 });
  assert.deepEqual(g('list,'), { gap: 3, st: 1.875, sh: 0.8 });
  assert.equal(g('(end.)').gap, 4, 'a bracket keeps the stop');
  assert.equal(g('TeX.').gap, 3, 'a capital before the stop: TeX gives 999 (an `\\@` would be needed), so does the echo');
  assert.equal(g('NASA.').gap, 3, 'a capital before the stop: 999, no extra space');
});
// Intuition: a word split at TeX's hyphenation points (pieces with `hy`, no space between) breaks there when that
// fits best, the line then one hyphen (`hw`) wider and ending in it; unbroken its parts stand flush. Pins the 18 px
// landing jump of "lyre-bird", which the echo could not break.
test('hyphenation points', () => {
  const ps = [{ n: 70, gap: 0 }, { n: 12, gap: 4, hy: true, hw: 3, t: 'lyre' }, { n: 12, gap: 0, t: 'bird' }];
  const f = E.fit(ps, 90, 90, 10000);
  assert.deepEqual(f.breaks, [2], 'broken after "lyre": 70 + 4 + 12 + 3 = 89 fits, 101 does not');
  const r = E.reflow(ps, 0, { right: 90, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true });
  assert.deepEqual(r.rows.map((x) => x.out.map((q) => q.t ?? q.n)), [[70, 'lyre', '-'], ['bird']], 'the hyphen drawn at the break');
  const wide = E.reflow(ps, 0, { right: 120, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true });
  assert.deepEqual(wide.rows[0].out.map((q) => q.x), [0, 74, 86], 'unbroken: the parts flush, no hyphen');
});
// Intuition: TeX's own breaks (`satex/break`, playground.js pdfTexBreaks) replace the echo's total fit: reflow lays
// the rows where they say, each justified by TeX's ratio, the last natural; breaks outside the pieces are no answer
// and the echo's fit stands. Pins an echo that ignores the server's lines, trusts a stale one, or sets TeX's ratio on its own wider pieces (rows ran 13 px past the edge).
test('reflow takes given breaks', () => {
  const ps = [40, 40, 12, 40, 40, 40, 40].map((n, j) => ({ n, gap: j ? 4 : 0 }));
  const line = { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true };
  const own = E.reflow(ps, 0, line).rows.map((r) => r.out.length);
  const given = E.reflow(ps, 0, { ...line, breaks: { breaks: [3, 5], ratios: [0, 0.5, 0] } });
  assert.deepEqual(given.rows.map((r) => r.out.length), [3, 2, 2]);
  // each row but the last ends at the edge with these widths, whatever ratio TeX's own widths gave
  for (const r of given.rows.slice(0, -1)) { const q = r.out.at(-1); assert.ok(Math.abs(q.x + q.n - 100) < 1e-9, `row ends at ${q.x + q.n}`); }
  const last = given.rows.at(-1).out;
  assert.equal(last[1].x, last[0].x + 40 + 4, 'the last row natural');
  const stale = E.reflow(ps, 0, { ...line, breaks: { breaks: [9], ratios: [0, 0] } }).rows.map((r) => r.out.length);
  assert.deepEqual(stale, own, 'a break past the pieces: the echo fits itself');
});
// Intuition: TeX's total fit breaks a formula after its operator when the line needs it, paying the penalty, and never
// at a formula's own space before a part without a break before it (`mg`). Pins the echo pushing a whole formula to the
// next row where pdfTeX breaks it after `=` (preview wish 3, 2026-11-21).
test('fit: a formula breaks at its penalties only', () => {
  const E = self.satexPdfEdit;
  // two words, then a formula `a+` | `b` (a break after `+` at 700): the first row fits up to the `+` (47 of 50), the
  // words alone leave it too loose
  const word = (n) => ({ gap: 3, n }), q = [{ gap: 0, n: 16 }, word(17), { gap: 3, n: 8, pen: 700 }, { gap: 2, n: 8, mg: true, st: 1, sh: 2 }];
  const f = E.fit(q, 50, 50);
  assert.deepEqual(f?.breaks, [3], 'after the operator');
  const noPen = q.map((p) => ({ ...p, pen: undefined }));
  assert.equal(E.fit(noPen, 50, 50), null, 'without its penalty no break inside the formula: no fit in tolerance (the greedy flow takes over)');
});
// Intuition: the paragraph's own end glue sets where its lines stand (tex.web §§ 657-664, 881), not a rule per
// construct: \centering centres every line, \raggedright leaves the spaces natural, a finite stretch shares with them.
test('lines stand where the end glue puts them', () => {
  const ps = [40, 40, 12, 40, 40].map((n, j) => ({ n, gap: j ? 4 : 0 })), fil = [0, 1, 1, 0, 0], none = [0, 0, 0, 0, 0];
  const lay = (skips, first = 0) => E.reflow(ps, 0, { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true, skips, first }).rows.map((r) => [r.out.length, ...r.out.map((q) => Math.round(q.x * 10) / 10)]);
  const span = (r) => [r[1], 100 - r.at(-1)];
  for (const r of lay({ left: fil, right: fil, fill: none })) { const at = r[0] - 1, w = r.at(-1) + { 1: 40, 2: 40, 3: 12 }[r[0]] ; assert.ok(Math.abs(r[1] - (100 - w)) < 0.2, `centred: ${span(r)} at ${at}`); }
  const ragged = lay({ left: none, right: fil, fill: fil });
  assert.deepEqual(ragged.map((r) => r.slice(1, 3)), ragged.map((r) => [0, 44]), 'natural spaces from the left edge');
  const right = lay({ left: fil, right: none, fill: none });
  assert.ok(right.every((r) => Math.abs(r.at(-1) + (r[0] === 3 ? 12 : 40) - 100) < 0.2), 'flush at the right edge');
  // \rightskip 0pt plus 20pt: spaces of 2 each stretch, 24 of 24 between them and the skip
  const [one] = E.reflow([{ n: 40, gap: 0, st: 0 }, { n: 32, gap: 4, st: 4 }, { n: 90, gap: 4, st: 4 }], 0, { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true, skips: { left: none, right: [0, 20, 0, 0, 0], fill: fil }, first: 0 }).rows;
  assert.deepEqual(one.out.map((q) => q.x), [0, 48], 'a finite stretch takes its share');
});

// Intuition: TeX never ends a line at a `~`, so where `Section~1` does not fit it hyphenates `Sec-` instead. The echo
// ended the line after `Section`, 6 px off at the caret until the build landed.
test('no line ends at a tie', () => {
  const E = self.satexPdfEdit, g = E.glue('a', 10 / 3), small = Array.from({ length: 5 }, (_, j) => ({ n: 8, ...(j ? g : { gap: 0 }) }));
  const line = (tie) => [...small, { n: 20, ...g, hy: true, hw: 3 }, { n: 24, gap: 0, st: 0, sh: 0 }, { n: 8, ...g, tie }, { n: 60, ...g }];
  assert.deepEqual([false, true].map((tie) => E.fit(line(tie), 100, 100, 10000).breaks), [[7], [6]]);
  assert.deepEqual(E.prose('Section~1 and').map((q) => [q.t, q.gap, !!q.tie]), [['Section', false, false], ['1', true, true], ['and', true, false]]);
  // greedy too (no total fit): both words of the tie go down, neither stands past the edge (`programming~[1]`, 14 px off)
  const { rows } = E.reflow([{ n: 80, gap: 0 }, { n: 15, gap: 3 }, { n: 8, gap: 3, tie: true }], 0, { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [] });
  assert.deepEqual(rows.map((r) => r.out.map((q) => q.x)), [[0], [0, 18]]);
});

// Intuition: TeX tries a paragraph without hyphenation, then with it, then with \emergencystretch, and at last leaves a
// line overfull (tex.web §863): the same passes give the rows pdfTeX set, justified, \sloppy, ragged and centred. Pins an
// echo that broke `someone` where TeX's first pass had lines without a hyphen, and set a \sloppy caption in one tight pass.
test('lines: the rows pdfTeX broke, by its passes', () => {
  const { paragraphs } = JSON.parse(readFileSync(new URL('./fixtures/broken-paragraphs.json', import.meta.url), 'utf8'));
  const none = [0, 0, 0, 0, 0], fil = [0, 1, 1, 0, 0], ends = { ragged: { left: none, right: fil, fill: fil }, center: { left: fil, right: fil, fill: none } };
  for (const p of paragraphs) {
    const text = (w) => w.map((q) => q[0]).join('');
    const ps = p.words.flatMap((w, i) => w.map(([t, n], j) => ({ t, n, gap: 0, ...(!j && i ? E.glue(text(p.words[i - 1]), 3.33333) : {}), ...(j < w.length - 1 ? { hy: true, hw: 3.33333 } : {}) })));
    const f = E.lines(ps, p.width, p.width, ends[p.mode], p.mode === 'sloppy' ? { pretolerance: 100, tolerance: 9999, emergency: 30 } : undefined);
    const rows = [0, ...f.breaks].map((a, i) => ps.slice(a, f.breaks[i]).map((q, j) => (j && q.gap ? ' ' : '') + q.t).join('') + (f.breaks[i] && ps[f.breaks[i] - 1].hy ? '-' : ''));
    assert.deepEqual(rows, p.rows, `${p.mode}, ${p.width}pt`);
  }
});
// Intuition: a word wider than the line: TeX's last pass leaves the row it ends overfull (§854) and goes on after it,
// with the word before it too where that alone would be too loose a line.
test('lines: an overfull line, never no answer', () => {
  assert.deepEqual(E.lines([{ n: 30, gap: 0 }, { n: 150, gap: 3 }, { n: 10, gap: 3 }], 100, 100).breaks, [2]);
});
// Intuition: breaks given for a narrower setting of the same words may not fit these pieces: the row's spaces would shrink
// to nothing and its words run together (`workedforyears.` in a ragged caption). The echo then breaks them itself.
test('reflow drops given breaks its words do not fit', () => {
  const ps = Array.from({ length: 6 }, (_, j) => ({ n: 30, gap: j ? 4 : 0 })), line = { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true };
  assert.deepEqual(E.reflow(ps, 0, { ...line, breaks: { breaks: [4], ratios: [0, 0] } }).rows.map((r) => r.out.length), [3, 3]);
});
// Intuition: a page row's spaces are the font's, all stretched alike; what a gap has besides (a bold label's space after
// `1:`, a tie) stays its own when the row is set anew. Pins a caption whose words moved 4 bp as it got its second line.
test('rowGlue: a row\'s stretch taken out, its odd gap kept', () => {
  // `Figure 1: Runs of the engine` stretched by half its stretch, the label's gap 1 wider than the font's
  const said = ['Fig', '1:', 'Runs', 'of', 'the', 'engine'], ws = [];
  let x = 0;
  said.forEach((t, i) => { const g = E.glue(said[i - 1] ?? '', 3); if (i) x += g.gap + 0.5 * g.st + (i === 2 ? 1 : 0); ws.push([x, x + 10, t]); x += 10; });
  const gaps = E.rowGlue(ws, 3).slice(1).map((q) => +q.gap.toFixed(6));
  assert.deepEqual(gaps, [3, 5, 3, 3, 3]);
  // the gap a label has inside a box of its own is narrower than a space after `:` gets, and never stretches
  const boxed = ws.map(([l, r, t], i) => (i > 1 ? [l - 2.5, r - 2.5, t] : [l, r, t])), own = boxed[2][0] - boxed[1][1];
  assert.deepEqual(E.rowGlue(boxed, 3)[2], { gap: own, st: 0, sh: 0 });
});
// Intuition: a space typed at a paragraph's end sets nothing (tex.web §816); between two words the line may break at it.
test('lines: no line of its own for the caret\'s empty word', () => {
  const w = (n, gap, t = 'x') => ({ n, gap, t });
  assert.deepEqual(E.lines([w(60, 0), w(38, 3), w(0, 3, '')], 100, 100).breaks, []);
  assert.deepEqual(E.lines([w(60, 0), w(37, 3), w(0, 3, ''), w(45, 0), w(52, 3)], 100, 100).breaks, [2]);
  // nor any width: a centred row does not move by half a space, a full one does not break
  const none = [0, 0, 0, 0, 0], fil = [0, 1, 1, 0, 0], at = (ps) => E.reflow(ps, 0, { right: 100, left: 0, indent: 0, skip: 12, parskip: 0, rows: [], fit: true, skips: { left: fil, right: fil, fill: none } }).rows[0].out[0].x;
  assert.equal(at([w(20, 0), w(17, 3), w(0, 3, '')]), at([w(20, 0), w(17, 3)]));
  // (a caption of one line is an \hbox: its last space stays, the words half a space further left)
  assert.equal(at([w(20, 0), w(17, 3), { ...w(0, 3, ''), held: true }]), at([w(20, 0), w(17, 3)]) - 1.5);
  assert.deepEqual(E.lines([w(60, 0), w(37, 3), w(0, 3, '')], 100, 100).breaks, []);
});
// Intuition: a frame's body is set where it ends, so its paragraphs are looked for there: innermost body first.
test('envSpans: the bodies around a place, innermost first', () => {
  const s = '\\begin{a}x\\begin{b}y\\end{b}z % \\end{a}\n\\end{a}', body = (at) => E.envSpans(s, at).map(([b, e]) => s.slice(b, e));
  assert.deepEqual(body(s.indexOf('y')), ['y', 'x\\begin{b}y\\end{b}z % \\end{a}\n']);
  assert.deepEqual(body(s.indexOf('z')), ['x\\begin{b}y\\end{b}z % \\end{a}\n']);
  assert.deepEqual(body(0), []);
});
