import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { driver, PROBE } from './page.mjs';
import { cookie } from './token.mjs';
import { scratchDir, slow } from '../profile.mjs';

export const HOLD_BUILDS = `(() => {
  const post = Worker.prototype.postMessage, held = [];
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message?.request || message?.req && message.tex) held.push(Object.assign(() => post.call(this, message, ...rest), { of: JSON.stringify(message) }));
    else post.call(this, message, ...rest);
  };
  // whether the build held first is of a text with this part
  self.__heldOf = (part) => !!held[0]?.of.includes(JSON.stringify(part).slice(1, -1));
  self.__releaseBuilds = (keep, count = Infinity) => {
    if (!keep) Worker.prototype.postMessage = post;
    for (const send of held.splice(0, count)) send();
    return held.length;
  };
})()`;
// Keeps the run's answer from the page until `__releaseRun()`: a run goes on however fast the machine is, and the worker
// still answers the questions mailed during it. Installed before the edit that starts the run.
export const HOLD_RUN = `(() => {
  const post = Worker.prototype.postMessage, held = [], runs = new Set();
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message?.message?.method === 'satex/analyze') {
      runs.add(message.req);
      if (!this.__e2eHeard) {
        const heard = this.__e2eHeard = this.onmessage;
        this.onmessage = (e) => { if (e.data.type === 'lsp' && runs.delete(e.data.req)) held.push(() => heard.call(this, e)); else heard.call(this, e); };
      }
    }
    post.call(this, message, ...rest);
  };
  self.__releaseRun = () => {
    Worker.prototype.postMessage = post;
    runs.clear();
    for (const send of held.splice(0)) send();
  };
})()`;
export const HOLD_ANALYZER = `(() => {
  const post = Worker.prototype.postMessage, held = [];
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message?.type === 'lsp' || message?.type === 'mail') held.push(() => post.call(this, message, ...rest));
    else post.call(this, message, ...rest);
  };
  self.__releaseAnalyzer = () => {
    Worker.prototype.postMessage = post;
    for (const send of held.splice(0)) send();
  };
})()`;

export { slow };

export const VIEW = { width: 1400, height: 900 };
/** The suite's one poll: asks until the answer holds or `ms` passed, and gives the last answer. The time between asks
 * is not a step's own (`rests`). */
export const poll = async (ask, ms = 10000, every = 200) => {
  for (const end = Date.now() + ms * slow();;) {
    const v = await ask();
    if (v || Date.now() >= end) return v;
    const t = performance.now();
    await new Promise((r) => setTimeout(r, every));
    rested += performance.now() - t;
  }
};
export const rests = () => rested;
let rested = 0;
export const insertRow = (p, bar, label) => p.eval(`(() => {
  document.querySelector('${bar} .ins-open').click();
  for (const g of document.querySelectorAll('.pa-root > button[aria-haspopup]')) {
    g.click();
    const b = [...document.querySelectorAll('.pa-sub button')].find((x) => x.querySelector('span')?.textContent === ${JSON.stringify(label)});
    if (b) { b.click(); return true; }
  }
  document.querySelectorAll('.pa-menu').forEach((m) => m.remove());
  return false;
})()`);

const browserPath = () => {
  if (process.env.CHROME) return process.env.CHROME;
  for (const n of ['chromium', 'chromium-browser', 'google-chrome', 'google-chrome-stable']) {
    try { return execFileSync('which', [n], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim(); } catch {}
  }
  // Downloads of other tools may be years old, with faults of a browser nobody uses any more (Chromium 128 waits for its
  // own font service for ever): the newest.
  const downloads = [['rod/browser', 'chrome'], ['ms-playwright', 'chrome-linux64/chrome']].flatMap(([folder, chrome]) => {
    const dir = join(homedir(), '.cache', folder);
    return existsSync(dir) ? readdirSync(dir).map((d) => join(dir, d, chrome)).filter((at) => existsSync(at)) : [];
  });
  const version = (at) => execFileSync(at, ['--version'], { encoding: 'utf8' }).match(/\d+/g).map(Number);
  const newest = downloads.map((at) => [version(at), at]).sort(([a], [b]) => a.map((n, k) => b[k] - n).find(Boolean) ?? 0)[0];
  if (newest) return newest[1];
  throw new Error('no Chromium found: set CHROME');
};

async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl), pending = new Map(), handlers = new Map(), events = [];
  let id = 0;
  await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = bad; });
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) { pending.get(m.id)?.(m); pending.delete(m.id); return; }
    for (const h of handlers.get(m.method) ?? []) h(m.params, m.sessionId);
    for (const f of events) f(m);
  };
  // `raw` answers the whole message, `send` its result or throws; `events` hears every event message
  const raw = (method, params = {}, sessionId) => new Promise((ok) => { pending.set(++id, ok); ws.send(JSON.stringify({ id, method, params, sessionId })); });
  return {
    raw, events,
    send: (method, params = {}, sessionId) => raw(method, params, sessionId).then((m) => { if (m.error) throw new Error(m.error.message); return m.result; }),
    on: (method, h) => handlers.set(method, [...(handlers.get(method) ?? []), h]),
    close: () => ws.close(),
  };
}

// Runs before the page's scripts.
const PRELUDE = `(() => {
  // dev reloads from other helpers' edits would restart a scenario: /__dev/events never fires here
  const ES = self.EventSource; self.EventSource = function (u, ...r) { return /__dev\\/events/.test(String(u)) ? { close() {}, set onmessage(_) {}, addEventListener() {} } : new ES(u, ...r); };
  const fill = CanvasRenderingContext2D.prototype.fillText, wide = CanvasRenderingContext2D.prototype.measureText;
  CanvasRenderingContext2D.prototype.fillText = function (t, x, y, ...r) {
    // where the glyph lands on the canvas under the context's transform (a stretched delimiter, a scaled word), its height's scale
    const c = this.canvas, m = this.getTransform(); (c.__texts ??= []).push({ t: String(t), font: this.font, n: wide.call(this, String(t)).width * m.a, x: m.a * x + m.c * y + m.e, y: m.b * x + m.d * y + m.f, sy: m.d }); return fill.call(this, t, x, y, ...r);
  };
  const E = self.__e2e = { on: false, frames: [], keys: 0, keyLog: [] };
  // the language server's inputs, for a crash repro: each text sent (didOpen, didChange) and each request, timed
  E.lsp = [];
  const post = Worker.prototype.postMessage;
  Worker.prototype.postMessage = function (m, ...r) {
    try {
      const msg = m?.message;
      if (msg?.method) {
        const d = msg.params?.textDocument, text = d?.text ?? msg.params?.contentChanges?.[0]?.text;
        E.lsp.push({ t: performance.now(), method: msg.method, uri: d?.uri, v: d?.version, ...(text != null ? { text } : {}) });
        if (E.lsp.length > 400) E.lsp.splice(0, 100);
      }
    } catch {}
    return post.call(this, m, ...r);
  };
  // each key's latency to the next frame after it: what the person waits to see the key
  E.keyFrame = [];
  addEventListener('keydown', (e) => { if (E.on) { E.keys++; const t = performance.now(); E.keyLog.push([t, e.key]); requestAnimationFrame(() => requestAnimationFrame(() => E.keyFrame.push(performance.now() - t))); } }, true);
  // what each caret and echo draw (playground.js \`pdf-echo\`) asked of the browser: counts, which no load changes.
  // \`forced\` layout reads after a write (each lays the page out again), \`reads\` all of them, \`texts\` measured,
  // \`images\` drawn from (one whose pixels the browser dropped is decoded again there and then)
  E.draws = [];
  let asked = [], dirty = false;
  const wrote = new MutationObserver(() => { dirty = true; }), note = (kind) => { if (E.on) asked.push([performance.now(), kind]); };
  const read = () => { if (wrote.takeRecords().length || dirty) note('forced'); dirty = false; note('reads'); };
  const wrap = (proto, name, on) => { const f = proto[name]; proto[name] = function (...a) { on(); return f.apply(this, a); }; };
  const getter = (proto, name) => { const d = Object.getOwnPropertyDescriptor(proto, name); Object.defineProperty(proto, name, { ...d, get() { read(); return d.get.call(this); } }); };
  addEventListener('DOMContentLoaded', () => wrote.observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['class', 'style', 'hidden', 'src'] }));
  // (a frame shown laid the page out)
  const clean = () => { requestAnimationFrame(clean); const c = new MessageChannel(); c.port1.onmessage = () => { dirty = false; }; c.port2.postMessage(0); };
  requestAnimationFrame(clean);
  wrap(Element.prototype, 'getBoundingClientRect', read);
  for (const k of ['scrollTop', 'clientWidth', 'clientHeight']) getter(Element.prototype, k);
  for (const k of ['offsetWidth', 'offsetHeight', 'offsetTop']) getter(HTMLElement.prototype, k);
  wrap(CanvasRenderingContext2D.prototype, 'measureText', () => note('texts'));
  const image = CanvasRenderingContext2D.prototype.drawImage;
  CanvasRenderingContext2D.prototype.drawImage = function (from, ...a) { if (from instanceof HTMLImageElement) note('images'); return image.call(this, from, ...a); };
  const measure = performance.measure;
  performance.measure = function (name, ...a) {
    if (name === 'pdf-echo' && E.on) {
      const ms = performance.now() - a[0].start, own = asked.filter(([t]) => t >= a[0].start), count = (k) => own.filter(([, q]) => q === k).length;
      asked = [];
      E.draws.push({ t: a[0].start, ms, key: E.keys, forced: count('forced'), reads: count('reads'), texts: count('texts'), images: count('images') });
    }
    return measure.call(this, name, ...a);
  };
  const rect = (r) => r && [Math.round(r.left * 10) / 10, Math.round(r.top * 10) / 10, Math.round(r.width * 10) / 10, Math.round(r.height * 10) / 10];
  // the glyphs the echo's canvases show, on screen and in their page, kept per draw that changed them (\`E.math\`, a math scenario's)
  E.mathNow = () => {
    const now = [...document.querySelectorAll('#play-pdf canvas.pdf-echo')].flatMap((c) => { const r = c.getBoundingClientRect(), k = r.width / Math.max(1, c.width);
      const ir = c.closest('.pdf-page').querySelector('img').getBoundingClientRect(), page = +c.closest('.pdf-page').dataset.page;
      return (c.__texts ?? []).map((q) => ({ t: q.t, font: q.font, px: parseFloat(/([\\d.]+)px/.exec(q.font)?.[1] ?? '0') * k * (q.sy ?? 1), x: r.left + q.x * k, y: r.top + q.y * k, page, px0: r.left + q.x * k - ir.left, py0: r.top + q.y * k - ir.top, k, rt: r.top, rb: r.bottom })); });
    if (now.length && JSON.stringify(now) !== JSON.stringify(E.math.at(-1))) E.math.push(now);
  };
  const tick = () => {
    if (E.on && !E.quiet) {
      if (E.math) E.mathNow();
      const caret = document.querySelector('#play-pdf .pdf-caret, #play-typeset .pdf-caret'), sc = document.querySelector('#play-pdf .pdf-pages');
      const echoes = [...document.querySelectorAll('.pdf-echo:not(.pdf-push, .pdf-erased)')].map((e) => {
        const cs = getComputedStyle(e), r = e.getBoundingClientRect();
        // the clicked word measured in each echo font now, while the page's embedded faces are loaded: its width on screen
        // a page's embedded face (pdf.js's g_…) counts only while loaded: a closed PDF's face falls back to another font
        const up = (f) => { const g = /px\\s+'?"?(g_[\\w]+)/.exec(f)?.[1]; return !g || [...document.fonts].some((x) => x.status === 'loaded' && x.family.replace(/^["']|["']$/g, '') === g); };
        const fit = (fonts, scale) => fonts.map((f) => { (E.ctx ??= document.createElement('canvas').getContext('2d')).font = f; return E.word && up(f) ? E.ctx.measureText(E.word).width * scale : 0; });
        if (e.tagName === 'CANVAS') { const fonts = [...new Set((e.__texts ?? []).map((q) => q.font))], scale = r.width / Math.max(1, e.width); return { kind: 'canvas', undecided: e.dataset.undecided != null, r: rect(r), scale, text: (e.__texts ?? []).map((q) => q.t).join(' '), at: (e.__texts ?? []).map((q) => [q.t, Math.round((r.left + q.x * scale) * 10) / 10]), wide: (e.__texts ?? []).map((q) => [q.t, q.font, q.n * scale]), fonts, fits: fit(fonts, scale) }; }
        const inner = e.querySelector('span') ?? e, ics = getComputedStyle(inner), fonts = [(ics.fontStyle === 'normal' ? '' : ics.fontStyle + ' ') + ics.fontWeight + ' ' + ics.fontSize + ' ' + ics.fontFamily];
        return { kind: 'span', r: rect(r), text: [...e.querySelectorAll('i')].map((i) => i.textContent).join(' ') || e.textContent, fonts, fits: fit(fonts, 1) };
      });
      const imgs = [...document.querySelectorAll('#play-pdf .pdf-page img')].map((i) => [+i.closest('.pdf-page').dataset.page, (i.currentSrc || '').slice(-24), i.naturalWidth, i.__build?.text?.length ?? -1]);
      const pc = self.satexPdfCaret?.();
      // the build's words around the caret's row the echo does not cover: what the row shows besides the echo
      let rowWords = '';
      const pg = caret?.closest('.pdf-page'), img = pg?.querySelector('img'), b = img?.__build;
      if (b?.wordList && img.naturalWidth) {
        const ir = img.getBoundingClientRect(), k = ir.width / (img.naturalWidth * 72 / b.dpi), cr = caret.getBoundingClientRect(), mid = cr.top + cr.height / 2;
        const covers = [...pg.querySelectorAll('.pdf-echo:not(.pdf-push)')].map((e) => e.getBoundingClientRect());
        rowWords = b.wordList.filter((w) => w[0] === +pg.dataset.page && Math.abs(ir.top + (w[2] + w[4]) / 2 * k - mid) < cr.height * 1.6).filter((w) => {
          const x0 = ir.left + w[1] * k, x1 = ir.left + w[3] * k, y = ir.top + (w[2] + w[4]) / 2 * k;
          return !covers.some((c) => x0 >= c.left - 1 && x1 <= c.right + 1 && y >= c.top && y <= c.bottom);
        }).map((w) => w[5]).join(' ');
      }
      E.frames.push({ t: performance.now(), keys: E.keys, caret: caret && rect(caret.getBoundingClientRect()), caretPage: caret?.closest('.pdf-page')?.dataset.page ?? null,
        at: pc?.at ?? null, echoes, rowWords, scroll: sc ? Math.round(sc.scrollTop) : null, imgs, running: !!document.querySelector('#play-pdf.pdf-running'), toast: document.getElementById('play-toast')?.textContent?.slice(0, 120) ?? '' });
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  // the invariant, every frame of every scenario: no overlay (tint, chip, layer, caret, echo) seen over a page whose
  // image is not drawn (missing, not decoded, the blank placeholder of a page not drawn yet)
  E.bare = []; E.bareFrames = 0;
  const bare = () => {
    let hit = false;
    for (const pg of document.querySelectorAll('#play-pdf .pdf-page')) {
      const img = pg.querySelector(':scope > img');
      if (img && img.complete && img.naturalWidth > 0 && !/^data:image\\/svg/.test(img.currentSrc || img.src)) continue;
      for (const el of pg.querySelectorAll(':scope > :not(img), :scope > :not(img) *')) {
        const r = el.getBoundingClientRect();
        if (r.width * r.height < 1 || !el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
        hit = true;
        if (E.bare.length < 20) E.bare.push({ t: Math.round(performance.now()), page: pg.dataset.page, el: (el.tagName + '.' + el.className).slice(0, 60), img: img ? (img.currentSrc || img.src).slice(0, 30) + ' ' + img.naturalWidth : 'none' });
        break;
      }
    }
    if (hit) E.bareFrames++;
    requestAnimationFrame(bare);
  };
  requestAnimationFrame(bare);
})();`;

// Checked at draw time: a build landing later closes the font face.
const MIXED = `(() => { const fill = CanvasRenderingContext2D.prototype.fillText, c = document.createElement('canvas').getContext('2d');
  const has = (fam, ch) => { const at = (fb) => { c.font = '20px ' + fam + ', ' + fb; return c.measureText(ch).width; }; return at('monospace') === at('serif'); };
  CanvasRenderingContext2D.prototype.fillText = function (t, ...r) { const g = /(g_\\w+)/.exec(this.font)?.[1]; if (self.__e2eMixed && g && [...String(t)].some((ch) => /\\S/.test(ch) && !has(g, ch))) (this.canvas.__mixed ??= []).push(String(t)); return fill.call(this, t, ...r); };
})();`;

/** The one way a browser starts, headless with a profile of its own: its protocol connection (`cdp`). */
export async function launch({ flags = [], size = [VIEW.width, VIEW.height], log = false } = {}) {
  const profile = join(scratchDir(), 'profile');
  const chrome = spawn(browserPath(), ['--headless=new', '--no-sandbox', '--remote-debugging-port=0', '--disable-gpu', ...flags,
    `--user-data-dir=${profile}`, `--window-size=${size}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  // The browser must not outlive the script, also when it is interrupted.
  process.once('exit', () => chrome.kill());
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(sig, () => process.exit(130));
  const exited = new Promise((done) => chrome.once('exit', done));
  const wsUrl = await new Promise((ok, bad) => {
    let said = '';
    chrome.stderr.on('data', (d) => { if (log) process.stderr.write(d); said += d; const m = /DevTools listening on (ws:\/\/\S+)/.exec(said); if (m) ok(m[1]); });
    chrome.on('exit', () => bad(new Error(`the browser stopped:\n${said}`)));
  });
  const cdp = await connect(wsUrl);
  return { cdp, exited, close: () => { try { cdp.close(); } catch {} chrome.kill(); }, pid: chrome.pid };
}

export async function browser(outDir) {
  mkdirSync(outDir, { recursive: true });
  return launch({ flags: ['--hide-scrollbars'] });
}

export const siteBody = (dir) => {
  const local = join(dir, '../../editors/vscode/node_modules/.bin/esbuild'), esbuild = process.env.ESBUILD || (existsSync(local) ? local : 'esbuild');
  return (u) => {
    const m = new URL(u).pathname.match(/\/([\w-]+?)\.(js|css)$/);
    if (!m) return null;
    const stem = m[1].replace(/-[0-9a-f]{12}$/, ''), ts = join(dir, `${stem}.ts`), own = join(dir, `${stem}.${m[2]}`);
    if (m[2] === 'js' && existsSync(ts)) {
      return execFileSync(esbuild, ['--loader=ts', '--format=iife', '--log-level=error'], { input: readFileSync(ts) });
    }
    return existsSync(own) ? readFileSync(own) : null;
  };
};
async function siteFrom(cdp, s, sessionId, dir) {
  const local = siteBody(dir);
  cdp.on('Fetch.requestPaused', async ({ requestId, request, responseStatusCode, responseHeaders }, sid) => {
    if (sid !== sessionId) return;
    if (responseStatusCode) {
      const { body, base64Encoded } = await s('Fetch.getResponseBody', { requestId }), html = Buffer.from(body, base64Encoded ? 'base64' : 'utf8').toString();
      const own = html.replace(/(<script id="satex-play" type="application\/json">)([^]*?)(?=<\/script>)/, (_, tag, json) =>
        tag + JSON.stringify({ ...JSON.parse(json), worker: local('http://x/worker.js').toString() }).replaceAll('</', '<\\/'))
        .replace('<script id="satex-play"', (tag) => [...readFileSync(join(dir, 'play.html'), 'utf8').matchAll(/<script src="\{\{root\}\}\{\{(\w+)js\}\}" defer>/g)].filter(([, n]) => n !== 'play' && !new RegExp(`/${n}[-.]`).test(html)).map(([, n]) => `<script src="../${n}.js" defer></script>`).join('') + tag);
      return s('Fetch.fulfillRequest', { requestId, responseCode: responseStatusCode, responseHeaders: responseHeaders.filter((h) => !/^content-(length|encoding)$/i.test(h.name)), body: Buffer.from(own).toString('base64') }).catch(() => {});
    }
    const body = local(request.url);
    if (!body) return s('Fetch.continueRequest', { requestId }).catch(() => {});
    const type = request.url.includes('.css') ? 'text/css' : 'application/javascript';
    s('Fetch.fulfillRequest', { requestId, responseCode: 200, responseHeaders: [{ name: 'Content-Type', value: type }, { name: 'Cache-Control', value: 'no-cache' }], body: Buffer.from(body).toString('base64') }).catch(() => {});
  });
  await s('Page.addScriptToEvaluateOnNewDocument', { source: `{ const W = Worker, own = ${JSON.stringify(local('http://x/tex-worker.js').toString())};
    self.Worker = class extends W { constructor(url, o) { super(/\\/tex-worker[^/]*\\.js$/.test(url) ? URL.createObjectURL(new Blob([own], { type: 'text/javascript' })) : url, o); } }; }` });
  await s('Fetch.enable', { patterns: [{ urlPattern: '*.js*' }, { urlPattern: '*.css*' }, { urlPattern: '*/play/', resourceType: 'Document', requestStage: 'Response' }] });
  await s('Network.setBypassServiceWorker', { bypass: true });
}

/** Every uncaught error of every page opened, for the runner: one fails the scenario it happens in. */
export const thrown = [];

export async function page(cdp, url, outDir) {
  const { browserContextId } = await cdp.send('Target.createBrowserContext');
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank', browserContextId });
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  // A crashed tab answers nothing, so every command to it must fail at once.
  let gone;
  const crashed = new Promise((_, bad) => { gone = () => bad(Object.assign(new Error('the tab crashed (out of memory? journalctl -k | grep -i oom)'), { dead: true })); });
  cdp.on('Inspector.targetCrashed', (_p, sid) => { if (sid === sessionId) gone(); });
  cdp.on('Target.targetCrashed', (p) => { if (p.targetId === targetId) gone(); });
  crashed.catch(() => {});
  // what the tab was asked and has not answered, for a hang
  const asked = new Map();
  let turn = 0;
  const s = (method, params) => {
    const k = turn++, sent = cdp.send(method, params, sessionId);
    asked.set(k, `${method} ${JSON.stringify(params ?? {}).slice(0, 160)}`);
    const answered = () => asked.delete(k);
    sent.then(answered, answered);
    return Promise.race([sent, crashed]);
  };
  await s('Inspector.enable');
  await cdp.send('Target.setDiscoverTargets', { discover: true });
  let loaded = () => {};
  cdp.on('Page.loadEventFired', (_p, sid) => { if (sid === sessionId) loaded(); });
  const errors = [];
  // an uncaught error or rejection ends every wait at once: the scenario fails by it, not by a timeout later
  let broke;
  const failed = new Promise((_, bad) => { broke = (e) => bad(new Error(`page error: ${e.split('\n').slice(0, 3).join(' ')}`)); });
  failed.catch(() => {});
  const uncaught = ({ exceptionDetails: d }) => {
    const e = d?.exception?.description ?? `${d?.exception?.value ?? d?.text}\n    at ${d?.url}:${d?.lineNumber + 1}`;
    errors.push(e);
    thrown.push(e);
    broke(e);
    return e;
  };
  cdp.on('Runtime.exceptionThrown', (p, sid) => { if (sid === sessionId) uncaught(p); });
  const consoleLog = [];
  cdp.on('Runtime.consoleAPICalled', (p, sid) => { if (sid === sessionId && /warn|error/.test(p.type)) consoleLog.push(p.args.map((x) => x.value ?? x.description ?? '').join(' ').slice(0, 2000)); });
  const workerLog = [], kids = new Set(), t0 = Date.now(), blocked = ['*/__dev/events*'];
  cdp.on('Target.attachedToTarget', (p, sid) => {
    if (sid !== sessionId) return;
    const k = p.sessionId;
    kids.add(k);
    cdp.send('Network.enable', {}, k).then(() => cdp.send('Network.setBlockedURLs', { urls: blocked }, k)).catch(() => {});
    cdp.send('Runtime.enable', {}, k).catch(() => {});
    cdp.send('Runtime.runIfWaitingForDebugger', {}, k).catch(() => {});
  });
  cdp.on('Runtime.consoleAPICalled', (p, sid) => { if (kids.has(sid)) workerLog.push(`${Date.now() - t0} ${p.type} ${p.args.map((x) => x.value ?? x.description ?? '').join(' ').slice(0, 400)}`); });
  cdp.on('Runtime.exceptionThrown', (p, sid) => { if (kids.has(sid)) workerLog.push(`${Date.now() - t0} exception ${uncaught(p)}`.slice(0, 2000)); });
  await s('Page.enable');
  await s('Runtime.enable');
  // Where a page that answers nothing is stuck. V8 takes a pause in the middle of a script only if asked to debug before.
  let paused = () => {};
  cdp.on('Debugger.paused', (p, sid) => { if (sid === sessionId) paused(p.callFrames); });
  if (process.env.E2E_STACKS) await s('Debugger.enable');
  const stuck = {
    unanswered: () => [...asked.values()].slice(0, 12),
    /** Whether the tab answers a second session: then only the first one is lost. */
    again: async () => {
      const two = (await cdp.send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
      return (await cdp.send('Runtime.evaluate', { expression: '1 + 1', returnByValue: true }, two)).result.value;
    },
    /** The state of each thread of the browser, and what its system call waits for. */
    threads: async () => {
      const { processInfo } = await cdp.send('SystemInfo.getProcessInfo');
      const ps = (pid) => execFileSync('ps', ['-L', '-o', 'lwp,stat,time,wchan:28,comm', '-p', String(pid)]).toString().split('\n').slice(0, 45);
      return Object.fromEntries(processInfo.map((of) => [`${of.type} ${of.id} ${of.cpuTime}`, ps(of.id)]));
    },
    stack: async () => {
      if (!process.env.E2E_STACKS) return 'not asked for: E2E_STACKS=1';
      const frames = new Promise((ok) => { paused = ok; });
      await cdp.send('Debugger.pause', {}, sessionId);
      const at = (f) => `${f.functionName || '(no name)'} ${f.url.split('/').at(-1)}:${f.location.lineNumber + 1}:${f.location.columnNumber + 1}`;
      return (await frames).slice(0, 25).map(at);
    },
  };
  await s('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  // A tab the page opens covers it here, where a person sees both: covered, it draws no frame and answers no click.
  await s('Emulation.setFocusEmulationEnabled', { enabled: true });
  await s('Emulation.setDeviceMetricsOverride', { ...VIEW, deviceScaleFactor: 1, mobile: false });
  await s('Network.enable');
  await s('Network.setBlockedURLs', { urls: blocked });
  await s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
  await s('Page.addScriptToEvaluateOnNewDocument', { source: `self.satexSlow = ${slow()};${PRELUDE}${MIXED}${PROBE}` });
  if (process.env.E2E_SITE_SRC) await siteFrom(cdp, s, sessionId, process.env.E2E_SITE_SRC);
  await s('Network.setCookie', cookie(url));
  await s('Page.navigate', { url });
  const api = {
    s, errors, consoleLog, workerLog, t0, crashed, stuck,
    sids: () => [sessionId, ...kids],
    heaps: async () => (await Promise.all([sessionId, ...kids].map((k) => cdp.send('HeapProfiler.collectGarbage', {}, k)
      .then(() => cdp.send('Runtime.getHeapUsage', {}, k)).catch(() => null)))).filter(Boolean)
      .map((h) => ({ js: h.usedSize, buffers: h.backingStorageSize })),
    drv: driver(s, { scale: slow, rests: true }),
    block: async (urls) => {
      blocked.push(...urls);
      await api.reblock();
    },
    unblock: async (urls) => {
      blocked.splice(0, blocked.length, ...blocked.filter((u) => !urls.includes(u)));
      await api.reblock();
    },
    reblock: async () => {
      await s('Network.setBlockedURLs', { urls: blocked });
      for (const k of kids) await cdp.send('Network.setBlockedURLs', { urls: blocked }, k).catch(() => {});
    },
    eval: async (expression) => {
      const r = await s('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(`${expression.slice(0, 120)}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      return r.result.value;
    },
    // Wait for the new document: asked sooner, the question may hang with the old script.
    reload: async () => {
      const limit = 60000 * slow();
      const again = new Promise((ok, bad) => {
        loaded = () => ok(null);
        setTimeout(() => bad(new Error(`the page did not load again within ${Math.round(limit / 1000)} s`)), limit).unref();
      });
      await s('Page.reload', {});
      await Promise.race([again, crashed]);
    },
    until: (expression, ms = 60000) => api.eval(`(self.satexSlow = ${slow()}, satexWait(() => (${expression}), ${ms})).then((v) => v || null)`),
    /** `until` across navigations: one that takes the question's document away is waited for, then asked anew. */
    across: async (expression, ms = 60000) => {
      for (const end = Date.now() + ms * slow();;) {
        const next = new Promise((ok) => { loaded = () => ok(null); setTimeout(ok, Math.max(0, end - Date.now())).unref(); });
        try { return await api.until(expression, Math.max(0, end - Date.now()) / slow()); }
        catch (e) { if (!/context|navigat/i.test(e.message) || Date.now() >= end) throw e; await Promise.race([next, crashed]); }
      }
    },
    mouse: async (x, y, clicks = 1) => {
      await s('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      for (const type of ['mousePressed', 'mouseReleased']) await s('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: clicks });
    },
    click: async (selector) => {
      const at = await api.eval(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) return null; e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      if (!at) throw new Error(`no ${selector}`);
      await api.mouse(...at);
    },
    key: async (k) => {
      const ctrl = /^Ctrl\+/.test(k) ? 2 : 0; k = k.replace(/^Ctrl\+/, '');
      let named = { Backspace: [8, 'Backspace'], Enter: [13, 'Enter'], Escape: [27, 'Escape'], ArrowLeft: [37, 'ArrowLeft'], ArrowRight: [39, 'ArrowRight'], ArrowUp: [38, 'ArrowUp'], ArrowDown: [40, 'ArrowDown'], Tab: [9, 'Tab'], Delete: [46, 'Delete'], Home: [36, 'Home'], End: [35, 'End'], F6: [117, 'F6'] }[k];
      // sent as a letter the browser refuses it, with a message that names no key
      if (!named && [...k].length > 1) throw new Error(`no key code for ${k}: add it here`);
      if (ctrl) named ??= [k.toUpperCase().charCodeAt(0), `Key${k.toUpperCase()}`];
      if (named) {
        await s('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: k, code: named[1], windowsVirtualKeyCode: named[0], modifiers: ctrl });
        await s('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code: named[1], windowsVirtualKeyCode: named[0], modifiers: ctrl });
      } else {
        await s('Input.dispatchKeyEvent', { type: 'keyDown', text: k, key: k, unmodifiedText: k });
        await s('Input.dispatchKeyEvent', { type: 'keyUp', key: k });
      }
    },
    shot: async (file, clip, scale = 1) => {
      const r = await s('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale } } : {}) });
      writeFileSync(join(outDir, file), Buffer.from(r.data, 'base64'));
      return join(outDir, file);
    },
    close: () => cdp.send('Target.closeTarget', { targetId }).then(() => cdp.send('Target.disposeBrowserContext', { browserContextId })).catch(() => {}),
  };
  await api.until(`document.readyState === 'complete'`, 30000);
  for (const [o, names] of [[api, ['until', 'across']], [api.drv, ['until', 'still', 'quietFor', 'event']]]) {
    for (const k of names) { const f = o[k]; if (f) o[k] = (...a) => Promise.race([failed, f(...a)]); }
  }
  return api;
}
