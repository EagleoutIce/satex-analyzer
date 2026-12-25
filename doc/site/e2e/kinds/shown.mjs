// What typing shows is what the build shows: at each place the words of the typing preview (playground.js
// `satexPdfShown`) are held against the words of the build that lands, by position. One table per scenario
// (`shown-<name>.md` beside the results): per step the farthest typed word and the farthest word of the page, in bp,
// right after the last key and right before the landing. Where no preview is drawn (the text is the one the page was
// built from again) the page as it stands at the last key is held against the build: a stale page fails.
// Scenario fields: `source`, `places`: [{ place, word (a word target of probe.js), steps: [keys, …], at }], `max` the
// bound in bp. A step's keys are typed as a burst; the next step starts once its build landed.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { sleep } from '../lib.mjs';
import { ctx, load, wordAt, keysOf } from '../engine.mjs';

const J = JSON.stringify;
/** Pieces of one word (a hyphenation part, letters typed into it) as one: they touch on one row. */
function joined(ws) {
  const out = [];
  for (const w of [...ws].sort((a, b) => a[0] - b[0] || (Math.abs(a[4] - b[4]) < 3 ? a[1] - b[1] : a[4] - b[4]))) {
    const p = out.at(-1), t = w[5].normalize('NFKC');
    if (p && p[0] === w[0] && Math.abs(p[4] - w[4]) < 3 && Math.abs(w[1] - p[3]) < 0.8) out[out.length - 1] = [p[0], p[1], p[2], w[3], p[4], p[5] + t];
    else out.push([...w.slice(0, 5), t]);
  }
  return out;
}
/** Each word shown with the built word spelled alike nearest to it, `[text, dx, dy]`; those without one apart. */
export function distances(shown, built) {
  const A = joined(shown), B = joined(built), pairs = [], used = new Set(), done = new Set(), far = (a, b) => Math.abs(a[0] - b[0]) * 1000 + Math.abs(a[1] - b[1]) + Math.abs(a[4] - b[4]);
  // text typed over a space is drawn as one piece: held against the built words it spells
  for (const a of A.filter((q) => /\s/.test(q[5]))) {
    const t = a[5].trim().split(/\s+/), i = B.map((_, i) => i).filter((i) => t.every((x, j) => B[i + j]?.[5] === x)).sort((x, y) => far(a, B[x]) - far(a, B[y]))[0];
    if (i != null) B.splice(i, t.length, [...B[i].slice(0, 3), B[i + t.length - 1][3], B[i][4], a[5]]);
  }
  const by = Map.groupBy(B, (b) => b[5]);
  for (const a of A) for (const b of by.get(a[5]) ?? []) pairs.push([far(a, b), a, b]);
  const at = [];
  for (const [, a, b] of pairs.sort((x, y) => x[0] - y[0])) if (!done.has(a) && !used.has(b)) { done.add(a); used.add(b); at.push([a[5], b[0] === a[0] ? b[1] - a[1] : 999, b[4] - a[4]]); }
  return { at, lost: A.filter((a) => !done.has(a)).map((a) => a[5]), new: B.filter((b) => !used.has(b)).map((b) => b[5]) };
}
const worst = (at) => at.reduce((m, q) => (Math.hypot(q[1], q[2]) > Math.hypot(m[1], m[2]) ? q : m), ['', 0, 0]);
const say = ([t, x, y]) => `${Math.hypot(x, y).toFixed(1)}${Math.hypot(x, y) > 0.05 ? ` (${t} ${x.toFixed(1)}, ${y.toFixed(1)})` : ''}`;

export async function shown(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} }, rows = [];
  await load(p, { ...sc, settle: true });
  for (const pl of sc.places) {
    const w = await wordAt(p, typeof pl.word === 'string' ? { word: pl.word } : pl.word);
    if (!w) { res.fails.push(`setup: ${pl.place}: no page word ${J(pl.word)}`); continue; }
    await p.key('Escape');
    await p.mouse(w[2] - 0.6 * w[6], (w[1] + w[3]) / 2);
    if (!await p.until('satexPdfCaret()', 4000)) { res.fails.push(`setup: ${pl.place}: no caret`); continue; }
    await sleep(400);
    for (const [n, keys] of pl.steps.entries()) {
      const name = `${pl.place}${n ? ` / ${n + 1}` : ''}`, typed = keysOf([keys].flat());
      await p.drv.act({ mark: 'builds' });
      await p.eval(`(() => { const S = self.__shown = { on: true, snaps: [], keys: 0 };
        const tick = () => { if (!S.on || S !== self.__shown) return; requestAnimationFrame(tick);
          if (!S.keys || !document.querySelector('#play-pdf .pdf-echo')) return;
          const ws = satexPdfShown(), key = JSON.stringify(ws), text = satexHealth().text;
          if (S.snaps.at(-1)?.key !== key) S.snaps.push({ key, ws, text, ms: performance.now() - S.keys }); else S.snaps.at(-1).text = text; };
        requestAnimationFrame(tick); })()`);
      for (const k of typed) { await p.key(k); await sleep(12); }
      // (`bare`: the page as it stands at the last key, what a person sees where no preview is drawn)
      await p.eval(`(() => { const S = self.__shown; S.keys = performance.now(); S.bare = { ws: satexPdfShown(), ms: 0 }; return 0; })()`);
      // the build of the text as typed, the preview gone
      const ok = await p.drv.until(['newBuild', 'built', { not: 'echo' }, { health: { due: false } }], 40000, 500);
      const got = await p.eval(`(() => { const S = self.__shown; S.on = false; const t = satexHealth().text; const seen = S.snaps.filter((q) => q.text === t).map(({ ws, ms }) => ({ ws, ms })); return { snaps: seen.length ? seen : [S.bare], drawn: seen.length, built: satexPdfWords() }; })()`);
      if (!ok) { res.fails.push(`${name}: the build did not land`); rows.push([name, 'no build', '', '', '']); continue; }
      if (!got.snaps.at(-1).ws.length || !got.built.length) { res.fails.push(`${name}: no word shown or built to compare`); continue; }
      const mine = typed.filter((k) => k.length === 1).join('').split(/\s+/).filter((t) => t.length > 2);
      const of = (q) => { const d = distances(q.ws, got.built); return { typed: worst(d.at.filter(([t]) => mine.some((m) => t.includes(m)))), page: worst(d.at), lost: d.lost, news: d.new }; };
      const first = of(got.snaps[0]), last = of(got.snaps.at(-1)), max = Math.max(...[last.typed, last.page].map(([, x, y]) => Math.hypot(x, y)));
      rows.push([name, say(first.typed), say(last.typed), say(last.page), last.lost.slice(0, 4).join(' ') + (last.lost.length || last.news.length ? ` / ${last.news.slice(0, 4).join(' ')}` : ''), got.drawn]);
      if (process.env.E2E_DUMPFRAMES) writeFileSync(join(ctx.out, `${sc.name}-${rows.length}.json`), J(got));
      if (max > (pl.max ?? sc.max ?? 1.5) || last.lost.length) res.fails.push(`${name}: shown ${say(last.page)} bp off the build${last.lost.length ? `, ${J(last.lost.slice(0, 5))} not in it (it has ${J(last.news.slice(0, 5))})` : ''}`);
    }
  }
  const table = ['| place | typed, after the key | typed, before the landing | page, before the landing | shown only / built only | layouts |', '|---|---|---|---|---|---|', ...rows.map((r) => `| ${r.join(' | ')} |`)].join('\n');
  writeFileSync(join(ctx.out, `shown-${sc.name}.md`), table + '\n');
  console.log(table);
  return res;
}
