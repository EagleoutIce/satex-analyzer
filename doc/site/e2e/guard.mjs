import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

export const keep = (file, text) => { mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, text); };

export const soon = (p, ms = 15000) => Promise.race([Promise.resolve(p).catch(() => undefined), new Promise((ok) => setTimeout(ok, ms))]);

async function analyzerUp(p) {
  const at = await p.eval(`(() => { const c = self.satexCrashes?.().at(-1); return c ? { why: c.why, detail: c.detail, file: c.file, n: self.satexCrashes().length, status: document.querySelector('#play-status')?.textContent.slice(0, 120) } : null; })()`).catch(() => null);
  if (at) throw new Error(`the analyzer stopped ${at.n}x (${at.why}) on ${at.file}, status "${at.status}"${at.detail ? `: ${at.detail.slice(0, 400)}` : ''}`);
}

export async function guarded(play, { limit, stops = false }) {
  const pages = [];
  let poll, end, over = false;
  const up = async () => { for (const p of pages) await analyzerUp(p); };
  const late = new Promise((_, bad) => { end = setTimeout(() => bad(Object.assign(new Error(`no end after ${limit / 1000} s${pages.at(-1)?.at ? ` (${pages.at(-1).at})` : ''}: the page or the browser hangs, the run ends here`), { hung: true })), limit); });
  const stopped = new Promise((_, bad) => {
    const ask = () => up().then(() => { if (!over) poll = setTimeout(ask, 1000); }, bad);
    if (!stops) poll = setTimeout(ask, 1000);
  });
  let gone;
  const dead = new Promise((_, bad) => { gone = bad; });
  const played = play((p) => { pages.push(p); p.crashed.catch(gone); });
  for (const p of [late, stopped, dead, played]) p.catch(() => {});
  try {
    const r = await Promise.race([played, stopped, dead, late]);
    await Promise.race([stops ? null : up(), dead, late]);
    return r;
  } finally { over = true; clearTimeout(poll); clearTimeout(end); }
}
