// A first visit: a fresh browser context (no IndexedDB, no kept bundles) to the first findings of the default
// example. The site ships the kernel's caches (build.py `kernel_caches`): a visit that builds the kernel itself
// (minutes) is a failure, and while any cache builds the status line's share moves (crates/base/src/util/progress.rs `share`).
// The stored view (build.py `visits`) shows before the engine is up: the source, the findings, the typeset text.
// Scenario fields: `text`, `view` and `ms`, the bounds to the source, to the stored findings and typeset text, and to
// the run of the text as it is (perf); `still`, the longest a kernel build's share may stand. `early`: typed as soon
// as the source shows, before the editor and the engine are there: it must stay, and `ms` bounds its findings.
// `runs` and `steps`: the most build runs and steps until those findings, whatever the machine's speed. The site ships
// the example's run (build.py `visits`), so the text as shipped takes one run of no step.
import { sleep } from '../lib.mjs';

export async function cold(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const seen = new Set(), shares = [];
  let h = null, at = 0, still = 0;
  // times since the navigation, as the page counts them
  // asked over and over, never awaited in the page: a promise of the document the navigation replaces never settles
  const when = async (e) => {
    for (const end = Date.now() + (sc.limit ?? 600000); Date.now() < end; await sleep(20)) {
      const t = await p.eval(`(${e}) ? Math.round(performance.now()) : 0`).catch(() => 0);
      if (t) return t;
    }
    return null;
  };
  const text = await when(`document.querySelector('#play-source')?.value || document.querySelector('.cm-line')?.textContent`);
  let view = null;
  if (sc.early) {
    await p.eval(`(document.querySelector('#play-source') ?? document.querySelector('.cm-content')).focus()`);
    await p.drv.type(sc.early, () => 0);
  } else view = await when(`document.querySelector('#lsp-diagnostics li') && document.querySelector('#typeset-body p.ts')`);
  for (const end = Date.now() + (sc.limit ?? 600000); Date.now() < end; await sleep(200)) {
    h = await p.eval('self.satexHealth?.() ?? null').catch(() => null);
    if (!h) continue;
    if (h.step) seen.add(h.step);
    const pct = h.busy && /(\d+) %/.exec(h.status)?.[1];
    if (pct && h.step === 'kernel cache') {
      if (+pct !== shares.at(-1)) { shares.push(+pct); at = Date.now(); }
      still = Math.max(still, Date.now() - at);
    }
    if (h.shown !== null && h.shown >= h.version && !h.busy && !h.running && !h.due && !h.boot) break;
  }
  const ms = Date.now() - p.t0;
  Object.assign(res.info, { text, view, ms, steps: [...seen], shares, still, ran: h?.ran });
  if (h?.ran?.runs > sc.runs) res.fails.push(`${h.ran.runs} build runs to the final findings, not ${sc.runs}`);
  if (h?.ran?.steps > sc.steps) res.fails.push(`${h.ran.steps} steps run to the final findings, not ${sc.steps}`);
  if (sc.early && !h?.text?.includes(sc.early)) res.fails.push(`what was typed before the editor was there is lost (${sc.early})`);
  if (text > sc.text) res.perf.push(`the source shows after ${text} ms > ${sc.text} ms`);
  if (view > sc.view) res.perf.push(`the stored findings and typeset text show after ${view} ms > ${sc.view} ms`);
  if (h?.shown == null) res.fails.push(`no findings within ${(sc.limit ?? 600000) / 1000} s (${h?.status})`);
  if (seen.has('kernel cache')) res.fails.push(`the kernel cache was built in the browser (${[...seen].join(', ')}): the site's own did not load`);
  if (still > sc.still) res.fails.push(`the kernel build's share stood still for ${(still / 1000).toFixed(1)} s (${shares.join(' → ')} %)`);
  if (ms > sc.ms) res.perf.push(`the run's findings after ${(ms / 1000).toFixed(1)} s > ${sc.ms / 1000} s`);
  return res;
}

/** `start`: what a visit shows at once is the start document's own (build.py `visits`, `first_answer`), and an
 * edit of its picture is a build of one pass over the kept format. The compile server is blocked, as on the static site.
 * Fields: `file` and `edit` (`[from, to]`), the change; `ms` (perf), last key to new page. */
export async function start(p, sc) {
  const res = { name: sc.name, kind: 'start', fails: [], perf: [], info: {} };
  const rest = `(() => { const h = satexHealth(); return h.shown != null && !h.busy && !h.running && !h.due && !h.pdfBusy; })()`;
  // each finding with its place and the buttons it offers
  const marks = () => p.eval(`[...document.querySelectorAll('#lsp-diagnostics li')].map((l) =>
    [l.querySelector('.rn'), l.querySelector('.loc'), ...l.querySelectorAll('.acts button')].map((e) => e.textContent).join(' ')).sort().join('; ')`);
  await p.block(['*/__satex/compile*']);
  await p.reload();
  if (!await p.until(`document.querySelectorAll('#lsp-diagnostics li').length > 0`, 60000)) { res.fails.push('no findings'); return res; }
  const stored = await p.eval('satexHealth().shown == null'), first = await marks();
  if (!await p.until(rest, 180000)) { res.fails.push('the first run did not end'); return res; }
  Object.assign(res.info, { stored });
  if (stored && !await p.eval(`!!document.querySelector('#typeset-body p.ts')`)) res.fails.push('the stored typeset text does not show');
  if (!/Ignore/.test(first)) res.fails.push(`the first findings offer no way to ignore them (${first})`);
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
  if (!/pdflatex/.test(ran)) res.fails.push('setup: no command of the build listed, so none is seen to dump no format');
  if (/ -ini\b/.test(ran)) res.fails.push('a body edit dumped the format again');
  if (ms > sc.ms) res.perf.push(`the edit shows after ${ms} ms > ${sc.ms} ms`);
  return res;
}
