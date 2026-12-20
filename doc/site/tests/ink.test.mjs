// A drawn formula read by where its strokes stand (strokes.ts `formula`, `tex`): which strokes make one symbol, and what is
// a script, a limit, a fraction or under a root. The symbols are named by the test: matching them is the browser's part.
import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const { formula, signs, tex } = self.satexStrokes;
// glyphs in a unit cell: x 0..w, y from baseline 0 up to 1 (caps), lower case to .55
const arc = (cx, cy, rx, ry, a, b, n = 14) => Array.from({ length: n + 1 }, (_, i) => { const t = a + (b - a) * i / n; return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)]; });
const P = Math.PI;
const G = {
  x: [.5, [[0, .55], [.5, 0]], [[.5, .55], [0, 0]]], a: [.5, [...arc(.22, .27, .22, .27, .3, 2 * P + .3), [.46, .5], [.48, 0]]], n: [.5, [[0, .55], [0, 0], [.02, .35], [.2, .55], [.42, .45], [.45, 0]]],
  b: [.45, [[0, 1], [0, 0], [.2, 0], [.42, .25], [.2, .5], [0, .4]]], y: [.45, [[0, .55], [.22, .1]], [[.45, .55], [.05, -.45]]], i: [.1, [[.05, .5], [.06, 0]], [[.05, .78], [.06, .79]]],
  s: [.3, arc(.15, .4, .15, .14, .3, P * 1.4).concat(arc(.15, .14, .15, .14, P * .5, -P * .8))], 1: [.15, [[0, .75], [.15, 1], [.15, 0]]], 2: [.5, [[0, .8], [.2, 1], [.45, .8], [.3, .4], [0, 0], [.5, 0]]],
  3: [.45, [...arc(.2, .75, .22, .25, 2.4, -1.4), ...arc(.2, .25, .25, .25, 1.4, -2.6)]], '+': [.6, [[0, .4], [.6, .4]], [[.3, .7], [.3, .1]]], '-': [.5, [[0, .4], [.5, .41]]], '=': [.6, [[0, .5], [.6, .5]], [[0, .25], [.6, .26]]],
  S: [.8, [[.8, 1.2], [0, 1.2], [.4, .5], [0, -.3], [.8, -.3]]], '<=': [.6, [[.6, .8], [0, .5], [.6, .2]], [[0, 0], [.6, .0]]], '/': [.6, [[0, .4], [.6, .4]], [[.3, .68], [.31, .68]], [[.3, .1], [.31, .1]]], '.': [.1, [[.05, 0], [.06, .01]]],
};
let seed = 1; const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) - .5;
const ink = [], who = new Map();
const put = (c, x, y, k = 1) => { const [w, ...st] = G[c]; for (const s of st) { const t = s.map(([u, v]) => [100 * (x + k * u) + 2.5 * rnd(), 100 * (-(y + k * v)) + 2.5 * rnd()]); ink.push(t); who.set(t, c); } return x + k * w + .2; };
const line = (...p) => { const t = p.map(([u, v]) => [100 * u + rnd(), -100 * v + rnd()]); ink.push(t); who.set(t, '#'); };
const read = () => { const r = tex(formula(ink), (s) => { const c = new Set(s.strokes.map((t) => who.get(t))); return c.size === 1 ? [...c][0].replace('S', '\\sum').replace('<=', '\\le').replace('/', '\\div') : `?${[...c]}?`; }); ink.length = 0; return r; };
const row = (t, x = 0, y = 0, k = 1) => { for (const c of t.match(/<=|./g)) x = put(c, x, y, k); return x; };
const cases = {
  'x^{2}+\\frac{1}{2}': () => { let x = put('x', 0, 0); x = put('2', x - .1, .55, .6); x = put('+', x, 0); line([x, .4], [x + .8, .42]); put('1', x + .3, .55); put('2', x + .2, -.75); },
  '\\sqrt{x+1}': () => { line([0, .4], [.15, .5], [.35, -.1], [.6, 1.3], [3, 1.3]); row('x+1', .8); },
  '\\sqrt{\\frac{a}{b}}': () => { line([0, .4], [.15, .5], [.35, -1.1], [.6, 1.6], [2.2, 1.65]); line([.9, .4], [1.8, .4]); put('a', 1.1, .6); put('b', 1.1, -.8); },
  'a_{n}+b^{2}': () => { let x = put('a', 0, 0); x = put('n', x - .1, -.35, .6); x = put('+', x, 0); x = put('b', x, 0); put('2', x - .1, .75, .6); },
  '\\sum_{i=1}^{n}x_{i}': () => { let x = put('S', .5, 0); row('i=1', .25, -1.05, .5); put('n', .75, 1.35, .6); x = put('x', x, 0); put('i', x - .1, -.35, .6); },
  '\\sin x': () => row('sinx'),
  'x\\le3': () => row('x<=3'),
  'x\\div2': () => row('x/2'),
  'xy-12': () => row('xy-12'),
  'x^{-1}': () => { const x = put('x', 0, 0); row('-1', x - .1, .6, .6); },
  '\\frac{x^{2}+1}{\\frac{a}{b}}': () => { line([0, .4], [3, .4]); let x = put('x', .4, .7); x = put('2', x - .1, 1.2, .5); row('+1', x, .7); line([1, -.8], [2, -.8]); put('a', 1.2, -.55); put('b', 1.2, -2); },
  '\\frac{1}{2}x': () => { line([0, .4], [.7, .4]); put('1', .25, .6); put('2', .15, -.8); put('x', .95, .1); },
  '2.3': () => row('2.3'),
};
// Each layout, with a shaky hand, reads as its TeX; a symbol of several strokes (`i`, `=`, `≤`, `÷`) is one, two symbols never are.
for (const [want, draw] of Object.entries(cases)) test(`ink: ${want}`, () => {
  for (let k = 0; k < 10; k++) { draw(); assert.equal(read(), want); }
});
// Nothing drawn reads as nothing; a root with nothing under it yet is a root with an empty slot.
test('ink: empty, and a root alone', () => {
  assert.equal(formula([]), null);
  assert.equal(tex(null, () => 'x'), '');
  const root = formula([[[0, 60], [15, 50], [35, 110], [60, 0], [300, 0]]]);
  assert.equal(tex(root, () => '?'), '\\sqrt{}');
  assert.deepEqual(signs(root), []);
});
