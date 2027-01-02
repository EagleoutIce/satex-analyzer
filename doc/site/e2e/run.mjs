import { fork } from 'node:child_process';
import { appendFileSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { browser, page, poll, slow, thrown } from './lib.mjs';
import { ctx, KINDS, reseed } from './engine.mjs';
import { browserTeX, cookie } from './token.mjs';
import { guarded, keep, soon } from './guard.mjs';
import { missing } from './data.mjs';
import { cost, deal, median } from './deal.mjs';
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
import { machine } from './kinds/frames.mjs';

machine.slow = slow;

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const arg = (n, d) => { const i = process.argv.indexOf(`--${n}`); return i < 0 ? d : process.argv[i + 1]; };
const list = (n) => (arg(n, '') ?? '').split(',').filter(Boolean);
// --parts N (e2e.sh starts N servers): every kind runs side by side, a red one runs once more alone to say which it is
const flag = (n) => process.argv.includes(`--${n}`), parts = !!arg('parts');
const tier = arg('tier', 'quick'), only = list('only'), areas = list('area'), repeat = +arg('repeat', '1');
if (tier !== 'full' && !(tier in TIERS)) throw new Error(`--tier ${tier}: full, ${Object.keys(TIERS).join(' or ')}`);
const URLS = arg('url') ? [arg('url')] : arg('port', '8472').split(',').map((p) => `http://127.0.0.1:${p}/play/`);
const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\..*/, '').replace('T', '-');
const OUT = arg('out', join(ROOT, 'target/e2e', `${tier}-${stamp}`));
mkdirSync(OUT, { recursive: true });
ctx.out = OUT;
const COSTS = JSON.parse(readFileSync(new URL('times.json', import.meta.url), 'utf8'));
// A scenario that takes ten times what it took on GitHub's machines hangs. Short of that it is only slow.
const HUNG = 10;
const limit = (name) => 1000 * +process.env.E2E_LIMIT_S || HUNG * Math.max(cost(COSTS)(name), median(COSTS));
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
// times.json is committed, so every part deals alike. A run's own durations (target/e2e/times.json) differ
// from machine to machine and only order what a part runs.
const dealt = new Set(deal(picked.map((s) => s.name), COSTS, shards)[shard - 1]);
picked = picked.filter((s) => dealt.has(s.name));
if (!picked.length) throw new Error('no scenario picked');
for (const n of only) if (!SCENARIOS.some((s) => s.name === n)) throw new Error(`no scenario ${n}`);

async function ready(url) {
  try { const r = await fetch(url); if (!r.ok) throw new Error(`HTTP ${r.status}`); }
  catch (e) { console.error(`no playground at ${url} (${e.message}): start one with scripts/e2e.sh or satex-playground --dev --port N`); process.exit(2); }
  let token;
  try {
    token = cookie(url);
  } catch (e) {
    console.error(e.message);
    process.exit(2);
  }
  const headers = { cookie: `${token.name}=${token.value}` };
  const t0 = Date.now(), status = () => fetch(new URL('/__satex/compile', url), { headers }).then((r) => r.json()).catch(() => ({}));
  if (!browserTeX && (await status()).compile !== true) {
    console.error(`${url}: the server refuses to compile. Is the token its own? E2E_TEX=browser takes the browser's TeX.`);
    process.exit(2);
  }
  console.log(`${url}: builds with ${browserTeX ? "the browser's TeX" : "the server's TeX Live"}`);
  let said = false;
  const warm = await poll(async () => {
    if (!(await status()).warming) return true;
    if (!said) { console.log(`waiting for the server at ${url} to build its TeX caches…`); said = true; }
    return false;
  }, +(process.env.E2E_WARM_MS ?? 1800000), 500);
  if (!warm) { console.error('the server still builds its TeX caches: E2E_WARM_MS'); process.exit(2); }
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
    thrown.length = 0;
    try {
      r = await guarded(async (watch) => { await load(watch, sc.kind); return RUN[sc.kind ?? 'type'](p, sc); }, { limit: limit(sc.name), stops: sc.kind === 'crash' });
    } catch (e) {
      r = { name: sc.name, fails: [`error: ${String(e?.message ?? e).slice(0, 300)}`], perf: [], info: {} };
      r.hung = !!e?.hung;
      r.dead = !!e?.dead;
      if (r.hung) {
        const at = await soon(p?.eval(`(({ example, running }) => ({ status: document.querySelector('#play-status')?.textContent.slice(0, 120), example, running, waits: self.satexStill?.() }))(self.satexHealth?.() ?? {})`), 5000);
        r.fails.push(at ? `the page then: ${JSON.stringify(at)}` : p ? 'the page answers nothing then' : 'its tab never opened');
        const { unanswered, again, threads, stack } = p?.stuck ?? {};
        r.stuck = { unanswered: unanswered?.(), again: await soon(again?.(), 2000), threads: await soon(threads?.(), 5000), stack: await soon(stack?.(), 5000), log: p?.workerLog.slice(-20) };
      }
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
    r.pageErrors = thrown.slice(0, 5);
    // the error and its place (the stack's first two frames)
    for (const e of new Set(thrown.map((e) => String(e).split('\n').slice(0, 3).join(' ')))) if (!r.fails.some((f) => f.includes(e.slice(0, 200)))) r.fails.push(`page error: ${e.slice(0, 300)}`);
    // CodeMirror catches what a key's handler throws and only logs it
    r.console = (p?.consoleLog ?? []).slice(0, 5);
    if (!r.hung) await soon(p?.close());
    p = null;
    r.ms = Date.now() - t0; r.area = sc.area; r.round = round;
    return r;
  };
  return { run, warm: async () => { await guarded(load, { limit: 150000 * slow() }); await soon(p.close()); p = null; }, close: b.close };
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
// After so many hangs in a row, the run ends if the site itself no longer starts.
const HANGS = 3;
let hung = null, hangs = 0;

function report(sc, r) {
  // perf bounds are failures in the perf tier only: elsewhere a loaded machine would fail correct code
  const fails = tier === 'perf' ? [...r.fails, ...r.perf] : r.fails;
  // A known red covers only the failures its `match` names. Any other failure of the scenario still fails.
  const entry = KNOWN[sc.name], known = REPORTED.has(sc.name) && !(entry?.accepted && entry.match) ? null : entry, covered = (f) => !known?.match || new RegExp(known.match).test(f);
  r.status = !fails.length ? (known ? 'green-known' : 'pass') : known && !r.hung && fails.every(covered) ? 'known-red' : 'FAIL';
  (runs.get(sc.name) ?? runs.set(sc.name, []).get(sc.name)).push(r);
  const note = r.status === 'known-red' ? ` (known red, ${known.kind}, ${known.owner}: ${known.why})` : r.status === 'green-known' ? ' (listed in known-red.json: remove it)' : '';
  console.log(`${r.status.padEnd(11)} ${sc.name} ${(r.ms / 1000).toFixed(1)} s${note}${fails.map((f) => '\n    ' + f.slice(0, 400)).join('')}${(r.notes ?? []).map((n) => `\n    (note: ${n})`).join('')}${tier !== 'perf' && r.perf.length ? `\n    (perf: ${r.perf.join('; ').slice(0, 200)})` : ''}`);
  hangs = r.hung ? hangs + 1 : 0;
  record({ name: sc.name, round: r.round, r });
  write();
}
async function siteHangs(name) {
  if (hangs < HANGS) return;
  hangs = 0;
  let w;
  try {
    w = await runner(URLS[0]);
    await w.warm();
  } catch (e) {
    hung = name;
    console.log(`the site does not start after ${HANGS} hangs in a row: ${e.message}`);
  } finally {
    w?.close();
  }
}

// Written after every scenario, so a stopped run still says what was red.
function write() {
  const rows = picked.filter((sc) => runs.has(sc.name)).map((sc) => [sc.name, runs.get(sc.name)]).map(([name, rs]) => {
    const st = new Set(rs.map((r) => r.status === 'green-known' ? 'pass' : r.status === 'known-red' ? 'FAIL' : r.status));
    const status = st.size > 1 ? 'FLAKY' : rs[0].status;
    return { name, area: rs[0].area, status, ms: Math.round(rs.reduce((s, r) => s + r.ms, 0) / rs.length), fails: [...new Set(rs.flatMap((r) => r.fails))], perf: [...new Set(rs.flatMap((r) => r.perf))], notes: [...new Set([...(verdicts.has(name) ? [verdicts.get(name)] : []), ...rs.flatMap((r) => r.notes ?? [])])], shot: rs.find((r) => r.shot)?.shot, runs: rs };
  });
  const count = (s) => rows.filter((r) => r.status === s).length;
  const unrun = picked.map((s) => s.name).filter((n) => !runs.has(n));
  const secs = Math.round((Date.now() - started) / 1000);
  const esc = (s) => String(s).replace(/\|/g, '\\|').replace(/\n/g, ' ');
  const md = [`# e2e ${tier} ${new Date().toISOString()} (${secs} s, ${repeat} round${repeat > 1 ? 's' : ''})`, '',
    `${count('pass')} pass · ${count('FAIL')} FAIL · ${count('FLAKY')} flaky · ${count('known-red')} known red · ${count('green-known')} known red now green · ${rows.length} of ${picked.length} run`, '',
    ...(unrun.length ? [`Not run: ${unrun.join(', ')}`, ''] : []),
    '| scenario | area | result | s | failures | perf | shot |', '|---|---|---|---|---|---|---|',
    ...rows.map((r) => `| ${r.name} | ${r.area} | ${r.status} | ${(r.ms / 1000).toFixed(1)} | ${esc([...r.fails, ...r.notes.map((n) => `note: ${n}`)].join('<br>').slice(0, 600))} | ${esc(r.perf.join('<br>').slice(0, 200))} | ${r.shot ? relative(OUT, r.shot) : ''} |`)].join('\n');
  keep(join(OUT, 'results.md'), md + '\n');
  keep(join(OUT, 'results.json'), JSON.stringify(rows, null, 1));
  return { rows, count, unrun, secs };
}

// What has run, one line each, written as it ends: --resume takes it over and runs only the rest. A red one stays red.
const DONE = join(OUT, 'done.jsonl');
const record = (line) => appendFileSync(DONE, JSON.stringify(line) + '\n');
const had = new Set(), verdicts = new Map();
if (flag('resume')) {
  let lines = [];
  try { lines = readFileSync(DONE, 'utf8').split('\n'); } catch {}
  for (const line of lines) {
    let l;
    try { l = JSON.parse(line); } catch { continue; } // empty, or cut off by the stop
    if (l.alone) verdicts.set(l.name, l.alone);
    else if (picked.some((s) => s.name === l.name) && l.round <= repeat && !had.has(`${l.name} ${l.round}`)) {
      had.add(`${l.name} ${l.round}`);
      (runs.get(l.name) ?? runs.set(l.name, []).get(l.name)).push(l.r);
    }
  }
  console.log(`${had.size} already run (${DONE}); delete it to run them again`);
} else rmSync(DONE, { force: true });

const TIMES = join(ROOT, 'target/e2e/times.json');
let times = {};
try { times = JSON.parse(readFileSync(TIMES, 'utf8')); } catch {}

const jobs = Array.from({ length: repeat }, (_, i) => picked.map((sc) => ({ sc, round: i + 1 }))).flat().filter((j) => !had.has(`${j.sc.name} ${j.round}`));
if (URLS.length === 1 && !parts) {
  let w = await runner(URLS[0]);
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { w.close(); process.exit(130); });
  for (const { sc, round } of jobs) {
    const r = await w.run(sc, round);
    report(sc, r);
    if (r.hung || r.dead) {
      w.close();
      await siteHangs(sc.name);
      if (hung) break;
      w = await runner(URLS[0]);
    }
  }
  w.close();
} else {
  const kids = [];
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => { kids.forEach((k) => k.kill()); process.exit(130); });
  const heard = (k) => new Promise((ok, bad) => {
    const dead = (code) => bad(new Error(`the worker stopped (exit ${code})`));
    k.once('exit', dead); k.once('message', (m) => { k.off('exit', dead); ok(m); });
  });
  const start = async (url) => {
    const k = Object.assign(fork(fileURLToPath(import.meta.url), ['--worker', '--url', url, '--tier', tier, '--out', OUT]), { url });
    kids.push(k);
    const m = await heard(k).catch((e) => ({ why: e.message }));
    if (!m.up) console.error(`e2e: the browser for ${url} did not start: ${m.why}`);
    return m.up ? k : null;
  };
  const again = async (k) => { k.kill(); return start(k.url); };
  const work = async (k, queue) => {
    for (let job; !hung && (k = k.gone ? await again(k) : k) && (job = queue.shift());) {
      const said = heard(k), t0 = Date.now();
      k.send({ name: job.sc.name, round: job.round });
      const r = await said.then((m) => m.r, (e) => ({ name: job.sc.name, area: job.sc.area, round: job.round, fails: [`error: ${e.message}`], perf: [], info: {}, hung: true, ms: Date.now() - t0 }));
      k.gone = r.hung || r.dead;
      report(job.sc, r);
      await siteHangs(job.sc.name);
    }
  };
  // Longest first, so that no long scenario starts last. Kinds that cannot share the machine run alone afterwards.
  jobs.sort((x, y) => (times[y.sc.name] ?? 1e9) - (times[x.sc.name] ?? 1e9));
  const shared = jobs.filter((j) => parts || SIDE_BY_SIDE.has(j.sc.kind ?? 'type')), alone = jobs.filter((j) => !shared.includes(j));
  // Start the browsers one after another: loading a page is the peak of its memory.
  const lanes = [];
  for (const url of URLS) {
    const k = await start(url);
    if (!k) { kids.forEach((x) => x.kill()); process.exit(1); }
    lanes.push(work(k, shared));
  }
  await Promise.all(lanes);
  // one at a time, the shortest first
  await work(kids.find((k) => !k.gone && k.connected) ?? kids[0], alone.reverse());
  if (parts) {
    for (const sc of picked.filter((s) => !verdicts.has(s.name) && runs.get(s.name)?.some((r) => r.status === 'FAIL'))) {
      const k = kids.find((x) => !x.gone && x.connected) ?? await again(kids[0]);
      if (!k) break;
      const said = heard(k);
      k.send({ name: sc.name, round: 0 });
      const r = await said.then((m) => m.r, (e) => ({ fails: [`error: ${e.message}`], hung: true }));
      k.gone = r.hung || r.dead;
      const why = r.fails.length ? `red alone too: ${r.fails[0]}` : 'red only side by side: passed when run again alone (still red)';
      console.log(`alone       ${sc.name}: ${why}`);
      verdicts.set(sc.name, why);
      record({ name: sc.name, alone: why });
    }
  }
  kids.forEach((k) => k.kill());
}
keep(TIMES, JSON.stringify({ ...times, ...Object.fromEntries([...runs].map(([n, rs]) => [n, Math.max(...rs.map((r) => r.ms))])) }));

const { rows, count, unrun, secs } = write();
console.log(`\n${count('pass')}/${rows.length} pass, ${count('FAIL')} fail, ${count('FLAKY')} flaky, ${count('known-red')} known red${count('green-known') ? `, ${count('green-known')} known red now green (remove from known-red.json)` : ''} · ${secs} s · ${join(OUT, 'results.md')}`);
const reds = rows.filter((r) => r.status === 'FAIL' || r.status === 'FLAKY');
if (reds.length) console.log(`red (${reds.length}):\n${reds.map((r) => `  ${r.name}: ${verdicts.get(r.name) ?? r.fails[0]?.slice(0, 200) ?? r.status}`).join('\n')}`);
if (unrun.length) console.log(`${hung ? `${hung} hung. ` : ''}Not run (${unrun.length}; --resume with --out ${OUT} runs them): ${unrun.join(', ')}`);
process.exit(reds.length || unrun.length ? 1 : 0);
