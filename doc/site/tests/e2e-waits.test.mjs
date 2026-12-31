import { readFileSync, readdirSync } from 'node:fs';
import assert from 'node:assert/strict';
import { test } from './harness.mjs';
import { driver, pace, PACE_MAX } from '../e2e/page.mjs';

/** Every timer the e2e files may have: the file, what its line reads, and why it is one. All else waits for rest, an event
 * or a condition (`poll`, `satexPoll`, `quietFor`) or is the input's rhythm (`pace`). */
const ALLOWED = [
  ['page.mjs', 'export const pace =', "the input's rhythm, at most PACE_MAX"],
  ['probe.js', 'wait = () => setTimeout(tick, every)', "the page's one poll"],
  ['probe.js', 'const gap =', 'the rhythm of a `pace`d insert, typed inside the page'],
  ['probe.js', 'marks = setInterval(', 'a highlight painted again while the editor redraws its lines: nothing waits on it'],
  ['lib.mjs', 'setTimeout(r, every)', "node's one poll"],
  ['lib.mjs', 'the page did not load again', "a reload's deadline: the event never coming"],
  ['lib.mjs', 'setTimeout(ok, Math.max(0, end - Date.now()))', "`across`'s deadline for the next load event"],
  ['guard.mjs', 'export const soon =', 'a deadline on a promise of a hung page'],
  ['guard.mjs', 'const late =', "a scenario's time limit: the watchdog"],
  ['guard.mjs', 'if (!over) poll = setTimeout(ask', 'the watchdog asks for a stopped analyzer beside the scenario, off its clock'],
  ['guard.mjs', 'if (!stops) poll = setTimeout(ask', "the watchdog's first ask"],
];
const TIMER = /\bsleep\(|\bwait: *\d|\bsetTimeout\b|\bsetInterval\b|timers\/promises|Atomics\.wait|waitForTimeout/;

test('the e2e files have no timer but the allowed ones', () => {
  const e2e = new URL('../e2e/', import.meta.url);
  const used = new Set(), more = [];
  for (const dir of ['', 'kinds/', 'scenarios/', 'fuzz/']) {
    for (const f of readdirSync(new URL(dir, e2e)).filter((f) => /\.m?js$/.test(f))) {
      for (const [i, line] of readFileSync(new URL(dir + f, e2e), 'utf8').split('\n').entries()) {
        if (!TIMER.test(line)) continue;
        const at = ALLOWED.findIndex(([file, reads], k) => file === dir + f && line.includes(reads) && !used.has(k));
        if (at < 0) more.push(`${dir + f}:${i + 1}: ${line.trim().slice(0, 100)}`); else used.add(at);
      }
    }
  }
  assert.deepEqual(more, [], `wait for rest, an event or a condition instead:\n${more.join('\n')}`);
  assert.deepEqual(ALLOWED.filter((_, k) => !used.has(k)), [], 'allowed timers that are gone: drop them');
});

test('a time without a condition, or a long pace, is refused', async () => {
  const d = driver(async () => ({}));
  await assert.rejects(d.quietFor(900, 'nothing'), /without a condition/);
  assert.throws(() => pace(PACE_MAX + 1), /at most/);
  assert.throws(() => pace(), /at most/);
});
