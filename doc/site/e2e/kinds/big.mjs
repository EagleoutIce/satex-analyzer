import { slow } from '../lib.mjs';
import { pace, rest } from '../engine.mjs';

export function book(pages) {
  const words = 'the page line word text block field rule mark note part form list item unit step case line code name type'.split(' ');
  let seed = 7;
  const next = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  const para = () => { const n = 70 + Math.floor(next() * 40), w = []; for (let i = 0; i < n; i++) w.push(words[Math.floor(next() * words.length)]); const s = w.join(' '); return `${s[0].toUpperCase()}${s.slice(1)}.`; };
  const sections = Math.ceil(pages / 2), out = ['\\documentclass{article}', '\\begin{document}', '\\tableofcontents'];
  for (let s = 1; s <= sections; s++) {
    out.push(`\\section{Part ${s}}\\label{sec:p${s}}`);
    for (let k = 0; k < 12; k++) out.push(`${k === 0 && s > 1 ? `After Section~\\ref{sec:p${s - 1}}. ` : ''}${para()}`, '');
  }
  out.push('\\end{document}', '');
  return out.join('\n');
}

const WATCH = `(() => { if (self.__big) return; const B = self.__big = { gaps: [], long: [] };
  new PerformanceObserver((l) => { for (const e of l.getEntries()) B.long.push([e.startTime, e.duration]); }).observe({ type: 'longtask', buffered: true });
  let last = performance.now(); const tick = (t) => { if (t - last > 34) B.gaps.push([last, t - last]); last = t; requestAnimationFrame(tick); }; requestAnimationFrame(tick); })()`;

export async function big(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const d = p.drv, now = () => p.eval('performance.now()');
  const frame = async (t0) => Math.round(Math.max(0, ...(await p.eval('self.__big.gaps')).filter(([t]) => t >= t0).map(([, ms]) => ms)));
  const bound = (what, ms, { perf = sc.frame, hard = sc.stall } = {}) => {
    res.info[what] = ms;
    if (ms > hard) res.fails.push(`${what}: ${ms} ms > ${hard} ms`); else if (ms > perf) res.perf.push(`${what}: ${ms} ms > ${perf} ms`);
  };
  await p.until('self.satexHealth && satexHealth().text?.length > 10', 60000);
  await d.until('quiet', 240000, 500);
  await p.eval(WATCH);
  const text = book(sc.pages);
  res.info.chars = text.length;
  let t0 = await now();
  await d.act({ text });
  await p.until('satexHealth().busy || satexHealth().due || satexHealth().running > 0', 10000);
  await d.act({ caret: { src: '\\tableofcontents', k: 0 } });
  const keys = [];
  for (const ch of 'A typed line. ') { const k0 = Date.now(); await p.key(ch); await p.eval('new Promise((ok) => requestAnimationFrame(() => ok(1)))'); keys.push(Date.now() - k0); await pace(80); }
  bound('key while analyzing', Math.max(...keys), { perf: sc.key });
  if (!(await d.text()).includes('A typed line. ')) res.fails.push('the keys typed while the analysis ran are not in the editor');
  bound('frame while analyzing', await frame(t0));
  const server = await p.eval(`fetch('/__satex/compile').then((r) => r.json()).then((j) => !!j.compile).catch(() => false)`);
  res.info.server = server;
  if (server) {
    await d.act({ press: { sel: '.side-tabs [data-panel=play-pdf]' } });
    await d.act({ mark: 'builds' });
    t0 = await now();
    await d.act({ press: { sel: '#pdf-compile' } });
    await d.until('buildStarted', 30000);
    if (!(await d.until(['built', 'newBuild'], sc.build ?? 300000))) res.fails.push('the build did not land');
    await rest(p);
    bound('frame while the build lands', await frame(t0));
    const count = () => p.eval(`(() => { const pages = [...document.querySelectorAll('.pdf-page')]; return { pages: pages.length,
      layered: pages.filter((e) => e.querySelector('.pdf-ov')).length, drawn: pages.filter((e) => e.querySelector('img.pdf-drawn')).length, nodes: document.querySelectorAll('.pdf-pages *').length }; })()`);
    let n = await count();
    Object.assign(res.info, n);
    if (n.pages < sc.pages / 2) res.fails.push(`the build has ${n.pages} pages, the document about ${sc.pages}`);
    if (n.layered > sc.near || n.drawn > sc.near) res.fails.push(`${n.layered} pages hold layers and ${n.drawn} an image, at most ${sc.near} are near the view`);
    t0 = await now();
    for (let i = 0; i < 40; i++) { await p.eval(`document.querySelector('.pdf-pages').scrollTop += 700`); await pace(50); }
    bound('frame while scrolling', await frame(t0));
    const seen = await p.until(`(() => { const v = document.querySelector('.pdf-pages').getBoundingClientRect(), mid = (v.top + v.bottom) / 2;
      const pg = [...document.querySelectorAll('.pdf-page')].find((e) => { const r = e.getBoundingClientRect(); return r.top <= mid && r.bottom >= mid; });
      return pg?.querySelector('img.pdf-drawn') ? +pg.dataset.page : 0; })()`, 15000);
    if (!seen) res.fails.push('the page in view after the scroll was not drawn within 15 s');
    res.info.seen = seen;
    n = await count();
    if (n.layered > sc.near) res.fails.push(`after the scroll ${n.layered} pages hold layers, at most ${sc.near} are near the view`);
    const mid = `(() => { const v = document.querySelector('.pdf-pages').getBoundingClientRect(), y = (v.top + v.bottom) / 2;
      const e = [...document.querySelectorAll('.pdf-page')].find((q) => q.getBoundingClientRect().bottom >= y), r = e.getBoundingClientRect();
      return +e.dataset.page + Math.max(0, (y - r.top) / r.height); })()`;
    await p.eval(`(() => { const v = document.querySelector('.pdf-pages'); v.scrollTop = v.scrollHeight * 0.9; })()`);
    await rest(p);
    const before = await p.eval(mid);
    for (const [how, act] of [['in', `document.querySelector('#pdf-zoom-in').click()`], ['out', `document.querySelector('#pdf-zoom-out').click()`],
      ['wheel', `(() => { const v = document.querySelector('.pdf-pages'), r = v.getBoundingClientRect(); for (let i = 0; i < 5; i++) v.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, ctrlKey: true, bubbles: true, cancelable: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 })); })()`]]) {
      await p.eval(act);
      await rest(p);
      const at = await p.eval(mid);
      if (Math.abs(at - before) > 0.05) res.fails.push(`zoom (${how}) moved the view from page ${before.toFixed(2)} to ${at.toFixed(2)}`);
    }
    res.info.zoomAt = before;
    // a build dropped (its request ended, as a reload or a closed tab ends it) stops on the server: the next build,
    // of a small document, does not wait for it. The dropped one would run for minutes (a long loop).
    const drop = await p.eval(`(async () => {
      const ask = (main, text, signal) => fetch('/__satex/compile', { method: 'POST', signal, body: JSON.stringify({ main, files: { [main]: text }, sets: ['engine=pdftex'], pages: false }) });
      const stop = new AbortController(), id = Math.random();
      let answered = false;
      ask('long.tex', '\\\\documentclass{article}\\\\begin{document}\\\\count255=0 \\\\loop\\\\ifnum\\\\count255<2000000000 \\\\advance\\\\count255 1 \\\\repeat x' + id + '\\\\end{document}', stop.signal).then(() => { answered = true; }, () => {});
      // dropped while still under way
      if (await satexPoll(() => answered, 1500)) return { ms: 0, pdf: false, error: 'the long build ended before it was dropped' };
      stop.abort();
      const t = performance.now();
      const a = await (await ask('small.tex', '\\\\documentclass{article}\\\\begin{document}small ' + id + '\\\\end{document}')).json();
      return { ms: Math.round(performance.now() - t), pdf: !!a.pdf, error: a.error ?? null };
    })()`);
    res.info.drop = drop;
    if (!drop.pdf) res.fails.push(`the build after a dropped one gave no PDF (${drop.error})`);
    if (drop.ms > sc.drop) res.fails.push(`the build after a dropped one took ${drop.ms} ms > ${sc.drop} ms: the dropped build was not stopped`);
  }
  const quiet = await d.until('quiet', sc.limit ?? 900000, 1000);
  if (!quiet) res.fails.push(`the analysis did not end within ${(sc.limit ?? 900000) / 1000} s`);
  res.info.ms = Date.now() - p.t0;
  res.info.long = await p.eval('({ n: self.__big.long.length, max: Math.round(Math.max(0, ...self.__big.long.map((x) => x[1]))) })');
  if (p.errors.length) res.fails.push(`page errors: ${p.errors.slice(0, 3).join(' | ')}`);
  return res;
}

export async function asked(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} }, d = p.drv;
  await p.until('self.satexHealth && satexHealth().text?.length > 10', 60000);
  await d.until('quiet', 240000, 500);
  await d.act({ text: book(sc.pages) });
  await p.until('satexHealth().busy || satexHealth().due || satexHealth().running > 0', 10000);
  if (!await d.until('quiet', 600000, 1000)) { res.fails.push('the first run did not end'); return res; }
  await d.act({ insert: { at: '\\begin{document}', k: 0, text: '\\newcommand\\zz{}\n' } });
  // the run is under way once the engine names a step (`analyzing` is the page's own word at its start): a set time
  // into it may be past its end
  if (!await p.until(`satexHealth().running > 0 && !['', 'analyzing'].includes(satexHealth().step)`, 60000)) { res.fails.push('no run after the edit'); return res; }
  const step = await p.eval("satexHealth().step");
  const a = await p.eval(`self.satexAskNow ? satexAskNow(['\\\\contentsname']) : null`);
  res.info.ask = { ...a, step };
  if (!a) res.fails.push('the page has no satexAskNow');
  else if (!a.running) res.fails.push(`the question was answered after ${a.ms} ms with no run under way: the run was over or the answer waited for it (more pages make the run longer)`);
  else if (a.ms > sc.answer) res.fails.push(`the question asked during the run took ${a.ms} ms > ${sc.answer} ms`);
  else if (!a.rows) res.fails.push('the answer during the run holds no row of the last finished run');
  await d.until('quiet', 600000, 1000);
  if (p.errors.length) res.fails.push(`page errors: ${p.errors.slice(0, 3).join(' | ')}`);
  return res;
}

const OFFERS = `(() => { if (self.__offers) return; const O = self.__offers = { keys: [], frames: [] };
  addEventListener('keydown', (e) => { if (e.key.length === 1) O.keys.push([performance.now(), e.key]); }, true);
  let last = '';
  const tick = () => { const li = [...document.querySelectorAll('.cm-tooltip-autocomplete li')], s = JSON.stringify([li.length, li[0]?.querySelector('.cm-completionLabel')?.textContent ?? '']);
    const typed = /\\\\[A-Za-z]*$/.exec(document.querySelector('.cm-activeLine')?.textContent ?? '')?.[0] ?? '', k = s + typed + O.keys.length;
    // a frame per list and per key: a list that stays as it is through a key is that key's offer too, once the key is in the text
    if (k !== last) { last = k; O.frames.push([performance.now(), li.length, JSON.parse(s)[1], typed]); } requestAnimationFrame(tick); };
  requestAnimationFrame(tick); })()`;

export async function offers(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} }, d = p.drv;
  await p.until('self.satexHealth && satexHealth().text?.length > 10', 60000);
  await p.eval(OFFERS);
  const state = async (label, during) => {
    await d.act({ caret: { src: sc.at, k: 0 } });
    await p.key('Enter'); await p.key('ArrowUp');
    if (during && !(await p.eval('satexHealth().running > 0'))) res.info[`${label} run`] = 'none under way at the first key';
    const t0 = await p.eval('performance.now()');
    for (const ch of sc.type) { await p.key(ch); await pace(90 + Math.random() * 40); }
    await rest(p);
    const { keys, frames } = await p.eval(`({ keys: __offers.keys.filter((k) => k[0] >= ${t0}), frames: __offers.frames.filter((f) => f[0] >= ${t0}) })`);
    const waits = keys.map(([t], i) => {
      // the first offer that fits the text as typed up to this key, or further: a key typed before it came waits for it too
      const hit = frames.find(([ft, n, top, typed]) => ft >= t && n > 0 && typed.length > i && sc.type.startsWith(typed) && (typed.length < 3 ? top.toLowerCase().includes(typed.slice(1).toLowerCase()) : top === sc.first));
      return hit ? Math.round(hit[0] - t) : Infinity;
    });
    const sorted = [...waits].sort((a, b) => a - b), p90 = sorted[Math.floor(sorted.length * 0.9)] ?? Infinity, most = Math.max(...waits);
    res.info[label] = { waits: waits.map((w) => w === Infinity ? 'none' : w), p90, most };
    if (most > sc.most * slow()) res.fails.push(`${label}: an offer for "${sc.type}" took ${most === Infinity ? 'longer than the wait' : most + ' ms'} > ${sc.most} ms (per key: ${waits.map((w) => w === Infinity ? 'none' : w).join(' ')})`);
    else if (p90 > sc.norm) res.perf.push(`${label}: offers for "${sc.type}" at the 90th percentile after ${p90} ms > ${sc.norm} ms`);
    await p.key('Escape');
  };
  await p.eval(`(async () => { document.querySelector('#play-examples [data-example="${sc.example}"]').click(); await satexPoll(() => document.querySelector('#play-replace[open]') || satexHealth().example === ${JSON.stringify(sc.example)}, 2000); document.querySelector('#play-replace[open] button[value=replace]')?.click(); })()`);
  await p.until(`satexHealth().example === ${JSON.stringify(sc.example)} && satexHealth().text?.includes(${JSON.stringify(sc.at)})`, 30000);
  await state('opening', true);
  if (!await d.until('quiet', 240000, 500)) { res.fails.push('the first run did not end'); return res; }
  await d.act({ insert: { at: '\\begin{document}', k: 0, text: '\\newcommand\\zz{}\n' } });
  await p.until('satexHealth().running > 0', 10000);
  await state('running', true);
  await d.until('quiet', 240000, 500);
  await rest(p);
  await state('rest', false);
  if (!(await d.text()).includes(sc.type)) res.fails.push('the keys typed are not in the editor');
  if (p.errors.length) res.fails.push(`page errors: ${p.errors.slice(0, 3).join(' | ')}`);
  return res;
}
