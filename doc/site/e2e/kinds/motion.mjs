// What a person sees while the pages move under an edit (scenarios/motion.mjs): every animation frame judged by
// kinds/frames.mjs, and at the end the scenario's own asserts.
// Fields: `source` (the root's text, `example` its file), `scrollTo` (a page brought into view), `word` (a page word
// target, clicked at its end at once) or `at` (the editor's caret, after this text), `unread` (no wait for the
// analysis before the click), `keys` typed one by one (`Enter` a key), `ms` between them, `edit`
// (`[from, to]` then replaced in the editor while the page keeps its caret).
// Asserts: `has` (regex on the root's text), `still` (the pages' scroll keeps its place), `keeps` (a page word the echo
// never reaches), `drawnMs` (the page `scrollTo` is drawn within this after the click), `row` (`[typed, word]`: the
// echo's text `typed` shows in some frame, always below the page word `word`), `never` (a regex no echo's text ever shows).
import { sleep } from '../lib.mjs';
import { load, settled } from '../engine.mjs';
import { PROBE, judgeFrames } from './frames.mjs';

const J = JSON.stringify;
const SAMPLER = `(() => { const M = self.__motion = { on: true, frames: [] };
  const tick = () => { if (!M.on) return;
    const sc = document.querySelector('#play-pdf .pdf-pages'), view = sc.getBoundingClientRect();
    const pages = [...sc.querySelectorAll('.pdf-page')].filter((e) => { const r = e.getBoundingClientRect(); return r.bottom > view.top + 8 && r.top < view.bottom - 8; }).map(self.__frame.page);
    const { texts, papers } = self.__frame.echoes();
    M.frames.push({ t: performance.now(), pages, over: self.__frame.overlaps(), texts, papers, scroll: Math.round(sc.scrollTop) });
    requestAnimationFrame(tick); };
  requestAnimationFrame(tick); })()`;

export async function motion(p, sc) {
  const res = { name: sc.name, kind: 'motion', fails: [], perf: [], info: {} }, d = p.drv;
  await load(p, { example: sc.example ?? 'hello.tex', source: sc.source, settle: !sc.unread });
  // `unread`: the click goes as soon as the pages show, while the analysis is still reading the document
  if (!sc.unread && !await settled(p)) throw new Error('the page never settled');
  await sleep(sc.unread ? 0 : 1000);
  if (sc.scrollTo) await p.eval(`document.querySelector('#play-pdf .pdf-page[data-page="${sc.scrollTo}"]').scrollIntoView({ block: 'start' })`);
  const keeps = sc.keeps && await d.word({ word: sc.keeps }), under = sc.row && await d.word({ word: sc.row[1] });
  const b = sc.word ? await d.word({ ...sc.word, scroll: [80, 200] }) : await d.point({ src: sc.at, k: sc.at.length });
  if (!b) throw new Error(`no ${J(sc.word ?? sc.at)}`);
  await p.eval(PROBE);
  await p.eval(SAMPLER);
  const t0 = await p.eval('performance.now()');
  await p.mouse(...(sc.word ? [b[2] - 0.5, (b[1] + b[3]) / 2] : b));
  // the caret where the analysis has read the line; a stale text's keys go at once
  if (sc.word && !sc.unread && !sc.scrollTo) await d.until('caret', 20000);
  for (const k of sc.keys) for (const ch of k === 'Enter' ? [k] : [...k]) { await p.key(ch); await sleep(sc.ms ?? 90); }
  if (sc.edit) { await sleep(500); await d.act({ replace: sc.edit }); }
  const done = await settled(p, 180000) && await d.until(['built', 'oneBuild'], 60000);
  await sleep(1200);
  await p.eval('self.__motion.on = false');
  const frames = await p.eval('self.__motion.frames'), text = await p.eval('satexHealth().text');
  if (!done) res.fails.push('never at rest after the keys');
  res.info = { frames: frames.length };
  // a page scrolled to is blank until its first draw: judged by `drawnMs`, the other checks from then on
  const at = sc.scrollTo ? frames.findIndex((f) => f.pages.length && f.pages.every((q) => q.drawn)) : 0;
  if (at < 0) res.fails.push('the page scrolled to was never drawn');
  else res.fails.push(...judgeFrames(frames.slice(at)));
  if (sc.drawnMs && at >= 0 && frames[at].t - t0 > sc.drawnMs) res.fails.push(`page ${sc.scrollTo} drawn ${Math.round(frames[at].t - t0)} ms after the click, want ${sc.drawnMs}`);
  if (sc.has && !new RegExp(sc.has).test(text)) res.fails.push(`the text lacks /${sc.has}/: ${J(text.slice(0, 400))}`);
  if (under) {
    const typed = frames.flatMap((f) => f.texts.filter(([t]) => t.includes(sc.row[0])));
    if (!typed.length) res.fails.push(`${J(sc.row[0])} never shown before the build landed`);
    else if (typed.some(([, r]) => (r[1] + r[3]) / 2 < under[3])) res.fails.push(`${J(sc.row[0])} shown beside ${J(sc.row[1])}, not below it: ${J(typed[0][1].map(Math.round))} vs ${J(under.slice(0, 4).map(Math.round))}`);
  }
  if (sc.still && frames.some((f) => f.scroll !== frames[0].scroll)) res.fails.push(`the pages scrolled from ${frames[0].scroll} to ${frames.find((f) => f.scroll !== frames[0].scroll).scroll}`);
  if (keeps) {
    const over = frames.filter((f) => f.papers.some((r) => r[0] < keeps[2] && r[2] > keeps[0] && r[1] < keeps[3] && r[3] > keeps[1]));
    if (over.length) res.fails.push(`the echo's paper over ${J(sc.keeps)} in ${over.length} of ${frames.length} frames`);
  }
  const raw = sc.never && frames.flatMap((f) => f.texts).find(([t]) => new RegExp(sc.never).test(t));
  if (raw) res.fails.push(`an echo shows ${J(raw[0])}`);
  if (res.fails.length) res.shot = await p.shot(`${sc.name}.png`).catch(() => undefined);
  return res;
}
