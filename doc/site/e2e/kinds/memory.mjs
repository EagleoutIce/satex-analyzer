// The tab's memory: a small document with a tree analyzed and built, the common packages loaded behind it, then at rest.
// `rss`: the resident MiB of the page's process (its workers live in it) that fail it, `seen` the most it took.
// Pins the tab of 3 to 4 GB on a ten-line article: each worker and each analyzer run held a copy of the TeX tree.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { ctx, setText, settled } from '../engine.mjs';

const rssOf = (pid) => { try { return +execFileSync('ps', ['-o', 'rss=', '-p', String(pid)], { encoding: 'utf8' }) / 1024; } catch { return 0; } };
/** The largest renderer: this scenario's page, the only one that runs an analyzer. Its process id and MiB. */
const tab = async () => (await ctx.cdp.send('SystemInfo.getProcessInfo')).processInfo.filter((x) => x.type === 'renderer')
  .map((x) => ({ pid: x.id, rss: rssOf(x.id) })).reduce((a, b) => b.rss > a.rss ? b : a);
/** The resident MiB of a process by kind of mapping, as Linux names them: `v8-sandbox` holds wasm memories and array
 * buffers, `v8` the JS heaps and code, `partition_alloc` the browser's own objects (DOM, canvases, strings). */
function mappings(pid) {
  const sum = {};
  let kind = 'other';
  for (const line of readFileSync(`/proc/${pid}/smaps`, 'utf8').split('\n')) {
    if (/^[0-9a-f]+-/.test(line)) kind = /\[anon:(v8-sandbox|v8|partition_alloc)\]/.exec(line)?.[1] ?? 'other';
    else if (line.startsWith('Rss:')) sum[kind] = (sum[kind] ?? 0) + parseInt(line.slice(4)) / 1024;
  }
  return Object.entries(sum).map(([k, mib]) => `${k} ${Math.round(mib)}`).join(', ');
}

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
    seen = Math.max(seen, (await tab()).rss);
  }
  const { pid, rss: rest } = await tab(), kinds = mappings(pid);
  // what the figure is made of, for a run that fails where no one can look: after a collection, so garbage shows too
  const MiB = (bytes) => Math.round(bytes / 2 ** 20);
  const realms = (await p.heaps()).map((h) => `${MiB(h.js)}+${MiB(h.buffers)}`).join(', ');
  const wasm = await p.eval('satexHealth().heap');
  Object.assign(res.info, { wasm: `analyzer ${MiB(wasm.analyzer)}, TeX ${MiB(wasm.tex)}`, rest: Math.round(rest), seen: Math.round(seen), collected: Math.round((await tab()).rss), kinds, realms, cores: availableParallelism() });
  console.log(`  ${sc.name}: ${res.info.rest} MiB at rest, ${res.info.seen} at most, ${res.info.collected} collected; `
    + `${res.info.cores} cores; resident by kind: ${kinds}; JS heap+buffers of the page and each worker: ${realms}; `
    + `wasm memory: ${res.info.wasm}`);
  if (rest > sc.rss) res.fails.push(`the tab holds ${res.info.rest} MiB at rest, over ${sc.rss}`);
  return res;
}
