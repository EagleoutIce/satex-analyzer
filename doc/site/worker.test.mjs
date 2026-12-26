// The engine of worker.js over a stand-in for the Emscripten module: node doc/site/worker.test.mjs
import { loadModule } from './load.mjs';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { scratchDir } from './profile.mjs';

const SatexEngine = loadModule('./worker.js');

// A file system that keeps what a boot wrote and the times set on it.
const boots = [];
const memWrite = ({ node }, bytes, offset, length, at) => { node.contents.set(bytes.subarray(offset, offset + length), at); return length; };
const createSatex = async () => {
  const nodes = new Map();
  const FS = {
    mkdirTree() {}, chdir() {},
    // as MEMFS: a write copies unless `canOwn` hands the bytes over
    writeFile(path, data, { canOwn } = {}) { const t = Date.now(), contents = canOwn ? data : data.slice(); nodes.set(path, { contents, usedBytes: data.length, stream_ops: { write: memWrite }, mtime: t, ctime: t }); },
    lookupPath(path) { return { node: nodes.get(path) }; },
    doSetAttr(_, node, attr) { Object.assign(node, attr); },
    stat(path) { const n = nodes.get(path); return { mode: 0, mtime: new Date(n.mtime), size: n.usedBytes }; },
    isDir: () => false, readdir: () => [],
  };
  boots.push(nodes);
  return { FS, callMain: () => 0 };
};
const engine = SatexEngine(createSatex);
const stamp = (boot, path) => { const n = boots[boot].get(path); return `${n.mtime}|${n.ctime}`; };
const text = (t) => new TextEncoder().encode(t);

engine.project('/work', { 'a.tex': text('one'), 'b.tex': text('two') });
await engine.run(['lint']);
await new Promise((r) => setTimeout(r, 5));
await engine.run(['lint']);
assert.equal(stamp(1, '/work/a.tex'), stamp(0, '/work/a.tex'), 'an unchanged file keeps its stamp from boot to boot');

engine.project('/work', { 'a.tex': text('uno') });
await engine.run(['lint']);
assert.notEqual(stamp(2, '/work/a.tex'), stamp(1, '/work/a.tex'), 'a changed file has a new stamp');
assert.equal(stamp(2, '/work/b.tex'), stamp(1, '/work/b.tex'), 'its neighbour keeps its own');

// a run's edits are new each time, and never take the stamp the kept text had
await engine.run(['lint'], { '/work/b.tex': text('dos') });
assert.notEqual(stamp(3, '/work/b.tex'), stamp(2, '/work/b.tex'));
await engine.run(['lint']);
assert.equal(stamp(4, '/work/b.tex'), stamp(2, '/work/b.tex'), 'without the edit, the kept text and its stamp');
// an instance shares the bytes it is given (a copy of the tree per instance took gigabytes of a tab), and what it
// writes into such a file stays its own
{
  const tree = text('shared');
  engine.project('/work', { 'a.tex': tree });
  await engine.run(['lint']);
  const node = boots.at(-1).get('/work/a.tex');
  assert.equal(node.contents, tree, 'an instance holds no copy of a file');
  node.stream_ops.write({ node }, text('S'), 0, 1, 0);
  assert.equal(new TextDecoder().decode(node.contents), 'Shared');
  assert.equal(new TextDecoder().decode(engine.read('/work/a.tex').data), 'shared', 'a write into it reaches no other instance');
}
console.log('worker.test.mjs: ok');

// Bundles: kept whole in the store by name, checked against the digest the name holds, retried, and a
// language server already up sees a load's files without a restart.
{
  const { gzipSync } = await import('node:zlib');
  const { createHash } = await import('node:crypto');
  const body = text('\\ProvidesPackage{x}');
  const gz = gzipSync(body);
  const entry = { id: 'pdftex/x', label: 'x', size: gz.length, bundle: `pkg/pdftex-x-${createHash('sha256').update(gz).digest('hex').slice(0, 12)}.bin.gz`, files: [['/texmf.bundle/x.sty', body.length]] };
  const kept = new Map();
  const store = { bundle: async (n) => kept.get(n) ?? null, keepBundle: async (n, d) => { kept.set(n, d); }, unbundle: async (n) => { kept.delete(n); } };
  let asked = 0, answers = [];
  globalThis.fetch = async () => { asked++; const a = answers.shift() ?? gz; if (a instanceof Error) throw a; return new Response(a); };
  const settle = () => new Promise((r) => setTimeout(r, 10));

  // a reload mid-download: what failed was not kept, the retry lands and is kept whole
  answers = [new Error('connection reset'), gz.subarray(0, gz.length >> 1)];
  const first = SatexEngine(createSatex, () => {}, store);
  await first.bundles('/', [entry]);
  await settle();
  assert.equal(asked, 3, 'two failures (one a cut-off body), then the whole bundle');
  assert.deepEqual(kept.get(entry.bundle), new Uint8Array(gz), 'only the whole, checked bundle is kept');
  assert.deepEqual(first.read('/texmf.bundle/x.sty').data, body);

  // a reload after everything arrived: no download
  asked = 0;
  const second = SatexEngine(createSatex, () => {}, store);
  await second.bundles('/', [entry]);
  assert.equal(asked, 0, 'a kept bundle is read from the store');
  assert.deepEqual(second.read('/texmf.bundle/x.sty').data, body);

  // a set of packages lands whole: the tree holds none while one is still on its way. Pins forest analyzed without tikz
  // under load: the run took minutes and ended the analyzer (2026-12-19)
  {
    const other = { ...entry, id: 'pdftex/y', bundle: entry.bundle.replace('-x-', '-y-'), files: [['/texmf.bundle/y.sty', body.length]] }, was = globalThis.fetch;
    let arrive;
    globalThis.fetch = async (url) => { if (String(url).includes('-y-')) await new Promise((r) => { arrive = r; }); return new Response(gz); };
    const pair = SatexEngine(createSatex, () => {}, { bundle: async () => null, keepBundle: async () => {} }), load = pair.bundles('/', [entry, other]);
    await settle();
    assert.equal(pair.read('/texmf.bundle/x.sty').data, null, 'the first waits for the second');
    arrive();
    await load;
    for (const f of ['x', 'y']) assert.deepEqual(pair.read(`/texmf.bundle/${f}.sty`).data, body);
    globalThis.fetch = was;
  }

  // a damaged copy in the store is dropped and fetched again
  const bad = new Uint8Array(gz); bad[bad.length - 9] ^= 1;
  kept.set(entry.bundle, bad);
  await SatexEngine(createSatex, () => {}, store).bundles('/', [entry]);
  await settle();
  assert.equal(asked, 1, 'a damaged kept bundle is fetched again');
  assert.deepEqual(kept.get(entry.bundle), new Uint8Array(gz));

  // downloaded ahead: kept in the store, not in the analyzer's tree (a small device's memory), and unpacked without a download once asked for
  kept.clear(); asked = 0;
  const small = SatexEngine(createSatex, () => {}, store), before = boots.length;
  await small.ahead('/', [entry]);
  await small.ahead('/', [entry]);
  assert.equal(asked, 1, 'fetched once');
  assert.equal(small.read('/texmf.bundle/x.sty').data, null, 'nothing is unpacked');
  assert.equal(boots.length, before, 'and no analyzer starts');
  await small.bundles('/', [entry]);
  assert.equal(asked, 1, 'a load takes it from the store');
  assert.deepEqual(small.read('/texmf.bundle/x.sty').data, body);

  // a bundle's files of the engine's cache lie in place: no run imports them, the store keeps the bundle alone. One this
  // browser's engine wrote meanwhile (the state after the visitor's edit) stays
  const state = text('stored by the site'), own = text('stored by this browser'), packed = gzipSync(state), space = 'satex-1.wasm';
  const run = { id: 'visit/a.tex', label: 'a', size: packed.length, bundle: `visit/a-${createHash('sha256').update(packed).digest('hex').slice(0, 12)}.bin.gz`, files: [['/cache/checkpoints-a.postcard', state.length]] };
  const put = [], visitor = (had) => SatexEngine(createSatex, () => {}, { load: async () => had, put: async (_, entries) => { put.push(...entries); } });
  const kernel = { id: 'pdftex', label: 'k', size: packed.length, bundle: run.bundle.replace('visit/a', 'k'), files: [['/cache/format-a.postcard', state.length]] };
  const wasm = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
  for (const [had, wanted] of [[[], state], [[['/cache/checkpoints-a.postcard', own]], own]]) {
    const visit = visitor(had), started = boots.length;
    await visit.init('/', { wasm: space, kernels: [kernel], packages: [] }, { wasm, bundle: new Uint8Array(packed) });
    await visit.bundles('/', [run], [new Uint8Array(packed)]);
    assert.deepEqual(visit.read('/cache/checkpoints-a.postcard').data, wanted);
    assert.deepEqual(visit.read('/cache/format-a.postcard').data, state);
    assert.equal(boots.length, started, 'no analyzer runs to import them');
  }
  assert.deepEqual(put, [], 'nor are they stored twice');

  // the replay of a page's messages: a server is up, a package lands, the next analysis runs in the same instance and finds its files
  const lspBoots = [];
  const lspSatex = async (options) => {
    const m = await createSatex(options);
    lspBoots.push(m);
    const nodes = boots.at(-1);
    Object.assign(m, { stringToNewUTF8: () => 0, UTF8ToString: () => '[]', _free() {}, _satex_lsp: () => 0, has: (p) => nodes.has(p) });
    m.FS.readdir = () => []; m.FS.unlink = (p) => nodes.delete(p);
    return m;
  };
  const page = SatexEngine(lspSatex, () => {}, store);
  page.project('/work', { 'a.tex': text('\\usepackage{x}') });
  page.reset(['-f', 'a.tex']);
  await page.lsp({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} });
  await page.bundles('/', [entry]);
  await page.lsp({ jsonrpc: '2.0', method: 'satex/analyze', params: {} });
  assert.equal(lspBoots.length, 1, 'a package load needs no new server');
  assert.ok(lspBoots[0].has('/texmf.bundle/x.sty'), 'the running server has the package files');
}
console.log('worker.test.mjs: bundles ok');

// `satex gui`: LocalEngine over a stand-in for its server (crates/cli/src/cli/gui/mod.rs).
{
  const { LocalEngine } = SatexEngine;
  const asked = [], held = [], statuses = [], notes = [];
  let cancel = null;
  globalThis.fetch = async (url, init = {}) => {
    const u = new URL(url), path = u.pathname.replace('/__satex/', '');
    asked.push([init.method ?? 'GET', path, u.searchParams.get('path') ?? u.searchParams.get('s')]);
    if (path === 'local') return new Response(JSON.stringify({ dir: '/p', name: 'p', root: null, files: [['main.tex', 5]] }));
    if (path === 'file') return init.method ? new Response('') : new Response('hello');
    if (path === 'lsp/cancel') { cancel?.(); return new Response(''); }
    if (path === 'lsp') {
      // two status lines, split mid-line as a network may, then the replies
      const lines = '{"method":"satex/status","params":{"text":"Analyzing"}}\n{"method":"satex/sta' + 'tus","params":{"text":"x"}}\n' +
        '{"method":"textDocument/publishDiagnostics","params":{"uri":"u"}}\n[{"id":1,"result":2}]\n';
      return new Response(new ReadableStream({ start(c) { for (const part of [lines.slice(0, 70), lines.slice(70)]) c.enqueue(new TextEncoder().encode(part)); c.close(); } }));
    }
    return new Response('{}');
  };
  const local = LocalEngine('http://127.0.0.1:1/', (s) => statuses.push(s.text), (url) => held.push(url), (m) => notes.push(m.params.uri));
  const ready = await local.init();
  assert.deepEqual(ready.local.files, [['main.tex', 5]]);
  assert.equal(new TextDecoder().decode((await local.read('/p/main.tex')).data), 'hello');
  assert.deepEqual(await local.lsp({ id: 1 }), [{ id: 1, result: 2 }], 'the replies come after the status lines');
  assert.deepEqual(statuses, ['Analyzing', 'x']);
  assert.deepEqual(notes, ['u'], "a run's findings come as they end, before the replies");
  assert.equal(held.length, 1, 'the session is held open by one connection');
  await local.lsp({ id: 1 });
  assert.equal(held.length, 1, 'and only one');
  // an edit is saved; a whole project (replace) is the folder as read: no request per file goes back. Only `removed` deletes
  asked.length = 0;
  await local.project('/p', { 'a.tex': text('x') }, true, ['old.tex']);
  assert.deepEqual(asked, [['DELETE', 'file', '/p/old.tex']]);
  asked.length = 0;
  await local.project('/p', { 'a.tex': text('x') });
  assert.deepEqual(asked, [['PUT', 'file', '/p/a.tex']]);
  // a newer text sent meanwhile cancels the run under way
  let stale = false, cancelled = false;
  cancel = () => { cancelled = true; };
  const slow = globalThis.fetch;
  globalThis.fetch = async (url, init) => { if (url.includes('/lsp?')) { stale = true; await new Promise((r) => setTimeout(r, 120)); } return slow(url, init); };
  await local.lsp({ id: 1 }, () => stale);
  assert.ok(cancelled, 'a stale run is cancelled');
  globalThis.fetch = async () => new Response('{"error":"the language server stopped"}\n');
  await assert.rejects(local.lsp({ id: 2 }), /stopped/);
  // a browser opens six connections to a host: messages sent at once hold one of them, in turn and after a failure too,
  // so a build's files never wait for an analysis
  let open = 0, most = 0;
  const order = [];
  globalThis.fetch = async (url, init) => {
    most = Math.max(most, ++open); order.push(JSON.parse(init.body).id);
    await new Promise((r) => setTimeout(r, 5));
    open--;
    return new Response(order.length === 2 ? '{"error":"the language server stopped"}\n' : '[]\n');
  };
  const all = await Promise.allSettled([1, 2, 3, 4, 5, 6, 7].map((id) => local.lsp({ id })));
  assert.deepEqual([most, order], [1, [1, 2, 3, 4, 5, 6, 7]]);
  assert.deepEqual(all.map((r) => r.status === 'fulfilled'), [true, false, true, true, true, true, true]);
}
console.log('worker.js: LocalEngine ok');

// A question asked ahead is dropped once a newer text came; what changes the server or the texts never is.
{
  const { readOnly } = SatexEngine;
  assert.ok(readOnly({ id: 1, method: 'textDocument/completion' }));
  assert.ok(readOnly({ id: 1, method: 'workspace/executeCommand', params: { command: 'satex/query' } }));
  for (const m of [{ method: 'textDocument/didOpen' }, { id: 1, method: 'initialize' }, { id: 1, method: 'textDocument/rename' }, { id: 1, method: 'satex/dialogApply' }, { id: 1, method: 'workspace/executeCommand', params: { command: 'satex/fix' } }])
    assert.ok(!readOnly(m), m.method);
  console.log('worker.js: readOnly ok');
}

// A browser run that was killed left its profile (500 MB) for good: the next start removes it, never a running one's.
{
  const root = mkdtempSync(join(tmpdir(), 'satex-profiles-')), live = spawn('sleep', ['9']), dead = spawnSync('true').pid;
  for (const d of [`run-${dead}-a/profile`, 'run-nopid', `run-${live.pid}-b`, 'other']) mkdirSync(join(root, d), { recursive: true });
  const own = basename(scratchDir(root));
  assert.deepEqual(readdirSync(root).sort(), ['other', own, `run-${live.pid}-b`].sort());
  live.kill();
  process.on('exit', () => rmSync(root, { recursive: true, force: true }));
  console.log('profile.mjs: ok');
}
