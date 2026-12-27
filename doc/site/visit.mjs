// Opens one example in the page's own engine, as a first visit does, and keeps what the engine stored for the next
// one: the site ships it (build.py `visits`), so a first visit starts as a second.
//   node visit.mjs SITE MANIFEST.json EXAMPLE OUT   (SITE: a file: URL ending in `/`)
// Writes OUT/view.json: the files (their bytes in OUT/files, one after another), the findings and typeset rows shown, and
// the bundles its run read beside those its packages name.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import { loadModule, needed } from './load.mjs';

const [site, listing, example, out] = process.argv.slice(2);
const manifest = JSON.parse(readFileSync(listing, 'utf8')), kernel = manifest.kernels[0];
const bytes = (path) => new Uint8Array(readFileSync(fileURLToPath(site + path)));
const encode = (text) => new TextEncoder().encode(text);
const module = { exports: {} };
new Function('module', 'exports', 'require', '__dirname', '__filename', readFileSync(fileURLToPath(site + manifest.js), 'utf8'))(
  module, module.exports, createRequire(import.meta.url), '/', '/satex.js');

const notes = [], SatexEngine = loadModule('worker.js');
const engine = SatexEngine(module.exports, () => {}, null, () => {}, (m) => notes.push(m));
await engine.init(site, manifest, { wasm: bytes(manifest.wasm), bundle: bytes(kernel.bundle) });

// As playground.js opens it (`example`, `restart`, `flags`): the same folder, settings and texts are the same keys.
const files = [example, ...manifest.projects[example] ?? []], texts = Object.fromEntries(files.map((n) => [n, manifest.texts[n]]));
const dir = `/work/ex/${example.replace(/\.[^.]+$/, '')}`, uri = (n) => `file://${dir}/${n}`;
const named = new Set(needed(manifest, kernel, Object.values(texts))), loaded = new Set();
const shipped = new Set(kernel.files.map(([path]) => path));
const fetched = async (entries) => { for (const e of entries) { loaded.add(e); e.files.forEach(([path]) => shipped.add(path)); } await engine.bundles(site, entries, entries.map((e) => bytes(e.bundle))); };
await fetched(needed(manifest, kernel, Object.values(texts), manifest.seeds[example]));
engine.project(dir, Object.fromEntries(files.map((n) => [n, encode(texts[n])])));
engine.reset([...kernel.args, '--config', '/work/satex.yaml', ...process.env.VISIT_LOG ? ['-vv'] : [], '-f', example], dir);
let id = 0;
const ask = async (method, params) => (await engine.lsp({ jsonrpc: '2.0', id: ++id, method, params })).find((m) => m.id === id)?.result;
// The idle work goes on for as long as names are left to try: what is done by then ships, the page goes on from there.
const IDLE_MS = 60_000;
const tell = async (method, params = {}) => { const end = performance.now() + IDLE_MS; notes.push(...await engine.lsp({ jsonrpc: '2.0', method, params }, undefined, () => performance.now() > end)); };
await ask('initialize', { processId: null, rootUri: `file://${dir}`, capabilities: {} });
await tell('initialized');
for (const n of [...files.slice(1), example]) await tell('textDocument/didOpen', { textDocument: { uri: uri(n), languageId: 'latex', version: 1, text: texts[n] } });
await tell('satex/analyze', { first: uri(example), typeset: uri(example), files: true });
// a file the run found absent and a bundle holds: the page fetches it and runs again (playground.js `absentBundles`)
const holder = new Map(manifest.packages.filter((p) => p.kernel === kernel.id).flatMap((p) => p.files.map(([f]) => [f.split('/').pop(), p.id])));
for (;;) {
  await tell('satex/analyze');
  const read = await ask('workspace/executeCommand', { command: 'satex/query', arguments: [{ file: `${dir}/${example}`, queries: [{ type: 'files' }] }] });
  const absent = (read?.[0]?.records ?? []).filter((f) => f.kind === 'absent' && holder.has(f.file)).map((f) => holder.get(f.file));
  const lacking = needed(manifest, kernel, [], absent).filter((e) => !loaded.has(e));
  if (!lacking.length) break;
  await fetched(lacking);
}
const rows = await ask('satex/typeset', { textDocument: { uri: uri(example) } });
await tell('satex/keep');

// what the page shows of them: each finding with its actions, as `satex/settled` sends them
const findings = {};
for (const { method, params } of notes) if (method === 'textDocument/publishDiagnostics') findings[params.uri.replace(`file://${dir}/`, '')] = { diagnostics: params.diagnostics };
const start = { line: 0, character: 0 };
for (const [n, found] of Object.entries(findings)) {
  found.actions = found.diagnostics.length ? await ask('textDocument/codeAction', { textDocument: { uri: uri(n) }, range: { start, end: start }, context: { diagnostics: found.diagnostics } }) ?? [] : [];
}
const made = engine.caches().filter((c) => !shipped.has(c.path));
// The run's own, with the verdicts of the small runs its findings and rows asked for (`kept-`): a package's caches come
// with its bundle, in the form every document reads.
const own = made.filter((c) => /^\/cache\/(build|checkpoints|kept)-/.test(c.path));
mkdirSync(out, { recursive: true });
writeFileSync(`${out}/files`, Buffer.concat(own.map((c) => engine.read(c.path).data)));
writeFileSync(`${out}/view.json`, JSON.stringify({ findings, rows, seeds: [...loaded].filter((e) => !named.has(e)).map((e) => e.id), files: own.map((c) => [c.path, c.size]) }));
const log = notes.filter((m) => m.method === 'satex/log').flatMap((m) => m.params);
console.log(`${example}: made ${made.map((c) => `${c.path} ${c.size}`).join(', ')}`);
if (process.env.VISIT_LOG) console.log(log.join('\n'));
