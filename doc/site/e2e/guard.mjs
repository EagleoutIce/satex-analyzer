// What ends a scenario early, so that no run waits for a page that will never answer: a stopped analyzer, a
// crashed tab, and a limit on the scenario as a whole (a frozen page answers no command, and no command has a time limit).
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

/** Writes `file`, its folder made first: a run keeps files in folders no build made. */
export const keep = (file, text) => { mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, text); };

/** `p`'s value, or undefined once `ms` passed: for what asks a page that may be frozen. */
export const soon = (p, ms = 15000) => Promise.race([Promise.resolve(p).catch(() => undefined), new Promise((ok) => setTimeout(ok, ms))]);

/** Throws when the page `p` has recorded a stop of the analyzer. */
async function analyzerUp(p) {
  const at = await p.eval(`(() => { const c = self.satexCrashes?.().at(-1); return c ? { why: c.why, detail: c.detail, file: c.file, n: self.satexCrashes().length, status: document.querySelector('#play-status')?.textContent.slice(0, 120) } : null; })()`).catch(() => null);
  if (at) throw new Error(`the analyzer stopped ${at.n}x (${at.why}) on ${at.file}, status "${at.status}"${at.detail ? `: ${at.detail.slice(0, 400)}` : ''}`);
}

/** `play(watch)`'s result; `watch(p)` names a page it opened, `p.at` what it is at (said when the time is up). Rejects about a second after the analyzer stops on one of them
 * (unless `stops`: the scenario stops it itself), and after `limit` ms with `hung` set, and at once when a tab
 * crashes, with `dead` set: such a page is asked nothing more. */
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
