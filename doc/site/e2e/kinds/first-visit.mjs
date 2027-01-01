// A first visit: the landing page, the playground and the database as a new reader meets them. Every step has a
// time limit, and the whole visit has no page error, console error, failed request or long main-thread task.
import { slow } from '../lib.mjs';
import { ctx, quietFor, rest as atRest } from '../engine.mjs';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pickExample } from '../page.mjs';
import { cookie } from '../token.mjs';

const J = JSON.stringify;
// Lays out a fixed text in the page and says how long that took: the measure of a long task on any machine.
// Short enough to be no long task itself.
const LAYOUT = `(() => {
  const box = document.createElement('div');
  box.style.cssText = 'position:absolute;visibility:hidden;width:600px';
  const t0 = performance.now();
  box.innerHTML = '<p>The harbour <b>lights</b> flicker over cobalt water.</p>'.repeat(250);
  document.body.append(box);
  box.getBoundingClientRect();
  box.remove();
  return performance.now() - t0;
})()`;
// The longest task the page's main thread may run, in such layouts.
const LONG_TASK_LAYOUTS = 50;
const middle = (xs) => [...xs].sort((a, b) => a - b)[xs.length >> 1];
/** What is too long of a visit's `tasks` ([phase, its longest task, a layout's time after it], in ms). The layout is the
 * middle one of the whole visit: one alone is off by three times on a shared machine. */
export function tooLong(tasks) {
  const layout = middle(tasks.map(([, , took]) => took));
  return tasks.filter(([, most]) => most / layout > LONG_TASK_LAYOUTS)
    .map(([phase, most]) => `${phase}: as long as ${(most / layout).toFixed(1)} layouts, want at most ${LONG_TASK_LAYOUTS}`);
}
async function layoutMs(p) {
  const took = [];
  for (let i = 0; i < 5; i++) took.push(await p.eval(LAYOUT));
  return middle(took);
}
const OBSERVE = `self.__long = []; self.__shift = 0; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) if (!e.hadRecentInput) self.__shift += e.value; }).observe({ type: 'layout-shift', buffered: true }); } catch {} try { new PerformanceObserver((l) => { for (const e of l.getEntries()) self.__long.push(Math.round(e.duration)); }).observe({ type: 'longtask', buffered: true }); } catch {}`;

async function visitor(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: { ms: {}, long: [] } };
  const fail = (m) => res.fails.push(m);
  const [width, height] = [sc.width ?? 1280, sc.width < 500 ? 800 : 900];
  const bad = [], sids = () => p.sids(), urls = new Map();
  const mine = (sid) => sids().includes(sid);
  const cdp = ctx.cdp;
  cdp.on('Network.requestWillBeSent', (e, sid) => { if (mine(sid)) urls.set(e.requestId, e.request.url); });
  cdp.on('Network.responseReceived', (e, sid) => { if (mine(sid) && e.response.status >= 400) bad.push(`${e.response.status} ${e.response.url}`); });
  // a request the page gave up (a navigation, a blocked dev reload) is no failure of the site
  cdp.on('Network.loadingFailed', (e, sid) => { if (mine(sid) && !e.canceled && !e.blockedReason && e.errorText !== 'net::ERR_ABORTED') bad.push(`${e.errorText} ${urls.get(e.requestId) ?? ''}`); });
  cdp.on('Runtime.consoleAPICalled', (e, sid) => { if (mine(sid) && e.type === 'error') bad.push(`console.error ${e.args.map((x) => x.value ?? x.description ?? '').join(' ').slice(0, 300)}`); });
  await p.s('Page.addScriptToEvaluateOnNewDocument', { source: OBSERVE });
  await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
  await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme ?? 'light' }] });
  // An empty cache and no kept settings: the reader has never been here.
  await p.s('Page.navigate', { url: 'about:blank' });
  await p.s('Network.clearBrowserCache');
  await p.s('Storage.clearDataForOrigin', { origin: new URL(ctx.url).origin, storageTypes: 'all' });
  // (the dev server's own token is a cookie, cleared with the rest)
  await p.s('Network.setCookie', cookie(ctx.url));

  let phase = 'open';
  const tasks = async () => {
    const long = await p.eval('(self.__long ?? []).splice(0)').catch(() => []);
    if (!long.length) return;
    const layout = await layoutMs(p).catch(() => null);
    if (layout === null) return;
    (res.info.tasks ??= []).push([phase, Math.round(Math.max(...long)), Math.round(layout * 10) / 10]);
  };
  // One step: `act`, then `until` (a page expression) holds within `limit` ms, `limit` stretched by the machine's load.
  const step = async (name, limit, act, until, { from } = {}) => {
    await tasks();
    phase = name;
    const t0 = from ?? Date.now();
    await act?.();
    // asked again where the step loads another page, which drops the question
    let ok = !until;
    ok = await p.across(until, Math.max(limit * 3, 30000));
    const ms = Date.now() - t0;
    res.info.ms[name] = ms;
    if (process.env.DEBUG_FV) console.log(name, ms, await p.eval(`(self.satexHealth?.().file ?? '') + ' | ' + [...document.querySelectorAll('#lsp-diagnostics li[data-i] .loc')].map((e) => e.textContent).join(' ')`).catch(() => ''));
    if (!ok) { fail(`${name}: never held`); res.shot ??= await p.shot(`${sc.name}-${name.replace(/\W+/g, '-')}.png`); throw new Stop(); }
    if (ms > limit * slow()) fail(`${name}: ${ms} ms > ${Math.round(limit * slow())} ms`);
    await tasks();
  };
  const go = (url) => p.s('Page.navigate', { url: new URL(url, ctx.url).href });
  // (a click where the element stands still, as a reader's eye waits for it)
  const click = async (sel) => {
    const at = await p.eval(`new Promise((ok) => { let was = '', since = 0, t0 = performance.now(); const tick = () => { const e = document.querySelector(${J(sel)});
      if (e) { e.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' }); const r = e.getBoundingClientRect(), at = [r.x + r.width / 2, r.y + r.height / 2];
        if (String(at) !== was) { was = String(at); since = performance.now(); } else if (performance.now() - since > 250 && e.contains(document.elementFromPoint(...at))) return ok(at); }
      performance.now() - t0 > 10000 ? ok(null) : requestAnimationFrame(tick); }; tick(); })`);
    if (!at) throw new Error(`no ${sel} to click`);
    await p.mouse(...at);
  };
  // What every page must hold at rest: readable in its scheme, nothing scrolling sideways.
  const look = async (what) => {
    const [wide, light] = await p.eval(`(() => { let e = document.body, c; do { c = getComputedStyle(e).backgroundColor; e = e.parentElement; } while (e && /rgba\\(.*, 0\\)$|transparent/.test(c));
      const [r, g, b] = /[\\d.]+, [\\d.]+, [\\d.]+/.exec(c)?.[0].split(',').map(Number) ?? [255, 255, 255];
      return [document.documentElement.scrollWidth - innerWidth, (r + g + b) / 765]; })()`);
    if (wide > 0) fail(`${what}: ${wide} px wider than the window`);
    if ((sc.theme === 'dark') !== light < 0.5) fail(`${what}: the ${sc.theme ?? 'light'} scheme is not shown (background ${light.toFixed(2)})`);
  };
  const end = async () => {
    await tasks();
    for (const b of [...new Set(bad)].slice(0, 6)) fail(b);
    res.info.long = tooLong(res.info.tasks ?? []);
    for (const t of res.info.long.slice(0, 6)) fail(`long task, ${t}`);
  };
  return { res, fail, step, go, click, look, end };
}
class Stop extends Error {}

async function journey(p, sc, play) {
  const v = await visitor(p, sc);
  try { await play(v); } catch (e) { if (!(e instanceof Stop)) v.fail(`${e.message.slice(0, 300)}`); }
  await v.end();
  return v.res;
}

const SEEN = (sel) => `[...document.querySelectorAll(${J(sel)})].some((e) => e.checkVisibility() && e.getBoundingClientRect().height > 0)`;

// ---------------------------------------------------------------- the landing page

// Each limit is three times the median of five runs (2026-12-30, 32 threads at a load of 38: no idle
// machine was to be had), rounded up; a step stretches it by the load of the run.
const LANDING = { open: 1000, playground: 5000, database: 2500, docs: 1500, live: 10000 };

export const firstLanding = (p, sc) => journey(p, sc, async (v) => {
  const home = `location.pathname === '/' && ${SEEN('.actions a.button')}`;
  await v.step('open', LANDING.open, () => v.go('/'), `${home} && ${SEEN('.shot-live')}`);
  await v.look('landing');
  await atRest(p);
  const shift = await p.eval('self.__shift');
  v.res.info.shift = shift;
  if (shift > 0.1) v.fail(`the landing page moved while loading: ${shift.toFixed(3)}`);
  for (const [name, limit, sel, there] of [
    ['playground', LANDING.playground, '.actions a[href^="play"]', `document.querySelector('#play-status')?.dataset.done === 'ready' && document.querySelectorAll('#lsp-diagnostics li').length > 0`],
    ['database', LANDING.database, '.actions a[href^="db"]', `!!document.querySelector('.tl-plot svg')`],
    ['docs', LANDING.docs, '.actions a[href="guide.html"]', `location.pathname.endsWith('guide.html') && ${SEEN('main p')}`],
  ]) {
    await v.go('/');
    if (!await p.until(home, 30000)) { v.fail(`no landing page before ${name}`); return; }
    await v.step(name, limit, () => v.click(sel), there);
    await v.look(name);
  }
  await v.go('/');
  if (!await p.until(home, 30000)) { v.fail('no landing page for the live example'); return; }
  // the live window answers a click with the playground and that example, analyzed
  await v.step('live', LANDING.live, () => v.click('.shot-live'),
    `/\\/play\\//.test(location.pathname) && (document.querySelector('.cm-content')?.textContent ?? '').includes('Runs took') && document.querySelectorAll('#lsp-diagnostics li').length > 0`);
});

// ---------------------------------------------------------------- the playground

const PLAY = {
  text: 2500, findings: 2500, typeset: 2500, key: 250, example: 10000, typed: 3500, undone: 2500,
  completion: 1200, taken: 500, hover: 2000, fix: 2500, pdf: 3000, upload: 1000, reload: 3500,
  // (after an edit there is no stored run to show: the findings wait for the analysis)
  warmText: 5000, warmFindings: 15000,
};
const DOC = '\\documentclass{article}\n\\begin{document}\n\\section{Upload}\n\\satexuploaded\n\\end{document}\n';

const editor = `document.querySelector('.cm-content')`;
const shown = `(document.querySelector('.cm-editor')?.satexView?.state.doc.toString() ?? '')`;
const found = (re) => `[...document.querySelectorAll('#lsp-diagnostics li')].some((l) => ${re}.test(l.textContent))`;

export const firstPlay = (p, sc) => journey(p, sc, async (v) => {
  const tab = (name) => p.eval(`document.querySelector('.side-tabs [data-panel=play-${name}]')?.click()`);
  const rest = () => p.until(`(() => { const h = self.satexHealth?.(); return h && h.shown != null && !satexStill(); })()`, 120000);
  // on a phone one pane shows at a time: back to the editor
  const toEditor = () => p.eval(`(() => { const b = document.getElementById('phone-editor'); if (b?.checkVisibility()) b.click(); })()`);
  // the caret before `\end{document}`, on a line of its own, the editor focused
  const spot = async () => { await toEditor(); await p.eval(`(() => { const view = document.querySelector('.cm-editor').satexView, at = view.state.doc.toString().indexOf('\\\\end{document}');
    view.dispatch({ changes: { from: at, insert: '\\n' }, selection: { anchor: at }, scrollIntoView: true }); view.focus(); })()`); };
  const type = (text) => p.drv.type(text, () => 40);
  const visibleText = (text) => `(document.querySelector('.cm-content')?.textContent ?? '').includes(${J(text)})`;

  const open = (name, warm) => async () => {
    const t0 = Date.now();
    await v.step(`${name}text`, warm ? PLAY.warmText : PLAY.text, warm ? () => p.reload() : () => v.go('/play/'), `(${editor}?.textContent ?? '').length > 40`, { from: t0 });
    await v.step(`${name}findings`, warm ? PLAY.warmFindings : PLAY.findings, null, `document.querySelectorAll('#lsp-diagnostics li').length > 0`, { from: t0 });
    await v.step(`${name}typeset`, warm ? PLAY.warmFindings : PLAY.typeset, () => tab('typeset'), `${SEEN('#typeset-body p.ts')}`, { from: t0 });
    const odd = await p.eval(`[...document.querySelectorAll('#typeset-body p.ts')].map((e) => e.textContent).find((t) => t.includes('\\uFFFD'))`);
    if (odd) v.fail(`${name}typeset: a character it cannot name: ${odd.slice(0, 120)}`);
  };
  await open('', false)();
  await v.look('playground');
  if (!await rest()) { v.fail('the first run did not end'); return; }

  // picked once the first run has ended, as a reader does who looked at the findings
  await toEditor();
  await v.step('example', PLAY.example, () => pickExample(p.drv, 'hello.tex'), `satexHealth().file === 'hello.tex' && ${found('/already-defined/')}`);
  await rest();
  const foreign = await p.eval(`[...document.querySelectorAll('#lsp-diagnostics .loc-file')].map((e) => e.textContent).join(' ')`);
  if (foreign) v.fail(`example: the last project's findings are still listed: ${foreign.slice(0, 120)}`);
  await tab('findings');
  if (!await p.until(SEEN('#lsp-diagnostics li'), 5000)) v.fail('example: the findings are not visible');
  await rest();

  await spot();
  await v.step('key', PLAY.key, () => type('q'), visibleText('q'));
  await p.key('Backspace');
  await rest();
  await v.step('typed', PLAY.typed, () => type('\\satexnope'), found('/undefined-control-sequence/'));
  await v.step('undone', PLAY.undone, async () => { for (let i = 0; i < '\\satexnope'.length; i++) await p.key('Backspace'); }, `!${found('/satexnope/')}`);
  await rest();

  await v.step('completion', PLAY.completion, () => type('\\gree'), SEEN('.cm-tooltip-autocomplete li'));
  const greets = `${shown}.split('\\\\greet').length`, had = await p.eval(greets);
  // (a reader looks before taking: CodeMirror ignores Enter in a list just opened)
  await quietFor(p, 200, 'the list stays open for a reader', `!${SEEN('.cm-tooltip-autocomplete li')}`);
  await v.step('taken', PLAY.taken, () => p.key('Enter'), `${greets} > ${had} && !${SEEN('.cm-tooltip-autocomplete li')}`);
  await p.key('Ctrl+z');
  await p.key('Ctrl+z');
  await rest();

  await toEditor();
  // hover the call of \greet in the body
  const at = await p.eval(`(() => { const view = document.querySelector('.cm-editor').satexView, i = view.state.doc.toString().indexOf('\\\\greet{world}');
    view.dispatch({ selection: { anchor: 0 } }); const r = view.coordsAtPos(i + 3); return r && [r.left + 2, (r.top + r.bottom) / 2]; })()`);
  if (!at) v.fail('hover: \\greet{world} is not shown');
  else await v.step('hover', PLAY.hover, () => p.drv.mouse('mouseMoved', at), `/Definition history of \\\\greet/.test(document.body.innerText)`);
  await p.drv.mouse('mouseMoved', [2, 2]);

  await tab('findings');
  const FIX = `[...document.querySelectorAll('#lsp-diagnostics li')].filter((l) => /already-defined/.test(l.textContent)).flatMap((l) => [...l.querySelectorAll('.acts button')]).find((b) => /^Fix/.test(b.textContent.trim()) && !b.classList.contains('fix-all'))`;
  const before = await p.eval(shown);
  await v.step('fix', PLAY.fix, () => p.eval(`(() => { const b = ${FIX}; b.scrollIntoView({ block: 'center' }); b.click(); })()`), `${shown} !== ${J(before)} && !${found('/already-defined/')}`);
  await rest();

  await v.step('pdf', PLAY.pdf, async () => { await tab('pdf'); await p.eval(`document.querySelector('#pdf-compile').click()`); },
    `self.satexPdfWords?.().length > 0 && ${SEEN('#play-pdf .pdf-page img')}`);
  await v.look('pdf');

  // the file joins the project: its row opens it
  await v.step('upload', PLAY.upload, async () => {
    const { root } = await p.s('DOM.getDocument', { depth: 0 });
    const { nodeId } = await p.s('DOM.querySelector', { nodeId: root.nodeId, selector: '#play-files' });
    await p.s('DOM.setFileInputFiles', { nodeId, files: [writeUpload()] });
  }, `!!document.querySelector('#play-files-tree [data-name="upload.tex"]')`);
  await toEditor();
  if (!await p.eval(SEEN('#play-files-tree [data-name="upload.tex"]'))) await p.eval(`document.getElementById('play-treetoggle').click()`);
  await v.click('#play-files-tree [data-name="upload.tex"]');
  if (!await p.until(`satexHealth().file === 'upload.tex' && ${shown}.includes('satexuploaded')`, 10000)) v.fail('upload: the file does not open with its text');
  await rest();

  await spot();
  await type('keptline');
  await atRest(p);
  await v.step('reload', PLAY.reload, () => p.reload(), `${shown}.includes('keptline')`);
  await rest();
  await open('warm ', true)();
});

let upload;
const writeUpload = () => {
  upload ??= join(ctx.out, 'upload.tex');
  writeFileSync(upload, DOC);
  return resolve(upload);
};

// ---------------------------------------------------------------- the database

const DB = { open: 1500, search: 500, package: 500, history: 1500, back: 500, filter: 1500, link: 1500, none: 1500 };
const first = `document.querySelector('.tl-results th a')?.textContent`;
const box = `document.getElementById('tl-search')?.value`;
const command = `document.querySelector('.tl-which li .tl-sig')?.textContent`;
const title = `document.querySelector('#tl-view h2')?.textContent`;

async function database(p, v) {
  await v.step('open', DB.open, () => v.go('/db/'), `location.pathname.endsWith('/db/') && !!document.querySelector('.tl-plot svg')`);
  await v.look('database');
  const search = async (name, limit, query, until) => {
    await p.eval(`document.getElementById('tl-search').focus(), document.getElementById('tl-search').select()`);
    await v.step(name, limit, () => p.s('Input.insertText', { text: query }), until);
  };
  return { search };
}

export const firstDb = (p, sc) => journey(p, sc, async (v) => {
  const { search } = await database(p, v);
  await search('command', DB.search, '\\label', `${command}?.startsWith('\\\\label') && document.querySelector('.tl-which .tl-by')?.textContent === 'latex'`);
  await v.look('command search');
  await search('package name', DB.search, 'booktabs', `${first} === 'booktabs'`);
  await search('tikz', DB.search, 'tikz', `${first} === 'tikz' && /part of pgf/.test(document.querySelector('.tl-why')?.textContent)`);
  await v.step('package', DB.package, () => p.key('Enter'), `${title} === 'tikz' && /part of pgf/.test(document.querySelector('.tl-head')?.textContent) && !!document.querySelector('.tl-line-up li')`);
  await v.look('package page');
  await v.step('history', DB.history, () => v.click('#s-history > summary'), `document.getElementById('s-history').open && /20\\d\\d/.test(document.getElementById('s-history').innerText) && ${SEEN('#s-history li, #s-history tr, #s-history p')}`);
  await v.step('back', DB.back, () => p.eval('history.back()'), `${first} === 'tikz' && ${box} === 'tikz'`);

  await search('filtered', DB.search, 'table', `${box} === 'table' && !!${first} && ${first} !== 'tikz' && /packages/.test(document.querySelector('.tl-count')?.textContent)`);
  const count = `document.querySelector('.tl-count')?.textContent ?? ''`;
  const all = await p.eval(count);
  // (the box's list of names closes when it loses the focus)
  const unfold = () => p.eval(`document.activeElement.blur(); document.querySelector('.tl-fold[data-fold="Kind"][aria-expanded="false"]')?.click()`);
  const chip = '.tl-chip[data-filter="kind:class"]';
  await unfold();
  await v.step('filter on', DB.filter, () => v.click(chip), `/kind:class/.test(${box}) && (${count}) !== ${J(all)} && !!${first}`);
  await v.look('filtered results');
  const link = await p.eval('location.href');
  const narrowed = await p.eval(`[${first}, ${count}].join('|')`);
  // a chip goes round: asked for, left out, off
  await unfold();
  await v.step('filter out', DB.filter, () => v.click(chip), `/-kind:class/.test(${box})`);
  await unfold();
  await v.step('filter off', DB.filter, () => v.click(chip), `!/kind:class/.test(${box}) && (${count}) === ${J(all)}`);
  await v.go('about:blank');
  await v.step('shared link', DB.link, () => v.go(link), `[${first}, ${count}].join('|') === ${J(narrowed)} && /kind:class/.test(${box})`);
  await search('nothing', DB.none, 'qqzzxxnothing', `/Nothing found/.test(document.getElementById('tl-view').textContent)`);
});

// The first click on the PDF tab, on the start document. A word's glyphs are measured only where a tint ends inside
// it: measured word by word, a page was 152 and more measurements in one task of up to 2 s. A count, which no machine
// changes (0 here).
const PDF_MEASURED = 50;
const PDF_TASK_MS = 1000;

export const firstPdf = (p, sc) => journey(p, sc, async (v) => {
  await v.step('open', PLAY.example, () => v.go('/play/'), `document.querySelector('#play-status')?.dataset.done === 'ready'`);
  await p.eval(`(() => { const m = CanvasRenderingContext2D.prototype.measureText; self.__measured = 0; self.__frames = 0;
    // (pdf.js measures its own glyphs, fonts g_d0_f1 and on; the rest is the layers over the pages)
    CanvasRenderingContext2D.prototype.measureText = function (t) {
      if (!/g_d\\d+_f/.test(this.font)) self.__measured++; return m.call(this, t); };
    (function f() { self.__frames++; requestAnimationFrame(f); })(); })()`);
  await v.step('pdf', 10000, () => v.click('.side-tabs [data-panel=play-pdf]'), `${SEEN('#play-pdf .pdf-page img.pdf-drawn')} && self.satexPdfWords?.().length > 0`);
  await quietFor(p, 3000, 'more texts measured than a page view may', `self.__measured > ${PDF_MEASURED}`);
  const [measured, frames, long] = await p.eval('[self.__measured, self.__frames, (self.__long ?? []).splice(0)]');
  v.res.info.pdf = { measured, frames, longest: Math.max(0, ...long) };
  if (measured > PDF_MEASURED) v.fail(`pdf: ${measured} texts measured, want at most ${PDF_MEASURED}`);
  if (frames < 10) v.fail(`pdf: ${frames} frames, the page stands still`);
  const task = Math.max(0, ...long);
  if (task > PDF_TASK_MS * slow()) v.fail(`pdf: a task of ${task} ms`);
  // after a reload the findings are unknown until the first run answers: never "0"
  await p.s('Page.addScriptToEvaluateOnNewDocument', { source: `self.__counts = []; new MutationObserver(() => { const t = document.getElementById('lsp-count')?.textContent; if (t) self.__counts.push(t); }).observe(document, { subtree: true, childList: true, characterData: true });` });
  await v.step('reload', PLAY.reload * 4, () => p.reload(), `(self.__counts ?? []).some((t) => +t > 0)`);
  if (await p.eval(`self.__counts.includes('0')`)) v.fail('reload: the findings read 0 before the first run');
  // (the longest task has its own bound above)
  await p.eval(`(self.__long ?? []).length = 0`);
  v.res.info.tasks = [];
});

// The command of a TikZ picture: the database lists what each package defines.
export const firstDbDraw = (p, sc) => journey(p, sc, async (v) => {
  const { search } = await database(p, v);
  await search('draw', DB.search, '\\draw',
    `[...document.querySelectorAll('.tl-which li')].slice(0, 5).some((r) => /^\\\\draw(?![a-zA-Z])/.test(r.querySelector('.tl-sig').textContent) && /^(pgf|tikz)$/.test(r.querySelector('.tl-by a').textContent))`);
});
