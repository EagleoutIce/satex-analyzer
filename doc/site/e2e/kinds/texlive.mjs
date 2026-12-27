// The Database page (texlive.ts). Scenario fields: `size` ([w, h]), `theme`, `widths` (the plots measured at each). A
// site built without the package lists has no page: the scenario only says so.
import { sleep } from '../lib.mjs';
import { ctx } from '../engine.mjs';

const J = JSON.stringify;

/** What the plots shown look like: text over text or cut off, a year at another x, uneven rows, one series drawn twice. */
const PLOTS = `(() => {
  const bad = [], plots = [...document.querySelectorAll('.tl-plot')].filter((e) => e.checkVisibility()), at = new Map(), rows = new Map(), series = new Map();
  for (const e of plots) {
    const name = e.dataset.plot, graph = name !== 'releases', box = e.getBoundingClientRect(), svg = e.querySelector('svg');
    if (!svg) { bad.push(name + ': not drawn'); continue; }
    const sb = svg.getBoundingClientRect();
    if (Math.abs(sb.width - svg.viewBox.baseVal.width) > 1) bad.push(name + ': scaled');
    const texts = [...svg.querySelectorAll('text')].map((t) => [t.textContent, t.getBoundingClientRect(), parseFloat(getComputedStyle(t).fontSize)]);
    for (const [t, r, px] of texts) {
      if (px < 11) bad.push(name + ': ' + t + ' is ' + px + ' px');
      if (r.left < box.left - 1 || r.right > box.right + 1 || r.top < box.top - 1 || r.bottom > box.bottom + 1) bad.push(name + ': ' + t + ' cut off');
    }
    texts.forEach(([a, r], i) => texts.slice(i + 1).forEach(([b, q]) => { if (r.left < q.right - 1 && q.left < r.right - 1 && r.top < q.bottom - 3 && q.top < r.bottom - 3) bad.push(name + ': ' + a + ' over ' + b); }));
    for (const t of svg.querySelectorAll('.tl-year')) { const x = Math.round(t.getAttribute('x')) + '/' + Math.round(sb.width), k = t.dataset.year + '/' + Math.round(sb.width); if (at.has(k) && at.get(k) !== x) bad.push(name + ': ' + t.dataset.year + ' at ' + x + ', elsewhere at ' + at.get(k)); at.set(k, x); }
    if (graph) continue;
    const base = Math.round(svg.querySelector('.tl-year').getBoundingClientRect().top), row = Math.round(box.top), same = rows.get(row);
    if (same && (same[0] !== base || same[1] !== Math.round(box.height))) bad.push(name + ': years at ' + base + ', its neighbour ' + same[0]);
    rows.set(row, [base, Math.round(box.height)]);
    const data = [...svg.querySelectorAll('.tl-col')].map((c) => c.dataset.tip).join('|');
    if (series.has(data)) bad.push(name + ' repeats ' + series.get(data));
    series.set(data, name);
  }
  return [plots.length, bad];
})()`;
/** Text of the page cut off or over other text in a card. */
const CARDS = `(() => { const bad = [];
  for (const f of document.querySelectorAll('.tl-fig, .tl-card, .tl-dist, .tl-sum, .tl-sec[open], .tl-results tr')) {
    const kids = [...f.children].map((k) => [k, k.getBoundingClientRect()]).filter(([k, r]) => r.height > 1 && getComputedStyle(k).display !== 'contents');
    const inside = f.getBoundingClientRect();
    kids.forEach(([k, r], i) => { if (r.right > inside.right + 1) bad.push(k.className + ' wider than ' + f.className); for (const [m, q] of kids.slice(i + 1)) if (r.left < q.right - 1 && q.left < r.right - 1 && Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top) > 2) bad.push((k.className || k.tagName) + ' over ' + (m.className || m.tagName) + ' in ' + f.className); });
    for (const e of f.querySelectorAll(':scope > div > *')) if (e.getBoundingClientRect().bottom > e.parentElement.getBoundingClientRect().bottom + 1) bad.push(e.className + ' runs out of its box');
  }
  // every row of cards is full
  for (const g of document.querySelectorAll('.tl-figs')) {
    const right = new Map(), box = g.getBoundingClientRect();
    for (const c of g.children) { const r = c.getBoundingClientRect(), y = Math.round(r.top); right.set(y, Math.max(right.get(y) ?? 0, r.right)); }
    for (const [y, x] of right) if (x < box.right - 2) bad.push('a row of cards ends ' + Math.round(box.right - x) + ' px early');
  }
  return bad.slice(0, 8);
})()`;

export async function texlive(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m);
  const size = (width, height) => p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
  if (sc.size) await size(...sc.size);
  if (sc.theme) await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme }] });
  const url = new URL('/db/', ctx.url).href;
  if ((await fetch(url)).status === 404) { res.info.skip = 'site built without TeX Live package lists'; return res; }
  // a sum of the layout shifts nobody's click or key asked for
  await p.s('Page.addScriptToEvaluateOnNewDocument', { source: `self.__shift = 0; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) if (!e.hadRecentInput) self.__shift += e.value; }).observe({ type: 'layout-shift', buffered: true }); } catch {}` });
  await p.s('Page.navigate', { url });
  const until = async (what, expr) => { if (!await p.until(expr, 30000)) { fail(`no ${what}`); return false; } return true; };
  const check = async (what) => {
    const [n, plots] = await p.eval(PLOTS), cards = await p.eval(CARDS), wide = await p.eval('document.documentElement.scrollWidth - innerWidth');
    if (wide > 0) fail(`${what}: ${wide} px wider than the window`);
    for (const b of [...plots, ...cards]) fail(`${what}: ${b}`);
    return n;
  };
  const overview = `location.hash.length < 2 && document.querySelector('.tl-plot svg')`, first = `document.querySelector('.tl-results th a')?.textContent`;
  const unfold = `document.querySelectorAll('.tl-fold[aria-expanded="false"]').forEach((b) => b.click())`;
  /** The filters that are on, in the order of the legend. */
  const chips = `(${unfold}, [...document.querySelectorAll('.tl-chip[aria-pressed="true"]')].map((c) => c.firstChild.textContent).join('|'))`;
  const type = async (text) => { await p.eval(`document.getElementById('tl-search').focus()`); await p.s('Input.insertText', { text }); };
  /** Takes the filter that says `label`, offered for the words typed. */
  const take = async (label) => {
    const there = `[...document.querySelectorAll('.tl-offer')].find((b) => b.firstChild.textContent === ${J(label)})`;
    if (!await p.until(`!!${there}`, 10000)) { fail(`the box does not offer ${label}`); return false; }
    await p.eval(`${there}.scrollIntoView({ inline: 'nearest', block: 'nearest' }), ${there}.click()`);
    return true;
  };
  if (!await until('overview', overview)) return res;
  await sleep(300);
  const shift = await p.eval('self.__shift');
  if (shift > 0.05) fail(`the page moved while loading: ${shift.toFixed(3)}`);
  res.shot = await p.shot(`${sc.name}-overview.png`);
  if (await check('overview') < 1) fail('overview: no plot');

  if (sc.widths) {
    for (const w of sc.widths) {
      await size(w, 900);
      await sleep(300);
      await p.eval(`location.hash = ''`);
      if (!await until(`overview at ${w} px`, overview)) return res;
      await check(`overview, ${w} px`);
      await p.shot(`${sc.name}-${w}.png`);
      await p.eval(`location.hash = 'p=pgf'`);
      if (!await until(`package at ${w} px`, `document.querySelector('#tl-view h2')?.textContent === 'pgf'`)) return res;
      await sleep(100);
      await check(`pgf, ${w} px`);
      await p.eval(`location.hash = 'q=table'`);
      if (!await until(`results at ${w} px`, first)) return res;
      await check(`results, ${w} px`);
    }
    return res;
  }

  // the package that provides the file comes first and says so
  if (sc.speed) {
    await p.reload();
    if (!await until('overview', overview)) return res;
    // what the page's own thread works, in processor time: the same on a loaded machine
    await p.s('Performance.disable');
    await p.s('Performance.enable', { timeDomain: 'threadTicks' });
    const now = async () => { const m = Object.fromEntries((await p.s('Performance.getMetrics')).metrics.map((x) => [x.name, x.value])); return [1000 * m.TaskDuration, 1000 * m.Timestamp]; };
    let from = [0, 0], idle = 0;
    const start = async () => { from = await now(); }, spent = async () => { const [t, at] = await now(); return t - from[0] - idle * (at - from[1]); };
    await p.eval(`document.getElementById('tl-search').focus()`);
    await sleep(2500);
    // the header moves by itself: what that takes is not the page's
    await start();
    await sleep(1500);
    { const [t, at] = await now(); idle = (t - from[0]) / (at - from[1]); }
    const keys = [];
    for (const c of 'tikz') { await start(); await p.s('Input.insertText', { text: c }); await sleep(300); keys.push(await spent()); }
    if (!await until('hits', `${first} === 'tikz'`)) return res;
    await start();
    const wall = await p.eval(`new Promise((ok) => { const t = performance.now(), see = () => document.querySelector('.tl-head') ? ok(performance.now() - t) : requestAnimationFrame(see); document.querySelector('.tl-results th a').click(); see(); })`), head = await spent();
    if (!await until('the whole page', `document.querySelector('.tl-line-up li')`)) return res;
    await sleep(200);
    const all = await spent(), slowest = Math.max(...keys);
    res.info.speed = `key ${keys.map(Math.round).join(', ')} ms, click to name ${Math.round(head)} ms (${Math.round(wall)} ms on the clock), whole page ${Math.round(all)} ms`;
    if (slowest > sc.speed.key) fail(`a key costs ${Math.round(slowest)} ms`);
    if (head > sc.speed.click / 2) fail(`the name costs ${Math.round(head)} ms after the click`);
    if (all > sc.speed.click) fail(`the package page costs ${Math.round(all)} ms`);
    return res;
  }

  await type('tikz');
  if (!await until('pgf first for tikz', `${first} === 'tikz' && document.querySelector('.tl-why')?.textContent.startsWith('part of pgf')`)) return res;
  await check('results');
  await p.key('Enter');
  if (!await until('package', `document.querySelector('#tl-view h2')?.textContent === 'pgf' && document.querySelector('.tl-line-up li')`)) return res;
  await sleep(200);
  await check('package');
  await p.shot(`${sc.name}-package.png`);
  await p.eval('history.back()');
  if (!await until('results after back', `${first} === 'tikz' && document.getElementById('tl-search').value === 'tikz'`)) return res;

  // chips from the box: two kinds narrow, Backspace takes the last away, Back brings it again
  await p.eval(`document.getElementById('tl-search').focus()`);
  await p.key('Escape');
  if (!await until('overview after Escape', overview)) return res;
  // the topic's own name, as the lists have it
  await p.eval(`location.hash = 'topic=table'`);
  const table = await p.until(chips, 10000);
  await p.eval(`location.hash = ''`);
  if (!await until('overview before the chips', overview)) return res;
  await type('topic table');
  if (!await take(table)) return res;
  const count = `Number(document.querySelector('.tl-count')?.textContent.replace(/[^0-9]/g, '') ?? NaN)`;
  if (!await until('a chip', `${chips} === ${J(table)} && ${count} > 0`)) return res;
  const one = await p.eval(count);
  await type('lppl1.3c');
  if (!await take('license lppl1.3c')) return res;
  if (!await until('two chips', `${chips} === ${J(`${table}|license lppl1.3c`)} && ${count} < ${one}`)) return res;
  // booktabs is both in every release: none means the lists were built without the catalogue's topics and licences
  if (!await p.eval(`${count} > 0`)) { fail('no package has the topic and the licence: the lists lack the catalogue'); return res; }
  await check('chips');
  await p.shot(`${sc.name}-chips.png`);
  // the last filter becomes text again, marked, still in force; once more and it is gone
  await p.key('Backspace');
  if (!await until('the filter as text', `document.getElementById('tl-search').value === 'license:lppl1.3c' && ${chips} === ${J(table)} && ${count} < ${one}`)) return res;
  await p.key('Backspace');
  if (!await until('one chip after Backspace', `${chips} === ${J(table)} && ${count} === ${one}`)) return res;
  // a filter of the legend is taken and dropped where it stands, and keeps the focus
  const toggle = `document.querySelector('.tl-chip[data-filter="kind:class"]')`;
  for (const on of ['true', 'false']) {
    await p.eval(`${toggle}.focus(), ${toggle}.click()`);
    if (!await until(`the class filter: ${on}`, `${toggle} === document.activeElement && ${toggle}.ariaPressed === '${on}'`)) return res;
  }
  await p.eval(`history.go(-2)`);
  if (!await until('the search before the toggles', `${chips} === ${J(table)} && ${count} === ${one}`)) return res;
  await p.eval('history.back()');
  if (!await until('two chips after Back', `${chips} === ${J(`${table}|license lppl1.3c`)}`)) return res;
  await p.reload();
  if (!await until('the chips after a reload', `${chips} === ${J(`${table}|license lppl1.3c`)} && ${count} > 0`)) return res;

  // written out they are the same; a slip is named and mended, half a filter leaves the answer as it was
  await p.eval(`location.hash = 'q=booktabs'`);
  if (!await until('booktabs', `${first} === 'booktabs'`)) return res;
  await p.eval(`document.getElementById('tl-search').focus()`);
  await p.key('End');
  await type(' kind:');
  if (!await until('the values of a field', `[...document.querySelectorAll('.tl-offer')].some((b) => b.firstChild.textContent === 'Classes') && ${first} === 'booktabs'`)) return res;
  await type('packge ');
  if (!await until('the slip named', `document.querySelector('#tl-wrong button')?.textContent === 'kind:package'`)) return res;
  await p.eval(`document.querySelector('#tl-wrong button').click()`);
  if (!await until('the filter from the text', `${chips} === 'Packages' && document.getElementById('tl-search').value.trim() === 'booktabs' && ${first} === 'booktabs' && document.getElementById('tl-wrong').hidden`)) return res;

  // a search as a link, chips included
  await p.s('Page.navigate', { url: `${url}?q=table&license=lppl1.3c&topic=table` });
  if (!await until('the search of a link', `${chips} === ${J(`${table}|license lppl1.3c`)} && document.getElementById('tl-search').value === 'table' && ${count} > 0`)) return res;

  // words of the text, one misspelt: the hits show them marked
  await p.s('Page.navigate', { url: `${url}?q=draw+tres` });
  if (!await until('a search in the text', `${count} > 5 && [...document.querySelectorAll('.tl-results tbody tr')].slice(0, 5).every((e) => e.querySelector('mark'))`)) return res;

  // the browser's own search leads here
  const add = await p.eval(`fetch(document.querySelector('link[rel=search]').href).then((r) => r.ok ? r.text() : '').then((t) => { const x = new DOMParser().parseFromString(t, 'text/xml'); return x.querySelector('parsererror') ? '' : x.querySelector('Url[type="text/html"]')?.getAttribute('template') ?? ''; })`);
  if (!/^https?:\/\/.*\/db\/\?q=\{searchTerms\}$/.test(add)) fail(`opensearch.xml has no search address: ${add}`);
  else { await p.s('Page.navigate', { url: `${url}${add.slice(add.indexOf('?')).replace('{searchTerms}', 'booktabs')}` }); if (!await until('the hits of the browser\'s search', `${first} === 'booktabs'`)) return res; }

  // a plot's numbers, for who cannot see it and as a file
  await p.eval(`location.hash = ''`);
  if (!await until('overview for the tools', overview)) return res;
  if (await p.eval(`document.querySelectorAll('.tl-fig, .tl-card').length`) > 12) fail('more panels than the twelve asked for');
  if (await p.eval(`[...document.querySelectorAll('.tl-fig:not(.tl-out)')].some((f) => !f.querySelector('.tl-heard tbody tr') || f.querySelectorAll('.tl-tools button[aria-label]').length !== 2)`)) fail('a plot without its numbers');

  // the filters below the box: all there
  if (!await p.eval(`(() => { const b = document.getElementById('tl-top'); return b.scrollWidth <= b.clientWidth + 8; })()`)) fail('filters are cut off');
  // the map: what a package touches lights up, an arrow walks on, Enter opens
  if (await p.eval(`!!document.querySelector('.tl-spot')`)) {
    await p.eval(`document.querySelector('.tl-spot').focus()`);
    const lit = () => p.eval(`[document.activeElement.dataset.k, document.querySelector('.tl-lit') ? 1 : 0, document.querySelector('.tl-spot.tl-near[data-k="' + document.activeElement.dataset.k + '"]') ? 1 : 0].join()`);
    if (await lit() !== '0,1,1') fail(`the map does not light up: ${await lit()}`);
    await p.key('ArrowRight');
    const at = await lit();
    if (at === '0,1,1' || !at.endsWith(',1,1')) fail(`the arrow does not walk the map: ${at}`);
    const name = await p.eval(`document.activeElement.getAttribute('aria-label').split(':')[0]`);
    await p.eval(`document.activeElement.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }))`);
    if (!await until('the package of the map', `document.querySelector('#tl-view h2')?.textContent === ${J(name)}`)) return res;
    await check('a package of the map');
  }
  // a long list of commands is folded, its filter finds in all of it
  await p.eval(`location.hash = 'p=hyperref'`);
  if (await p.until(`document.querySelector('.tl-narrow[data-fold]')`, 6000)) {
    if (await p.eval(`document.getElementById('s-commands').open`)) fail('the commands are not folded');
    await p.eval(`document.getElementById('tl-only').focus()`);
    for (const c of 'url') { await p.s('Input.insertText', { text: c }); await sleep(30); }
    if (!await until('the commands with url', `(() => { const l = [...document.querySelectorAll('#s-commands .tl-cmd:not([hidden])')]; return !document.querySelector('#s-commands .tl-all') && document.getElementById('s-commands').open && l.length > 0 && l.every((e) => /url/i.test(e.textContent)) && document.activeElement.value === 'url'; })()`)) return res;
  }

  // a changed package opens at its history
  await p.eval(`location.hash = ''`);
  if (!await until('overview for the changes', overview)) return res;
  if (await p.eval(`!!document.querySelector('[data-plot=changes] a.tl-col')`)) {
    await p.eval(`document.querySelector('[data-plot=changes] a.tl-col').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }))`);
    if (!await until('the history of a changed package', `document.getElementById('s-history')?.open`)) return res;
  }

  // a file opens the package that holds it, an unknown name the nearest ones
  await p.eval(`location.hash = 'p=tikz'`);
  if (!await until('tikz, in pgf', `document.querySelector('#tl-view h2')?.textContent === 'tikz, in pgf' && !!document.querySelector('[data-plot=life] svg')`)) return res;
  await p.eval(`location.hash = 'p=tikzz'`);
  if (!await until('what is near tikzz', `/tikzz/.test(document.querySelector('.tl-head h2')?.textContent) && !!document.querySelector('.tl-results a[href="#p=pgf"]')`)) return res;
  await check('an unknown name');

  // a typo, a release from its bar, its list
  await p.eval(`location.hash = 'q=beemer'`);
  await until('beamer for beemer', `${first} === 'beamer'`);
  await p.eval(`location.hash = ''`);
  if (!await until('overview again', overview)) return res;
  await p.eval(`[...document.querySelectorAll('[data-plot=releases] a')].at(-1).dispatchEvent(new MouseEvent('click', { bubbles: true }))`);
  if (!await until('release', `/^TeX Live 20/.test(document.querySelector('#tl-view h2')?.textContent) && document.querySelector('.tl-sec[open] .tl-names a')`)) return res;
  await check('release');
  await p.shot(`${sc.name}-release.png`);
  await p.eval('history.back()');
  await until('overview after back', overview);
  for (const e of p.errors) fail(`error: ${e}`);
  return res;
}
