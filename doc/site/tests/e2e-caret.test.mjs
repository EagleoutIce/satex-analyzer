import assert from 'node:assert/strict';
import { test } from './harness.mjs';
import { caretJumped, landingStep } from '../e2e/caret.mjs';

test('e2e caret bound: a step nobody sees passes, a visible jump fails at any size', () => {
  for (const h of [8, 10.6, 21, 40]) {
    assert.ok(!caretJumped(1.5, -1, h), `a pixel or two at ${h}`);
    assert.ok(caretJumped(h, 0, h), `one size sideways at ${h}`);
    assert.ok(caretJumped(0, h / 2, h), `half a size down at ${h}`);
  }
  // the reds of 2026-12-30: a line set anew as the build landed, at a 10.6 px caret
  assert.ok(caretJumped(-4.3, 0, 10.6) && caretJumped(9.5, 0, 10.6));
});

test('e2e caret bound: only a small step off an undecided echo row is excused, and only as the build lands', () => {
  const open = [{ undecided: true }], decided = [{ undecided: false }];
  assert.ok(landingStep(open, true, 9.5, 0, 10.6) && landingStep(open, true, -4.3, 0, 10.6));
  assert.ok(!landingStep(decided, true, 4.3, 0, 10.6), 'a decided row');
  assert.ok(!landingStep(open, false, 4.3, 0, 10.6), 'no build landed');
  assert.ok(!landingStep(open, true, 14, 0, 10.6), 'more than a syllable');
  assert.ok(!landingStep(open, true, 0, 12, 10.6), 'a line down');
});

test('echo: a line ending within the measuring error of full shrink is undecided, one well inside or past it is not', () => {
  const p = (n, gap = 3) => ({ n, gap, sh: 1, st: 1.5 });
  const row = (w) => self.satexPdfEdit.reflow([p(40, 0), p(w), p(30)], 0, { left: 0, right: 100, indent: 0, skip: 12, parskip: 0, rows: [], fit: true }).rows[0];
  // 40 + 3 + w must fit in 100 + 1 of shrink: the limit is w = 58
  assert.ok(row(58.3).undecided && row(57.8).undecided);
  assert.ok(!row(54).undecided && !row(62).undecided);
});
