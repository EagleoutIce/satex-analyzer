// The Benchmarks page (bench.html): one summary of speed per release, a grid of plots, and the changes beyond noise,
// from bench/data.json (scripts/bench.py) and bench/compile.json (scripts/bench_compile.py).
export {};

interface Run {
  doc: string; kernel: string; wall: number; cpu?: number | null; peak?: number | null; steps?: number | null; forks?: number | null;
  runs?: number | null; end: boolean; findings?: number | null; stats?: any; timeout?: boolean;
  /** Fastest and slowest of the measured runs, where more than one was measured. */
  spread?: Partial<Record<'cpu' | 'wall' | 'peak', [number, number]>>;
}
interface Entry { version: string; date: string; commit: string; scenario?: string; timing?: string; machine?: Record<string, any>; unmeasured?: string[]; partial?: boolean; runs: Run[] }
type Get = (r: Run) => number | null | undefined;
/** One series over the releases: `level` relative to the first release of its comparable stretch (1), `value` the same
 * in the metric's unit, `ratio` against the release before, `shared` the documents that ratio is over. */
interface Linked { level: (number | null)[]; value: (number | null)[]; ratio: (number | null)[]; shared: number[]; start: boolean[] }
/** `from` and `to`: the geometric means over the `shared` documents, so `factor` is `to / from`. */
interface Change { at: number; scope: string; doc?: boolean; from: number; to: number; factor: number; worse: boolean; measure: 'time' | 'steps'; shared: number }

/** A change counts from here: below it even a figure without noise is not worth a mark. */
const CLEAR = 0.05, DOC_CLEAR = 0.25;
const key = (r: Run) => `${r.doc} (${r.kernel})`;
const time: Get = (r) => r.cpu ?? r.wall;
const steps: Get = (r) => r.steps;
const geo = (l: number[]) => l.length ? Math.exp(l.reduce((s, x) => s + Math.log(x), 0) / l.length) : null;
/** The releases by version, whenever they were measured; each unreleased commit after the releases of its day. */
function ordered<T extends { version: string; date: string }>(e: T[]): T[] {
  const out = e.filter((x) => x.version !== 'unreleased').sort((a, b) => a.version.localeCompare(b.version, 'en', { numeric: true }));
  for (const u of e.filter((x) => x.version === 'unreleased').sort((a, b) => a.date.localeCompare(b.date))) {
    let at = out.length;
    while (at && out[at - 1].date > u.date) at--;
    out.splice(at, 0, u);
  }
  return out;
}
const label = (e: Entry) => e.version === 'unreleased' ? e.commit.slice(0, 7) : e.version;
/** Times compare where both were measured the same way, steps where both ran the same scenario. */
const comparable = (a: Entry, b: Entry, timed: boolean) => (a.scenario ?? null) === (b.scenario ?? null) && (!timed || (a.timing ?? null) === (b.timing ?? null));

const GROUPS: [string, RegExp][] = [
  ['small samples', /^(samples|doc\/site\/examples|tests)\//],
  ['large documents', /\/(big_|thesis\/|math_heavy)/],
  ['graphics and loops', /(tikz|pgf|forest|circuitikz|_loop)/],
  ['classes', /(acmart|elsarticle|ieeetran|llncs|memoir|scr|report|book|beamer|plain)/],
  ['packages', /./],
];
const groupOf = (doc: string) => GROUPS.find(([, re]) => re.test(doc))![0];

/** The values of the runs that reached the end, by document and kernel. */
function values(e: Entry, get: Get, keep: (r: Run) => boolean): Map<string, number> {
  const m = new Map<string, number>();
  for (const r of e.runs) { const v = r.end && keep(r) ? get(r) : null; if (v != null && v > 0) m.set(key(r), v); }
  return m;
}
const shared = (a: Map<string, number>, b: Map<string, number>) => [...b].filter(([k]) => a.has(k)).map(([k, v]) => [k, v / a.get(k)!] as const);

/** A series chained release by release: each step is the geometric mean of the ratios over the documents both
 * releases have, so a document that is new or missing moves nothing. A step that cannot be compared starts anew. */
function linked(entries: Entry[], get: Get, keep: (r: Run) => boolean = () => true, timed = false): Linked {
  const n = entries.length, out: Linked = { level: Array(n).fill(null), value: Array(n).fill(null), ratio: Array(n).fill(null), shared: Array(n).fill(0), start: Array(n).fill(false) };
  const maps = entries.map((e) => values(e, get, keep));
  let last = -1;
  const stretches: number[][] = [];
  maps.forEach((m, i) => {
    if (!m.size) return;
    const both = last >= 0 && comparable(entries[last], entries[i], timed) ? shared(maps[last], m) : [];
    if (both.length) {
      out.ratio[i] = geo(both.map((p) => p[1])); out.shared[i] = both.length;
      out.level[i] = out.level[last]! * out.ratio[i]!;
      stretches[stretches.length - 1].push(i);
    } else { out.level[i] = 1; out.start[i] = true; stretches.push([i]); }
    last = i;
  });
  // in units: the newest release of a stretch at the geometric mean of its own documents
  for (const s of stretches) {
    const end = s[s.length - 1], unit = geo([...maps[end].values()])! / out.level[end]!;
    for (const i of s) out.value[i] = out.level[i]! * unit;
  }
  return out;
}

/** The lines through `values`: `runs` of neighbouring releases, and `bridges` over releases without a value. None crosses
 * into a release of `breaks`, which is not comparable with the one before. */
function stretches(values: (number | null)[], breaks: Set<number>): { runs: number[][]; bridges: [number, number][] } {
  const runs: number[][] = [], bridges: [number, number][] = [];
  let last = -1, cut = false;
  values.forEach((v, i) => {
    cut ||= breaks.has(i);
    if (v == null) return;
    const joined = last >= 0 && !cut;
    if (joined && last === i - 1) runs[runs.length - 1].push(i);
    else {
      if (joined) bridges.push([last, i]);
      runs.push([i]);
    }
    last = i; cut = false;
  });
  return { runs, bridges };
}

/** Which earlier release with runs each release compares to is not comparable with it: a new stretch starts. */
function breaks(entries: Entry[], timed: boolean): Set<number> {
  const out = new Set<number>();
  let last: Entry | null = null;
  entries.forEach((e, i) => { if (!e.runs.length) return; if (last && !comparable(last, e, timed)) out.add(i); last = e; });
  return out;
}

/** The sum of `get` over the documents that every release of a comparable stretch has a value for. */
function summed(entries: Entry[], get: Get, keep: (r: Run) => boolean = () => true, timed = false) {
  const maps = entries.map((e) => new Map(e.runs.filter((r) => keep(r) && get(r) != null).map((r) => [key(r), get(r)!])));
  const value: (number | null)[] = Array(entries.length).fill(null), count: number[] = Array(entries.length).fill(0), cut = breaks(entries, timed);
  let stretch: number[] = [];
  const close = () => {
    const among = stretch.length ? [...maps[stretch[0]].keys()].filter((k) => stretch.every((i) => maps[i].has(k))) : [];
    if (among.length) for (const i of stretch) { value[i] = among.reduce((s, k) => s + maps[i].get(k)!, 0); count[i] = among.length; }
    stretch = [];
  };
  maps.forEach((m, i) => { if (cut.has(i)) close(); if (m.size) stretch.push(i); });
  close();
  return { value, count, cut };
}

/** The documents of both releases that newly reach their end, and those that no longer do. Neither is in a ratio. */
function ends(a: Entry, b: Entry) {
  const before = new Map(a.runs.map((r) => [key(r), r.end]));
  return { stuck: b.runs.filter((r) => !r.end && before.get(key(r)) === false).map(key), gained: b.runs.filter((r) => r.end && before.get(key(r)) === false).map(key), lost: b.runs.filter((r) => !r.end && before.get(key(r)) === true).map(key) };
}

/** The documents that moved most between two releases, the furthest first. */
function movers(a: Entry, b: Entry, get: Get, n = 5): [string, number][] {
  return shared(values(a, get, () => true), values(b, get, () => true)).map(([k, v]) => [k, v] as [string, number])
    .filter(([, v]) => Math.abs(v - 1) >= CLEAR).sort((x, y) => Math.abs(Math.log(y[1])) - Math.abs(Math.log(x[1]))).slice(0, n);
}

/** The clear changes of each release against the one before. Time where both have repeated runs (the change must
 * exceed their spread), else steps, which have no noise. */
function changes(entries: Entry[]): Change[] {
  const out: Change[] = [], measured = entries.map((e, i) => i).filter((i) => entries[i].runs.length);
  for (let n = 1; n < measured.length; n++) {
    const i = measured[n], a = entries[measured[n - 1]], b = entries[i];
    const spreads = comparable(a, b, true) && a.runs.some((r) => r.spread) && b.runs.some((r) => r.spread);
    if (!spreads && !comparable(a, b, false)) continue;
    const before = new Map(a.runs.filter((r) => r.end).map((r) => [key(r), r]));
    const pairs = b.runs.flatMap((r) => {
      const o = r.end ? before.get(key(r)) : undefined;
      if (!o) return [];
      if (spreads) {
        const s = o.spread?.cpu, t = r.spread?.cpu, x = time(o), y = time(r);
        return s && t && x && y && s[0] > 0 && t[0] > 0 ? [{ r, x, y, ratio: y / x, low: t[0] / s[1], high: t[1] / s[0] }] : [];
      }
      const x = steps(o), y = steps(r);
      return x && y ? [{ r, x, y, ratio: y / x, low: y / x, high: y / x }] : [];
    });
    const measure = spreads ? 'time' as const : 'steps' as const;
    const judge = (l: typeof pairs, scope: string, least: number, doc = false) => {
      const ratio = geo(l.map((p) => p.ratio));
      if (ratio == null || Math.abs(Math.log(ratio)) < Math.log(1 + least)) return;
      // beyond the noise: even the unluckiest reading of the runs says the same
      if (ratio > 1 ? geo(l.map((p) => p.low))! <= 1 : geo(l.map((p) => p.high))! >= 1) return;
      out.push({ at: i, scope, doc, from: geo(l.map((p) => p.x))!, to: geo(l.map((p) => p.y))!, factor: ratio, worse: ratio > 1, measure, shared: l.length });
    };
    judge(pairs, 'all documents', CLEAR);
    for (const [g] of GROUPS) judge(pairs.filter((p) => groupOf(p.r.doc) === g), g, CLEAR);
    for (const p of pairs) judge([p], key(p.r), DOC_CLEAR, true);
  }
  return out;
}

const percent = (x: number) => `${Math.round(Math.abs(x - 1) * 100)}%`;
const WORDS = { time: ['more time', 'less time'], steps: ['more steps', 'fewer steps'], memory: ['more memory', 'less memory'] };
/** A ratio new/old in words, the percentage of the old figure: `12% more time`, `19% fewer steps`. */
const factor = (x: number, measure: keyof typeof WORDS = 'time') => Math.abs(x - 1) < 0.005 ? 'unchanged' : `${percent(x)} ${WORDS[measure][x > 1 ? 0 : 1]}`;

/** The entries with each release after the first measured one that has no figures added, without runs. */
function unmeasured(entries: Entry[], releases: [string, string][]): Entry[] {
  const have = new Set(entries.map((e) => e.version)), from = entries[0]?.date ?? '';
  return ordered([...releases.filter(([v, date]) => !have.has(v) && date > from).map(([version, date]) => ({ version, date, commit: '', runs: [] })), ...entries]);
}

/** Marks a series' releases from the ratios it prints, so a mark never says other than its number. `real` rejects a
 * ratio that repeated runs put within the noise. */
const marks = (ratio: (number | null)[], real: (i: number, worse: boolean) => boolean = () => true) =>
  new Map(ratio.flatMap((v, i) => v != null && Math.abs(v - 1) >= CLEAR && real(i, v > 1) ? [[i, v > 1] as [number, boolean]] : []));

const B = { marks, ordered, label, groupOf, linked, stretches, summed, ends, movers, changes, factor, comparable, breaks, unmeasured, GROUPS };
(self as any).satexBench = B;

// ---------------------------------------------------------------- the page

const $ = (id: string) => document.getElementById(id) as any;
const esc = (s: unknown) => self.satexEsc(s);
const num = (v: number) => v >= 1e9 ? `${+(v / 1e9).toPrecision(3)}G` : v >= 1e6 ? `${+(v / 1e6).toPrecision(3)}M` : v >= 1e4 ? `${+(v / 1e3).toPrecision(3)}k` : `${+v.toPrecision(3)}`;
const secs = (v: number) => !v ? '0' : v < 1 ? `${Math.round(v * 1e3)} ms` : `${v.toFixed(v < 100 ? 2 : 0)} s`;
const COLORS = ['--c4', '--c6', '--c5', '--c3', '--c0', '--fg'], DASHES = ['', '7 3', '2 3', '9 3 2 3', '1 4', '14 4'];

interface Series { id: string; name: string; values: (number | null)[]; band?: ([number, number] | null)[]; color?: string; dash?: string; marks?: Map<number, boolean>; count?: number[] }
interface Spec { log?: boolean; missing?: Set<number>; labels: string[]; tips: string[]; series: Series[]; fmt: (v: number) => string; breaks: Set<number>; minor: Map<number, string>; h: number; band?: boolean; ref?: number; ratios?: (string | null)[]; name: string; pick?: (i: number) => void }

/** A line plot at the width of its box. One tab stop; the arrow keys walk the releases. */
function plot(box: HTMLElement, s: Spec) {
  const w = Math.max(260, Math.floor(box.clientWidth)), h = s.h, l = 46, r = 12, t = 22, b = s.ratios ? 54 : 24, n = s.labels.length;
  const all = s.series.flatMap((q) => [...q.values, ...(s.band ? (q.band ?? []).flatMap((p) => p ?? []) : [])]).filter((v): v is number => v != null);
  if (!all.length) { box.innerHTML = '<p class="b-none">No data for this.</p>'; return; }
  const top = Math.max(...all, s.ref ?? 0) * 1.12 || 1, low = Math.min(...all.filter((v) => v > 0));
  const log = !!s.log && low < top;
  const step0 = 10 ** Math.floor(Math.log10(top / 4)), stp = [1, 2, 2.5, 5, 10].map((m) => m * step0).find((m) => m >= top / 4)!;
  const floor = log ? 10 ** Math.floor(Math.log10(low)) : 0, max = log ? 10 ** Math.ceil(Math.log10(top)) : Math.ceil(top / stp) * stp;
  // every decade, or every second or third where they would crowd
  const decades = log ? Math.round(Math.log10(max / floor)) : 0, each = Math.max(1, Math.ceil(decades / 5));
  const ticks = log ? Array.from({ length: decades + 1 }, (_, i) => floor * 10 ** i).filter((_, i) => (decades - i) % each === 0) : Array.from({ length: Math.round(max / stp) + 1 }, (_, i) => i * stp);
  const pad = Math.min(24, (w - l - r) / (2 * n));
  const x = (i: number) => n < 2 ? (l + w - r) / 2 : l + pad + i * (w - l - r - 2 * pad) / (n - 1);
  const y = (v: number) => t + (h - t - b) * (1 - (log ? Math.log(Math.max(v, floor) / floor) / Math.log(max / floor) : v / max));
  const band = n < 2 ? w - l - r : (w - l - r - 2 * pad) / (n - 1);
  let g = '';
  for (const v of ticks) g += `<line class="b-grid" x1="${l}" x2="${w - r}" y1="${y(v)}" y2="${y(v)}"/><text x="${l - 6}" y="${y(v) + 4}" text-anchor="end">${esc(s.fmt(+v.toPrecision(6)))}</text>`;
  for (const [i, name] of s.minor) g += `<line class="b-minor" x1="${x(i)}" x2="${x(i)}" y1="${t - 6}" y2="${h - b}"/><text x="${x(i) + 3}" y="${t - 9}">${esc(name)}.x</text>`;
  for (const i of s.missing ?? []) g += `<text class="b-missing" transform="translate(${x(i) + 4} ${t + 14}) rotate(-90)" text-anchor="end">not measured</text>`;
  if (s.ratios) for (const i of s.breaks) if (i) g += `<line class="b-cut" x1="${x(i) - band / 2}" x2="${x(i) - band / 2}" y1="${t + 8}" y2="${h - b}"/><text class="b-missing" transform="translate(${x(i) - band / 2 + 12} ${t + 14}) rotate(-90)" text-anchor="end">measured differently</text>`;
  if (s.ref != null) g += `<line class="b-ref" x1="${l}" x2="${w - r}" y1="${y(s.ref)}" y2="${y(s.ref)}"/>`;
  const wide = Math.max(...s.labels.map((v) => v.length)) * 6.6 + 8;
  const rows = s.ratios && wide > band && wide <= 2 * band ? 2 : 1, every = rows === 2 ? 1 : Math.max(1, Math.ceil(wide / band));
  g += s.labels.map((v, i) => (n - 1 - i) % every ? '' : `<text x="${x(i)}" y="${h - b + 17 + ((n - 1 - i) % rows) * 12}" text-anchor="middle">${esc(v)}</text>`).join('');
  s.series.forEach((q) => {
    const paint = `stroke:var(${q.color})`;
    const { runs, bridges } = stretches(q.values, s.breaks);
    if (s.band && q.band) for (const run of runs) {
      const in_ = run.filter((i) => q.band![i]);
      if (in_.length > 1) g += `<path class="b-band" style="fill:var(${q.color})" d="M${in_.map((i) => `${x(i)},${y(q.band![i]![1])}`).join('L')}L${[...in_].reverse().map((i) => `${x(i)},${y(q.band![i]![0])}`).join('L')}Z"/>`;
    }
    for (const [i, j] of bridges) g += `<path class="b-bridge" style="${paint}" d="M${x(i).toFixed(1)},${y(q.values[i]!).toFixed(1)}L${x(j).toFixed(1)},${y(q.values[j]!).toFixed(1)}"/>`;
    for (const run of runs) g += `<path class="b-line" style="${paint}" stroke-dasharray="${q.dash}" d="M${run.map((i) => `${x(i).toFixed(1)},${y(q.values[i]!).toFixed(1)}`).join('L')}"/>`;
    q.values.forEach((v, i) => {
      if (v == null) return;
      g += `<circle class="b-dot" style="fill:var(${q.color})" cx="${x(i)}" cy="${y(v)}" r="3"/>`;
      const worse = q.marks?.get(i);
      if (worse !== undefined) {
        const cy = y(v) + (worse ? -10 : 10);
        g += `<path class="b-mark ${worse ? 'worse' : 'better'}" d="${worse ? `M${x(i)},${cy - 6}l6,10h-12z` : `M${x(i)},${cy + 6}l6,-10h-12z`}"/>`;
      }
    });
  });
  // the changes stand in a row of their own under the releases, where no line passes
  const own = s.series[0].marks;
  if (s.ratios && band >= 46) g += s.ratios.map((v, i) => v ? `<text class="b-ratio${own?.has(i) ? (own.get(i) ? ' worse' : ' better') : ''}" x="${x(i)}" y="${h - 7}" text-anchor="middle">${esc(v)}</text>` : '').join('');
  const hits = s.labels.map((_, i) => `<g class="b-hit" data-i="${i}" role="img" tabindex="${i === n - 1 ? 0 : -1}" aria-label="${esc(s.tips[i])}"><rect x="${x(i) - Math.min(band, w) / 2}" y="${t - 6}" width="${Math.min(band, w)}" height="${h - t - b + 6}"/></g>`).join('');
  const table = `<div class="b-sr"><table><caption>${esc(s.name)}</caption><thead><tr><th scope="col">Release</th>${s.series.map((q) => `<th scope="col">${esc(q.name)}</th>`).join('')}</tr></thead><tbody>${s.labels.map((v, i) => `<tr><th scope="row">${esc(v)}</th>${s.series.map((q) => `<td>${q.values[i] == null ? 'no data' : esc(s.fmt(q.values[i]!))}${q.marks?.has(i) ? (q.marks.get(i) ? ', worse' : ', better') : ''}</td>`).join('')}</tr>`).join('')}</tbody></table></div>`;
  box.innerHTML = `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="group" aria-label="${esc(s.name)}. Arrow keys walk the releases.">${g}${hits}</svg>${table}`;
  const cols = [...box.querySelectorAll<SVGGElement>('.b-hit')];
  const pick = (i: number) => s.pick?.(i);
  cols.forEach((c, i) => {
    c.addEventListener('pointerenter', () => pick(i));
    c.addEventListener('click', () => pick(i));
    c.addEventListener('focus', () => { for (const o of cols) o.setAttribute('tabindex', '-1'); c.setAttribute('tabindex', '0'); pick(i); });
    c.addEventListener('keydown', (e: KeyboardEvent) => {
      const to = e.key === 'ArrowLeft' ? i - 1 : e.key === 'ArrowRight' ? i + 1 : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : null;
      if (to == null) return;
      e.preventDefault();
      cols[Math.max(0, Math.min(n - 1, to))].focus();
    });
  });
}

interface Tile { log?: boolean; id: string; title: string; what: string; how: string; unit: string; fmt: (v: number) => string; labels?: string[]; series: (k: (r: Run) => boolean) => Series[]; note?: string }

async function page() {
  const get = async (url: string) => { try { return await (await fetch(url)).json(); } catch { return []; } };
  const meta = JSON.parse($('b-meta').textContent);
  const measuredData: Entry[] = ordered(await get(`${meta.root}bench/data.json`)), data = unmeasured(measuredData, meta.releases), compile: any[] = ordered(await get(`${meta.root}bench/compile.json`));
  if (!measuredData.length) { $('b-note').textContent = 'No benchmark data yet. Run python3 scripts/bench.py --build and rebuild the site.'; $('b-app').hidden = true; return; }
  const n = data.length, last = measuredData[measuredData.length - 1], lastAt = data.indexOf(last), labels = data.map(label);
  const kernels = [...new Set(data.flatMap((e) => e.runs.map((r) => r.kernel)))];
  const docs = new Set(data.flatMap((e) => e.runs.map((r) => r.doc)));
  const anySpread = data.some((e) => e.runs.some((r) => r.spread));
  const found = changes(data);
  const minorOf = (v: string) => /^(\d+\.\d+)\./.exec(v)?.[1];
  const missing = new Set(data.flatMap((e, i) => e.runs.length ? [] : [i]));
  /** The measured release before the one at `i`, or -1. */
  const prior = (i: number) => { let j = i - 1; while (j >= 0 && !data[j].runs.length) j--; return j; };
  const minors = (list: Entry[]) => new Map(list.flatMap((e, i) => { const m = minorOf(e.version), before = list.slice(0, i).map((o) => minorOf(o.version)).filter(Boolean).pop(); return m && before && m !== before ? [[i, m] as [number, string]] : []; }));

  const state = { view: 'abs', smooth: 1, band: false, kernel: '', off: new Set<string>(), linear: new Set<string>(), folded: new Set<string>(), at: lastAt };
  const read = () => {
    const u = new URLSearchParams(location.hash.slice(1));
    state.view = u.get('view') === 'rel' ? 'rel' : 'abs';
    state.smooth = Math.min(5, Math.max(1, Number(u.get('smooth')) || 1));
    state.band = anySpread && u.get('band') === '1';
    state.kernel = kernels.includes(u.get('engine') ?? '') ? u.get('engine')! : '';
    state.off = new Set((u.get('off') ?? '').split('~').filter(Boolean));
    state.linear = new Set((u.get('lin') ?? '').split('~').filter(Boolean));
    state.folded = new Set((u.get('fold') ?? '').split('~').filter(Boolean));
  };
  const address = () => {
    const u = new URLSearchParams();
    if (state.view === 'rel') u.set('view', 'rel');
    if (state.smooth > 1) u.set('smooth', String(state.smooth));
    if (state.band) u.set('band', '1');
    if (state.kernel) u.set('engine', state.kernel);
    if (state.off.size) u.set('off', [...state.off].join('~'));
    if (state.linear.size) u.set('lin', [...state.linear].join('~'));
    if (state.folded.size) u.set('fold', [...state.folded].join('~'));
    return u.toString();
  };
  const remember = () => history.replaceState(null, '', address() ? `#${address()}` : location.pathname + location.search);
  const keep = () => (r: Run) => !state.kernel || r.kernel === state.kernel;

  const commit = (c: string) => { const h = c.split('+')[0]; return h ? `<a href="${esc(meta.repository)}/commit/${esc(h)}"><code>${esc(c)}</code></a>` : ''; };
  const changelog = (e: Entry) => `<a href="${esc(meta.root)}changelog.html#${esc(meta.anchors[e.version] ?? 'unreleased')}">changelog</a>`;
  const entriesOf = (id: string) => id === 'compile' ? compile : data;

  const byGroup = (get_: Get, timed: boolean, scale = 1) => (k: (r: Run) => boolean, measure?: 'time' | 'steps'): Series[] => GROUPS.map(([g], c) => {
    const keep_ = (r: Run) => k(r) && groupOf(r.doc) === g, s = linked(data, get_, keep_, timed);
    const pick = state.view === 'rel' ? s.level : s.value.map((v) => v == null ? null : v * scale);
    const marks = new Map(found.filter((c2) => c2.scope === g && c2.measure === measure && !state.kernel).map((c2) => [c2.at, c2.worse]));
    // the band: the fastest and the slowest run of each document, against the one that counts
    const band = get_ === time && anySpread ? data.map((e, i) => {
      const rs = e.runs.filter((r) => keep_(r) && r.end && r.spread?.cpu && time(r));
      const lo = geo(rs.map((r) => r.spread!.cpu![0] / time(r)!).filter((v) => v > 0)), hi = geo(rs.map((r) => r.spread!.cpu![1] / time(r)!));
      return pick[i] != null && lo && hi ? [pick[i]! * lo, pick[i]! * hi] as [number, number] : null;
    }) : undefined;
    return { id: g, name: g, values: pick, band, marks, color: COLORS[c], dash: DASHES[c] };
  });
  const sums = (list: [string, string, Get][], timed = false) => (k: (r: Run) => boolean): Series[] => list.map(([id, name, get_], c) => {
    const { value: v, count, cut } = summed(data, get_, k, timed);
    let first: number | null = null;
    const values = state.view === 'rel' ? v.map((x, i) => { if (cut.has(i)) first = null; if (x != null && x > 0) first ??= x; return x == null || !first ? null : x / first; }) : v;
    return { id, name, values, count, color: COLORS[c], dash: DASHES[c] };
  });
  const timeSeries = byGroup(time, true), stepSeries = byGroup(steps, false), memSeries = byGroup((r) => r.peak, false);

  // compile: per scenario the geometric mean of satex/latexmk over the builds every measurement has
  const SCEN: [string, string][] = [['cold', 'cold build'], ['warm', 'rebuild, no change'], ['edit', 'rebuild after an edit']];
  const builds = (e: any, s: string) => {
    const m = new Map<string, number>(), tool = e.summary?.tool ?? 'satex-build';
    const wall = new Map<string, number>(e.runs.filter((r: any) => r.ok && r.scenario === s).map((r: any) => [`${r.doc} ${r.engine} ${r.tool}`, r.wall.median]));
    for (const r of e.runs) if (r.scenario === s && r.tool === tool && r.ok) { const l = wall.get(`${r.doc} ${r.engine} latexmk`); if (l && (!state.kernel || r.engine === state.kernel)) m.set(`${r.doc} ${r.engine}`, r.wall.median / l); }
    return m;
  };
  const compileSeries = (): Series[] => SCEN.map(([s, name], c) => {
    const maps = compile.map((e) => builds(e, s)), among = maps.length ? [...maps[0].keys()].filter((k) => maps.every((m) => m.has(k))) : [];
    const v = maps.map((m) => geo(among.map((k) => m.get(k)!))), first = v.find((x) => x != null);
    return { id: s, name, values: state.view === 'rel' ? v.map((x) => x == null ? null : x / first!) : v, color: COLORS[c], dash: DASHES[c] };
  });

  const tiles: Tile[] = [
    { id: 'time', title: 'Time per document group', what: 'one satex lint of one document', how: 'geometric mean', unit: 's', fmt: secs, series: (k) => timeSeries(k, 'time') },
    { id: 'steps', title: 'Steps', what: 'work of the interpreter, the same on every machine', how: 'geometric mean per run', unit: 'steps', fmt: num, series: (k) => stepSeries(k, 'steps') },
    { id: 'memory', title: 'Peak memory', what: 'largest memory of one run', how: 'geometric mean per run', unit: 'MiB', fmt: num, series: (k) => memSeries(k) },
    { id: 'passes', title: 'Passes', what: 'build passes until nothing changes', how: 'sum over the runs every comparable release has', unit: 'count', fmt: num, series: sums([['passes', 'passes', (r) => r.runs]]) },
    { id: 'forks', title: 'Forks', what: 'paths split at conditions SaTeX cannot decide', how: 'sum over the runs every comparable release has', unit: 'count', fmt: num, series: sums([['forks', 'forks', (r) => r.stats?.forks ?? r.forks]]) },
    { id: 'phases', log: true, title: 'Time per phase', what: 'where the run spends its time', how: 'sum over the runs every comparable release has', unit: 's', fmt: secs, series: sums([['document', 'mouth and stomach'], ['lint', 'linting'], ['format', 'kernel format'], ['discovery', 'discovery'], ['hooks', 'hooks']].map(([p, name]) => [p, name, (r: Run) => r.stats?.phases_ms ? (r.stats.phases_ms[p] ?? 0) / 1e3 : null] as [string, string, Get]), true) },
    { id: 'precision', log: true, title: 'Imprecise spots', what: 'places where SaTeX over-approximates', how: 'sum over the runs every comparable release has', unit: 'spots', fmt: num, series: sums(['imprecision', 'unsupported', 'assumption'].map((d) => [d, d, (r: Run) => r.stats?.diagnostics?.[d]] as [string, string, Get])) },
    ...(compile.length ? [{ id: 'compile', title: 'Compile against latexmk', what: 'satex compile time as a share of latexmk’s', how: 'geometric mean over shared builds', unit: '1 = latexmk', fmt: (v: number) => `${v.toFixed(2)}`, series: compileSeries } as Tile] : []),
  ];

  const smoothed = (v: (number | null)[], breaks: Set<number>) => state.smooth < 2 ? v : v.map((x, i) => {
    if (x == null) return null;
    const l = [x];
    for (let j = i - 1; j >= 0 && l.length < state.smooth && !breaks.has(j + 1); j--) if (v[j] != null) l.push(v[j]!);
    return l.reduce((a, b) => a + b) / l.length;
  });
  
  let visible: [string, string, string, number][] = [];
  function tile(t: Tile) {
    const el = $(`b-t-${t.id}`), box = el.querySelector('.b-plot'), list = entriesOf(t.id), names = list.map(label);
    const cut = t.id === 'compile' ? new Set<number>() : breaks(list, t.id === 'time' || t.id === 'phases');
    const series = t.series(keep()).filter((s) => s.values.some((v) => v != null));
    el.querySelector('.b-chips').innerHTML = series.map((s) => `<button type="button" data-chip="${esc(`${t.id}.${s.id}`)}" aria-pressed="${!state.off.has(`${t.id}.${s.id}`)}"><svg viewBox="0 0 22 8" aria-hidden="true"><path style="stroke:var(${s.color})" stroke-dasharray="${s.dash}" d="M0 4h22"/></svg>${esc(s.name)}</button>`).join('');
    el.querySelector('.b-unit').textContent = state.view === 'rel' ? '1 = first comparable' : t.unit;
    if (state.folded.has(t.id)) return;
    const shown = series.filter((s) => !state.off.has(`${t.id}.${s.id}`)).map((s) => ({ ...s, values: smoothed(s.values, cut) }));
    const fmt = state.view === 'rel' ? (v: number) => `${v.toFixed(2)}×` : t.fmt;
    for (const s of shown) s.values.forEach((v, i) => { if (v != null) visible.push([names[i], t.title, s.name, v]); });
    const read_ = el.querySelector('.b-read');
    const say = (i: number) => `${names[i]}: ${t.id !== 'compile' && missing.has(i) ? 'not measured, ' : ''}${shown.filter((s) => s.values[i] != null).map((s) => `${s.name} ${fmt(s.values[i]!)}${s.count ? ` over ${s.count[i]} runs` : ''}${s.marks?.has(i) ? (s.marks.get(i) ? ' ▲ worse' : ' ▼ better') : ''}`).join(', ') || 'no data'}`;
    read_.textContent = say(t.id === 'compile' ? names.length - 1 : lastAt);
    plot(box, { labels: names, tips: names.map((_, i) => say(i)), series: shown, fmt, log: t.log && !state.linear.has(t.id), breaks: cut, missing: t.id === 'compile' ? undefined : missing, minor: minors(list), h: 210, band: state.band, name: t.title, pick: (i) => { read_.textContent = say(i); } });
  }

  const amount = (v: number, m: 'time' | 'steps') => m === 'time' ? secs(v) : num(v);
  const changeLine = (c: Change) => `<li class="${c.worse ? 'worse' : 'better'}"><span aria-hidden="true">${c.worse ? '▲' : '▼'}</span> <b>${c.worse ? 'worse' : 'better'}</b> ${esc(c.scope)}: ${esc(amount(c.from, c.measure))} → ${esc(amount(c.to, c.measure))}${c.measure === 'steps' ? ' steps' : ''}, ${esc(factor(c.factor, c.measure))}${c.doc ? '' : ` <small>(mean of ${c.shared} shared ${c.shared === 1 ? 'run' : 'runs'})</small>`}</li>`;
  const lostLine = (doc: string) => `<li class="worse"><span aria-hidden="true">▲</span> <b>worse</b> ${esc(doc)}: no longer reaches the end</li>`;
  /** One release against the measured one before: what got worse first, and a plain word where nothing did. */
  const release = (at: number) => {
    const j = prior(at), a = data[j], b = data[at];
    const judged = comparable(a, b, false) || (comparable(a, b, true) && a.runs.some((r) => r.spread) && b.runs.some((r) => r.spread));
    const l = found.filter((c) => c.at === at).sort((a, b) => Number(!a.worse) - Number(!b.worse) || Number(!!a.doc) - Number(!!b.doc) || Math.abs(Math.log(b.factor)) - Math.abs(Math.log(a.factor)));
    const lost = ends(a, b).lost.filter((d) => !state.kernel || d.endsWith(`(${state.kernel})`));
    const lines = [...lost.map(lostLine), ...l.map(changeLine)], regressed = lost.length + l.filter((c) => c.worse).length;
    const verdict = !judged ? `: measured differently, so only runs that stopped finishing count${lost.length ? '' : '. None did'}` : regressed ? '' : ': no regressions';
    // what neither release finishes is no change, and still worth knowing beside "no regressions"
    const stuck = ends(a, b).stuck.filter((d) => !state.kernel || d.endsWith(`(${state.kernel})`)).length;
    const still = at === lastAt && stuck ? `<p class="b-what">${count(stuck, 'run reaches', 'runs reach')} the end in neither release.</p>` : '';
    return `<h4>${esc(labels[at])} against ${esc(labels[j])}${verdict}</h4>${still}${lines.length ? `<ul>${lines.slice(0, 6).join('')}</ul>${lines.length > 6 ? `<details><summary>${lines.length - 6} more in ${esc(labels[at])}</summary><ul>${lines.slice(6).join('')}</ul></details>` : ''}` : ''}`;
  };
  const count = (l: number, one: string, many: string) => l ? `${l} ${l === 1 ? one : many}` : '';

  function summary() {
    const s = linked(data, time, keep(), true);
    const noisy = (i: number) => data[i].runs.some((r) => r.spread) && !!data[prior(i)]?.runs.some((r) => r.spread);
    const own = marks(s.ratio, (i, worse) => !noisy(i) || found.some((c) => c.at === i && c.scope === 'all documents' && c.measure === 'time' && c.worse === worse));
    const cut = breaks(data, true);
    const before = (i: number) => { let j = i - 1; while (j >= 0 && s.level[j] == null) j--; return j; };
    const survived = (i: number) => {
      const j = prior(i);
      if (j < 0 || !data[i].runs.length) return '';
      const e = ends({ ...data[j], runs: data[j].runs.filter(keep()) }, { ...data[i], runs: data[i].runs.filter(keep()) });
      const l = [count(e.gained.length, 'more run reaches the end', 'more runs reach the end'), count(e.lost.length, 'run no longer reaches the end', 'runs no longer reach the end')].filter(Boolean);
      return l.length ? `${l.join(', ')}. Only runs that reach the end in both are compared.` : '';
    };
    const sentence = (i: number) => !data[i].runs.length ? 'not measured' : s.level[i] == null ? 'no run reached the end' : s.ratio[i] == null
      ? (cut.has(i) ? 'measured differently, so not compared with the release before' : 'nothing to compare with')
      : `${factor(s.ratio[i]!)} than ${labels[before(i)]}, ${s.shared[i]} shared runs`;
    /** The geometric mean per run of both releases over the documents they share: its ratio is the step. */
    const figures = (i: number) => {
      if (s.ratio[i] == null) return '';
      const at = (e: Entry) => new Map(e.runs.filter((r) => r.end && keep()(r) && time(r)).map((r) => [key(r), time(r)!]));
      const a = at(data[before(i)]), b = at(data[i]), among = [...b.keys()].filter((k) => a.has(k));
      // to the millisecond, so the percentage follows from the two figures
      return `${geo(among.map((k) => a.get(k)!))!.toFixed(3)} s → ${geo(among.map((k) => b.get(k)!))!.toFixed(3)} s per run (geometric mean)`;
    };
    const detail = (i: number) => {
      const e = data[i], moved = s.ratio[i] != null ? movers(data[before(i)], { ...e, runs: e.runs.filter(keep()) }, time) : [];
      const left = e.unmeasured?.length ? `<p>${count(e.unmeasured.length, 'run is', 'runs are')} missing from this entry.</p>` : '';
      $('b-read').innerHTML = `<p class="b-head"><b>${esc(labels[i])}</b> ${esc(e.date)}${e.commit ? ` · ${commit(e.commit)}` : ''} · ${changelog(e)}</p><p>${esc(sentence(i))}.</p>${[figures(i), survived(i)].filter(Boolean).map((t) => `<p>${esc(t)}</p>`).join('')}${left}${moved.length ? `<p>Moved most:</p><ul>${moved.map(([k, v]) => `<li><span aria-hidden="true">${v > 1 ? '▲' : '▼'}</span> ${esc(k)}: <span class="b-factor">${esc(factor(v))}</span></li>`).join('')}</ul>` : ''}`;
    };
    plot($('b-sum'), { labels, tips: labels.map((v, i) => `${v}, ${data[i].date}: ${sentence(i)}`), series: [{ id: 'all', name: 'time', values: s.level, marks: own, color: '--c4', dash: '' }], fmt: (v) => `${+v.toFixed(2)}×`, breaks: cut, missing, minor: minors(data), h: 270, ref: 1, ratios: s.ratio.map((v) => v == null ? null : Math.abs(v - 1) < 0.005 ? '±0%' : `${v > 1 ? '+' : '−'}${percent(v)}`), name: 'Speed per release', pick: detail });
    detail(lastAt);
    const newest = s.ratio[lastAt], same = newest != null && Math.abs(newest - 1) < 0.005;
    // where the times do not compare, the steps may
    const work = newest == null && prior(lastAt) >= 0 ? linked(data, steps, keep()).ratio[lastAt] : null;
    $('b-now').innerHTML = `<b>${esc(labels[lastAt])}</b> ${newest == null ? esc(measuredData.length < 2 ? 'is the only measured release so far. A comparison needs two.' : work == null ? 'is not comparable with the release before.' : `was timed differently than ${labels[before(lastAt)]}. In steps, which compare, it needs ${Math.abs(work - 1) < 0.005 ? 'the same' : factor(work, 'steps')}.`) : `takes <b class="${same ? '' : newest > 1 ? 'worse' : 'better'}">${esc(same ? 'the same time as' : `${factor(newest)} than`)}</b> ${esc(labels[before(lastAt)])}.`}${lastAt < n - 1 ? ` <span>${esc(labels[n - 1])} is not measured.</span>` : ''}`;
    const ats = data.map((e, i) => i).filter((i) => data[i].runs.length && prior(i) >= 0).reverse();
    $('b-changes').innerHTML = ats.length ? `${ats.slice(0, 3).map(release).join('')}${ats.length > 3 ? `<details><summary>Earlier releases</summary>${ats.slice(3).map(release).join('')}</details>` : ''}` : '<p>A comparison needs two releases.</p>';
  }

  function table() {
    const e = data[state.at], before = data[prior(state.at)];
    const old = new Map((before && comparable(before, e, false) ? before.runs : []).map((r) => [key(r), r]));
    const COLS: [string, (r: Run) => unknown, (v: any) => string][] = [['Time', time, secs], ['Memory', (r) => r.peak, (v) => `${num(v)} MiB`], ['Steps', steps, num], ['Passes', (r) => r.runs, num], ['Forks', (r) => r.stats?.forks ?? r.forks, num], ['Findings', (r) => r.findings, num]];
    const rows = e.runs.filter(keep()).map((r) => {
      const o = old.get(key(r)), d = o?.end && r.end && o.steps && r.steps ? `${num(o.steps)} → ${num(r.steps)}, ${factor(r.steps / o.steps, 'steps')}` : '';
      return `<tr><td>${esc(r.doc)}</td><td>${esc(r.kernel)}</td>${COLS.map(([, g, f]) => { const v = g(r); return `<td>${v == null ? '–' : esc(f(v))}</td>`; }).join('')}<td>${esc(d)}</td><td>${r.timeout ? 'timeout' : r.end ? 'yes' : 'no'}</td></tr>`;
    });
    $('b-table').innerHTML = `<thead><tr>${['Document', 'Engine', ...COLS.map((c) => c[0]), 'Steps against before', 'Reached the end'].map((h) => `<th scope="col">${h}</th>`).join('')}</tr></thead><tbody>${rows.join('')}</tbody>`;
    const m = e.machine;
    $('b-machine').textContent = m ? [m.cpu, m.cores && `${m.cores} cores`, m.ram_gib && `${m.ram_gib} GiB`, m.os, m.texlive].filter(Boolean).join(', ') : `The data of ${labels[state.at]} does not record a machine.`;
  }

  function draw() {
    visible = [];
    summary();
    for (const t of tiles) tile(t);
    table();
    $('b-csv').href = `data:text/csv;charset=utf-8,${encodeURIComponent(['release,plot,series,value', ...visible.map((r) => r.map((v) => typeof v === 'string' ? `"${v.replaceAll('"', '""')}"` : v).join(','))].join('\n'))}`;
  }

  read();
  $('b-tiles').innerHTML = tiles.map((t) => `<details class="b-card" id="b-t-${t.id}"${state.folded.has(t.id) ? '' : ' open'}><summary><h2>${esc(t.title)}</h2></summary><p class="b-what">${esc(t.what)} | ${esc(t.how)} | <span class="b-unit">${esc(t.unit)}</span> | <b>lower</b> is better</p>${t.log ? `<label class="b-log"><input type="checkbox" data-log="${t.id}"> log scale</label>` : ''}<div class="b-plot"></div><p class="b-read" aria-live="polite"></p><div class="b-chips" role="group" aria-label="series"></div></details>`).join('');
  const controls = () => {
    $('b-view').value = state.view; $('b-smooth').value = state.smooth; $('b-smooth-out').textContent = state.smooth < 2 ? 'off' : `${state.smooth} releases`;
    $('b-band').checked = state.band; $('b-kernel').value = state.kernel;
    for (const c of $('b-tiles').querySelectorAll('[data-log]')) c.checked = !state.linear.has(c.dataset.log);
  };
  $('b-kernel').innerHTML = `<option value="">all engines</option>${kernels.map((k) => `<option>${esc(k)}</option>`).join('')}`;
  $('b-release').innerHTML = data.map((e, i) => e.runs.length ? `<option value="${i}">${esc(labels[i])} (${esc(e.date)})</option>` : '').reverse().join('');
  $('b-release').value = state.at;
  $('b-band').disabled = !anySpread;
  $('b-band-why').hidden = anySpread;
  $('b-count').textContent = `${docs.size} benchmark documents`;
  $('b-runs').textContent = `${labels[lastAt]} has ${last.runs.length} runs, ${last.runs.filter((r) => r.end).length} of them reached the end.`;
  $('b-badge').textContent = `${labels[lastAt]} · ${last.date} · ${last.commit}`;
  $('b-badge').href = `${meta.repository}/commit/${last.commit.split('+')[0]}`;
  controls();
  const changed = () => { remember(); controls(); draw(); };
  $('b-view').addEventListener('change', () => { state.view = $('b-view').value; changed(); });
  $('b-smooth').addEventListener('input', () => { state.smooth = Number($('b-smooth').value); changed(); });
  $('b-band').addEventListener('change', () => { state.band = $('b-band').checked; changed(); });
  $('b-kernel').addEventListener('change', () => { state.kernel = $('b-kernel').value; changed(); });
  $('b-release').addEventListener('change', () => { state.at = Number($('b-release').value); table(); });
  $('b-reset').addEventListener('click', () => { state.view = 'abs'; state.smooth = 1; state.band = false; state.kernel = ''; state.off.clear(); state.linear.clear(); state.folded.clear(); for (const d of $('b-tiles').children) d.open = true; changed(); });
  $('b-copy').addEventListener('click', () => {
    const done = (t: string) => { $('b-copied').textContent = t; };
    navigator.clipboard?.writeText(location.href).then(() => done('Link copied.'), () => done(location.href));
    if (!navigator.clipboard) done(location.href);
  });
  $('b-side-open').addEventListener('click', () => { const on = $('b-side').classList.toggle('open'); $('b-side-open').setAttribute('aria-expanded', String(on)); });
  $('b-tiles').addEventListener('change', (e: Event) => {
    const c = e.target as HTMLInputElement;
    if (!c.dataset.log) return;
    if (c.checked) state.linear.delete(c.dataset.log); else state.linear.add(c.dataset.log);
    changed();
  });
  $('b-tiles').addEventListener('click', (e: Event) => {
    const chip = (e.target as Element).closest('[data-chip]') as HTMLElement | null;
    if (!chip) return;
    const id = chip.dataset.chip!;
    if (!state.off.delete(id)) state.off.add(id);
    changed();
    (document.querySelector(`[data-chip="${CSS.escape(id)}"]`) as HTMLElement).focus();
  });
  for (const t of tiles) $(`b-t-${t.id}`).addEventListener('toggle', () => {
    const open = $(`b-t-${t.id}`).open;
    if (open === !state.folded.has(t.id)) return;
    if (open) state.folded.delete(t.id); else state.folded.add(t.id);
    changed();
  });
  draw();
  let width = $('b-app').clientWidth;
  new ResizeObserver(() => { const w = $('b-app').clientWidth; if (w !== width) { width = w; draw(); } }).observe($('b-app'));
}

if (typeof document !== 'undefined' && document.getElementById('b-meta')) page();
