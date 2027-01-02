import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { ctx, load, wordAt, keysOf, pace } from '../engine.mjs';
import { HOLD_BUILDS } from '../lib.mjs';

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
export function distances(shown, built) {
  const A = joined(shown), B = joined(built), pairs = [], used = new Set(), done = new Set(), far = (a, b) => Math.abs(a[0] - b[0]) * 1000 + Math.abs(a[1] - b[1]) + Math.abs(a[4] - b[4]);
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
    // the word's place is read once nothing moves any more: the click is meant for it
    await p.key('Escape');
    await p.drv.rest();
    const w = await wordAt(p, typeof pl.word === 'string' ? { word: pl.word } : pl.word);
    if (!w) { res.fails.push(`setup: ${pl.place}: no page word ${J(pl.word)}`); continue; }
    await p.mouse(w[2] - 0.6 * w[6], (w[1] + w[3]) / 2);
    if (!await p.until('satexPdfCaret()', 4000)) { res.fails.push(`setup: ${pl.place}: no caret`); continue; }
    await p.drv.rest();
    (res.info.clicks ??= []).push([w, await wordAt(p, typeof pl.word === 'string' ? { word: pl.word } : pl.word), await p.eval('satexPdfCaret()')]);
    for (const [n, keys] of pl.steps.entries()) {
      const name = `${pl.place}${n ? ` / ${n + 1}` : ''}`, typed = keysOf([keys].flat());
      await p.drv.act({ mark: 'builds' });
      await p.eval(`(() => { const S = self.__shown = { on: true, snaps: [], keys: 0 };
        const tick = () => { if (!S.on || S !== self.__shown) return; requestAnimationFrame(tick);
          if (!S.keys || !document.querySelector('#play-pdf .pdf-echo')) return;
          // (a page drawn from this text's build is no preview: held apart, or the build would be compared with itself)
          const text = satexHealth().text, landed = [...document.querySelectorAll('#play-pdf .pdf-page:has(.pdf-echo) img')].some((i) => i.__build?.text === text);
          const ws = satexPdfShown(), key = landed + JSON.stringify(ws);
          if (S.snaps.at(-1)?.key !== key) S.snaps.push({ key, ws, text, landed, ms: performance.now() - S.keys }); else S.snaps.at(-1).text = text; };
        requestAnimationFrame(tick); })()`);
      // (`half`: the build of the text without the last keys lands after them, whatever the machine's speed: what comes
      // before them is one edit, so the one build asked for meanwhile is of exactly that text)
      if (pl.half) {
        await p.eval(`self.__before = satexHealth().text; ${HOLD_BUILDS}`);
        await p.s('Input.insertText', { text: typed.splice(0, typed.length - pl.half).join('') });
        if (!await p.until('self.__releaseBuilds(true, 0) > 0', 30000)) throw new Error('no build of the text so far');
      }
      for (const k of typed) { await p.key(k); await pace(12); }
      // (`bare`: the page as it stands at the last key, what a person sees where no preview is drawn)
      await p.eval(`(() => { const S = self.__shown; S.keys = performance.now(); S.bare = { ws: satexPdfShown(), ms: 0 }; return 0; })()`);
      if (pl.half) {
        await p.eval('self.__releaseBuilds(true, 1)');
        if (!await p.until(`[...document.querySelectorAll('#play-pdf .pdf-page img')].some((i) => i.__build && i.__build.text !== self.__before)`, 20000)) throw new Error('the build of the text so far did not land');
        // (not at rest: the build of the whole text is still kept back)
        await pace(200);
        await p.eval('self.__releaseBuilds()');
      }
      // (of this text: the step before's build may land after its first key)
      const ok = await p.until(`((t) => [...document.querySelectorAll('#play-pdf .pdf-page img')].some((i) => i.__build?.text === t))(satexHealth().text)`, 40000)
        && await p.drv.until(['newBuild', 'built', { not: 'echo' }, { health: { due: false } }], 40000, 500);
      const got = await p.eval(`(() => { const S = self.__shown; S.on = false; const t = satexHealth().text; const of = (landed) => S.snaps.filter((q) => q.text === t && q.landed === landed).map(({ ws, ms }) => ({ ws, ms })), seen = of(false); return { snaps: seen.length ? seen : [S.bare], drawn: seen.length, over: of(true), built: satexPdfWords() }; })()`);
      if (!ok) { res.fails.push(`${name}: the build did not land`); rows.push([name, 'no build', '', '', '']); continue; }
      if (!got.snaps.at(-1).ws.length || !got.built.length) { res.fails.push(`${name}: no word shown or built to compare`); continue; }
      const mine = keysOf([keys].flat()).filter((k) => k.length === 1).join('').split(/\s+/).filter((t) => t.length > 2);
      const of = (q) => { const d = distances(q.ws, got.built); return { typed: worst(d.at.filter(([t]) => mine.some((m) => t.includes(m)))), page: worst(d.at), lost: d.lost, news: d.new }; };
      // a preview left on the landed page: every frame of it is the build's page
      const left = got.over.map(of).find((q) => Math.hypot(q.page[1], q.page[2]) > (pl.max ?? sc.max ?? 1.5) || q.lost.length);
      if (left) res.fails.push(`${name}: a preview stays over the landed page, ${say(left.page)} bp off it${left.lost.length ? `, ${J(left.lost.slice(0, 5))} not in it` : ''}`);
      const first = of(got.snaps[0]), last = of(got.snaps.at(-1));
      // (`atKey`: the preview at the last key is judged too, before a later build of the typing can put it right)
      const judged = [last.typed, last.page, ...(pl.atKey ? [first.typed] : [])], max = Math.max(...judged.map(([, x, y]) => Math.hypot(x, y)));
      rows.push([name, say(first.typed), say(last.typed), say(last.page), last.lost.slice(0, 4).join(' ') + (last.lost.length || last.news.length ? ` / ${last.news.slice(0, 4).join(' ')}` : ''), got.drawn]);
      const red = max > (pl.max ?? sc.max ?? 1.5) || last.lost.length > 0;
      // What a red step drew is kept: a later round writes over the others.
      if (red || process.env.E2E_DUMPFRAMES) writeFileSync(join(ctx.out, `${sc.name}-${rows.length}${red ? '-red' : ''}.json`), J(got));
      if (red) res.fails.push(`${name}: shown ${say(pl.atKey ? worst(judged) : last.page)} bp off the build${last.lost.length ? `, ${J(last.lost.slice(0, 5))} not in it (it has ${J(last.news.slice(0, 5))})` : ''}`);
    }
  }
  const table = ['| place | typed, after the key | typed, before the landing | page, before the landing | shown only / built only | layouts |', '|---|---|---|---|---|---|', ...rows.map((r) => `| ${r.join(' | ')} |`)].join('\n');
  writeFileSync(join(ctx.out, `shown-${sc.name}.md`), table + '\n');
  console.log(table);
  return res;
}
