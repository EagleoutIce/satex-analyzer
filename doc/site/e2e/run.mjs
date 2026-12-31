import { fork } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { browser, page } from './lib.mjs';
import { ctx, KINDS, reseed } from './engine.mjs';
import { cookie } from './token.mjs';
import { guarded, keep, soon } from './guard.mjs';
import { missing } from './data.mjs';
import { foot } from './kinds/foot.mjs';
import { echo } from './kinds/echo.mjs';
import { paper } from './kinds/paper.mjs';
import { follow } from './kinds/follow.mjs';
import { tikz } from './kinds/tikz.mjs';
import { refactor } from './kinds/refactor.mjs';
import { move } from './kinds/move.mjs';
import { menus } from './kinds/menus.mjs';
import { crash } from './kinds/crash.mjs';
import { gutter, close, auto, dated, hoverlate, hoversteady, heldback, cfgrace, stalestatus, helpname, fixfile, gutterkey, namebox, treefocus, tslist, deletemenu, typeundo, catcomplete, mathwrap, busylist, overtaken, editorkeys } from './kinds/editor.mjs';
import { scratch } from './kinds/scratch.mjs';
import { landing } from './kinds/landing.mjs';
import { season } from './kinds/season.mjs';
import { insert } from './kinds/insert.mjs';
import { pf1 } from './kinds/pf1.mjs';
import { pf4 } from './kinds/pf4.mjs';
import { robust } from './kinds/robust.mjs';
import { fuzz } from './fuzz/fuzz.mjs';
import { sync, kernelCut } from './kinds/sync.mjs';
import { soak } from './kinds/soak.mjs';
import { draw } from './kinds/draw.mjs';
import { freehand } from './kinds/freehand.mjs';
import { user } from './kinds/user.mjs';
import { big, asked, offers } from './kinds/big.mjs';
import { swap } from './kinds/swap.mjs';
import { memory } from './kinds/memory.mjs';
import { cold, start } from './kinds/cold.mjs';
import { offline, lostFiles } from './kinds/offline.mjs';
import { braces, tabWaits } from './kinds/braces.mjs';
import { shown } from './kinds/shown.mjs';
import { layout } from './kinds/layout.mjs';
import { motion } from './kinds/motion.mjs';
import { texlive } from './kinds/texlive.mjs';
import { pages } from './kinds/pages.mjs';
import { firstLanding, firstPlay, firstDb, firstDbDraw, firstPdf } from './kinds/first-visit.mjs';
import { alive } from './kinds/alive.mjs';
import { SCENARIOS, TIERS } from './scenarios/index.mjs';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const arg = (n, d) => { const i = process.argv.indexOf(`--${n}`); return i < 0 ? d : process.argv[i + 1]; };
const list = (n) => (arg(n, '') ?? '').split(',').filter(Boolean);
const tier = arg('tier', 'quick'), only = list('only'), areas = list('area'), repeat = +arg('repeat', '1'), again = process.argv.includes('--again');
if (tier !== 'full' && !(tier in TIERS)) throw new Error(`--tier ${tier}: full, ${Object.keys(TIERS).join(' or ')}`);
const URLS = arg('url') ? [arg('url')] : arg('port', '8472').split(',').map((p) => `http://127.0.0.1:${p}/play/`);
const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\..*/, '').replace('T', '-');
const OUT = arg('out', join(ROOT, 'target/e2e', `${tier}-${stamp}`));
mkdirSync(OUT, { recursive: true });
ctx.out = OUT;
const LIMIT = 1000 * +(process.env.E2E_LIMIT_S ?? (tier === 'quick' ? 300 : 1800));
const KNOWN = JSON.parse(readFileSync(new URL('known-red.json', import.meta.url), 'utf8'));
for (const [id, k] of Object.entries(KNOWN)) if (!/^(soundness|ux|precision|speed|flaky)$/.test(k.kind)) throw new Error(`known-red.json: ${id} has no kind`);
const PINS = [...readFileSync(join(ROOT, 'tests/reports.yaml'), 'utf8').matchAll(/^ +e2e: \[(.*)\]$/gm)].map((m) => m[1].split(',').map((n) => n.trim()));
const REPORTED = new Set(PINS.flat());
for (const pins of PINS) if (!pins.some((n) => TIERS.quick.includes(n))) throw new Error(`tests/reports.yaml: none of ${pins.join(', ')} is in the quick tier`);
for (const n of REPORTED) if (!SCENARIOS.some((s) => s.name === n)) throw new Error(`tests/reports.yaml: no scenario ${n}`);
const RUN = { ...KINDS, pages, braces, freehand, memory, asked, foot, echo, paper, follow, tikz, refactor, move, crash, gutter, close, auto, dated, hoverlate, hoversteady, heldback, cfgrace, stalestatus, helpname, fixfile, gutterkey, namebox, treefocus, tslist, deletemenu, typeundo, catcomplete, mathwrap, busylist, overtaken, editorkeys, scratch, insert, robust, pf1, pf4, fuzz, sync, soak, kernelCut, draw, landing, season, user, big, swap, menus, cold, offline, lostFiles, tabWaits, offers, shown, start, layout, motion, texlive, firstLanding, firstPlay, firstDb, firstDbDraw, firstPdf, alive };

const SIDE_BY_SIDE = new Set(['type', 'click', 'tint', 'select', 'col', 'forest', 'complete', 'dbl', 'foot', 'echo', 'gutter', 'close']);

let picked = SCENARIOS.filter((sc) => only.length ? only.includes(sc.name)
  : (!areas.length || areas.includes(sc.area)) && (tier === 'full' || TIERS[tier].includes(sc.name)));
const [shard, shards] = arg('shard', '1/1').split('/').map(Number);
if (!(shard >= 1 && shard <= shards)) throw new Error(`--shard ${arg('shard')}: K/N`);
picked = picked.filter((_, i) => i % shards === shard - 1);
if (!picked.length) throw new Error('no scenario picked');
for (const n of only) if (!SCENARIOS.some((s) => s.name === n)) throw new Error(`no scenario ${n}`);

async function ready(url) {
  try { const r = await fetch(url); if (!r.ok) throw new Error(`HTTP ${r.status}`); }
  catch (e) { console.error(`no playground at ${url} (${e.message}): start one with scripts/e2e.sh or satex-playground --dev --port N`); process.exit(2); }
  const { name, value } = cookie(url), headers = { cookie: `${name}=${value}` };
  const t0 = Date.now(), status = () => fetch(new URL('/__satex/compile', url), { headers }).then((r) => r.json()).catch(() => ({}));
  let said = false;
  while ((await status()).warming) {
    if (Date.now() - t0 > +(process.env.E2E_WARM_MS ?? 1800000)) { console.error('the server still builds its TeX caches: E2E_WARM_MS'); process.exit(2); }
    if (!said) { console.log(`waiting for the server at ${url} to build its TeX caches…`); said = true; }
    await new Promise((ok) => setTimeout(ok, 500));
  }
  if (said) console.log(`server ready after ${Math.round((Date.now() - t0) / 1000)} s`);
}

async function runner(url) {
  const b = await browser(OUT);
  ctx.cdp = b.cdp; ctx.url = url;
  let p;
  b.cdp.on('Page.javascriptDialogOpening', () => p?.s('Page.handleJavaScriptDialog', { accept: true }).catch(() => {}));
  const load = async (watch, kind) => {
    // A fresh browser context per scenario, so that no caret, cache or edit leaks between them.
    watch(p = await page(b.cdp, url, OUT));
    ctx.opened = watch;
    if (!['cold', 'pages', 'firstLanding', 'firstPlay', 'firstDb', 'firstDbDraw', 'firstPdf'].includes(kind) && !await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000)) throw new Error('the playground did not start');
  };
  const run = async (sc, round) => {
    const t0 = Date.now();
    let r;
    reseed();
    try {
      r = await guarded(async (watch) => { await load(watch, sc.kind); return RUN[sc.kind ?? 'type'](p, sc); }, { limit: LIMIT, stops: sc.kind === 'crash' });
    } catch (e) {
      r = { name: sc.name, fails: [`error: ${String(e?.message ?? e).slice(0, 300)}`], perf: [], info: {} };
      r.hung = !!e?.hung;
      r.dead = !!e?.dead;
      if (!r.hung && !r.dead) r.shot = await soon(p?.shot(`${sc.name}-error.png`));
    }
    r.perf ??= [];
    // A scenario whose data is gone says that first: its own failures are then only what follows from it
    if (sc.data && r.fails.length) {
      const { name, value } = cookie(url);
      r.fails.unshift(...await missing([sc.data], new URL('../', url), { cookie: `${name}=${value}` }));
    }
    const bare = r.hung || r.dead ? null : await soon(p?.eval(`({ n: self.__e2e.bareFrames, at: self.__e2e.bare.slice(0, 3) })`));
    if (bare?.n) r.fails.push(`overlay over a page with no drawn image in ${bare.n} frames: ${JSON.stringify(bare.at)}`);
    r.pageErrors = (p?.errors ?? []).slice(0, 5);
    // CodeMirror catches what a key's handler throws and only logs it
    r.console = (p?.consoleLog ?? []).slice(0, 5);
    if (!r.hung) await soon(p?.close());
    p = null;
    r.ms = Date.now() - t0; r.area = sc.area; r.round = round;
    return r;
  };
  return { run, warm: async () => { await guarded(load, { limit: 150000 }); await soon(p.close()); p = null; }, close: b.close };
}

if (process.argv.includes('--worker')) {
  const w = await runner(URLS[0]), bye = () => { w.close(); process.exit(0); };
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, bye);
  process.on('disconnect', bye);
  process.on('message', async ({ name, round }) => process.send({ r: await w.run(SCENARIOS.find((s) => s.name === name), round) }));
  await w.warm().then(() => process.send({ up: true }), (e) => process.send({ up: false, why: e.message }));
  await new Promise(() => {});
}

await Promise.all(URLS.map(ready));
const started = Date.now(), runs = new Map();
let hung = null;

function report(sc, r) {
  // perf bounds are failures in the perf tier only: elsewhere a loaded machine would fail correct code
  const fails = tier === 'perf' ? [...r.fails, ...r.perf] : r.fails;
  // A known red covers only the failures its `match` names. Any other failure of the scenario still fails.
  const entry = KNOWN[sc.name], known = REPORTED.has(sc.name) && !(entry?.accepted && entry.match) ? null : entry, covered = (f) => !known?.match || new RegExp(known.match).test(f);
  r.status = !fails.length ? (known ? 'green-known' : 'pass') : known && !r.hung && fails.every(covered) ? 'known-red' : 'FAIL';
  (runs.get(sc.name) ?? runs.set(sc.name, []).get(sc.name)).push(r);
  const note = r.status === 'known-red' ? ` (known red, ${known.kind}, ${known.owner}: ${known.why})` : r.status === 'green-known' ? ' (listed in known-red.json: remove it)' : '';
  console.log(`${r.status.padEnd(11)} ${sc.name} ${(r.ms / 1000).toFixed(1)} s${note}${fails.map((f) => '\n    ' + f.slice(0, 400)).join('')}${(r.notes ?? []).map((n) => `\n    (note: ${n})`).join('')}${tier !== 'perf' && r.perf.length ? `\n    (perf: ${r.perf.join('; ').slice(0, 200)})` : ''}`);
  if (r.hung) hung = sc.name;
}

const TIMES = join(ROOT, 'target/e2e/times.json');
let times = {};
try { times = JSON.parse(readFileSync(TIMES, 'utf8')); } catch {}

// With `--again`, what failed runs once more, alone, after the others: a page that was only late on a loaded machine passes then.
const second = () => !again || hung ? [] : picked.filter((sc) => runs.get(sc.name)?.some((r) => r.status === 'FAIL')).map((sc) => ({ sc, round: repeat + 1 }));

const jobs = Array.from({ length: repeat }, (_, i) => picked.map((sc) => ({ sc, round: i + 1 }))).flat();
if (URLS.length === 1) {
  const w = await runner(URLS[0]);
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { w.close(); process.exit(130); });
  const all = async (of) => { for (const { sc, round } of of) { report(sc, await w.run(sc, round)); if (hung) break; } };
  await all(jobs);
  await all(second());
  w.close();
} else {
  const kids = [];
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { kids.forEach((k) => k.kill()); process.exit(130); });
  const heard = (k) => new Promise((ok, bad) => {
    const dead = (code) => bad(new Error(`the worker stopped (exit ${code})`));
    k.once('exit', dead); k.once('message', (m) => { k.off('exit', dead); ok(m); });
  });
  const work = async (k, queue) => {
    for (let job; !hung && (job = queue.shift());) {
      const said = heard(k), t0 = Date.now();
      k.send({ name: job.sc.name, round: job.round });
      report(job.sc, await said.then((m) => m.r, (e) => ({ name: job.sc.name, area: job.sc.area, round: job.round, fails: [`error: ${e.message}`], perf: [], info: {}, hung: true, ms: Date.now() - t0 })));
    }
  };
  // Longest first, so that no long scenario starts last. Kinds that cannot share the machine run alone afterwards.
  jobs.sort((x, y) => (times[y.sc.name] ?? 1e9) - (times[x.sc.name] ?? 1e9));
  const shared = jobs.filter((j) => SIDE_BY_SIDE.has(j.sc.kind ?? 'type')), alone = jobs.filter((j) => !shared.includes(j));
  // Start the browsers one after another: loading a page is the peak of its memory.
  const lanes = [];
  for (const url of URLS) {
    const k = fork(fileURLToPath(import.meta.url), ['--worker', '--url', url, '--tier', tier, '--out', OUT]);
    kids.push(k);
    const m = await heard(k).catch((e) => ({ why: e.message }));
    if (!m.up) { console.error(`e2e: the browser for ${url} did not start: ${m.why}`); kids.forEach((x) => x.kill()); process.exit(1); }
    lanes.push(work(k, shared));
  }
  await Promise.all(lanes);
  await work(kids[0], alone);
  await work(kids[0], second());
  kids.forEach((k) => k.kill());
}
keep(TIMES, JSON.stringify({ ...times, ...Object.fromEntries([...runs].map(([n, rs]) => [n, Math.max(...rs.map((r) => r.ms))])) }));

const rows = picked.filter((sc) => runs.has(sc.name)).map((sc) => [sc.name, runs.get(sc.name)]).map(([name, rs]) => {
  const st = new Set(rs.map((r) => r.status === 'green-known' ? 'pass' : r.status === 'known-red' ? 'FAIL' : r.status));
  const status = st.size > 1 ? 'FLAKY' : rs[0].status;
  return { name, area: rs[0].area, status, ms: Math.round(rs.reduce((s, r) => s + r.ms, 0) / rs.length), fails: [...new Set(rs.flatMap((r) => r.fails))], perf: [...new Set(rs.flatMap((r) => r.perf))], notes: [...new Set(rs.flatMap((r) => r.notes ?? []))], shot: rs.find((r) => r.shot)?.shot, runs: rs };
});
const count = (s) => rows.filter((r) => r.status === s).length;
const secs = Math.round((Date.now() - started) / 1000);
const esc = (s) => String(s).replace(/\|/g, '\\|').replace(/\n/g, ' ');
const md = [`# e2e ${tier} ${new Date().toISOString()} (${secs} s, ${repeat} round${repeat > 1 ? 's' : ''})`, '',
  `${count('pass')} pass · ${count('FAIL')} FAIL · ${count('FLAKY')} flaky · ${count('known-red')} known red · ${count('green-known')} known red now green`, '',
  '| scenario | area | result | s | failures | perf | shot |', '|---|---|---|---|---|---|---|',
  ...rows.map((r) => `| ${r.name} | ${r.area} | ${r.status} | ${(r.ms / 1000).toFixed(1)} | ${esc([...r.fails, ...r.notes.map((n) => `note: ${n}`)].join('<br>').slice(0, 600))} | ${esc(r.perf.join('<br>').slice(0, 200))} | ${r.shot ? relative(OUT, r.shot) : ''} |`)].join('\n');
keep(join(OUT, 'results.md'), md + '\n');
keep(join(OUT, 'results.json'), JSON.stringify(rows, null, 1));
console.log(`\n${count('pass')}/${rows.length} pass, ${count('FAIL')} fail, ${count('FLAKY')} flaky, ${count('known-red')} known red${count('green-known') ? `, ${count('green-known')} known red now green (remove from known-red.json)` : ''} · ${secs} s · ${join(OUT, 'results.md')}`);
if (hung) console.log(`the run ended at ${hung}, which hung. Not run: ${picked.map((s) => s.name).filter((n) => !runs.has(n)).join(', ') || 'further rounds'}`);
if (again) for (const r of rows.filter((x) => x.status === 'FLAKY')) console.log(`::warning title=flaky ${r.name}::failed, then passed alone: ${r.fails.join('; ').slice(0, 300)}`);
process.exit(count('FAIL') || count('FLAKY') && !again ? 1 : 0);
