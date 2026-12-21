// The views' indexes for big documents (dialogs.ts `lineDiff`, `lineIndex`): the Files tab's diff and the Typeset
// view's finding marks, checked against the plain quadratic forms they replace. Pins (2026-12-21): the LCS table took
// 204 ms and 32 MB at 4000 lines and its Uint16 cells wrapped past 65535 common lines; findings scanned every paragraph.
import assert from 'node:assert/strict';
import { test, rng } from './harness.mjs';

const D = self.satexDialogs;
/** The longest common subsequence's length, by the table the diff replaced. */
const lcs = (x, y) => {
  const L = Array.from({ length: x.length + 1 }, () => new Int32Array(y.length + 1));
  for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) L[i][j] = x[i] === y[j] ? L[i + 1][j + 1] + 1 : Math.max(L[i + 1][j], L[i][j + 1]);
  return L[0][0];
};

test('the diff rebuilds both texts and keeps as many lines as an LCS', () => {
  // a diff that drops or reorders a line shows the viewer a file that was never written
  const r = rng(7);
  for (let t = 0; t < 300; t++) {
    const x = Array.from({ length: r.int(12) }, () => r.pick('abcd')), y = Array.from({ length: r.int(12) }, () => r.pick('abcd'));
    const out = D.lineDiff(x.join('\n'), y.join('\n'));
    assert.deepEqual(out.filter(([k]) => k !== '+').map(([, l]) => l), x.length ? x : [''], `${x} | ${y}`);
    assert.deepEqual(out.filter(([k]) => k !== '-').map(([, l]) => l), y.length ? y : [''], `${x} | ${y}`);
    assert.equal(out.filter(([k]) => k === ' ').length, lcs(x.length ? x : [''], y.length ? y : ['']), `${x} | ${y}`);
  }
});

test('a long file with few changes diffs fast and past 65535 kept lines', () => {
  // the head and tail are cut first: 70000 lines with one change are a few lines of work
  const x = Array.from({ length: 70000 }, (_, i) => `line ${i}`), y = [...x];
  y[35000] = 'changed';
  const t = performance.now(), out = D.lineDiff(x.join('\n'), y.join('\n'));
  assert.ok(performance.now() - t < 500);
  assert.equal(out.filter(([k]) => k === ' ').length, 69999);
  assert.deepEqual(out.filter(([k]) => k !== ' '), [['-', 'line 35000'], ['+', 'changed']]);
});

test('past the cap the diff stays whole, not minimal', () => {
  // a bounded diff: all removed then all added, never a wrong text
  const out = D.lineDiff('a\nb\nc', 'x\ny\nz', 1);
  assert.deepEqual(out, [['-', 'a'], ['-', 'b'], ['-', 'c'], ['+', 'x'], ['+', 'y'], ['+', 'z']]);
});

test('the line index places a finding as the paragraph scan did', () => {
  // the scan: paragraphs holding the line, the latest first line, the earliest written; an error else on the latest before
  const r = rng(11);
  for (let t = 0; t < 300; t++) {
    const spans = Array.from({ length: r.int(15) }, () => { const a = 1 + r.int(40); return [a, a + r.int(4)]; });
    const at = D.lineIndex(spans), line = (p) => spans[p][0];
    for (let n = 0; n < 48; n++) for (const before of [false, true]) {
      const ps = spans.map((_, i) => i), b = ps.filter((p) => line(p) <= n), holds = b.filter((p) => n <= spans[p][1]);
      const want = holds.sort((p, q) => line(q) - line(p))[0] ?? (before ? b.sort((p, q) => line(q) - line(p))[0] : undefined) ?? -1;
      assert.equal(at(n, before), want, `${JSON.stringify(spans)} ${n} ${before}`);
    }
  }
});
