import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { test } from './harness.mjs';

const B = self.satexBench;
const run = (doc, wall, more = {}) => ({ doc, kernel: 'pdftex', wall, end: true, steps: Math.round(wall * 1000), ...more });
const entry = (version, date, runs, more = {}) => ({ version, date, commit: 'abc1234', runs, ...more });
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} is not ${b}`);
const wall = (r) => r.wall;

test('bench: a document missing in one release moves no mean', () => {
  const s = B.linked([entry('1.0.0', '1', [run('a', 1), run('slow', 100)]), entry('1.0.1', '2', [run('a', 2)]), entry('1.0.2', '3', [run('a', 2), run('slow', 100)])], wall);
  assert.deepEqual(s.ratio, [null, 2, 1]);
  assert.deepEqual(s.shared, [0, 1, 1]);
  assert.deepEqual(s.level, [1, 2, 2]);
});

test('bench: a line goes on over what was not measured, never into other timing', () => {
  assert.deepEqual(B.stretches([1, 2, null, null, 3, 4], new Set()), { runs: [[0, 1], [4, 5]], bridges: [[1, 4]] });
  assert.deepEqual(B.stretches([1, null, 3, 4], new Set([1])), { runs: [[0], [2, 3]], bridges: [] });
  assert.deepEqual(B.stretches([null, 1, 2], new Set([2])), { runs: [[1], [2]], bridges: [] });
});

test('bench: a new document and one that does not end are left out', () => {
  const s = B.linked([entry('1.0.0', '1', [run('a', 1), run('b', 4)]), entry('1.0.1', '2', [run('a', 1), run('b', 1, { end: false }), run('new', 50)])], wall);
  assert.deepEqual([s.ratio[1], s.shared[1]], [1, 1]);
  const e = B.ends(entry('1', '1', [run('b', 1)]), entry('2', '2', [run('b', 1, { end: false })]));
  assert.deepEqual(e, { stuck: [], gained: [], lost: ['b (pdftex)'] });
});

test('bench: one release only, and none', () => {
  const s = B.linked([entry('1.0.0', '1', [run('a', 3)])], wall);
  assert.deepEqual([s.level, s.ratio], [[1], [null]]);
  near(s.value[0], 3);
  assert.deepEqual(B.linked([], wall).level, []);
  assert.deepEqual(B.changes([entry('1.0.0', '1', [run('a', 3)])]), []);
});

test('bench: every ratio follows from the two figures shown', () => {
  const data = JSON.parse(readFileSync(new URL('../bench/data.json', import.meta.url), 'utf8'));
  for (const get of [(r) => r.cpu ?? r.wall, (r) => r.steps, (r) => r.peak]) {
    const s = B.linked(B.ordered(data), get, () => true, true);
    let last = -1;
    s.value.forEach((v, i) => {
      if (s.ratio[i] != null) near(v / s.value[last], s.ratio[i]);
      if (v != null) last = i;
    });
  }
  for (const c of B.changes(B.ordered(data))) near(c.to / c.from, c.factor);
});

test('bench: another way to measure starts a new stretch', () => {
  const list = [entry('1.0.0', '1', [run('a', 1)]), entry('1.0.1', '2', [run('a', 9)], { scenario: 'build' })];
  const s = B.linked(list, wall, () => true, true);
  assert.deepEqual([s.ratio[1], s.level[1], s.start[1]], [null, 1, true]);
  assert.deepEqual(B.changes(list), []);
});

test('bench: sums are over the documents each release of a stretch has', () => {
  const list = [entry('1', '1', [run('a', 1), run('b', 2)]), entry('2', '2', [run('a', 3)]), entry('3', '3', [run('a', 4), run('c', 5)], { scenario: 'build' })];
  const s = B.summed(list, wall, () => true, true);
  assert.deepEqual([s.value, s.count], [[1, 3, 9], [1, 1, 2]]);
});

test('bench: change marks use steps without a spread, else the time beyond it', () => {
  const by = (a, b) => B.changes([entry('1', '1', [a]), entry('2', '2', [b])]).filter((c) => c.scope === 'all documents');
  assert.deepEqual(by(run('a', 1), run('a', 1.02)), []);
  const [c] = by(run('a', 1), run('a', 1.2));
  assert.deepEqual([c.worse, c.measure, c.at], [true, 'steps', 1]);
  assert.equal(by(run('a', 2), run('a', 1))[0].worse, false);
  const spread = (w, lo, hi) => run('a', w, { spread: { cpu: [lo, hi] } });
  assert.deepEqual(by(spread(1, 0.8, 1.3), spread(1.2, 1.1, 1.4)), [], 'within the noise');
  assert.equal(by(spread(1, 0.99, 1.01), spread(1.2, 1.19, 1.22))[0].measure, 'time');
});

test('bench: a release without figures is listed, not left out', () => {
  const list = B.unmeasured([entry('1.0.0', '2026-01-02', [run('a', 1)]), entry('1.0.2', '2026-03-01', [run('a', 2)])],
    [['1.0.2', '2026-03-01'], ['1.0.1', '2026-02-01'], ['1.0.0', '2026-01-02'], ['0.9.0', '2025-01-01']]);
  assert.deepEqual(list.map((e) => [e.version, e.runs.length]), [['1.0.0', 1], ['1.0.1', 0], ['1.0.2', 1]]);
  assert.equal(B.changes(list)[0].at, 2);
  assert.equal(B.linked(list, wall).ratio[2], 2);
});

test('bench: releases order by version, whenever they were measured', () => {
  const list = [entry('0.2.10', '2026-01-03', []), entry('unreleased', '2026-01-02', []), entry('0.2.9', '2026-02-01', []), entry('0.2.2', '2026-01-01', [])];
  assert.deepEqual(B.ordered(list).map((e) => e.version), ['0.2.2', 'unreleased', '0.2.9', '0.2.10']);
});

test('bench: a mark says what its number says', () => {
  const data = B.ordered(JSON.parse(readFileSync(new URL('../bench/data.json', import.meta.url), 'utf8')));
  const s = B.linked(data, (r) => r.cpu ?? r.wall, () => true, true), m = B.marks(s.ratio);
  s.ratio.forEach((v, i) => assert.equal(m.get(i), v == null || Math.abs(v - 1) < 0.05 ? undefined : v > 1, data[i].version));
  assert.deepEqual([...B.marks([null, 1.8, 0.49, 1.01], (i) => i !== 1)], [[2, false]]);
});

test('bench: factors in words', () => {
  assert.equal(B.factor(1.12), '12% more time');
  assert.equal(B.factor(0.81, 'steps'), '19% fewer steps');
  assert.equal(B.factor(1.001), 'unchanged');
});

test('bench: the chart names a release without figures quietly and draws no bar', () => {
  const box = { clientWidth: 900, innerHTML: '', querySelectorAll: () => [] };
  const spec = { labels: ['0.1', '0.2', '0.3', '0.4', '0.5'], tips: ['a', 'not measured', 'c', 'd', 'e'], fmt: String, h: 270, name: 'x', minor: new Map(), ref: 1,
    series: [{ id: 'all', name: 'time', values: [1, null, 0.8, 1, 0.9], color: '--c4', dash: '' }], ratios: [null, null, '-20%', null, '-10%'], missing: new Set([1]), breaks: new Set([3]) };
  B.plot(box, spec);
  const svg = box.innerHTML;
  assert.doesNotMatch(svg, /rotate\(|measured differently|b-cut/);
  assert.match(svg, /class="b-missing"[^>]*>0\.2</);
  assert.equal(svg.match(/class="b-missing"/g).length, 1);
  assert.match(svg, /aria-label="not measured"/);
  assert.equal(svg.match(/>new scale</g).length, 1);
  // the line passes over 0.2 dotted and never leads from 0.3 to 0.4
  assert.equal(svg.match(/class="b-bridge"/g).length, 1);
  assert.equal(svg.match(/class="b-line"/g).length, 3);
});

test('bench: the scripts', () => {
  const scripts = fileURLToPath(new URL('../../../scripts', import.meta.url));
  execFileSync('python3', ['-m', 'unittest', 'discover', '-s', scripts, '-p', 'test_bench.py'], { stdio: 'pipe', env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });
});
