// The playground's browser e2e suite (README.md). Needs a running `satex-playground --dev` (scripts/e2e.sh starts one).
//   node doc/site/e2e/run.mjs --port 8472[,8473…] [--tier quick|full|perf] [--only a,b] [--area math,clicks] [--shard 1/3] [--repeat 3] [--out DIR]
// Writes results.md, results.json and a screenshot per failure into the run's own directory (default
// target/e2e/<tier>-<time>/). Exit 1 on a failure that is not a known red (known-red.json).
import { fork } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { browser, page } from './lib.mjs';
import { ctx, KINDS, reseed } from './engine.mjs';
import { cookie } from './token.mjs';
import { guarded, keep, soon } from './guard.mjs';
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
import { SCENARIOS, TIERS } from './scenarios/index.mjs';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const arg = (n, d) => { const i = process.argv.indexOf(`--${n}`); return i < 0 ? d : process.argv[i + 1]; };
const list = (n) => (arg(n, '') ?? '').split(',').filter(Boolean);
const tier = arg('tier', 'quick'), only = list('only'), areas = list('area'), repeat = +arg('repeat', '1');
if (!['quick', 'full', 'perf'].includes(tier)) throw new Error(`--tier ${tier}: quick, full or perf`);
// several ports: a worker process per server, each with a browser of its own, shares the scenarios
const URLS = arg('url') ? [arg('url')] : arg('port', '8472').split(',').map((p) => `http://127.0.0.1:${p}/play/`);
const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\..*/, '').replace('T', '-');
const OUT = arg('out', join(ROOT, 'target/e2e', `${tier}-${stamp}`));
mkdirSync(OUT, { recursive: true });
ctx.out = OUT;
// The longest one scenario may take: the quick ones end within a minute, a book or a cold cache takes many.
const LIMIT = 1000 * +(process.env.E2E_LIMIT_S ?? (tier === 'quick' ? 300 : 1800));
const KNOWN = JSON.parse(readFileSync(new URL('known-red.json', import.meta.url), 'utf8'));
// the kinds tests/known-red.txt explains
for (const [id, k] of Object.entries(KNOWN)) if (!/^(soundness|ux|precision|speed|flaky)$/.test(k.kind)) throw new Error(`known-red.json: ${id} has no kind`);
// tests/reports.yaml: the scenarios that pin what a user reported. A known-red entry excuses one only with `accepted`,
// the day the maintainer took that fault, for what its `match` names.
const PINS = [...readFileSync(join(ROOT, 'tests/reports.yaml'), 'utf8').matchAll(/^ +e2e: \[(.*)\]$/gm)].map((m) => m[1].split(',').map((n) => n.trim()));
const REPORTED = new Set(PINS.flat());
// the push check holds every reported fault
for (const pins of PINS) if (!pins.some((n) => TIERS.quick.includes(n))) throw new Error(`tests/reports.yaml: none of ${pins.join(', ')} is in the quick tier`);
for (const n of REPORTED) if (!SCENARIOS.some((s) => s.name === n)) throw new Error(`tests/reports.yaml: no scenario ${n}`);
const RUN = { ...KINDS, pages, braces, freehand, memory, asked, foot, echo, paper, follow, tikz, refactor, move, crash, gutter, close, auto, dated, hoverlate, hoversteady, heldback, cfgrace, stalestatus, helpname, fixfile, gutterkey, namebox, treefocus, tslist, deletemenu, typeundo, catcomplete, mathwrap, busylist, overtaken, editorkeys, scratch, insert, robust, pf1, pf4, fuzz, sync, soak, kernelCut, draw, landing, season, user, big, swap, menus, cold, offline, lostFiles, tabWaits, offers, shown, start, layout, motion, texlive };

// The kinds whose scenarios run beside others. The rest (timing, heavy documents, a stopped server) runs alone.
const SIDE_BY_SIDE = new Set(['type', 'click', 'tint', 'select', 'col', 'forest', 'complete', 'dbl', 'foot', 'echo', 'gutter', 'close']);

let picked = SCENARIOS.filter((sc) => only.length ? only.includes(sc.name)
  : (!areas.length || areas.includes(sc.area)) && (tier === 'full' || TIERS[tier].includes(sc.name)));
// shard K of N takes every N-th scenario: the areas, whose scenarios take alike, spread over the shards
const [shard, shards] = arg('shard', '1/1').split('/').map(Number);
if (!(shard >= 1 && shard <= shards)) throw new Error(`--shard ${arg('shard')}: K/N`);
picked = picked.filter((_, i) => i % shards === shard - 1);
if (!picked.length) throw new Error('no scenario picked');
for (const n of only) if (!SCENARIOS.some((s) => s.name === n)) throw new Error(`no scenario ${n}`);

/** Waits until the server at `url` answers and has built its TeX caches: builds meanwhile say "setting up" and every
 * typing scenario would fail on them. */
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

/** A browser on the server at `url`, one page of it loaded: `run(sc, round)` runs a scenario in a fresh page. */
async function runner(url) {
  const b = await browser(OUT);
  ctx.cdp = b.cdp; ctx.url = url;
  let p;
  b.cdp.on('Page.javascriptDialogOpening', () => p?.s('Page.handleJavaScriptDialog', { accept: true }).catch(() => {}));
  const load = async (watch, kind) => {
    // a fresh browser context per scenario: no state (caret, cache, edited files, a stopped server) leaks between them
    watch(p = await page(b.cdp, url, OUT));
    ctx.opened = watch;
    // a first visit is measured from before the playground's start, and a page of the documentation holds none
    if (!['cold', 'pages'].includes(kind) && !await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000)) throw new Error('the playground did not start');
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
    // no overlay over a page without its image, in any frame of any scenario
    const bare = r.hung || r.dead ? null : await soon(p?.eval(`({ n: self.__e2e.bareFrames, at: self.__e2e.bare.slice(0, 3) })`));
    if (bare?.n) r.fails.push(`overlay over a page with no drawn image in ${bare.n} frames: ${JSON.stringify(bare.at)}`);
    r.pageErrors = (p?.errors ?? []).slice(0, 5);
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

/** Judges and prints one result. */
function report(sc, r) {
  // perf bounds are failures in the perf tier only: elsewhere a loaded machine would fail correct code
  const fails = tier === 'perf' ? [...r.fails, ...r.perf] : r.fails;
  // a known red covers the failures its `match` (the root's symptom) names, all when it has none: another
  // failure of the same scenario is a FAIL still
  const entry = KNOWN[sc.name], known = REPORTED.has(sc.name) && !(entry?.accepted && entry.match) ? null : entry, covered = (f) => !known?.match || new RegExp(known.match).test(f);
  r.status = !fails.length ? (known ? 'green-known' : 'pass') : known && !r.hung && fails.every(covered) ? 'known-red' : 'FAIL';
  (runs.get(sc.name) ?? runs.set(sc.name, []).get(sc.name)).push(r);
  const note = r.status === 'known-red' ? ` (known red, ${known.kind}, ${known.owner}: ${known.why})` : r.status === 'green-known' ? ' (listed in known-red.json: remove it)' : '';
  console.log(`${r.status.padEnd(11)} ${sc.name} ${(r.ms / 1000).toFixed(1)} s${note}${fails.map((f) => '\n    ' + f.slice(0, 400)).join('')}${tier !== 'perf' && r.perf.length ? `\n    (perf: ${r.perf.join('; ').slice(0, 200)})` : ''}`);
  if (r.hung) hung = sc.name;
}

// each scenario's last seconds, for the order of the next parallel run
const TIMES = join(ROOT, 'target/e2e/times.json');
let times = {};
try { times = JSON.parse(readFileSync(TIMES, 'utf8')); } catch {}

const jobs = Array.from({ length: repeat }, (_, i) => picked.map((sc) => ({ sc, round: i + 1 }))).flat();
if (URLS.length === 1) {
  const w = await runner(URLS[0]);
  // an interrupted run takes its browser along
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { w.close(); process.exit(130); });
  for (const { sc, round } of jobs) { report(sc, await w.run(sc, round)); if (hung) break; }
  w.close();
} else {
  const kids = [];
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { kids.forEach((k) => k.kill()); process.exit(130); });
  /** The next message of worker `k`; its end is an error. */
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
  // dearest first, so no long scenario starts last; a kind not known to bear company runs alone after the others
  jobs.sort((x, y) => (times[y.sc.name] ?? 1e9) - (times[x.sc.name] ?? 1e9));
  const shared = jobs.filter((j) => SIDE_BY_SIDE.has(j.sc.kind ?? 'type')), alone = jobs.filter((j) => !shared.includes(j));
  // one browser starts after the other: each page's load is the peak of its memory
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
  kids.forEach((k) => k.kill());
}
keep(TIMES, JSON.stringify({ ...times, ...Object.fromEntries([...runs].map(([n, rs]) => [n, Math.max(...rs.map((r) => r.ms))])) }));

// per scenario over the rounds: a name that passed and failed is flaky
const rows = picked.filter((sc) => runs.has(sc.name)).map((sc) => [sc.name, runs.get(sc.name)]).map(([name, rs]) => {
  const st = new Set(rs.map((r) => r.status === 'green-known' ? 'pass' : r.status === 'known-red' ? 'FAIL' : r.status));
  const status = st.size > 1 ? 'FLAKY' : rs[0].status;
  return { name, area: rs[0].area, status, ms: Math.round(rs.reduce((s, r) => s + r.ms, 0) / rs.length), fails: [...new Set(rs.flatMap((r) => r.fails))], perf: [...new Set(rs.flatMap((r) => r.perf))], shot: rs.find((r) => r.shot)?.shot, runs: rs };
});
const count = (s) => rows.filter((r) => r.status === s).length;
const secs = Math.round((Date.now() - started) / 1000);
const esc = (s) => String(s).replace(/\|/g, '\\|').replace(/\n/g, ' ');
const md = [`# e2e ${tier} ${new Date().toISOString()} (${secs} s, ${repeat} round${repeat > 1 ? 's' : ''})`, '',
  `${count('pass')} pass · ${count('FAIL')} FAIL · ${count('FLAKY')} flaky · ${count('known-red')} known red · ${count('green-known')} known red now green`, '',
  '| scenario | area | result | s | failures | perf | shot |', '|---|---|---|---|---|---|---|',
  ...rows.map((r) => `| ${r.name} | ${r.area} | ${r.status} | ${(r.ms / 1000).toFixed(1)} | ${esc(r.fails.join('<br>').slice(0, 600))} | ${esc(r.perf.join('<br>').slice(0, 200))} | ${r.shot ? relative(OUT, r.shot) : ''} |`)].join('\n');
keep(join(OUT, 'results.md'), md + '\n');
keep(join(OUT, 'results.json'), JSON.stringify(rows, null, 1));
console.log(`\n${count('pass')}/${rows.length} pass, ${count('FAIL')} fail, ${count('FLAKY')} flaky, ${count('known-red')} known red${count('green-known') ? `, ${count('green-known')} known red now green (remove from known-red.json)` : ''} · ${secs} s · ${join(OUT, 'results.md')}`);
if (hung) console.log(`the run ended at ${hung}, which hung. Not run: ${picked.map((s) => s.name).filter((n) => !runs.has(n)).join(', ') || 'further rounds'}`);
process.exit(count('FAIL') || count('FLAKY') ? 1 : 0);
