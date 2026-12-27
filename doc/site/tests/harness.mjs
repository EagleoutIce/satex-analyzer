// The shared ground of the site's unit tests (doc/site/tests/*.test.mjs, run by doc/site/views.test.mjs): the site's
// scripts loaded as the browser loads them, a test registry, and a seeded random source so every run is the same.
import { readFileSync } from 'node:fs';
import { load } from '../load.mjs';

globalThis.self = globalThis;
// what the page build and `satex/names` give the scripts
const settings = JSON.parse(readFileSync(new URL('../../../satex.schema.json', import.meta.url), 'utf8')).properties;
self.satexConfig = {
  math_environments: settings.conventions.properties.completion.properties.math_environments.default,
  verbatim: settings.lints.properties.early.properties.verbatim.default,
};
for (const f of ['./escape.js', './lengths.js', './snapshot.js', './sketch.js', './strokes.js', './views.js', './layers.js', './pdfedit.js', './mathlayout.js', './dialogs.js', './actions.js', './refactor.js', './bib.js', './search.js', './texlive.js', './texlive-model.js', './texlive-options.js', './bench.js']) load(f);
export { load };

/** The tests registered so far: `[file, name, fn]`; the runner runs them in order. */
export const tests = [];
let file = '';
/** Names the file whose tests follow (the runner sets it before each import). */
export const from = (f) => { file = f; };
/** Registers test `name`; `fn` may be async. */
export const test = (name, fn) => { tests.push([file, name, fn]); };
/** Whether a runner runs the registered tests: a test file started by itself registers them only, which is no pass. */
export const run = { started: false };
process.on('exit', () => {
  if (run.started || !tests.length) return;
  console.error('no test ran: use `node doc/site/tests/run.mjs NAME`');
  process.exitCode = 1;
});

/** A seeded random source (mulberry32): `int(n)` in 0..n-1, `pick(list)`, `chance(p)`, `float()`. */
export function rng(seed) {
  let s = seed >>> 0;
  const float = () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const int = (n) => Math.floor(float() * n);
  return { float, int, pick: (l) => l[int(l.length)], chance: (p) => float() < p };
}
/** `text` with `[a, b, body]` applied. */
export const apply = (text, [a, b, body]) => text.slice(0, a) + body + text.slice(b);
