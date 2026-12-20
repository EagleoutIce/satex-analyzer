// The shape a drawing looks like (strokes.ts `shapes`), on strokes as a hand draws them: jitter, uneven speed, open
// corners, any direction, any start. Every case runs over several seeds, sizes and both ways round.
import assert from 'node:assert/strict';
import { test, rng } from './harness.mjs';

const { shapes, simplify, steps } = self.satexStrokes;
const near = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
/** The way through `pts` as a hand draws it: slow at its ends and corners, each point off by up to `jitter` of the size. */
export function hand(pts, r, jitter = 0.008) {
  const size = Math.max(...pts.flatMap((p) => pts.map((q) => near(p, q)))), out = [];
  pts.slice(1).forEach((b, i) => {
    const a = pts[i], n = Math.max(2, Math.ceil((near(a, b) / size) * 40));
    for (let k = i ? 1 : 0; k <= n; k++) { const t = (1 - Math.cos((Math.PI * k) / n)) / 2; out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]); }
  });
  return out.map((p) => p.map((v) => v + (2 * r.float() - 1) * jitter * size));
}
const arc = (cx, cy, rx, ry, from, to, n = 40) => Array.from({ length: n + 1 }, (_, i) => { const t = from + ((to - from) * i) / n; return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)]; });
/** Each way, reversed too, over seeds and scales: `check(shapes, strokes)`. */
const each = (strokes, check, jitter) => {
  for (let seed = 1; seed <= 12; seed++) for (const back of [false, true]) for (const k of [0.3, 1, 200]) {
    const r = rng(seed), drawn = strokes.map((s) => hand((back ? [...s].reverse() : s).map((p) => p.map((v) => v * k)), r, jitter));
    check(shapes(drawn), back, k, `seed ${seed}, back ${back}, scale ${k}`);
  }
};
const is = (strokes, kind, also, jitter) => each(strokes, (got, back, k, where) => {
  assert.equal(got[0]?.kind, kind, `${where}: ${got.map((s) => `${s.kind} ${s.err.toFixed(3)}`).join(', ')}`);
  also?.(got[0], back, k, where);
}, jitter);

// A plain stroke reads as the plain thing, whatever its direction; a nearly level one is exactly level.
test('strokes: a line, level when nearly so', () => {
  is([[[0, 0], [4, 3]]], 'line', (s) => assert.deepEqual(s.tips, [false, false]));
  is([[[0, 0], [4, 0.2]]], 'line', (s) => assert.equal(s.pts[0][1], s.pts[1][1]));
  is([[[0, 0], [0.2, -5]]], 'line', (s) => assert.equal(s.pts[0][0], s.pts[1][0]));
});
// Corners make a polyline, a bow makes a curve: neither is taken for the other.
test('strokes: corners or a bow', () => {
  is([[[0, 0], [3, 0], [3, 2]]], 'polyline', (s, _, k) => { assert.equal(s.pts.length, 3); assert.ok(near(s.pts[1], [3 * k, 0]) < 0.25 * k); });
  is([[[0, 0], [1, 2], [2, 0], [3, 2]]], 'polyline', (s) => assert.equal(s.pts.length, 4));
  is([arc(0, 0, 3, 3, 0, Math.PI / 2)], 'curve');
  is([arc(0, 0, 3, 2, 0.2, Math.PI)], 'curve');
  is([Array.from({ length: 40 }, (_, i) => [i / 8, Math.sin((i / 39) * 2 * Math.PI)])], 'curve');
  is([Array.from({ length: 80 }, (_, i) => [i / 10, Math.sin((i / 79) * 6 * Math.PI)])], 'smooth');
});
// A box need not close, nor start at a corner; drawn in one to four strokes it is one box.
test('strokes: a rectangle, open corners, one to four strokes', () => {
  const box = (s, _, k) => { const [x0, y0, x1, y1] = [...s.pts[0], ...s.pts[1]]; assert.ok(near([x0, y0], [0, 0]) < 0.3 * k && near([x1, y1], [4 * k, 2 * k]) < 0.3 * k); };
  is([[[0, 0], [4, 0], [4, 2], [0, 2], [0, 0.3]]], 'rectangle', box);
  is([[[2, 0], [4, 0.1], [3.9, 2], [0, 2], [0.1, 0], [1.8, 0]]], 'rectangle', box);
  is([[[0, 0], [4, 0], [4, 2]], [[0.1, 0.1], [0, 2], [3.9, 2]]], 'rectangle', box);
  is([[[0, 0], [4, 0]], [[0, 2], [4, 2]], [[0, 0], [0, 2]], [[4, 0.1], [4, 1.9]]], 'rectangle', box);
});
// Round is round, also when the pen overshoots its start.
test('strokes: circles and ellipses', () => {
  is([arc(0, 0, 2, 2, 1, 1 + 2.1 * Math.PI)], 'ellipse');
  is([arc(0, 0, 3, 1.5, 0, 1.9 * Math.PI)], 'ellipse');
});
// A triangle or a diamond is neither box nor ellipse, and keeps its corners.
test('strokes: other closed shapes', () => {
  is([[[0, 0], [4, 0], [2, 3], [0.1, 0.1]]], 'polygon', (s) => assert.equal(s.pts.length, 3));
  is([[[2, 0], [4, 1.5], [2, 3], [0, 1.5], [1.9, 0.1]]], 'polygon', (s) => assert.equal(s.pts.length, 4));
});
// A box whose corners do not meet stays a box when the browser merges some pen moves (was: a polygon now and then), and
// slanted sides are no box (was: a trapezium and a parallelogram read as one).
test('strokes: a box by its level and upright sides', () => {
  let n = 7;
  const r = rng(5), kept = () => (n = n * 16807 % 2147483647) / 2147483647 > 0.1;
  const first = (pts) => shapes([hand(pts, r).filter((_, i, all) => i === 0 || i === all.length - 1 || kept())])[0].kind;
  for (let k = 0; k < 40; k++) {
    assert.equal(first([[-1, 1.5], [1.1, 1.6], [1, 2.5], [-1, 2.4], [-0.95, 1.6]]), 'rectangle');
    assert.equal(first([[0, 0], [4, 0], [5, 2], [1, 2], [0, 0.1]]), 'polygon');
  }
});
// A triangle is written from the corner the pen began at (was: from the one farthest out).
test('strokes: a polygon starts where the pen did', () => {
  const [s] = shapes([hand([[4, 1.5], [6, 1.5], [5, 2.5], [4.05, 1.6]], rng(3))]);
  assert.ok(s.kind === 'polygon' && Math.hypot(s.pts[0][0] - 4, s.pts[0][1] - 1.5) < 0.3, JSON.stringify(s));
});
// The head: hooked on in the same stroke, a V of its own, or two barbs; its side is the tip, and without it the line stays on offer.
test('strokes: arrows', () => {
  const tipAt = (want) => (s, back) => assert.deepEqual(s.tips, back ? [!want[0] && want[1], want[0]] : want);
  is([[[0, 0], [5, 0], [4.3, 0.5]]], 'line', tipAt([false, true]));
  is([[[0, 0], [5, 2], [4.2, 2.2], [5, 2], [4.6, 1.2]]], 'line', tipAt([false, true]));
  for (const mark of [[[[4.3, 0.5], [5, 0], [4.3, -0.5]]], [[[5, 0], [4.3, 0.5]], [[5.05, 0], [4.3, -0.5]]]]) {
    for (let seed = 1; seed < 9; seed++) {
      const r = rng(seed), got = shapes([[[0, 0], [5, 0]], ...mark].map((s) => hand(s, r)));
      assert.deepEqual([got[0].kind, got[0].tips], ['line', [false, true]]);
      assert.ok(got.some((s) => s.kind === 'line' && !s.tips[1]), 'the plain line is offered too');
    }
  }
  is([arc(0, 0, 3, 3, 0, Math.PI / 2), [[0.8, 3.5], [0, 3], [0.8, 2.6]]], 'curve', (s) => assert.ok(s.tips[0] !== s.tips[1]));
});
// A short arrow's head is as large as a long one's, so large for its line (was: read as a line and a corner of its own).
test('strokes: a short arrow', () => {
  for (let seed = 1; seed < 9; seed++) {
    const r = rng(seed), got = shapes([hand([[0, 1.4], [0.05, 0.6]], r), hand([[-0.25, 0.85], [0, 0.55], [0.25, 0.85]], r)]);
    assert.deepEqual([got[0]?.kind, got[0]?.tips], ['line', [false, true]]);
  }
});
// Strokes that are no one shape say so: the editor then keeps them apart.
test('strokes: not one shape', () => {
  const r = rng(3);
  assert.deepEqual(shapes([hand([[0, 0], [4, 0]], r), hand([[0, 2], [4, 2]], r)]), []);
  assert.deepEqual(shapes([[[1, 1]]]), [], 'a tap');
  assert.deepEqual(shapes([]), []);
});
// Undo walks back and forth over states, and a new step drops the undone ones (the pad and its Ctrl+Z).
test('strokes: undo and redo', () => {
  let v = 0;
  const s = steps(() => v, (w) => { v = w; });
  for (const w of [1, 2, 3]) { s.step(); v = w; }
  s.undo(); s.undo();
  assert.equal(v, 1);
  s.redo();
  assert.equal(v, 2);
  s.step(); v = 9; s.redo();
  assert.equal(v, 9);
  for (let i = 0; i < 5; i++) s.undo();
  assert.equal(v, 0);
  assert.deepEqual(simplify([[0, 0], [1, 0.01], [2, 0]], 0.1), [[0, 0], [2, 0]]);
});
