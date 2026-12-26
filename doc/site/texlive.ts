// The TeX Live page (texlive/index.html): releases, their changes and every package, from the data
// scripts/tlpdb_site.py writes. The address says what is shown: `#p=NAME`, `#y=YEAR[&c=added]`,
// `#q=…&topic=…&license=…&new=YEAR&gone=YEAR`, nothing for the overview.
export {};
type Row = [string, string, number, number, number[], number[], string, number];
interface Release { year: number; total: number; added: number; removed: number; updated: number; kernel: string }
interface Index { years: number[]; releases: Release[]; topics: string[]; licenses: string[]; shards: number; packages: Row[] }
interface Pkg { name: string; low: string; short: string; present: number; updated: number; topics: number[]; licenses: number[]; files: string[]; size: number }
interface Data { years: number[]; releases: Release[]; topics: string[]; licenses: string[]; shards: number; packages: Pkg[]; byName: Map<string, Pkg> }
interface Filters { q?: string; topic?: string; license?: string; new?: string; gone?: string }
interface Detail { v: (string | null)[]; r: (number | null)[]; files: string[]; run: number; docs: [string, string][]; ctan?: string; catalogue?: string; also?: string; contact?: Record<string, string>; fc?: Record<string, [string[], string[]]> }
interface State { year: number; version: string; state: '' | 'first' | 'added' | 'updated' | 'same' | 'removed'; files: string }
type Change = 'added' | 'updated' | 'removed';
interface PageOptions { root: HTMLElement; base: string }
declare global { interface Window { satexTexlive: { decode(i: Index): Data; search(d: Data, f: Filters): Pkg[]; changed(d: Data, at: number, c: Change): Pkg[]; states(d: Data, p: Pkg, x: Detail): State[]; related(d: Data, p: Pkg, n?: number): Pkg[]; shard(name: string, n: number): number; page(o: PageOptions): Promise<void> } } }

const CHANGES: Change[] = ['added', 'updated', 'removed'];
const PAGE = 100;

function decode(i: Index): Data {
  const packages = i.packages.map(([name, short, present, updated, topics, licenses, files, size]) =>
    ({ name, low: name.toLowerCase(), short, present, updated, topics, licenses, files: files ? files.split(' ') : [], size }));
  return { years: i.years, releases: i.releases, topics: i.topics, licenses: i.licenses, shards: i.shards, packages, byName: new Map(packages.map((p) => [p.name, p])) };
}

const has = (p: Pkg, at: number) => at >= 0 && (p.present >> at & 1) === 1;
const addedAt = (p: Pkg, at: number) => at > 0 && has(p, at) && !has(p, at - 1);
const removedAt = (p: Pkg, at: number) => at > 0 && !has(p, at) && has(p, at - 1);
const changed = (d: Data, at: number, c: Change) => d.packages.filter((p) => c === 'added' ? addedAt(p, at) : c === 'removed' ? removedAt(p, at) : (p.updated >> at & 1) === 1);

/** Gone since `year`: in an earlier release, in none from `year` on. */
const goneSince = (d: Data, p: Pkg, year: number) => {
  const at = d.years.indexOf(year);
  return at > 0 && p.present >> at === 0;
};

/** The packages the filters keep, the best match of the words first. `text` holds the long descriptions once loaded. */
function search(d: Data, f: Filters, text: Record<string, string> = {}): Pkg[] {
  const q = (f.q ?? '').trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean);
  const topic = d.topics.indexOf(f.topic ?? ''), license = d.licenses.indexOf(f.license ?? ''), since = d.years.indexOf(Number(f.new));
  const hits: [number, Pkg][] = [];
  for (const p of d.packages) {
    if (f.topic && !p.topics.includes(topic)) continue;
    if (f.license && !p.licenses.includes(license)) continue;
    if (f.new && !(since >= 0 && addedAt(p, since))) continue;
    if (f.gone && !goneSince(d, p, Number(f.gone))) continue;
    let score = 0;
    if (q) {
      if (p.low === q) score = 9;
      else if (p.files.some((x) => x.toLowerCase() === q)) score = 8;
      else if (p.low.startsWith(q)) score = 7;
      else if (p.low.includes(q)) score = 6;
      else if (p.files.some((x) => x.toLowerCase().includes(q))) score = 5;
      else {
        const short = `${p.low} ${p.short.toLowerCase()}`;
        if (words.every((w) => short.includes(w))) score = 4;
        else {
          const long = `${short} ${(text[p.name] ?? '').toLowerCase()}`;
          if (!words.every((w) => long.includes(w))) continue;
          score = 3;
        }
      }
    }
    hits.push([score, p]);
  }
  // a tie: what the newest release still has, then the shorter name
  const last = d.years.length - 1;
  hits.sort((a, b) => b[0] - a[0] || (q ? Number(has(b[1], last)) - Number(has(a[1], last)) || a[1].name.length - b[1].name.length : 0) || (a[1].low < b[1].low ? -1 : a[1].low > b[1].low ? 1 : 0));
  return hits.map((h) => h[1]);
}

/** What each release did to the package. */
function states(d: Data, p: Pkg, x: Detail): State[] {
  return d.years.map((year, i) => {
    const version = x.v[i] ?? '', delta = x.fc?.[i];
    const files = delta ? [...delta[0].map((n) => `+${n}`), ...delta[1].map((n) => `−${n}`)].join(' ') : '';
    const state = !has(p, i) ? (removedAt(p, i) ? 'removed' : '') : i === 0 ? 'first' : addedAt(p, i) ? 'added' : p.updated >> i & 1 ? 'updated' : 'same';
    return { year, version, state, files };
  });
}

/** Packages of the newest release that share topics, a rare topic counting more. */
function related(d: Data, p: Pkg, n = 12): Pkg[] {
  const count = d.topics.map(() => 0), last = d.years.length - 1;
  for (const q of d.packages) if (has(q, last)) for (const t of q.topics) count[t]++;
  const hits: [number, Pkg][] = [];
  for (const q of d.packages) {
    if (q === p || !has(q, last)) continue;
    const score = q.topics.reduce((s, t) => s + (p.topics.includes(t) ? 1 / Math.sqrt(count[t]) : -0.01), 0);
    if (score > 0) hits.push([score, q]);
  }
  return hits.sort((a, b) => b[0] - a[0] || (a[1].low < b[1].low ? -1 : 1)).slice(0, n).map((h) => h[1]);
}

/** FNV-1a of the name, as tlpdb_site.py computes it. */
function shard(name: string, n: number): number {
  let h = 2166136261;
  for (const b of new TextEncoder().encode(name)) h = Math.imul(h ^ b, 16777619) >>> 0;
  return h % n;
}

const esc = (s: unknown) => self.satexEsc(s);
const num = (n: number) => n.toLocaleString('en-US');
const bytes = (n: number) => n < 1e3 ? `${n} B` : n < 1e6 ? `${(n / 1e3).toFixed(n < 1e4 ? 1 : 0)} kB` : `${(n / 1e6).toFixed(1)} MB`;
const link = (p: Record<string, string | number>) => `#${new URLSearchParams(p as Record<string, string>).toString()}`;
const names = (l: Pkg[]) => `<ul class="tl-names">${l.map((p) => `<li><a href="${esc(link({ p: p.name }))}">${esc(p.name)}</a></li>`).join('')}</ul>`;
const out = (url: string, label: string) => `<a href="${esc(url)}" rel="noopener">${esc(label)}</a>`;
const table = (head: string[], rows: (string | number)[][]) => `<details class="tl-table"><summary>Table</summary><div><table><thead><tr>${head.map((h) => `<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<${i ? 'td' : 'th'}>${typeof c === 'number' ? num(c) : c}</${i ? 'td' : 'th'}>`).join('')}</tr>`).join('')}</tbody></table></div></details>`;

/** A round step giving at most `n` ticks up to `max`, and the axis' top. */
function ticks(max: number, n = 4): number[] {
  const raw = Math.max(max, 1) / n, base = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 5, 10].map((m) => m * base).find((s) => s >= raw)!;
  const list = [0];
  while (list[list.length - 1] < max) list.push(list[list.length - 1] + step);
  return list;
}

const PAD = { l: 44, r: 8, t: 18, b: 36 };
function frame(w: number, h: number, scale: number[], years: number[], unit: string): [string, (i: number) => number, (v: number) => number, number] {
  const band = (w - PAD.l - PAD.r) / years.length, top = scale[scale.length - 1];
  const x = (i: number) => PAD.l + band * (i + 0.5), y = (v: number) => h - PAD.b - (h - PAD.t - PAD.b) * v / top;
  const short = band < 34;
  const grid = scale.map((v) => `<line class="tl-grid" x1="${PAD.l}" x2="${w - PAD.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${PAD.l - 6}" y="${y(v) + 4}" text-anchor="end">${num(v)}</text>`).join('');
  const xs = years.map((year, i) => `<text x="${x(i)}" y="${h - PAD.b + 15}" text-anchor="middle">${short ? `’${String(year).slice(2)}` : year}</text>`).join('');
  return [`${grid}${xs}<text class="tl-unit" x="${PAD.l - 38}" y="10">${esc(unit)}</text><text class="tl-unit" x="${(PAD.l + w) / 2}" y="${h - 3}" text-anchor="middle">release</text>`, x, y, band];
}

/** Columns of one series; a column with `href` opens its list. */
function columns(w: number, years: number[], values: (number | null)[], label: string, href: (i: number) => string): string {
  const h = 190, [axes, x, y, band] = frame(w, h, ticks(Math.max(...values.map((v) => v ?? 0))), years, 'packages');
  const bw = Math.min(24, band - 4), base = y(0);
  const bars = values.map((v, i) => {
    if (v === null) return '';
    const t = y(v), r = Math.min(4, (base - t) / 2, bw / 2), l = x(i) - bw / 2;
    const tip = `${years[i]}: ${num(v)} ${label}`;
    return `<a href="${esc(href(i))}" aria-label="${esc(tip)}" data-tip="${esc(tip)}"><rect class="tl-hit" x="${x(i) - band / 2}" y="${PAD.t}" width="${band}" height="${base - PAD.t}"/>` +
      `<path class="tl-bar" d="M${l} ${base}V${t + r}Q${l} ${t} ${l + r} ${t}H${l + bw - r}Q${l + bw} ${t} ${l + bw} ${t + r}V${base}Z"/></a>`;
  }).join('');
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="group" aria-label="${esc(label)} per release">${axes}${bars}</svg>`;
}

/** One line per series, all values of a release in one tooltip. */
function lines(w: number, years: number[], series: [string, number[]][]): string {
  const h = 240, [axes, x, y, band] = frame(w, h, ticks(Math.max(...series.flatMap((s) => s[1]))), years, 'packages');
  const paths = series.map(([, v], k) => `<polyline class="tl-line tl-s${k + 1}" points="${v.map((n, i) => `${x(i)},${y(n)}`).join(' ')}"/>` +
    v.map((n, i) => `<circle class="tl-dot tl-s${k + 1}" cx="${x(i)}" cy="${y(n)}" r="4"/>`).join('')).join('');
  const hits = years.map((year, i) => {
    const tip = [String(year), ...series.map(([name, v]) => `${name}: ${num(v[i])}`).sort((a, b) => Number(b.split(': ')[1].replace(/,/g, '')) - Number(a.split(': ')[1].replace(/,/g, '')))].join('\n');
    return `<g class="tl-col" tabindex="0" aria-label="${esc(tip)}" data-tip="${esc(tip)}"><rect class="tl-hit" x="${x(i) - band / 2}" y="${PAD.t}" width="${band}" height="${y(0) - PAD.t}"/><line class="tl-cross" x1="${x(i)}" x2="${x(i)}" y1="${PAD.t}" y2="${y(0)}"/></g>`;
  }).join('');
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="group" aria-label="packages per topic per release">${axes}${hits}<g class="tl-marks">${paths}</g></svg>`;
}

function overview(d: Data, width: number): string {
  const wide = width >= 700, w = wide ? Math.floor((width - 16) / 2) - 26 : width - 26, third = wide ? Math.floor((width - 32) / 3) - 26 : width - 26;
  const last = d.years.length - 1;
  const size = d.topics.map((_, t) => d.packages.filter((p) => has(p, last) && p.topics.includes(t)).length);
  const top = size.map((n, t) => [n, t]).sort((a, b) => b[0] - a[0]).slice(0, 6).map(([, t]) => t);
  const series: [string, number[]][] = top.map((t) => [d.topics[t], d.years.map((_, i) => d.packages.filter((p) => has(p, i) && p.topics.includes(t)).length)]);
  const fig = (title: string, body: string) => `<figure class="tl-fig"><figcaption>${esc(title)}</figcaption>${body}</figure>`;
  const year = (i: number, c?: Change) => link(c ? { y: d.years[i], c } : { y: d.years[i] });
  const changes = CHANGES.map((c) => fig(`${c[0].toUpperCase()}${c.slice(1)}`, columns(third, d.years, d.releases.map((r, i) => i ? r[c] : null), c, (i) => year(i, c)))).join('');
  return `<div class="tl-figs">${fig('Packages', columns(w, d.years, d.releases.map((r) => r.total), 'packages', (i) => year(i)))}${fig(`Largest topics`,
    `${lines(w, d.years, series)}<ul class="tl-legend">${series.map(([n], k) => `<li><i class="tl-s${k + 1}"></i><a href="${esc(link({ topic: n }))}">${esc(n)}</a></li>`).join('')}</ul>${table(['release', ...series.map((s) => s[0])], d.years.map((y, i) => [String(y), ...series.map((s) => s[1][i])]))}`)}</div>
<h2>Changes against the release before</h2><div class="tl-figs tl-three">${changes}</div>
<h2>Releases</h2><div class="tl-scroll"><table class="tl-releases"><thead><tr><th>Release</th><th>Packages</th><th>Added</th><th>Updated</th><th>Removed</th>${d.releases.some((r) => r.kernel) ? '<th>LaTeX</th>' : ''}</tr></thead><tbody>${[...d.releases].reverse().map((r) => {
    const i = d.years.indexOf(r.year);
    const cell = (c: Change) => `<td>${i ? `<a href="${esc(year(i, c))}">${num(r[c])}</a>` : '–'}</td>`;
    return `<tr><th><a href="${esc(year(i))}">${r.year}</a></th><td>${num(r.total)}</td>${CHANGES.map(cell).join('')}${d.releases.some((x) => x.kernel) ? `<td>${esc(r.kernel || '–')}</td>` : ''}</tr>`;
  }).join('')}</tbody></table></div>`;
}

function release(d: Data, year: number, open: string): string {
  const i = d.years.indexOf(year);
  if (i < 0) return `<p>No release ${esc(year)}.</p>`;
  const r = d.releases[i];
  const nav = [i > 0 ? `<a href="${link({ y: d.years[i - 1] })}">← ${d.years[i - 1]}</a>` : '', i < d.years.length - 1 ? `<a href="${link({ y: d.years[i + 1] })}">${d.years[i + 1]} →</a>` : ''].join(' ');
  const lists = i ? CHANGES.map((c) => `<details class="tl-list" data-c="${c}"${open === c || (!open && c === 'added') ? ' open' : ''}><summary>${c} <b>${num(r[c])}</b></summary>${names(changed(d, i, c))}</details>`).join('') : '<p class="muted">The oldest release here: nothing to compare with.</p>';
  return `<p class="tl-back"><a href="#">Overview</a> <span>${nav}</span></p><h2>TeX Live ${r.year}</h2>
<p><b>${num(r.total)}</b> packages${r.kernel ? ` · LaTeX ${esc(r.kernel)}` : ''} · <a href="${link({ new: r.year })}">filter new</a></p>${lists}`;
}

const DOC = (name: string) => `https://texdoc.org/serve/${encodeURIComponent(name)}/0`;

function pkg(d: Data, p: Pkg, x: Detail, long: string): string {
  const last = d.years.length - 1, seen = d.years.filter((_, i) => has(p, i));
  const strip = states(d, p, x).map((s) => `<li class="tl-${s.state || 'no'}"><a href="${link({ y: s.year })}">${s.year}</a><b>${s.state && s.state !== 'removed' ? esc(s.version || '–') : ''}</b><span>${s.state === 'first' || s.state === 'same' ? '' : esc(s.state || 'absent')}</span>${s.files ? `<small>${esc(s.files)}</small>` : ''}</li>`).join('');
  const docs = x.docs.map(([file, label]) => `<li>${file.endsWith('.pdf') ? out(DOC(file), file) : esc(file)}${label ? ` <span class="muted">${esc(label)}</span>` : ''}</li>`).join('');
  const links: string[] = [];
  if (x.docs.length) links.push(out(`https://texdoc.org/pkg/${encodeURIComponent(p.name)}`, 'texdoc'));
  if (x.catalogue || x.ctan) links.push(out(`https://ctan.org/pkg/${encodeURIComponent(x.catalogue ?? p.name)}`, 'CTAN page'));
  if (x.ctan) links.push(out(`https://ctan.org/tex-archive${encodeURI(x.ctan)}`, 'CTAN folder'));
  for (const [k, url] of Object.entries(x.contact ?? {})) links.push(out(url, k));
  const fact = (k: string, v: string) => v ? `<dt>${k}</dt><dd>${v}</dd>` : '';
  const rel = related(d, p);
  return `<p class="tl-back"><a href="#">Overview</a></p><h2>${esc(p.name)}</h2><p class="tl-short">${esc(p.short)}</p>
${has(p, last) ? '' : `<p class="tl-gone">Last in TeX Live ${seen[seen.length - 1]}</p>`}${long ? `<p>${esc(long)}</p>` : ''}
<ol class="tl-strip">${strip}</ol>
<h3>Documentation and links</h3><p class="tl-links">${links.join(' · ') || '<span class="muted">none listed</span>'}</p>${docs ? `<ul class="tl-docs">${docs}</ul>` : '<p class="muted">No documentation files.</p>'}
<h3>Details</h3><dl class="tl-facts">${fact('License', p.licenses.map((l) => `<a href="${link({ license: d.licenses[l] })}">${esc(d.licenses[l])}</a>`).join(', '))}${fact('Topics', p.topics.map((t) => `<a href="${link({ topic: d.topics[t] })}">${esc(d.topics[t])}</a>`).join(', '))}${fact('Download', p.size ? esc(bytes(p.size)) : '')}${fact('Styles and classes', x.files.map((f) => `<code>${esc(f)}</code>`).join(' '))}${fact('Runtime files', num(x.run))}${fact('Also', esc(x.also ?? ''))}</dl>
${rel.length ? `<h3>Related by topic</h3>${names(rel)}` : ''}`;
}

function results(d: Data, f: Filters, text: Record<string, string>, shown: number): string {
  const hits = search(d, f, text), last = d.years.length - 1;
  const gone = (p: Pkg) => has(p, last) ? '' : `<span class="tl-tag">until ${d.years[31 - Math.clz32(p.present)]}</span>`;
  return `<p class="muted tl-count" aria-live="polite">${num(hits.length)} ${hits.length === 1 ? 'package' : 'packages'}</p><ul class="tl-results">${hits.slice(0, shown).map((p) => {
    const q = (f.q ?? '').trim().toLowerCase(), file = q && !p.low.includes(q) ? p.files.find((x) => x.toLowerCase().includes(q)) : undefined;
    return `<li><a href="${esc(link({ p: p.name }))}"><b>${esc(p.name)}</b>${file ? `<code>${esc(file)}</code>` : ''}${gone(p)}<span>${esc(p.short)}</span></a></li>`;
  }).join('')}</ul>${hits.length > shown ? `<button type="button" class="button ghost small tl-more">Show ${num(Math.min(PAGE, hits.length - shown))} more</button>` : ''}`;
}

async function page(o: PageOptions): Promise<void> {
  const $ = <T extends HTMLElement>(s: string) => o.root.querySelector(s) as T;
  const view = $('#tl-view'), input = $<HTMLInputElement>('#tl-search'), tip = $('#tl-tip');
  const selects = ['topic', 'license', 'new', 'gone'].map((k) => [k as keyof Filters, $<HTMLSelectElement>(`#tl-${k}`)] as const);
  const json = async (name: string) => {
    const r = await fetch(`${o.base}${name}`);
    if (!r.ok) throw new Error(`${name}: ${r.status}`);
    return r.json();
  };
  const cache = new Map<string, Promise<unknown>>();
  const get = <T>(name: string): Promise<T> => {
    let p = cache.get(name);
    if (!p) { p = json(name); cache.set(name, p); p.catch(() => cache.delete(name)); }
    return p as Promise<T>;
  };
  let d: Data;
  try { d = decode(await get<Index>('index.json')); } catch { view.innerHTML = '<p>The data is not available.</p>'; return; }
  const options = (sel: HTMLSelectElement, values: (string | number)[]) => sel.insertAdjacentHTML('beforeend', values.map((v) => `<option>${esc(v)}</option>`).join(''));
  options(selects[0][1], d.topics);
  options(selects[1][1], d.licenses);
  options(selects[2][1], d.years.slice(1).reverse());
  options(selects[3][1], d.years.slice(1).reverse());

  let text: Record<string, string> = {}, shown = PAGE, turn = 0, drawn = 0;
  const state = () => Object.fromEntries(new URLSearchParams(location.hash.slice(1))) as Record<string, string>;
  const filtering = (s: Record<string, string>) => ['q', 'topic', 'license', 'new', 'gone'].some((k) => k in s);
  // the long descriptions come once a search asks for words
  const long = () => get<Record<string, string>>('text.json').then((t) => (text = t));
  const show = async () => {
    const s = state(), mine = ++turn;
    tip.hidden = true;
    if (input.value !== (s.q ?? '')) input.value = s.q ?? '';
    for (const [k, sel] of selects) sel.value = s[k] ?? '';
    if (s.p) {
      const p = d.byName.get(s.p);
      if (!p) { view.innerHTML = `<p class="tl-back"><a href="#">Overview</a></p><p>No package “${esc(s.p)}”.</p>`; return; }
      const [shardData, t] = await Promise.all([get<Record<string, Detail>>(`d-${shard(p.name, d.shards)}.json`), long()]).catch(() => [null, null]);
      if (mine !== turn) return;
      view.innerHTML = shardData ? pkg(d, p, shardData[p.name], t![p.name] ?? '') : '<p>The data is not available.</p>';
    } else if (s.y) view.innerHTML = release(d, Number(s.y), s.c ?? '');
    else if (filtering(s)) {
      view.innerHTML = results(d, s, text, shown);
      if (s.q && !Object.keys(text).length) long().then(() => { if (mine === turn) view.innerHTML = results(d, s, text, shown); }).catch(() => {});
    } else view.innerHTML = overview(d, (drawn = view.clientWidth));
    const name = s.p ?? (s.y ? `TeX Live ${s.y}` : '');
    document.title = `${name ? `${name} · ` : ''}TeX Live · SaTeX`;
  };
  // every link and every step through the history; a link to another view starts at its top
  addEventListener('popstate', () => { shown = PAGE; show(); });
  o.root.addEventListener('click', (e) => {
    const a = (e.target as Element).closest('a[href^="#"]');
    if (a) scrollTo(0, 0);
  });
  const set = () => {
    const s: Record<string, string> = {};
    if (input.value.trim()) s.q = input.value;
    for (const [k, sel] of selects) if (sel.value) s[k] = sel.value;
    const now = state(), url = Object.keys(s).length ? link(s) : location.pathname + location.search;
    if (filtering(now) && !now.p && !now.y) history.replaceState(null, '', url);
    else history.pushState(null, '', url);
    shown = PAGE;
    show();
  };
  input.addEventListener('input', set);
  for (const [, sel] of selects) sel.addEventListener('change', set);
  view.addEventListener('click', (e) => {
    if (!(e.target as Element).closest('.tl-more')) return;
    shown += PAGE;
    view.innerHTML = results(d, state(), text, shown);
  });
  // arrows walk the results, Escape leaves the search
  o.root.addEventListener('keydown', (e) => {
    const k = (e as KeyboardEvent).key, rows = [...view.querySelectorAll<HTMLAnchorElement>('.tl-results a')], at = rows.indexOf(document.activeElement as HTMLAnchorElement);
    if (k === 'ArrowDown' && rows.length && (at >= 0 || e.target === input)) rows[Math.min(at + 1, rows.length - 1)].focus();
    else if (k === 'ArrowUp' && at >= 0) (at ? rows[at - 1] : input).focus();
    else if (k === 'Enter' && e.target === input && rows.length) rows[0].click();
    else if (k === 'Escape' && (e.target === input || at >= 0)) { input.value = ''; for (const [, sel] of selects) sel.value = ''; set(); input.focus(); }
    else return;
    e.preventDefault();
  });
  addEventListener('keydown', (e) => {
    if (e.key === '/' && !/^(INPUT|SELECT|TEXTAREA)$/.test((e.target as Element).tagName) && !e.ctrlKey && !e.metaKey) { e.preventDefault(); e.stopImmediatePropagation(); input.focus(); }
  }, true);
  const point = (e: Event) => {
    const t = (e.target as Element).closest?.('[data-tip]');
    tip.hidden = !t;
    if (!t) return;
    tip.textContent = t.getAttribute('data-tip');
    const r = t.getBoundingClientRect(), w = tip.offsetWidth;
    tip.style.left = `${Math.max(4, Math.min(r.left + r.width / 2 - w / 2, document.documentElement.clientWidth - w - 4)) + scrollX}px`;
    tip.style.top = `${r.top + scrollY + 4}px`;
  };
  view.addEventListener('pointerover', point);
  view.addEventListener('focusin', point);
  view.addEventListener('pointerleave', () => { tip.hidden = true; });
  view.addEventListener('focusout', () => { tip.hidden = true; });
  addEventListener('resize', () => { if (!location.hash && view.clientWidth !== drawn) show(); });
  await show();
}

self.satexTexlive = { decode, search, changed, states, related, shard, page };
