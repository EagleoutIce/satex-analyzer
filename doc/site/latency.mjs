import { launch } from './e2e/lib.mjs';
import { chromium, slow } from './profile.mjs';

const base = process.argv[2] ?? 'http://localhost:8000/';
const TRIES = Number(process.env.TRIES ?? 5);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));


const chrome = chromium();
if (!chrome) { console.log('skip: no Chromium (set CHROME)'); process.exit(0); }
const b = await launch({ size: [1440, 1000] });
try {
  let target;
  for (let i = 0; i < 100 && !target; i++) { await sleep(100); target = (await b.cdp.send('Target.getTargets')).targetInfos.find((t) => t.type === 'page'); }
  const { sessionId } = await b.cdp.send('Target.attachToTarget', { targetId: target.targetId, flatten: true });
  const send = (method, params = {}) => b.cdp.raw(method, params, sessionId);
  const js = async (expr) => {
    const r = await send('Runtime.evaluate', { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
    if (r.result?.exceptionDetails) throw new Error(`${expr.slice(0, 80)}: ${r.result.exceptionDetails.exception?.description}`);
    return r.result?.result?.value;
  };
  const until = async (expr, ms) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) if (await js(expr).catch(() => false)) return true; return false; };

  await send('Page.enable');
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `
    window.__posted = {};
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (m, t) { window.__worker = this; if (m?.type) window.__posted[m.type] = (window.__posted[m.type] ?? 0) + 1; return post.call(this, m, t); };
    window.__n = 0;
    /** ms until the worker answers the request. */
    window.__ask = (method, params) => new Promise((res) => {
      const mid = 900000 + ++window.__n, t = performance.now();
      const h = (e) => { if (e.data.type === 'lsp' && e.data.out.some((m) => m.id === mid)) { window.__worker.removeEventListener('message', h); res(performance.now() - t); } };
      window.__worker.addEventListener('message', h);
      window.__worker.postMessage({ type: 'lsp', message: { jsonrpc: '2.0', id: mid, method, params } });
    });
    /** ms from opening the example until the first diagnostics of its file arrive. */
    window.__open = (name) => new Promise((res) => {
      const uri = 'file:///work/' + name, t = performance.now();
      const h = (e) => { if (e.data.type === 'lsp' && e.data.out.some((m) => m.method === 'textDocument/publishDiagnostics' && m.params.uri === uri)) { window.__worker.removeEventListener('message', h); res(performance.now() - t); } };
      window.__worker.addEventListener('message', h);
      document.querySelector('[data-example="' + name + '"]').click();
    });` });
  await send('Page.navigate', { url: base + 'play/index.html' });
  if (!await until(`return document.getElementById('play-status').dataset.done === 'ready'`, 120000 * slow())) { console.log('the playground did not get ready'); process.exit(1); }

  console.log('playground ready');
  const median = (xs) => xs.length ? [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)] : NaN;
  const names = ['hello.tex', 'thesis.tex'];
  const rows = {};
  const deadline = Date.now() + 270000;
  for (const [i, name] of names.entries()) {
    const other = names[1 - i];
    const uri = `file:///work/${name}`, doc = { uri };
    const times = { 'first diagnostics': [], hover: [], completion: [], 'explain panel': [], 'typeset pane': [], codeAction: [] };
    for (let t = 0; t < TRIES && Date.now() < deadline; t++) {
      await js(`await window.__open(${JSON.stringify(other)}); return 0`);
      times['first diagnostics'].push(await js(`return await window.__open(${JSON.stringify(name)})`));
      const at = { line: 0, character: 3 };
      const ask = (method, params) => js(`return await window.__ask(${JSON.stringify(method)}, ${JSON.stringify(params)})`);
      times.hover.push(await ask('textDocument/hover', { textDocument: doc, position: at }));
      times.completion.push(await ask('textDocument/completion', { textDocument: doc, position: { line: 0, character: 5 } }));
      times['explain panel'].push(await ask('workspace/executeCommand', { command: 'satex/query', arguments: [{ file: `/work/${name}`, queries: [{ type: 'explain', names: ['\\documentclass'] }] }] }));
      times['typeset pane'].push(await ask('satex/typeset', { textDocument: doc }));
      times.codeAction.push(await ask('textDocument/codeAction', { textDocument: doc, range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } }, context: { diagnostics: [] } }));
    }
    console.log(name, JSON.stringify(times));
    rows[name] = Object.fromEntries(Object.entries(times).map(([k, v]) => [k, v.length ? `${Math.round(median(v))} ms (n=${v.length})` : 'no sample']));
  }
  console.table(rows);
  console.log('messages posted to the worker:', JSON.stringify(await js(`return window.__posted`)));
} finally {
  b.close();
}
process.exit(0);
