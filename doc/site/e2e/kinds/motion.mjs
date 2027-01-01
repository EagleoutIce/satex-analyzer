import { load, pace, quietFor, rest, settled } from '../engine.mjs';
import { PROBE, judgeFrames, noticed } from './frames.mjs';

const J = JSON.stringify;

/** The first place a typed text stays above `floor`, where it belongs below. */
export function beside(frames, typed, floor) {
  const high = ([t, r]) => t.includes(typed) && (r[1] + r[3]) / 2 < floor;
  return noticed(frames, (f) => f.texts.some(high))[0]?.texts.find(high)[1];
}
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
  if (!sc.unread) await rest(p);
  const keeps = sc.keeps && await d.word({ word: sc.keeps }), under = sc.row && await d.word({ word: sc.row[1] });
  const b = sc.word ? await d.word({ ...sc.word, scroll: [80, 200] }) : await d.point({ src: sc.at, k: sc.at.length });
  if (!b) throw new Error(`no ${J(sc.word ?? sc.at)}`);
  await p.eval(PROBE);
  await p.eval(SAMPLER);
  await p.mouse(...(sc.word ? [b[2] - 0.5, (b[1] + b[3]) / 2] : b));
  if (sc.word && !sc.unread) await d.until('caret', 20000);
  for (const k of sc.keys) for (const ch of k === 'Enter' ? [k] : [...k]) { await p.key(ch); await pace(sc.ms ?? 90); }
  if (sc.edit) { await rest(p); await d.act({ replace: sc.edit }); }
  const done = await settled(p, 180000) && await d.until(['built', 'oneBuild'], 60000);
  const text = await p.eval('satexHealth().text');
  // the frames go on being sampled: nothing may still change
  await quietFor(p, 1200, 'the text changed after rest', `satexHealth().text !== ${JSON.stringify(text)}`);
  await p.eval('self.__motion.on = false');
  const frames = await p.eval('self.__motion.frames');
  if (!done) res.fails.push('never at rest after the keys');
  res.info = { frames: frames.length };
  res.fails.push(...judgeFrames(frames));
  if (sc.has && !new RegExp(sc.has).test(text)) res.fails.push(`the text lacks /${sc.has}/: ${J(text.slice(0, 400))}`);
  if (under) {
    const typed = frames.flatMap((f) => f.texts.filter(([t]) => t.includes(sc.row[0])));
    if (!typed.length) res.fails.push(`${J(sc.row[0])} never shown before the build landed`);
    const high = beside(frames, sc.row[0], under[3]);
    if (high) res.fails.push(`${J(sc.row[0])} shown beside ${J(sc.row[1])}, not below it: ${J(high.map(Math.round))} vs ${J(under.slice(0, 4).map(Math.round))}`);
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
