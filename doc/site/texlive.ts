// The Database page (texlive/index.html): every CTAN and TeX Live package, from the data scripts/tlpdb_site.py writes.
// The address says what is shown: `#p=NAME[&c=\cmd]` a package, `#y=YEAR[&c=added]` a release, `#v=issues` the
// inconsistencies, `#q=…&KIND=VALUE…` a search with its chips, nothing for the overview.
export {};
type Source = string | { git: string };
type Row = [string, number, number, number[], number[], number, number?, number?, number?, (0 | [number, number, number, number?, number?])?, number?, number?, number?];
interface Dist { key: string; name: string; version?: string; packages?: number; matched?: number }
interface Ship { name?: string; since?: number; until?: number; in?: string; collection?: string; date?: string }
interface Release { year: number; total: number; added: number; removed: number; updated: number; size?: number; kernel?: string; patch?: number }
interface Broken { from: number; to: number; gone: number; sig: number; added: number; packages: number; top: [string, number][] }
/** The packages run in every release a plot shows: what became of them in each. */
interface Common { loads?: { packages: number; years: number[]; ok: number[]; bad: number[]; names?: [string, Record<string, string | [string, string, string?]>][] }; changes?: { packages: number; pairs: { from: number; to: number; lost: number; altered: number; grew: number; gone: number; added: number }[]; rows?: Moved[] } }
/** A package between two releases: commands gone, arguments changed, commands new. */
type Moved = [name: string, from: number, to: number, gone: number, changed: number, added: number];
interface SatRelease { ok: number; bad: number; findings?: number; packages?: number }
interface SatStats {
  used?: [string, number][];
  releases?: (SatRelease | null)[]; note?: string; common?: Common;
  cover?: [number, number]; linted?: number; tl?: number; machine?: string; rules?: [string, number, number][]; severity?: Record<string, number>;
  engines?: Record<string, [number, number]>; tagging?: Record<string, number>; broken?: Broken[]; clash?: [number, number]; undefined?: [number, number]; versions?: [number, number];
}
/** The most used packages laid out by scripts/texmap.py: a place per number of columns, null where one is left out. */
interface Map_ { nodes: string[]; used: number[]; edges: [number, number][]; more: [number, number][]; at: [columns: number, rows: number, at: ([number, number] | null)[]][] }
interface Stats { topics?: { new: [string, number][]; note?: string }; needed?: [string, number][]; largest?: [string, number][]; folders?: Record<string, number>; sat?: SatStats; map?: Map_; old?: [string, number, number | string][]; instead?: [string, string, number][]; bad?: string[] }
interface Index { years: number[]; releases: Release[]; topics: string[]; licenses: string[]; topicNames?: string[]; shards: number; packages: Row[]; sources?: Source[]; dists?: Dist[]; ctan?: { date: string; total: number; tl: number; part: number; was: number; only: number }; stats?: Stats }
interface Pkg { at: number; name: string; low: string; key: string; short: string; present: number; updated: number; topics: number[]; licenses: number[]; files: string[]; size: number; kind: number; where: number; needed: number; cmds: number | null; finds: number | null; broken: number | null; ms: number | null; source: Source; ships: number; year: number }
interface Data extends Omit<Index, 'packages'> { packages: Pkg[]; byName: Map<string, Pkg>; stats: Stats }
type Rows = Record<string, number[]>;
interface Lists { common?: { loads?: number[]; changes?: number[]; bad?: Rows; open?: Rows; changed?: Rows }; bad?: Rows; rules?: Rows; broken?: Rows; engines?: Record<string, { ok?: number[]; fails?: number[] }>; tagging?: Rows; folders?: Rows; severity?: Rows; clash?: number[]; undefined?: number[]; versions?: number[] }
type Names = Record<string, number[]>;
interface Extra { text?: Record<string, string>; index?: Index_ | null; quotes?: Map<string, [string, string, string][]>; names?: Names; lists?: Lists | null; quick?: boolean }
type Chip = [string, string];
/** `as`: the name asked for, which `p` ships and no package has. */
interface Hit { p: Pkg; tier: number; why: string; as?: string; score?: number }
interface NameHit { name: string; p: Pkg }
interface Detail {
  v: (string | null)[]; r: (number | null)[]; s?: (number | null)[]; d?: string[]; n?: (number | null)[]; c?: (number | null)[]; files?: string[]; run?: number; docs?: [string, string][];
  ch?: Record<string, string[]>; ctan?: string; catalogue?: string; also?: string; contact?: Record<string, string>; fc?: Record<string, [string[], string[]]>; deps?: string[]; needed?: string[]; in?: string; until?: number; key?: string; why?: string; title?: string; url?: string; ship?: Record<string, Ship>; long?: string; uses?: string[]; when?: Record<string, string>; readme?: string; tree?: [string, number][]; treeAll?: number; instead?: string; same?: string; at?: { version?: string; date?: string }; releases?: { tag: string; commit: string; date: string }[];
}
interface Cmd { n: string; k?: string; sig?: string; use?: string; f?: number; l?: number; doc?: string; int?: 1; maybe?: 1; raises?: string; fx?: (string | string[])[] }
interface Change { gone?: string[]; sig?: [string, string, string][]; new?: string[]; to?: number | string }
interface Sat {
  tl?: number; main?: string; ident?: string; run?: { steps?: number; ms?: number; rel?: number; complete?: boolean; stopped?: string; lintMs?: number }; files?: string[]; cmds?: Cmd[]; changed?: Cmd[] | 'unchecked'; only?: string; runsin?: string[] | null; needs?: string[] | null; shell?: boolean | null; says?: Record<string, string> | null; works?: Record<string, string>; ran?: (number | string)[];
  options?: { n: string; kind?: string; code?: string; default?: string | 1 }[]; keys?: { n: string; k?: string; default?: string; choices?: string[] }[]; loads?: (string | null)[][]; machine?: string; effects?: [string, string, number][]; redefines?: string[]; yours?: string[] | null; unchecked?: ('signatures' | 'lint' | 'engines')[] | null; when?: Record<string, string>;
  engines?: Record<string, string>; tagging?: string; asserts?: { what: string; needs: string; has: string; ok: boolean }[]; lint?: [string, string, string, number, string][]; lintAll?: number; issues?: { k: string; t: string }[]; tls?: Record<string, Change>;
}
interface Step { year: number; until: number; version: string; date: string; state: '' | 'first' | 'added' | 'updated' | 'same' | 'removed'; came: string[]; went: string[]; what: string[] | null }
type ChangeKind = 'added' | 'updated' | 'removed';
interface PageOptions { root: HTMLElement; base: string }
interface Api {
  decode(i: Index, short?: [string, string][]): Data; search(d: Data, q: string, chips?: Chip[], x?: Extra): Hit[]; named(d: Data, q: string, names: Names): NameHit[]; offers(d: Data, q: string, chips: Chip[], x?: Extra): Chip[]; arguments(use: string): string;
  history(d: Data, p: Pkg, x: Detail): Step[]; stem(word: string): string; passage(d: Data, q: string, x: Extra, text: string): string | undefined; hue(c: Chip): string; group(topic: string): string; related(d: Data, p: Pkg, n?: number): Pkg[]; shard(name: string, n: number): number; shares(n: number, most: number, even?: boolean): number[]; chipText(d: Data, c: Chip): string; holder: typeof holder; nearest: typeof nearest;
  drawn(s: Spec, w: number): string; numbers(s: Spec): (string | number)[][]; csv(rows: (string | number)[][]): string; overview(d: Data): View; pkg(d: Data, p: Pkg, x: Detail | null, s?: Sat | null): View; page(o: PageOptions): void;
}
declare global { interface Window { satexTexlive: Api } }

const CHANGES: ChangeKind[] = ['added', 'updated', 'removed'], ROWS = 24, CMDS = 200;
/** The chips' kinds, as the address names them. */
const KINDS = ['state', 'ships', 'lacks', 'topic', 'license', 'in', 'new', 'since', 'gone', 'format', 'engine', 'fails', 'bad', 'tagging', 'has', 'rule', 'severity', 'broken', 'dated', 'same'] as const;
const STATES = ['tl', 'part', 'was', 'ctan', 'git'], LOOK = ['green', 'blue', 'amber', 'teal', 'violet'];

/** A thing's kind is its shape (state a circle, topic a square, engine and format a diamond, finding a triangle), what it says its colour. Style.css has both. */
const mark = (shape: string, colour: string) => `tl-q tl-${shape} tl-k-${colour}`;
/** The groups of CTAN's topics, by their keys. */
const GROUPS: [string, string, RegExp][] = [
  ['tagged PDF', 'green', /^tagged-pdf$|^accessib/], ['tagged in part', 'amber', /^tagged-pdf-part/], ['not tagged', 'red', /^tagged-pdf-/],
  ['fonts', 'violet', /^font|^(?:mf|metafont|typeface|calligraphy|symbol)/],
  ['graphics', 'orange', /graphic|^pgf|pstricks|diagram|colou?r|^(?:tree|decoration|picture|boxing|plot|chart|mp-|metapost|presentation|poster|games|barcode)/],
  ['science', 'teal', /^(?:maths?|physics|chemi|calculation|numbers|engineering|biology|linguistic|computer|statist|algorithm|theorem|units|proof|logic|electr|astronomy|listing)/],
  ['languages', 'magenta', /lingual|^(?:chinese|japanese|korean|french|german|greek|latin|arabic|hebrew|cyrillic|russian|english|spanish|italian|persian|turkish|vietnamese|thai|dutch|polish|czech|hyphenation|unicode|cjk|indic|devanagari|bengali|tibetan|albanian|amharic|basque|breton|catalan|coptic|icelandic|sanskrit|urdu|marathi|mongolian|kurdish|slovak|welsh|translation|bidi|other-lang)|(?:ian|ish)$/],
  ['programming', 'brown', /^(?:macro|lua|use-lua|keyval|debug|package|latex3|latex-devel|ext-code|exec|data|file|version|pars|program|prepro|cond|env-query|io-|log-|string|litprog|csv|db-|optimise|compilation|counter|code|pseudocode|synt|verbatim|shortcut|typeset-tool|etex|random|install|bugfix|metadata|parallel$)/],
  ['documents', 'blue', /^(?:class|doc|diss|journal|book|exam|exercise|letter|cv|notes|bib|layout|table|list|float|index|glossary|footnote|label-ref|toc|headline|humanities|teaching|editorial|collection|date-time|std-conform|sectioning|heading|verse|critical|legal|calendar|form|recipe|music|page|text-|typeset|align|multicol|titlepage|abstract|appendix|acronym|abbrev|caption|quot|subfloat|tut|report|cover|cite|crit|ref-|review|proposal|material|magazine|publi|book|ebook|line-|marginal|geometry|line-nos|endnote|outline|card|parallel|dictionary|theology|philosophy|emphasis|underline|watermark|logo)/],
];
const groupOf = (topic: string) => GROUPS.find(([, , re]) => re.test(topic)) ?? ['other', 'grey', /./];
/** Engines and formats of one family share a colour. */
const family = (n: string) => /lua/.test(n) ? 'magenta' : /xe/.test(n) ? 'violet' : /^e?u?p(?:la)?tex|^platex/.test(n) ? 'orange' : /context/.test(n) ? 'brown' : /^latex|pdf/.test(n) ? 'blue' : /plain|generic/.test(n) ? 'teal' : 'grey';
const severe = (s: string) => /^error/.test(s) ? 'red' : /^warn/.test(s) ? 'amber' : 'blue';
const tagged = (s: string) => /^compatible/.test(s) ? 'green' : /^part/.test(s) ? 'amber' : /incompatible|unsupported/.test(s) ? 'red' : 'grey';
/** The shape and colour of a filter, and of all that it finds. */
function hue([k, v]: Chip): string {
  switch (k) {
    case 'state': return mark('circle', LOOK[STATES.indexOf(v)] ?? 'grey');
    case 'ships': return mark('circle', 'green'); case 'lacks': return mark('circle', 'grey');
    case 'topic': return mark('square', groupOf(v)[1]);
    case 'tagging': return mark('square', tagged(v));
    case 'format': case 'engine': return mark('diamond', family(v));
    case 'severity': return mark('triangle', severe(v));
    case 'fails': case 'bad': return mark('triangle', 'red');
    case 'has': return v === 'clean' ? mark('circle', 'green') : v === 'open' ? mark('circle', 'grey') : v === 'analyzed' || v === 'unlinted' ? mark('circle', 'blue') : mark('triangle', 'amber');
    case 'rule': case 'broken': return mark('triangle', 'amber');
    case 'same': return v.startsWith('bad') ? mark('triangle', 'red') : v.startsWith('changed') ? mark('triangle', 'amber') : mark('circle', 'grey');
    case 'new': case 'since': return mark('circle', 'green'); case 'gone': case 'dated': return mark('circle', 'amber');
    case 'license': return mark('square', 'grey');
  }
  return mark('circle', 'grey');
}
const HAS: Record<string, string> = { findings: 'has findings', clean: 'no findings', analyzed: 'analyzed', unlinted: 'not linted yet', open: 'not analyzed yet', untagged: 'tagged PDF not checked', clash: 'name clash', undefined: 'command missing', versions: 'version too old' };
const NEEDS_LISTS = new Set(['format', 'engine', 'fails', 'bad', 'tagging', 'rule', 'severity', 'broken']);

/** A statistic over the packages analyzed is shown from this many on. */
const ENOUGH = 200, SOME = 50;
const squeeze = (s: string) => s.replace(/[-_\s.]/g, '');

function decode(i: Index, short: [string, string][] = []): Data {
  const packages = i.packages.map(([name, present, updated, topics, licenses, size, kind = 0, where = 0, needed = 0, sat = 0, source = 0, ships = 0, year = 0], at): Pkg => {
    const low = name.toLowerCase();
    return { at, name, low, key: squeeze(low), short: short[at]?.[0] ?? '', files: short[at]?.[1] ? short[at][1].split(' ') : [], present, updated, topics, licenses, size, kind, where, needed,
      cmds: sat ? sat[0] : null, finds: sat && sat[3] ? sat[1] : null, broken: sat ? sat[2] : null, ms: sat ? sat[4] || null : null, source: i.sources?.[source] ?? (where === 3 ? 'ctan' : 'texlive'), ships, year };
  });
  return { ...i, stats: i.stats ?? {}, packages, byName: new Map(packages.map((p) => [p.name, p])) };
}

const has = (p: Pkg, at: number) => at >= 0 && (p.present >> at & 1) === 1;
const addedAt = (p: Pkg, at: number) => at > 0 && has(p, at) && !has(p, at - 1);
const removedAt = (p: Pkg, at: number) => at > 0 && !has(p, at) && has(p, at - 1);
const changed = (d: Data, at: number, c: ChangeKind) => d.packages.filter((p) => c === 'added' ? addedAt(p, at) : c === 'removed' ? removedAt(p, at) : (p.updated >> at & 1) === 1);
const lastYear = (d: Data, p: Pkg) => p.present ? d.years[31 - Math.clz32(p.present)] : 0;

/** Whether the `k`th distribution ships it, on its own or inside another package. */
const shipped = (p: Pkg, k: number) => k === 0 ? p.where < 2 : (p.ships >> k - 1 & 1) === 1;

/** Whether the chip keeps the package; null when its list is not there. */
function keeps(d: Data, [kind, v]: Chip, lists?: Lists | null): ((p: Pkg) => boolean) | null {
  const at = d.years.indexOf(Number(v)), rows = (r?: number[]) => { if (!r) return null; const s = new Set(r); return (p: Pkg) => s.has(p.at); };
  switch (kind) {
    case 'state': return (p) => STATES[p.where] === v;
    case 'ships': case 'lacks': { const k = (d.dists ?? []).findIndex((x) => x.key === v), want = kind === 'ships'; return k < 0 ? null : (p) => shipped(p, k) === want; }
    case 'topic': { const t = d.topics.indexOf(v); return (p) => p.topics.includes(t); }
    case 'license': { const t = d.licenses.indexOf(v); return (p) => p.licenses.includes(t); }
    case 'in': return (p) => has(p, at);
    case 'new': return (p) => addedAt(p, at);
    case 'since': return (p) => at >= 0 && has(p, d.years.length - 1) && !has(p, at);
    case 'gone': return (p) => at > 0 && p.present !== 0 && p.present >> at === 0;
    case 'dated': { const [a, b = a] = v.split('-').map(Number); return (p) => p.year >= a && p.year <= b && p.where === 0; }
    case 'has':
      if (v === 'findings') return (p) => (p.finds ?? 0) > 0;
      if (v === 'clean') return (p) => p.finds === 0;
      if (v === 'unlinted') return (p) => p.cmds !== null && p.finds === null;
      if (v === 'analyzed') return (p) => p.cmds !== null;
      if (v === 'open') return (p) => p.cmds === null && p.where === 0 && p.files.length > 0;
      if (v === 'untagged') return (p) => p.where === 0 && p.files.length > 0 && !p.topics.some((t) => /^tagged-pdf/.test(d.topics[t]));
      return rows(lists?.[v as 'clash']);
    case 'format': return rows(lists?.folders?.[v]);
    case 'engine': return rows(lists?.engines?.[v]?.ok);
    case 'fails': return rows(lists?.engines?.[v]?.fails);
    case 'bad': return rows(lists?.bad?.[v]);
    case 'tagging': return rows(lists?.tagging?.[v]);
    case 'rule': return rows(lists?.rules?.[v]);
    case 'severity': return rows(lists?.severity?.[v]);
    case 'broken': return rows(lists?.broken?.[v]);
    // one part of a column of a plot over releases, or all the packages it stands on
    case 'same': { const [k, y] = v.split('-'), l = lists?.common; return rows(y ? l?.[k as 'bad']?.[y] : l?.[k as 'loads']); }
  }
  return null;
}

/** Chips of one kind: any of them; of several kinds: all. */
function filter(d: Data, chips: Chip[], lists?: Lists | null): (p: Pkg) => boolean {
  const by = [...Map.groupBy(chips, (c) => c[0]).values()].map((l) => l.map((c) => keeps(d, c, lists) ?? (() => false)));
  return (p) => by.every((l) => l.some((f) => f(p)));
}

/** Edits (insert, drop, change, swap of neighbours) between two words, more than `max` counted as `max + 1`. */
function edits(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  let old: number[] = [], row = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    let least = i;
    for (let j = 1; j <= b.length; j++) {
      next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) next[j] = Math.min(next[j], old[j - 2] + 1);
      least = Math.min(least, next[j]);
    }
    if (least > max) return max + 1;
    old = row; row = next;
  }
  return row[b.length];
}

const stem = (f: string) => f.replace(/\.\w+$/, '');
/** `\cmd` and `\begin{env}` as names.json writes them, null for other queries. */
const nameOf = (q: string) => {
  const env = /^\\begin\s*\{([^}]*)\}?/.exec(q) ?? /^env(?:ironment)?:\s*(.*)$/i.exec(q);
  return env ? `env:${env[1]}` : /^\\./.test(q) ? q : null;
};
const shownName = (n: string) => n.startsWith('env:') ? `\\begin{${n.slice(4)}}` : n;

// the tiers of a hit, best first
const EXACT = 0, LOOSE = 0.5, OWNER = 1, KERNEL = 1.5, DEFINES = 2, PREFIX = 3, OWNS_PREFIX = 4, WORD = 5, INSIDE = 6, TYPO = 7, TEXT = 8, MENTIONS = 9;

/** The packages the chips keep and the words find, best first, each with why. */
function search(d: Data, query: string, chips: Chip[] = [], x: Extra = {}): Hit[] {
  const q = query.trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean), key = squeeze(q), keep = filter(d, chips, x.lists), last = d.years.length - 1;
  const hits: Hit[] = [], left: Pkg[] = [], name = nameOf(query.trim());
  // a file's extension asks for the file, `\usepackage{x}` for the package
  const asked = /^\\(?:usepackage|requirepackage|documentclass)(?:\[[^\]]*\])?\{([^},]*)/.exec(q)?.[1];
  if (asked) return search(d, asked, chips, x);
  const defines = new Set(name ? x.names?.[name] ?? [] : x.names && words.length === 1 ? [...x.names[`\\${query.trim()}`] ?? [], ...x.names[`env:${query.trim()}`] ?? []] : []);
  const text = q && !name && !x.quick ? inText(d, query, x) : null;
  for (const p of d.packages) {
    if (!keep(p)) continue;
    const add = (tier: number, why = '') => { hits.push({ p, tier, why }); };
    if (!q) { add(EXACT); continue; }
    if (p.low === q) { add(EXACT); continue; }
    const own = p.files.find((f) => { const l = f.toLowerCase(); return l === q || stem(l) === q; });
    if (own) add(OWNER, `provides ${own}`);
    else if (key.length > 1 && p.key === key) add(LOOSE);
    else if (defines.has(p.at)) add(p.name === 'latex' ? KERNEL : DEFINES, `defines ${shownName(name ?? (x.names?.[`\\${query.trim()}`]?.includes(p.at) ? `\\${query.trim()}` : `env:${query.trim()}`))}`);
    else if (name) {
      const bare = q.replace(/^\\/, '');
      if (`${p.short} ${x.text?.[p.name] ?? ''}`.toLowerCase().split(/[^\\\w@]+/).includes(`\\${bare}`)) add(MENTIONS, `mentions ${shownName(name)}`);
    } else if (p.low.startsWith(q)) add(PREFIX);
    else {
      const start = p.files.find((f) => f.toLowerCase().startsWith(q)), title = p.low.split(/[^a-z0-9]+/), short = p.short.toLowerCase();
      if (start) add(OWNS_PREFIX, `provides ${start}`);
      else if (words.every((w) => title.some((t) => t.startsWith(w)))) add(WORD);
      else if (words.length === 1 && p.low.includes(q)) add(INSIDE);
      else {
        const score = text?.get(p.at);
        if (score) hits.push({ p, tier: TEXT, why: '', score });
        left.push(p);
      }
    }
  }
  // typos only when no name fits
  if (key.length > 3 && words.length === 1 && !name && !hits.some((h) => h.tier < TEXT)) {
    const max = key.length > 7 ? 2 : 1, bare = squeeze(q.replace(/\.(sty|cls)$/, ''));
    const near = (p: Pkg) => Math.min(edits(p.key, bare, max), ...p.files.map((f) => edits(squeeze(stem(f.toLowerCase())), bare, max)));
    const by = new Map(hits.map((h) => [h.p, h]));
    for (const p of left) if (near(p) <= max) { const h = by.get(p); if (h) { h.tier = TYPO; h.why = 'similar name'; } else hits.push({ p, tier: TYPO, why: 'similar name' }); }
  }
  hits.sort((a, b) => a.tier - b.tier || (b.score ?? 0) - (a.score ?? 0) || (q ? 0 : a.p.where - b.p.where) || b.p.needed - a.p.needed || Number(has(b.p, last)) - Number(has(a.p, last)) || (q ? a.p.name.length - b.p.name.length : 0) || (a.p.low < b.p.low ? -1 : a.p.low > b.p.low ? 1 : 0));
  // the name asked for is a file of another package: say of which
  const owner = hits.find((h) => h.tier === OWNER), exact = hits[0]?.tier === EXACT ? hits[0] : undefined, file = owner?.p.files.find((f) => stem(f).toLowerCase() === q);
  if (q && owner && file && !exact) { owner.as = stem(file); owner.why = `part of ${owner.p.name}, ${owner.why}`; }
  else if (q && owner && exact?.p.where === 1) exact.why = `part of ${owner.p.name}`;
  return hits;
}

/** The commands and environments whose name starts with or holds the query, the exact one first, its definers in the data's order. */
function named(d: Data, query: string, names: Names, keep: (p: Pkg) => boolean = () => true): NameHit[] {
  const want = nameOf(query.trim());
  if (!want) return [];
  const low = want.toLowerCase(), bare = low.replace(/^(\\|env:)/, ''), hits: [number, string][] = [];
  if (!bare) return [];
  for (const n in names) {
    const l = n.toLowerCase();
    const tier = n === want ? 0 : l === low ? 1 : l.startsWith(low) ? 2 : l.startsWith(low.slice(0, 1)) && bare.length > 2 && l.includes(bare) ? 3 : 4;
    // no document can write `\+fbox`: an index's leftovers
    if (tier < 4 && !/^\\[^\p{L}@_:]./u.test(n)) hits.push([tier, n]);
  }
  hits.sort((a, b) => a[0] - b[0] || a[1].length - b[1].length || (a[1] < b[1] ? -1 : 1));
  return hits.flatMap(([, name]) => names[name].map((at) => ({ name, p: d.packages[at] })).filter((h) => h.p && keep(h.p)).sort((x, y) => Number(y.p.name === 'latex') - Number(x.p.name === 'latex')));
}

// --- search in text ---

/** The index of the words of descriptions, READMEs and manuals (texdb/SCHEMA): its vocabulary, and the packages of the words loaded so far as row, weight, row, weight … */
interface Index_ { vocab: string[]; posts: Record<string, number[]> }
const STOP = new Set('the and for with this that from are can not you use package latex tex file command'.split(' '));
/** The stem of a word, the same rule as the index's: the first ending that leaves three letters is cut, then an `e`. */
function wordStem(word: string): string {
  let w = word.toLowerCase().normalize('NFKD').replace(/\p{M}/gu, '');
  const cut = (n: number, add = '') => { w = w.slice(0, w.length - n) + add; };
  const ends = (e: string, add = '') => w.endsWith(e) && w.length - e.length + add.length >= 3;
  if (ends('ies', 'y')) cut(3, 'y');
  else if (ends('sses', 'ss')) cut(2);
  else if (ends('ing') || ends('ed')) { cut(w.endsWith('ing') ? 3 : 2); if (w.length > 3 && /([^aeiouylsz])\1$/.test(w)) cut(1); }
  else if (ends('es') && /(?:[sxz]|ch|sh)es$/.test(w)) cut(2);
  else if (ends('s') && !/(?:ss|us|is)$/.test(w)) cut(1);
  if (ends('e')) cut(1);
  return w;
}
const WORDS = /\p{L}[\p{L}\p{M}]{2,}/gu;
const stemsOf = (t: string) => (t.match(WORDS) ?? []).map(wordStem).filter((w) => w.length > 2);

/** How well each stem of `vocab` fits the word: itself 1, one it begins (while it is typed) .8, one that shares most of its beginning .4, a typo .6 when nothing fits. */
function fitting(word: string, vocab: Iterable<string>, last: boolean): Map<string, number> {
  const stem_ = wordStem(word), out = new Map<string, number>(), near: string[] = [], max = stem_.length > 7 ? 2 : stem_.length > 3 ? 1 : 0;
  for (const v of vocab) {
    if (v === stem_) { out.set(v, 1); continue; }
    if (Math.abs(v.length - stem_.length) <= max) near.push(v);
    if (last && v.startsWith(stem_)) { out.set(v, v.length - stem_.length < 3 ? .8 : .6); continue; }
    if (v[0] !== stem_[0] || v[1] !== stem_[1]) continue;
    let n = 2;
    while (n < v.length && v[n] === stem_[n]) n++;
    if (n >= Math.max(5, .55 * Math.max(v.length, stem_.length))) out.set(v, .4);
  }
  if (!out.has(stem_) && max) for (const v of near) { const e = edits(v, stem_, max); if (e <= max) out.set(v, Math.max(out.get(v) ?? 0, e > 1 ? .5 : .7)); }
  return out;
}
/** The words of a query that text is searched for. */
const wordsOf = (q: string) => { const w = q.toLowerCase().match(WORDS) ?? [], kept = w.filter((x) => !STOP.has(x)); return [...new Set(kept.length ? kept : w)]; };

/** What each row says about itself: stem -> row -> weight, made once from the descriptions and topics the page has. */
type Local = Map<string, Map<number, number>>;
const locals = new WeakMap<object, Local>(), NONE = {};
function local(d: Data, text?: Record<string, string>): Local {
  const key = text ?? NONE, had = locals.get(key);
  if (had && (key !== NONE || locals.get(d) === had)) return had;
  const all: Local = new Map(), topic = d.topics.map((t, i) => stemsOf(`${t} ${d.topicNames?.[i] ?? ''}`));
  for (const p of d.packages) {
    const add = (list: string[], weight: number) => { for (const w of list) { let m = all.get(w); if (!m) all.set(w, m = new Map()); if ((m.get(p.at) ?? 0) < weight) m.set(p.at, weight); } };
    add(stemsOf(p.name), 9); add(stemsOf(p.short), 9);
    for (const t of p.topics) add(topic[t], 5);
    const long = text?.[p.name];
    if (long) add(stemsOf(long), 4);
  }
  locals.set(key, all);
  if (key === NONE) locals.set(d, all);
  return all;
}
/** The stems each word of the query stands for. */
interface Meant { word: string; stems: Map<string, number> }
const meantBy = new Map<string, Map<string, number>>();
function meant(d: Data, q: string, x: Extra): Meant[] {
  const words = wordsOf(q), own = local(d, x.text), open = /[\p{L}]$/u.test(q);
  return words.map((word, i) => {
    const last = open && i === words.length - 1, key = `${word} ${last} ${own.size} ${x.index?.vocab.length ?? 0}`;
    let stems = meantBy.get(key);
    if (!stems) {
      const known = x.index ? new Set([...own.keys(), ...x.index.vocab]) : own.keys();
      stems = fitting(word, known, last);
      // the best forty: a short beginning stands for hundreds
      if (stems.size > 40) stems = new Map([...stems].sort((a, b) => b[1] - a[1] || a[0].length - b[0].length).slice(0, 40));
      if (meantBy.size > 200) meantBy.clear();
      meantBy.set(key, stems);
    }
    return { word, stems };
  });
}
/** The rows whose text has the words, with a score: rare words and words of the short description count most, then what many need. */
function inText(d: Data, q: string, x: Extra): Map<number, number> {
  const own = local(d, x.text), list = meant(d, q, x), score = new Map<number, { n: number; s: number }>(), total = d.packages.length;
  for (const { stems } of list) {
    const best = new Map<number, number>();
    for (const [stem_, fits] of stems) {
      const mine = own.get(stem_), posts = x.index?.posts[stem_], idf = Math.log(1 + total / Math.max(mine?.size ?? 0, (posts?.length ?? 0) / 2, 1));
      const add = (at: number, weight: number) => { const v = fits * (2 + weight) * idf; if ((best.get(at) ?? 0) < v) best.set(at, v); };
      mine?.forEach((w, at) => add(at, w));
      if (posts) for (let i = 0; i + 1 < posts.length; i += 2) add(posts[i], posts[i + 1]);
    }
    for (const [at, v] of best) { const had = score.get(at); if (had) { had.n++; had.s += v; } else score.set(at, { n: 1, s: v }); }
  }
  // every word; one may miss of three and more, and of two when no package has both
  const most = Math.max(0, ...[...score.values()].map((v) => v.n)), least = most < list.length ? most : list.length > 2 ? list.length - 1 : list.length;
  return new Map([...score].filter(([, v]) => v.n >= least).map(([at, v]) => [at, v.n * 1000 + v.s * (1 + .04 * Math.log2(1 + d.packages[at].needed))]));
}
/** The text around the words, those marked: the piece of about `size` letters with the most different ones. Null without any. */
function passage(text: string, list: Meant[], size = 180): { html: string; words: number } | null {
  const at: { i: number; n: number; w: number; fits: number }[] = [];
  for (const m of text.matchAll(WORDS)) { const s = wordStem(m[0]); list.forEach(({ stems }, w) => { const fits = stems.get(s); if (fits) at.push({ i: m.index, n: m[0].length, w, fits }); }); }
  if (!at.length) return null;
  let best = 0, most = -1;
  at.forEach((a, k) => { const seen = new Map<number, number>(); for (let j = k; j < at.length && at[j].i + at[j].n - a.i <= size; j++) seen.set(at[j].w, Math.max(seen.get(at[j].w) ?? 0, at[j].fits)); const v = seen.size * 10 + [...seen.values()].reduce((s, n) => s + n, 0); if (v > most) { most = v; best = k; } });
  let from = text.length <= size * 1.3 ? 0 : Math.max(0, at[best].i - 50), to = text.length <= size * 1.3 ? text.length : Math.min(text.length, from + size + 40);
  if (from) from = text.indexOf(' ', from) + 1 || from;
  if (to < text.length) to = Math.max(text.lastIndexOf(' ', to), at[best].i + at[best].n);
  let html = '', done = from;
  for (const a of at) if (a.i >= done && a.i + a.n <= to) { html += `${esc(text.slice(done, a.i))}<mark>${esc(text.slice(a.i, a.i + a.n))}</mark>`; done = a.i + a.n; }
  return { html: `${from ? '… ' : ''}${html}${esc(text.slice(done, to))}${to < text.length ? ' …' : ''}`, words: new Set(at.filter((a) => a.i >= from && a.i + a.n <= to).map((a) => a.w)).size };
}

const topicName = (d: Data, key: string) => d.topicNames?.[d.topics.indexOf(key)] || key;
const distName = (d: Data, id: string) => d.dists?.find((x) => x.key === id)?.name ?? ({ texlive: 'TeX Live', miktex: 'MiKTeX' } as Record<string, string>)[id] ?? id;
const stateText = (d: Data, p: Pkg) => p.where === 0 ? `TeX Live ${d.years[d.years.length - 1]}` : p.where === 1 ? 'in another package' : p.where === 2 ? `until ${lastYear(d, p) || '?'}` : p.where === 3 ? 'only on CTAN' : 'repository';
/** Short words for the topics offered first; CTAN's own are sentences. */
const SHORT: Record<string, string> = { graphics: 'Graphics', maths: 'Mathematics', table: 'Tables', class: 'Classes', font: 'Fonts' };
function chipText(d: Data, [k, v]: Chip): string {
  if (k === 'state') return { tl: `in TeX Live ${d.years[d.years.length - 1]}`, part: 'part of another package', was: 'was in TeX Live', ctan: 'only on CTAN', git: 'from a repository' }[v] ?? v;
  if (k === 'has') return HAS[v] ?? v;
  if (k === 'same') {
    const [what, y] = v.split('-'), c = d.stats.sat?.common, from = c?.changes?.pairs.find((b) => String(b.to) === y && b.from < b.to - 1)?.from, n = num((/^change/.test(what) ? c?.changes : c?.loads)?.packages ?? 0);
    return y ? `${{ bad: 'error in', open: 'not settled yet in', changed: `commands changed ${from ? `from ${from} to` : 'in'}` }[what] ?? what} ${y}, of the ${n} compared` : `the ${n} compared`;
  }
  if (k === 'dated' && v.includes('-')) return v.startsWith('1-') ? `last version up to ${v.slice(2)}` : `last version of ${v.replace('-', '–')}`;
  if (k === 'topic') return SHORT[v] ?? `topic ${topicName(d, v)}`;
  if (k === 'ships' || k === 'lacks') return `${k === 'ships' ? 'in' : 'not in'} ${distName(d, v)}`;
  return `${{ license: 'license', in: 'in release', new: 'new in', since: 'new since', gone: 'gone since', format: 'format', engine: 'loads with', fails: 'fails with', bad: 'incompatible with', tagging: 'tagging', rule: 'lint rule', severity: 'severity', broken: 'broken in', dated: 'last version of' }[k] ?? k} ${v}`;
}

/** Every chip there is, those of missing data left out. */
function vocabulary(d: Data, lists?: Lists | null): Chip[] {
  const all = (k: string, l: (string | number)[]) => l.map((v): Chip => [k, String(v)]), years = [...d.years].reverse(), later = years.slice(0, -1), sat = d.stats.sat, known = d.packages.some((p) => p.cmds !== null);
  return [...all('state', STATES.filter((s) => s === 'tl' || s === 'was' || (s === 'git' ? d.packages.some((p) => p.where === 4) : d.ctan))), ...all('ships', (d.dists ?? []).map((x) => x.key)), ...all('lacks', (d.dists ?? []).map((x) => x.key)), ...(known ? all('has', ['findings', 'clean', 'analyzed', 'open']) : []), ...(['clash', 'undefined', 'versions'] as const).filter((k) => sat?.[k]).map((k): Chip => ['has', k]),
    ...all('new', later), ...all('since', years.slice(1)), ...all('gone', later), ...all('in', years), ...all('format', Object.keys(d.stats.folders ?? {})), ...all('engine', Object.keys(sat?.engines ?? {})), ...all('fails', Object.keys(sat?.engines ?? {})),
    ...all('bad', d.years.filter((_, i) => sat?.releases?.[i]).reverse()), ...all('broken', (sat?.broken ?? []).filter((b) => b.gone + b.sig).map((b) => b.to)), ...all('tagging', Object.keys(sat?.tagging ?? {})), ...all('severity', Object.keys(sat?.severity ?? {})), ...all('topic', d.topics), ...all('license', d.licenses), ...all('rule', (sat?.rules ?? []).map((r) => r[0]))]
    .filter(([k]) => !NEEDS_LISTS.has(k) || lists !== null);
}

/** The filters offered for the words typed, best first. Nothing typed: the ones asked for most. */
function offers(d: Data, query: string, chips: Chip[], x: Extra = {}): Chip[] {
  const q = query.trim().toLowerCase(), on = new Set(chips.map((c) => c.join('\n'))), vocab = vocabulary(d, x.lists).filter((c) => !on.has(c.join('\n'))), last = String(d.years[d.years.length - 1]);
  if (!q) return [`new\n${last}`, `gone\n${last}`, 'state\nctan', 'state\ngit', 'lacks\ntexlive', 'ships\nmiktex', 'has\nfindings', `broken\n${last}`, 'topic\ngraphics', 'topic\nmaths', 'topic\ntable', 'topic\nclass', 'topic\nfont'].filter((f) => !/^(broken|has)/.test(f) || (d.stats.sat?.cover?.[0] ?? 0) >= ENOUGH).flatMap((f) => vocab.filter((c) => c.join('\n') === f));
  if (nameOf(query.trim())) return [];
  const typed = q.replace(/:\s*/, ' ').split(/\s+/);
  return vocab.map((c): [number, Chip] => {
    const v = c[1].toLowerCase(), text = chipText(d, c).toLowerCase(), parts = (c[0] === 'topic' ? `topic ${topicName(d, c[1])} ${text}`.toLowerCase() : text).split(/[\s-]+/);
    return [v === q || text === q || text === typed.join(' ') ? 0 : v.startsWith(q) ? 1 : typed.every((w) => parts.some((t) => t.startsWith(w))) ? 2 : q.length > 2 && v.includes(q) ? 3 : 9, c];
  }).filter(([n]) => n < 9).sort((a, b) => a[0] - b[0]).slice(0, 8).map(([, c]) => c);
}

/** What the releases did to the package, runs of releases that changed nothing as one. */
function history_(d: Data, p: Pkg, x: Detail): Step[] {
  const list: Step[] = [];
  d.years.forEach((year, i) => {
    const state = !has(p, i) ? (removedAt(p, i) ? 'removed' : '') : i === 0 ? 'first' : addedAt(p, i) ? 'added' : p.updated >> i & 1 ? 'updated' : 'same';
    const before = list[list.length - 1];
    if (before && (state === 'same' || (state === '' && (before.state === '' || before.state === 'removed')))) { before.until = year; return; }
    list.push({ year, until: year, version: x.v?.[i] ?? '', date: x.d?.[i] ?? '', state, came: x.fc?.[i]?.[0] ?? [], went: x.fc?.[i]?.[1] ?? [], what: state === 'updated' ? x.ch?.[i]?.filter((w) => w !== 'version') ?? null : null });
  });
  return list.filter((e) => e.state !== '');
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
const some = (n: number, one: string, more = `${one}s`) => `${num(n)} ${n === 1 ? one : more}`;
const bytes = (n: number) => n < 1e3 ? `${n} B` : n < 1e6 ? `${(n / 1e3).toFixed(n < 1e4 ? 1 : 0)} kB` : n < 1e9 ? `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB` : `${(n / 1e9).toFixed(1)} GB`;
const secs = (ms: number) => ms < 1000 ? `${num(Math.round(ms))} ms` : `${(ms / 1000).toFixed(ms < 1e4 ? 1 : 0)} s`;
const link = (p: Record<string, string | number>) => `#${new URLSearchParams(p as Record<string, string>).toString()}`;
const search_ = (q: string, chips: Chip[], sort = '') => { const u = new URLSearchParams(q.trim() ? { q } : {}); for (const [k, v] of chips) u.append(k, v); if (sort) u.set('sort', sort); const s = u.toString(); return s ? `#${s}` : ''; };
const to = (k: string, v: string | number, label: string, title = '') => `<a href="${esc(link({ [k]: v }))}"${title ? ` title="${esc(title)}"` : ''}>${label}</a>`;
const names = (l: string[]) => `<ul class="tl-names">${l.map((n) => `<li>${to('p', n, esc(n))}</li>`).join('')}</ul>`;
const out = (url: string, label: string) => /^https?:/.test(url) ? `<a href="${esc(url)}" rel="noopener">${esc(label)}</a>` : esc(label);
const tag = (text: string, kind = '', title = '') => `<span class="tl-tag${kind ? kind.startsWith('tl-') ? ` ${kind}` : ` tl-${kind}` : ''}"${title ? ` title="${esc(title)}"` : ''}>${esc(text)}</span>`;
const code = (s: string) => `<code>${esc(s)}</code>`;

/** At most `n` round steps up to `max`, and the axis' top. */
function ticks(max: number, n = 4): number[] {
  const raw = Math.max(max, 1) / n, base = 10 ** Math.floor(Math.log10(raw)), step = Math.max(1, [1, 2, 5, 10].map((m) => m * base).find((s) => s >= raw * 0.999)!);
  const list = [0];
  while (list[list.length - 1] < max) list.push(list[list.length - 1] + step);
  return list;
}

/** Every plot over releases has these margins and this height: a release is at the same x in each. */
const PAD = { l: 52, r: 8, t: 29, b: 36 }, TALL = 216, LOW = 134;
function frame(w: number, h: number, scale: number[], years: (number | string)[], unit: string, fmt = num, below = 'TeX Live release'): [string, (i: number) => number, (v: number) => number, number] {
  const band = (w - PAD.l - PAD.r) / years.length, top = scale[scale.length - 1], base = h - PAD.b;
  const x = (i: number) => PAD.l + band * (i + 0.5), y = (v: number) => base - (base - PAD.t) * v / top;
  const every = band < 26 ? 2 : 1;
  const grid = scale.map((v) => `<line class="tl-grid" x1="${PAD.l}" x2="${w - PAD.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${PAD.l - 6}" y="${y(v) + 4}" text-anchor="end">${esc(fmt(v))}</text>`).join('');
  const xs = years.map((year, i) => (years.length - 1 - i) % every ? '' : `<text aria-hidden="true" class="tl-year" data-year="${year}" x="${x(i).toFixed(1)}" y="${h - PAD.b + 15}" text-anchor="middle">${band < 40 && typeof year === 'number' ? `’${String(year).slice(2)}` : year}</text>`).join('');
  return [`<g aria-hidden="true">${grid}${xs}<text class="tl-unit" x="0" y="14">${esc(unit)}</text><text class="tl-unit" x="${(PAD.l + w - PAD.r) / 2}" y="${h - 4}" text-anchor="middle">${below}</text></g>`, x, y, band];
}
const svg = (w: number, h: number, label: string, body: string) => `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="group" aria-label="${esc(label)}">${body}</svg>`;

const PARTS: [string, string][] = [['same', 'unchanged'], ['updated', 'updated'], ['added', 'new']];
/** One column: its parts from the line up, its tip, and where it leads. */
/** `top`: what stands above the column instead of its sum. */
interface Col { up: [string, number][]; tip: string; top?: string; href?: string }
/** `n` of `all` in percent; 0 % and 100 % only where that is so. */
const column = (x: number, w: number, k: string, top: number, tall: number) => `<rect class="tl-b-${k}" x="${(x - w / 2).toFixed(1)}" y="${top.toFixed(1)}" width="${w.toFixed(1)}" height="${tall.toFixed(1)}"/>`;
const shot = (tip: string, href: string | undefined, body: string) => { const said = `aria-label="${esc(tip.replaceAll('\n', ', '))}" data-tip="${esc(tip)}"`; return href ? `<a class="tl-col" href="${esc(href)}" ${said}>${body}</a>` : `<g class="tl-col" tabindex="0" role="img" ${said}>${body}</g>`; };
/** A column per release with its sum on top, parts stacked; `under` says more in numbers below each year. */
function columns(w: number, years: (number | string)[], label: string, unit: string, cols: (Col | null)[], under: [string, string, (string | null)[]][] = [], h = TALL): string {
  const sum = (c: Col | null) => c?.up.reduce((s, [, n]) => s + n, 0) ?? 0, low = under.length ? under.length * 17 - 14 : 0, [axes, x, at_, band] = frame(w, h - low, ticks(Math.max(...cols.map(sum)) * 1.08), years, unit, num, under.length ? '' : undefined), bw = Math.min(72, band - 4), base = at_(0);
  const rows = under.map(([k, name, l], n) => `<text class="tl-under tl-u-${k}" x="0" y="${h - under.length * 17 + 12 + n * 17}">${esc(name)}</text>${l.map((t, i) => t ? `<text class="tl-under tl-u-${k}" x="${x(i).toFixed(1)}" y="${h - under.length * 17 + 12 + n * 17}" text-anchor="middle">${esc(band < 34 && /^[+−]/.test(t) ? t.slice(1) : t)}</text>` : '').join('')}`).join('');
  return svg(w, h, label, axes + cols.map((c, i) => {
    let at = 0;
    const y = at_, up = (c?.up ?? []).map(([k, n]) => { if (!n) return ''; const low = y(at), high = y(at += n); return column(x(i), bw, k, high, Math.max(1, low - high - (at < sum(c) ? 1 : 0))); }).join('');
    return shot(c?.tip ?? `${years[i]}: not known`, c?.href, `<rect class="tl-hit" x="${x(i) - band / 2}" y="${PAD.t}" width="${band}" height="${base - PAD.t}"/>${up}${c && band >= 34 ? `<text class="tl-sum-of" x="${x(i).toFixed(1)}" y="${(y(sum(c)) - 5).toFixed(1)}" text-anchor="middle">${c.top ?? num(sum(c))}</text>` : ''}`);
  }).join('') + `<g aria-hidden="true">${rows}</g>`);
}
/** A narrow bar for each of many years, the first one for all before. */
function bars(w: number, s: { from: number; n: number[]; label: string; look: string }): string {
  const h = TALL, scale = ticks(Math.max(...s.n), 4), [axes, , y] = frame(w, h, scale, [], 'packages', num, 'year of the last version'), band = (w - PAD.l - PAD.r) / s.n.length, base = y(0), every = band >= 34 ? 1 : band * 5 >= 40 ? 5 : 10;
  return svg(w, h, s.label, axes + s.n.map((n, i) => {
    const year = s.from + i, x = PAD.l + band * (i + .5), name = i ? String(year) : `${year} and before`;
    return `${i && year % every === 0 || !i && every < 10 ? `<text aria-hidden="true" x="${x.toFixed(1)}" y="${h - PAD.b + 15}" text-anchor="middle">${i ? year : `≤${String(year).slice(2)}`}</text>` : ''}${shot(`${name}: ${some(n, 'package')}`, search_('', [['dated', i ? String(year) : `1-${year}`]], '-needed'), `<rect class="tl-hit" x="${(x - band / 2).toFixed(1)}" y="${PAD.t}" width="${band.toFixed(1)}" height="${base - PAD.t}"/>${n ? column(x, Math.max(2, band - 2), s.look, y(n), Math.max(1, base - y(n))) : ''}`)}`;
  }).join(''));
}

/** A refusal as who says it and what: `Package hyperxmp Error: ...` is hyperxmp's, whatever loaded it, its lines' `(hyperxmp)` marks dropped. */
const spoken = (t: string): [string, string] => {
  const m = /^(?:(?:Fatal|Critical) )?(?:Package|Class) (\S+) (?:Error|Warning): (.*)$/s.exec(t);
  return m ? [`${m[1]} says:`, m[2]!.replaceAll(`(${m[1]}) `, '')] : /^it /.test(t) ? ['The package', t.slice(3)] : ['The package says:', t];
};

/** What the releases of TeX Live did to one package. */
interface Life { says?: Record<string, string>; href: string; years: number[]; at: ({ version: string; date: string; first: boolean; changed: boolean; tip: string } | null)[]; came: (number | null)[]; went: (number | null)[]; from: number[]; tips: string[]; works: (string | null)[] }
/** What a run said; '' is an error in pdfLaTeX before the other engines were tried, null no run. */
const outcome = (v: string | null, ok = 'ok') => v === null ? 'not run yet' : v === '' ? 'not settled yet' : v === 'ok' ? ok : `error: ${v}`;
/** Releases from left to right: the version as a bar as long as it stayed, the commands that came and went, whether it loads. On a narrow page from top to bottom. */
/** Whether it loads: a check, a cross, a question where it is not settled, a dash where it was not run. */
const sign = (x: number, y: number, v: string | null) => v === '' ? `<circle class="tl-w-ran" cx="${x}" cy="${y}" r="9"/><text class="tl-w-ask" x="${x}" y="${y + 4}" text-anchor="middle">?</text>` : v === null ? `<path class="tl-w-open" d="M${x - 4} ${y}h8"/>` : v === 'ok' ? `<circle class="tl-w-ok" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 4} ${y}l3 3.2 5.4-6"/>` : `<circle class="tl-w-bad" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 3.4} ${y - 3.4}l6.8 6.8m0-6.8l-6.8 6.8"/>`;
function life(w: number, s: Life): string {
  const n = s.years.length, cmds = s.came.some((c) => c !== null), works = s.works.some((c) => c !== null), label = `${s.years[0]} to ${s.years[n - 1]}: ${some(s.at.filter((a) => a?.changed).length, 'version')}`;
  const said = (i: number) => s.says?.[s.years[i]] ? spoken(s.says[s.years[i]]!).join(' ') : outcome(s.works[i], 'loads without an error'), fit = (t: string, room: number) => { const k = Math.floor(room / 7.4); return t.length > k ? `${t.slice(0, Math.max(1, k - 1))}…` : t; };
  // the releases a version stayed
  const runs: [number, number][] = [];
  s.at.forEach((a, i) => { if (!a) return; const last = runs[runs.length - 1]; if (last && last[1] === i - 1 && !a.changed) last[1] = i; else runs.push([i, i]); });
  const L = cmds || works ? 84 : 0, band = (w - L) / n;
  if (band >= 62) {
    const top = 26, tall = [...s.came, ...s.went].some(Boolean) ? 78 : 34, y1 = top + 44, h = y1 + (cmds ? tall : 0) + (works ? 34 : 0) - (cmds || works ? 0 : 14), x = (i: number) => L + band * i, lane = (y: number, t: string) => `<text aria-hidden="true" class="tl-side" x="0" y="${y}">${t}</text>`;
    // ten commands at least fill the height: one more is a small bar
    const up = Math.max(0, ...s.came.map((c) => c ?? 0)), down = Math.max(0, ...s.went.map((c) => c ?? 0)), unit = (tall - 34) / Math.max(10, up + down), zero = tall < 78 ? y1 + 8 : y1 + tall - 17 - down * unit;
    const amounts = cmds ? `${lane(zero + 4, 'commands')}${tall < 78 ? '' : `<line class="tl-zero" x1="${L}" x2="${w}" y1="${zero.toFixed(1)}" y2="${zero.toFixed(1)}"/>`}${s.years.map((year, i) => {
      const [a, b] = [s.came[i], s.went[i]];
      if (a === null || b === null) return '';
      // the commands of a run are compared with the run before: the bar stands at the later one
      const wide = band * (i - s.from[i]), cx = x(i) + band / 2, bw = Math.min(44, band - 16), since = wide > band ? `since ${s.years[s.from[i]]}` : '';
      return shot(s.tips[i], `#${new URLSearchParams({ p: s.href, s: 'history' })}`, `<rect class="tl-hit" x="${(x(i + 1) - wide).toFixed(1)}" y="${y1}" width="${wide.toFixed(1)}" height="${tall - 4}"/>${a ? column(cx, bw, 'added', zero - a * unit, a * unit) : ''}${b ? column(cx, bw, 'removed', zero, b * unit) : ''}${a ? `<text class="tl-sum-of" x="${cx.toFixed(1)}" y="${(zero - a * unit - 4).toFixed(1)}" text-anchor="middle">+${num(a)}</text>` : ''}${b ? `<text class="tl-sum-of" x="${cx.toFixed(1)}" y="${(zero + b * unit + 12).toFixed(1)}" text-anchor="middle">−${num(b)}</text>` : ''}${!a && !b ? `<text class="tl-since" x="${(since ? x(i + 1) - 6 : cx).toFixed(1)}" y="${(zero + (tall < 78 ? 4 : -5)).toFixed(1)}" text-anchor="${since ? 'end' : 'middle'}">no change${since && wide > 136 ? ` ${since}` : ''}</text>` : since ? `<text class="tl-since" x="${(cx - bw / 2 - 6).toFixed(1)}" y="${(zero - 5).toFixed(1)}" text-anchor="end">${since}</text>` : ''}`);
    }).join('')}` : '';
    return svg(w, h, label, `${s.years.map((year, i) => `<text aria-hidden="true" class="tl-year" data-year="${year}" x="${(x(i) + band / 2).toFixed(1)}" y="14" text-anchor="middle">${year}</text>${i ? `<line class="tl-grid" x1="${x(i).toFixed(1)}" x2="${x(i).toFixed(1)}" y1="22" y2="${h}"/>` : ''}`).join('')}${L ? lane(top + 17, 'version') : ''}
${runs.map(([a, b]) => { const v = s.at[a]!, wide = band * (b - a + 1) - 6, t = v.version || v.date || 'not given'; return shot(v.tip, link({ y: s.years[a] }), `<rect class="tl-run" x="${(x(a) + 3).toFixed(1)}" y="${top}" width="${wide.toFixed(1)}" height="26" rx="6"/><text class="tl-run-of" x="${(x(a) + 3 + wide / 2).toFixed(1)}" y="${top + 17}" text-anchor="middle">${esc(fit(t, wide - 6))}</text>`); }).join('')}
${amounts}${works ? `${lane(h - 12, 'loads')}${s.years.map((year, i) => s.at[i] || s.works[i] !== null ? `<g class="tl-col" tabindex="0" role="img" aria-label="${esc(`${year}: ${said(i)}`)}" data-tip="${esc(`${year}: ${said(i)}`)}">${sign(Math.round(x(i) + band / 2), h - 16, s.works[i])}</g>` : '').join('')}` : ''}`);
  }
  const row = 28, h = n * row + 20, cx = w - 14, mid = works ? w - 44 : w - 4, gaps = s.years.some((_, i) => i - s.from[i] > 1 && (s.came[i] || s.went[i])), run = cmds ? Math.max(90, w - 48 - (gaps ? 176 : 130)) : w - 48 - (works ? 40 : 0);
  return svg(w, h, label, `<text aria-hidden="true" class="tl-side" x="48" y="12">version</text>${cmds ? `<text aria-hidden="true" class="tl-side" x="${mid}" y="12" text-anchor="end">commands</text>` : ''}${works ? `<text aria-hidden="true" class="tl-side" x="${w}" y="12" text-anchor="end">loads</text>` : ''}
${s.years.map((year, i) => { const y = 20 + (n - 1 - i) * row; return `<text aria-hidden="true" class="tl-year" data-year="${year}" x="0" y="${y + 18}">${year}</text><line class="tl-grid" x1="0" x2="${w}" y1="${y}" y2="${y}"/>${s.came[i] !== null ? `<text class="tl-under" x="${mid}" y="${y + 18}" text-anchor="end">${s.came[i] || s.went[i] ? `${s.came[i] ? `<tspan class="tl-u-added">+${num(s.came[i]!)}</tspan>` : ''}${s.went[i] ? ` <tspan class="tl-u-removed">−${num(s.went[i]!)}</tspan>` : ''}${i - s.from[i] > 1 && 7 * (num(s.came[i]!).length + num(s.went[i]!).length + 14) < mid - 48 - run ? ` <tspan class="tl-since">since ${s.years[s.from[i]]}</tspan>` : ''}` : 'no change'}</text>` : ''}${works && (s.at[i] || s.works[i] !== null) ? `<g class="tl-col" role="img" aria-label="${esc(`${year}: ${said(i)}`)}" data-tip="${esc(`${year}: ${said(i)}`)}">${sign(cx, y + 14, s.works[i])}</g>` : ''}`; }).join('')}
${runs.map(([a, b]) => { const v = s.at[a]!, y = 20 + (n - 1 - b) * row, t = v.version || v.date || 'not given'; return shot(v.tip, link({ y: s.years[a] }), `<rect class="tl-run" x="48" y="${y + 2}" width="${run}" height="${row * (b - a + 1) - 4}" rx="6"/><text class="tl-run-of" x="${48 + run / 2}" y="${y + row * (b - a + 1) / 2 + 4}" text-anchor="middle">${esc(fit(t, run - 8))}</text>`); }).join('')}`);
}

/** The most used packages, each above what it loads; what it touches lights up under the pointer (`.tl-near`). */
function atlas(w: number, m: Map_ & { look: string[] }): string {
  const [cols, rows, at] = m.at.find(([c]) => c * (c > 8 ? 98 : 84) <= w) ?? m.at[m.at.length - 1], cw = w / cols, top = m.used[0], size = (k: number) => 5 + 19 * Math.sqrt(m.used[k] / top);
  const cut = (t: string) => { const n = Math.floor((cw - 4) / 7); return t.length > n ? `${t.slice(0, n - 1)}…` : t; }, half = (k: number) => Math.max(size(k), cut(m.nodes[k]).length * 3.4 + 5), GAP = 44;
  // a row is as high as its largest package; lines go aside only in the gaps between two rows
  const row = Array.from({ length: rows }, (_, r) => m.nodes.flatMap((_, k) => at[k]?.[1] === r ? [k] : [])), big = row.map((l) => Math.max(...l.map(size))), ys: number[] = [];
  big.forEach((b, r) => ys.push(r ? ys[r - 1] + big[r - 1] + 19 + GAP + b : b + 3));
  const h = ys[rows - 1] + big[rows - 1] + 22, x = (k: number) => at[k]![0] * cw, y = (k: number) => ys[at[k]![1]], there = ([a, b]: [number, number]) => at[a] && at[b], taken: number[][] = row.map(() => []);
  /** Where a line that heads for `to` passes a row: beside every package, away from the lines already there. */
  const pass = (r: number, to: number) => {
    let best = to, cost = Infinity;
    for (let c = 4; c < w - 3; c += 6) {
      const n = Math.abs(c - to) + 30 * taken[r].filter((t) => Math.abs(t - c) < 5).length;
      if (n < cost && row[r].every((k) => Math.abs(x(k) - c) > half(k) + 5)) { best = c; cost = n; }
    }
    taken[r].push(best);
    return best;
  };
  const edge = ([a, b]: [number, number], k: string) => {
    const [from, to] = at[a]![1] <= at[b]![1] ? [a, b] : [b, a], end = at[to]![1];
    let px = x(from), d = `M${px.toFixed(1)} ${(y(from) + size(from) + 19).toFixed(1)}`;
    for (let r = at[from]![1]; r < end; r++) {
      const next = r + 1 === end ? x(to) : pass(r + 1, px + (x(to) - px) / (end - r)), y1 = ys[r] + big[r] + 19, y2 = y1 + GAP, mid = (y1 + y2) / 2;
      d += `V${y1.toFixed(1)}C${px.toFixed(1)} ${mid.toFixed(1)} ${next.toFixed(1)} ${mid.toFixed(1)} ${next.toFixed(1)} ${y2.toFixed(1)}`;
      px = next;
    }
    return `<path class="tl-edge${k}" data-a="${a}" data-b="${b}" d="${d}V${(y(to) - size(to)).toFixed(1)}"/>`;
  };
  const out = (k: number) => [...m.edges, ...m.more].filter(([a]) => a === k).map(([, b]) => m.nodes[b]);
  return svg(w, h, 'the most used packages, each above the ones it loads; arrow keys walk through them', `<g>${m.edges.filter(there).map((e) => edge(e, '')).join('')}${m.more.filter(there).map((e) => edge(e, ' tl-more-of')).join('')}</g>${m.nodes.map((n, k) => {
    if (!at[k]) return '';
    const l = out(k), tip = `${n}: used by ${some(m.used[k], 'package')}${l.length ? `\nloads ${l.slice(0, 6).join(', ')}${l.length > 6 ? ` and ${l.length - 6} more` : ''}` : ''}`;
    return `<a class="tl-spot tl-k-${m.look[k]}" data-k="${k}" href="${esc(link({ p: n }))}" tabindex="${k ? -1 : 0}" aria-label="${esc(tip.replace('\n', ', '))}" data-tip="${esc(tip)}"><circle cx="${x(k).toFixed(1)}" cy="${y(k).toFixed(1)}" r="${size(k).toFixed(1)}"/><rect x="${(x(k) - cut(n).length * 3.4 - 5).toFixed(1)}" y="${(y(k) + size(k) + 1).toFixed(1)}" width="${(cut(n).length * 6.8 + 10).toFixed(1)}" height="17" rx="4"/><text x="${x(k).toFixed(1)}" y="${(y(k) + size(k) + 13).toFixed(1)}" text-anchor="middle">${esc(cut(n))}</text></a>`;
  }).join('')}`);
}

/** A package beside another: its name, and how the other sees it. */
type Node_ = [name: string, note: string, when?: string];
/** Options by name, or the test a load stands behind: it has a backslash and is set as code. */
const whenOf = (w?: string, set = (t: string) => t) => {
  if (w === undefined) return '';
  const l = [...new Set(w.split(/, (?![^{]*\})/).filter(Boolean))], tests = l.filter((t) => t.includes('\\')), names = l.filter((t) => !t.includes('\\'));
  return [names.length ? `with the option${names.length > 1 ? 's' : ''} ${set(names.join(', '))}` : '', tests.length ? `behind ${tests.slice(0, 3).map(set).join(', ')}${tests.length > 3 ? ` and ${tests.length - 3} more` : ''}` : ''].filter(Boolean).join(' or ') || 'under a condition';
};
/** What a package loads on the left, who uses it on the right, the rest of each side as a number. On a narrow page above and below. */
function graph(w: number, name: string, loads: Node_[], needs: Node_[], more: [number, number], some_ = 0, opts = false): string {
  const row = 25, box = 20, wide = w >= 560, cut = (t: string, room: number) => { const n = Math.floor(room / 7.3); return t.length > n ? `${t.slice(0, Math.max(1, n - 1))}…` : t; };
  const node = (x: number, y: number, bw: number, [n, note, when]: Node_, k: string, says: string) => `<a class="tl-node tl-${k}" href="${esc(link({ p: n }))}" aria-label="${esc(`${says} ${n} ${whenOf(when)}`.trim())}" data-tip="${esc(`${note ? `${n}: ${note}` : n}${when === undefined ? '' : `\nloaded ${whenOf(when)}`}`)}"><rect x="${x.toFixed(1)}" y="${(y - box / 2).toFixed(1)}" width="${bw.toFixed(1)}" height="${box}" rx="5"/><text x="${(x + 8).toFixed(1)}" y="${(y + 4).toFixed(1)}">${esc(cut(n, bw - 14))}</text></a>`;
  const rest = (x: number, y: number, n: number, id: string) => n ? `<a class="tl-node tl-rest-of" href="${esc(link({ p: name, s: id }))}" aria-label="${esc(`${num(n)} more, as a list`)}"><text x="${(x + 8).toFixed(1)}" y="${(y + 4).toFixed(1)}">+ ${num(n)} more</text></a>` : '';
  const all = loads.length + more[0], says = `loads ${num(all - some_)}${some_ ? ` · ${num(some_)} ${opts ? 'with options' : 'under a condition'}` : ''}`, label = `${name} ${says} and is used by ${num(needs.length + more[1])}`, head = (x: number, y: number, t: string) => `<text aria-hidden="true" class="tl-side" x="${x.toFixed(1)}" y="${y}">${esc(t)}</text>`;
  const n = [loads.length + (more[0] ? 1 : 0), needs.length + (more[1] ? 1 : 0)];
  if (wide) {
    const bw = Math.min(210, (w - 170) / 3), rows = Math.max(n[0], n[1], 1), h = rows * row + 26, mid = 26 + rows * row / 2, one = n[0] && n[1] ? 0 : n[0] ? 1 : -1, cx = w / 2 + one * Math.min(160, w / 8), cw = Math.min(bw + 20, Math.max(90, name.length * 8.6 + 26)), left = Math.max(0, cx - cw / 2 - 110 - bw), right = Math.min(w - bw, cx + cw / 2 + 110);
    const at = (k: number, i: number) => 26 + (rows - n[k]) * row / 2 + (i + 0.5) * row, edge = (x1: number, y1: number, x2: number, y2: number, k: string, when?: string) => `<path class="tl-edge tl-${k}${when === undefined ? '' : ' tl-dashed'}" d="M${x1.toFixed(1)} ${y1.toFixed(1)}C${((x1 + x2) / 2).toFixed(1)} ${y1.toFixed(1)} ${((x1 + x2) / 2).toFixed(1)} ${y2.toFixed(1)} ${x2.toFixed(1)} ${y2.toFixed(1)}"/>`;
    return svg(w, h, label, `${n[0] ? head(left, 12, says) : ''}${n[1] ? head(right, 12, `used by ${num(needs.length + more[1])}`) : ''}
${loads.map((l, i) => edge(left + bw, at(0, i), cx - cw / 2, mid, 'loads', l[2])).join('')}${needs.map((_, i) => edge(cx + cw / 2, mid, right, at(1, i), 'needs')).join('')}
${loads.map((l, i) => node(left, at(0, i), bw, l, 'loads', 'loads')).join('')}${rest(left, at(0, loads.length), more[0], 'loads')}
<g class="tl-self"><rect x="${(cx - cw / 2).toFixed(1)}" y="${mid - 16}" width="${cw.toFixed(1)}" height="32" rx="7"/><text x="${cx}" y="${mid + 5}" text-anchor="middle">${esc(cut(name, cw - 8))}</text></g>
${needs.map((l, i) => node(right, at(1, i), bw, l, 'needs', 'used by')).join('')}${rest(right, at(1, needs.length), more[1], 'needed')}`);
  }
  // narrow: a rail down the left edge, what it loads above the name, who uses it below
  const x = 26, bw = Math.min(260, w - x), top = n[0] ? 22 : 0, self = top + n[0] * row + 18, below = self + (n[1] ? 40 : 18), h = below + n[1] * row, up = (i: number) => top + (i + 0.5) * row, down = (i: number) => below + (i + 0.5) * row;
  const rail = (y: number, k: string, when?: string) => `<path class="tl-edge tl-${k}${when === undefined ? '' : ' tl-dashed'}" d="M8 ${self}V${y.toFixed(1)}H${x}"/>`;
  return svg(w, h, label, `${n[0] ? head(x, 12, says) : ''}${n[1] ? head(x, below - 6, `used by ${num(needs.length + more[1])}`) : ''}${loads.map((l, i) => rail(up(i), 'loads', l[2])).join('')}${needs.map((_, i) => rail(down(i), 'needs')).join('')}
${loads.map((l, i) => node(x, up(i), bw, l, 'loads', 'loads')).join('')}${rest(x, up(loads.length), more[0], 'loads')}<g class="tl-self"><rect x="0" y="${self - 14}" width="${Math.min(w, name.length * 8.6 + 26).toFixed(1)}" height="28" rx="7"/><text x="13" y="${self + 5}">${esc(cut(name, w - 26))}</text></g>
${needs.map((l, i) => node(x, down(i), bw, l, 'needs', 'used by')).join('')}${rest(x, down(needs.length), more[1], 'needed')}`);
}

/** What changed per package: gone and changed to the left, new to the right, on one scale. */
function moves(w: number, l: Moved[]): string {
  const row = 26, top = 20, wide = w >= 560, name = wide ? Math.min(190, w * .24) : 104, when = 70, L = name + 26, R = w - when - 34, left = Math.max(1, ...l.map((m) => m[3] + m[4])), right = Math.max(1, ...l.map((m) => m[5]));
  const zero = L + (R - L) * Math.min(.5, Math.max(.3, left / (left + right))), unit = Math.min((zero - L) / left, (R - zero) / right), size = (n: number) => n ? Math.max(2, n * unit) : 0, cut = (t: string) => { const n = Math.floor(name / 7.6); return t.length > n ? `${t.slice(0, n - 1)}…` : t; };
  return svg(w, top + l.length * row + 2, 'commands gone, changed and new per package', `<text aria-hidden="true" class="tl-side" x="${w}" y="14" text-anchor="end">release</text><line class="tl-zero" x1="${zero.toFixed(1)}" x2="${zero.toFixed(1)}" y1="${top}" y2="${top + l.length * row}"/>${l.map((m, i) => {
    const [n, from, to, gone, changed, added] = m, y = top + i * row, a = size(gone), b = size(changed), c = size(added), bar = (x: number, bw: number, k: string) => bw ? `<rect class="tl-b-${k}" x="${x.toFixed(1)}" y="${y + 6}" width="${bw.toFixed(1)}" height="14"/>` : '', at = (x: number, t: string, end: string) => `<text class="tl-sum-of" x="${x.toFixed(1)}" y="${y + 17}" text-anchor="${end}">${t}</text>`;
    return shot(`${n}, ${from} to ${to}\n${num(gone)} commands gone\n${num(changed)} with changed arguments\n${num(added)} new`, link({ p: n, s: 'history' }), `<rect class="tl-hit" x="0" y="${y}" width="${w}" height="${row}"/><text class="tl-row-of" x="0" y="${y + 17}">${esc(cut(n))}</text>${bar(zero - a, a, 'removed')}${bar(zero - a - b, b, 'updated')}${bar(zero, c, 'added')}${gone + changed ? at(zero - a - b - 5, num(gone + changed), 'end') : ''}${added ? at(zero + c + 5, `+${num(added)}`, 'start') : ''}<text x="${w}" y="${y + 17}" text-anchor="end">${between(from, to)}</text>`);
  }).join('')}`);
}
const between = (from: number, to: number) => from === to - 1 ? `${to}` : `${from}–${to}`;

/** What a view draws once its width is known. Plain data: the views are made in a worker. */
type Spec =
  | { t: 'columns'; years: (number | string)[]; label: string; unit: string; cols: (Col | null)[]; parts: [string, string][]; under?: [string, string, (string | null)[]][]; h?: number }
  | { t: 'bars'; from: number; n: number[]; label: string; look: string }
  | { t: 'life' } & Life
  | { t: 'map' } & Map_ & { look: string[] }
  | { t: 'moves'; rows: Moved[] }
  | { t: 'graph'; name: string; loads: Node_[]; needs: Node_[]; more: [number, number]; some?: number; opts?: boolean };
const drawn = (s: Spec, w: number): string => s.t === 'columns' ? columns(w, s.years, s.label, s.unit, s.cols, s.under, s.h) : s.t === 'bars' ? bars(w, s) : s.t === 'life' ? life(w, s) : s.t === 'map' ? atlas(w, s) : s.t === 'moves' ? moves(w, s.rows.slice(0, LINES)) : graph(w, s.name, s.loads, s.needs, s.more, s.some, s.opts);
/** The numbers of a plot: its head and a row per release. */
function numbers(s: Spec): (string | number)[][] {
  if (s.t === 'bars') return [['year', 'packages'], ...s.n.map((n, i) => [i ? String(s.from + i) : `to ${s.from}`, n])];
  if (s.t === 'life') return [['TeX Live', 'version', 'new commands', 'commands gone', 'loads'], ...s.years.map((y, i) => [String(y), s.at[i]?.version || s.at[i]?.date || (s.at[i] ? 'not given' : 'not in it'), s.came[i] ?? '', s.went[i] ?? '', s.says?.[y] ? spoken(s.says[y]!).join(' ') : outcome(s.works[i])])];
  if (s.t === 'map') return [['package', 'used by', 'loads'], ...s.nodes.map((n, k) => [n, s.used[k], [...s.edges, ...s.more].filter(([a]) => a === k).map(([, b]) => s.nodes[b]).join(' ') || 'none of these'])];
  if (s.t === 'moves') return [['package', 'from', 'to', 'commands gone', 'arguments changed', 'new commands'], ...s.rows.map(([n, a, b, ...m]) => [n, String(a), String(b), ...m])];
  if (s.t === 'columns') {
    const under = (s.under ?? []).filter((u) => !s.parts.some((p) => p[1] === u[1]));
    return [['TeX Live', ...s.parts.map((p) => p[1]), 'all', ...under.map((u) => u[1])], ...s.years.map((y, i) => { const c = s.cols[i], n = (k: string) => c?.up.find((u) => u[0] === k)?.[1] ?? ''; return [String(y), ...s.parts.map((p) => n(p[0])), c ? c.up.reduce((a, u) => a + u[1], 0) : '', ...under.map((u) => u[2][i] ?? '')]; })];
  }
  return [['direction', 'package', 'only'], ...s.loads.map((l) => ['loads', l[0], whenOf(l[2])]), ...s.needs.map((l) => ['used by', l[0], ''])];
}
const csv = (rows: (string | number)[][]) => rows.map((r) => r.map((c) => /[",\n]/.test(String(c)) ? `"${String(c).replaceAll('"', '""')}"` : c).join(',')).join('\r\n') + '\r\n';

/** Plots of the view shown, drawn once their column's width is known and again when it changes. */
type Plots = Record<string, Spec>;
interface View { html: string; plots?: Plots; title?: string }
const slot = (name: string, h: number | string = TALL) => `<div class="tl-plot" data-plot="${name}" data-h="${h}"></div>`;
const TOOLS = '<div class="tl-tools"><button type="button" data-tool="csv" title="Download as CSV" aria-label="download the numbers as CSV"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v8M4.8 7L8 10.2 11.2 7M3 13.5h10"/></svg></button><button type="button" data-tool="raw" title="Open the numbers in a new tab" aria-label="open the numbers in a new tab"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M9 2.5h4.5V7M13.2 2.8L7.5 8.5M6.5 3.5H3v9.5h9.5V9.5"/></svg></button></div>';
/** A plot with its title, its tools, and its numbers as a table for who cannot see it. */
const figure = (name: string, title: string, s: Spec, h = TALL, key = '') => {
  const [head, ...rows] = numbers(s), f = (c: string | number) => typeof c === 'number' ? num(c) : c || 'not known';
  return `<figure class="tl-fig" data-fig="${name}"><figcaption><h3>${esc(title)}</h3>${key}</figcaption>${slot(name, h)}${TOOLS}<table class="tl-heard"><caption>${esc(title)}</caption><thead><tr>${head.map((c) => `<th scope="col">${esc(c)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c, i) => i ? `<td>${esc(f(c))}</td>` : `<th scope="row">${esc(c)}</th>`).join('')}</tr>`).join('')}</tbody></table></figure>`;
};
const legend = (parts: [string, string][]) => `<span class="tl-key">${parts.map(([k, t]) => `<span><i class="tl-b-${k}"></i>${esc(t)}</span>`).join('')}</span>`;

/** Links of one kind are told apart by their host, and by a number where that is the same. */
function named_(l: [string, string][]): [string, string][] {
  const host = (url: string) => { const h = /^https?:\/\/(?:www\.)?([^/:?#]+)/.exec(url)?.[1].toLowerCase() ?? url; return { github: 'GitHub', gitlab: 'GitLab', codeberg: 'Codeberg', bitbucket: 'Bitbucket' }[h.split('.')[0]] ?? h; }, twice = (l: [string, string][], t: string) => l.filter((o) => o[1] === t).length > 1;
  const by = l.map(([url, t]): [string, string] => [url, !twice(l, t) ? t : t === 'Repository' ? host(url) : `${t} (${host(url)})`]), n: Record<string, number> = {};
  return by.map(([url, t]) => [url, twice(by, t) ? `${t} ${n[t] = (n[t] ?? 0) + 1}` : t]);
}

/** One line of a card: a name, what it is or how much of it there is. */
interface Item { label: string; href: string; note?: string; n?: number; used?: number; look?: string; title?: string; mono?: boolean }
const LINES = 10;
/** A short list that answers one question; its title leads to all of it. */
function answer(title: string, all: string, count: number | null, items: Item[]): string {
  const max = Math.max(1, ...items.map((i) => i.n ?? 0));
  const li = items.slice(0, items[0]?.n === undefined ? 2 * LINES : LINES).map((i) => `<li${i.look ? ` class="${i.look}"` : ''}><a href="${esc(i.href)}"${i.title ? ` title="${esc(i.title)}"` : ''}><span class="tl-name">${i.mono ? code(i.label) : esc(i.label)}</span>${i.n === undefined ? `<span class="tl-note1">${esc(i.note ?? '')}</span>${i.used ? `<em>${num(i.used)}</em>` : ''}` : `<i><b style="width:${(100 * i.n / max).toFixed(1)}%"></b></i><em>${num(i.n)}</em>`}</a></li>`).join('');
  return `<section class="tl-card${items[0]?.n === undefined ? ' tl-words' : ''}"><h3>${all ? `<a href="${esc(all)}">${esc(title)}</a>` : esc(title)}${count === null ? '' : ` <span class="tl-n">${num(count)}</span>`}</h3><ol>${li}</ol></section>`;
}
/** Parts of a whole: a badge with its number for each, and one bar. */
const parts = (list: [string, number, string, string, string?][]) => `<div class="tl-whole" aria-hidden="true">${list.filter((p) => p[1]).map(([, n, kind]) => `<span class="${kind}" style="flex-grow:${n}"></span>`).join('')}</div>`;

function overview(d: Data): View {
  const last = d.years.length - 1, newest = d.years[last], first = d.years[0], sat = d.stats.sat, c = d.ctan, plots: Plots = {}, one = (k: string, v: string | number) => search_('', [[k, String(v)]]);
  // each number counts the rows its link lists
  const count = (...chips: Chip[]) => { const keep = filter(d, chips); return d.packages.filter(keep).length; }, state = (v: string) => [count(['state', v]), hue(['state', v]), one('state', v)] as [number, string, string];
  const whole: [string, number, string, string, string?][] = c ? [[`in TeX Live ${newest}`, ...state('tl')], ['in another package', ...state('part'), 'CTAN lists it, TeX Live ships it inside another package'], ['only on CTAN', ...state('ctan')], ['gone from TeX Live', ...state('was')], ['from repositories', ...state('git')]]
    : [[`in TeX Live ${newest}`, count(['in', String(newest)]), hue(['state', 'tl']), one('in', newest)], ['gone from TeX Live', count(['gone', String(newest)]), hue(['state', 'was']), one('gone', newest)]];
  const badge = ([label, n, kind, href, note]: [string, number, string, string, string?]) => n ? `<a class="tl-tag ${kind}" href="${esc(href)}"${note ? ` title="${esc(note)}"` : ''}><b>${num(n)}</b> ${esc(label)}</a>` : '';
  const run = count(['has', 'analyzed']), open = count(['has', 'open']), others = (d.dists ?? []).slice(1).map((x) => badge([`in ${x.name}`, count(['ships', x.key]), hue(['ships', x.key]), one('ships', x.key)]));
  const head = `<section class="tl-sum" aria-label="packages"><div class="tl-sum-top"><h2 class="tl-total"><a href="#sort=-needed">${num(d.packages.length)} packages</a></h2>${run ? `<a class="tl-quiet" href="${esc(one('has', 'analyzed'))}">${num(run)} of ${num(run + open)} analyzed</a>` : ''}</div><div class="tl-badges">${whole.map(badge).join('')}${others.join('')}</div>${parts(whole)}</section>`;

  const changes = (k: string, name: string, f: (r: Release) => number, sign: string): [string, string, (string | null)[]] => [k, name, d.releases.map((r, i) => i ? `${sign}${num(f(r))}` : null)];
  plots.releases = { t: 'columns', years: d.years, label: 'packages per release', unit: 'packages', parts: PARTS, h: 290, under: [changes('added', 'new', (r) => r.added, '+'), changes('removed', 'removed', (r) => r.removed, '−')], cols: d.releases.map((r, i) => ({ up: i ? [['same', r.total - r.added - r.updated], ['updated', r.updated], ['added', r.added]] : [['same', r.total]], href: link({ y: r.year }), tip: [`${r.year}: ${num(r.total)} packages`, ...(i ? [`${num(r.updated)} updated`, `${num(r.added)} new`, `${num(r.removed)} removed`] : [])].join('\n') })) };
  const wide = [figure('releases', 'Packages in TeX Live', plots.releases, 290, legend(PARTS))], m = d.stats.map;
  if (m?.nodes.length) {
    const group = (n: string) => { const p = d.byName.get(n), t = p?.topics.map((t) => d.topics[t]).filter((t) => !/^tagged-pdf/.test(t)).map(groupOf).find((g) => g[1] !== 'grey'); return t ?? groupOf(''); }, groups = m.nodes.map(group);
    plots.map = { t: 'map', ...m, look: groups.map((g) => g[1]) };
    wide.push(figure('map', 'The core of TeX Live', plots.map, 0, `<span class="tl-key">${[...new Map(groups.map((g) => [g[0], g])).values()].sort((a, b) => Number(a[1] === 'grey') - Number(b[1] === 'grey')).map((g) => `<span class="tl-q tl-circle tl-k-${g[1]}">${esc(g[0])}</span>`).join('')}</span>`));
  }
  const figs: string[] = [];
  // releases side by side stand on the same packages: those run in each of them
  const { loads, changes: moved } = sat?.common ?? {};
  if (moved?.rows?.length && moved.packages >= SOME) {
    const uses = (m: Moved) => d.byName.get(m[0])?.needed ?? 0, rows = [...moved.rows].sort((a, b) => b[3] + b[4] - a[3] - a[4] || uses(b) - uses(a) || b[2] - a[2]), sum = (k: 3 | 4 | 5) => rows.reduce((n, m) => n + m[k], 0), all = moved.pairs.filter((b) => b.lost + b.altered + b.grew).map((b): Chip => ['same', `changed-${b.to}`]);
    // one row a package: the release that changed most
    plots.changes = { t: 'moves', rows: rows.filter((m, i) => rows.findIndex((o) => o[0] === m[0]) === i) };
    figs.push(figure('changes', 'Packages whose commands changed', plots.changes, 0, `<span class="tl-key"><span><a href="${esc(search_('', all, '-needed'))}">${num(plots.changes.rows.length)} of ${some(moved.packages, 'package')}</a></span><span><i class="tl-b-removed"></i>${num(sum(3))} commands gone</span><span><i class="tl-b-updated"></i>${num(sum(4))} with changed arguments</span><span><i class="tl-b-added"></i>${num(sum(5))} new</span></span>`));
  }
  const failed = (loads?.names ?? []).filter(([, of]) => Object.values(of).some((v) => Array.isArray(v)));
  if (loads && failed.length >= 3) {
    const why = (of: Record<string, string | [string, string, string?]>) => { const l = Object.keys(of).sort().reverse().map((y) => of[y]).filter((v) => Array.isArray(v)); return l.find((v) => v[2])?.[2] || l.find((v) => v[1])?.[1]?.replace(/^(?:(?:Package|Class) \S+|LaTeX) Error: /, '').replace(/\.? See the .*$/, '') || ''; };
    figs.push(`<section class="tl-fig tl-out"><figcaption><h3>Packages that do not load</h3></figcaption><table><thead><tr><th scope="col"><span class="tl-heard">package</span></th>${loads.years.map((y) => `<th scope="col">${y}</th>`).join('')}</tr></thead><tbody>${failed.slice(0, LINES).map(([name, of]) => `<tr><th scope="row">${to('p', name, esc(name))}${why(of) ? ` <small>${esc(why(of))}</small>` : ''}</th>${loads.years.map((y) => { const [k, t] = of[y] === undefined ? ['ok', 'loads'] : Array.isArray(of[y]) ? ['error', 'error'] : [null, 'not known']; return `<td title="${t}"><svg viewBox="0 0 20 20" aria-hidden="true">${sign(10, 10, k)}</svg><span class="tl-heard">${t}</span></td>`; }).join('')}</tr>`).join('')}</tbody></table>${failed.length > LINES ? `<p><a href="${esc(search_('', loads.years.filter((_, i) => loads.bad[i]).map((y): Chip => ['same', `bad-${y}`]), '-needed'))}">+ ${num(failed.length - LINES)} more</a></p>` : ''}</section>`);
  }

  const byUse = (a: Pkg, b: Pkg) => b.needed - a.needed || (a.low < b.low ? -1 : 1), used = (l: Pkg[], look = ''): Item[] => [...l].sort(byUse).slice(0, LINES).map((p) => ({ label: p.name, href: link({ p: p.name }), n: p.needed, look, title: `${p.short}, used by ${some(p.needed, 'package')}` }));
  const few = (l: [Pkg, string][], says: string) => l.length ? `<p class="tl-few"><b>${esc(says)}</b> ${l.map(([p, t]) => `<span>${to('p', p.name, esc(p.name))}${t ? ` ${esc(t)}` : ''}</span>`).join(' ')}</p>` : '';
  // tagged PDF: the four answers by packages and by use
  const styles = d.packages.filter((p) => p.where === 0 && p.files.length), kinds = ([['works', 'green', ['tagged-pdf']], ['in part', 'amber', ['tagged-pdf-partially']], ['does not', 'red', ['tagged-pdf-incompatible', 'tagged-pdf-unsupported']]] as [string, string, string[]][]).map(([t, look, keys]) => { const known = keys.filter((k) => d.topics.includes(k)), chips = known.map((k): Chip => ['topic', k]); return { t, look, chips, l: chips.length ? styles.filter(filter(d, chips)) : [] }; });
  if (kinds.some((k) => k.l.length)) {
    const all = [...kinds, { t: 'not checked', look: 'grey', chips: [['has', 'untagged']] as Chip[], l: styles.filter(filter(d, [['has', 'untagged']])) }], uses = all.map((k) => k.l.reduce((s, p) => s + p.needed, 0)), most = [Math.max(...all.map((k) => k.l.length), 1), Math.max(...uses, 1)];
    const bar = (n: number, i: number) => `<i><b style="width:${(100 * n / most[i]).toFixed(1)}%"></b></i><em>${num(n)}</em>`;
    figs.push(`<section class="tl-card tl-two"><h3>Tagged PDF</h3><p class="tl-cols" aria-hidden="true"><span></span><span>packages</span><span>uses</span></p><ol>${all.map((k, i) => `<li class="${mark('square', k.look)}"><a href="${esc(search_('', k.chips, '-needed'))}" aria-label="${esc(`${k.t}: ${some(k.l.length, 'package')}, ${num(uses[i])} uses`)}"><span class="tl-name">${esc(k.t)}</span>${bar(k.l.length, 0)}${bar(uses[i], 1)}</a></li>`).join('')}</ol>${few([...all[2].l].sort(byUse).slice(0, 36).map((p) => [p, num(p.needed)]), 'Most used that do not')}</section>`);
  }
  const dated = d.packages.filter((p) => p.where === 0 && p.year > 1900);
  if (dated.length >= ENOUGH) {
    const from = 2000, n = Array<number>(newest - from + 1).fill(0), without = d.packages.filter((p) => p.where === 0).length - dated.length;
    for (const p of dated) n[Math.max(0, Math.min(p.year, newest) - from)]++;
    plots.dated = { t: 'bars', from, n, label: 'packages by the year of their last version', look: 'updated' };
    figs.push(figure('dated', 'Year of the last version', plots.dated, 0, `<span class="tl-key">${num(without)} without a date</span>`).replace(TOOLS, few([...dated].filter((p) => p.year <= newest - 10).sort(byUse).slice(0, 7).map((p) => [p, String(p.year)]), 'Old, still used most') + TOOLS));
  }
  const cards: string[] = [answer('Most used packages', '#sort=-needed', null, used(d.packages))], instead = d.stats.instead ?? [];
  if (instead.length > 2) cards.push(answer('Superseded', '', instead.length, instead.map(([n, by, k]) => ({ label: n, href: link({ p: n }), note: `→ ${by}`, used: k, title: `${d.byName.get(n)?.short ?? n}, used by ${some(k, 'package')}` }))));
  return { plots, html: `${head}<div class="tl-figs tl-large">${wide.join('')}</div><div class="tl-figs tl-lists" data-tile="lists">${[...figs, ...cards].join('')}</div>` };
}

/** How many of `n` cards stand in each row of at most `most`: all rows full, none with one card where that can be. */
function shares(n: number, most: number, even = false): number[] {
  const c = even ? Array.from({ length: most }, (_, i) => most - i).find((k) => n % k === 0)! : most, row = Array<number>(Math.floor(n / c)).fill(c), rest = n % c;
  if (rest === 1 && c > 2 && row.length) row.splice(-1, 1, Math.ceil((c + 1) / 2), Math.floor((c + 1) / 2)); else if (rest) row.push(rest);
  return row;
}

/** Text with `code` in backticks. */
/** `=` around code is a manual's own sign for it: gone from the text where one opens a piece and all pair up. */
const prose = (t: string) => {
  const l = t.split(/`([^`]+)`/), plain = l.filter((_, i) => i % 2 === 0), n = plain.join('').split('=').length - 1, signs = n > 0 && n % 2 === 0 && plain.slice(0, -1).some((x) => /(^|[\s(])=$/.test(x));
  return l.map((x, i) => i % 2 ? `<code>${esc(x)}</code>` : esc(signs ? x.replaceAll('=', '').replace(/ {2,}/g, ' ') : x)).join('');
};
const crumbs = (...l: [string, string?][]) => `<nav class="tl-crumbs" aria-label="breadcrumbs"><a href="#">Database</a>${l.map(([t, h]) => ` <span aria-hidden="true">›</span> ${h ? `<a href="${esc(h)}">${esc(t)}</a>` : `<span aria-current="page">${esc(t)}</span>`}`).join('')}</nav>`;

function release(d: Data, year: number, open: string): View {
  const i = d.years.indexOf(year);
  if (i < 0) return { html: `${crumbs(['No such release'])}<p>No release ${esc(year)}.</p>` };
  const r = d.releases[i], b = d.stats.sat?.broken?.find((x) => x.to === year && x.packages >= ENOUGH);
  const nav = [i > 0 ? `<a href="${link({ y: d.years[i - 1] })}">← ${d.years[i - 1]}</a>` : '', i < d.years.length - 1 ? `<a href="${link({ y: d.years[i + 1] })}">${d.years[i + 1]} →</a>` : ''].join(' ');
  const lists = i ? CHANGES.map((c) => { const l = changed(d, i, c); return `<details class="tl-sec" data-c="${c}"${open === c || (!open && c === 'added') ? ' open' : ''}><summary><h3>${c}</h3> <span class="tl-n">${num(l.length)}</span></summary>${names(l.map((p) => p.name))}</details>`; }).join('') : `<p class="muted">The oldest release here, nothing to compare with.</p>`;
  return { title: `TeX Live ${r.year}`, html: `${crumbs([`TeX Live ${r.year}`])}<div class="tl-head"><h2>TeX Live ${r.year}</h2><span class="tl-step">${nav}</span></div>
<p class="tl-lead"><a href="${esc(search_('', [['in', String(year)]]))}">${num(r.total)} packages</a>${r.size ? `, ${esc(bytes(r.size))} to download` : ''}${r.kernel ? `, LaTeX kernel of ${esc(r.kernel)}${r.patch ? `, patch level ${r.patch}` : ''}` : ''}.${b ? ` <a href="${esc(search_('', [['broken', String(year)]]))}">${some(b.gone, 'command')} gone and ${num(b.sig)} changed</a> since ${b.from}.` : ''}</p>${lists}` };
}

const DOC = (name: string) => `https://texdoc.org/serve/${encodeURIComponent(name)}/0`;
const cmdId = (n: string) => `c-${encodeURIComponent(n)}`;
const KIND: Record<string, string> = { macro: 'command' };

/** A call's arguments as shown. A reading that stopped (`…`) at a token no user types (`\q_nil`) followed the package's own
 * code: nothing of it is a claim about the call. What an argument is used for (`definition body`) is no name for it. */
function arguments_(use: string): string {
  if (/[}\]?*>]\s*\\[^\s{}[\]]*[_@:][^\s{}[\]]*\s*…$/.test(use)) return ' …';
  let n = 0;
  return use.replace(/⟨⟨([^⟨⟩]*)⟩⟩/g, '⟨$1⟩').replace(/⟨([^⟨⟩]*)⟩/g, (all, what: string) => { n++; return what === 'definition body' ? `⟨arg${n}⟩` : all; });
}

function command(c: Cmd, s: Sat, p: Pkg, on: string): string {
  const name = shownName(c.k === 'environment' && !c.n.startsWith('env:') ? `env:${c.n}` : c.n), id = c.k === 'environment' && !c.n.startsWith('env:') ? `env:${c.n}` : c.n;
  const use = arguments_(c.use && c.use.startsWith(name) ? c.use.slice(name.length) : ''), doc = /^[[{<]\S*$/.test(c.doc ?? '') ? '' : c.doc, chips: string[] = [];
  for (const [year, t] of Object.entries(s.tls ?? {}).sort((a, b) => Number(b[0]) - Number(a[0]))) {
    if (t.new?.includes(c.n)) chips.push(tag(`new in ${t.to ?? s.tl ?? ''}`, 'ok', `not in ${year}`));
    const sig = t.sig?.find((x) => x[0] === c.n);
    if (sig) chips.push(tag(`changed in ${t.to ?? s.tl ?? ''}`, 'warn', `${sig[1] || 'no arguments'} before, ${sig[2] || 'no arguments'} now`));
  }
  if (c.k && c.k !== 'macro' && c.k !== 'environment') chips.push(tag(KIND[c.k] ?? c.k, 'fx'));
  if (c.maybe) chips.push(tag('not always defined', 'muted', 'defined on some paths only'));
  for (const f of c.fx ?? []) { const [t, ...more] = Array.isArray(f) ? f : [f]; chips.push(tag(String(t), 'fx', more.join(' '))); }
  if (c.raises) chips.push(tag('raises an error alone', 'warn', c.raises));
  const at = c.f !== undefined && s.files?.[c.f] ? `${s.files[c.f]}${c.l ? `:${c.l}` : ''}` : '';
  return `<li class="tl-cmd${on === id ? ' tl-on' : ''}" id="${esc(cmdId(id))}"><a class="tl-sig" href="${esc(link({ p: p.name, c: id }))}"${at ? ` title="${esc(at)}"` : ''}><b>${esc(name)}</b>${esc(use)}</a>${chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''}${doc ? `<p>${prose(doc)}</p>` : ''}</li>`;
}
const sec = (id: string, title: string, n: number | string | null, body: string, open = true) => `<details class="tl-sec" id="s-${id}"${open ? ' open' : ''}><summary><h3>${esc(title)}</h3>${n === null ? '' : ` <span class="tl-n">${typeof n === 'string' ? n : num(n)}</span>`}</summary>${body}</details>`;
const copy = (text: string) => `<span class="tl-cp">${code(text)}<button type="button" class="tl-copy" data-copy="${esc(text)}" title="Copy" aria-label="copy ${esc(text)}"><svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5"/></svg></button></span>`;

/** Where the package comes from, each distribution in the same form: its years or state, its page, how to install it. */
function dists(d: Data, p: Pkg, x: Detail | null): string {
  const cell = (name: string, url: string, is: string, look: string, more: string, put = '') => `<li class="tl-dist tl-k-${look}"><div><span class="tl-dist-name">${url ? `<a href="${esc(url)}"${url.startsWith('#') ? '' : ' rel="noopener"'}>${esc(name)}</a>` : esc(name)}</span><span class="tl-dist-is">${is}</span>${more}</div>${put ? copy(put) : ''}</li>`;
  const tl = x?.ship?.texlive, last = d.years.length - 1, since = d.years.findIndex((_, i) => has(p, i)), inside = tl?.in ?? (p.where === 1 ? x?.in : undefined), list: string[] = [];
  const within = (n: string) => `in ${d.byName.has(n) && n !== p.name ? to('p', n, esc(n)) : esc(n)}`;
  list.push(cell('TeX Live', p.present || inside ? `https://www.tug.org/texlive/` : '', inside ? within(inside) : has(p, last) ? `${since === last ? '' : `${d.years[since]}–`}${d.years[last]}${tl?.name && tl.name !== p.name ? `, as ${esc(tl.name)}` : ''}` : p.present ? `until ${lastYear(d, p)}` : x || p.where > 2 ? 'not included' : '', p.where < 2 ? 'green' : p.present ? 'amber' : 'grey', '', p.where < 2 ? `tlmgr install ${inside ?? tl?.name ?? p.name}` : ''));
  (d.dists ?? []).slice(1).forEach((t, k) => {
    const s = x?.ship?.[t.key], name = s?.in ?? s?.name ?? p.name, is = shipped(p, k + 1), mik = t.key === 'miktex';
    list.push(cell(t.name, is && mik ? `https://miktex.org/packages/${encodeURIComponent(name)}` : '', !is ? 'not included' : s?.in ? within(s.in) : s?.date ? `of ${esc(s.date)}` : 'included', is ? 'green' : 'grey', '', is && mik ? `miktex packages install ${name}` : ''));
  });
  const key = x?.catalogue ?? x?.key ?? p.name, on = !!x?.ctan || p.where === 1 || p.where === 3;
  if (p.where < 4) list.push(cell('CTAN', on || !x ? `https://ctan.org/pkg/${encodeURIComponent(key)}` : '', on || !x ? 'included' : 'not included', on || !x ? 'green' : 'grey',  x?.ctan ? `</div><div><a class="tl-dist-at" href="${esc(`https://ctan.org/tex-archive${encodeURI(x.ctan)}`)}" rel="noopener">${esc(x.ctan)}</a>` : ''));
  else if (x?.url) list.push(cell('Repository', x.url, esc(x.url.replace(/^https?:\/\/(www\.)?/, '')), 'violet', ''));
  return `<ul class="tl-dists" aria-label="where it comes from">${list.join('')}</ul>`;
}

/** What it installs, a list per folder below the kind of file; the TeX code open, the rest folded. */
function files(p: Pkg, x: Detail): string {
  const tree = x.tree?.length ? x.tree : p.files.length > 1 ? p.files.map((f): [string, number] => [f, 0]) : [];
  if (!tree.length) return '';
  const kinds: Record<string, string> = { tex: 'TeX', doc: 'Documentation', source: 'Source', fonts: 'Fonts', bibtex: 'BibTeX', scripts: 'Scripts' }, sum = (l: [string, number][]) => l.reduce((n, f) => n + f[1], 0);
  const by = [...Map.groupBy(tree, ([f]) => f.includes('/') ? f.slice(0, f.indexOf('/')) : 'tex')].sort(([a], [b]) => Number(b === 'tex') - Number(a === 'tex') || (a < b ? -1 : 1));
  const body = by.map(([kind, all]) => {
    const dirs = [...Map.groupBy(all, ([f]) => f.slice(0, f.lastIndexOf('/') + 1))].sort(([a], [b]) => a < b ? -1 : 1), whole = sum(all);
    const list = dirs.map(([dir, l]) => `${dir ? `<li class="tl-dir">${esc(dir)}</li>` : ''}${l.sort((a, b) => a[0] < b[0] ? -1 : 1).map(([f, n]) => `<li><span>${esc(f.slice(dir.length))}</span>${n ? `<em>${esc(bytes(n))}</em>` : ''}</li>`).join('')}`).join('');
    return `<details class="tl-tree"${kind === 'tex' && all.length <= 60 ? ' open' : ''}><summary>${esc(kinds[kind] ?? kind)} <span class="tl-n">${some(all.length, 'file')}</span>${whole ? `<em>${esc(bytes(whole))}</em>` : ''}</summary><ul${all.length > 12 ? ' class="tl-many"' : ''}>${list}</ul></details>`;
  }).join('');
  return sec('files', 'Files', x.treeAll ?? tree.length, body + ((x.treeAll ?? 0) > tree.length ? `<p class="muted">The first ${num(tree.length)}.</p>` : ''));
}

/** The package a style, class or other file belongs to, with the name asked for. */
function holder(d: Data, name: string): { p: Pkg; file: string } | null {
  const own = d.byName.get(name);
  if (own && own.where !== 1) return { p: own, file: '' };
  // CTAN lists parts of a bundle on their own: the bundle has the facts
  const hits = search(d, name), exact = own ?? hits.find((h) => h.tier === EXACT)?.p, q = name.trim().toLowerCase();
  if (exact && exact.where !== 1) return { p: exact, file: '' };
  for (const { p } of hits.filter((h) => h.tier === OWNER && h.p.where !== 1)) {
    const fits = p.files.filter((f) => f.toLowerCase() === q || stem(f).toLowerCase() === q), file = fits.find((f) => f.endsWith('.sty')) ?? fits[0];
    if (file) return { p, file };
  }
  return exact ? { p: exact, file: '' } : null;
}

/** What comes nearest to a name nothing has: its beginning, as long as something fits. */
function nearest(d: Data, name: string, x: Extra): string {
  let q = name.trim();
  while (q.length > 3 && !search(d, q, [], x).length) q = q.slice(0, -1);
  return q;
}

/** A text that ends in one character, that character made visible. */
const seen_ = (t: string) => t.replace(/ ([\p{C}\p{Z}\p{M}])$/u, (_, c: string) => ` ${{ ' ': 'space', '\t': 'tab' }[c] ?? (/\p{M}/u.test(c) ? `◌${c}` : `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`)}`);

/** A package's page. `x` is null while its facts are on the way, `s` undefined while the analysis is. */
function pkg(d: Data, p: Pkg, x: Detail | null, s: Sat | null | undefined = null, long = '', on = '', all = false, file = ''): View {
  const last = d.years.length - 1, newest = d.years[last], plots: Plots = {}, sections: string[] = [];
  const as = file ? stem(file) : '', main = file ? file : s?.main ?? p.files.find((f) => stem(f).toLowerCase() === p.low) ?? (p.files.length === 1 ? p.files[0] : undefined);
  const load = main?.endsWith('.sty') ? `\\usepackage{${stem(main)}}` : main?.endsWith('.cls') ? `\\documentclass{${stem(main)}}` : '';
  const badge = `${tag(p.where === 1 && x?.in ? `part of ${x.in}` : p.where === 2 && x?.until ? `was in TeX Live until ${x.until}` : stateText(d, p), hue(['state', STATES[p.where]]))}${p.cmds === null && p.where !== 1 && p.files.length ? tag('not analyzed yet', mark('circle', 'grey')) : ''}`;
  const top = `${crumbs(...(on || as ? [[p.name, link({ p: p.name })], [on ? shownName(on) : as]] : [[p.name]]) as [string, string?][])}
<div class="tl-head"><h2 tabindex="-1">${as ? `${esc(as)}<span class="tl-in">, in ${to('p', p.name, esc(p.name))}</span>` : esc(p.name)}</h2>${badge}</div><p class="tl-short">${esc(p.short)}</p>${load ? `<p class="tl-load">${copy(load)}</p>` : ''}`;
  if (!x) return { title: as ? `${as}, in ${p.name}` : p.name, html: `${top}${dists(d, p, null)}` };

  const version = [...x.v ?? []].reverse().find((v) => v) ?? x.at?.version ?? '', goes: [string, string][] = [], at = x.ctan ? `https://ctan.org/tex-archive${encodeURI(x.ctan)}` : '', go = (url: string, label: string) => { if (/^https?:/.test(url)) goes.push([url, label]); };
  const docs = x.docs ?? [], manual = docs.find(([f]) => stem(f).toLowerCase() === p.low && f.endsWith('.pdf')) ?? docs.find(([f]) => f.endsWith('.pdf')), readme = x.readme ?? docs.find(([f]) => /^readme/i.test(f.slice(f.lastIndexOf('/') + 1)))?.[0];
  if (manual) go(DOC(manual[0]), 'Manual');
  if (readme) go(/^https?:/.test(readme) ? readme : at && `${at}/${encodeURI(readme)}`, 'README');
  if (p.where < 4) go(`https://ctan.org/pkg/${encodeURIComponent(x.catalogue ?? x.key ?? p.name)}`, 'CTAN');
  const same = (url: string) => url.replace(/^https?:\/\/(www\.)?/, '').replace(/(\.git)?\/?$/, '').toLowerCase(), seen = new Set<string>(), LABEL: Record<string, string> = { bugs: 'Issues', home: 'Home page', repository: 'Repository', development: 'Development', support: 'Support', announce: 'News' };
  for (const [k, url] of [['repository', x.url ?? ''], ...Object.entries(x.contact ?? {})]) if (url && !seen.has(same(url))) { seen.add(same(url)); go(url, k === 'home' && /git(hub|lab)|codeberg|bitbucket/.test(url) ? 'Repository' : LABEL[k] ?? k); }
  const links = named_(goes).map(([url, label]) => `<a class="tl-go" href="${esc(url)}" rel="noopener">${esc(label)}</a>`);

  const facts: string[] = [], fact = (k: string, v: string, wide = false) => { if (v) facts.push(`<div${wide ? ' class="tl-wide"' : ''}><dt>${esc(k)}</dt><dd>${v}</dd></div>`); }, newestOf = (v?: (number | null)[]) => [...v ?? []].reverse().find((n) => n !== null) ?? null;
  const dated = x.d?.[last] || x.at?.date || '', size = newestOf(x.s);
  fact('Version', version ? `${esc(version)}${dated ? ` <span class="muted">${esc(dated)}</span>` : ''}` : '');
  fact('License', p.licenses.map((l) => `<a href="${esc(search_('', [['license', d.licenses[l]]]))}">${esc(d.licenses[l])}</a>`).join(', '));
  fact('Download', size ? esc(bytes(size)) : '');
  fact('Used by', p.needed ? `<a href="${esc(link({ p: p.name, s: p.needed > 12 ? 'needed' : 'graph' }))}">${some(p.needed, 'package')}</a>` : '');
  fact('See also', (x.also ?? '').split(/[\s,]+/).filter(Boolean).map((n) => d.byName.has(n) ? to('p', n, esc(n)) : esc(n)).join(', '));
  if (s?.needs?.length) fact('Needs', `${s.needs.map((f) => { const name = f.replace(/\.\w+$/, ''); return d.byName.has(name) ? to('p', name, esc(name)) : `<code>${esc(f)}</code>`; }).join(', ')} first`);
  if (s?.shell) fact('Needs', '<code>-shell-escape</code>');
  if (s?.only) fact('Engine', tag(`${s.only} only`, hue(['engine', s.only]), 'does not load in pdfLaTeX')); else if (s?.runsin?.length) fact('Needs', `<span class="tl-badges">${s.runsin.map((e) => tag(e, hue(['engine', e]), 'does not load in pdfLaTeX')).join(' or ')}</span>`, true); else if (s?.engines) fact('Engines', `<span class="tl-badges">${Object.entries(s.engines).map(([e, v]) => tag(v === 'ok' ? e : `${e} fails`, v === 'ok' ? hue(['engine', e]) : mark('triangle', 'red'), v === 'ok' ? 'loads' : v)).join('')}</span>`, true);
  // a list that has not looked at it says less than CTAN's topic
  if (s?.tagging && !(/^un/.test(s.tagging) && p.topics.some((t) => /^tagged-pdf/.test(d.topics[t])))) fact('Tagged PDF', `<a class="tl-tag ${hue(['tagging', s.tagging])}" href="${esc(search_('', [['tagging', s.tagging]]))}">${esc(s.tagging)}</a>`);
  if (s?.run && (s.run.ms !== undefined || s.run.lintMs !== undefined)) { const on = d.stats.sat?.machine; fact('Time to analyze', `<span${on ? ` title="${esc(on)}"` : ''}>${[s.run.ms !== undefined ? secs(s.run.ms) : '', s.run.lintMs !== undefined ? `${secs(s.run.lintMs)} to lint` : ''].filter(Boolean).join(', ')}</span>${s.run.stopped ? ` ${tag('stopped early', 'warn', s.run.stopped)}` : ''}`); }

  const engines = s?.only ? [s.only] : s?.runsin ?? [], topics = p.topics.filter((t) => { const n = d.topics[t]; return !(/^tagged-pdf/.test(n) && s?.tagging && !/^un/.test(s.tagging)) && !(n === 'luatex' && engines.includes('lualatex')) && !(n === 'xetex' && engines.includes('xelatex')); });
  if (topics.length) fact('Topics', `<span class="tl-badges">${topics.map((t) => `<a class="tl-tag ${hue(['topic', d.topics[t]])}" href="${esc(search_('', [['topic', d.topics[t]]]))}" title="${esc(groupOf(d.topics[t])[0])}">${esc(topicName(d, d.topics[t]))}</a>`).join('')}</span>`, true);
  // the releases as one picture
  let story = '';
  if (p.present) {
    const at = d.years.map((_, i) => has(p, i) ? { version: x.v?.[i] ?? '', date: x.d?.[i] ?? '', first: i === 0, changed: !has(p, i - 1) || (x.v?.[i] ? x.v[i] !== x.v[i - 1] : (p.updated >> i & 1) === 1), tip: '' } : null);
    at.forEach((a, i) => { if (a?.changed) { let to = i; while (at[to + 1] && !at[to + 1]!.changed) to++; a.tip = `${d.years[i]}${to > i ? ` to ${d.years[to]}` : ''}: ${a.version ? `version ${a.version}` : 'no version given'}${a.date ? `\ndated ${a.date}` : ''}`; } });
    const between = d.years.map((y) => Object.entries(s?.tls ?? {}).find(([k, t]) => Number(k) && (t.to ?? newest) === y)), n = (l?: unknown[]) => l?.length ?? 0;
    plots.life = { t: 'life', href: p.name, years: d.years, at, came: between.map((b) => b ? n(b[1].new) : null), went: between.map((b) => b ? n(b[1].gone) : null), from: between.map((b, i) => b ? Math.max(0, d.years.indexOf(Number(b[0]))) : i - 1), tips: between.map((b, i) => b ? `${b[0]} to ${d.years[i]}: ${some(n(b[1].new), 'new command')}, ${num(n(b[1].gone))} gone, ${num(n(b[1].sig))} changed` : ''), works: d.years.map((y) => s?.works?.[y] ?? (s?.ran?.some((r) => Number(r) === y) ? '' : null)), says: s?.says ?? undefined };
    story = figure('life', `${p.name} in TeX Live`, plots.life, 0);
  }
  // the newest refusal, once, unless a later release loads
  const says = Object.entries(s?.says ?? {}).sort((a, b) => Number(b[0]) - Number(a[0]))[0];
  if (says && !Object.entries(s?.works ?? {}).some(([y, w]) => Number(y) > Number(says[0]) && w === 'ok')) {
    const [who, what] = spoken(says[1]);
    story += `<p class="tl-open">${esc(who)} ${who.endsWith(':') ? `<q>${esc(what)}</q>` : esc(what)}</p>`;
  }

  // what it loads and who uses it: a graph of the most used, and all of them as lists
  const by = (l: string[]) => [...new Set(l)].filter((n) => n !== p.name).sort((a, b) => (d.byName.get(b)?.needed ?? 0) - (d.byName.get(a)?.needed ?? 0)), kinds = new Map((s?.loads ?? []).map(([kind, n, , date, , found]) => [String(n), { kind: kind && kind !== 'package' ? kind : '', date: date ?? '', missing: found === 'missing' }]));
  const loads = by(kinds.size ? [...kinds.keys(), ...Object.keys(s?.when ?? x.when ?? {})] : x.uses ?? x.deps ?? []), needs = by(x.needed ?? []), many = Math.max(p.needed, needs.length), when = s?.when ?? x.when ?? {}, cond = loads.filter((n) => n in when);
  loads.sort((a, b) => Number(a in when) - Number(b in when));
  const node = (n: string): Node_ => [n, d.byName.get(n)?.short ?? ''], tie = (n: string): Node_ => { const k = kinds.get(n), t = [d.byName.get(n)?.short ?? '', k?.date ? `from ${k.date}` : '', k?.missing ? 'missing' : ''].filter(Boolean).join(', '); return n in when ? [n, t, when[n]] : [n, t]; }, known = (l: string[]) => l.filter((n) => d.byName.has(n)), left = known(loads).slice(0, known(loads).length > 12 ? 11 : 12), right = needs.slice(0, needs.length > 12 ? 11 : 12);
  const full = (id: string, title: string, n: number, body: string) => `<details class="tl-full" id="s-${id}"><summary><h3>${title}</h3> <span class="tl-n">${num(n)}</span></summary>${body}</details>`;
  const lists = [loads.length > left.length ? full('loads', 'Loads', loads.length, `<ul class="tl-names">${loads.map((n) => { const k = kinds.get(n), note = [k?.kind, k?.date && `from ${k.date}`].filter(Boolean).join(', '), cond_ = n in when ? whenOf(when[n], (t) => t.includes('\\') ? code(t) : esc(t)) : ''; return `<li>${d.byName.has(n) ? to('p', n, esc(n)) : code(n)}${note || cond_ ? ` <span class="muted">${[esc(note), cond_].filter(Boolean).join(', ')}</span>` : ''}${k?.missing ? ` ${tag('missing', 'warn')}` : ''}</li>`; }).join('')}</ul>`) : '',
    many > right.length ? full('needed', 'Used by', many, `${names([...needs].sort((a, b) => a.toLowerCase() < b.toLowerCase() ? -1 : 1))}${many > needs.length ? `<p class="muted">The first ${num(needs.length)}.</p>` : ''}`) : ''].join('');
  if (left.length || right.length || lists) { plots.graph = { t: 'graph', name: p.name, loads: left.map(tie), needs: right.map(node), more: [loads.length - left.length, many - right.length], some: cond.length, opts: cond.length > 0 && cond.every((n) => when[n] && !when[n].includes('\\')) }; sections.push(`<section class="tl-graph" id="s-graph" aria-label="what it loads and who uses it">${slot('graph', 0)}${lists}</section>`); }

  let found = '';
  if (s === undefined) sections.push('<p class="muted" role="status">Loading the commands…</p>');
  if (s) {
    // letters first, `\"` and its like last
    const sign = (c: Cmd) => /^\\[^\p{L}@]/u.test(c.n), cmds = [...s.cmds ?? []].sort((a, b) => Number(sign(a)) - Number(sign(b))), idOf = (c: Cmd) => c.k === 'environment' && !c.n.startsWith('env:') ? `env:${c.n}` : c.n;
    const open = cmds.filter((c) => !c.int), inner = cmds.filter((c) => c.int), env = open.filter((c) => c.k === 'environment'), rest = open.filter((c) => c.k !== 'environment'), seen = (c: Cmd) => idOf(c) === on;
    const list = (id: string, title: string, l: Cmd[], show = true) => {
      if (!l.length) return;
      // the asked one is shown even past the limit
      const part = all ? l : [...l.filter(seen).filter((c) => l.indexOf(c) >= CMDS), ...l.slice(0, CMDS)];
      sections.push(sec(id, title, l.length, `${id !== 'changed' && s.unchecked?.includes('signatures') ? '<p class="muted">Arguments not checked yet.</p>' : ''}<ul class="tl-cmds">${part.map((c) => command(c, s, p, on)).join('')}</ul>${l.length > part.length ? `<button type="button" class="button ghost small tl-all">Show all ${num(l.length)}</button>` : ''}`, show || l.some(seen)));
    };
    const fold = open.length > 40;
    if (open.length > 12) sections.push(`<label class="tl-narrow"${fold ? ' data-fold' : ''}><input type="search" id="tl-only" placeholder="Filter ${some(open.length, 'command')} and the options" aria-label="filter commands and options" autocomplete="off" spellcheck="false"></label>`);
    list('commands', 'Commands', rest, !fold);
    list('environments', 'Environments', env, !fold);
    // a text: it seems to change some, no run has confirmed it
    const moved = Array.isArray(s.changed) ? s.changed : [];
    if (typeof s.changed === 'string') sections.push(sec('changed', 'Commands it changes', '?', '<p>Not checked yet.</p>', false));
    list('changed', 'Commands it changes', moved, !fold && moved.length <= 40);
    if (s.yours?.length) sections.push(sec('yours', 'Commands you may define', s.yours.length, `<p>${s.yours.map((n) => code(shownName(n))).join(' ')}</p>`, s.yours.length <= 40));
    // a key is listed once, without its package in front; `@` marks the package's own
    const strip = (n: string) => n.slice(n.indexOf('/', n.startsWith('/') ? 1 : 0) + 1), known = new Map<string, { def: string; tags: string[] }>();
    for (const o of s.options ?? []) if (!o.n.includes('@')) { const n = o.kind ? strip(o.n) : o.n; known.set(n, { def: typeof o.default === 'string' ? o.default : '', tags: o.default === 1 ? ['default'] : [] }); }
    for (const k of s.keys ?? []) if (!k.n.includes('@')) known.set(k.n, { def: k.default ?? known.get(k.n)?.def ?? '', tags: k.choices?.slice(0, 12) ?? [] });
    const opts = [...known].slice(0, all ? undefined : CMDS).map(([n, o]) => `<li class="tl-cmd"><code><b>${n === '*' ? 'any other' : esc(n)}</b>${o.def ? `=${esc(o.def)}` : ''}</code>${o.tags.length ? `<div class="tl-chips">${o.tags.map((c) => tag(c, 'fx')).join('')}</div>` : ''}</li>`);
    if (known.size) sections.push(sec('options', 'Options and keys', known.size, `<ul class="tl-cmds">${opts.join('')}</ul>${known.size > opts.length ? `<button type="button" class="button ghost small tl-all">Show all ${num(known.size)}</button>` : ''}`, !fold && known.size <= 40));
    list('internal', 'Internal commands', inner, false);
    const gone = Object.entries(s.tls ?? {}).flatMap(([y, t]) => (t.gone ?? []).map((n) => ({ n, y })));
    if (gone.length) sections.push(sec('gone', 'Commands that are gone', gone.length, `<ul class="tl-cmds">${gone.map(({ n, y }) => `<li class="tl-cmd" id="${esc(cmdId(n))}"><code><b>${esc(shownName(n))}</b></code> <span class="muted">last in ${esc(y)}</span></li>`).join('')}</ul>`, gone.length <= 60));
    const fx = s.effects ?? [], again = s.changed ? [] : s.redefines ?? [];
    if (fx.length || again.length) sections.push(sec('effects', 'Loading it also changes', fx.length + again.length, `${fx.length ? `<ul class="tl-plain">${fx.map(([t, w, n]) => `<li>${tag(seen_(t), 'fx')} ${esc(w)}${n > 1 ? ` <span class="muted">${num(n)} times</span>` : ''}</li>`).join('')}</ul>` : ''}${again.length ? `<p>Redefines ${again.slice(0, 80).map((n) => code(shownName(n))).join(' ')}${again.length > 80 ? ` and ${num(again.length - 80)} more` : ''}</p>` : ''}`, fx.length + again.length <= 60));
    const issues = [...(s.issues ?? []).map((i) => `<li>${tag({ undefined: 'command missing', clash: 'name clash', version: 'version' }[i.k] ?? i.k, mark('triangle', 'amber'))} ${prose(i.t.replace(/\bsatex\b/g, 'SaTeX'))}</li>`), ...(s.issues?.some((i) => i.k === 'version') ? [] : s.asserts ?? []).filter((a) => !a.ok).map((a) => `<li>${tag('version', mark('triangle', 'amber'))} ${esc(a.what)} asks for ${esc(a.needs)}, TeX Live has ${esc(a.has || 'none')}</li>`)];
    const lint = (s.lint ?? []).map(([sev, rule, file, at, msg]) => `<li>${tag(sev, hue(['severity', sev]))} ${esc(msg)} <span class="muted">${esc(file)}${at ? `:${at}` : ''}, <a href="${esc(search_('', [['rule', rule]]))}">${esc(rule)}</a></span></li>`), n = s.lintAll ?? lint.length;
    const bare = s.unchecked?.includes('lint') || (p.finds === null && !s.lint && s.lintAll === undefined), none = bare ? '<p class="muted">Lint not checked yet.</p>' : '';
    if (issues.length || p.finds !== null || s.run || s.lint || s.lintAll !== undefined || bare) found = sec('findings', 'Findings', bare ? issues.length ? `${num(issues.length)} + ?` : '?' : n + issues.length, n + issues.length ? `${none}<ul class="tl-plain">${issues.join('')}${lint.join('')}</ul>${n > lint.length ? `<p class="muted">The first ${num(lint.length)} of ${num(n)}.</p>` : ''}` : none || '<p class="muted">None.</p>', n + issues.length > 0 && n + issues.length <= 30);
  }
  sections.push(found);

  // history: the timeline, and a plot for each measure that changed
  if (p.present) {
    const events = history_(d, p, x).reverse(), changes = (y: number) => Object.entries(s?.tls ?? {}).filter(([k, t]) => (t.to ?? newest) === y && Number(k)).flatMap(([, t]) => [...(t.new ?? []).map((n) => `+${shownName(n)}`), ...(t.gone ?? []).map((n) => `−${shownName(n)}`), ...(t.sig ?? []).map((n) => `${shownName(n[0])} ${n[1] || 'no arguments'} → ${n[2] || 'no arguments'}`)]);
    const few = (l: string[]) => `<small>${l.slice(0, 8).map(code).join(' ')}${l.length > 8 ? ` and ${num(l.length - 8)} more` : ''}</small>`;
    // the same version again says what else is new; the lists before 2025 name no documentation or sources
    const how = (e: Step, was?: Step) => e.state !== 'updated' || !e.what || was?.version !== e.version ? e.state : e.what.length ? `same version, new ${e.what.join(', ')}` : 'same version, packed anew';
    const line = events.map((e, i) => {
      const came = [...e.came.map((f) => `+${f}`), ...e.went.map((f) => `−${f}`)], cmds = changes(e.year);
      return `<li class="tl-${e.state}"><a href="${link({ y: e.year })}">${e.year}${e.until !== e.year ? `–${e.until}` : ''}</a><div><b>${e.state === 'removed' ? 'gone' : esc(e.version || 'no version given')}</b> <span class="muted">${e.state === 'removed' ? '' : e.state === 'first' ? '' : how(e, events[i + 1])}${e.date ? `, dated ${esc(e.date)}` : ''}</span>${came.length ? few(came) : ''}${cmds.length ? few(cmds) : ''}</div></li>`;
    }).join('');
    sections.push(sec('history', 'History in detail', null, `<ol class="tl-line-up">${line}</ol>`, false));
  }
  if (x.releases?.length) sections.push(sec('history', 'History', x.releases.length, `<ol class="tl-line-up">${[...x.releases].reverse().map((r) => {
    const t = Object.values(s?.tls ?? {}).find((c) => String(c.to) === r.tag);
    return `<li class="tl-updated"><span>${esc(r.date)}</span><div><b>${esc(r.tag)}</b> <span class="muted">${esc(r.commit.slice(0, 9))}</span>${t ? `<small>${[...(t.new ?? []).map((n) => `+${shownName(n)}`), ...(t.gone ?? []).map((n) => `−${shownName(n)}`)].slice(0, 12).map(code).join(' ')}</small>` : ''}</div></li>`;
  }).join('')}</ol>`));
  sections.push(files(p, x));
  if (docs.length > (manual ? 1 : 0) + (readme ? 1 : 0)) sections.push(sec('docs', 'Documentation', docs.length, `<ul class="tl-plain tl-docs">${docs.map(([file, label]) => `<li>${file.endsWith('.pdf') ? out(DOC(file), file) : at ? out(`${at}/${encodeURI(file)}`, file) : esc(file)}${label ? ` <span class="muted">${esc(label)}</span>` : ''}</li>`).join('')}</ul>`, docs.length <= 12));
  const near = p.topics.length ? related(d, p) : [];
  if (near.length) sections.push(sec('related', 'Related by topic', null, names(near.map((r) => r.name))));

  return { plots, title: as ? `${as}, in ${p.name}` : p.name, html: `${top}${x.why ? `<p class="tl-open">${esc(x.why)}</p>` : ''}${p.where === 1 && x.in && !s ? `<p class="tl-open">Its versions, commands and findings are those of ${to('p', x.in, esc(x.in))}.</p>` : ''}${x.same && d.byName.has(x.same) ? `<p class="tl-open">The same package as ${to('p', x.same, esc(x.same))}.</p>` : ''}${x.instead ? `<p class="tl-open">Superseded by ${d.byName.has(x.instead) ? to('p', x.instead, esc(x.instead)) : esc(x.instead)}.</p>` : ''}${dists(d, p, x)}${links.length ? `<p class="tl-gos">${links.join('')}</p>` : ''}${story}${long ? `<p class="tl-long">${esc(long)}</p>` : ''}<dl class="tl-facts">${facts.join('')}</dl>${sections.join('')}` };
}

type Sort = 'name' | 'state' | 'needed' | 'cmds' | 'finds' | 'ms' | 'size';
const COLUMNS: [Sort, string, string][] = [['name', 'Package', ''], ['state', 'State', ''], ['needed', 'Used by', 'packages that load it or whose TeX Live entry lists it'], ['cmds', 'Commands', 'commands it defines for the user'], ['finds', 'Findings', 'lint findings'], ['ms', 'Lint time', ''], ['size', 'Download', '']];
function sorted(hits: Hit[], sort: string): Hit[] {
  const [key, down] = sort.startsWith('-') ? [sort.slice(1) as Sort, true] : [sort as Sort, false], v = (p: Pkg) => key === 'state' ? p.where : p[key as 'needed'] as number | null;
  if (!COLUMNS.some((c) => c[0] === key)) return hits;
  // what is not known goes last either way
  return [...hits].sort((a, b) => key === 'name' ? (down ? -1 : 1) * (a.p.low < b.p.low ? -1 : a.p.low > b.p.low ? 1 : 0) : v(a.p) === null || v(b.p) === null ? Number(v(a.p) === null) - Number(v(b.p) === null) : (down ? -1 : 1) * (v(a.p)! - v(b.p)!));
}

/** A passage and where it stands. */
const quoted = (from: string, at: string, html: string) => `<b>${esc(from === 'readme' ? 'README' : from)}${at && at.toLowerCase() !== from ? ` ${esc(at)}` : ''}</b> ${html}`;

/** What a search found, its rows made when they are asked for. */
interface Found { hits: Hit[]; words: Meant[]; cols: [Sort, string, string][] }
function find(d: Data, q: string, chips: Chip[], x: Extra, sort: string): Found {
  const hits = sorted(search(d, q, chips, x), sort), some_ = (f: (p: Pkg) => number | null) => hits.some((h) => f(h.p) !== null);
  // a column nobody has a value in says nothing
  const cols = COLUMNS.filter(([k]) => (k !== 'cmds' && k !== 'finds' && k !== 'ms') || some_((p) => p[k]));
  return { hits, cols, words: q.trim() && !nameOf(q.trim()) && !x.quick ? meant(d, q, x) : [] };
}
function rows(d: Data, f: Found, x: Extra, from: number, n: number): string {
  const { words, cols } = f, cell = (k: Sort, label: string, n: number | null, show = num) => !cols.some((c) => c[0] === k) ? '' : `<td class="tl-c-${k}${n === null ? ' tl-none' : ''}" data-l="${label}">${n === null ? '<span class="muted" title="not analyzed yet">–</span>' : show(n)}</td>`;
  // a hit from text shows the words: in the short description, else in the passage that has most of them
  const said = (p: Pkg, tier: number) => {
    const short = tier >= TEXT && words.length ? passage(p.short, words, 400) : null, line = `<span class="tl-what">${short?.html ?? esc(p.short)}</span>`;
    if (tier !== TEXT || (short?.words ?? 0) >= words.length) return line;
    const long = passage(x.text?.[p.name] ?? '', words), topics = p.topics.map((t) => passage(topicName(d, d.topics[t]), words)).filter((t) => t !== null).sort((a, b) => b.words - a.words)[0];
    const best = (long?.words ?? 0) >= (topics?.words ?? 0) ? long && { from: 'description', ...long } : { from: 'topic', ...topics! }, n = best?.words ?? 0;
    return `${line}<span class="tl-quote"${n < words.length ? ` data-quote="${esc(p.name)}" data-words="${n}"` : ''}>${best && best.words > (short?.words ?? 0) ? quoted(best.from, '', best.html) : ''}</span>`;
  };
  return f.hits.slice(from, from + n).map(({ p, why, as, tier }) => `<tr><th scope="row"><a href="${esc(link({ p: p.name }))}">${esc(as ?? p.name)}</a>${why ? ` <span class="tl-why">${esc(why)}</span>` : ''}${said(p, tier)}</th><td class="tl-c-state">${tag(stateText(d, p), hue(['state', STATES[p.where]]))}</td><td class="tl-c-needed" data-l="used by">${num(p.needed)}</td>${cell('cmds', 'commands', p.cmds)}${cell('finds', 'findings', p.finds)}${cell('ms', 'lint', p.ms, secs)}<td class="tl-c-size${p.size ? '' : ' tl-none'}" data-l="download">${p.size ? esc(bytes(p.size)) : '<span class="muted">–</span>'}</td></tr>`).join('');
}
/** From the packages a plot compares to all with the same finding. */
function longer(d: Data, chips: Chip[], lists?: Lists | null): string {
  const [, k, y] = /^(bad|changed)-(.+)$/.exec(chips.find((c) => c[0] === 'same')?.[1] ?? '') ?? [], all: Chip = [k === 'bad' ? 'bad' : 'broken', y], n = k && lists?.[all[0] as 'bad']?.[y]?.length;
  return n ? ` · <a href="${esc(search_('', [all], '-needed'))}">${k === 'bad' ? `all ${num(n)} with an error in ${y}` : `${num(n)} with commands gone or arguments changed`}</a>` : '';
}
function results(d: Data, q: string, chips: Chip[], x: Extra, sort: string, shown: number, f = find(d, q, chips, x, sort)): View {
  const missing = chips.filter((c) => keeps(d, c, x.lists) === null), { hits } = f, cmds = x.names ? named(d, q, x.names, filter(d, chips, x.lists)) : [];
  const head = f.cols.map(([k, t, note]) => {
    const now = sort === k ? 'ascending' : sort === `-${k}` ? 'descending' : 'none', next = now === 'none' ? (k === 'name' || k === 'state' ? k : `-${k}`) : now === 'ascending' ? (k === 'name' || k === 'state' ? `-${k}` : '') : (k === 'name' || k === 'state' ? '' : k);
    return `<th scope="col" aria-sort="${now}" class="tl-c-${k}"><button type="button" data-sort="${next}"${note ? ` title="${esc(note)}"` : ''}>${t}</button></th>`;
  }).join('');
  const which = cmds.slice(0, 60).map(({ name, p }) => `<li><a href="${esc(link({ p: p.name, c: name }))}"><code>${esc(shownName(name))}</code></a> <span class="muted">in</span> ${to('p', p.name, esc(p.name))} <span class="muted">${esc(p.short)}</span></li>`).join('');
  const asks = nameOf(q.trim());
  return { title: [q.trim(), ...chips.map((c) => chipText(d, c))].filter(Boolean).join(', '), html: `<h2 class="tl-heard">Results</h2>${missing.length ? `<p class="tl-open">${x.lists === undefined ? 'Loading the lists…' : `No data for: ${esc(missing.map((c) => chipText(d, c)).join(', '))}.`}</p>` : ''}
${which ? `<section class="tl-which"><h3>Commands <span class="tl-n">${num(cmds.length)}</span></h3><ul class="tl-plain">${which}</ul></section>` : ''}
<p class="muted tl-count" role="status">${asks && which ? hits.length ? `${some(hits.length, 'package')} with the name or its mention` : '' : some(hits.length, 'package')}${longer(d, chips, x.lists)}</p>
${hits.length ? `<table class="tl-results"><thead><tr>${head}</tr></thead><tbody>${rows(d, f, x, 0, shown)}</tbody></table>${hits.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` : missing.length || which ? '' : `<p>Nothing found.${chips.length ? ' Remove a filter to see more.' : ''}</p>`}` };
}

function inconsistencies(d: Data, list: [number, string, string][] | null, kind: string, shown: number): View {
  const title = 'Inconsistencies', top = crumbs([title]);
  if (!list) return { title, html: `${top}<h2>${title}</h2><p>Not known yet.</p>` };
  const label: Record<string, string> = { undefined: 'command missing', clash: 'name clash', version: 'version too old', gone: 'command gone', sig: 'signature changed' }, by = Map.groupBy(list, (i) => i[1]), of = kind ? by.get(kind) ?? [] : list;
  return { title, html: `${top}<h2>${title}</h2><div class="tl-badges">${[['', list.length] as const, ...[...by].map(([k, l]) => [k, l.length] as const)].map(([k, n]) => `<a class="tl-tag tl-${k === kind ? 'info' : 'muted'}" href="${esc(link(k ? { v: 'issues', k } : { v: 'issues' }))}"${k === kind ? ' aria-current="true"' : ''}><b>${num(n)}</b> ${esc(k ? label[k] ?? k : 'all')}</a>`).join('')}</div>
<ul class="tl-plain tl-issues">${of.slice(0, shown).map(([at, k, text]) => `<li>${to('p', d.packages[at]?.name ?? '', esc(d.packages[at]?.name))} ${tag(label[k] ?? k, mark('triangle', 'amber'))} ${esc(text)}</li>`).join('')}</ul>${of.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` };
}

// --- the engine: all data and all search, in a worker ---

interface State { q: string; chips: Chip[]; sort: string; p?: string; c?: string; s?: string; y?: string; v?: string; k?: string }
const stateOf = (hash: string): State => {
  const u = new URLSearchParams(hash.replace(/^#/, '')), one = Object.fromEntries(u) as Record<string, string>;
  return { ...one, q: one.q ?? '', chips: [...u].filter(([k]) => (KINDS as readonly string[]).includes(k)) as Chip[], sort: one.sort ?? '' };
};
interface Ask { id: number; hash: string; n: number; all: boolean }
/** What the engine says: a view (the next stage of one replaces it), more rows, or passages for rows shown. */
interface Say { id: number; view?: View; chips?: [string, string][]; offers?: [string, string, string, string][]; rows?: string; end?: boolean; quotes?: [string, string][]; failed?: boolean; done?: boolean }
interface Engine { ask(a: Ask): void; more(id: number, from: number): void; warm(name?: string): void }

function engine(base: string, say: (s: Say) => void): Engine {
  const cache = new Map<string, Promise<unknown>>(), here = new Set<string>(), x: Extra = {}, quotes = new Map<string, [string, string, string][]>();
  const get = <T>(name: string): Promise<T> => {
    let p = cache.get(name);
    if (!p) {
      p = fetch(`${base}${name}`).then((r) => { if (!r.ok) throw new Error(`${name}: ${r.status}`); return r.json(); });
      cache.set(name, p);
      p.then(() => here.add(name), () => cache.delete(name));
    }
    return p as Promise<T>;
  };
  const maybe = <T>(name: string) => get<T>(name).catch(() => null), path = (name: string) => encodeURIComponent(name.replaceAll('/', '~'));
  const ready = Promise.all([get<Index>('index.json'), maybe<[string, string][]>('short.json')]).then(([i, short]) => decode(i, short ?? []));
  const shardOf = (d: Data, p: Pkg) => `d-${shard(p.where === 4 ? p.name.replaceAll('/', '~') : p.name, d.shards)}.json`, facts = (d: Data, p: Pkg) => maybe<Record<string, Detail>>(shardOf(d, p));
  let now: { a: Ask; f?: Found } | null = null, next: Ask | null = null;

  /** What the search needs beyond the rows; true when something came. */
  const fill = async (d: Data, q: string, chips: Chip[]): Promise<boolean> => {
    const jobs: Promise<void>[] = [], ask = q.trim();
    if (ask && !x.text) jobs.push(maybe<Record<string, string>>('text.json').then((t) => { x.text = t ?? {}; }));
    if (ask && !x.names) jobs.push(maybe<Names>('names.json').then((t) => { x.names = t ?? {}; }));
    const text = ask && !nameOf(ask) && !/^\\/.test(ask);
    if (text && x.index === undefined) jobs.push(maybe<string>('words.json').then((t) => { x.index = t ? { vocab: t.split(' '), posts: {} } : null; }));
    if (x.lists === undefined && chips.some((c) => keeps(d, c) === null)) jobs.push(maybe<Lists>('lists.json').then((t) => { x.lists = t; }));
    await Promise.all(jobs);
    const index = x.index, first = x.quick;
    x.quick = false;
    if (!text || !index) return jobs.length > 0 || !!first;
    // the shards of the words meant; a word half typed stands for a few
    const vocab = new Set(index.vocab), want = new Set(meant(d, ask, x).flatMap(({ stems }) => [...stems].filter(([w]) => vocab.has(w) && !index.posts[w]).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([w]) => w)));
    await Promise.all([...new Set([...want].map((w) => shard(w, 64)))].map((n) => maybe<Record<string, number[]>>(`w-${n}.json`).then((t) => { if (t) Object.assign(index.posts, t); })));
    return jobs.length > 0 || want.size > 0 || !!first;
  };
  /** Each hit whose words are in none of the texts at hand shows where its README or manual has them. */
  const quote = async (id: number, f: Found, from: number, n: number) => {
    if (!x.index) return;
    const found = await Promise.all(f.hits.slice(from, from + n).filter((h) => h.tier === TEXT).map(async ({ p }): Promise<[string, string]> => {
      let texts = quotes.get(p.name), most = 0, html = '';
      if (!texts) quotes.set(p.name, texts = await maybe<[string, string, string][]>(`t/${path(p.name)}.json`) ?? []);
      for (const [source, at, text] of texts) { const t = passage(text, f.words); if (t && t.words > most) { most = t.words; html = quoted(source, at, t.html); } }
      return [p.name, html && `${most}\n${html}`];
    }));
    if (now?.a.id === id) say({ id, quotes: found.filter((q) => q[1]) });
  };

  const run = async (a: Ask) => {
    const d = await ready.catch(() => null), s = stateOf(a.hash), id = a.id, mine = () => now?.a.id === id;
    if (!mine()) return;
    if (!d) { say({ id, failed: true, done: true }); return; }
    const box = () => ({ chips: s.chips.map((c): [string, string] => [chipText(d, c), hue(c)]), offers: offers(d, s.q, s.chips, x).map((c): [string, string, string, string] => [...c, chipText(d, c), hue(c)]) }), tell = (view: View, done = true) => { if (mine()) say({ id, view, done, ...box() }); };
    const own = s.p ? holder(d, s.p) : null, lost = s.p && !own ? s.p : '';
    if (lost) s.q = nearest(d, lost, x);
    if (own) {
      const { p, file } = own;
      if (!here.has(shardOf(d, p))) tell(pkg(d, p, null, null, '', '', false, file), false);
      let sat: Sat | null | undefined = p.cmds === null ? null : undefined;
      const later = sat === null ? null : maybe<Sat>(`p/${path(p.name)}.json`).then((t) => { sat = t; }), all = await facts(d, p), f = all?.[p.name] ?? { v: [], r: [] };
      if (!mine()) return;
      if (!all) { tell({ html: `${crumbs([p.name])}<p>The data is not available.</p>` }); return; }
      let long = f.long ?? x.text?.[p.name];
      const text = long === undefined && p.where < 4 ? maybe<Record<string, string>>('text.json').then((t) => { x.text = t ?? {}; long = x.text[p.name]; }) : null, rest = [later, text].filter((j) => j !== null);
      if (rest.length) { await Promise.race([Promise.all(rest), new Promise((r) => setTimeout(r, 60))]); if (!mine()) return; }
      if (sat === undefined || (long === undefined && text)) { tell(pkg(d, p, f, sat, long, s.c, a.all, file), false); await Promise.all(rest); if (!mine()) return; }
      tell(pkg(d, p, f, sat ?? null, long, s.c, a.all, file));
    } else if (s.y) tell(release(d, Number(s.y), s.c ?? ''));
    else if (s.v === 'issues') { const list = await maybe<[number, string, string][]>('issues.json'); tell(inconsistencies(d, list, s.k ?? '', a.n)); }
    else if (s.q.trim() || s.chips.length || s.sort) {
      // the names at once, the words of the manuals as soon as they are here
      if (s.q.trim() && !x.text) x.quick = true;
      const again = (done: boolean) => { const f = find(d, s.q, s.chips, x, s.sort); if (now?.a.id === id) now.f = f; const v = results(d, s.q, s.chips, x, s.sort, a.n, f); tell(lost ? { ...v, title: lost, html: `${crumbs([lost])}<div class="tl-head"><h2 tabindex="-1">No package “${esc(lost)}”</h2></div>${v.html}` } : v, done); return f; };
      const more = fill(d, s.q, s.chips), soon = await Promise.race([more.then(() => true), new Promise<boolean>((r) => setTimeout(() => r(false), 50))]);
      if (!mine()) return;
      // drawn once where all is at hand
      let f = again(soon);
      if (!soon && await more && mine()) f = again(true); else if (!soon && mine()) say({ id, done: true });
      if (f.hits.some((h) => h.tier === TEXT)) { await new Promise((r) => setTimeout(r, 120)); if (mine()) quote(id, f, 0, a.n); }
    } else tell(overview(d));
  };
  return {
    // of the keys typed while one was answered only the last is
    ask(a) { if (!next) setTimeout(() => { const b = next!; next = null; now = { a: b }; run(b); }, 0); next = a; },
    async more(id, from) { const d = await ready; if (now?.a.id !== id || !now.f) return; const f = now.f; say({ id, rows: rows(d, f, x, from, ROWS), end: from + ROWS >= f.hits.length }); quote(id, f, from, ROWS); },
    async warm(name) {
      const d = await ready.catch(() => null);
      if (!d) return;
      if (name !== undefined) { const p = d.byName.get(name); if (p) facts(d, p); return; }
      // fetched and indexed before the first key
      await Promise.all([maybe('text.json'), maybe('names.json'), maybe('words.json')]);
      if (!x.text) await fill(d, 'x', []);
    },
  };
}
type Call = { m: 'start'; base: string; esc: string } | { m: 'ask'; a: Ask } | { m: 'more'; id: number; from: number } | { m: 'warm'; name?: string };
/** The engine in a worker made from this script; in the page where there are none. */
function hire(base: string, src: string, escape: string, say: (s: Say) => void): Engine {
  const here = () => engine(base, say);
  if (!src || !escape || typeof Worker === 'undefined') return here();
  let w: Worker, plain: Engine | null = null, last: Ask | null = null, heard = false;
  try { w = new Worker(src); } catch { return here(); }
  w.onmessage = (e: MessageEvent<Say>) => { heard = true; say(e.data); };
  w.onerror = () => { if (!heard && !plain) { w.terminate(); plain = here(); if (last) plain.ask(last); } };
  const post = (c: Call) => w.postMessage(c);
  post({ m: 'start', base: new URL(base, location.href).href, esc: escape });
  return { ask(a) { last = a; if (plain) plain.ask(a); else post({ m: 'ask', a }); }, more(id, from) { if (plain) plain.more(id, from); else post({ m: 'more', id, from }); }, warm(name) { if (plain) plain.warm(name); else post({ m: 'warm', name }); } };
}

// --- the page ---

const SOURCE = typeof document === 'undefined' ? '' : (document.currentScript as HTMLScriptElement | null)?.src ?? '';

function page(o: PageOptions): void {
  const $ = <T extends HTMLElement>(s: string) => o.root.querySelector(s) as T;
  const view = $('#tl-view'), input = $<HTMLInputElement>('#tl-search'), tip = $('#tl-tip'), box = $('#tl-box'), bar = $('#tl-filters'), clear = $('#tl-clear');
  /** On a phone the filters are one row: an arrow as long as there are more to the right. */
  const arrow = () => bar.classList.toggle('tl-more-right', bar.scrollLeft + bar.clientWidth < bar.scrollWidth - 8);
  bar.addEventListener('scroll', arrow, { passive: true });
  addEventListener('resize', arrow);
  let turn = 0, plots: Plots = {}, html = '', shown = 0, waits = false, chips: [string, string][] = [], offered: [string, string, string, string][] = [];
  // how far each address was scrolled, how many rows it showed and which link was followed, for Back
  const seen = new Map<string, { y: number; n: number; all?: boolean; at?: string }>();
  // a search in the query (`?q=tikz&topic=font`) is the same as one behind the `#`
  const asked = new URLSearchParams(location.search), theme = asked.get('theme');
  asked.delete('theme');
  if (!location.hash && ['q', 'p', 'y', 'v', ...KINDS].some((k) => asked.has(k))) history.replaceState(null, '', `${location.pathname}${theme ? `?theme=${encodeURIComponent(theme)}` : ''}#${asked}`);
  let here = location.hash, way: 'type' | 'step' | 'new' = 'new', from = 0;
  const state = () => stateOf(location.hash);

  /** The cards of a grid over full rows: those of a short row get wider. Plots over releases all stay as wide as each other. */
  const tile = (g: HTMLElement) => {
    const n = g.children.length, even = g.dataset.tile === 'even', most = Math.max(1, Math.min(n, Math.floor((g.clientWidth + 16) / (even ? 416 : 376))));
    const row = shares(n, most, even), all = row.reduce((a, b) => { const gcd = (x: number, y: number): number => y ? gcd(y, x % y) : x; return a / gcd(a, b) * b; }, 1);
    g.style.gridTemplateColumns = `repeat(${all}, minmax(0, 1fr))`;
    let at = 0;
    for (const k of row) for (let i = 0; i < k; i++) (g.children[at++] as HTMLElement).style.gridColumn = `span ${all / k}`;
  };
  const draw = () => {
    const wide: [HTMLElement, number][] = [];
    view.querySelectorAll<HTMLElement>('[data-tile]').forEach(tile);
    for (const e of view.querySelectorAll<HTMLElement>('[data-plot]')) { const w = Math.floor(e.clientWidth); if (w && e.dataset.w !== String(w)) wide.push([e, w]); }
    for (const [e, w] of wide) { e.dataset.w = String(w); const s = plots[e.dataset.plot!]; if (s) e.innerHTML = drawn(s, w); }
  };
  const more = new IntersectionObserver((l) => { if (l.some((e) => e.isIntersecting)) further(); }, { rootMargin: '500px' });
  /** The next rows, once per answer. */
  const further = () => { if (waits || !shown) return; waits = true; hand.more(turn, shown); };
  const put = (v: View) => {
    if (v.html === html) return;
    const had = view.contains(document.activeElement) ? document.activeElement! : null, on = had?.tagName === 'H2' ? 'h2' : had?.hasAttribute('href') ? `a[href="${CSS.escape(had.getAttribute('href')!)}"]` : '';
    tip.hidden = true;
    more.disconnect();
    plots = v.plots ?? {};
    view.innerHTML = html = v.html;
    draw();
    shown = view.querySelectorAll('.tl-results tbody tr').length;
    const next = shown && view.querySelector('.tl-more');
    if (next) more.observe(next);
    if (on) view.querySelector<HTMLElement>(on)?.focus({ preventScroll: true });
    const box_ = view.querySelector<HTMLInputElement>('#tl-only');
    held ||= had?.id === 'tl-only';
    if (box_ && only) { box_.value = only; if (held) box_.focus({ preventScroll: true }); narrow(); }
    if (box_) held = false;
    document.title = `${v.title ? `${v.title} · ` : ''}TeX Live and CTAN · SaTeX`;
  };
  const filters = () => {
    const off = chips.map(([t, look], i) => `<button type="button" class="tl-chip ${look}" data-i="${i}" aria-label="remove ${esc(t)}">${esc(t)}<span aria-hidden="true">×</span></button>`).join(''), on = offered.map(([, , t, look], i) => `<button type="button" class="tl-offer ${look}" data-o="${i}" aria-label="add filter ${esc(t)}">${esc(t)}</button>`).join('');
    if (bar.dataset.now === off + on) return;
    bar.dataset.now = off + on;
    bar.innerHTML = off + on;
    bar.scrollLeft = 0;
    arrow();
  };
  const say = (s: Say) => {
    if (s.id !== turn) return;
    if (s.failed) { view.innerHTML = '<p>The data is not available.</p>'; return; }
    if (s.chips) { chips = s.chips; offered = s.offers ?? []; filters(); }
    if (s.view) {
      const y = scrollY, first = answered !== s.id, kept = seen.get(location.hash);
      answered = s.id;
      put(s.view);
      const on = view.querySelector('.tl-on') as HTMLElement | null, part = state().s ? document.getElementById(`s-${state().s}`) as HTMLDetailsElement | null : null;
      if (way === 'type') scrollTo(0, Math.min(y, scrollY));
      else if (way === 'new' && part) { part.open = true; part.scrollIntoView({ block: 'start' }); }
      else if (way === 'new' && on) on.scrollIntoView({ block: 'center' });
      else if (first || y === from || Math.abs(y - scrollY) > 1) scrollTo(0, first || y === from ? from : y);
      // a page followed to is read from its name on, one come back to from the link that left it
      if (first && way === 'new' && s.id > 1) view.querySelector<HTMLElement>('h2[tabindex]')?.focus({ preventScroll: true });
      else if (way === 'step' && kept?.at && document.activeElement === document.body) view.querySelector<HTMLElement>(`a[href="${CSS.escape(kept.at)}"]`)?.focus({ preventScroll: true });
    }
    if (s.rows !== undefined) {
      waits = false;
      view.querySelector('.tl-results tbody')?.insertAdjacentHTML('beforeend', s.rows);
      html = '';
      shown = view.querySelectorAll('.tl-results tbody tr').length;
      seen.set(here, { ...seen.get(here), y: scrollY, n: shown });
      const next = view.querySelector('.tl-more');
      more.disconnect();
      if (s.end) next?.remove(); else if (next) more.observe(next);
    }
    for (const [name, text] of s.quotes ?? []) {
      const e = view.querySelector<HTMLElement>(`[data-quote="${CSS.escape(name)}"]`), cut = text.indexOf('\n');
      if (e && Number(text.slice(0, cut)) > Number(e.dataset.words)) { e.innerHTML = text.slice(cut + 1); delete e.dataset.quote; }
    }
  };
  let answered = 0;
  const hand = hire(o.base, SOURCE, document.querySelector<HTMLScriptElement>('script[src*="escape"]')?.src ?? '', say);

  const show = () => {
    const hash = location.hash, s = state(), kept = seen.get(hash);
    document.documentElement.classList.toggle('tl-deep', hash.length > 1);
    here = hash;
    from = way === 'step' ? kept?.y ?? 0 : 0;
    waits = false;
    // while a key is typed the box is the person's
    if (way !== 'type' && input.value.trim() !== s.q.trim()) input.value = s.q;
    clear.hidden = !input.value && !s.chips.length;
    hand.ask({ id: ++turn, hash, n: way === 'step' ? kept?.n ?? ROWS : ROWS, all: !!kept?.all });
  };
  /** The address of the words and chips; a change of the words alone replaces the last one, so Back leaves the search. */
  const go = (q: string, list: Chip[], step: boolean, sort = '', typed = false) => {
    const now = state(), url = search_(q, list, sort) || location.pathname + location.search;
    if (!step && (now.q || now.chips.length)) history.replaceState(null, '', url); else { leave(); history.pushState(null, '', url); }
    way = typed ? 'type' : 'new';
    only = '';
    show();
  };
  const leave = (at?: string) => { seen.set(here, { ...seen.get(here), n: Math.max(shown, ROWS), y: scrollY, at }); };

  history.scrollRestoration = 'manual';
  let clicked = false;
  addEventListener('popstate', () => { way = clicked ? 'new' : 'step'; clicked = false; only = ''; show(); });
  const save = (name: string, raw: boolean) => {
    const s = plots[name];
    if (!s) return;
    const url = URL.createObjectURL(new Blob([csv(numbers(s))], { type: `text/${raw ? 'plain' : 'csv'};charset=utf-8` }));
    if (raw) open(url, '_blank', 'noopener'); else Object.assign(document.createElement('a'), { href: url, download: `texlive-${name}.csv` }).click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  };
  o.root.addEventListener('click', (e) => {
    const t = e.target as Element, a = t.closest<HTMLAnchorElement>('a[href^="#"]');
    if (a) {
      const href = a.getAttribute('href')!;
      if ((e as MouseEvent).ctrlKey || (e as MouseEvent).metaKey || (e as MouseEvent).shiftKey) return;
      leave(href);
      if (href === '#') { e.preventDefault(); if (location.hash) go('', [], true); } else if (href !== location.hash) clicked = true; else { e.preventDefault(); way = 'new'; show(); }
      return;
    }
    const sort = t.closest('[data-sort]'), put = t.closest<HTMLElement>('.tl-copy'), chip = t.closest<HTMLElement>('.tl-chip'), offer = t.closest<HTMLElement>('.tl-offer'), tool = t.closest<HTMLElement>('[data-tool]'), s = state();
    // a filter taken stands for the words that found it
    if (offer) { const [k, v] = offered[Number(offer.dataset.o)]; input.value = ''; go('', [...s.chips, [k, v]], true, '', true); input.focus({ preventScroll: true }); }
    else if (chip) { go(s.q, s.chips.filter((_, i) => i !== Number(chip.dataset.i)), true, s.sort, true); input.focus({ preventScroll: true }); }
    else if (t.closest('#tl-clear')) { input.value = ''; go('', [], true); input.focus(); }
    else if (sort) go(s.q, s.chips, false, sort.getAttribute('data-sort')!, true);
    else if (tool) save(tool.closest<HTMLElement>('[data-fig]')!.dataset.fig!, tool.dataset.tool === 'raw');
    else if (put) navigator.clipboard?.writeText(put.dataset.copy!).then(() => { put.classList.add('tl-done'); setTimeout(() => put.classList.remove('tl-done'), 1500); }).catch(() => {});
    else if (t.closest('.tl-more') && shown) further();
    else if (t.closest('.tl-more, .tl-all')) { const k = seen.get(here); seen.set(here, { n: (k?.n ?? ROWS) + 200, y: scrollY, all: true }); way = 'step'; show(); }
    else if (box.contains(t) && !t.closest('button')) input.focus();
  });
  input.addEventListener('input', () => { const s = state(); go(input.value, s.chips, false, s.sort, true); });
  input.addEventListener('focus', () => hand.warm());
  const near = new Set<string>();
  view.addEventListener('pointerover', (e) => { const p = /^#p=([^&]+)/.exec((e.target as Element).closest('a')?.getAttribute('href') ?? '')?.[1]; if (p && !near.has(p)) { near.add(p); hand.warm(decodeURIComponent(p.replaceAll('+', ' '))); } });

  // the address stands already, its list was closed since
  view.addEventListener('click', (e) => { const a = (e.target as Element).closest('a'), id = new URLSearchParams(location.hash.slice(1)).get('s'), l = id && a?.getAttribute('href') === location.hash ? document.getElementById(`s-${id}`) as HTMLDetailsElement | null : null; if (l) { l.open = true; l.scrollIntoView({ block: 'start' }); } });

  /** The commands that hold the words typed above them; folded lists open for it and close again. */
  let only = '', held = false;
  const narrow = () => {
    const box_ = view.querySelector<HTMLInputElement>('#tl-only'), fold = !!view.querySelector('.tl-narrow[data-fold]'), q = only.trim().toLowerCase();
    if (!box_) return;
    for (const s of view.querySelectorAll<HTMLDetailsElement>('.tl-sec')) {
      const list = [...s.querySelectorAll<HTMLElement>('.tl-cmd')];
      if (!list.length) continue;
      let n = 0;
      for (const li of list) { li.hidden = q !== '' && !li.textContent!.toLowerCase().includes(q); if (!li.hidden) n++; }
      s.hidden = n === 0;
      if (q) s.open = n > 0; else if (fold) s.open = false;
    }
  };
  view.addEventListener('input', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.id !== 'tl-only') return;
    only = t.value;
    // the page holds the first commands: the rest comes with the first letter
    if (view.querySelector('.tl-all')) { seen.set(here, { n: ROWS, ...seen.get(here), y: scrollY, all: true }); way = 'type'; show(); } else narrow();
  });
  // the map: what a package touches lights up, the arrows walk through it
  const near_ = (e: Event) => {
    const a = (e.target as Element).closest?.('.tl-spot'), map = a?.closest('svg') ?? view.querySelector('[data-plot=map] svg');
    if (!map) return;
    map.classList.toggle('tl-lit', !!a);
    const k = a?.getAttribute('data-k'), on = new Set([k]);
    map.querySelectorAll('path').forEach((l) => { const hit = !!a && (l.dataset.a === k || l.dataset.b === k); l.classList.toggle('tl-near', hit); if (hit) on.add(l.dataset.a).add(l.dataset.b); });
    map.querySelectorAll('.tl-spot').forEach((n) => n.classList.toggle('tl-near', !!a && on.has(n.getAttribute('data-k'))));
  };
  view.addEventListener('pointerover', near_);
  view.addEventListener('focusin', near_);
  view.addEventListener('focusout', near_);
  // the arrows walk from the box through the hits; Backspace at its start takes the last filter away
  o.root.addEventListener('keydown', (e) => {
    const spot = (e.target as Element).closest?.('.tl-spot');
    if (spot && /^Arrow/.test((e as KeyboardEvent).key)) {
      const all = [...spot.parentElement!.querySelectorAll<SVGAElement>('.tl-spot')], next = all[(all.indexOf(spot as SVGAElement) + (/Right|Down/.test((e as KeyboardEvent).key) ? 1 : all.length - 1)) % all.length];
      spot.setAttribute('tabindex', '-1'); next.setAttribute('tabindex', '0'); next.focus();
      e.preventDefault();
      return;
    }
    const k = e as KeyboardEvent, key = k.key, hits = [...view.querySelectorAll<HTMLAnchorElement>('.tl-which li > a:first-child, .tl-results th > a')], row = hits.indexOf(document.activeElement as HTMLAnchorElement), s = state();
    if (e.target === input) {
      if (key === 'ArrowDown' && hits.length) hits[0].focus();
      else if (key === 'Enter' && !k.isComposing) hits[0]?.click();
      else if (key === 'Escape' && (input.value || s.chips.length)) { input.value = ''; go('', [], true); }
      else if (key === 'Backspace' && s.chips.length && input.selectionStart === 0 && input.selectionEnd === 0) go(input.value, s.chips.slice(0, -1), true, s.sort, true);
      else return;
    } else if (row >= 0 && key === 'ArrowDown') hits[Math.min(row + 1, hits.length - 1)].focus();
    else if (row >= 0 && key === 'ArrowUp') (row ? hits[row - 1] : input).focus();
    else return;
    e.preventDefault();
  });
  addEventListener('keydown', (e) => {
    if (e.key === '/' && !/^(INPUT|SELECT|TEXTAREA)$/.test((e.target as Element).tagName) && !e.ctrlKey && !e.metaKey) { e.preventDefault(); e.stopImmediatePropagation(); input.focus(); input.select(); }
    else if (e.key === 'Escape') tip.hidden = true;
  }, true);
  const point = (e: Event) => {
    const t = (e.target as Element).closest?.('[data-tip]');
    tip.hidden = !t;
    if (!t) return;
    tip.textContent = t.getAttribute('data-tip');
    const r = t.getBoundingClientRect(), w = tip.offsetWidth, above = t.matches('.tl-node, .tl-spot') ? -4 : 12;
    tip.style.left = `${Math.max(4, Math.min(r.left + r.width / 2 - w / 2, document.documentElement.clientWidth - w - 4)) + scrollX}px`;
    tip.style.top = `${Math.max(4, r.top - tip.offsetHeight + above) + scrollY}px`;
  };
  view.addEventListener('pointerover', point);
  view.addEventListener('focusin', point);
  view.addEventListener('pointerleave', () => { tip.hidden = true; });
  view.addEventListener('focusout', () => { tip.hidden = true; });
  let wide = 0;
  new ResizeObserver(() => { const w = view.clientWidth; if (w !== wide) { wide = w; draw(); } }).observe(view);
  if (document.activeElement === input) hand.warm();
  show();
}

self.satexTexlive = { decode, search, named, offers, arguments: arguments_, history: history_, stem: wordStem, passage: (d: Data, q: string, x: Extra, text: string) => passage(text, meant(d, q, x))?.html, hue, group: (topic: string) => groupOf(topic)[0], related, shard, shares, chipText, holder, nearest, drawn, numbers, csv, overview, pkg, page };

if (typeof document === 'undefined' && 'importScripts' in self) {
  let mine: Engine;
  addEventListener('message', (e: MessageEvent<Call>) => {
    const c = e.data;
    if (c.m === 'start') { (self as unknown as { importScripts(url: string): void }).importScripts(c.esc); mine = engine(c.base, (s) => (self as unknown as { postMessage(s: Say): void }).postMessage(s)); }
    else if (c.m === 'ask') mine.ask(c.a); else if (c.m === 'more') mine.more(c.id, c.from); else mine.warm(c.name);
  });
}
