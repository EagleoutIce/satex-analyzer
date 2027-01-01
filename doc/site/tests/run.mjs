import { readdirSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { tests, from, run } from './harness.mjs';
import { loadSite } from './site-page.mjs';

const dir = new URL('./', import.meta.url);

/** Runs the test files whose name holds one of `args`, or all. `--except NAME` leaves those named so out. */
export async function main(args = []) {
  const at = args.indexOf('--except'), except = at < 0 ? [] : args.slice(at + 1), only = at < 0 ? args : args.slice(0, at);
  if (except.length) console.log(`left out: ${except.join(', ')}`);
  const files = readdirSync(dir).filter((f) => f.endsWith('.test.mjs') && (!only.length || only.some((o) => f.includes(o))) && !except.some((o) => f.includes(o))).sort();
  const silent = [], broken = [];
  for (const f of files) {
    from(f);
    const n = tests.length;
    try {
      await import(new URL(f, dir).href);
      if (tests.length === n) silent.push(f);
    } catch (e) {
      broken.push(f);
      console.error(`FAIL ${f}: does not load\n${e?.stack ?? e}\n`);
    }
  }
  run.started = true;
  loadSite();
  const t0 = performance.now(), per = new Map();
  let failed = 0;
  for (const [file, name, fn] of tests) {
    const s = per.get(file) ?? { n: 0, bad: 0, ms: 0 }, t = performance.now();
    per.set(file, s);
    try { await fn(); } catch (e) { failed++; s.bad++; console.error(`FAIL ${file}: ${name}\n${e?.stack ?? e}\n`); }
    s.n++;
    s.ms += performance.now() - t;
  }
  for (const [file, s] of per) console.log(`${s.bad ? 'FAIL' : 'ok  '} ${file.padEnd(28)} ${String(s.n).padStart(3)} tests ${s.ms.toFixed(0).padStart(5)} ms${s.bad ? `, ${s.bad} failed` : ''}`);
  console.log(`${tests.length - failed}/${tests.length} passed in ${((performance.now() - t0) / 1000).toFixed(2)} s`);
  for (const f of silent) console.error(`FAIL ${f}: no test ran`);
  if (!files.length) console.error(`FAIL no test file for ${args.join(' ')}`);
  return failed + silent.length + broken.length + (files.length ? 0 : 1);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) process.exitCode = (await main(process.argv.slice(2))) ? 1 : 0;
