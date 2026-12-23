// Whether the built wasm analyzes at all, in seconds and without a browser: the worker's own engine (worker.ts) under
// node, the site's wasm and kernel bundle, one small document. A 32-bit fault in src/ passes every native test and
// stops the analyzer on every document here.
//   node doc/site/e2e/smoke.mjs target/site        # exit 1 when the analyzer stops or misses the finding
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import vm from 'node:vm';
import { loadModule } from '../load.mjs';

const site = process.argv[2] ?? 'target/site', t0 = performance.now();
const read = (name) => readFileSync(join(site, name));
const end = (why, lines = []) => {
  console.log(`${why ? 'FAIL' : 'ok  '} wasm smoke ${((performance.now() - t0) / 1000).toFixed(1)} s${why ? `: ${why}` : ''}${lines.map((l) => `\n    ${String(l).slice(0, 300)}`).join('')}`);
  process.exit(why ? 1 : 0);
};
try {
  const manifest = JSON.parse(/<script[^>]*\bid="?satex-play\b[^>]*>([^]*?)<\/script>/.exec(read('play/index.html'))[1]);
  const glue = join(site, manifest.js), kernel = manifest.kernels[0];
  globalThis.require = createRequire(import.meta.url); globalThis.__filename = glue; globalThis.__dirname = join(site, 'play');
  vm.runInThisContext(`${readFileSync(glue, 'utf8')}\nglobalThis.createSatex = createSatex;`, { filename: glue });
  const engine = loadModule('./worker.js')(globalThis.createSatex);
  const up = await engine.init('', manifest, { wasm: new Uint8Array(read(manifest.wasm)), bundle: new Uint8Array(read(kernel.bundle)) });
  if (up.imported.status !== 0) end(`the kernel's caches were not imported (${up.imported.status})`, up.imported.lines.slice(-8).map((l) => l[1]));
  const text = '\\documentclass{article}\n\\begin{document}\n\\newcommand{\\known}{fine}\\known\n\\satexsmokeundefined\n\\end{document}\n';
  engine.project('/work', { 'smoke.tex': new TextEncoder().encode(text) });
  const run = await engine.run([...kernel.args, '--format', 'json', 'lint', '-f', 'smoke.tex']);
  const out = run.lines.filter((l) => l[0] === 'out').map((l) => l[1]).join('\n'), said = run.lines.map((l) => l[1]).filter((l) => l.trim()).slice(-8);
  // 101: a panic
  if (run.status === 'aborted' || run.status === 101) end('the analyzer stopped on a five-line document', said);
  if (!out.includes('satexsmokeundefined')) end(`the undefined command was not found (exit ${run.status})`, said);
  // The page's first document: every run it makes (a lint rule's sub-run under another engine among them) finds its
  // kernel in the bundle. A kernel built inline takes minutes in the browser, and every edit waits on it.
  const first = 'thesis.tex', t1 = performance.now();
  const example = (name) => readFileSync(new URL(`../examples/${name}`, import.meta.url));
  engine.project('/work', { [first]: example(first), 'refs.bib': example('refs.bib') });
  const lint = await engine.run([...kernel.args, '-vv', '--format', 'json', 'lint', '-f', first]);
  const built = lint.lines.map((l) => l[1]).filter((l) => /building kernel cache/.test(l));
  if (built.length) end(`${first} builds a kernel the bundle lacks`, built);
  if (performance.now() - t1 > 20000) end(`${first} took ${((performance.now() - t1) / 1000).toFixed(0)} s`);
  end();
} catch (e) { end(String(e?.message ?? e)); }
