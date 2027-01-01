// How the browser scenarios are shared between the parts of a run (e2e/deal.mjs).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';
import { deal } from '../e2e/deal.mjs';
import { SCENARIOS, TIERS } from '../e2e/scenarios/index.mjs';

const times = JSON.parse(readFileSync(new URL('../e2e/times.json', import.meta.url), 'utf8'));

test('every scenario lands in exactly one part', () => {
  for (const names of [TIERS.gate, TIERS.quick, SCENARIOS.map((s) => s.name)]) {
    for (const parts of [1, 4, 20]) {
      const dealt = deal(names, times, parts);
      assert.equal(dealt.length, parts);
      assert.deepEqual(dealt.flat().sort(), [...names].sort());
    }
  }
});

test('the parts end together, whatever order the times were written in', () => {
  const dealt = deal(TIERS.gate, times, 20);
  const sums = dealt.map((part) => part.reduce((sum, n) => sum + (times[n] ?? 0), 0));
  assert.ok(Math.max(...sums) < 1.1 * Math.min(...sums), `${sums}`);
  assert.deepEqual(deal(TIERS.gate, Object.fromEntries(Object.entries(times).reverse()), 20), dealt);
});

test('a scenario without a time counts as the median', () => {
  assert.deepEqual(deal(['new', 'long', 'mid', 'short'], { long: 9, mid: 5, short: 1 }, 2), [['long', 'short'], ['new', 'mid']]);
});
