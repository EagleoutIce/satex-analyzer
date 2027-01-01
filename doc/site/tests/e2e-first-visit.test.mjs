// How a first visit's long tasks are judged (e2e/kinds/first-visit.mjs).
import assert from 'node:assert/strict';
import { test } from './harness.mjs';
import { tooLong } from '../e2e/kinds/first-visit.mjs';

test("a long task is measured by the visit's middle layout, not by the one after it", () => {
  const visit = [['text', 133, 10.7], ['typeset', 72, 5.9], ['example', 61, 15.1], ['typed', 303, 5.1], ['reload', 88, 11.5]];
  assert.deepEqual(tooLong(visit), []);
  const blocked = visit.map(([phase, most, layout]) => [phase, phase === 'typed' ? 600 : most, layout]);
  assert.deepEqual(tooLong(blocked), ['typed: as long as 56.1 layouts, want at most 50']);
  assert.deepEqual(tooLong([]), []);
});
