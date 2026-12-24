// A first visit: a fresh browser context (no IndexedDB, no kept bundles) to the first findings of the default
// example. The site ships the kernel's caches (build.py `kernel_caches`): a visit that builds the kernel itself
// (minutes) is a failure, and while any cache builds the status line's share moves (src/util/progress.rs `share`).
// Scenario fields: `ms`, the bound to the first findings (perf); `still`, the longest a kernel build's share may stand.
import { sleep } from '../lib.mjs';

export async function cold(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const seen = new Set(), shares = [];
  let h = null, at = 0, still = 0;
  for (const end = Date.now() + (sc.limit ?? 600000); Date.now() < end; await sleep(200)) {
    h = await p.eval('self.satexHealth?.() ?? null').catch(() => null);
    if (!h) continue;
    if (h.step) seen.add(h.step);
    const pct = h.busy && /(\d+) %/.exec(h.status)?.[1];
    if (pct && h.step === 'kernel cache') {
      if (+pct !== shares.at(-1)) { shares.push(+pct); at = Date.now(); }
      still = Math.max(still, Date.now() - at);
    }
    if (h.shown !== null && !h.busy && !h.running && !h.boot) break;
  }
  const ms = Date.now() - p.t0;
  Object.assign(res.info, { ms, steps: [...seen], shares, still });
  if (h?.shown == null) res.fails.push(`no findings within ${(sc.limit ?? 600000) / 1000} s (${h?.status})`);
  if (seen.has('kernel cache')) res.fails.push(`the kernel cache was built in the browser (${[...seen].join(', ')}): the site's own did not load`);
  if (still > sc.still) res.fails.push(`the kernel build's share stood still for ${(still / 1000).toFixed(1)} s (${shares.join(' → ')} %)`);
  if (ms > sc.ms) res.perf.push(`first findings after ${(ms / 1000).toFixed(1)} s > ${sc.ms / 1000} s`);
  return res;
}

/** `start`: what a visit shows at once is the start document's own (build.py `first_findings`, `first_answer`), and an
 * edit of its picture is a build of one pass over the kept format. The compile server is blocked, as on the static site.
 * Fields: `file` and `edit` (`[from, to]`), the change; `ms` (perf), last key to new page. */
export async function start(p, sc) {
  const res = { name: sc.name, kind: 'start', fails: [], perf: [], info: {} };
  const rest = `(() => { const h = satexHealth(); return h.shown != null && !h.busy && !h.running && !h.due && !h.pdfBusy; })()`;
  const marks = () => p.eval(`[...document.querySelectorAll('#play-list li')].map((l) => l.querySelector('.rn').textContent + l.querySelector('.loc').textContent).sort().join()`);
  await p.block(['*/__satex/compile*']);
  await p.reload();
  if (!await p.until(`document.querySelectorAll('#play-list li').length > 0`, 60000)) { res.fails.push('no findings'); return res; }
  const stored = await p.eval('satexHealth().shown == null'), first = await marks();
  if (!await p.until(rest, 180000)) { res.fails.push('the first run did not end'); return res; }
  Object.assign(res.info, { stored });
  if (stored && first !== await marks()) res.fails.push(`the stored findings (${first}) are not the run's (${await marks()})`);
  await p.eval(`document.querySelector('.side-tabs [data-panel=play-pdf]').click()`);
  // the background's first build leaves the format and the references the edit's build reads
  await p.eval(`document.querySelector('#pdf-compile').click()`);
  if (!await p.until(`${rest} && satexPdfWords().length > 0`, 180000)) { res.fails.push('no PDF'); return res; }
  await p.eval(`document.querySelector('.file[data-name="${sc.file}"]').click()`);
  await p.until(`satexHealth().file === '${sc.file}' && ${rest}`, 60000);
  const [from, to] = sc.edit;
  await p.eval(`(() => { const at = satexHealth().text.indexOf(${JSON.stringify(from)}) + ${from.length}; satexEditorSelect(at - 1, at);
    self.__was = new Set([...document.querySelectorAll('#play-pdf .pdf-page img')].map((i) => i.src)); self.__new = null;
    const look = () => [...document.querySelectorAll('#play-pdf .pdf-page img')].some((i) => !/^data:/.test(i.src) && !__was.has(i.src) && i.naturalWidth) ? self.__new = performance.now() : requestAnimationFrame(look);
    addEventListener('keydown', () => { self.__key = performance.now(); }, true); look(); })()`);
  await p.key(to);
  if (!await p.until('__new', 60000)) { res.fails.push('the edit shows on no page'); return res; }
  const ms = Math.round(await p.eval('__new - __key'));
  const ran = await p.eval(`document.querySelector('#play-pdf [data-view=commands]')?.textContent ?? ''`);
  Object.assign(res.info, { ms });
  if (/ -ini\b/.test(ran)) res.fails.push('a body edit dumped the format again');
  if (ms > sc.ms) res.perf.push(`the edit shows after ${ms} ms > ${sc.ms} ms`);
  return res;
}
