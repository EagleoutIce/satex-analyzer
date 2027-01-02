import { writeFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { load, settled, ctx, rest, still, pace } from '../engine.mjs';
import { PROBE, judgeFrames, noticed } from './frames.mjs';
import { HOLD_BUILDS } from '../lib.mjs';

const J = JSON.stringify;
/** Whether the page typed on shows a build that ended with an error. */
const FAILED = `(document.querySelector('#play-pdf .pdf-page[data-page="' + satexPdfCaret()?.page + '"] img')?.__build?.records ?? []).some((r) => r.severity === 'error')`;
const LOST = ['*/__satex/compile/*.pdf'];

const SAMPLER = `(() => { if (self.__swap) return; const S = self.__swap = { on: false, frames: [], ids: new WeakMap(), n: 0 };
  const id = (o) => { if (!o) return 0; if (!S.ids.has(o)) S.ids.set(o, ++S.n); return S.ids.get(o); };
  const seen = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  // the origin tints shown on page element e that lie on no word as the frame draws it: the words of the build its image
  // shows, moved as the echo moved them (satexPdfBlock: the words it set elsewhere, the block it pushed)
  const offWords = (e, img) => {
    const b = img.__build, n = +e.dataset.page, ir = img.getBoundingClientRect(), k = ir.width / (img.naturalWidth * 72 / (b?.dpi ?? 72)), B = self.satexPdfBlock?.(n);
    if (!b?.wordList || !B) return [];
    const same = (u, v) => u[0] === v[0] && [1, 2, 3, 4].every((i) => Math.abs(u[i] - v[i]) < 0.01), P = B.pushed;
    const words = b.wordList.filter((w) => w[0] === n).map((w) => { const m = B.moved.find((m) => same(m.from, w)); return m ? (m.page === n ? [w[1] + m.dx, w[2] + m.dy, w[3] + m.dx, w[4] + m.dy, w[5]] : null) : P && P.page === n && w[2] >= P.top - 0.5 ? [w[1], w[2] + P.dy, w[3], w[4] + P.dy, w[5]] : [w[1], w[2], w[3], w[4], w[5]]; }).filter(Boolean);
    return [...e.querySelectorAll(':scope > .pdf-orig')].filter(seen).map((o) => { const r = o.getBoundingClientRect(); return [(r.left - ir.left) / k, (r.top - ir.top) / k, (r.right - ir.left) / k, (r.bottom - ir.top) / k]; })
      .filter(([l, t, r, d]) => r - l > 0.5 && !words.some((w) => w[0] < r - 0.2 && w[2] > l + 0.2 && w[1] < d - 0.5 && w[3] > t + 0.5)).map((x) => x.map(Math.round));
  };
  const tick = () => {
    if (S.on) {
      const sc = document.querySelector('#play-pdf .pdf-pages'), view = sc?.getBoundingClientRect();
      const pages = !sc ? [] : [...sc.querySelectorAll('.pdf-page')].filter((e) => { const r = e.getBoundingClientRect(); return !e.hidden && r.bottom > view.top + 8 && r.top < view.bottom - 8; }).map((e) => {
        const img = e.querySelector(':scope > img'), layers = {}, now = self.__frame.page(e);
        for (const o of e.querySelectorAll('.pdf-ov')) { const c = o.classList[1]; if (!c) continue; const l = layers[c] ??= [0, 0, 1]; l[0]++; if (seen(o)) l[1]++; l[2] = Math.min(l[2], +getComputedStyle(o).opacity); }
        return { ...now, el: id(e), gen: img?.__build?.gen ?? 0, layers, off: now.drawn ? offWords(e, img) : [] };
      });
      S.frames.push({ t: performance.now(), over: self.__frame.overlaps(), box: id(sc), scroll: sc ? Math.round(sc.scrollTop) : null, count: sc ? sc.querySelectorAll('.pdf-page').length : 0, pages,
        running: !!document.querySelector('#play-pdf.pdf-running'), echo: document.querySelectorAll('.pdf-echo').length });
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
})()`;

export function judge(frames, sc) {
  const fails = [], hit = (what, list, show) => { if (list.length) fails.push(`${what} in ${list.length} of ${frames.length} frames (first at ${Math.round(list[0].t - frames[0].t)} ms: ${J(show(list[0])).slice(0, 220)})`); };
  hit('no pages', frames.filter((f) => !f.pages.length), (f) => ({ count: f.count }));
  fails.push(...judgeFrames(frames));
  const last = new Map(), back = [];
  for (const f of frames) for (const p of f.pages) { if (p.gen < (last.get(p.n) ?? 0)) back.push({ t: f.t, n: p.n, from: last.get(p.n), to: p.gen }); else last.set(p.n, p.gen); }
  hit('an older build shown after a newer one', back, (b) => b);
  if (!sc.scrolls) hit('the pages scrolled', frames.filter((f, i) => i && f.scroll !== frames[i - 1].scroll), (f) => ({ to: f.scroll, from: frames[frames.indexOf(f) - 1].scroll }));
  const shown = (f, c) => f.pages.reduce((s, p) => s + (p.layers[c]?.[1] ?? 0), 0), dimmest = (f, c) => Math.min(1, ...f.pages.filter((p) => p.layers[c]).map((p) => p.layers[c][2]));
  const first = frames[0], end = frames.at(-1), classes = Object.keys(Object.assign({}, ...first.pages.map((p) => p.layers))).filter((c) => shown(first, c) && shown(end, c));
  for (const c of classes) {
    hit(`layer ${c} gone`, noticed(frames, (f) => !shown(f, c)), () => ({ before: shown(first, c), after: shown(end, c) }));
    hit(`layer ${c} dimmed`, noticed(frames, (f) => shown(f, c) > 0 && dimmest(f, c) < 0.99), (f) => ({ opacity: dimmest(f, c) }));
  }
  for (const c of sc.layerClasses ?? []) {
    if (classes.includes(c)) continue;
    const at = frames.find((f) => shown(f, c));
    const when = at ? `first at ${Math.round(at.t - first.t)} ms` : 'never';
    fails.push(`layer ${c} not shown ${shown(first, c) ? 'after' : 'before'} the typing (${when})`);
  }
  if (sc.onWords) hit('a tint on no word', noticed(frames, (f) => f.pages.some((p) => p.off?.length)), (f) => f.pages.filter((p) => p.off?.length).map((p) => [p.n, p.gen, p.off]));
  const boxes = new Set(frames.map((f) => f.box)), els = new Map();
  for (const f of frames) for (const p of f.pages) (els.get(p.n) ?? els.set(p.n, new Set()).get(p.n)).add(p.el);
  const remade = [...els].filter(([, s]) => s.size > 1).map(([n, s]) => `page ${n}: ${s.size} elements`);
  if (boxes.size > 1 || remade.length) fails.push(`the pages were made anew (${boxes.size} page lists; ${remade.join(', ') || 'no page twice'})`);
  return fails;
}

export async function swap(p, sc) {
  const res = { name: sc.name, kind: 'swap', fails: [], perf: [], info: {} }, d = p.drv;
  await load(p, { example: sc.example, source: sc.source, settle: true, word: sc.word });
  if (sc.via !== 'pdf') await d.act({ toggle: { sel: '#pdf-type', want: false } });
  if (sc.follow === false) await d.act({ toggle: { sel: '#pdf-follow', want: false } });
  for (const k of await p.eval(`[...document.querySelectorAll('#pdf-layer-list input[data-layer]')].map((i) => i.dataset.layer)`)) await d.act({ check: { sel: `#pdf-layer-${k}` }, want: (sc.layers ?? []).includes(k) });
  if (!await settled(p)) throw new Error('the page never settled before the typing');
  await d.until('oneBuild', 30000);
  await rest(p, 1500);
  if (sc.via === 'pdf') {
    const b = await d.word({ ...sc.word, scroll: [80, 200] });
    if (!b) throw new Error(`no word ${J(sc.word)}`);
    await p.mouse(b[2] - 0.5, (b[1] + b[3]) / 2);
    if (!await d.until('caret', 20000)) throw new Error('click: no caret');
    await rest(p);
  } else {
    const at = await d.point({ src: sc.at, k: sc.k ?? sc.at.length });
    if (!at) throw new Error(`no ${J(sc.at)} in the editor`);
    await p.mouse(...at);
    await d.act({ caret: { src: sc.at, k: sc.k ?? sc.at.length } });
    await rest(p);
  }
  // a page scrolled to after the caret is placed (the pages follow the editor's cursor when it moves)
  if (sc.scrollTo) { await p.eval(`document.querySelector('#play-pdf .pdf-page[data-page="${sc.scrollTo}"]').scrollIntoView({ block: 'start' })`); await rest(p); }
  await p.eval(PROBE);
  await p.eval(SAMPLER);
  const GEN = `Math.max(0, ...[...document.querySelectorAll('#play-pdf .pdf-page img')].map((i) => i.__build?.gen ?? 0))`;
  const gen0 = await p.eval(GEN);
  let mark = gen0, waited = false;
  const dump = process.env.E2E_DUMPFRAMES ? join(ctx.out, `${sc.name}-frames`) : null;
  let shots = 0, shooting = !!dump;
  if (dump) mkdirSync(dump, { recursive: true });
  const t0 = Date.now();
  const film = dump ? (async () => { while (shooting) { const t = Date.now(); await p.shot(join(`${sc.name}-frames`, `${String(shots++).padStart(4, '0')}-${String(t - t0).padStart(6, '0')}.png`)).catch(() => {}); await pace(Math.max(0, 100 - (Date.now() - t))); } })() : null;
  await p.eval('self.__swap.on = true');
  await p.eval('satexFrames()');
  let seed = 4711;
  const rand = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648, [lo, hi] = sc.ms ?? [60, 160];
  for (const k of sc.keys) {
    if (k === 'Pause') { await still(p, 0, sc.pauseMs ?? 1500); continue; }
    // `Landed`: the keys rest until a build newer than the last one waited for is shown (a page typed on keeps its older
    // image, and keys that never rest see the last build only). `Build`: one is under way, the one before shown
    if (k === 'Landed' || k === 'Build') {
      if ((k === 'Landed' || waited) && !await p.until(`${GEN} > ${mark}`, 60000)) res.fails.push('setup: no build shown between the bursts');
      if (k === 'Build') await p.until(`!!document.querySelector('#play-pdf.pdf-running')`, waited ? 3000 : 20000);
      [mark, waited] = [await p.eval(GEN), true];
      continue;
    }
    // `Hold`: builds are asked for and none runs. `Half`: one of the text so far does, and lands with an error while the
    // next one, of what is typed after it, is held: no page may show it. `Free`: they run again
    if (k === 'Hold') { await p.eval(HOLD_BUILDS); continue; }
    if (k === 'Free') { await p.eval('self.__releaseBuilds()'); continue; }
    if (k === 'Half') {
      // one asked for after the first of its keys runs, and the next is of them all (`sc.half`)
      if (!await p.until(`self.__heldOf(${J(sc.half)}) || (self.__releaseBuilds(true, 1), false)`, 60000)) res.fails.push('setup: no build of the text so far');
      continue;
    }
    if (k === 'Landing') {
      await p.eval('self.__releaseBuilds(true, 1)');
      if (!await p.until('self.__releaseBuilds(true, 0) > 0', 60000)) res.fails.push('setup: no next build was asked for');
      if (!await p.until('satexHealth().pdf?.failed', 60000)) res.fails.push('setup: the build of the half-typed text ended without an error');
      await still(p, 0, 2500);
      if (await p.eval(FAILED)) res.fails.push('the page typed on shows the failed build of the half-typed text');
      continue;
    }
    // `Lost`: no build's PDF can be fetched. `Found`: one landed so, and from here on they can again
    if (k === 'Lost') { await p.block(LOST); continue; }
    if (k === 'Found') {
      if (!await p.until(`document.querySelector('#play-pdf').textContent.includes('did not open')`, 60000)) res.fails.push('setup: no build landed without its PDF');
      await p.unblock(LOST);
      continue;
    }
    for (const ch of /^(Enter|Backspace)$/.test(k) ? [k] : [...k]) { await p.key(ch); await pace(lo + rand() * (hi - lo)); }
  }
  const done = await settled(p, 120000) && await d.until(['built', 'oneBuild'], 60000);
  await still(p, 1200);
  await p.eval('self.__swap.on = false');
  shooting = false;
  await film;
  const frames = await p.eval('self.__swap.frames');
  if (dump) writeFileSync(join(dump, 'frames.json'), J(frames));
  if (!done) res.fails.push('the last build never landed');
  if (!frames.length) { res.fails.push('no frame sampled'); return res; }
  const gens = [...new Set(frames.flatMap((f) => f.pages.map((q) => q.gen)))].sort((a, b) => a - b);
  res.info = { frames: frames.length, ms: Math.round(frames.at(-1).t - frames[0].t), builds: gens, shots };
  const landed = gens.filter((g) => g > gen0).length;
  if (landed < (sc.minBuilds ?? 1)) res.fails.push(`${landed} builds landed while typing, want ${sc.minBuilds ?? 1}`);
  res.fails.push(...judge(frames, sc));
  if (res.fails.length) res.shot = await p.shot(`${sc.name}.png`).catch(() => undefined);
  return res;
}
