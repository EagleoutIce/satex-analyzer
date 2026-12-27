// Search the names the installation's packages, classes and the kernel define, and what their manuals say: the page
// search/index.html. The index is `satex query library`'s rows: build.py's library.json, or `/__satex/library` where
// `satex gui` serves the page. `satexSearch.rank(rows, query)` ranks; `satexSearch.page(o)` wires the page.
export {};
/** A row of the index: the name (a key's path), its kind, the files defining it (the one to load first) and its manual. */
interface LibRow { name: string; kind: 'command' | 'environment' | 'key'; files: string[]; text?: string; usage?: string; link?: [string, string] }
/** A row made ready to rank: lower-cased name, its parts (camel, `_`, `:`, `/`, space) and their initials, lower-cased text. */
interface Prepared { r: LibRow; low: string; parts: string[]; initials: string; doc: string; pkgs: string[] }
/** The rows made ready, with what finds them fast: every name in one string (`big`, each after a newline, `starts` its
 * offsets), the initials likewise, the rows by length, by first letter, by package, and those with a manual's text. */
interface Index { rows: Prepared[]; big: string; starts: Int32Array; inits: string; istarts: Int32Array; byLen: number[][]; byFirst: Map<string, number[]>; byPkg: Map<string, number[]>; documented: number[] }
interface Hit { r: LibRow; score: number; why: string }
interface SearchPage { root: HTMLElement; index: string; params?: URLSearchParams }
declare global { interface Window { satexSearch: { prepare(rows: LibRow[]): Index; rank(ix: Index, query: string, kind?: string, n?: number): Hit[]; markup(text: string): string; nothing(typed: string): string; page(o: SearchPage): Promise<void> } } }

/** `name`'s parts: `FancyQrLoad` → fancy, qr, load; `tl_set:Nn` → tl, set, nn; `/tikz/line width` → tikz, line, width. */
const parts = (name: string) => {
  const split = (s: string) => s.toLowerCase().split(/[\s_:/@*\-.]+/).filter(Boolean), camel = name.replace(/([a-z0-9])([A-Z])/g, '$1 $2');
  // `FancyQRLoad`: QR, Load; `KOMAoptions`: KOMA, options too
  const p = split(camel.replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2'));
  return [...p, ...split(camel.replace(/([A-Z]{2,})([a-z])/g, '$1 $2')).filter((x) => !p.includes(x))];
};
/** A file's package: `tikz.sty` → tikz, `scrartcl.cls` → scrartcl, `latex.ltx` → the kernel. */
const pkg = (f: string) => f === 'latex.ltx' ? 'LaTeX' : f.replace(/\.(sty|cls|code\.tex|tex|ltx|otf)$/, '');

function prepare(list: LibRow[]): Index {
  const rows = list.map((r) => {
    const p = parts(r.name);
    return { r, low: r.name.toLowerCase(), parts: p, initials: parts(r.name.replace(/([A-Z]{2,})([a-z])/g, '$1 $2')).map((x) => x[0]).join(''), doc: (r.text ?? '').toLowerCase(), pkgs: r.files.map((f) => pkg(f).toLowerCase()) };
  });
  const joined = (key: 'low' | 'initials') => {
    const starts = new Int32Array(rows.length);
    let at = 0;
    rows.forEach((p, i) => { starts[i] = at + 1; at += p[key].length + 1; });
    return [`\n${rows.map((p) => p[key]).join('\n')}`, starts] as const;
  };
  const [big, starts] = joined('low'), [inits, istarts] = joined('initials');
  const byLen: number[][] = [], byFirst = new Map<string, number[]>(), byPkg = new Map<string, number[]>(), documented: number[] = [];
  const add = <K>(m: Map<K, number[]>, k: K, i: number) => { const l = m.get(k); if (l) l.push(i); else m.set(k, [i]); };
  rows.forEach((p, i) => {
    (byLen[p.low.length] ??= []).push(i);
    add(byFirst, p.low[0], i);
    if (p.pkgs[0]) add(byPkg, p.pkgs[0], i);
    if (p.doc) documented.push(i);
  });
  return { rows, big, starts, inits, istarts, byLen, byFirst, byPkg, documented };
}

/** The row whose text in a joined string (`starts`) holds offset `at`. */
function rowAt(starts: Int32Array, at: number): number {
  let lo = 0, hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= at) lo = mid; else hi = mid - 1;
  }
  return lo;
}

/** The optimal string alignment distance of `a` and `b` (an edit, or two neighbours swapped, costs 1), up to `max`: past it, max + 1. */
function typos(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  let prev2: number[] = [], prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    let least = i;
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      let v = Math.min(prev[j] + 1, row[j - 1] + 1, prev[j - 1] + cost);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) v = Math.min(v, prev2[j - 2] + 1);
      row.push(v);
      least = Math.min(least, v);
    }
    if (least > max) return max + 1;
    prev2 = prev;
    prev = row;
  }
  return prev[b.length];
}

/** Whether `q`'s letters stand in `s` in order; the gaps between them, -1 when they do not. */
function subsequence(q: string, s: string): number {
  let at = -1, gaps = 0;
  for (const c of q) {
    const i = s.indexOf(c, at + 1);
    if (i < 0) return -1;
    if (at >= 0) gaps += i - at - 1;
    at = i;
  }
  return gaps;
}

/** The best `n` rows for `query` of kind `kind` (all when empty). A name scores most when it is the query, then when it starts
 * with it, a part starts with it, its parts' initials do, it holds it, it is a typo or two off, it holds its letters in order;
 * a package named by the query lists its names; the words of a manual's text count too. Documented names, the kernel's
 * and short ones come first on a tie. Each kind of match reads only the rows it can hold (`Index`): a keystroke stays fast. */
function rank(ix: Index, query: string, kind = '', n = 60): Hit[] {
  const env = /^\\?begin\{/.test(query.trim()), raw = query.trim().replace(/^\\/, '').replace(/^begin\{|\}$/g, ''), q = raw.toLowerCase();
  if (!q) return [];
  const words = q.split(/\s+/).filter((w) => w.length >= 3), one = !/\s/.test(q);
  const max = q.length >= 8 ? 2 : q.length >= 4 ? 1 : 0;
  const best = new Map<number, [number, string]>();
  const score = (i: number, s: number, why: string) => { const was = best.get(i); if (!was || was[0] < s) best.set(i, [s, why]); };
  if (one) {
    // the name holds the query: one native search over all names
    // one or two letters: names that start with them, too many hold them
    const find = q.length <= 2 ? `\n${q}` : q, skip = q.length <= 2 ? 1 : 0;
    for (let at = ix.big.indexOf(find); at >= 0; at = ix.big.indexOf(find, at + 1)) {
      const i = rowAt(ix.starts, at + skip), p = ix.rows[i], off = at + skip - ix.starts[i];
      if (off === 0) score(i, (p.low === q ? 1000 + (p.r.name === raw ? 60 : 0) : 800 - Math.min(p.low.length - q.length, 100)), 'name');
      else if (p.parts.some((x) => x.startsWith(q))) score(i, 650 - Math.min(p.low.length, 100), 'name');
      else score(i, 500 - Math.min(off, 50) - Math.min(p.low.length / 4, 50), 'name');
    }
    // the parts' initials start with it: `ig` finds `\includegraphics`? no, one part; `kop` finds `\KOMAoptions`
    if (q.length >= 2) for (let at = ix.inits.indexOf(`\n${q}`); at >= 0; at = ix.inits.indexOf(`\n${q}`, at + 1)) {
      const i = rowAt(ix.istarts, at + 1);
      if (ix.rows[i].parts.length > 1) score(i, 560 - ix.rows[i].parts.length, 'initials');
    }
    // a typo or two off the whole name, or off its start (same first letter)
    if (max) {
      for (let len = q.length - max; len <= q.length + max; len++) for (const i of ix.byLen[len] ?? []) {
        const d = typos(q, ix.rows[i].low, max);
        if (d <= max && d > 0) score(i, 440 - 60 * d - Math.abs(len - q.length), 'typo');
      }
      for (const i of ix.byFirst.get(q[0]) ?? []) {
        const low = ix.rows[i].low;
        if (low.length <= q.length + max) continue;
        const d = typos(q, low.slice(0, q.length), max);
        if (d <= max && d > 0) score(i, 400 - 60 * d - Math.min(low.length - q.length, 60), 'typo');
      }
    }
    // its letters in order, the first one first: `inclgr`, `tkzpic`
    if (q.length >= 3) for (const i of ix.byFirst.get(q[0]) ?? []) {
      const low = ix.rows[i].low;
      if (low.length > q.length * 3 || best.has(i)) continue;
      const gaps = subsequence(q, low);
      if (gaps >= 0 && gaps <= q.length * 2) score(i, 300 - gaps * 10, 'letters');
    }
    for (const i of ix.byPkg.get(q) ?? []) score(i, 380, 'package');
  }
  // the manual's text: every word of three letters or more starts one of its words
  if (words.length) for (const i of ix.documented) {
    const doc = ix.rows[i].doc;
    if (words.every((w) => doc.startsWith(w) || doc.includes(` ${w}`) || doc.includes(`(${w}`) || doc.includes(`-${w}`))) score(i, 260 + Math.min(words.length * 20, 100), 'manual');
  }
  const hits: Hit[] = [];
  for (const [i, [s, why]] of best) {
    const p = ix.rows[i];
    if (kind && p.r.kind !== kind) continue;
    hits.push({ r: p.r, why, score: s + (p.r.text ? 40 : 0) + (p.r.usage ? 10 : 0) + 5 * p.r.files.length + (p.pkgs[0] === 'latex' || p.pkgs[0] === 'tex' ? 25 : 0) - (p.r.name.includes(':') ? 15 : 0) + (env && p.r.kind === 'environment' ? 100 : 0) });
  }
  hits.sort((a, b) => b.score - a.score || a.r.name.length - b.r.name.length || (a.r.name < b.r.name ? -1 : 1));
  return hits.slice(0, n);
}

const esc = self.satexEsc;
/** The name as a document writes it: `\pingu`, `\begin{figure}`, `/pingu/hat`. */
const spelled = (r: LibRow) => r.kind === 'environment' ? `\\begin{${r.name}}` : r.kind === 'key' ? r.name : `\\${r.name}`;
/** The manual: the documentation's link, else the first file's package on texdoc.org; the engine's names have none. */
const manual = (r: LibRow): [string, string] | null => r.link ?? (r.files[0] && r.files[0] !== 'TeX' ? [`texdoc ${pkg(r.files[0])}`, `https://texdoc.org/pkg/${encodeURIComponent(pkg(r.files[0]) === 'LaTeX' ? 'source2e' : pkg(r.files[0]))}`] : null);
/** The documentation's Markdown as text with code: `` `x` `` as code, the rest escaped. */
const md = (s: string) => esc(s).split(/`([^`]+)`/).map((part, i) => i % 2 ? `<code>${part}</code>` : emphasised(part)).join('');
/** `*x*` and `**x**` as `<em>` and `<strong>`; the star of `\section*` or `\\*` is no mark. */
const emphasised = (s: string) => s.replace(/(?<![\\\w*])(\*\*?)(?![\s*])([^*\n]+?)(?<![\s\\])\1(?![\w*])/g,
  (_, stars: string, text: string) => stars === '*' ? `<em>${text}</em>` : `<strong>${text}</strong>`);
/** What the line under the search says of a query nothing matches; quotes the user typed are not doubled. */
const nothing = (typed: string) => `no name matches ${/["“”]/.test(typed) ? typed : `“${typed}”`}`;

async function page({ root, index, params = new URLSearchParams(location.search) }: SearchPage) {
  const input = root.querySelector<HTMLInputElement>('#ls-search')!, list = root.querySelector<HTMLOListElement>('#ls-list')!;
  const total = root.querySelector<HTMLElement>('#ls-total')!, kinds = root.querySelector<HTMLElement>('#ls-kinds')!;
  total.textContent = 'Loading the index…';
  let rows: Index = prepare([]);
  try {
    // `satex gui` answers for the project's file named in the address; a static host ignores the query
    const file = params.get('file'), got = await fetch(file ? `${index}?file=${encodeURIComponent(file)}` : index);
    if (got.ok) rows = prepare(await got.json());
  } catch { /* said below: the index is missing */ }
  let kind = params.get('kind') ?? '';
  const show = () => {
    const t = performance.now(), hits = rank(rows, input.value, kind);
    const ms = performance.now() - t;
    list.innerHTML = hits.map(({ r, why }) => {
      const m = manual(r), others = r.files.slice(1).map(pkg).filter((x, i, a) => a.indexOf(x) === i);
      return `<li class="ls-row"><div class="ls-head"><code class="ls-name">${esc(spelled(r))}</code>`
        + `<span class="ls-pkg" title="${esc(r.files[0] ?? '')}">${esc(r.files[0] === 'TeX' ? 'TeX primitive' : pkg(r.files[0] ?? ''))}</span>`
        + (why === 'manual' ? '<span class="ls-why muted">in its manual</span>' : why === 'typo' ? '<span class="ls-why muted" title="a letter or two off what you typed">close spelling</span>' : '')
        + `<span class="ls-actions"><button type="button" class="pill ls-copy" data-copy="${esc(spelled(r))}" title="Copy">Copy</button>`
        + (m ? `<a class="ls-manual" href="${esc(m[1])}" target="_blank" rel="noopener">${esc(m[0])} ↗</a>` : '') + '</span></div>'
        + (r.text ? `<p class="ls-text">${md(r.text)}</p>` : '')
        + (r.usage ? `<pre class="ls-usage"><code>${esc(r.usage)}</code></pre>` : '')
        + (others.length ? `<p class="ls-also muted">also defined by ${others.map(esc).join(', ')}</p>` : '') + '</li>';
    }).join('');
    total.textContent = !rows.rows.length ? 'The index is missing. Build the site or open this page from satex gui.'
      : input.value.trim() && !hits.length ? `${nothing(input.value.trim())}. This index holds names only: the docs search (/ or Ctrl+K) reads the manuals.`
      : input.value.trim() ? `${hits.length === 60 ? 'the best 60' : hits.length} of ${rows.rows.length.toLocaleString('en')} names · ${ms.toFixed(0)} ms`
      : `${rows.rows.length.toLocaleString('en')} names of the installation's packages, classes and kernel, and the run's keys`;
    const u = new URL(location.href);
    u.searchParams.set('q', input.value);
    if (kind) u.searchParams.set('kind', kind); else u.searchParams.delete('kind');
    history.replaceState(null, '', u);
  };
  input.value = params.get('q') ?? '';
  input.addEventListener('input', show);
  kinds.addEventListener('click', (e) => {
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-v]');
    if (!b) return;
    kind = b.dataset.v ?? '';
    for (const x of kinds.querySelectorAll<HTMLButtonElement>('[data-v]')) x.setAttribute('aria-pressed', String(x === b));
    show();
  });
  for (const x of kinds.querySelectorAll<HTMLButtonElement>('[data-v]')) x.setAttribute('aria-pressed', String((x.dataset.v ?? '') === kind));
  show();
  input.focus();
}

self.satexSearch = { prepare, rank, markup: md, nothing, page };
