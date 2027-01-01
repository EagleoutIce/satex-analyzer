import assert from 'node:assert/strict';
import { gzipSync } from 'node:zlib';
import { posix } from 'node:path';
import { runInThisContext } from 'node:vm';
import { load, test } from './harness.mjs';
import { siteBody } from '../e2e/lib.mjs';

function memfs() {
  const files = new Map(), dirs = new Set(['/']);
  const FS = {
    streams: [], filesystems: { MEMFS: {} }, cwd: '/',
    mkdir: (d) => dirs.add(d), mkdirTree: (d) => { for (let p = d; p !== '/' && p !== '.'; p = posix.dirname(p)) dirs.add(p); },
    writeFile: (p, d) => files.set(p, typeof d === 'string' ? Buffer.from(d) : Buffer.from(d)),
    readFile: (p, o) => o?.encoding === 'utf8' ? files.get(p).toString() : new Uint8Array(files.get(p)),
    unlink: (p) => files.delete(p), analyzePath: (p) => ({ exists: files.has(p) || dirs.has(p), object: dirs.has(p) ? { mount: { mountpoint: FS.mounted } } : null }),
    readdir: (d) => ['.', '..', ...new Set([...files.keys(), ...dirs].filter((p) => p !== d && p.startsWith(`${d}/`)).map((p) => p.slice(d.length + 1).split('/')[0]))],
    stat: (p) => ({ mode: dirs.has(p) }), isDir: (m) => m, chdir: (d) => { FS.cwd = d; },
    mount: (_t, _o, at) => { FS.mounted = at; }, unmount: (at) => { for (const p of [...files.keys()]) if (p.startsWith(`${at}/`)) files.delete(p); FS.mounted = null; },
  };
  return FS;
}
async function rig() {
  const FS = memfs(), PATH = { join: posix.join, dirname: posix.dirname, basename: posix.basename, normalize: posix.normalize };
  const at = (n) => posix.join(FS.cwd, n), text = (n) => FS.readFile(at(n), { encoding: 'utf8' });
  const inputs = (t) => [...t.matchAll(/\\input\{([^}]*)\}/g)].map((m) => m[1]);
  let dumps = 0;
  const m = { FS, PATH, HEAPU8: new Uint8Array(2 ** 26), kpse_remote_register() {}, kpse_remote_clear() {}, callMain(args) {
    const file = args.at(-1), opt = (n) => args[args.indexOf(n) + 1];
    if (args.includes('-ini')) {
      const pre = text(file).split('\\begin{document}')[0], out = args.find((a) => a.startsWith('-output-directory=')).split('=')[1], job = file.replace(/\.tex$/, '');
      dumps++;
      FS.writeFile(`${out}/${job}.fmt`, pre + inputs(pre).map(text).join(''));
      FS.writeFile(`${out}/${job}.log`, 'dumped\n');
      if (args.includes('-recorder')) FS.writeFile(`${out}/${job}.fls`, `PWD ${FS.cwd}\nINPUT ${file}\nINPUT /texlive/a.sty\n${inputs(pre).map((n) => `INPUT ./${n}\n`).join('')}`);
      return 0;
    }
    if (args[0] !== 'pdflatex') return 0;
    const body = text(file).split('\\begin{document}')[1], job = file.replace(/\.tex$/, '');
    FS.writeFile(at(`${job}.aux`), 'aux');
    FS.writeFile(at(`${job}.log`), 'log');
    if (!args.includes('-draftmode')) FS.writeFile(at(`${job}.pdf`), FS.readFile(opt('--fmt'), { encoding: 'utf8' }) + body + inputs(body).map(text).join(''));
    return 0;
  } };
  const answers = [], self = { postMessage: (d) => { if (d.outputs || d.type === 'error') answers.push(d); }, XMLHttpRequest: class {}, busytex: async (M) => { Object.assign(M, m); M.ENV = {}; for (const f of M.preRun) f(); return M; } };
  const src = siteBody(new URL('..', import.meta.url).pathname)('http://x/tex-worker.js').toString();
  const wasm = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
  runInThisContext(`(function (self, importScripts, fetch, caches) {${src}\n})`)(self, () => {}, async (u) => new Response(u === 'wasm' ? wasm : new Uint8Array()), undefined);
  return async (files, main = 'main.tex') => {
    dumps = 0; answers.length = 0;
    await self.onmessage({ data: { req: 1, tex: { wasm: 'wasm', core: 'core', engine: 'e', files: [], wasmSize: 8, coreSize: 0, timeoutMs: 1 }, files, main, from: [] } });
    assert.equal(answers[0].type, undefined, answers[0].message);
    return { pdf: Buffer.from(answers[0].outputs.find((o) => o.name === 'main.pdf').bytes).toString(), dumps, runs: answers[0].commands.filter((c) => c.command.startsWith('pdflatex')).length, ahead: answers[0].ahead };
  };
}

test('a body edit keeps the format, an edit of what the preamble read does not', async () => {
  const build = await rig();
  const files = { 'main.tex': 'P\\input{macros.tex}\\begin{document}B\\input{chapter.tex}', 'macros.tex': 'M1', 'chapter.tex': 'C1' };
  const fresh = async (f) => (await (await rig())(f)).pdf;
  assert.equal((await build(files)).dumps, 1);
  for (const [change, dumps, why] of [[{ 'chapter.tex': 'C2' }, 0, 'a chapter'], [{ 'main.tex': files['main.tex'].replace('B', 'B2') }, 0, 'the main file\'s body'],
    [{ 'macros.tex': 'M2' }, 1, 'a file the preamble reads'], [{ 'main.tex': files['main.tex'].replace('P', 'Q') }, 1, 'the preamble'], [{ 'local.cfg': 'x' }, 1, 'a file the preamble may look for'], [{}, 0, 'nothing']]) {
    Object.assign(files, change);
    const got = await build(files);
    assert.equal(got.dumps, dumps, why);
    assert.equal(got.pdf, await fresh(files), `${why}: the PDF is a fresh build's`);
    assert.equal(got.runs, 1, `${why}: one pass, the references rest`);
  }
});

test('the shipped build answers for exactly its texts', async () => {
  load('./tex.js');
  const outputs = { 'a.log': 'log', 'a.pdf': '%PDF', 'a.synctex.gz': 'sync' }, blob = gzipSync(Object.values(outputs).join(''));
  const files = { 'a.tex': 'text', 'b.tex': 'more' }, tex = { shipped: { main: 'a.tex', files, at: 'u', job: 'a', command: 'satex compile a.tex', outputs: Object.entries(outputs).map(([n, t]) => [n, t.length]) } };
  const was = [globalThis.fetch, globalThis.location];
  globalThis.fetch = async () => new Response(blob);
  globalThis.location ??= { host: 'x' };
  try {
    const got = await self.satexTex.shipped(tex, { ...files }, 'a.tex');
    assert.equal(got.answer.pdf, 'a.pdf');
    assert.ok(got.answer.shipped);
    assert.equal(Buffer.from(got.gz).toString(), 'sync');
    for (const [f, main] of [[{ ...files, 'b.tex': 'more ' }, 'a.tex'], [{ 'a.tex': 'text' }, 'a.tex'], [{ ...files, 'c.bib': '' }, 'a.tex'], [files, 'b.tex']]) assert.equal(await self.satexTex.shipped(tex, f, main), null);
    assert.equal(await self.satexTex.shipped({}, files, 'a.tex'), null, 'a site without one');
    globalThis.fetch = async () => new Response('', { status: 404 });
    assert.equal(await self.satexTex.shipped(tex, files, 'a.tex'), null);
    globalThis.fetch = async () => new Response(blob.subarray(0, 0));
    assert.equal(await self.satexTex.shipped(tex, files, 'a.tex'), null, 'a cut download');
  } finally { [globalThis.fetch] = was; }
});

const page = siteBody(new URL('..', import.meta.url).pathname)('http://x/playground.js').toString();
const part = (head) => {
  const at = page.indexOf(head), indent = /^ */.exec(page.slice(page.lastIndexOf('\n', at) + 1))[0];
  assert.ok(at > 0, `missing: ${head}`);
  const line = page.slice(at, page.indexOf('\n', at));
  return /[;}]$/.test(line) ? line : `${page.slice(at, page.indexOf(`\n${indent}}`, at))}\n}`;
};

test('the stored view is shown for exactly the start document as shipped', () => {
  const texts = { 'a.tex': 'one', 'b.tex': 'two' }, findings = { 'b.tex': [{ code: 'x' }] };
  const shows = (state, flags = [], ex = 'a.tex', typed = '') => {
    const shown = [], s = { root: 'a.tex', kernel: 0, files: ['a.tex', 'b.tex'], file: 'a.tex', texts: { ...texts }, ...state };
    new Function('editor', 'state', 'manifest', 'configFlags', 'shippedList', 'path', 'showProvisional', 'typesetShow', 'uri', 'ex', `${part('function shippedView(ex)')}\nshippedView(ex);`)(
      { text: () => s.texts[s.file] + typed }, s, { sample: 'a.tex', texts, findings, rows: [] }, () => flags, () => ['a.tex', 'b.tex'], (n) => `/w/${n}`, (p) => shown.push(p.uri), () => shown.push('rows'), () => 'u', ex);
    return shown;
  };
  assert.deepEqual(shows({}), ['file:///w/b.tex', 'rows']);
  for (const [state, ...more] of [[{ texts: { ...texts, 'b.tex': 'two ' } }], [{ root: 'b.tex' }], [{ kernel: 1 }], [{ files: ['a.tex'] }], [{}, ['--set', 'engine=luatex']], [{}, [], 'c.tex']])
    assert.deepEqual(shows(state, ...more), [], JSON.stringify([state, ...more]));
  assert.deepEqual(shows({}, [], 'a.tex', ' more'), [], 'typed before the view was drawn');
});

test('an edit waits for its build only as long as the last one overran', () => {
  const rest = (ms, live = true) => new Function('pdfRound', 'pdfLiveMs', 'pdfAuto', `${part('function pdfRest(live)')}\nreturn pdfRest(${live});`)({ ms }, () => 1000, { delay: 1000 });
  assert.deepEqual([rest(400), rest(1000), rest(1200), rest(9000), rest(400, false)], [0, 0, 200, 1000, 1000]);
});

test('a hover answered after the text got shorter shows nothing', async () => {
  const doc = (text) => ({ length: text.length, lineAt: (at) => { if (at > text.length) throw new RangeError(`Invalid position ${at}`); return { number: 1, from: 0, text }; } });
  let answer;
  const hoverCard = new Function('lsp', `const running = 0, keptHovers = new Map(), hoverActions = [], explainedLast = new Map(), manifest = {}, state = {}, self = { satexMade: { of: () => null } };
    const push = () => {}, uri = () => 'u', wordAt = () => [0, 4, 'word', false], position = (d, o) => ({ line: d.lineAt(o).number - 1, character: o }), findingsAt = () => [], typedTools = () => [], card = (v) => v;
    ${part('async function hoverCard(v, pos)')}\nreturn hoverCard;`)(() => new Promise((ok) => { answer = ok; }));
  const shown = async (after) => {
    const view = { state: { doc: doc('some words here') } }, card = hoverCard(view, 9);
    if (after) view.state.doc = after;
    answer({ contents: 'about it' });
    return (await card)?.html;
  };
  assert.match(await shown(null), /about it/);
  assert.equal(await shown(doc('some')), undefined);
});

test('a finding at the caret shows once the keys rest', () => {
  assert.match(part('const typingRest ='), /play\.check_delay/);
  let now = 0;
  const waits = [], text = '\\usepack', p = { uri: 'u', diagnostics: [{ range: { start: 0, end: 8 } }] };
  const hold = new Function('performance', 'setTimeout', 'text', `let namingP = null, namingSince = 0, typedAt = 0; const typingRest = () => 400, pdfCaret = null, uri = () => 'u', outdated = () => false, publish = () => {},
    editor = { text: () => text, cursor: () => [8, 8] }, offsetIn = (_, o) => o, nameAt = () => true, pdfNaming = () => false, pdfListing = () => false;\n${part('function namingHold(p)')}\nreturn namingHold;`)(
    { now: () => now }, (_, ms) => waits.push(ms), text);
  now = 300;
  assert.ok(hold(p));
  assert.deepEqual(waits, [100], 'for the rest of the pause only');
  now = 400;
  assert.ok(!hold(p));
});
