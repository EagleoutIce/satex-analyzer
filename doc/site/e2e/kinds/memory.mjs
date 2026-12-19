// The tab's memory: a small document with a tree analyzed and built, the common packages loaded behind it, then at rest.
// `rss`: the resident MiB of the page's process (its workers live in it) that fail it, `seen` the most it took.
// Pins the tab of 3 to 4 GB on a ten-line article: each worker and each analyzer run held a copy of the TeX tree.
import { execFileSync } from 'node:child_process';
import { ctx, setText, settled } from '../engine.mjs';

const rssOf = (pid) => { try { return +execFileSync('ps', ['-o', 'rss=', '-p', String(pid)], { encoding: 'utf8' }) / 1024; } catch { return 0; } };
/** The largest renderer: this scenario's page, the only one that runs an analyzer. */
const tab = async () => Math.max(...(await ctx.cdp.send('SystemInfo.getProcessInfo')).processInfo.filter((x) => x.type === 'renderer').map((x) => rssOf(x.id)));

export async function memory(p, sc) {
  const res = { name: sc.name, kind: 'memory', fails: [], perf: [], info: {} }, d = p.drv;
  await d.act({ press: { sel: '[data-example="hello.tex"]' } });
  await d.until([{ health: { example: 'hello.tex', file: 'hello.tex' } }], 20000);
  await setText(p, sc.source);
  if (!await settled(p)) throw new Error('the first run never ended');
  await d.act({ press: { sel: '.side-tabs [data-panel=play-pdf]' } });
  await d.act({ press: { sel: '#pdf-compile' } });
  // the last of the common packages is in, and nothing runs
  let seen = 0;
  const t0 = Date.now();
  for (let last = null, same = 0; same < 10; ) {
    if (Date.now() - t0 > 180000) throw new Error('the background loads never ended');
    const now = await p.eval(`new Promise((ok) => setTimeout(() => { const h = satexHealth(), s = document.querySelector('#play-status'); ok(h.busy || h.running || h.pending || h.waiting.length || /ahead/.test(s.textContent) ? null : s.dataset.packages); }, 300))`);
    same = now !== null && now === last ? same + 1 : 0;
    last = now;
    seen = Math.max(seen, await tab());
  }
  const rest = await tab();
  Object.assign(res.info, { rest: Math.round(rest), seen: Math.round(seen) });
  console.log(`  ${sc.name}: ${res.info.rest} MiB at rest, ${res.info.seen} at most`);
  if (rest > sc.rss) res.fails.push(`the tab holds ${res.info.rest} MiB at rest, over ${sc.rss}`);
  return res;
}
