import assert from 'node:assert/strict';
import { test } from './harness.mjs';
import { caretJumped, landingStep, wentAlong } from '../e2e/caret.mjs';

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

test('e2e caret bound: a caret that goes with its word is no jump, one that leaves it is', () => {
  // the red of 2027-01-01: `lyrebird quol|`, then `lyre-` taken over to the line above
  const row = (words, caret) => ({ caret: [caret, 453.5, 1.5, 9.4], echoes: [{ r: [867.9, 452.5, 367.4, 11.4], at: words }] });
  const before = row([['lyrebird', 867.9], ['quol', 908.1], ['', 931.7]], 927.1);
  const set = [['bird', 867.9], ['quol', 890.2], ['', 913.8]];
  assert.ok(wentAlong(before, row(set, 909.2), 0));
  assert.ok(!wentAlong(before, row(set, 927.1), 0), 'left behind by its word');
  assert.ok(!wentAlong(before, row([['lyrebird', 867.9], ['quol', 908.1]], 909.2), 0), 'only the caret moved');
  assert.ok(!wentAlong(before, row(set, 909.2), 12), 'a line down');
  assert.ok(!wentAlong(before, { ...before, echoes: [] }, 0), 'no word to judge by');
});

test('e2e caret bound: a caret that goes with the rest of its broken word is no jump', () => {
  // the red of 2027-01-02: `lyrebird |`, then `lyre-` at the end of the line above and `bird |`
  const rows = (caret, ...lines) => ({
    caret: [caret, 452.5, 1.5, 9.4],
    echoes: lines.map((at, i) => ({ r: [867.9, 438.7 + 12.8 * i, 367.4, 12], at })),
  });
  const before = rows(907.3, [['', 1174.8], ['kookaburra', 1181.5]], [['lyrebird', 867.9], ['', 908]]);
  const above = [['kook', 1157.3], ['aburra', 1179.1], ['lyre', 1213], ['-', 1230.4]];
  const rest = [['bird', 867.9], ['', 890.4]];
  assert.ok(wentAlong(before, rows(889.6, above, rest), 0));
  assert.ok(!wentAlong(before, rows(876, above, rest), 0), 'off the end of the word');
  assert.ok(!wentAlong(before, rows(889.6, above.slice(0, 2), rest), 0), 'the start of the word is gone');
  assert.ok(!wentAlong(before, rows(889.6, above, [['quoll', 867.9], ['', 890.4]]), 0), 'another word');
});

test('echo: a line ending within the measuring error of full shrink is undecided, one well inside or past it is not', () => {
  const p = (n, gap = 3) => ({ n, gap, sh: 1, st: 1.5 });
  const row = (w) => self.satexPdfEdit.reflow([p(40, 0), p(w), p(30)], 0, { left: 0, right: 100, indent: 0, skip: 12, parskip: 0, rows: [], fit: true }).rows[0];
  // 40 + 3 + w must fit in 100 + 1 of shrink: the limit is w = 58
  assert.ok(row(58.3).undecided && row(57.8).undecided);
  assert.ok(!row(54).undecided && !row(62).undecided);
});
