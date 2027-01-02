import { slow } from '../lib.mjs';
import { ctx, rest, pace } from '../engine.mjs';

const J = JSON.stringify;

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

const BARS = `self.__bars = []; new MutationObserver(() => { const b = document.querySelector('#tl-view .tl-wait'); if (!b) return; const now = [b.textContent, b.querySelector('[role=progressbar]').getAttribute('aria-valuenow')]; if (String(self.__bars.at(-1)) !== String(now)) self.__bars.push(now); }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true });`;

/** Moves the pointer onto the middle of the first element `at` finds. */
async function point(p, at) {
  const [x, y] = await p.eval(`(() => { const e = document.querySelector(${J(at)}); e.scrollIntoView({ block: 'center' }); const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
  await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
}

/** The card beside a name, the walk through a list, the groups of the map and a press on a row of the hits. */
async function overviewUse(p, sc, until) {
  const card = `document.querySelector('.tip-card:not([hidden]) .tl-hover')`;
  const name = '.tl-card li a[href^="#p="]';
  if (!sc.size) {
    await point(p, name);
    if (!await until('a card beside a name', `${card}?.querySelector('b').textContent === document.querySelector(${J(name)}).querySelector('.tl-name').textContent && !!${card}.querySelector('dt')`)) return false;
    await p.shot(`${sc.name}-card.png`);
    await p.key('Escape');
    if (!await until('Escape closes the card', `!${card}`)) return false;
    await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
  }
  await p.eval(`document.querySelector(${J(name)}).focus()`);
  await p.key('ArrowDown');
  if (!await until('the arrow walks a list', `document.activeElement === document.querySelector(${J(name)}).closest('ol').querySelectorAll('li > a:first-child')[1]`)) return false;
  await p.eval('document.activeElement.blur()');
  if (await p.eval(`!!document.querySelector('[data-group]')`)) {
    await p.eval(`document.querySelector('[data-group]').focus()`);
    if (!await until('a group of the map lights up', `!!document.querySelector('[data-plot=map] svg.tl-lit .tl-spot.tl-near')`)) return false;
    await p.eval('document.activeElement.blur()');
    if (!await until('the map is whole again', `!document.querySelector('[data-plot=map] svg.tl-lit')`)) return false;
    await p.eval(`document.querySelector('[data-group]').click()`);
    if (!await until('a pressed group stays lit', `!!document.querySelector('[data-plot=map] svg.tl-lit') && document.querySelector('[data-group]').ariaPressed === 'true'`)) return false;
    await p.eval(`document.querySelector('[data-group]').click()`);
  }
  await p.eval(`location.hash = 'q=booktabs'`);
  if (!await until('booktabs for the row', `document.querySelector('.tl-results th a')?.textContent === 'booktabs'`)) return false;
  await p.eval(`document.querySelector('.tl-results tbody td').click()`);
  if (!await until('a press on the row opens it', `document.querySelector('#tl-view h2')?.textContent === 'booktabs'`)) return false;
  await p.eval(`location.hash = ''`);
  return until('the overview again', `location.hash.length < 2 && document.querySelector('.tl-plot svg')`);
}

/** What a finger can hit and an eye can read: nothing sideways, no text under 11 px, and every target 40 px high or with
 * as much room around its middle. A link inside a sentence is as high as its line. */
const TOUCH = `(() => {
  const bad = new Set(), shown = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true, contentVisibilityAuto: true }) && !e.closest('.tl-heard, .sr, [aria-hidden="true"]');
  const name = (e) => e.tagName.toLowerCase() + (e.getAttribute('class') ? '.' + e.getAttribute('class').split(' ')[0] : '') + ' "' + (e.getAttribute('aria-label') ?? e.textContent).trim().slice(0, 24) + '"';
  const wide = document.documentElement.scrollWidth - innerWidth;
  if (wide > 0) bad.add(wide + ' px wider than the window');
  const top = document.querySelector('.tl-panel') ?? document.querySelector('main');
  for (const e of top.querySelectorAll('*')) {
    if (e.closest('svg') || ![...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) || !shown(e)) continue;
    if (parseFloat(getComputedStyle(e).fontSize) < 11) bad.add(parseFloat(getComputedStyle(e).fontSize).toFixed(1) + ' px small text: ' + name(e));
  }
  const inSentence = (e) => e.matches('a') && getComputedStyle(e).display === 'inline' && [...e.parentElement.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim().length > 1);
  const targets = [...top.querySelectorAll('a[href], button, summary, input, select')].filter((e) => shown(e) && !e.closest('svg') && e.getClientRects().length && !inSentence(e))
    .map((e) => [e, (e.matches('input[type=checkbox]') ? e.closest('label') ?? e : e).getBoundingClientRect()]).filter(([, r]) => r.width > 1 && r.height > 1);
  for (const [e, r] of targets) {
    if (r.height >= 39.5) continue;
    const near = targets.find(([f, q]) => f !== e && !e.contains(f) && !f.contains(e) && q.left < r.right - 1 && r.left < q.right - 1 && Math.abs((q.top + q.bottom) - (r.top + r.bottom)) / 2 < Math.min(32, (r.height + q.height) / 2 + 8));
    if (near) bad.add(Math.round(r.height) + ' px beside another: ' + name(e) + ' in ' + e.parentElement.tagName.toLowerCase() + '.' + e.parentElement.getAttribute('class') + '<' + e.parentElement.parentElement.tagName.toLowerCase() + '.' + e.parentElement.parentElement.getAttribute('class'));
  }
  return [...bad].slice(0, 6);
})()`;

/** A tap on the middle of what `expr` finds. */
async function tap(p, expr) {
  const [x, y] = await p.eval(`(() => { const e = ${expr}, now = e.getBoundingClientRect(); if (now.top < 0 || now.bottom > innerHeight) e.scrollIntoView({ block: 'center', inline: 'nearest' }); const r = e.getClientRects()[0]; return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
  await p.s('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
  await p.s('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}

/** The pages on a phone and a tablet held upright, light and dark, used by touch. */
async function phone(p, sc, until, fail, size) {
  await p.s('Emulation.setTouchEmulationEnabled', { enabled: true });
  const look = async (what) => {
    await rest(p);
    for (const b of await p.eval(TOUCH)) fail(`${what}: ${b}`);
    await p.shot(`${sc.name}-${what.replaceAll(/[ ,\\]+/g, '-')}.png`);
  };
  const go = async (hash, what, ready) => {
    await p.eval(`location.hash = ${J(hash)}`);
    return until(`${what} on the phone`, ready);
  };
  const draw = `document.querySelector('#s-commands .tl-cmd a.tl-sig[href="#p=tikz&c=%5Cdraw"]')`;
  const title = `document.querySelector('#tl-view h2')?.textContent`;
  for (const [width, height] of [[320, 700], [375, 812], [768, 1024]]) {
    for (const theme of ['light', 'dark']) {
      const at = (what) => `${what}, ${width} ${theme}`;
      await size(width, height);
      await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
      await p.eval('localStorage.clear()');
      if (!await go('', 'the overview', `location.hash.length < 2 && !!document.querySelector('.tl-sum') && !!document.querySelector('.tl-plot svg')`)) return;
      await look(at('overview'));
      // a tap on a name opens its page: no card comes between
      await tap(p, `document.querySelector('.tl-card li a[href^="#p="]')`);
      if (!await until('a tap on a name opens it', `location.hash.startsWith('#p=') && !!${title}`)) return;
      if (await p.eval(`!!document.querySelector('.tip-card:not([hidden]) .tl-hover')`)) fail(at('a card covers the page after a tap'));
      if (!await go('q=table', 'the results', `!!document.querySelector('.tl-results th a')`)) return;
      await look(at('results'));
      // with the keyboard of the phone up, about half of the screen is left
      await size(width, Math.round(height * .55));
      await p.eval(`scrollTo(0, 0), document.getElementById('tl-search').focus()`);
      await rest(p);
      const below = await p.eval(`Math.round(document.querySelector('.tl-which li a.tl-sig, .tl-results th a').getBoundingClientRect().bottom - innerHeight)`);
      if (below > 0) fail(at(`the first hit is ${below} px under the keyboard`));
      await p.shot(`${sc.name}-keyboard-${width}-${theme}.png`);
      await size(width, height);
      await p.eval(`document.activeElement.blur()`);
      await tap(p, `document.querySelector('.tl-fold[data-fold="Engine"]')`);
      if (!await until('a tap opens a group of filters', `document.querySelector('.tl-fold[data-fold="Engine"]').ariaExpanded === 'true'`)) return;
      await look(at('filters'));
      if (!await go('y=2026', 'the release', `/^TeX Live/.test(${title}) && !!document.querySelector('.tl-names a')`)) return;
      await look(at('release'));
      for (const name of ['pgf', 'l3kernel', 'tikz']) {
        if (!await go(`p=${name}`, name, `${title} === ${J(name)} && !!document.querySelector('.tl-line-up li')`)) return;
        await look(at(name));
      }
      if (!await until('\\draw among the commands of tikz', `!!${draw}`)) return;
      await p.eval(`for (let d = ${draw}.closest('details'); d; d = d.parentElement.closest('details')) d.open = true`);
      await tap(p, draw);
      const sheet = `document.querySelector('.tl-panel')`;
      if (!await until('the sheet of \\draw by a tap', `!!${sheet}?.querySelector('.tl-meaning')`)) return;
      await look(at('the sheet of draw'));
      const shut = await p.eval(`(() => { const r = ${sheet}.querySelector('[data-shut]').getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight && r.right <= innerWidth && r.height >= 39.5 && r.width >= 39.5; })()`);
      if (!shut) fail(at('no button to close the sheet in sight'));
      const moved = await p.eval(`(async () => { const s = ${sheet}, y = scrollY; s.scrollTop = 400; await new Promise(requestAnimationFrame); return [s.scrollHeight > s.clientHeight, s.scrollTop > 0, scrollY - y, getComputedStyle(s).overscrollBehaviorY]; })()`);
      if (moved[0] && !moved[1] || moved[2] || moved[3] !== 'contain') fail(at(`the sheet does not scroll by itself: ${moved}`));
      await tap(p, `${sheet}.querySelector('[data-shut]')`);
      if (!await until('the sheet closed by its button', `!${sheet} && location.hash === '#p=tikz'`)) return;
      await tap(p, draw);
      if (!await until('the sheet again', `!!${sheet}`)) return;
      await p.eval('history.back()');
      if (!await until('the sheet closed by Back', `!${sheet}`)) return;
      if (!await go('p=tikz&c=%5Cdraw', 'the page of \\draw', `${title} === '\\\\draw' || !!document.querySelector('.tl-command')`)) return;
      await p.reload();
      if (!await until('the page of \\draw', `!!document.querySelector('.tl-command')`)) return;
      await look(at('the page of draw'));
      if (!await go('p=tikz', 'tikz', `!!document.querySelector('[id^="s-lib"], .tl-lib') && !!document.querySelector('.tl-line-up li')`)) return;
      await p.eval(`(() => { const l = document.querySelector('.tl-lib'); for (let d = l.closest('details'); d; d = d.parentElement.closest('details')) d.open = true; l.scrollIntoView({ block: 'start' }); })()`);
      await look(at('libraries'));
      await tap(p, `document.querySelector('.tl-lib a.tl-sig')`);
      if (!await until('one library by a tap', `!!${sheet} && !${sheet}.querySelector('[role=status]')`)) return;
      await look(at('a library'));
      await tap(p, `${sheet}.querySelector('[data-shut]')`);
      if (!await until('the library closed', `!${sheet}`)) return;
    }
  }
}

/** The first load on a slow line, then one of its files lost. */
async function loading(p, sc, url, res, fail) {
  const line = (bytes) => p.s('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: bytes, uploadThroughput: -1 });
  await p.s('Page.addScriptToEvaluateOnNewDocument', { source: BARS });
  await line(sc.slow);
  await p.s('Page.navigate', { url });
  if (!await p.until(`document.querySelector('.tl-figs')`, 60000)) fail('no overview');
  const bars = await p.eval('self.__bars'), percents = bars.flatMap(([, now]) => now === null ? [] : [Number(now)]);
  res.info.bars = bars.map(([text]) => text);
  if (new Set(percents).size < 3 || percents.some((n, i) => n >= 100 || n < percents[i - 1])) fail(`percentages ${percents.join()}`);
  if (!bars.some(([text]) => /^Package list, [\d.]+ of [\d.]+ [kM]B, \d+%$/.test(text))) fail(`the bar said ${bars.map(([text]) => text).join(' | ')}`);
  if (await p.eval(`!!document.querySelector('.tl-wait, .tl-broke')`)) fail('a bar stays');
  await line(-1);
  const data = new URL(JSON.parse(await p.eval(`fetch('now.json').then((r) => r.text())`)).data, url);
  const lost = `*/${(await p.eval(`fetch(${J(data.href)}).then((r) => r.json())`)).one['index.json']}.bin`;
  await p.s('Network.setCacheDisabled', { cacheDisabled: true });
  await p.block([lost]);
  await p.reload();
  if (!await p.until(`/Could not load index\\.json/.test(document.querySelector('#tl-view').textContent) && !document.querySelector('.tl-wait')`, 30000)) fail('a file that did not come is not named');
  await p.unblock([lost]);
  await p.click('#tl-view [data-again]');
  if (!await p.until(`document.querySelector('.tl-figs') && !document.querySelector('.tl-wait, .tl-broke')`, 30000)) fail('trying again does not show the page');
}

/** "Show all" of a long list, pressed on a package page: more rows than before, for the commands and for the files. */
async function showAll(p, until) {
  for (const [name, part, rows] of [['hyperref', 'commands', '.tl-cmd'], ['koma-script', 'files', 'li']]) {
    const sec = `document.getElementById('s-${part}')`, button = `${sec}?.querySelector('button.tl-all')`;
    await p.eval(`localStorage.removeItem('satex-db-sections'), location.hash = 'p=${name}'`);
    if (!await until(`Show all among the ${part} of ${name}`, `!!${button} && !!document.querySelector('.tl-line-up li')`)) return false;
    await p.eval(`for (let d = ${button}.closest('details'); d; d = d.parentElement.closest('details')) d.open = true`);
    const before = await p.eval(`${sec}.querySelectorAll('${rows}').length`);
    await p.eval(`${button}.click()`);
    if (!await until(`more ${part} of ${name} after Show all`, `${sec}?.querySelectorAll('${rows}').length > ${before}`)) return false;
  }
  await p.eval(`location.hash = ''`);
  return until('the overview after Show all', `!!document.querySelector('.tl-sum') && !!document.querySelector('.tl-plot svg')`);
}

/** A package with many commands: its groups by their address and by the keyboard, kept over Back and reload, the panel
 * of a command and its page. */
async function groups(p, sc, until, check) {
  const group = (i) => `document.querySelectorAll('#s-commands .tl-cluster')[${i}]`;
  const opened = `[...document.querySelectorAll('.tl-cluster[open]')].map((g) => g.id).join()`;
  await p.eval(`localStorage.removeItem('satex-db-sections'), location.hash = 'p=tcolorbox'`);
  if (!await until('the groups of tcolorbox', `document.querySelectorAll('#s-commands .tl-cluster').length > 1 && document.querySelector('.tl-line-up li')`)) return false;
  if (await p.eval(opened)) return until('folded groups', 'false');
  if (await p.eval(`[...document.querySelectorAll('.tl-secs button[data-part*="~"]')].some((b) => b.checkVisibility())`)) await until('no switch for a group among the sections', 'false');
  await p.eval(`document.querySelector('.tl-jump a').click()`);
  if (!await until('the commands jumped to', `/s=commands/.test(location.hash) && Math.abs(document.getElementById('s-commands').getBoundingClientRect().top) < innerHeight / 2`)) return false;
  await p.eval(`${group(0)}.querySelector('.tl-anchor').click()`);
  if (!await until('the group of an address', `location.hash.includes('s=commands%7E') && ${group(0)}.open`)) return false;
  await p.eval(`${group(1)}.querySelector('summary').focus()`);
  // with its character: only then does the browser press what has the focus
  for (const type of ['keyDown', 'keyUp']) await p.s('Input.dispatchKeyEvent', { type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...type === 'keyDown' && { text: '\r' } });
  if (!await until('a second group by the keyboard', `${group(1)}.open`)) return false;
  const both = await p.eval(opened);
  await p.reload();
  if (!await until('the groups after a reload', `${opened} === ${J(both)}`)) return false;
  await p.eval(`document.getElementById('tl-only').focus()`);
  for (const c of 'upper') { await p.s('Input.insertText', { text: c }); await pace(30); }
  return until('only the groups with a match', `(() => { const g = [...document.querySelectorAll('#s-commands .tl-cluster')]; return g.some((e) => e.hidden) && g.some((e) => !e.hidden && e.open) && g.filter((e) => !e.hidden).every((e) => e.querySelector('.tl-cmd:not([hidden])')); })()`) && panel(p, sc, until, check);
}

/** `\draw` of tikz, which works only inside a picture: in the panel beside the list, walked with the arrows, closed
 * each way, and its own page after a reload. */
async function panel(p, sc, until, check) {
  const draw = `document.querySelector('#s-commands .tl-cmd a.tl-sig[href="#p=tikz&c=%5Cdraw"]')`;
  const title = `document.querySelector('.tl-panel h2')?.textContent`;
  const closed = `!document.querySelector('.tl-panel') && location.hash === '#p=tikz' && document.activeElement === ${draw}`;
  await p.eval(`location.hash = 'p=tikz'`);
  if (!await until('\\draw among the commands of tikz', `!!${draw} && !!document.querySelector('.tl-line-up li')`)) return false;
  await p.eval(`for (let d = ${draw}.closest('details'); d; d = d.parentElement.closest('details')) d.open = true; ${draw}.scrollIntoView({ block: 'center' })`);
  const y = await p.eval('scrollY');
  const open = async () => {
    await p.eval(`${draw}.focus(), ${draw}.click()`);
    return until('the panel of \\draw', `${title} === '\\\\draw' && !!document.querySelector('.tl-panel .tl-meaning') && /c=%5Cdraw/.test(location.hash) && !!document.getElementById('s-commands')`);
  };
  if (!await open()) return false;
  if (await p.eval(`Math.abs(scrollY - ${y}) > 2`)) await until('the list where it was', 'false');
  await check('the panel');
  await p.shot(`${sc.name}-panel.png`);
  await p.key('ArrowDown');
  if (!await until('the next command', `${title} !== '\\\\draw' && !!document.querySelector('.tl-panel .tl-meaning')`)) return false;
  await p.key('ArrowUp');
  if (!await until('the command before', `${title} === '\\\\draw'`)) return false;
  await p.key('Escape');
  if (!await until('closed by Escape, the row focused', closed)) return false;
  if (!await open()) return false;
  await p.eval(`document.querySelector('.tl-panel [data-shut]').click()`);
  if (!await until('closed by its button', closed)) return false;
  if (!await open()) return false;
  await p.eval('history.back()');
  if (!await until('closed by Back', closed)) return false;
  if (await p.eval(`Math.abs(scrollY - ${y}) > 2`)) await until('the list where it was after Back', 'false');
  if (!await open()) return false;
  await p.reload();
  if (!await until('the page of \\draw after a reload', `!document.querySelector('.tl-panel') && document.querySelector('#tl-view h2')?.textContent === '\\\\draw' && !!document.querySelector('.tl-command .tl-meaning') && !document.getElementById('s-commands')`)) return false;
  await check('the page of a command');
  await p.shot(`${sc.name}-command.png`);
  await p.eval('history.back()');
  return until('the list again', `!!${draw}`);
}

export async function texlive(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m);
  const size = (width, height) => p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
  if (sc.size) await size(...sc.size);
  if (sc.theme) await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme }] });
  const url = new URL('/db/', ctx.url).href;
  if ((await fetch(url)).status === 404) { res.info.skip = 'site built without TeX Live package lists'; return res; }
  if (sc.slow) { await loading(p, sc, url, res, fail); return res; }
  // a sum of the layout shifts nobody's click or key asked for
  await p.s('Page.addScriptToEvaluateOnNewDocument', { source: `self.__shift = 0; try { new PerformanceObserver((l) => { for (const e of l.getEntries()) if (!e.hadRecentInput) self.__shift += e.value; }).observe({ type: 'layout-shift', buffered: true }); } catch {}` });
  await p.s('Page.navigate', { url });
  const until = async (what, expr) => { if (!await p.until(expr, 30000)) { fail(`no ${what}`); await p.shot(`${sc.name}-failed.png`); return false; } return true; };
  const check = async (what) => {
    const [n, plots] = await p.eval(PLOTS), cards = await p.eval(CARDS), wide = await p.eval('document.documentElement.scrollWidth - innerWidth');
    if (wide > 0) fail(`${what}: ${wide} px wider than the window`);
    const logo = await p.eval(`(() => { const i = document.querySelector('.brand img'), r = i.getBoundingClientRect(); return i.naturalWidth && Math.round(100 * r.width / (r.height * i.naturalWidth / i.naturalHeight)); })()`);
    if (logo < 95) fail(`${what}: the logo is squeezed to ${logo} % of its width`);
    for (const b of [...plots, ...cards]) fail(`${what}: ${b}`);
    return n;
  };
  const overview = `location.hash.length < 2 && document.querySelector('.tl-plot svg')`, first = `document.querySelector('.tl-results th a')?.textContent`;
  const unfold = `document.querySelectorAll('.tl-fold[aria-expanded="false"]').forEach((b) => b.click())`;
  const chips = `(${unfold}, [...document.querySelectorAll('.tl-chip[aria-pressed="true"]')].map((c) => c.getAttribute('aria-label').replace(/, [\\d,]+ packages?$/, '')).join('|'))`;
  const type = async (text) => { await p.eval(`document.getElementById('tl-search').focus()`); await p.s('Input.insertText', { text }); };
  const take = async (label) => {
    const there = `[...document.querySelectorAll('#tl-complete li')].find((b) => b.querySelector('span').textContent === ${J(label)})`;
    if (!await p.until(`!!${there}`, 10000)) { fail(`the box does not offer ${label}`); return false; }
    await p.eval(`${there}.scrollIntoView({ inline: 'nearest', block: 'nearest' }), ${there}.click()`);
    return true;
  };
  if (!await until('overview', overview)) return res;
  await rest(p);
  const shift = await p.eval('self.__shift');
  if (shift > 0.05) fail(`the page moved while loading: ${shift.toFixed(3)}`);
  res.shot = await p.shot(`${sc.name}-overview.png`);
  if (await check('overview') < 1) fail('overview: no plot');

  if (sc.widths) {
    for (const w of sc.widths) {
      await size(w, 900);
      await rest(p);
      await p.eval(`location.hash = ''`);
      if (!await until(`overview at ${w} px`, overview)) return res;
      await check(`overview, ${w} px`);
      await p.shot(`${sc.name}-${w}.png`);
      await p.eval(`location.hash = 'p=pgf'`);
      if (!await until(`package at ${w} px`, `document.querySelector('#tl-view h2')?.textContent === 'pgf'`)) return res;
      await rest(p);
      await check(`pgf, ${w} px`);
      await p.eval(`location.hash = 'q=table'`);
      if (!await until(`results at ${w} px`, first)) return res;
      await check(`results, ${w} px`);
    }
    return res;
  }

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
    await rest(p);
    // the header moves by itself: what that takes is not the page's
    await start();
    await rest(p);
    { const [t, at] = await now(); idle = (t - from[0]) / (at - from[1]); }
    const keys = [];
    for (const c of 'tikz') { await start(); await p.s('Input.insertText', { text: c }); await rest(p); keys.push(await spent()); }
    if (!await until('hits', `${first} === 'tikz'`)) return res;
    await start();
    const wall = await p.eval(`new Promise((ok) => { const t = performance.now(), see = () => document.querySelector('.tl-head') ? ok(performance.now() - t) : requestAnimationFrame(see); document.querySelector('.tl-results th a').click(); see(); })`), head = await spent();
    if (!await until('the whole page', `document.querySelector('.tl-line-up li')`)) return res;
    await rest(p);
    const all = await spent(), slowest = Math.max(...keys);
    res.info.speed = `key ${keys.map(Math.round).join(', ')} ms, click to name ${Math.round(head)} ms (${Math.round(wall)} ms on the clock), whole page ${Math.round(all)} ms`;
    if (slowest > sc.speed.key * slow()) fail(`a key costs ${Math.round(slowest)} ms`);
    if (head > sc.speed.click / 2 * slow()) fail(`the name costs ${Math.round(head)} ms after the click`);
    if (all > sc.speed.click * slow()) fail(`the package page costs ${Math.round(all)} ms`);
    // the largest: pgf with its 1459 commands
    await p.eval(`location.hash = 'q=pgf'`);
    if (!await until('pgf among the hits', `${first} === 'pgf'`)) return res;
    await rest(p);
    await start();
    await p.eval(`document.querySelector('.tl-results th a').click()`);
    if (!await until('the whole page of pgf', `document.querySelector('#tl-view h2')?.textContent === 'pgf' && !!document.querySelector('.tl-line-up li')`)) return res;
    await rest(p);
    const large = await spent();
    res.info.speed += `, pgf ${Math.round(large)} ms`;
    if (large > sc.speed.click * slow()) fail(`the page of pgf costs ${Math.round(large)} ms`);
    return res;
  }

  if (sc.touch) { await phone(p, sc, until, fail, size); return res; }
  if (!await overviewUse(p, sc, until)) return res;
  if (!await showAll(p, until)) return res;

  await type('tikz');
  if (!await until('pgf first for tikz', `${first} === 'tikz' && document.querySelector('.tl-why')?.textContent.includes('part of pgf')`)) return res;
  await check('results');
  await p.key('Enter');
  if (!await until('package', `document.querySelector('#tl-view h2')?.textContent === 'tikz' && /part of pgf/.test(document.querySelector('.tl-head')?.textContent) && document.querySelector('.tl-line-up li')`)) return res;
  await rest(p);
  await check('package');
  await p.shot(`${sc.name}-package.png`);
  await p.eval('history.back()');
  if (!await until('results after back', `${first} === 'tikz' && document.getElementById('tl-search').value === 'tikz'`)) return res;

  await p.eval(`document.getElementById('tl-search').focus()`);
  await p.key('Escape');
  if (!await until('overview after Escape', overview)) return res;
  await p.eval(`location.hash = 'topic=table'`);
  const table = await p.until(chips, 10000);
  await p.eval(`location.hash = ''`);
  if (!await until('overview before the chips', overview)) return res;
  await type('topic table');
  if (!await take(table)) return res;
  const count = `Number(document.querySelector('.tl-count')?.textContent.replace(/[^0-9]/g, '') ?? NaN)`;
  if (!await until('a chip', `${chips} === ${J(table)} && ${count} > 0`)) return res;
  const one = await p.eval(count), box = `document.getElementById('tl-search').value.trim()`, both = `${box} === 'topic:table license:lppl1.3c'`;
  await type('lppl1.3c');
  if (!await take('license lppl1.3c')) return res;
  // booktabs is both in every release: none means the lists were built without the catalogue's topics and licences
  if (!await until('two chips', `${both} && ${count} > 0 && ${count} < ${one}`)) return res;
  await check('chips');
  await p.shot(`${sc.name}-chips.png`);
  await p.key('Backspace');
  if (!await until('the last filter marked', `${both} && getSelection().toString().trim() === 'license:lppl1.3c'`)) return res;
  await p.key('Backspace');
  if (!await until('one chip after Backspace', `${chips} === ${J(table)} && ${count} === ${one}`)) return res;
  const toggle = `document.querySelector('.tl-chip[data-filter="kind:class"]')`;
  for (const on of ['true', 'false']) {
    await p.eval(`${toggle}.focus(), ${toggle}.click()`);
    if (!await until(`the class filter: ${on}`, `${toggle} === document.activeElement && ${toggle}.ariaPressed === '${on}'`)) return res;
  }
  await p.eval(`history.go(-2)`);
  if (!await until('the search before the toggles', `${chips} === ${J(table)} && ${count} === ${one}`)) return res;
  await p.eval('history.forward()');
  if (!await until('the first toggle after Forward', `${box} === 'topic:table kind:class'`)) return res;
  await p.eval(`location.hash = 'q=topic:table+license:lppl1.3c'`);
  if (!await until('the filters of an address', `${both} && ${count} > 0`)) return res;
  await p.reload();
  if (!await until('the chips after a reload', `${both} && ${count} > 0`)) return res;

  await p.eval(`location.hash = 'q=booktabs'`);
  if (!await until('booktabs', `${first} === 'booktabs'`)) return res;
  await p.eval(`document.getElementById('tl-search').focus()`);
  await p.key('End');
  await type(' kind:');
  if (!await until('the values of a field', `[...document.querySelectorAll('#tl-complete li')].some((b) => b.querySelector('span').textContent === 'Packages') && ${first} === 'booktabs'`)) return res;
  await type('packge ');
  if (!await until('the slip named', `document.querySelector('#tl-wrong button')?.textContent === 'kind:package'`)) return res;
  await p.eval(`document.querySelector('#tl-wrong button').click()`);
  if (!await until('the filter from the text', `${chips} === 'Packages' && ${box} === 'booktabs kind:package' && ${first} === 'booktabs' && document.getElementById('tl-wrong').hidden`)) return res;

  await p.s('Page.navigate', { url: `${url}?q=table&license=lppl1.3c&topic=table` });
  if (!await until('the search of a link', `/table/.test(${box}) && /license:lppl1.3c/.test(${box}) && ${count} > 0`)) return res;

  await p.s('Page.navigate', { url: `${url}?q=draw+tres` });
  if (!await until('a search in the text', `${count} > 5 && !!document.querySelector('.tl-results tbody tr mark')`)) return res;
  // a match only the manual or the longer description tells of is quoted once its row is in view, in rows added later too
  await p.eval(`document.querySelector('.tl-more')?.scrollIntoView()`);
  if (!await until('more rows', `${count} > 24`)) return res;
  const untold = `[...document.querySelectorAll('.tl-results tbody tr')].filter((e) => !e.querySelector('mark'))`;
  for (const name of await p.eval(`${untold}.map((e) => e.querySelector('a').textContent)`)) {
    const row = `[...document.querySelectorAll('.tl-results tbody tr')].find((e) => e.querySelector('a').textContent === ${JSON.stringify(name)})`;
    await p.eval(`${row}.scrollIntoView({ block: 'center' })`);
    if (!await until(`why ${name} is found`, `!!${row}.querySelector('mark')`)) return res;
  }

  // the browser's own search leads here
  const add = await p.eval(`fetch(document.querySelector('link[rel=search]').href).then((r) => r.ok ? r.text() : '').then((t) => { const x = new DOMParser().parseFromString(t, 'text/xml'); return x.querySelector('parsererror') ? '' : x.querySelector('Url[type="text/html"]')?.getAttribute('template') ?? ''; })`);
  if (!/^https?:\/\/.*\/db\/\?q=\{searchTerms\}$/.test(add)) fail(`opensearch.xml has no search address: ${add}`);
  else { await p.s('Page.navigate', { url: `${url}${add.slice(add.indexOf('?')).replace('{searchTerms}', 'booktabs')}` }); if (!await until('the hits of the browser\'s search', `${first} === 'booktabs'`)) return res; }

  await p.eval(`location.hash = ''`);
  if (!await until('overview for the tools', overview)) return res;
  // the mirrors come from another site, whenever it answers
  const own = await p.eval(`[...document.querySelectorAll('.tl-fig, .tl-card')].map((e) => e.querySelector('h3')?.textContent)`);
  res.info.panels = own.join(', ');
  if (own.length > 12) fail(`${own.length} panels, twelve were asked for: ${own.join(', ')}`);
  if (await p.eval(`[...document.querySelectorAll('.tl-fig:not(.tl-out)')].some((f) => !f.querySelector('.tl-heard tbody tr') || f.querySelectorAll('.tl-tools button[aria-label]').length !== 2)`)) fail('a plot without its numbers');

  if (!await p.eval(`(() => { const b = document.getElementById('tl-legend'); return b.scrollWidth <= b.clientWidth + 8; })()`)) fail('filters are cut off');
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
  await p.eval(`location.hash = 'p=hyperref'`);
  if (await p.until(`document.querySelector('.tl-narrow[data-fold]')`, 6000)) {
    // a long list is folded as a whole, or its groups are
    if (await p.eval(`!!document.querySelector('#s-commands .tl-cluster') ? !!document.querySelector('#s-commands .tl-cluster[open]') : document.getElementById('s-commands').open`)) fail('the commands are not folded');
    await p.eval(`document.getElementById('tl-only').focus()`);
    for (const c of 'url') { await p.s('Input.insertText', { text: c }); await pace(30); }
    if (!await until('the commands with url', `(() => { const l = [...document.querySelectorAll('#s-commands .tl-cmd:not([hidden])')]; return !document.querySelector('#s-commands .tl-all') && document.getElementById('s-commands').open && l.length > 0 && l.every((e) => /url/i.test(e.textContent)) && document.activeElement.value === 'url'; })()`)) return res;
  }

  if (!await groups(p, sc, until, check)) return res;

  await p.eval(`location.hash = ''`);
  if (!await until('overview for the changes', overview)) return res;
  if (await p.eval(`!!document.querySelector('[data-plot=changes] a.tl-col')`)) {
    await p.eval(`document.querySelector('[data-plot=changes] a.tl-col').dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }))`);
    if (!await until('the history of a changed package', `document.getElementById('s-history')?.open`)) return res;
  }

  await p.eval(`location.hash = 'p=tikz'`);
  if (!await until('tikz, in pgf', `document.querySelector('#tl-view h2')?.textContent === 'tikz' && /part of pgf/.test(document.querySelector('.tl-head')?.textContent) && !!document.querySelector('[data-plot=life] svg')`)) return res;
  await p.eval(`location.hash = 'p=tikzz'`);
  if (!await until('what is near tikzz', `/tikzz/.test(document.querySelector('.tl-head h2')?.textContent) && !!document.querySelector('.tl-results a[href="#p=pgf"]')`)) return res;
  await check('an unknown name');

  await p.eval(`location.hash = 'q=beemer'`);
  await until('beamer for beemer', `${first} === 'beamer'`);
  await until('every group of filters folded while searching', `!!document.querySelector('.tl-fold') && !document.querySelector('.tl-fold[aria-expanded="true"]')`);
  await p.eval(`document.querySelector('main h1 a').click()`);
  if (!await until('the heading leads back to the overview', `${overview} && !document.getElementById('tl-search').value`)) return res;
  // the chart shows CTAN at first, the bars of the releases are behind its TeX Live button
  await p.eval(`document.querySelector('[data-way="releases"]')?.click()`);
  if (!await until('the bars of the releases', `document.querySelector('[data-plot=releases] a')`)) return res;
  await p.eval(`[...document.querySelectorAll('[data-plot=releases] a.tl-col')].at(-1).dispatchEvent(new MouseEvent('click', { bubbles: true }))`);
  if (!await until('release', `/^TeX Live 20/.test(document.querySelector('#tl-view h2')?.textContent) && document.querySelector('.tl-sec[open] .tl-names a')`)) return res;
  await check('release');
  if (!await p.eval(`!!document.querySelector('.tl-years [aria-current]') && document.querySelectorAll('.tl-stats a').length > 1`)) fail('the release does not lead on');
  await p.shot(`${sc.name}-release.png`);
  await p.eval('history.back()');
  await until('overview after back', overview);
  return res;
}
