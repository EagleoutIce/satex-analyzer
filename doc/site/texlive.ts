// The Database page (db/index.html): every CTAN and TeX Live package, from the data scripts/tlpdb_site.py writes.
// The address says what is shown: `#p=NAME[&c=\cmd]` a package, `#y=YEAR[&c=added]` a release, `#v=issues` the
// inconsistencies, `#q=…&KIND=VALUE…` a search with its chips, nothing for the overview.
export {};
type Source = string | { git: string };
type Row = [
  string,
  number,
  number,
  number[],
  number[],
  number,
  number?,
  number?,
  number?,
  (0 | [number, number, number, number?, number?])?,
  number?,
  number?,
  number?,
  number?,
  number?,
  number?,
  number?,
];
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
  /** Of each release whether it was run or only its package list is known. */
  years?: Record<string, 'run' | 'list'>;
  used?: [string, number][];
  releases?: (SatRelease | null)[]; note?: string; common?: Common;
  cover?: [number, number]; linted?: number; tl?: number; machine?: string; rules?: [string, number, number][]; severity?: Record<string, number>;
  tagging?: Record<string, number>;
  broken?: Broken[];
  /** the releases in which the options of a package changed */
  options?: string[];
  clash?: [number, number];
}
/** The most used packages laid out by scripts/texmap.py: a place per number of columns, null where one is left out. */
interface Map_ { nodes: string[]; used: number[]; edges: [number, number][]; more: [number, number][]; at: [columns: number, rows: number, at: ([number, number] | null)[]][] }
/** `answered`: the packages SaTeX knows an engine's answer for. `classes`: each class file with how many load it. */
interface Stats {
  answered?: number;
  classes?: [file: string, users: number][];
  topics?: { new: [string, number][]; note?: string };
  needed?: [string, number][];
  largest?: [string, number][];
  folders?: Record<string, number>;
  sat?: SatStats;
  map?: Map_;
  old?: [string, number, number | string][];
  instead?: [old: string, by: string, used: number, since?: string | number][];
  bad?: string[];
}
/** `engines`: the programs of each format and whether SaTeX reads it. `loads` of a row: a bit for each of those formats
    that has a file to load. `day` counts from 1970. */
interface Index {
  kinds?: string[];
  formats?: string[];
  engines?: [format: string, programs: string[], analyzed: number, loads?: (number | null)[]][];
  years: number[];
  releases: Release[];
  topics: string[];
  licenses: string[];
  topicNames?: string[];
  shards: number;
  packages: Row[];
  sources?: Source[];
  dists?: Dist[];
  ctan?: { date: string; total: number; tl: number; part: number; was: number; only: number };
  stats?: Stats;
}
interface Pkg {
  /** the address of the page where that is one file's, not the package's */
  page?: string;
  at: number;
  name: string;
  low: string;
  key: string;
  short: string;
  present: number;
  updated: number;
  topics: number[];
  licenses: number[];
  files: string[];
  size: number;
  kind: number;
  where: number;
  needed: number;
  cmds: number | null;
  finds: number | null;
  broken: number | null;
  ms: number | null;
  source: Source;
  ships: number;
  year: number;
  what: string;
  formats: number;
  loads: number;
  day: number | null;
}
/** A file and the package it is part of. */
interface Part { p: Pkg; file: string }
/** `byFile`: each file by its name, and classes and styles by the name documents load, the first one meant. */
interface Data extends Omit<Index, 'packages'> {
  packages: Pkg[];
  byName: Map<string, Pkg>;
  byFile: Map<string, Part[]>;
  stats: Stats;
}
type Rows = Record<string, number[]>;
interface Lists {
  common?: { loads?: number[]; changes?: number[]; bad?: Rows; open?: Rows; changed?: Rows };
  bad?: Rows;
  rules?: Rows;
  broken?: Rows;
  engines?: Record<string, Partial<Record<Answer, number[]>>>;
  loads?: Rows;
  options?: Rows;
  /** the packages whose description on CTAN names a command */
  mentions?: Rows;
  usedby?: Rows;
  people?: Rows;
  tagging?: Rows;
  folders?: Rows;
  severity?: Rows;
  clash?: number[];
}
type Names = Record<string, number[]>;
/** `sigs`: the commands of the packages read so far, by their names in names.json. */
/** Commands that differ between the releases run: row, first release, last one or 0, those that changed the arguments. */
type Past = Record<string, [row: number, came: Span, went: Span | 0, changed: Span[]][]>;
/** The release run before a change and the one that shows it: it came with one of those after the first. */
type Span = [before: number, after: number];
interface Extra { past?: Past | null; ever?: Names; year?: number; sigs?: Map<string, Map<string, Cmd>>; text?: Record<string, string>; index?: Index_ | null; quotes?: Map<string, [string, string, string][]>; names?: Names; cut?: boolean; lists?: Lists | null; quick?: boolean }
type Chip = [string, string];
/** `as`: the name asked for, which `p` ships and no package has. */
interface Hit { p: Pkg; tier: number; why: string; as?: string; score?: number }
/** `near`: the name has what was asked for inside, or nearly so. */
interface NameHit { name: string; p: Pkg; note?: string; near?: boolean }
/** A command and every package that has it, the most used first. */
interface Group { name: string; by: Pkg[]; notes?: Map<Pkg, string>; near?: boolean }
/** How much a package's documentation says of each command, more for the first of `told`. */
const byTold = ({ told = [] }: { told?: string[] }) => new Map(told.map((name, i) => [name, told.length - i]));
interface Detail {
 /** its commands, those the README and the manual name most first */
 told?: string[];  v: (string | null)[]; r: (number | null)[]; s?: (number | null)[]; d?: string[]; n?: (number | null)[]; c?: (number | null)[]; files?: string[]; run?: number; docs?: [string, string][];
  ch?: Record<string, string[]>;
  ctan?: string;
  catalogue?: string;
  also?: string;
  contact?: Record<string, string>;
  fc?: Record<string, [string[], string[]]>;
  deps?: string[];
  needed?: string[];
  in?: string;
  until?: number;
  key?: string;
  /** Why satex has no result, where it tried. */
  open?: string;
  why?: string;
  title?: string;
  url?: string;
  ship?: Record<string, Ship>;
  authors?: [name: string, active: number][];
  since?: string;
  long?: string;
  /** the PDF that says most of its commands */
  manual?: string;
  short?: string;
  uses?: string[];
  when?: Record<string, string>;
  readme?: string;
  tree?: [string, number][];
  treeAll?: number;
  instead?: string;
  same?: string;
  engines?: Record<string, string>;
  at?: { version?: string; date?: string };
  releases?: { tag: string; commit: string; date: string }[];
}
interface Cmd {
  n: string;
  k?: string;
  sig?: string;
  use?: string;
  f?: number;
  l?: number;
  doc?: string;
  int?: 1;
  maybe?: 1;
  fx?: (string | string[])[];
  man?: 1;
  u?: number;
  gives?: string;
  was?: [until: number, use: string][];
  /** the files of `own` that define it by themselves */
  o?: number[];
}
/** `how`: the other package's definition beside this one's: the `same`, it `differs`, or not compared because one of the two loads the other (`wraps`). */
interface Issue { k: string; t?: string; n?: string; other?: string; file?: string; how?: string; after?: string; before?: string }
interface Key { n: string; kind?: string; type?: string; default?: string | 1; initial?: string; choices?: string[]; doc?: string; needs?: string[]; not?: string[]; loads?: string | string[] }
/** What was analyzed, when and with which SaTeX. `of`: the release, CTAN's date or the tag, `now`: the newer revision
    shipped, `why`: a run is missing. */
interface Analyzed {
  by?: string;
  version?: string;
  rev?: number;
  day?: number;
  took?: number;
  of?: number | string;
  now?: number;
  why?: string;
}
interface Change { gone?: string[]; sig?: [string, string, string][]; new?: string[]; to?: number | string }
/** What the page of one file shows. `users`: the other packages with a file that loads it. */
interface Own extends Pick<Sat, 'ident' | 'loads' | 'works' | 'ran' | 'tls'> {
  engines?: Record<string, string>;
  versions?: Record<string, string>;
  users: string[];
}
interface Sat {
  tl?: number; main?: string; ident?: string; run?: { steps?: number; ms?: number; rel?: number; complete?: boolean; stopped?: string; lintMs?: number }; files?: string[]; cmds?: Cmd[]; changed?: Cmd[] | 'unchecked'; only?: string; runsin?: string[] | null; shell?: boolean | null; works?: Record<string, string>; ran?: (number | string)[];
  /** its files with a feature model in `m/NAME.json` */
  modeled?: string[];
  /** what documents load by name; a command's `o` are places in it */
  own?: Record<string, Own>;
  keys?: Key[];
  loads?: (string | null)[][];
  machine?: string;
  effects?: [string, string, number][];
  redefines?: string[];
  unchecked?: ('signatures' | 'lint')[] | null;
  when?: Record<string, string>;
  analyzed?: Analyzed;
  tagging?: string;
  lint?: [string, string, string, number, string][];
  lintAll?: number;
  issues?: Issue[];
  tls?: Record<string, Change>;
}
interface Step { year: number; until: number; version: string; date: string; state: '' | 'first' | 'added' | 'updated' | 'same' | 'removed'; came: string[]; went: string[]; what: string[] | null }
type ChangeKind = 'added' | 'updated' | 'removed';
interface PageOptions { root: HTMLElement; base: string }
interface Api {
  decode(i: Index, files?: string[], short?: string[]): Data; search(d: Data, q: string, chips?: Chip[], x?: Extra): Hit[]; named(d: Data, q: string, names: Names): NameHit[]; offers(d: Data, q: string, chips: Chip[], x?: Extra): Chip[]; arguments(use: string): string; mirrors(text: string): string; differing(text: string, at: string, date: string): string; groups(l: NameHit[]): Group[]; find(d: Data, q: string, c: Chip[], x: Extra, sort: string): Found; read(d: Data, q: string, l?: Lists | null): Query; pieces(q: string): Bit[]; marked(t: string, q: string): string; written(c: Chip): string; line(g: Group, x: Extra, all?: boolean): string;
  history(d: Data, p: Pkg, x: Detail): Step[];
  stem(word: string): string;
  passage(d: Data, q: string, x: Extra, text: string): string | undefined;
  hue(c: Chip): string;
  group(topic: string): string;
  related(d: Data, p: Pkg, n?: number): Pkg[];
  addressOf(d: Data, part: Part): string;
  shard(name: string, n: number): number;
  shares(n: number, most: number, even?: boolean): number[];
  chipText(d: Data, c: Chip): string;
  size(d: Data, c: Chip, l?: Lists | null): number | null;
  filterGroups(d: Data, chips: Chip[], lists?: Lists | null): Shown[];
  filterRows(groups: Shown[], folded: (group: Shown) => boolean): string;
  holder: typeof holder;
  nearest: typeof nearest;
  store(url: string, gone: () => void): Store;
  Letters: typeof Letters;
  groupsOf: typeof groupsOf;
  sound(t?: string): string; drawn(s: Spec, w: number): string; numbers(s: Spec): (string | number)[][]; csv(rows: (string | number)[][]): string; overview(d: Data): View; release(d: Data, year: number, open: string): View; pkg(d: Data, p: Pkg, x: Detail | null, s?: Sat | null): View; page(o: PageOptions): void;
}
declare global { interface Window { satexTexlive: Api } }

const CHANGES: ChangeKind[] = ['added', 'updated', 'removed'], ROWS = 24, CMDS = 200, GROUPS_ = 40, FEW = 6;
/** The chips' kinds, as the address names them. */
const KINDS = [
  'kind',
  'state',
  'ships',
  'lacks',
  'topic',
  'license',
  'in',
  'new',
  'since',
  'gone',
  'format',
  'engine',
  'sole',
  'fails',
  'unrun',
  'day',
  'pkg',
  'loads',
  'usedby',
  'by',
  'bad',
  'tagging',
  'has',
  'rule',
  'severity',
  'broken',
  'options',
  'dated',
  'same',
] as const;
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
const family = (n: string) =>
  /lua/.test(n)
    ? 'magenta'
    : /xe/.test(n)
    ? 'violet'
    : /^e?u?p(?:la)?tex|^platex/.test(n)
    ? 'orange'
    : /context/.test(n)
    ? 'brown'
    : /^latex|pdf/.test(n)
    ? 'blue'
    : /plain|generic|^(?:op|ams)?tex$/.test(n)
    ? 'teal'
    : 'grey';
const severe = (s: string) => /^error/.test(s) ? 'red' : /^warn/.test(s) ? 'amber' : 'blue';
const tagged = (s: string) => /^compatible/.test(s) ? 'green' : /^part/.test(s) ? 'amber' : /incompatible|unsupported/.test(s) ? 'red' : 'grey';
/** The shape and colour of a filter, and of all that it finds. */
function hue([k, v]: Chip): string {
  if (v[0] === '!') return mark('circle', 'grey');
  switch (k) {
    case 'state': return mark('circle', LOOK[STATES.indexOf(v)] ?? 'grey');
    case 'kind': return mark('square', WHATS[v]?.[1] ?? 'grey');
    case 'ships': return mark('circle', 'green'); case 'lacks': return mark('circle', 'grey');
    case 'topic': return mark('square', groupOf(v)[1]);
    case 'tagging': return mark('square', tagged(v));
    case 'format': case 'engine': case 'sole': return mark('diamond', family(v));
    case 'severity': return mark('triangle', severe(v));
    case 'fails': case 'bad': return mark('triangle', 'red');
    case 'has':
      return v === 'clean'
        ? mark('circle', 'green')
        : v === 'open' || v === 'foreign' || v === 'unloadable'
        ? mark('circle', 'grey')
        : v === 'analyzed' || v === 'unlinted'
        ? mark('circle', 'blue')
        : mark('triangle', 'amber');
    case 'rule': case 'broken': case 'options': return mark('triangle', 'amber');
    case 'same': return v.startsWith('bad') ? mark('triangle', 'red') : v.startsWith('changed') ? mark('triangle', 'amber') : mark('circle', 'grey');
    case 'new': case 'since': return mark('circle', 'green'); case 'gone': case 'dated': return mark('circle', 'amber');
    case 'day': return mark('circle', 'blue');
    case 'license': return mark('square', 'grey'); case 'pkg': case 'loads': case 'usedby': return mark('square', 'blue');
  }
  return mark('circle', 'grey');
}
const HAS: Record<string, string> = {
  findings: 'has findings',
  clean: 'no findings',
  analyzed: 'analyzed',
  unlinted: 'not linted yet',
  open: 'not analyzed yet',
  foreign: 'for a format SaTeX does not read',
  unloadable: 'no file for any engine',
  untagged: 'tagged PDF not checked',
  undated: 'last version without a date',
  clash: 'name clash',
};
const NEEDS_LISTS = new Set(['by', 'format', 'engine', 'sole', 'fails', 'unrun', 'bad', 'tagging', 'rule', 'severity', 'broken', 'options']);

/** A statistic over the packages analyzed is shown from this many on. */
const ENOUGH = 200, SOME = 50;
const squeeze = (s: string) => s.replace(/[-_\s.]/g, '');

/** What a package is, by the files it has and CTAN's topics, where the data does not say. */
function kindOf(name: string, files: string[], topics: string[]): string {
  const cls = files.filter((f) => f.endsWith('.cls')), sty = files.length - cls.length, on = (re: RegExp) => topics.some((t) => re.test(t));
  if (cls.some((f) => f.toLowerCase() === `${name}.cls`)) return 'class';
  if (files.length && files.filter((f) => /^beamer.*theme/.test(f)).length * 2 > files.length) return 'theme';
  if (cls.length && (!sty || on(/^class$/))) return 'class';
  if (on(/^font(?!enc|-use|-sel|-supp)/)) return 'font';
  if (on(/^bi(?:btex|blatex|blio)/) && !cls.length) return 'bib';
  return sty ? 'package' : 'other';
}
/** The kinds, as they stand on the page. */
const WHATS: Record<string, [string, string]> = {
  package: ['Packages', 'blue'],
  class: ['Classes', 'teal'],
  theme: ['Themes', 'magenta'],
  font: ['Fonts', 'violet'],
  bib: ['Bibliography', 'brown'],
  lang: ['Languages', 'green'],
  tool: ['Tools', 'orange'],
  doc: ['Manuals', 'amber'],
  other: ['Others', 'grey'],
};
/** The formats' own names. */
const FORMATS: Record<string, string> = {
  latex: 'LaTeX',
  context: 'ConTeXt',
  plain: 'plain TeX',
  generic: 'several formats',
  lualatex: 'LuaLaTeX',
  xelatex: 'XeLaTeX',
  platex: 'pLaTeX',
  uplatex: 'upLaTeX',
  luatex: 'LuaTeX',
  xetex: 'XeTeX',
  optex: 'OpTeX',
  amstex: 'AmSTeX',
  latex209: 'LaTeX 2.09',
  texinfo: 'Texinfo',
  lambda: 'Lambda',
  'latex-dev': 'LaTeX-dev',
};

/** The rows of the index, `files` the names of the files of each and `short` its description once it is read. */
function decode(i: Index, files_: string[] = [], short: string[] = []): Data {
  const packages = i.packages.map(
    (
      [
        name,
        present,
        updated,
        topics,
        licenses,
        size,
        kind = 0,
        where = 0,
        needed = 0,
        sat = 0,
        source = 0,
        ships = 0,
        year = 0,
        what = -1,
        formats = 0,
        loads,
        day = 0,
      ],
      at,
    ): Pkg => {
      const low = name.toLowerCase();
      const files = files_[at] ? files_[at].split(' ') : [];
      return {
        at,
        name,
        low,
        key: squeeze(low),
        short: short[at] ?? '',
        files,
        what: i.kinds?.[what] ?? kindOf(low, files, topics.map((t) => i.topics[t])),
        formats,
        present,
        updated,
        topics,
        licenses,
        size,
        kind,
        where,
        needed,
        loads: loads ?? Number(files.length > 0),
        day: day || null,
        cmds: sat ? sat[0] : null,
        finds: sat ? sat[1] ?? null : null,
        broken: sat ? sat[2] : null,
        ms: sat ? sat[4] || null : null,
        source: i.sources?.[source] ?? (where === 3 ? 'ctan' : 'texlive'),
        ships,
        year,
      };
    },
  );
  const byName = new Map(packages.map((p) => [p.name, p]));
  return { ...i, stats: i.stats ?? {}, packages, byName, byFile: partsOf(packages) };
}

function partsOf(packages: Pkg[]): Data['byFile'] {
  // CTAN lists parts of a bundle on their own: the bundle has the facts
  const parts = packages.filter((p) => p.where !== 1).flatMap((p) => p.files.map((file): Part => ({ p, file })));
  const classFirst = ({ file }: Part) => file.endsWith('.cls') ? 0 : file.endsWith('.sty') ? 1 : 2;
  parts.sort((a, b) => classFirst(a) - classFirst(b) || b.p.needed - a.p.needed);
  const byFile: Data['byFile'] = new Map();
  for (const part of parts) {
    for (const name of new Set([part.file, stem(part.file)].map((n) => n.toLowerCase()))) {
      byFile.set(name, [...byFile.get(name) ?? [], part]);
    }
  }
  return byFile;
}

/** The address of a file's page: what documents load where that means this file, else with its package. */
function addressOf(d: Data, { p, file }: Part): string {
  const short = [stem(file), file].find((name) => {
    const found = holder(d, name);
    return found?.p === p && (found.file || mainFile(p)) === file;
  });
  return short ?? `${p.name}/${file}`;
}

/** The file a package is named after, or its only one. */
const mainFile = (p: Pkg) => p.files.find((f) => stem(f).toLowerCase() === p.low) ?? (p.files.length === 1 ? p.files[0] : undefined);

/** The place of the engine's format in the index, and the engines of that format. */
function formatOf(d: Data, engine: string): [at: number, programs: string[]] {
  const all = d.engines ?? [], at = Math.max(0, all.findIndex(([, l]) => l.includes(engine)));
  return [at, all[at]?.[1] ?? []];
}
/** The packages an engine loads, alone or after something else. */
function loading(lists: Lists | null | undefined, engine: string): number[] | undefined {
  const of = lists?.engines?.[engine];
  return of?.ok;
}
/** Whether SaTeX can analyze the package and has not. */
const waits = (d: Data, p: Pkg) =>
  p.cmds === null && (d.engines ? d.engines.some((e, i) => e[2] && p.loads >> i & 1) : p.loads > 0);
const iso = (day: number) => new Date(day * 864e5).toISOString().slice(0, 10);
/** A day, month or year as `2026-12-27` says it, in words. */
function dateText(when: string): string {
  const [year, month, day] = when.split('-').map(Number);
  return new Date(Date.UTC(year, (month || 1) - 1, day || 1)).toLocaleDateString('en-GB', {
    year: 'numeric',
    month: month ? 'short' : undefined,
    day: day ? 'numeric' : undefined,
    timeZone: 'UTC',
  });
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
    case 'gone':
      return (p) => at > 0 && (p.present ? p.present >> at === 0 : p.where === 2 && at === d.years.length - 1);
    case 'dated': { const [a, b = a] = v.split('-').map(Number); return (p) => p.year >= a && p.year <= b && p.where === 0; }
    case 'has':
      if (v === 'findings') return (p) => (p.finds ?? 0) > 0;
      if (v === 'clean') return (p) => p.finds === 0;
      if (v === 'unlinted') return (p) => p.cmds !== null && p.finds === null;
      if (v === 'analyzed') return (p) => p.cmds !== null;
      if (v === 'open') return (p) => p.where === 0 && waits(d, p);
      if (v === 'foreign') return (p) => p.where === 0 && p.cmds === null && p.loads > 0 && !waits(d, p);
      if (v === 'unloadable') return (p) => p.cmds === null && p.where === 0 && !p.loads;
      if (v === 'undated') return (p) => p.where === 0 && !(p.year > 1900);
      if (v === 'untagged') return (p) => p.where === 0 && p.files.length > 0 && !p.topics.some((t) => /^tagged-pdf/.test(d.topics[t]));
      return rows(lists?.[v as 'clash']);
    // a bundle has both: a package with a class counts as either
    case 'kind': return v === 'class' ? (p) => p.what === v || p.files.some((f) => f.endsWith('.cls')) : v === 'package' ? (p) => p.what === v || (p.what === 'class' && p.files.some((f) => f.endsWith('.sty'))) : (p) => p.what === v;
    case 'format': {
      // what lies in `tex/generic` is for LaTeX and plain TeX alike
      const l = [v, ...v === 'latex' || v === 'plain' ? ['generic'] : []], on = d.formats?.reduce((s, f, k) => l.includes(f) ? s | 1 << k : s, 0);
      return d.formats?.includes(v) ? (p) => (p.formats & on!) !== 0 : rows(lists?.folders?.[v] && l.flatMap((f) => lists.folders![f] ?? []));
    }
    case 'engine': return rows(loading(lists, v));
    // loads with it, and every other engine tried of its format has an error
    case 'sole': {
      const e = lists?.engines,
        ok = rows(loading(lists, v)),
        others = formatOf(d, v)[1].filter((k) => k !== v && e?.[k]).map((k) =>
          new Set([...e![k].fails ?? [], ...e![k].error ?? []])
        );
      return ok && others.length ? (p) => ok(p) && others.every((o) => o.has(p.at)) : null;
    }
    case 'unrun': {
      const e = lists?.engines?.[v], bit = 1 << formatOf(d, v)[0];
      const run = new Set((['ok', 'fails', 'error'] as Answer[]).flatMap((k) => e?.[k] ?? []));
      return e ? (p) => p.where < 2 && (p.loads & bit) > 0 && !run.has(p.at) : null;
    }
    case 'day': return (p) => p.day !== null && iso(p.day).startsWith(v);
    case 'pkg': return (p) => p.name === v;
    case 'loads': return rows(lists?.loads?.[v]);
    case 'usedby': return rows(lists?.usedby?.[v]);
    case 'by': return rows(lists?.people?.[v]);
    case 'fails': return rows(lists?.engines?.[v]?.fails);
    case 'bad': return rows(lists?.bad?.[v]);
    case 'tagging': return rows(lists?.tagging?.[v]);
    case 'rule': return rows(lists?.rules?.[v]);
    case 'severity': return rows(lists?.severity?.[v]);
    case 'broken': return rows(lists?.broken?.[v]);
    case 'options': return rows(lists?.options?.[v]);
    // one part of a column of a plot over releases, or all the packages it stands on
    case 'same': { const [k, y] = v.split('-'), l = lists?.common; return rows(y ? l?.[k as 'bad']?.[y] : l?.[k as 'loads']); }
  }
  return null;
}

type Group_ = { name: string; look: string; kinds: string[]; at(d: Data): Chip[] };
const chipsOf = (k: string, values: (string | number)[]) => values.map((v): Chip => [k, String(v)]);
/** The filters always at hand, in groups with one colour each. Those of a group widen each other. */
const LEGEND: Group_[] = [
  {
    name: 'Kind',
    look: 'blue',
    kinds: ['kind'],
    at: () => chipsOf('kind', ['package', 'class', 'theme', 'font', 'bib']),
  },
  { name: 'Format', look: 'teal', kinds: ['format'], at: (d) => chipsOf('format', (d.engines ?? []).map((e) => e[0])) },
  {
    name: 'Engine',
    look: 'violet',
    kinds: ['engine'],
    at: (d) => chipsOf('engine', (d.engines ?? []).flatMap((e) => e[1].length > 1 ? e[1] : [])),
  },
  { name: 'Place', look: 'green', kinds: ['state'], at: () => chipsOf('state', ['tl', 'was', 'ctan', 'git']) },
  { name: 'Distribution', look: 'amber', kinds: ['ships'], at: (d) => d.dists?.[1] ? chipsOf('ships', d.dists.map((x) => x.key)) : [] },
  {
    name: 'Changes',
    look: 'orange',
    kinds: ['new', 'gone', 'broken', 'options'],
    at: (d) => ['new', 'gone', 'broken', 'options'].flatMap((k) => chipsOf(k, d.years.slice(-1))),
  },
  { name: 'Findings', look: 'red', kinds: ['has'], at: () => chipsOf('has', ['findings', 'clean']) },
  { name: 'Topic', look: 'brown', kinds: ['topic'], at: () => chipsOf('topic', ['graphics', 'maths', 'table']) },
];
/** The group of a kind of filter: a kind that is in none is a group of its own. */
const groupOfKind = (kind: string): Group_ =>
  LEGEND.find((g) => g.kinds.includes(kind)) ??
    { name: (LABEL[kind] ?? kind).replace(/^./, (c) => c.toUpperCase()), look: 'grey', kinds: [kind], at: () => [] };

/** Chips of one group: any of them; of several groups: all; those with `!` before the value: none. */
function filter(d: Data, chips: Chip[], lists?: Lists | null): (p: Pkg) => boolean {
  const of = (c: Chip) => keeps(d, c, lists) ?? (() => false), not = chips.filter((c) => c[1][0] === '!').map((c) => of([c[0], c[1].slice(1)]));
  const by = [...Map.groupBy(chips.filter((c) => c[1][0] !== '!'), (c) => groupOfKind(c[0]).name).values()].map((l) =>
    l.map(of)
  );
  return (p) => by.every((l) => l.some((f) => f(p))) && !not.some((f) => f(p));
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
  return env ? `env:${env[1]}` : /^(?:fn|key):/.test(q) ? q : /^\\./.test(q) ? q : /^\/\w/.test(q) ? `key:${q}` : null;
};
/** The letters by which a command is found, as letters.py has them. */
const plainName = (name: string) => name.replace(/^(?:\\|env:|fn:|key:\/?)/, '') || name;
/** The letters every command begins with that a query asks for. */
function startOf(q: string): string {
  const asks = nameOf(q.trim()) ?? pieces(q).find((bit) => bit.k === 'command' || bit.k === 'word')?.v ?? '';
  return /^\\?\*/.test(asks) ? '' : plainName(asks).replace(/\*.*/, '');
}
const shownName = (n: string) => n.startsWith('env:') ? `\\begin{${n.slice(4)}}` : n.replace(/^(?:fn|key):/, '');
/** A command's name as names.json has it. */
const idOf = (c: Cmd) => c.k === 'environment' && !c.n.startsWith('env:') ? `env:${c.n}` : c.n;

// the tiers of a hit, best first
const EXACT = 0, LOOSE = 0.5, OWNER = 1, KERNEL = 1.5, DEFINES = 2, PREFIX = 3, OWNS_PREFIX = 4, WORD = 5, INSIDE = 6, TYPO = 7, TEXT = 8, MENTIONS = 9;

/** The packages the chips keep and the words find, best first, each with why. */
function search(d: Data, asks: string, chips: Chip[] = [], x: Extra = {}): Hit[] {
  const r = read(d, asks, x.lists), query = r.words, q = query.trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean), key = squeeze(q), last = d.years.length - 1;
  const fits = filter(d, [...chips, ...r.chips], x.lists), all = (p: Pkg) => `${p.low} ${p.short} ${x.text?.[p.name] ?? ''}`.toLowerCase();
  const keep = r.phrases.length || r.not.length ? (p: Pkg) => { if (!fits(p)) return false; const t = all(p); return r.phrases.every(([s, not]) => t.includes(s) !== not) && !r.not.some((w) => t.includes(w)); } : fits;
  if (r.like) return alike(d, r.like, words, keep, x);
  const hits: Hit[] = [], left: Pkg[] = [], name = nameOf(query.trim());
  // a file's extension asks for the file, `\usepackage{x}` for the package
  const asked = /^\\(?:usepackage|requirepackage|documentclass)(?:\[[^\]]*\])?\{([^},]*)/.exec(q)?.[1];
  if (asked) return search(d, asked, [...chips, ...r.chips], x);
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
      if (x.lists?.mentions?.[`\\${bare}`]?.includes(p.at)) add(MENTIONS, `mentions ${shownName(name)}`);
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
    for (const p of left) if (near(p) <= max || (key.length < 9 && p.key[0] === key[0] && p.key.length < 2 * key.length && inOrder(p.key, key))) { const h = by.get(p); if (h) { h.tier = TYPO; h.why = 'similar name'; } else hits.push({ p, tier: TYPO, why: 'similar name' }); }
  }
  // a name's part or a text counts less than being used: `draw` asks for pgf before a package none loads
  const best = Math.max(0, ...hits.map((h) => h.score ?? 0)), weight = words.length === 1 ? 0.6 : 0, late = hits.some((h) => h.tier === TYPO || (h.tier <= OWNER && h.p.needed >= WIDE));
  // a manual that has the word somewhere is no reason to come first, a description is
  const about = words.length === 1 ? wordStem(q) : '', posts = x.index?.posts[about] ?? [];
  const described = new Set(posts.filter((_, i) => i % 2 === 0 && posts[i + 1] >= DESCRIBED));
  const told = (p: Pkg) => described.has(p.at) || `${all(p)} ${p.topics.map((t) => topicName(d, d.topics[t])).join(' ').toLowerCase()}`.includes(about);
  const rank = new Map(hits.map((h) => [h, h.tier < PREFIX || h.tier === TYPO || h.tier === MENTIONS || !q || (h.tier === TEXT && (late || !about || !told(h.p))) ? h.tier : h.tier - (h.tier === TEXT ? Math.min(TEXT - PREFIX + 0.4, ((h.score ?? 0) / (best || 1)) ** 2 * (2 + weight * Math.log2(1 + h.p.needed))) : Math.min(h.tier - DEFINES - 0.1, weight * Math.log2(1 + h.p.needed)))]));
  hits.sort((a, b) => rank.get(a)! - rank.get(b)! || (b.score ?? 0) - (a.score ?? 0) || (q ? 0 : a.p.where - b.p.where) || b.p.needed - a.p.needed || Number(has(b.p, last)) - Number(has(a.p, last)) || (q ? a.p.name.length - b.p.name.length : 0) || (a.p.low < b.p.low ? -1 : a.p.low > b.p.low ? 1 : 0));
  // the name asked for is a file of another package: say of which
  const owner = hits.find((h) => h.tier === OWNER), exact = hits[0]?.tier === EXACT ? hits[0] : undefined, file = owner?.p.files.find((f) => stem(f).toLowerCase() === q);
  if (q && owner && file && !exact) { owner.as = stem(file); owner.why = `${called(file)}, part of ${owner.p.name}`; }
  else if (q && owner && exact?.p.where === 1) exact.why = `${file ? `${called(file)}, ` : ''}part of ${owner.p.name}`;
  return hits;
}

const called = (file: string) => file.endsWith('.cls') ? 'class' : file.endsWith('.sty') ? 'package' : 'file';

/** Every name with its lower case and without its sort, made once. */
const lows = new WeakMap<Names, [name: string, low: string, bare: string][]>();
const lowOf = (names: Names) => { let l = lows.get(names); if (!l) lows.set(names, l = Object.keys(names).map((n) => [n, n.toLowerCase(), shownName(n).replace(/^\\(?=\w)/, '')])); return l; };
const fitsName = (like: RegExp, bare: string, n: string) => like.test(bare) || (n[0] === '\\' && like.test(n));
/** The packages a pattern finds: by their name, a file, a command. */
function alike(d: Data, like: RegExp, words: string[], keep: (p: Pkg) => boolean, x: Extra): Hit[] {
  const defines = new Map<number, string>(), hits: Hit[] = [];
  if (x.names) for (const [n, , bare] of lowOf(x.names)) if (fitsName(like, bare, n)) for (const at of x.names[n]) if (!defines.has(at)) defines.set(at, shownName(n));
  for (const p of d.packages) {
    if (!keep(p) || !words.every((w) => `${p.low} ${p.short}`.toLowerCase().includes(w))) continue;
    const file = p.files.find((f) => like.test(f) || like.test(stem(f)));
    if (like.test(p.name)) hits.push({ p, tier: EXACT, why: '' }); else if (file) hits.push({ p, tier: OWNER, why: `provides ${file}` }); else if (defines.has(p.at)) hits.push({ p, tier: DEFINES, why: `defines ${defines.get(p.at)}` });
  }
  return hits.sort((a, b) => a.tier - b.tier || b.p.needed - a.p.needed || (a.p.low < b.p.low ? -1 : 1));
}

/** The commands and environments whose name starts with or holds the query, the exact one first, its definers in the data's order. */
const INSIDE_NAME = 3; // from this tier on a name does not begin with what was asked for
function named(d: Data, asks: string, names: Names, keep_: (p: Pkg) => boolean = () => true, lists?: Lists | null, within = false): NameHit[] {
  const r = read(d, asks, lists), query = r.words, own = r.chips.length ? filter(d, r.chips, lists) : null, keep = own ? (p: Pkg) => keep_(p) && own(p) : keep_;
  const typed = nameOf(query.trim()), want = typed && /[^*]\*$/.test(typed) && !Object.hasOwn(names, typed) ? typed.slice(0, -1) : typed, inner = (n: string) => /[@_]|__/.test(n) && !/[@_]/.test(query), order = (x: NameHit, y: NameHit) => Number(y.p.name === 'latex') - Number(x.p.name === 'latex') || y.p.needed - x.p.needed || (x.p.low < y.p.low ? -1 : 1);
  const by = (l: string[], near?: boolean) =>
    l.flatMap((name) => names[name].map((at): NameHit => ({ name, p: d.packages[at], near })).filter((h) => h.p && keep(h.p)).sort(order));
  // a word alone: the command, environment, function or key of exactly this name
  if (r.like || (!query.trim() && within)) {
    const l = lowOf(names).filter(([n, , bare]) => (!r.like || fitsName(r.like, bare, n)) && names[n].some((at) => d.packages[at] && keep(d.packages[at]))).map(([n]) => n);
    const key = new Map(l.map((n) => [n, `${Number(inner(n))}${n.toLowerCase()}`]));
    return by(l.sort((a, b) => key.get(a)! < key.get(b)! ? -1 : 1));
  }
  if (!want) {
    const word = query.trim(), lower = word.toLowerCase();
    if (!/^[\w@*:-]+$/.test(word)) return [];
    const exact = ['\\', 'env:', 'fn:', 'key:'].map((k) => k + word).filter((n) => Object.hasOwn(names, n));
    if (word.length < 3) return by(exact);
    // then the names it is a part of, those of much used packages first
    const more: [weight: number, name: string, inside: boolean][] = [];
    for (const [n, l, bare_] of lowOf(names)) {
      if (!l.includes(lower) || n.startsWith('key:') || exact.includes(n)) continue;
      const b = bare_.toLowerCase(), at = b.indexOf(lower);
      if (at >= 0) more.push([(b === lower ? -2 : at ? 1.5 : 0) + b.length / 40 + (inner(n) ? 8 : 0) - 0.5 * Math.log2(1 + Math.max(0, ...names[n].map((k) => d.packages[k]?.needed ?? 0))), n, at > 0]);
    }
    if (!exact.length && !more.length) return named(d, `\\${word}`, names, keep, lists);
    more.sort((a, b) => a[0] - b[0] || (a[1] < b[1] ? -1 : 1));
    const those = (inside: boolean) => more.filter((m) => m[2] === inside).map((m) => m[1]);
    return [...by([...exact, ...those(false)]), ...by(those(true), true)];
  }
  const low = want.toLowerCase(), bare = low.replace(/^(\\|env:|fn:|key:)/, ''), hits: [number, string][] = [];
  if (!bare && !within) return [];
  for (const [n, l] of lowOf(names)) {
    const tier = n === want ? 0 : l === low ? 1 : l.startsWith(low) ? 2 : l.startsWith(low.slice(0, 1)) && bare.length > 2 && l.includes(bare) ? 3 : 4;
    // no document can write `\+fbox`: an index's leftovers
    if (tier < 4 && !/^\\[^\p{L}@_:]./u.test(n)) hits.push([tier, n]);
  }
  // a typo only when no name begins so
  if (bare.length > 3 && !hits.some(([t]) => t < 3)) {
    const max = bare.length > 7 ? 2 : 1, sort = low.slice(0, low.length - bare.length);
    for (const [n, l] of lowOf(names)) { if (l.startsWith(sort) && !l.includes(bare) && edits(l.slice(sort.length), bare, max) <= max) hits.push([3.5, n]); }
  }
  // the letters in their order, when nothing is nearer
  if (bare.length > 2 && !hits.length) for (const [n, l] of lowOf(names)) { if (l.startsWith(low.slice(0, low.length - bare.length + 1)) && l.length < 4 * bare.length && inOrder(l, low)) hits.push([3.8, n]); }
  // of names that fit alike those for the author first, then the one of the most used package
  const uses = new Map(hits.map(([, n]) => [n, Math.max(...names[n].map((at) => d.packages[at]?.needed ?? 0))]));
  const last = new Map(hits.map(([, n]) => [n, Number(inner(n))]));
  // of those that have it inside, names of which it is a good part come first
  const far = new Map(hits.map(([tier, n]) => [n, Number(tier >= INSIDE_NAME && n.length > 2 * low.length)]));
  hits.sort((a, b) => a[0] - b[0] || last.get(a[1])! - last.get(b[1])! || far.get(a[1])! - far.get(b[1])! || uses.get(b[1])! - uses.get(a[1])! || a[1].length - b[1].length || (a[1] < b[1] ? -1 : 1));
  const near = hits.findIndex(([tier]) => tier >= INSIDE_NAME), start = near < 0 ? hits : hits.slice(0, near);
  return [...by(start.map((h) => h[1])), ...by(hits.slice(start.length).map((h) => h[1]), true)];
}
function groups(l: NameHit[]): Group[] {
  const notes = (hits: NameHit[]) => new Map(hits.flatMap((h) => h.note ? [[h.p, h.note] as const] : []));
  return [...Map.groupBy(l, (h) => h.name)].map(([name, hits]) => ({
    name,
    by: hits.map((h) => h.p),
    notes: notes(hits),
    near: hits[0].near,
  }));
}

// --- the query's language: words, `field:value`, `-` before what must not be, "a phrase", /a pattern/ ---

/** The fields: the filter each stands for (none: a command), an example, what it asks. */
const FIELDS: Record<string, [chip: string, example: string, about: string]> = {
  cmd: ['', 'cmd:section', 'a command, also \\section'], env: ['', 'env:tikz', 'an environment'], fn: ['', 'fn:sin', 'a function of pgfmath'], key: ['', 'key:/tikz/scale', 'a key'],
  in: ['pkg', 'in:pgf \\draw', 'commands of one package, or a release: in:2022'],
  kind: ['kind', 'kind:class', 'package, class, theme, font, bib, tool'], format: ['format', 'format:context', 'LaTeX, ConTeXt, plain TeX'],
  engine: ['engine', 'engine:lualatex', 'loads with the engine'],
  only: ['sole', 'only:lualatex', 'loads with this engine and no other'],
  fails: ['fails', 'fails:pdflatex', 'refuses the engine, loads with another'],
  unchecked: ['unrun', 'unchecked:xelatex', 'not run with the engine'],
  analyzed: ['day', 'analyzed:2026-12', 'analyzed last in the year, the month, on the day'],
  loads: ['loads', 'loads:xcolor', 'packages that load it'], usedby: ['usedby', 'usedby:beamer', 'packages it loads'],
  since: ['since', 'since:2022', 'new after the release'], new: ['new', 'new:2025', 'new in the release'], gone: ['gone', 'gone:2025', 'no longer in the release'], bad: ['bad', 'bad:2019', 'an error in the release'], changed: ['broken', 'changed:2025', 'commands gone or arguments changed'],
  options: ['options', 'options:2025', 'options added, gone or changed'],
  topic: ['topic', 'topic:graphics', 'a topic of CTAN'], license: ['license', 'license:mit', ''], has: ['has', 'has:findings', 'findings, clean, analyzed, clash'], tagging: ['tagging', 'tagging:compatible', 'support of tagged PDF'],
  author: ['by', 'author:tantau', ''], ships: ['ships', 'ships:miktex', 'in the distribution'], lacks: ['lacks', 'lacks:texlive', 'not in the distribution'], rule: ['rule', 'rule:expl3-scope', 'a lint rule with findings'],
};
const ALIAS: Record<string, string> = { licence: 'license', year: 'in', pkg: 'in', package: 'in', command: 'cmd', environment: 'env', func: 'fn', type: 'kind', works: 'engine', needs: 'loads' };
/** Another word for a value. */
const SAME: Record<string, string> = { luahbtex: 'luatex', plaintex: 'plain' };
const fieldOf = (f: string) => { const l = f.toLowerCase(); return Object.hasOwn(FIELDS, l) ? l : Object.hasOwn(ALIAS, l) ? ALIAS[l] : ''; };

/** The releases a filter by year knows, where the one asked for is none of them. */
function yearsOf(d: Data, b: Bit, lists?: Lists | null): string {
  const years = /^\d+$/.test(b.v ?? '')
    ? vocabulary(d, lists).filter((c) => c[0] === FIELDS[b.f!][0] && /^\d{4}$/.test(c[1])).map((c) => c[1]).sort()
    : [];
  return years.length ? `, only ${years.join(', ')}` : '';
}
/** A piece of the query as typed. `v`: its value. */
interface Bit { t: string; k: 'gap' | 'word' | 'command' | 'field' | 'phrase' | 'pattern'; not?: boolean; f?: string; v?: string; open?: boolean }
const PATTERN = /^\/(?:\\.|[^/\s\\])+\/$/;
function pieces(q: string): Bit[] {
  const out: Bit[] = [];
  for (const m of q.matchAll(/(\s+)|(-?)(?:([A-Za-z]+):("[^"]*"?|[^\s"]*)|"([^"]*)("?)|([^\s]+))/g)) {
    const [t, gap, minus, field, value, phrase, end, word = ''] = m, not = !!minus;
    if (gap) out.push({ t, k: 'gap' });
    else if (phrase !== undefined) out.push({ t, k: 'phrase', v: phrase, not, open: !end });
    else if (field !== undefined) {
      const f = fieldOf(field), v = value.replaceAll('"', '');
      out.push(!f ? { t, k: 'word', v: `${field}:${v}`, not } : FIELDS[f][0] ? { t, k: 'field', f, v, not, open: !v || /^"[^"]*$/.test(value) } : { t, k: 'command', v: f === 'cmd' ? v && `\\${v.replace(/^\\/, '')}` : v && `${f}:${v}`, open: !v });
    } else if (PATTERN.test(word) && pattern(word)) out.push({ t, k: 'pattern', v: word, not });
    else out.push({ t, k: /^\\|^\/\w/.test(word) ? 'command' : 'word', v: minus && !word ? '-' : word, not: not && !!word });
  }
  return out;
}
const pattern = (t: string) => { try { return new RegExp(t.slice(1, -1), 'i'); } catch { return null; } };
const wild = (t: string) => new RegExp(`^${t.split('*').map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`, 'i');

/** What a query asks: its filters as chips, the words left, and what of it is not understood. `open`: its end is still being written. */
interface Query { words: string; chips: Chip[]; phrases: [string, boolean][]; not: string[]; like: RegExp | null; open: Bit | null; wrong: [bit: string, says: string, better: string][]; done: string }
const ANY: Query = { words: '', chips: [], phrases: [], not: [], like: null, open: null, wrong: [], done: '' };
const plain_ = (s: string) => s.toLowerCase().replace(/[\s_-]+/g, '');
/** The values of a field that fit what is typed, the best first. */
function values(d: Data, f: string, v: string, lists?: Lists | null): Chip[] {
  const kind = FIELDS[f][0], want = plain_(SAME[v.toLowerCase()] ?? v), low = v.toLowerCase();
  if (kind === 'pkg' || kind === 'loads' || kind === 'usedby') {
    const own = d.packages.find((p) => p.low === low) ?? d.packages.filter((p) => p.files.some((n) => stem(n).toLowerCase() === low)).sort((a, b) => b.needed - a.needed)[0];
    return [...(own ? [own] : []), ...low ? d.packages.filter((p) => p !== own && p.low.startsWith(low)).sort((a, b) => b.needed - a.needed).slice(0, 8) : []].map((p): Chip => [kind, p.name]);
  }
  const says = (c: Chip) => [c[1], chipText(d, c), kind === 'topic' ? topicName(d, c[1]) : ''].map(plain_);
  return vocabulary(d, lists).filter((c) => c[0] === kind).map((c): [number, Chip] => { const l = says(c); return [l.includes(want) ? 0 : l.some((t) => t.startsWith(want)) ? 1 : want.length > 1 && l.some((t) => t.includes(want)) ? 2 : 9, c]; }).filter(([n]) => n < 9).sort((a, b) => a[0] - b[0]).map(([, c]) => c);
}
const isValue = (d: Data, c: Chip | undefined, v: string) => !!c && (c[0] === 'pkg' || c[0] === 'loads' || c[0] === 'usedby' ? c[1].toLowerCase() === v.toLowerCase() || d.byName.get(c[1])!.files.some((n) => stem(n).toLowerCase() === v.toLowerCase()) : [c[1], chipText(d, c), c[0] === 'topic' ? topicName(d, c[1]) : ''].map(plain_).includes(plain_(SAME[v.toLowerCase()] ?? v)));
let last_: { d: Data; q: string; lists: unknown; r: Query } | null = null;
function read(d: Data, q: string, lists?: Lists | null): Query {
  if (last_ && last_.d === d && last_.q === q && last_.lists === lists) return last_.r;
  const r: Query = { ...ANY, chips: [], phrases: [], not: [], wrong: [] }, bits = pieces(q), words: string[] = [], rest: string[] = [];
  bits.forEach((b, i) => {
    const end = i === bits.length - 1, year = b.f === 'in' && /^\d{4}$/.test(b.v!);
    if (b.k === 'field' && !(b.open && !b.v && !end)) {
      const l = b.v ? year ? d.years.includes(Number(b.v)) ? [['in', b.v] as Chip] : [] : values(d, b.f!, b.v, lists) : [], chip = l[0];
      if (chip && !b.open && (year || isValue(d, chip, b.v!))) { r.chips.push(b.not ? [chip[0], `!${chip[1]}`] : chip); if (end) rest.push(b.t); else r.done += b.t; return; }
      if (end && (b.open || l.length)) r.open = b;
      else if (NEEDS_LISTS.has(FIELDS[b.f!][0]) && lists === undefined) r.open = b;
      else {
        const near = l[0]?.[1] ?? closest(d, b, lists);
        r.wrong.push([
          b.t,
          `${b.f === 'in' || FIELDS[b.f!][0] === 'loads' ? 'no package' : `no ${b.f}`} “${b.v}”${yearsOf(d, b, lists)}`,
          near ? `${b.not ? '-' : ''}${b.f}:${/\s/.test(near) ? `"${near}"` : near}` : '',
        ]);
      }
      return;
    }
    if (b.k !== 'gap') rest.push(b.t);
    if (b.k === 'phrase') { if (b.open) r.open = b; else if (b.v!.trim()) { r.phrases.push([b.v!.trim().toLowerCase(), !!b.not]); if (!b.not) words.push(...b.v!.trim().split(/\s+/)); } }
    else if (b.k === 'command') { if (b.open && end) r.open = b; else if (b.v) words.push(b.v); }
    else if (b.k === 'pattern') r.like = pattern(b.v!);
    else if (b.k === 'word') {
      const f = /^([a-z]+):/i.exec(b.v!)?.[1], near = f && !Object.hasOwn(KNOWN, f) ? [...Object.keys(FIELDS), ...Object.keys(ALIAS)].find((k) => f.length > 3 && edits(f.toLowerCase(), k, 1) <= 1) : '';
      if (near) r.wrong.push([b.t, `no filter “${f}”`, b.t.replace(/[a-z]+:/i, `${fieldOf(near)}:`)]);
      else if (b.not) r.not.push(b.v!.toLowerCase());
      else if (/\*/.test(b.v!) && /[^*]/.test(b.v!)) r.like = wild(b.v!);
      else words.push(b.v!);
    }
  });
  r.words = words.join(' ');
  r.done = r.done ? rest.join(' ') + (/\s$/.test(q) && rest.length ? ' ' : '') : q;
  last_ = { d, q, lists, r };
  return r;
}
/** Words before a colon that are no field and no slip. */
const KNOWN: Record<string, 1> = { http: 1, https: 1, file: 1, xint: 1 };
function closest(d: Data, b: Bit, lists?: Lists | null): string {
  const kind = FIELDS[b.f!][0], v = b.v!.toLowerCase(), max = v.length > 6 ? 2 : 1, l = kind === 'pkg' || kind === 'loads' || kind === 'usedby' ? [...d.packages].sort((x, y) => y.needed - x.needed).map((p) => p.name) : vocabulary(d, lists).filter((c) => c[0] === kind).map((c) => c[1]);
  let best = '', least = max + 1;
  for (const n of l) { const e = edits(n.toLowerCase(), v, max); if (e < least) { least = e; best = n; } }
  return best;
}

/** The letters of `text` that `asked` found: the part itself, else the longest row of its letters. */
function marked(text: string, asked: string): string {
  const low = text.toLowerCase(), want = asked.toLowerCase(), at = want ? low.indexOf(want) : 0;
  if (!want || text.length > 80 || want.length > 60) return esc(text);
  if (at >= 0) return `${esc(text.slice(0, at))}<mark>${esc(text.slice(at, at + want.length))}</mark>${esc(text.slice(at + want.length))}`;
  const n = low.length, m = want.length, t = Array.from({ length: n + 1 }, () => new Uint8Array(m + 1)), on = new Set<number>();
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) t[i][j] = low[i] === want[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
  if (t[0][0] < .6 * m) return esc(text);
  for (let i = 0, j = 0; i < n && j < m;) if (low[i] === want[j]) { on.add(i++); j++; } else if (t[i + 1][j] >= t[i][j + 1]) i++; else j++;
  return [...text].length !== n ? esc(text) : [...Map.groupBy([...text].map((c, i) => [c, on.has(i), i] as const), ((g) => ([, k]: readonly [string, boolean, number]) => { if (k !== g.k) { g.k = k; g.n++; } return g.n; })({ k: false, n: 0 })).values()].map((l) => { const s = esc(l.map((c) => c[0]).join('')); return l[0][1] ? `<mark>${s}</mark>` : s; }).join('');
}
/** Whether the letters stand in the name in this order. */
const inOrder = (name: string, want: string) => { let i = 0; for (const c of want) { i = name.indexOf(c, i) + 1; if (!i) return false; } return true; };

// --- search in text ---

/** The index of the words of descriptions, READMEs and manuals (texdb/SCHEMA): its vocabulary, and the packages of the words loaded so far as row, weight, row, weight … */
/** Whether the manual of the package at `row` has the word of these `posts`, its description or commands do not. */
function inManual(posts: number[] = [], row?: number): boolean {
  for (let i = 0; i + 1 < posts.length; i += 2) if (posts[i] === row) return posts[i + 1] <= MANUAL;
  return false;
}
/** `a`, `b` and `c` */
const listed_ = (words: string[]) => words.map((w) => `<mark>${esc(w)}</mark>`).join(', ').replace(/, (?=[^,]*$)/, ' and ');
// scripts/texwords.py: at most what a word weighs that is in a manual, at least one in a package's description
const MANUAL = 4, DESCRIBED = 7;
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
/** Reads the descriptions of `d` again. */
function forget(d: Data) { locals.delete(d); locals.delete(NONE); meantBy.clear(); }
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
const SHORT: Record<string, string> = { graphics: 'Graphics', maths: 'Mathematics', table: 'Tables' };
const ENGINE: Record<string, string> = {
  pdflatex: 'pdfLaTeX',
  xelatex: 'XeLaTeX',
  lualatex: 'LuaLaTeX',
  platex: 'pLaTeX',
  uplatex: 'upLaTeX',
  tex: 'TeX',
  pdftex: 'pdfTeX',
  xetex: 'XeTeX',
  luatex: 'LuaTeX',
  ptex: 'pTeX',
  uptex: 'upTeX',
  euptex: 'e-upTeX',
  amstex: 'AmSTeX',
  context: 'ConTeXt',
  optex: 'OpTeX',
};
const engine_ = (v: string) => ENGINE[v] ?? v;
const LABEL: Record<string, string> = {
  license: 'license',
  in: 'in release',
  new: 'new in',
  since: 'new since',
  gone: 'gone since',
  bad: 'incompatible with',
  tagging: 'tagging',
  rule: 'lint rule',
  severity: 'severity',
  broken: 'broken in',
  options: 'options changed in',
  dated: 'last version of',
  usedby: 'used by',
  by: 'author',
  pkg: 'package',
  day: 'analyzed',
};
function chipText(d: Data, [k, v]: Chip): string {
  if (v[0] === '!') return `not ${chipText(d, [k, v.slice(1)])}`;
  if (k === 'engine') return engine_(v);
  if (k === 'sole') return `only ${engine_(v)}`;
  if (k === 'fails') return `refuses ${engine_(v)}`;
  if (k === 'unrun') return `not checked with ${engine_(v)}`;
  if (k === 'day') return `analyzed ${v.length > 7 ? 'on' : 'in'} ${dateText(v)}`;
  if (k === 'pkg') return `in ${v}`;
  if (k === 'loads') return `loads ${v}`;
  if (k === 'usedby') return `used by ${v}`;
  if (k === 'by') return `by ${v}`;
  if (k === 'state') return { tl: `in TeX Live ${d.years[d.years.length - 1]}`, part: 'part of another package', was: 'was in TeX Live', ctan: 'only on CTAN', git: 'from a repository' }[v] ?? v;
  if (k === 'has') return HAS[v] ?? v;
  if (k === 'kind') return WHATS[v]?.[0] ?? v;
  if (k === 'format') return FORMATS[v] ?? v;
  if (k === 'same') {
    const [what, y] = v.split('-'), c = d.stats.sat?.common, from = c?.changes?.pairs.find((b) => String(b.to) === y && b.from < b.to - 1)?.from, n = num((/^change/.test(what) ? c?.changes : c?.loads)?.packages ?? 0);
    return y ? `${{ bad: 'error in', open: 'cannot be decided in', changed: `commands changed ${from ? `from ${from} to` : 'in'}` }[what] ?? what} ${y}, of the ${n} compared` : `the ${n} compared`;
  }
  if (k === 'dated' && v.includes('-')) return v.startsWith('1-') ? `last version up to ${v.slice(2)}` : `last version of ${v.replace('-', '–')}`;
  if (k === 'topic') return SHORT[v] ?? `topic ${topicName(d, v)}`;
  if (k === 'ships' || k === 'lacks') return `${k === 'ships' ? 'in' : 'not in'} ${distName(d, v)}`;
  return `${LABEL[k] ?? k} ${v}`;
}

/** The days of the analyses with their months and years, the newest first. */
function daysOf(d: Data): string[] {
  const days = [...new Set(d.packages.flatMap((p) => p.day === null ? [] : [p.day]))].map(iso);
  return [...new Set(days.flatMap((day) => [day.slice(0, 4), day.slice(0, 7), day]))].sort().reverse();
}
/** Every chip there is, those of missing data left out. */
function vocabulary(d: Data, lists?: Lists | null): Chip[] {
  const all = (k: string, l: (string | number)[]) => l.map((v): Chip => [k, String(v)]), years = [...d.years].reverse(), later = years.slice(0, -1), sat = d.stats.sat, known = d.packages.some((p) => p.cmds !== null);
  return [
    ...all('kind', Object.keys(WHATS).filter((k) => d.packages.some((p) => p.what === k))),
    ...all(
      'state',
      STATES.filter((s) => s === 'tl' || s === 'was' || (s === 'git' ? d.packages.some((p) => p.where === 4) : d.ctan)),
    ),
    ...all('ships', (d.dists ?? []).map((x) => x.key)),
    ...all('lacks', (d.dists ?? []).map((x) => x.key)),
    ...(known ? all('has', ['findings', 'clean', 'analyzed', 'open']) : []),
    ...(sat?.clash ? all('has', ['clash']) : []),
    ...all('new', later),
    ...all('since', years.slice(1)),
    ...all('gone', later),
    ...all('in', years),
    ...all(
      'format',
      (d.formats ?? Object.keys(d.stats.folders ?? {})).filter((f) => !d.engines || d.engines.some((e) => e[0] === f)),
    ),
    ...['engine', 'sole', 'fails', 'unrun'].flatMap((k) =>
      all(k, (d.engines ?? []).flatMap((e) => e[1]).filter((e) => !lists || lists.engines?.[e]))
    ),
    ...all('day', daysOf(d)),
    ...all('bad', d.years.filter((_, i) => sat?.releases?.[i]).reverse()),
    ...all('options', sat?.options ?? []),
    ...all('broken', (sat?.broken ?? []).filter((b) => b.gone + b.sig).map((b) => b.to)),
    ...all('tagging', Object.keys(sat?.tagging ?? {})),
    ...all('severity', Object.keys(sat?.severity ?? {})),
    ...all('topic', d.topics),
    ...all('license', d.licenses),
    ...all('by', Object.keys(lists?.people ?? {})),
    ...all('rule', (sat?.rules ?? []).map((r) => r[0])),
  ]
    .filter(([k]) => !NEEDS_LISTS.has(k) || lists !== null);
}

/** The filters offered for the words typed, best first. */
function offers(d: Data, asks: string, chips: Chip[], x: Extra = {}): Chip[] {
  const r = read(d, asks, x.lists), taken = [...chips, ...r.chips];
  // a field begun: its values
  if (r.open?.k === 'field') return values(d, r.open.f!, r.open.v!, x.lists).filter((c) => !taken.some((t) => t.join() === c.join())).slice(0, 12).map((c): Chip => r.open!.not ? [c[0], `!${c[1]}`] : c);
  const query = r.words;
  if (!query.trim()) return [];
  const q = query.trim().toLowerCase(),
    on = new Set(chips.map((c) => c.join('\n'))),
    vocab = vocabulary(d, x.lists).filter((c) => !on.has(c.join('\n')));
  if (nameOf(query.trim())) return [];
  const typed = q.replace(/:\s*/, ' ').split(/\s+/);
  return vocab.map((c): [number, Chip] => {
    const v = c[1].toLowerCase(), text = chipText(d, c).toLowerCase(), parts = (c[0] === 'topic' ? `topic ${topicName(d, c[1])} ${text}`.toLowerCase() : c[0] === 'format' || c[0] === 'kind' ? `${c[0]} ${c[1]} ${text}` : text).split(/[\s-]+/);
    return [v === q || text === q || text === typed.join(' ') ? 0 : v.startsWith(q) ? 1 : typed.every((w) => parts.some((t) => t.startsWith(w))) ? 2 : q.length > 2 && v.includes(q) ? 3 : 9, c];
  }).filter(([n]) => n < 9).sort((a, b) => a[0] - b[0]).slice(0, 8).map(([, c]) => c);
}

/** How many packages an engine loads, by the index. */
function loadedBy(d: Data, engine: string): number | null {
  const [, programs, , loads] = d.engines?.find((e) => e[1].includes(engine)) ?? ['', [], 0];
  return loads?.[programs.indexOf(engine)] ?? null;
}
/** How many packages a filter offered keeps, null where that takes the lists. */
const counts = new WeakMap<object, Map<string, number | null>>();
function size_(d: Data, c: Chip, lists?: Lists | null): number | null {
  const known = counts.get(d.packages) ?? new Map<string, number | null>(), key = c.join('\n'), had = known.get(key);
  if (had !== undefined) return had;
  const keep = keeps(d, c, lists), told = c[0] === 'engine' && !lists?.engines;
  const n = told
    ? loadedBy(d, c[1])
    : keep
    ? d.packages.filter(keep).length
    : c[0] === 'format'
    ? d.stats.folders?.[c[1]] ?? null
    : null;
  counts.set(d.packages, known.set(key, n));
  return n;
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
/** A package's name as its files are called. */
const path = (name: string) => name.replaceAll('/', '~');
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
function bars(w: number, s: { h?: number; from: number; n: number[]; label: string; look: string }): string {
  const h = s.h ?? TALL, scale = ticks(Math.max(...s.n), 4), [axes, , y] = frame(w, h, scale, [], 'packages', num, 'year of the last version'), band = (w - PAD.l - PAD.r) / s.n.length, base = y(0), every = band >= 34 ? 1 : band * 5 >= 40 ? 5 : 10;
  return svg(w, h, s.label, axes + s.n.map((n, i) => {
    const year = s.from + i, x = PAD.l + band * (i + .5), name = i ? String(year) : `${year} and before`;
    return `${i && year % every === 0 || !i && every < 10 ? `<text aria-hidden="true" x="${x.toFixed(1)}" y="${h - PAD.b + 15}" text-anchor="middle">${i ? year : `≤${String(year).slice(2)}`}</text>` : ''}${shot(`${name}: ${some(n, 'package')}`, search_('', [['dated', i ? String(year) : `1-${year}`]], '-needed'), `<rect class="tl-hit" x="${(x - band / 2).toFixed(1)}" y="${PAD.t}" width="${band.toFixed(1)}" height="${base - PAD.t}"/>${n ? column(x, Math.max(2, band - 2), s.look, y(n), Math.max(1, base - y(n))) : ''}`)}`;
  }).join(''));
}

/** What the releases of TeX Live did to one package. */
interface Life { href: string; years: number[]; at: ({ version: string; date: string; first: boolean; changed: boolean; tip: string } | null)[]; came: (number | null)[]; went: (number | null)[]; from: number[]; tips: string[]; works: (string | null)[] }
/** What a run said; '' is an error that may come of what SaTeX could not follow, null no run. */
const outcome = (v: string | null, ok = 'ok') => v === null ? '' : v === '' ? 'cannot be decided' : v === 'ok' ? ok : `error: ${v}`;
/** Releases from left to right: the version as a bar as long as it stayed, the commands that came and went, whether it loads. On a narrow page from top to bottom. */
/** Whether it loads: a check, a cross, a question where it cannot be decided, nothing where it was not run. */
const sign = (x: number, y: number, v: string | null) => v === '' ? `<circle class="tl-w-ran" cx="${x}" cy="${y}" r="9"/><text class="tl-w-ask" x="${x}" y="${y + 4}" text-anchor="middle">?</text>` : v === null ? '' : v === 'ok' ? `<circle class="tl-w-ok" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 4} ${y}l3 3.2 5.4-6"/>` : `<circle class="tl-w-bad" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 3.4} ${y - 3.4}l6.8 6.8m0-6.8l-6.8 6.8"/>`;
function life(w: number, s: Life): string {
  const n = s.years.length, cmds = s.came.some((c) => c !== null), works = s.works.some((c) => c !== null), label = `${s.years[0]} to ${s.years[n - 1]}: ${some(s.at.filter((a) => a?.changed).length, 'version')}`;
  const said = (i: number) => outcome(s.works[i], 'loads without an error'), fit = (t: string, room: number) => { const k = Math.floor(room / 7.4); return t.length > k ? `${t.slice(0, Math.max(1, k - 1))}…` : t; };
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
    const verdict = (year: number, i: number) => {
      if (s.works[i] === null) return '';
      const text = esc(`${year}: ${said(i)}`), mark = sign(Math.round(x(i) + band / 2), h - 16, s.works[i]);
      return `<g class="tl-col" tabindex="0" role="img" aria-label="${text}" data-tip="${text}">${mark}</g>`;
    };
    return svg(w, h, label, `${s.years.map((year, i) => `<text aria-hidden="true" class="tl-year" data-year="${year}" x="${(x(i) + band / 2).toFixed(1)}" y="14" text-anchor="middle">${year}</text>${i ? `<line class="tl-grid" x1="${x(i).toFixed(1)}" x2="${x(i).toFixed(1)}" y1="22" y2="${h}"/>` : ''}`).join('')}${L ? lane(top + 17, 'version') : ''}
${runs.map(([a, b]) => { const v = s.at[a]!, wide = band * (b - a + 1) - 6, t = v.version || s.at.slice(a, b + 1).flatMap((k) => k?.date ? [`of ${k.date}`] : [])[0] || ''; return shot(v.tip, link({ y: s.years[a] }), `<rect class="tl-run" x="${(x(a) + 3).toFixed(1)}" y="${top}" width="${wide.toFixed(1)}" height="26" rx="6"/><text class="tl-run-of" x="${(x(a) + 3 + wide / 2).toFixed(1)}" y="${top + 17}" text-anchor="middle">${esc(fit(t, wide - 6))}</text>`); }).join('')}
${amounts}${works ? `${lane(h - 12, 'SaTeX')}${s.years.map(verdict).join('')}` : ''}`);
  }
  const row = 28, h = n * row + 20, cx = w - 14, mid = works ? w - 44 : w - 4, gaps = s.years.some((_, i) => i - s.from[i] > 1 && (s.came[i] || s.went[i])), run = cmds ? Math.max(90, w - 48 - (gaps ? 176 : 130)) : w - 48 - (works ? 40 : 0);
  return svg(w, h, label, `<text aria-hidden="true" class="tl-side" x="48" y="12">version</text>${cmds ? `<text aria-hidden="true" class="tl-side" x="${mid}" y="12" text-anchor="end">commands</text>` : ''}${works ? `<text aria-hidden="true" class="tl-side" x="${w}" y="12" text-anchor="end">loads</text>` : ''}
${s.years.map((year, i) => { const y = 20 + (n - 1 - i) * row; return `<text aria-hidden="true" class="tl-year" data-year="${year}" x="0" y="${y + 18}">${year}</text><line class="tl-grid" x1="0" x2="${w}" y1="${y}" y2="${y}"/>${s.came[i] !== null ? `<text class="tl-under" x="${mid}" y="${y + 18}" text-anchor="end">${s.came[i] || s.went[i] ? `${s.came[i] ? `<tspan class="tl-u-added">+${num(s.came[i]!)}</tspan>` : ''}${s.went[i] ? ` <tspan class="tl-u-removed">−${num(s.went[i]!)}</tspan>` : ''}${i - s.from[i] > 1 && 7 * (num(s.came[i]!).length + num(s.went[i]!).length + 14) < mid - 48 - run ? ` <tspan class="tl-since">since ${s.years[s.from[i]]}</tspan>` : ''}` : 'no change'}</text>` : ''}${s.works[i] !== null ? `<g class="tl-col" role="img" aria-label="${esc(`${year}: ${said(i)}`)}" data-tip="${esc(`${year}: ${said(i)}`)}">${sign(cx, y + 14, s.works[i])}</g>` : ''}`; }).join('')}
${runs.map(([a, b]) => { const v = s.at[a]!, y = 20 + (n - 1 - b) * row, t = v.version || s.at.slice(a, b + 1).flatMap((k) => k?.date ? [`of ${k.date}`] : [])[0] || ''; return shot(v.tip, link({ y: s.years[a] }), `<rect class="tl-run" x="48" y="${y + 2}" width="${run}" height="${row * (b - a + 1) - 4}" rx="6"/><text class="tl-run-of" x="${48 + run / 2}" y="${y + row * (b - a + 1) / 2 + 4}" text-anchor="middle">${esc(fit(t, run - 8))}</text>`); }).join('')}`);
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
type Node_ = [name: string, note: string, when?: string, needed?: number, look?: string];
/** So many packages stand on each side of the graph, the rest as a number. */
const SIDE = 8;
/** Options by name, or the test a load stands behind: it has a backslash and is set as code. */
const whenOf = (w?: string, set = (t: string) => t) => {
  if (w === undefined) return '';
  const l = [...new Set(w.split(/, (?![^{]*\})/).filter(Boolean))], tests = l.filter((t) => t.includes('\\')), names = l.filter((t) => !t.includes('\\'));
  return [names.length ? `with the option${names.length > 1 ? 's' : ''} ${set(names.join(', '))}` : '', tests.length ? `behind ${tests.slice(0, 3).map(set).join(', ')}${tests.length > 3 ? ` and ${tests.length - 3} more` : ''}` : ''].filter(Boolean).join(' or ') || 'under a condition';
};
/** What a package loads on the left, who uses it on the right, the rest of each side as a number. On a narrow page above and below. */
function graph(w: number, name: string, loads: Node_[], needs: Node_[], more: [number, number], some_ = 0, opts = false): string {
  const row = 25, box = 20, wide = w >= 560, cut = (t: string, room: number) => { const n = Math.floor(room / 7.3); return t.length > n ? `${t.slice(0, Math.max(1, n - 1))}…` : t; };
  const top_ = Math.max(1, ...[...loads, ...needs].map((l) => l[3] ?? 0));
  const node = (x: number, y: number, bw: number, [n, note, when, used = 0, look = 'grey']: Node_, k: string, says: string) => `<a class="tl-node tl-${k}" href="${esc(link({ p: n }))}" aria-label="${esc(`${says} ${n} ${whenOf(when)}`.trim())}" data-tip="${esc(`${note ? `${n}: ${note}` : n}${used ? `\nused by ${num(used)}` : ''}${when === undefined ? '' : `\nloaded ${whenOf(when)}`}`)}"><rect x="${x.toFixed(1)}" y="${(y - box / 2).toFixed(1)}" width="${bw.toFixed(1)}" height="${box}" rx="5"/>${used && bw >= 150 ? `<rect class="tl-heft tl-k-${look}" x="${(x + bw - 76).toFixed(1)}" y="${(y - 3).toFixed(1)}" width="${Math.max(2, 40 * used / top_).toFixed(1)}" height="6" rx="1.5"/>` : ''}${used ? `<text class="tl-heft-n" x="${(x + bw - 7).toFixed(1)}" y="${(y + 4).toFixed(1)}" text-anchor="end">${num(used)}</text>` : ''}<text x="${(x + 8).toFixed(1)}" y="${(y + 4).toFixed(1)}">${esc(cut(n, bw - (used ? bw >= 150 ? 88 : 42 : 14)))}</text></a>`;
  const rest = (x: number, y: number, n: number, id: string) => n ? `<a class="tl-node tl-rest-of" href="${esc(id === 'needed' ? search_('', [['loads', name]], '-needed') : link({ p: name, s: id }))}" aria-label="${esc(`${num(n)} more, as a list`)}"><text x="${(x + 8).toFixed(1)}" y="${(y + 4).toFixed(1)}">+ ${num(n)} more</text></a>` : '';
  const all = loads.length + more[0], says = `loads ${num(all - some_)}${some_ ? ` · ${num(some_)} ${opts ? 'with options' : 'under a condition'}` : ''}`, label = `${name} ${says} and is used by ${num(needs.length + more[1])}`, head = (x: number, y: number, t: string) => `<text aria-hidden="true" class="tl-side" x="${x.toFixed(1)}" y="${y}">${esc(t)}</text>`;
  const n = [loads.length + (more[0] ? 1 : 0), needs.length + (more[1] ? 1 : 0)];
  if (wide) {
    const bw = Math.min(250, (w - 170) / 3), rows = Math.max(n[0], n[1], 1), h = rows * row + 26, mid = 26 + rows * row / 2, one = n[0] && n[1] ? 0 : n[0] ? 1 : -1, cx = w / 2 + one * Math.min(160, w / 8), cw = Math.min(bw + 20, Math.max(90, name.length * 8.6 + 26)), left = Math.max(0, cx - cw / 2 - 110 - bw), right = Math.min(w - bw, cx + cw / 2 + 110);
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

/** What changed per package from one release analyzed to the next: a field from the one to the other, darker the more is gone or called otherwise. */
function moves(w: number, s: { years: number[]; pairs: [number, number][]; rows: Moved[] }): string {
  const { years, pairs } = s, list = [...new Set(s.rows.map((m) => m[0]))].slice(0, LINES), top = 22, longest = Math.max(...list.map((n) => n.length)) * 7.4 + 12, name = Math.min(longest, w * .34), cell = (w - name - 34) / Math.max(1, years.length - 1), high = pairs.some(([a, b]) => cell * (years.indexOf(b) - years.indexOf(a)) < 84), row = high ? 38 : 30;
  const x = (y: number) => name + 17 + cell * Math.max(0, years.indexOf(y)), known = new Set(pairs.flat()), cut = (t: string) => { const n = Math.floor(name / 7.4) - 1; return t.length > n ? `${t.slice(0, n - 1)}…` : t; };
  const axis = years.map((y) => `<text class="${known.has(y) ? 'tl-side' : 'tl-gap'}" x="${x(y).toFixed(1)}" y="13" text-anchor="middle">${cell < 34 ? `’${String(y).slice(2)}` : y}</text>${known.has(y) ? `<line class="tl-grid" x1="${x(y).toFixed(1)}" x2="${x(y).toFixed(1)}" y1="${top - 4}" y2="${top + list.length * row}"/>` : ''}`).join('');
  return svg(w, top + list.length * row + 2, `commands gone, changed and new per package, ${years[0]} to ${years[years.length - 1]}`, `<g aria-hidden="true">${axis}</g>${list.map((n, i) => {
    const y = top + i * row, of = s.rows.filter((m) => m[0] === n);
    return `<a class="tl-row-link" href="${esc(link({ p: n, s: 'history' }))}"><text class="tl-row-of" x="0" y="${y + row / 2 + 4}">${esc(cut(n))}</text></a>${pairs.map(([from, to]) => {
      const m = of.find((o) => o[1] === from && o[2] === to), x0 = x(from) + 1.5, wide = x(to) - x(from) - 3, mid = x0 + wide / 2;
      if (!m) return `<line class="tl-still" x1="${(mid - 5).toFixed(1)}" x2="${(mid + 5).toFixed(1)}" y1="${y + row / 2}" y2="${y + row / 2}"/>`;
      const [, , , gone, changed, added] = m, lost = gone + changed, less = lost ? `−${num(lost)}` : '', more = added ? `+${num(added)}` : '', both = less && more;
      const text = (t: string, k: string, tx: number, ty: number) => t ? `<text class="tl-under tl-u-${k}" x="${tx.toFixed(1)}" y="${ty}" text-anchor="middle">${t}</text>` : '';
      return shot(`${n}, ${from} to ${to}\n${num(gone)} commands gone\n${num(changed)} with changed arguments\n${num(added)} new`, link({ p: n, s: 'history' }), `<rect class="tl-move${lost ? ' tl-lost' : ''}" style="--s:${Math.round(6 + 16 * Math.min(1, Math.log2(1 + (lost || added)) / 6))}%" x="${x0.toFixed(1)}" y="${y + 1}" width="${wide.toFixed(1)}" height="${row - 2}" rx="4"/>${both && high ? text(less, 'removed', mid, y + 15) + text(more, 'added', mid, y + 31) : both ? text(less, 'removed', mid - 20, y + row / 2 + 4) + text(more, 'added', mid + 20, y + row / 2 + 4) : text(less, 'removed', mid, y + row / 2 + 4) + text(more, 'added', mid, y + row / 2 + 4)}`);
    }).join('')}`;
  }).join('')}`);
}

/** What a view draws once its width is known. Plain data: the views are made in a worker. */
type Spec =
  | { t: 'columns'; years: (number | string)[]; label: string; unit: string; cols: (Col | null)[]; parts: [string, string][]; under?: [string, string, (string | null)[]][]; h?: number }
  | { t: 'bars'; h?: number; from: number; n: number[]; label: string; look: string }
  | { t: 'life' } & Life
  | { t: 'map' } & Map_ & { look: string[] }
  | { t: 'moves'; years: number[]; pairs: [number, number][]; rows: Moved[] }
  | { t: 'graph'; name: string; loads: Node_[]; needs: Node_[]; more: [number, number]; some?: number; opts?: boolean };
const drawn = (s: Spec, w: number): string => s.t === 'columns' ? columns(w, s.years, s.label, s.unit, s.cols, s.under, s.h) : s.t === 'bars' ? bars(w, s) : s.t === 'life' ? life(w, s) : s.t === 'map' ? atlas(w, s) : s.t === 'moves' ? moves(w, s) : graph(w, s.name, s.loads, s.needs, s.more, s.some, s.opts);
/** The numbers of a plot: its head and a row per release. */
function numbers(s: Spec): (string | number)[][] {
  if (s.t === 'bars') return [['year', 'packages'], ...s.n.map((n, i) => [i ? String(s.from + i) : `to ${s.from}`, n])];
  if (s.t === 'life') {
    return [
      ['TeX Live', 'version', 'new commands', 'commands gone', 'loads in SaTeX'],
      ...s.years.map((
        y,
        i,
      ) => [
        String(y),
        s.at[i]?.version || s.at[i]?.date || (s.at[i] ? 'not given' : 'not in it'),
        s.came[i] ?? '',
        s.went[i] ?? '',
        outcome(s.works[i]),
      ]),
    ];
  }
  if (s.t === 'map') return [['package', 'used by', 'loads'], ...s.nodes.map((n, k) => [n, s.used[k], [...s.edges, ...s.more].filter(([a]) => a === k).map(([, b]) => s.nodes[b]).join(' ') || 'none of these'])];
  if (s.t === 'moves') return [['package', 'from', 'to', 'commands gone', 'arguments changed', 'new commands'], ...s.rows.map(([n, a, b, ...m]) => [n, String(a), String(b), ...m])];
  if (s.t === 'columns') {
    const under = (s.under ?? []).filter((u) => !s.parts.some((p) => p[1] === u[1]));
    return [['TeX Live', ...s.parts.map((p) => p[1]), 'all', ...under.map((u) => u[1])], ...s.years.map((y, i) => { const c = s.cols[i], n = (k: string) => c?.up.find((u) => u[0] === k)?.[1] ?? ''; return [String(y), ...s.parts.map((p) => n(p[0])), c ? c.up.reduce((a, u) => a + u[1], 0) : '', ...under.map((u) => u[2][i] ?? '')]; })];
  }
  return [['direction', 'package', 'only'], ...s.loads.map((l) => ['loads', l[0], whenOf(l[2])]), ...s.needs.map((l) => ['used by', l[0], ''])];
}
/** The rows of a CSV file as its head names them. */
function table(text: string): Record<string, string>[] {
  const rows: string[][] = [[]];
  let cell = '', quoted_ = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted_) { if (c !== '"') cell += c; else if (text[i + 1] === '"') { cell += c; i++; } else quoted_ = false; }
    else if (c === '"') quoted_ = true;
    else if (c === ',' || c === '\n') { rows[rows.length - 1].push(cell.replace(/\r$/, '')); cell = ''; if (c === '\n') rows.push([]); }
    else cell += c;
  }
  if (cell || rows[rows.length - 1].length) rows[rows.length - 1].push(cell);
  const [head, ...rest] = rows;
  return rest.filter((l) => l.length === head.length).map((l) => Object.fromEntries(l.map((c, i) => [head[i], c])));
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

/** What replaces a package in the end, and since when; none that leads back to itself. */
function replaced(d: Data): [string, string, number, string][] {
  const l = d.stats.instead ?? [], next = new Map(l.map(([n, by]) => [n, by]));
  return l.flatMap(([n, by, used, since]): [string, string, number, string][] => {
    const seen = new Set([n]);
    let end = by;
    while (!seen.has(end) && next.has(end)) { seen.add(end); end = next.get(end)!; }
    return seen.has(end) ? [] : [[n, end, used, end === by && since ? String(since) : '']];
  });
}
type Badge = [label: string, n: number, look: string, href: string, note?: string];
/** What was analyzed and when, what waits, and by its kind what has nothing for TeX to load. */
function analyses(
  d: Data,
  badge: (b: Badge) => string,
  parts: (l: Badge[]) => string,
  run: number,
  open: number,
): string {
  if (!run) return '';
  const last = d.packages.reduce((n, p) => Math.max(n, p.day ?? 0), 0), on = iso(last);
  const when = last
    ? ` <span class="muted">last on <a href="${esc(search_('', [['day', on]], '-needed'))}">${dateText(on)}</a></span>`
    : '';
  const foreign = d.packages.filter(filter(d, [['has', 'foreign']])).length,
    done =
      ([['analyzed', run, 'analyzed'], ['not analyzed yet', open, 'open'], [
        'for a format SaTeX does not read',
        foreign,
        'foreign',
      ]] as const).map(([t, n, k]): Badge => [t, n, hue(['has', k]), search_('', [['has', k]], '-day')]);
  const none = Object.keys(WHATS).map((k): Badge => {
    const chips: Chip[] = [['has', 'unloadable'], ['kind', k]];
    return [WHATS[k][0], d.packages.filter(filter(d, chips)).length, hue(['kind', k]), search_('', chips)];
  });
  const rest = none.some((b) => b[1])
    ? `<div class="tl-sum-top"><h3>No file for any engine</h3></div><div class="tl-badges">${
      none.map(badge).join('')
    }</div>`
    : '';
  return `<div class="tl-sum-top"><h3>Analyzed by SaTeX${when}</h3></div><div class="tl-badges">${
    done.map(badge).join('')
  }</div>${rest}${parts([...done, ...none])}`;
}
function overview(d: Data): View {
  const last = d.years.length - 1, newest = d.years[last], first = d.years[0], sat = d.stats.sat, c = d.ctan, plots: Plots = {}, one = (k: string, v: string | number) => search_('', [[k, String(v)]]);
  // each number counts the rows its link lists
  const count = (...chips: Chip[]) => { const keep = filter(d, chips); return d.packages.filter(keep).length; }, state = (v: string) => [count(['state', v]), hue(['state', v]), one('state', v)] as [number, string, string];
  const whole: [string, number, string, string, string?][] = c ? [[`in TeX Live ${newest}`, ...state('tl')], ['in another package', ...state('part'), 'CTAN lists it, TeX Live ships it inside another package'], ['only on CTAN', ...state('ctan')], ['gone from TeX Live', ...state('was')], ['from repositories', ...state('git')]]
    : [[`in TeX Live ${newest}`, count(['in', String(newest)]), hue(['state', 'tl']), one('in', newest)], ['gone from TeX Live', count(['gone', String(newest)]), hue(['state', 'was']), one('gone', newest)]];
  const badge = ([label, n, kind, href, note]: [string, number, string, string, string?]) => n ? `<a class="tl-tag ${kind}" href="${esc(href)}"${note ? ` title="${esc(note)}"` : ''}><b>${num(n)}</b> ${esc(label)}</a>` : '';
  const run = count(['has', 'analyzed']),
    open = count(['has', 'open']),
    others = (d.dists ?? []).slice(1).map((x) =>
      badge([`in ${x.name}`, count(['ships', x.key]), hue(['ships', x.key]), one('ships', x.key)])
    );
  const total = `<a href="#sort=-needed">${num(d.packages.length)} packages</a>`;
  const head =
    `<section class="tl-sum" aria-label="packages"><div class="tl-sum-top"><h2 class="tl-total">${total}</h2></div>
<div class="tl-badges">${whole.map(badge).join('')}${others.join('')}</div>${
      parts(whole)
    }${analyses(d, badge, parts, run, open)}</section>`;

  const changes = (k: string, name: string, f: (r: Release) => number, sign: string): [string, string, (string | null)[]] => [k, name, d.releases.map((r, i) => i ? `${sign}${num(f(r))}` : null)];
  plots.releases = { t: 'columns', years: d.years, label: 'packages per release', unit: 'packages', parts: PARTS, h: 290, under: [changes('added', 'new', (r) => r.added, '+'), changes('removed', 'removed', (r) => r.removed, '−')], cols: d.releases.map((r, i) => ({ up: i ? [['same', r.total - r.added - r.updated], ['updated', r.updated], ['added', r.added]] : [['same', r.total]], href: link({ y: r.year }), tip: [`${r.year}: ${num(r.total)} packages`, ...(i ? [`${num(r.updated)} updated`, `${num(r.added)} new`, `${num(r.removed)} removed`] : [])].join('\n') })) };
  const wide = [figure('releases', 'Packages in TeX Live', plots.releases, 290, legend(PARTS))], m = d.stats.map;
  // what loads what is known of the packages SaTeX analyzed: of a few it is no picture of all
  const known = (d.stats.answered ?? 0) >= ENOUGH;
  if (known && m?.nodes.length) {
    const group = (n: string) => { const p = d.byName.get(n), t = p?.topics.map((t) => d.topics[t]).filter((t) => !/^tagged-pdf/.test(t)).map(groupOf).find((g) => g[1] !== 'grey'); return t ?? groupOf(''); }, groups = m.nodes.map(group);
    plots.map = { t: 'map', ...m, look: groups.map((g) => g[1]) };
    wide.push(figure('map', 'Core packages and their relations', plots.map, 0, `<span class="tl-key">${[...new Map(groups.map((g) => [g[0], g])).values()].sort((a, b) => Number(a[1] === 'grey') - Number(b[1] === 'grey')).map((g) => `<span class="tl-q tl-circle tl-k-${g[1]}">${esc(g[0])}</span>`).join('')}</span>`));
  }
  const figs: string[] = [];
  // releases side by side stand on the same packages: those run in each of them
  const { loads, changes: moved } = sat?.common ?? {};
  if (moved?.rows?.length && moved.packages >= SOME) {
    const total = (n: string) => moved.rows!.reduce((t, m) => m[0] === n ? t + m[3] + m[4] : t, 0), lost = new Map([...new Set(moved.rows.map((m) => m[0]))].map((n) => [n, total(n)])), uses = (m: Moved) => d.byName.get(m[0])?.needed ?? 0;
    const rows = [...moved.rows].sort((a, b) => lost.get(b[0])! - lost.get(a[0])! || uses(b) - uses(a) || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] - b[1])), sum = (k: 3 | 4 | 5) => rows.reduce((n, m) => n + m[k], 0), all = moved.pairs.filter((b) => b.lost + b.altered + b.grew).map((b): Chip => ['same', `changed-${b.to}`]), pairs = moved.pairs.map((b): [number, number] => [b.from, b.to]), without = d.years.filter((y) => !pairs.flat().includes(y));
    plots.changes = { t: 'moves', years: d.years, pairs, rows };
    figs.push(figure('changes', 'Commands changed between releases', plots.changes, 0, `<span class="tl-key"><span><a href="${esc(search_('', all, '-needed'))}">${num(lost.size)} of ${some(moved.packages, 'package')}</a></span><span class="tl-u-removed">−${num(sum(3))} gone${sum(4) ? `, ${num(sum(4))} with changed arguments` : ''}</span><span class="tl-u-added">+${num(sum(5))} new</span>${without.length ? `<span>not analyzed yet: ${without.join(', ')}</span>` : ''}</span>`));
  }
  const failed = (loads?.names ?? []).filter(([, of]) => Object.values(of).some((v) => Array.isArray(v)));
  if (loads && failed.length >= 3) {
    const why = (of: Record<string, string | [string, string, string?]>) => { const l = Object.keys(of).sort().reverse().map((y) => of[y]).filter((v) => Array.isArray(v)); return l.find((v) => v[2])?.[2] || l.find((v) => v[1])?.[1]?.replace(/^(?:(?:Package|Class) \S+|LaTeX) Error: /, '').replace(/\.? See the .*$/, '') || ''; };
    figs.push(
      `<section class="tl-fig tl-out"><figcaption><h3>Packages with an error in SaTeX</h3></figcaption>
<table><thead><tr><th scope="col"><span class="tl-heard">package</span></th>${
        loads.years.map((y) => `<th scope="col">${y}</th>`).join('')
      }</tr></thead><tbody>${
        failed.slice(0, LINES).map(([name, of]) =>
          `<tr><th scope="row">${to('p', name, esc(name))}${why(of) ? ` <small>${esc(why(of))}</small>` : ''}</th>${
            loads.years.map((y) => {
              const [k, t] = of[y] === undefined
                ? ['ok', 'loads']
                : Array.isArray(of[y])
                ? ['error', 'error']
                : ['', 'cannot be decided'];
              return `<td title="${t}"><svg viewBox="0 0 20 20" aria-hidden="true">${
                sign(10, 10, k)
              }</svg><span class="tl-heard">${t}</span></td>`;
            }).join('')
          }</tr>`
        ).join('')
      }</tbody></table>${
        failed.length > LINES
          ? `<p><a href="${
            esc(search_(
              '',
              loads.years.filter((_, i) => loads.bad[i]).map((y): Chip => ['same', `bad-${y}`]),
              '-needed',
            ))
          }">+ ${num(failed.length - LINES)} more</a></p>`
          : ''
      }</section>`,
    );
  }

  const byUse = (a: Pkg, b: Pkg) => b.needed - a.needed || (a.low < b.low ? -1 : 1), used = (l: Pkg[], look = ''): Item[] => [...l].sort(byUse).slice(0, LINES).map((p) => ({ label: p.name, href: link({ p: p.name }), n: p.needed, look, title: `${p.short}, used by ${some(p.needed, 'package')}` }));
  // tagged PDF: the four answers by packages and by use
  const styles = d.packages.filter((p) => p.where === 0 && p.files.length), kinds = ([['works', 'green', ['tagged-pdf']], ['in part', 'amber', ['tagged-pdf-partially']], ['does not', 'red', ['tagged-pdf-incompatible', 'tagged-pdf-unsupported']]] as [string, string, string[]][]).map(([t, look, keys]) => { const known = keys.filter((k) => d.topics.includes(k)), chips = known.map((k): Chip => ['topic', k]); return { t, look, chips, l: chips.length ? styles.filter(filter(d, chips)) : [] }; });
  if (kinds.some((k) => k.l.length)) {
    const all = [...kinds, { t: 'not checked', look: 'grey', chips: [['has', 'untagged']] as Chip[], l: styles.filter(filter(d, [['has', 'untagged']])) }], uses = all.map((k) => k.l.reduce((s, p) => s + p.needed, 0)), most = [Math.max(...all.map((k) => k.l.length), 1), Math.max(...uses, 1)];
    const bar = (n: number, i: number) => `<i><b style="width:${(100 * n / most[i]).toFixed(1)}%"></b></i><em>${num(n)}</em>`;
    figs.push(`<section class="tl-card tl-two"><h3>Tagged PDF</h3><p class="tl-cols" aria-hidden="true"><span></span><span>packages</span><span>uses</span></p><ol>${all.map((k, i) => `<li class="${mark('square', k.look)}"><a href="${esc(search_('', k.chips, '-needed'))}" aria-label="${esc(`${k.t}: ${some(k.l.length, 'package')}, ${num(uses[i])} uses`)}"><span class="tl-name">${esc(k.t)}</span>${bar(k.l.length, 0)}${bar(uses[i], 1)}</a></li>`).join('')}</ol></section>`);
    const not = all[2];
    if (not.l.length) figs.push(`<div class="tl-column">${figs.pop()}${answer('Most used without tagging support', search_('', not.chips, '-needed'), not.l.length, used(not.l, mark('square', 'red')))}</div>`);
  }
  const dated = d.packages.filter((p) => p.where === 0 && p.year > 1900);
  if (dated.length >= ENOUGH) {
    const from = 2000, n = Array<number>(newest - from + 1).fill(0), without = d.packages.filter((p) => p.where === 0).length - dated.length;
    for (const p of dated) n[Math.max(0, Math.min(p.year, newest) - from)]++;
    plots.dated = { t: 'bars', from, n, label: 'packages by the year of their last version', look: 'updated', h: 450 };
    figs.push(figure('dated', 'Year of the last version', plots.dated, 0, `<span class="tl-key"><a href="${esc(search_('', [['has', 'undated']], '-needed'))}">${num(without)} without a date</a></span>`));
  }
  const packages = d.packages.filter((p) => p.what === 'package' && p.needed && p.files.length), instead = replaced(d);
  const classes = (d.stats.classes ?? []).slice(0, LINES).map(([file, n]): Item => (
    { label: stem(file), href: link({ p: file }), n, title: `${file}, used by ${some(n, 'package')}` }
  ));
  const cards = packages.length > 2 ? [answer('Most used packages', search_('', [['kind', 'package']], '-needed'), null, used(packages))] : [];
  if (known && classes.length > 2) cards.push(answer('Most used classes', search_('', [['kind', 'class']], '-needed'), null, classes));
  if (instead.length > 2) cards.push(answer('Superseded', link({ v: 'superseded' }), instead.length, instead.map(([n, by, k, since]) => ({ label: n, href: link({ p: n }), note: `→ ${by}${since ? ` ${since}` : ''}`, used: k, title: `${n}, superseded by ${by}${since ? ` since ${since}` : ''}, used by ${some(k, 'package')}` }))));
  const what = Object.keys(WHATS).map((k) => ({ label: WHATS[k][0], href: one('kind', k), n: count(['kind', k]), look: hue(['kind', k]) })).filter((i) => i.n);
  const [releases, ...map] = wide, kinds_ = what.length > 1 ? [answer('Kinds (a bundle counts in several)', '', null, what)] : [];
  // the map is as high as both of the others
  const large = map.length ? [`<div class="tl-column">${releases}${kinds_.join('')}</div>`, ...map] : [releases, ...kinds_];
  return { plots, html: `${head}<div class="tl-figs tl-large">${large.join('')}</div><div class="tl-figs tl-lists" data-tile="lists">${[...figs, ...cards].join('')}</div>` };
}

/** How many of `n` cards stand in each row of at most `most`: all rows full, none with one card where that can be. */
function shares(n: number, most: number, even = false): number[] {
  const c = even ? Array.from({ length: most }, (_, i) => most - i).find((k) => n % k === 0)! : n % most && most > 3 && n % (most - 1) === 0 ? most - 1 : most, row = Array<number>(Math.floor(n / c)).fill(c), rest = n % c;
  if (rest === 1 && c > 2 && row.length) row.splice(-1, 1, Math.ceil((c + 1) / 2), Math.floor((c + 1) / 2)); else if (rest) row.push(rest);
  return row;
}

/** Text with `code` in backticks. */
/** `=` around code is a manual's own sign for it: gone from the text where one opens a piece and all pair up. */
/** A text that documents: no comment on the code, no unread markup, no error's words. */
const sound = (t = '') => /^(?:[[{<]\S*$|\^\^|[%*]|-|From File:|Takes \w+ arguments? and keeps |A command that can be used only in the preamble |Package \S+ |no \S+ option)|\\NEW|~?\\(?:scs|cs|cmd)\b|\*?v\d+\.\d+ |[\w`\\]@\w|\\\w+"\w|[?:]$|\$Id/.test(t) ? '' : t;
/** Code in pieces with only `⟨a placeholder⟩` between them is one piece. */
function joined(t: string): string {
  // satex reads the marks between two pieces as a quote
  const l = t.replaceAll('“\\', '\\').split('`');
  return l.map((x, i) =>
    i === 0
      ? x
      : (i % 2 === 0 && i < l.length - 1 && /^⟨[^⟩]*⟩$/.test(x)) || (i % 2 && i > 1 && /^⟨[^⟩]*⟩$/.test(l[i - 1]))
      ? x
      : `\`${x}`
  ).join('');
}
const prose = (t: string) => {
  const l = joined(t).split(/`([^`]+)`/),
    plain = l.filter((_, i) => i % 2 === 0),
    n = plain.join('').split('=').length - 1,
    signs = n > 0 && n % 2 === 0 && plain.slice(0, -1).some((x) => /(^|[\s(])=$/.test(x));
  return l.map((x, i) => i % 2 ? `<code>${esc(x)}</code>` : esc(signs ? x.replaceAll('=', '').replace(/ {2,}/g, ' ') : x)).join('');
};
const crumbs = (...l: [string, string?][]) => `<nav class="tl-crumbs" aria-label="breadcrumbs"><a href="#">Database</a>${l.map(([t, h]) => ` <span aria-hidden="true">›</span> ${h ? `<a href="${esc(h)}">${esc(t)}</a>` : `<span aria-current="page">${esc(t)}</span>`}`).join('')}</nav>`;

function release(d: Data, year: number, open: string): View {
  const i = d.years.indexOf(year);
  if (i < 0) return { html: `${crumbs(['No such release'])}<p>No release ${esc(year)}.</p>` };
  const r = d.releases[i], b = d.stats.sat?.broken?.find((x) => x.to === year && x.packages >= ENOUGH);
  const unrun = d.stats.sat?.years?.[year] === 'list'
    ? `<p class="muted">SaTeX has not analyzed this release yet.</p>\n`
    : '';
  const nav = [i > 0 ? `<a href="${link({ y: d.years[i - 1] })}">← ${d.years[i - 1]}</a>` : '', i < d.years.length - 1 ? `<a href="${link({ y: d.years[i + 1] })}">${d.years[i + 1]} →</a>` : ''].join(' ');
  const lists = i ? CHANGES.map((c) => { const l = changed(d, i, c); return `<details class="tl-sec" data-c="${c}"${open === c || (!open && c === 'added') ? ' open' : ''}><summary><h3>${c}</h3> <span class="tl-n">${num(l.length)}</span></summary>${names(l.map((p) => p.name))}</details>`; }).join('') : `<p class="muted">The oldest release here, nothing to compare with.</p>`;
  return { title: `TeX Live ${r.year}`, html: `${crumbs([`TeX Live ${r.year}`])}<div class="tl-head"><h2>TeX Live ${r.year}</h2><span class="tl-step">${nav}</span></div>
${unrun}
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
  return use.replace(/⟨⟨([^⟨⟩]*)⟩⟩/g, '⟨$1⟩').replace(/⟨([^⟨⟩]*)⟩/g, (all, what: string) => {
    n++;
    return what === 'definition body' ? `⟨arg${n}⟩` : all;
  });
}
/** A command as it is called: its name and its arguments, typeset. Null where the arguments are not known. */
function call(c: Cmd, asked = '', year = 0): string | null {
  const name = shownName(idOf(c)), use = (year && c.was?.toSorted((a, b) => a[0] - b[0]).find((w) => w[0] >= year)?.[1]) || c.use;
  return use?.startsWith(name) ? `<b>${marked(name, asked)}</b>${esc(arguments_(use.slice(name.length)))}` : null;
}
/** What a command gives. */
const scope = (c: Cmd) => `${c.k === 'function' ? tag('function', 'fx') : ''}${c.gives ? tag(`gives ${c.gives}`, 'ok') : ''}`;

function command(c: Cmd, s: Sat, p: Pkg, on: string): string {
  const id = idOf(c), name = shownName(id), chips: string[] = [];
  for (const [year, t] of Object.entries(s.tls ?? {}).sort((a, b) => Number(b[0]) - Number(a[0]))) {
    if (t.new?.includes(c.n)) chips.push(tag(`new in ${t.to ?? s.tl ?? ''}`, 'ok', `not in ${year}`));
    const sig = t.sig?.find((x) => x[0] === c.n);
    if (sig) chips.push(tag(`changed in ${t.to ?? s.tl ?? ''}`, 'warn', `${sig[1] || 'no arguments'} before, ${sig[2] || 'no arguments'} now`));
  }
  if (c.k && c.k !== 'macro' && c.k !== 'environment' && c.k !== 'function') chips.push(tag(KIND[c.k] ?? c.k, 'fx'));
  for (const [until, use] of c.was ?? []) if (use !== c.use) chips.push(tag(`until ${until}: ${use}`, 'muted'));
  if (scope(c)) chips.push(scope(c));
  if (c.maybe) chips.push(tag('not always defined', 'muted', 'defined on some paths only'));
  for (const f of c.fx ?? []) { const [t, ...more] = Array.isArray(f) ? f : [f]; chips.push(tag(String(t), 'fx', more.join(' '))); }
  const at = c.f !== undefined && s.files?.[c.f] ? `${s.files[c.f]}${c.l ? `:${c.l}` : ''}` : '';
  const sig = `<a class="tl-sig" href="${esc(link({ p: p.page ?? p.name, c: id }))}"${at ? ` title="${esc(at)}"` : ''}>${
    call(c) ?? `<b>${esc(name)}</b>`
  }</a>`;
  return `<div id="${esc(cmdId(id))}">${sig}${
    chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''
  }</div>`;
}
/** Commands in their order, those the manual describes with the same text as one, with that text once. */
function commandList(list: Cmd[], s: Sat, p: Pkg, on: string): string {
  const entry = (l: Cmd[]) => {
    const doc = sound(l[0].doc), here = l.some((c) => idOf(c) === on);
    return `<li class="tl-cmd${here ? ' tl-on' : ''}">${l.map((c) => command(c, s, p, on)).join('')}${
      doc ? `<p>${prose(doc)}</p>` : ''
    }</li>`;
  };
  return [...Map.groupBy(list, (c) => sound(c.doc) || idOf(c)).values()].map(entry).join('');
}
/** One command of the search: a line for each way to call it, with the packages it holds for. Those not analyzed follow the last one: how they call it is not known. */
function line(g: Group, x: Extra, all = false, asked = '', one = false): string {
  const seen = (p: Pkg) => x.sigs?.get(p.name)?.get(g.name), ways = [...Map.groupBy(g.by, (p) => { const c = seen(p); return c ? call(c, asked, x.year) ?? '' : ''; })].sort((a, b) => Number(!a[0]) - Number(!b[0]));
  const of = (p: Pkg) => {
    const note = g.notes?.get(p);
    return `<a href="${esc(link({ p: p.name, c: g.name }))}">${esc(p.name)}</a>${
      note ? ` <span class="muted">(${note})</span>` : ''
    }`;
  };
  const by = (l: Pkg[]) => {
    const most = all ? l.length : 6, rest = l.length - most;
    return `${l.slice(0, most).map(of).join(' ')}${rest > 0 ? ` <button type="button" data-by="${esc(g.name)}" aria-label="show ${num(rest)} more packages">+${num(rest)}</button>` : ''}`;
  };
  const other = ways.length > 1 && !ways.at(-1)![0] ? ways.pop()![1] : [];
  return ways.map(([sig, l], i) => {
    const c = seen(l[0]), also = i === ways.length - 1 && other.length ? ` <span class="muted">also in</span> ${by(other)}` : '';
    return `<div><span class="tl-how"><a class="tl-sig" href="${esc(link({ p: l[0].name, c: g.name }))}">${sig || `<b>${marked(shownName(g.name), asked)}</b>`}</a>${c ? scope(c) : ''}</span>${one ? '' : `<span class="tl-by">${by(l)}${also}</span>${g.by.length === 1 ? `<span class="tl-what1">${esc(l[0].short)}</span>` : ''}`}</div>`;
  }).join('');
}
/** The packages of a command whose signatures are still to be read, the most used first. */
const unread = (g: Group, x: Extra, all = false) => g.by.filter((p) => p.cmds !== null).slice(0, all ? undefined : 12).filter((p) => !x.sigs?.has(p.name));
const lines = (l: Group[], x: Extra, asked = '', one = false) => l.map((g) => `<li${unread(g, x).length ? ` data-sig="${esc(g.name)}"` : ''}>${line(g, x, false, asked, one)}</li>`).join('');
const sec = (id: string, title: string, n: number | string | null, body: string, open = true, mark = '') => `<details class="tl-sec" id="s-${id}"${open ? ' open' : ''}><summary><h3>${esc(title)}</h3>${mark}${n === null ? '' : ` <span class="tl-n">${typeof n === 'string' ? n : num(n)}</span>`}</summary>${body}</details>`;
const WIP = 'Work in progress: what options do together can still be wrong.';
const copy = (text: string) => `<span class="tl-cp">${code(text)}<button type="button" class="tl-copy" data-copy="${esc(text)}" title="Copy" aria-label="copy ${esc(text)}"><svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5"/></svg></button></span>`;

/** Whether CTAN has a page of it, which its catalogue then has a key for. */
const onCtan = (p: Pkg, x: Detail | null) => !!x?.key || !!x?.ctan || p.where === 1 || p.where === 3;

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
  const key = x?.catalogue ?? x?.key ?? p.name, on = onCtan(p, x);
  if (p.where < 4) list.push(cell('CTAN', on || !x ? `https://ctan.org/pkg/${encodeURIComponent(key)}` : '', !on && x ? 'not included' : x && !x.ctan && p.where !== 3 ? 'listed' : 'included', on || !x ? 'green' : 'grey',  x?.ctan ? `</div><div><a class="tl-dist-at" href="${esc(`https://ctan.org/tex-archive${encodeURI(x.ctan)}`)}" rel="noopener">${esc(x.ctan)}</a>` : ''));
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
  return sec(
    'files',
    'Files',
    x.treeAll ?? tree.length,
    body + ((x.treeAll ?? 0) > tree.length
      ? `<p class="muted">${num(tree.length)} of ${
        num(x.treeAll!)
      } files shown. <button type="button" class="button ghost small tl-all">Show all</button></p>`
      : ''),
  );
}

/** The package a style, class or other file belongs to, with the name asked for. */
function holder(d: Data, name: string): Part | null {
  const q = name.trim().toLowerCase(), named = d.byName.get(name) ?? d.packages.find((p) => p.low === q);
  if (named && named.where !== 1) return { p: named, file: '' };
  const slash = name.lastIndexOf('/'), bundle = d.byName.get(name.slice(0, slash)), file = name.slice(slash + 1);
  if (bundle?.files.includes(file)) return { p: bundle, file };
  // the file a package is named after has the page of the package
  const part = d.byFile.get(q)?.[0];
  if (part) return mainFile(part.p) === part.file ? { p: part.p, file: '' } : part;
  return named ? { p: named, file: '' } : null;
}

/** What the page of one file shows of its package: what is known of this file alone. */
function narrowed(d: Data, { p, file }: Part, x: Detail | null, s: Sat | null | undefined): [Pkg, Detail | null, Sat | null | undefined] {
  const own = s?.own?.[file], place = Object.keys(s?.own ?? {}).indexOf(file), users = own?.users ?? [];
  const lint = s?.lint?.filter((finding) => finding[2] === file);
  const mine = (cmds?: Cmd[]) => cmds?.filter((c) => c.o?.includes(place));
  const page = addressOf(d, { p, file });
  const part: Pkg = { ...p, page, files: [file], topics: [], needed: users.length, finds: lint?.length ?? null };
  const detail: Detail | null = x && {
    ...x,
    short: own?.ident ?? x.short,
    v: d.years.map((year) => own?.versions?.[year] ?? null),
    d: undefined,
    fc: undefined,
    ch: undefined,
    needed: users,
    uses: [],
    when: undefined,
    engines: own?.engines,
    tree: x.tree?.filter(([path]) => path.endsWith(`/${file}`)),
    treeAll: undefined,
    s: undefined,
  };
  const sat = s && {
    main: file,
    ident: own?.ident,
    cmds: mine(s.cmds),
    changed: Array.isArray(s.changed) ? mine(s.changed) : s.changed,
    modeled: s.modeled?.includes(file) ? [file] : undefined,
    loads: own?.loads,
    works: own?.works,
    ran: own?.ran,
    tls: own?.tls,
    analyzed: s.analyzed,
    unchecked: s.unchecked,
    lint,
  };
  return [part, detail, sat];
}

/** What comes nearest to a name nothing has: its beginning, as long as something fits. */
function nearest(d: Data, name: string, x: Extra): string {
  let q = name.trim();
  while (q.length > 3 && !search(d, q, [], x).length) q = q.slice(0, -1);
  return q;
}

/** A text that ends in one character, that character made visible. */
const seen_ = (t: string) => t.replace(/ ([\p{C}\p{Z}\p{M}])$/u, (_, c: string) => ` ${{ ' ': 'space', '\t': 'tab' }[c] ?? (/\p{M}/u.test(c) ? `◌${c}` : `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`)}`);

/** What became of a file in an engine, as scripts/pkgdb/schema.py names it, and `ask` where it was not loaded in it. */
type Answer = 'ok' | 'fails' | 'error' | 'open' | 'ask';
const ANSWERS: Record<Answer, { look: 'ok' | 'bad' | 'no' | 'ask'; text: string; with: string }> = {
  ok: { look: 'ok', text: 'loads', with: 'loads with' },
  fails: { look: 'bad', text: 'raises an error', with: 'raises an error with' },
  error: { look: 'no', text: 'raises an error', with: 'raises an error with' },
  open: { look: 'ask', text: 'cannot be decided', with: 'cannot be decided with' },
  ask: { look: 'ask', text: 'not checked', with: 'not checked with' },
};
/** The answer of a state `ANSWER` or `ANSWER: MESSAGE`, and the error or what SaTeX could not follow. */
function answered(state = 'ask'): { answer: Answer; words: string } {
  const at = state.indexOf(': ');
  const words = at < 0 ? '' : state.slice(at + 2).replace(/\s+/g, ' ').trim();
  return { answer: (at < 0 ? state : state.slice(0, at)) as Answer, words };
}
/** The engines the package was loaded in, and the errors of those that do not load it. */
function engineRow(d: Data, p: Pkg, x: Detail): string {
  const states = x.engines ?? {};
  const runs = (d.engines ?? []).flatMap(([, l]) => l).filter((e) => e in states)
    .map((e) => ({ name: engine_(e), ...answered(states[e]) }));
  if (!runs.length) return '';
  const badge = (run: typeof runs[number]) => {
    const { look, text } = ANSWERS[run.answer];
    return `<li class="tl-e-${look}"><b>${run.name}</b> <span>${text}</span></li>`;
  };
  const said = [...Map.groupBy(runs.filter((run) => run.words), (run) => run.words)];
  const quotes = said.map(([words, of]) =>
    `<p class="tl-open">${of.map((run) => run.name).join(', ')}: <q>${esc(words)}</q></p>`
  );
  return `<ul class="tl-engines" aria-label="engines">${runs.map(badge).join('')}</ul>${
    quotes.join('')
  }`;
}
/** When the package was analyzed, with which SaTeX, and which version of it. */
function origin(d: Data, p: Pkg, x: Detail, s: Sat | null | undefined): string {
  const a = s?.analyzed;
  if (s === undefined || (!a && !p.loads)) return '';
  if (!s && p.cmds !== null) return `<p class="tl-when">The analysis could not be loaded. ${AGAIN}</p>`;
  const facts = a ? analysis(p, a) : [missing_(d, p, x)];
  const older = a?.now ? ` <b>An older version than the one shipped now: revision ${a.rev}, now ${a.now}.</b>` : '';
  const why = a?.why ? `not complete: ${a.why}` : '';
  const open = (s?.unchecked ?? []).map((what) => what === 'signatures' ? 'arguments' : what).join(' and ');
  const line = [...facts, why, open && `${open} not checked`].filter(Boolean).map(esc).join(' · ');
  return line ? `<p class="tl-when">${line}${older}</p>` : '';
}
/** Why SaTeX says nothing of a package, "" where nothing is missing. */
function missing_(d: Data, p: Pkg, x: Detail): string {
  if (p.cmds !== null || p.where === 1) return '';
  if (x.open) return `Not analyzed: ${x.open}`;
  if (!waits(d, p)) return 'SaTeX does not read its format';
  return 'SaTeX has not analyzed this package yet.';
}
function analysis(p: Pkg, a: Analyzed): string[] {
  const day = a.day ? ` on ${dateText(iso(a.day))}` : '';
  const release = typeof a.of === 'number' ? `TeX Live ${a.of}` : a.of ?? '';
  const from = p.where === 3 ? ['CTAN', release].filter(Boolean).join(', ') : release;
  const version = [a.version && `version ${a.version}`, from && `from ${from}`].filter(Boolean).join(' ');
  return [`Analyzed${day}${a.by ? ` with SaTeX ${a.by}` : ''}${day ? '' : ', day not recorded'}`, version];
}

/** The options and keys as a tree: a family with its keys, a key with its values. */
function keyTree(s: Sat, own: string[], most: number): { n: number; html: string; more: boolean } {
  const strip = (n: string) => n.replace(/^\//, ''), last = (n: string) => n.slice(n.lastIndexOf('/') + 1), up = (n: string) => n.slice(0, Math.max(0, n.lastIndexOf('/')));
  const all = new Map<string, Key>();
  // those of other families are left out
  const foreign = /^(?:errors|handlers|(?:pgf|tikz)(?:\/|$))/, given = (s.keys ?? []).filter((k) => !foreign.test(strip(k.n)) || own.some((o) => strip(k.n).startsWith(`${o}/`)));
  for (const k of given) if (!k.n.includes('@')) { const n = k.kind ? strip(k.n) : k.n; if (!all.has(n)) all.set(n, { ...k, n }); }
  // `border/dashed` below the choice `border` is one of its values
  for (const [n, k] of [...all]) { const o = all.get(up(n)); if (o && (o.type === 'choice' || o.kind === 'choice') && (k.type === 'flag' || !k.type)) { (o.choices ??= []).includes(last(n)) || o.choices.push(last(n)); all.delete(n); } }
  const name = (f: string) => { const o = own.find((x) => f === x || f.startsWith(`${x}/`)); return o === undefined ? f : f.slice(o.length + 1); };
  const by = [...Map.groupBy(all.values(), (k) => name(up(k.n)))].sort((a, b) => Number(!!a[0]) - Number(!!b[0]) || b[1].length - a[1].length);
  let left = most;
  const row = (k: Key) => {
    const n = last(k.n), vals = k.choices?.length ? k.choices : k.type === 'bool' ? ['true', 'false'] : null, type = vals ? vals.slice(0, 12).map(esc).join(' <i>|</i> ') + (vals.length > 12 ? ' <i>…</i>' : '') : k.type === 'flag' || !k.type || k.type === 'choice' ? '' : `⟨${esc(k.type)}⟩`;
    const chips = [typeof k.default === 'string' && k.default && !(k.type === 'bool' && k.default === 'true') ? tag(`default: ${k.default}`, 'fx', 'its value when written without one') : '', k.default === 1 ? tag('on', 'ok', 'set without being asked for') : '', k.initial ? tag(`initial: ${k.initial}`, 'fx') : '', ...(k.needs ?? []).map((o) => tag(`needs ${o}`, 'fx')), ...(k.not ?? []).map((o) => tag(`not with ${o}`, 'warn')), ...[k.loads ?? []].flat().map((o) => `<a class="tl-tag tl-fx" href="${esc(link({ p: String(o) }))}">loads ${esc(o)}</a>`)].filter(Boolean);
    return `<li class="tl-cmd"><code><b>${n === '*' ? 'any other' : esc(n)}</b>${type ? ` = ${type}` : ''}</code>${chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''}${k.doc ? `<p>${prose(k.doc)}</p>` : ''}</li>`;
  };
  const html = by.map(([f, l]) => { const part = l.slice(0, Math.max(0, left)); left -= part.length; const list = `<ul class="tl-cmds tl-keys">${part.map(row).join('')}</ul>`; return !part.length ? '' : by.length === 1 || !f ? list : `<details class="tl-family"><summary>${code(f)} <span class="tl-n">${num(l.length)}</span></summary>${list}</details>`; }).join('');
  return { n: all.size, html, more: all.size > most };
}

/** What two packages both define, by package. What the second does where that was compared; only another meaning is a finding. */
const HOW: Record<string, [string, string]> = { same: ['the same', 'ok'], wraps: ['one loads the other', 'muted'], differs: ['another meaning', 'warn'] };
function shared(d: Data, l: Issue[]): string {
  const of = (i: Issue) => { const m = /^(\S.*?) is also defined by (.+)$/.exec(i.t ?? ''); return (i.other ? [i.other] : m?.[2].split(/, | and /) ?? ['']).map((other) => ({ ...i, n: i.n ?? m?.[1] ?? i.t ?? '', other })); }, by = [...Map.groupBy(l.flatMap(of), (i) => `${i.other}\n${i.how ?? ''}`)].sort((a, b) => (d.byName.get(b[1][0].other)?.needed ?? 0) - (d.byName.get(a[1][0].other)?.needed ?? 0));
  return `<ul class="tl-plain tl-shared">${by.map(([, m]) => { const { other, how, file, after, before } = m[0], [says, look] = HOW[how ?? ''] ?? ['not compared yet', 'muted']; return `<li>${d.byName.has(other) ? to('p', other, esc(other)) : esc(other)}${file ? ` ${code(file)}` : ''} ${tag(says, look)} ${m.slice(0, 12).map((i) => code(shownName(i.n))).join(' ')}${m.length > 12 ? ` and ${num(m.length - 12)} more` : ''}${after || before ? ` <span class="muted">${esc([after && `loaded after: ${after}`, before && `loaded before: ${before}`].filter(Boolean).join(', '))}</span>` : ''}</li>`; }).join('')}</ul>`;
}

/** A text whose empty lines part paragraphs and whose lines with `- ` are the items of a list. */
function described(text: string): string {
  let html = '', list = false;
  for (const line of text.split(/\n+/)) {
    const item = line.startsWith('- ');
    if (item !== list) html += item ? '<ul>' : '</ul>';
    html += item ? `<li>${esc(line.slice(2))}</li>` : `<p>${esc(line)}</p>`;
    list = item;
  }
  return list ? `${html}</ul>` : html;
}

/** The documentation, right below the name: the manual, what the package is for, and commands it documents. */
function guide(p: Pkg, x: Detail, s: Sat | null | undefined, long: string, at: string, manual?: [string, string]): string {
  const docs = x.docs ?? [], others = docs.filter((f) => f !== manual), url = (f: string) => f.endsWith('.pdf') ? DOC(f) : at ? `${at}/${encodeURI(f)}` : '', short = (f: string) => f.slice(f.lastIndexOf('/') + 1);
  const books = others.map(([f, t]) => `<li>${url(f) ? out(url(f), t && t.length < 60 ? t : short(f)) : esc(short(f))}</li>`), said = long.toLowerCase();
  const told = byTold(x);
  // half a sentence is mostly a note in the code
  const text = (c: Cmd) => /^[a-z]/.test(c.doc ?? '') ? '' : sound(c.doc);
  const good = (s?.cmds ?? []).filter((c) => !c.int && (told.has(c.n) || (text(c).length > 25 && !/ -- |^The printed value of/.test(c.doc!))) && !/[@_:]/.test(c.n) && call(c)), score = (c: Cmd) => -1000 * (told.get(c.n) ?? 0) - 400 * Math.log2(1 + (c.u ?? 0)) + (c.man ? 0 : 200) + (said.includes(c.n.toLowerCase()) ? 0 : 100) + (c.n.toLowerCase().includes(p.key.slice(0, 5)) ? 0 : 20) + Math.min(c.n.length, 19);
  const first = good.sort((a, b) => score(a) - score(b)).slice(0, 6);
  if (!manual && !long && !first.length && !books.length) return '';
  const book = `<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 2.5h7a2 2 0 0 1 2 2v9H5a2 2 0 0 1-2-2zM3 11.5a2 2 0 0 1 2-2h7"/></svg>`;
  const sig = (c: Cmd) => `<a class="tl-sig" href="${esc(link({ p: p.page ?? p.name, c: idOf(c) }))}">${call(c)}</a>`;
  const shownFirst = (l: Cmd[]) =>
    `<li>${l.map(sig).join('<br>')}${text(l[0]) ? `<p>${prose(text(l[0]))}</p>` : ''}</li>`;
  return `<section class="tl-guide" id="s-docs" aria-label="documentation"><div>${
    manual
      ? `<a class="tl-manual" href="${esc(DOC(manual[0]))}" rel="noopener">${book}<span><b>${
        esc(manual[1] || `Manual of ${p.name}`)
      }</b><small>${esc(short(manual[0]))}</small></span></a>`
      : ''
  }${long ? `<div class="tl-long">${described(long)}</div>` : ''}${
    books.length
      ? `<ul class="tl-books">${books.slice(0, 6).join('')}</ul>${
        books.length > 6
          ? `<details class="tl-family"><summary>${
            num(books.length - 6)
          } more documents</summary><ul class="tl-books">${books.slice(6).join('')}</ul></details>`
          : ''
      }`
      : ''
  }</div>${
    first.length
      ? `<ul class="tl-plain tl-first">${
        [...Map.groupBy(first, (c) => text(c) || idOf(c)).values()].map(shownFirst).join('')
      }</ul>`
      : ''
  }</section>`;
}

/** The sentence of CTAN's description that names what replaces a package. */
const SAYS = /[^.]*\b(?:supersed|deprecat|obsolete|replaced)[^.]*\./i;

/** A package's page. `x` is null while its facts are on the way, `s` undefined while the analysis is. */
/** What a file is and the way to its package. */
const partOf = (p: Pkg, file: string) =>
  `${tag(called(file))}<span class="tl-tag">part of ${to('p', p.name, esc(p.name))}</span>`;

/** The classes and packages of a bundle, each with a page of its own. */
function partsShown(d: Data, p: Pkg, s: Sat | null | undefined): string {
  const files = Object.keys(s?.own ?? {});
  if (files.length < 2) return '';
  const item = (file: string) => `<li><a href="${esc(link({ p: addressOf(d, { p, file }) }))}">${esc(stem(file))}</a></li>`;
  const list = (end: string, title: string) => {
    const of = files.filter((file) => file.endsWith(end));
    return of.length ? `<h4>${title}</h4><ul class="tl-names">${of.map(item).join('')}</ul>` : '';
  };
  return sec('parts', 'Classes and packages', files.length, list('.cls', 'Classes') + list('.sty', 'Packages'), files.length <= 60);
}

function pkg(d: Data, p: Pkg, x: Detail | null, s: Sat | null | undefined = null, long = '', on = '', all = false, file = ''): View {
  if (file) [p, x, s] = narrowed(d, { p, file }, x, s);
  const last = d.years.length - 1, newest = d.years[last], plots: Plots = {}, sections: string[] = [];
  const as = file ? stem(file) : '', main = file || (s?.main ?? mainFile(p));
  const load = main?.endsWith('.sty') ? `\\usepackage{${stem(main)}}` : main?.endsWith('.cls') ? `\\documentclass{${stem(main)}}` : '';
  const badge = file ? partOf(p, file) : `${
    tag(
      p.where === 1 && x?.in
        ? `part of ${x.in}`
        : p.where === 2 && x?.until
        ? `was in TeX Live until ${x.until}`
        : stateText(d, p),
      hue(['state', STATES[p.where]]),
    )
  }${
    p.cmds !== null || p.where === 1 || p.loads
      ? ''
      : tag(WHATS[p.what]?.[0] ?? p.what, hue(['kind', p.what]))
  }`;
  const top = `${crumbs(...(on || as ? [[p.name, link({ p: p.name })], [on ? shownName(on) : as]] : [[p.name]]) as [string, string?][])}
<div class="tl-head"><h2 tabindex="-1">${esc(as || p.name)}</h2>${badge}</div><p class="tl-short">${esc(x?.short ?? p.short)}</p>${load ? `<p class="tl-load">${copy(load)}</p>` : ''}`;
  if (!x) return { title: as ? `${as}, in ${p.name}` : p.name, html: `${top}${dists(d, p, null)}` };

  const version = [...x.v ?? []].reverse().find((v) => v) ?? x.at?.version ?? '', goes: [string, string][] = [], at = x.ctan ? `https://ctan.org/tex-archive${encodeURI(x.ctan)}` : '', go = (url: string, label: string) => { if (/^https?:/.test(url)) goes.push([url, label]); };
  const docs = x.docs ?? [], manual = file ? undefined : docs.find(([f, t]) => f.endsWith('.pdf') && /\b(?:manual|documentation|guide)\b/i.test(t ?? '') && !/^(?:source|code)/i.test(t)) ?? docs.find(([f]) => f === x.manual) ?? docs.find(([f]) => stem(f).toLowerCase() === p.low && f.endsWith('.pdf')), readme = x.readme ?? docs.find(([f]) => /^readme/i.test(f.slice(f.lastIndexOf('/') + 1)))?.[0];
  if (readme) go(/^https?:/.test(readme) ? readme : at && `${at}/${encodeURI(readme)}`, 'README');
  if (p.where < 4 && onCtan(p, x)) go(`https://ctan.org/pkg/${encodeURIComponent(x.catalogue ?? x.key ?? p.name)}`, 'CTAN');
  const same = (url: string) => url.replace(/^https?:\/\/(www\.)?/, '').replace(/(\.git)?\/?$/, '').toLowerCase(), seen = new Set<string>(), LABEL: Record<string, string> = { bugs: 'Issues', home: 'Home page', repository: 'Repository', development: 'Development', support: 'Support', announce: 'News' };
  for (const [k, url] of [['repository', x.url ?? ''], ...Object.entries(x.contact ?? {})]) if (url && !seen.has(same(url))) { seen.add(same(url)); go(url, k === 'home' && /git(hub|lab)|codeberg|bitbucket/.test(url) ? 'Repository' : LABEL[k] ?? k); }
  const links = named_(goes).map(([url, label]) => `<a class="tl-go" href="${esc(url)}" rel="noopener">${esc(label)}</a>`);

  const facts: string[] = [], fact = (k: string, v: string, wide = false) => { if (v) facts.push(`<div${wide ? ' class="tl-wide"' : ''}><dt>${esc(k)}</dt><dd>${v}</dd></div>`); }, newestOf = (v?: (number | null)[]) => [...v ?? []].reverse().find((n) => n !== null) ?? null;
  const dated = x.d?.[last] || x.at?.date || '', size = newestOf(x.s);
  fact('Version', version ? `${esc(version)}${dated ? ` <span class="muted tl-date">${esc(dated)}</span>` : ''}` : '');
  const author = ([name, active]: [string, number]) =>
    `<a href="${esc(search_('', [['by', name]]))}"${active ? '' : ' title="no longer active on CTAN"'}>${
      esc(name)
    }</a>`;
  fact(x.authors?.length === 1 ? 'Author' : 'Authors', (x.authors ?? []).map(author).join(', '));
  fact('First release', esc(x.since ?? ''));
  fact('License', p.licenses.map((l) => `<a href="${esc(search_('', [['license', d.licenses[l]]]))}">${esc(d.licenses[l])}</a>`).join(', '));
  fact('Download', size ? esc(bytes(size)) : '');
  fact('See also', (x.also ?? '').split(/[\s,]+/).filter(Boolean).map((n) => d.byName.has(n) ? to('p', n, esc(n)) : esc(n)).join(', '));
  if (s?.shell) fact('Needs', '<code>-shell-escape</code>');
  // a list that has not looked at it says less than CTAN's topic
  if (s?.tagging && !(/^un/.test(s.tagging) && p.topics.some((t) => /^tagged-pdf/.test(d.topics[t])))) fact('Tagged PDF', `<a class="tl-tag ${hue(['tagging', s.tagging])}" href="${esc(search_('', [['tagging', s.tagging]]))}">${esc(s.tagging)}</a>`);

  const engines = s?.only ? [s.only] : s?.runsin ?? [], topics = p.topics.filter((t) => { const n = d.topics[t]; return !(/^tagged-pdf/.test(n) && s?.tagging && !/^un/.test(s.tagging)) && !(n === 'luatex' && engines.includes('lualatex')) && !(n === 'xetex' && engines.includes('xelatex')); });
  if (topics.length) fact('Topics', `<span class="tl-badges">${topics.map((t) => `<a class="tl-tag ${hue(['topic', d.topics[t]])}" href="${esc(search_('', [['topic', d.topics[t]]]))}" title="${esc(groupOf(d.topics[t])[0])}">${esc(topicName(d, d.topics[t]))}</a>`).join('')}</span>`, true);
  // the releases as one picture
  let story = '';
  if (p.present) {
    const at = d.years.map((_, i) => has(p, i) ? { version: x.v?.[i] ?? '', date: x.d?.[i] ?? '', first: i === 0, changed: !has(p, i - 1) || (x.v?.[i] ? x.v[i] !== x.v[i - 1] : (p.updated >> i & 1) === 1), tip: '' } : null);
    at.forEach((a, i) => { if (a?.changed) { let to = i; while (at[to + 1] && !at[to + 1]!.changed) to++; a.date ||= at.slice(i, to + 1).find((k) => k?.date)?.date ?? ''; a.tip = `${d.years[i]}${to > i ? ` to ${d.years[to]}` : ''}: ${a.version ? `version ${a.version}` : a.date ? `version of ${a.date}` : 'updated'}${a.version && a.date ? `, of ${a.date}` : ''}`; } });
    const between = d.years.map((y) => Object.entries(s?.tls ?? {}).find(([k, t]) => Number(k) && (t.to ?? newest) === y)), n = (l?: unknown[]) => l?.length ?? 0;
    plots.life = { t: 'life', href: p.name, years: d.years, at, came: between.map((b) => b ? n(b[1].new) : null), went: between.map((b) => b ? n(b[1].gone) : null), from: between.map((b, i) => b ? Math.max(0, d.years.indexOf(Number(b[0]))) : i - 1), tips: between.map((b, i) => b ? `${b[0]} to ${d.years[i]}: ${some(n(b[1].new), 'new command')}, ${num(n(b[1].gone))} gone, ${num(n(b[1].sig))} changed` : ''), works: d.years.map((y) => s?.works?.[y] ?? (s?.ran?.some((r) => Number(r) === y) ? '' : null)) };
    story = figure('life', `${as || p.name} in TeX Live`, plots.life, 0);
  }
  // what it loads and who uses it: a graph of the most used, and all of them as lists
  const by = (l: string[]) => [...new Set(l)].filter((n) => n !== p.name).sort((a, b) => (d.byName.get(b)?.needed ?? 0) - (d.byName.get(a)?.needed ?? 0)), kinds = new Map((s?.loads ?? []).map(([kind, n, , date, , found]) => [String(n), { kind: kind && kind !== 'package' ? kind : '', date: date ?? '', missing: found === 'missing' }]));
  const loads = by(kinds.size ? [...kinds.keys(), ...Object.keys(s?.when ?? x.when ?? {})] : x.uses ?? x.deps ?? []), needs = by(x.needed ?? []), many = Math.max(p.needed, needs.length), when = s?.when ?? x.when ?? {}, cond = loads.filter((n) => n in when);
  loads.sort((a, b) => Number(a in when) - Number(b in when));
  const weigh = (n: string): [number, string] => { const q = d.byName.get(n); return [q?.needed ?? 0, WHATS[q?.what ?? '']?.[1] ?? 'grey']; }, node = (n: string): Node_ => [n, d.byName.get(n)?.short ?? '', undefined, ...weigh(n)], tie = (n: string): Node_ => { const k = kinds.get(n), t = [d.byName.get(n)?.short ?? '', k?.date ? `from ${k.date}` : '', k?.missing ? 'missing' : ''].filter(Boolean).join(', '); return [n, t, when[n], ...weigh(n)]; }, known = (l: string[]) => l.filter((n) => holder(d, n)), left = known(loads).slice(0, known(loads).length > SIDE ? SIDE - 1 : SIDE), right = needs.slice(0, needs.length > SIDE ? SIDE - 1 : SIDE);
  const full = (id: string, title: string, n: number, body: string) => `<details class="tl-full" id="s-${id}"><summary><h3>${title}</h3> <span class="tl-n">${num(n)}</span></summary>${body}</details>`;
  const lists = [loads.length > left.length ? full('loads', 'Loads', loads.length, `<ul class="tl-names">${loads.map((n) => { const k = kinds.get(n), note = [k?.kind, k?.date && `from ${k.date}`].filter(Boolean).join(', '), cond_ = n in when ? whenOf(when[n], (t) => t.includes('\\') ? code(t) : esc(t)) : ''; return `<li>${holder(d, n) ? to('p', n, esc(n)) : code(n)}${note || cond_ ? ` <span class="muted">${[esc(note), cond_].filter(Boolean).join(', ')}</span>` : ''}${k?.missing ? ` ${tag('missing', 'warn')}` : ''}</li>`; }).join('')}</ul>`) : '',
    file ? needs.length > right.length ? full('needs', 'Used by', needs.length, names(needs)) : '' : many ? `<p class="tl-use"><a href="${esc(search_('', [['loads', p.name]], '-needed'))}">Used by ${num(many)}</a> ${Object.keys(WHATS).map((k) => [k, needs.filter((n) => d.byName.get(n)?.what === k).length] as const).filter(([, n]) => n && needs.length === many).map(([k, n]) => `<a class="tl-tag ${hue(['kind', k])}" href="${esc(search_('', [['loads', p.name], ['kind', k]], '-needed'))}"><b>${num(n)}</b> ${esc(WHATS[k][0])}</a>`).join('')}</p>` : '',
    ].join('');
  if (!file) sections.push(partsShown(d, p, s));
  if (left.length || right.length || lists) { plots.graph = { t: 'graph', name: as || p.name, loads: left.map(tie), needs: right.map(node), more: [loads.length - left.length, many - right.length], some: cond.length, opts: cond.length > 0 && cond.every((n) => when[n] && !when[n].includes('\\')) }; sections.push(`<section class="tl-graph" id="s-graph" aria-label="what it loads and who uses it">${slot('graph', 0)}${lists}</section>`); }

  let found = '';
  if (s === undefined) sections.push('<p class="muted" role="status">Loading the commands…</p>');
  if (s) {
    const told = byTold(x);
    // letters first, `\"` and its like last
    const sign = (c: Cmd) => /^\\[^\p{L}@]/u.test(c.n), cmds = [...s.cmds ?? []].sort((a, b) => Number(sign(a)) - Number(sign(b)) || (told.get(b.n) ?? 0) - (told.get(a.n) ?? 0) || (b.u ?? 0) - (a.u ?? 0));
    const open = cmds.filter((c) => !c.int), inner = cmds.filter((c) => c.int), env = open.filter((c) => c.k === 'environment'), rest = open.filter((c) => c.k !== 'environment'), seen = (c: Cmd) => idOf(c) === on;
    const list = (id: string, title: string, l: Cmd[], show = true) => {
      if (!l.length) return;
      // the asked one is shown even past the limit
      const part = all ? l : [...l.filter(seen).filter((c) => l.indexOf(c) >= CMDS), ...l.slice(0, CMDS)];
      sections.push(
        sec(
          id,
          title,
          l.length,
          `<ul class="tl-cmds">${commandList(part, s, p, on)}</ul>${
            l.length > part.length
              ? `<button type="button" class="button ghost small tl-all">Show all ${num(l.length)}</button>`
              : ''
          }`,
          show || l.some(seen),
        ),
      );
    };
    const fold = open.length > 40;
    if (open.length > 12) sections.push(`<label class="tl-narrow"${fold ? ' data-fold' : ''}><input type="search" id="tl-only" placeholder="Filter ${some(open.length, 'command')} and the options" aria-label="filter commands and options" autocomplete="off" spellcheck="false"></label>`);
    list('commands', 'Commands', rest, !fold);
    list('environments', 'Environments', env, !fold);
    // a text: it seems to change some, no run has confirmed it
    const moved = Array.isArray(s.changed) ? s.changed : [];
    list('changed', 'Commands it changes', moved, !fold && moved.length <= 40);
    const tree = keyTree(s, [...new Set([p.name, ...p.files.map(stem)])].sort((a, b) => b.length - a.length), all ? Infinity : CMDS);
    if (s.modeled) sections.push(sec('options', 'Options and keys', null, `<p>${WIP}</p><div data-models="${esc(p.name)}" data-page="${esc(p.page ?? p.name)}" data-main="${esc(s.main)}"${file ? ' data-alone' : ''}><p class="muted">Loading the options…</p></div>`, true, ` ${tag('WIP', 'warn', WIP)}`));
    else if (tree.n) sections.push(sec('options', 'Options and keys', tree.n, `${tree.html}${tree.more ? `<button type="button" class="button ghost small tl-all">Show all ${num(tree.n)}</button>` : ''}`, !fold && tree.n <= 40));
    list('internal', 'Internal commands', inner, false);
    const gone = Object.entries(s.tls ?? {}).flatMap(([y, t]) => (t.gone ?? []).map((n) => ({ n, y })));
    if (gone.length) sections.push(sec('gone', 'Commands that are gone', gone.length, `<ul class="tl-cmds">${gone.map(({ n, y }) => `<li class="tl-cmd" id="${esc(cmdId(n))}"><code><b>${esc(shownName(n))}</b></code> <span class="muted">last in ${esc(y)}</span></li>`).join('')}</ul>`, gone.length <= 60));
    const fx = s.effects ?? [], again = s.changed ? [] : s.redefines ?? [];
    if (fx.length || again.length) sections.push(sec('effects', 'Loading it also changes', fx.length + again.length, `${fx.length ? `<ul class="tl-plain">${fx.map(([t, w, n]) => `<li>${tag(seen_(t), 'fx')} ${esc(w)}${n > 1 ? ` <span class="muted">${num(n)} times</span>` : ''}</li>`).join('')}</ul>` : ''}${again.length ? `<p>Redefines ${again.slice(0, 80).map((n) => code(shownName(n))).join(' ')}${again.length > 80 ? ` and ${num(again.length - 80)} more` : ''}</p>` : ''}`, fx.length + again.length <= 60));
    const clash = (s.issues ?? []).filter((i) => i.k === 'clash'), real = clash.filter((i) => i.how === 'differs');
    const issues = [...(s.issues ?? []).filter((i) => i.k !== 'clash').map((i) => `<li>${tag(i.k, mark('triangle', 'amber'))} ${prose((i.t ?? '').replace(/\bsatex\b/g, 'SaTeX'))}</li>`), ...(real.length ? [`<li>${tag('name clash', mark('triangle', 'amber'))}${shared(d, real)}</li>`] : [])];
    if (clash.length > real.length) sections.push(sec('shared', 'Names other packages define too', clash.length - real.length, shared(d, clash.filter((i) => i.how !== 'differs')), false));
    const lint = (s.lint ?? []).map(([sev, rule, file, at, msg]) => `<li>${tag(sev, hue(['severity', sev]))} ${esc(msg)} <span class="muted">${esc(file)}${at ? `:${at}` : ''}, <a href="${esc(search_('', [['rule', rule]]))}">${esc(rule)}</a></span></li>`), n = s.lintAll ?? lint.length;
    const bare = s.unchecked?.includes('lint') || (p.finds === null && !s.lint && s.lintAll === undefined), none = '';
    const run = s.run?.ms === undefined ? '' : `<p${d.stats.sat?.machine ? ` title="${esc(d.stats.sat.machine)}"` : ''}>SaTeX read the package in ${secs(s.run.ms)}${s.run.lintMs !== undefined ? ` and linted it in ${secs(s.run.lintMs)}` : ''}.${s.run.stopped ? ` Not all of it: ${esc(s.run.stopped)}.` : ''}</p>`;
    if (issues.length || p.finds !== null || s.run || s.lint || s.lintAll !== undefined || bare) found = sec('findings', "SaTeX's findings", bare ? issues.length ? `${num(issues.length)} + ?` : '?' : n + issues.length, run + (n + issues.length ? `${none}<ul class="tl-plain">${issues.join('')}${lint.join('')}</ul>${n > lint.length ? `<p class="muted">The first ${num(lint.length)} of ${num(n)}.</p>` : ''}` : none || '<p class="muted">None.</p>'), n + issues.length > 0 && n + issues.length <= 30);
  }
  sections.push(found);

  // history: the timeline, and a plot for each measure that changed
  if (p.present) {
    const events = history_(d, p, x).reverse(), changes = (y: number) => Object.entries(s?.tls ?? {}).filter(([k, t]) => (t.to ?? newest) === y && Number(k)).flatMap(([, t]) => [...(t.new ?? []).map((n) => `+${shownName(n)}`), ...(t.gone ?? []).map((n) => `−${shownName(n)}`), ...(t.sig ?? []).map((n) => `${shownName(n[0])} ${n[1] || 'no arguments'} → ${n[2] || 'no arguments'}`)]);
    const few = (l: string[]) => `<small>${l.slice(0, 8).map(code).join(' ')}${l.length > 8 ? ` and ${num(l.length - 8)} more` : ''}</small>`;
    // the same version again says what else is new; older lists name no documentation or source files
    const how = (e: Step, was?: Step) => e.state !== 'updated' || !e.what || was?.version !== e.version ? e.state : e.what.length ? `new ${e.what.join(', ')}` : 'packed anew';
    const line = events.map((e, i) => {
      const came = [...e.came.map((f) => `+${f}`), ...e.went.map((f) => `−${f}`)], cmds = changes(e.year);
      return `<li class="tl-${e.state}"><a href="${link({ y: e.year })}">${e.year}${e.until !== e.year ? `–${e.until}` : ''}</a><div><b>${e.state === 'removed' ? 'gone' : esc(e.version || (e.date ? `version of ${e.date}` : 'updated'))}</b> <span class="muted">${e.state === 'removed' ? '' : e.state === 'first' ? '' : how(e, events[i + 1])}${e.version && e.date ? `, of ${esc(e.date)}` : ''}</span>${came.length ? few(came) : ''}${cmds.length ? few(cmds) : ''}</div></li>`;
    }).join('');
    sections.push(sec('history', 'History in detail', null, `<ol class="tl-line-up">${line}</ol>`, false));
  }
  if (x.releases?.length) sections.push(sec('history', 'History', x.releases.length, `<ol class="tl-line-up">${[...x.releases].reverse().map((r) => {
    const t = Object.values(s?.tls ?? {}).find((c) => String(c.to) === r.tag);
    return `<li class="tl-updated"><span>${esc(r.date)}</span><div><b>${esc(r.tag)}</b> <span class="muted">${esc(r.commit.slice(0, 9))}</span>${t ? `<small>${[...(t.new ?? []).map((n) => `+${shownName(n)}`), ...(t.gone ?? []).map((n) => `−${shownName(n)}`)].slice(0, 12).map(code).join(' ')}</small>` : ''}</div></li>`;
  }).join('')}</ol>`));
  sections.push(files(p, x));
  const near = p.topics.length ? related(d, p) : [];
  if (near.length) sections.push(sec('related', 'Related by topic', null, names(near.map((r) => r.name))));

  return {
    plots,
    title: as ? `${as}, in ${p.name}` : p.name,
    html: `${top}${guide(p, x, s, long, at, manual)}${x.why ? `<p class="tl-open">${esc(x.why)}</p>` : ''}${
      p.where === 1 && x.in && !s
        ? `<p class="tl-open">Its versions, commands and findings are those of ${to('p', x.in, esc(x.in))}.</p>`
        : ''
    }${
      x.same && d.byName.has(x.same)
        ? `<p class="tl-open">The same package as ${to('p', x.same, esc(x.same))}.</p>`
        : ''
    }${
      x.instead && x.instead !== p.name
        ? `<p class="tl-open"${SAYS.exec(long) ? ` title="${esc(SAYS.exec(long)![0].trim())}"` : ''}>Superseded by ${
          d.byName.has(x.instead) ? to('p', x.instead, esc(x.instead)) : esc(x.instead)
        }, says CTAN.</p>`
        : ''
    }${engineRow(d, p, x)}${origin(d, p, x, s)}${dists(d, p, x)}${
      links.length ? `<p class="tl-gos">${links.join('')}</p>` : ''
    }${story}<dl class="tl-facts">${facts.join('')}</dl>${sections.join('')}`,
  };
}

type Sort = 'name' | 'engines' | 'state' | 'needed' | 'cmds' | 'finds' | 'ms' | 'day' | 'size';
const COLUMNS: [Sort, string, string][] = [
  ['name', 'Package', ''],
  ['engines', 'Engines', 'what became of it, loaded alone'],
  ['state', 'State', ''],
  ['needed', 'Used by', 'packages that load it or whose TeX Live entry lists it'],
  ['cmds', 'Commands', 'commands it defines for the user'],
  ['finds', 'Findings', 'lint findings'],
  ['ms', 'Analysis time', 'reading and linting it with SaTeX'],
  ['day', 'Analyzed', 'day of the last analysis'],
  ['size', 'Download', ''],
];
function sorted(hits: Hit[], sort: string): Hit[] {
  const [key, down] = sort.startsWith('-') ? [sort.slice(1) as Sort, true] : [sort as Sort, false], v = (p: Pkg) => key === 'state' ? p.where : p[key as 'needed'] as number | null;
  if (key === 'engines' || !COLUMNS.some((c) => c[0] === key)) return hits;
  // what is not known goes last either way
  return [...hits].sort((a, b) => key === 'name' ? (down ? -1 : 1) * (a.p.low < b.p.low ? -1 : a.p.low > b.p.low ? 1 : 0) : v(a.p) === null || v(b.p) === null ? Number(v(a.p) === null) - Number(v(b.p) === null) : (down ? -1 : 1) * (v(a.p)! - v(b.p)!));
}

/** A passage and where it stands. */
const quoted = (from: string, at: string, html: string) => `<b>${esc(from === 'readme' ? 'README' : from)}${at && at.toLowerCase() !== from ? ` ${esc(at)}` : ''}</b> ${html}`;

const SIMILAR = 12, MOST_SIMILAR = 200; // commands shown at once and in all
/** The commands whose names are like the one asked for, once all are looked up, or that there is nothing at all. */
function similar(f: Found, x: Extra, looking: boolean): string {
  const list = f.near.slice(0, MOST_SIMILAR), ul = (l: Group[]) => `<ul class="tl-plain">${lines(l, x, f.name || f.asked, f.one)}</ul>`;
  if (looking || !list.length) {
    if (f.cmds.length || f.hits.length) return '';
    return looking ? '<p>Looking for similar names…</p>' : `<p>Nothing found.${f.filtered ? ' Remove a filter to see more.' : ''}</p>`;
  }
  const rest = list.slice(SIMILAR);
  return `<section class="tl-which"><h3>Similar commands</h3>${ul(list.slice(0, SIMILAR))}${
    rest.length ? `<details><summary>${num(rest.length)} more</summary>${ul(rest)}</details>` : ''
  }</section>`;
}
/** Leads from the heading of the commands to the similar ones. */
const toSimilar = (f: Found) => f.near.length ? `<button type="button" data-near>${num(Math.min(f.near.length, MOST_SIMILAR))} similar</button>` : '';
const GROUPS_READ = 5;
/** The groups of three letters by which names are found that have `name` inside or nearly so: a few, spread over it. */
function groupsOf(name: string): string[] {
  const low = name.toLowerCase(), every = Array.from({ length: Math.max(0, low.length - 2) }, (_, i) => low.slice(i, i + 3));
  const all = [...new Set(every)].filter((group) => /^[\p{L}\p{N}]+$/u.test(group));
  if (all.length <= GROUPS_READ) return all;
  return Array.from({ length: GROUPS_READ }, (_, i) => all[Math.round(i * (all.length - 1) / (GROUPS_READ - 1))]);
}

/** The filters that ask when: of a command they ask about it, not its package. */
const WHEN = new Set(['in', 'new', 'since', 'gone', 'broken']);
/** Whether the filter holds for a command of a package, `maybe` where the releases between were not run. */
function then_(past: Past, [k, v]: Chip, name: string, at: number): boolean | 'maybe' {
  if (v[0] === '!') {
    const not = then_(past, [k, v.slice(1)], name, at);
    return not === 'maybe' ? not : !not;
  }
  const year = Number(v), [, came, went, changed] = past[name]?.find((p) => p[0] === at) ?? [at, [0, 0], 0, []];
  const within = ([before, after]: Span) => before < year && year <= after && (after - before === 1 || 'maybe');
  if (k === 'since') return came[1] > year && (came[0] >= year || 'maybe');
  if (k === 'new') return within(came);
  if (k === 'gone') return went !== 0 && (went[1] <= year || within(went));
  if (k !== 'in') return changed.map(within).find(Boolean) ?? false;
  if (came[1] > year) return within(came);
  return !went || went[0] >= year || (went[1] > year && 'maybe');
}
/** Between which releases a command came or went, where those between were not run. */
function between(past: Past, name: string, at: number): string {
  const [, came, went, changed] = past[name]!.find((p) => p[0] === at)!;
  const said = (what: string, [before, after]: Span) =>
    after - before > 1 ? [`${what} between ${before} and ${after}`] : [];
  return [
    ...said('came', came),
    ...(went ? said('went', went) : []),
    ...changed.flatMap((span) => said('changed', span)),
  ].join(', ');
}
function commands(d: Data, q: string, every: Chip[], chips: Chip[], x: Extra, within: boolean): NameHit[] {
  const when = every.filter((c) => WHEN.has(c[0]));
  if (!x.past || !when.length) return named(d, q, x.names!, filter(d, chips, x.lists), x.lists, within);
  x.ever ??= { ...Object.fromEntries(Object.entries(x.past).map(([n, l]) => [n, l.map((p) => p[0])])), ...x.names };
  const by = [...Map.groupBy(when, (c) => groupOfKind(c[0]).name).values()], past = x.past;
  const typed = pieces(q).filter((b) => b.k !== 'field').map((b) => b.t).join('');
  const keep_ = filter(d, every.filter((c) => !WHEN.has(c[0])), x.lists);
  return named(d, typed, x.ever, keep_, x.lists, true).flatMap((h) => {
    const answers = by.map((l) => l.map((c) => then_(past, c, h.name, h.p.at)));
    if (!answers.every((l) => l.some(Boolean))) return [];
    const sure = answers.every((l) => l.includes(true));
    return [sure ? h : { ...h, note: between(past, h.name, h.p.at) }];
  });
}

/** What a search found, its rows made when they are asked for. */
interface Found {
  hits: Hit[];
  cmds: Group[];
  /** commands with a similar name */
  near: Group[];
  filtered: boolean;
  words: Meant[];
  cols: [Sort, string, string][];
  asked: string;
  name: string;
  one?: boolean;
}
const WIDE = 20;
function find(d: Data, q: string, chips: Chip[], x: Extra, sort: string): Found {
  const hits = sorted(search(d, q, chips, x), sort), _ = 0;
  // a column says something where its values differ and the first rows have some
  const top = hits.slice(0, ROWS).map((h) => h.p),
    key = sort.replace('-', ''),
    tried = Object.values(x.lists?.engines ?? {}),
    known = top.some((p) => tried.some((e) => Object.values(e).some((l) => l.includes(p.at))));
  const says = (f: (p: Pkg) => number | null) => top.filter((p) => f(p)).length * 4 >= top.length && new Set(top.map(f)).size > 1;
  const cols = COLUMNS.filter(([k]) =>
    k === 'name' || k === key ||
    (k === 'state'
      ? new Set(hits.map((h) => h.p.where)).size > 1
      : k === 'engines'
      ? known && top.length > 1
      : says((p) => p[k]))
  );
  const r = read(d, q, x.lists), name = nameOf(r.words.trim()), within = [...chips, ...r.chips].some((c) => c[0] === 'pkg' && c[1][0] !== '!');
  x.year = Number([...chips, ...r.chips].find((c) => c[0] === 'in')?.[1]) || 0;
  // a word that is a much used package's name asks for the package
  const forCommands = name || r.like || within || (r.words.trim() && !hits.some((h) => h.tier <= OWNER && h.p.needed >= WIDE));
  const all = x.names && forCommands ? groups(commands(d, q, [...chips, ...r.chips], chips, x, within)) : [];
  return {
    hits,
    one: within && [...chips, ...r.chips].filter((c) => c[0] === 'pkg').length === 1,
    asked: r.words.trim(),
    name: name ? name.replace(/^(\\|env:|fn:|key:)|\*$/g, '') : '',
    cmds: all.filter((g) => !g.near),
    near: all.filter((g) => g.near),
    filtered: chips.length + r.chips.length > 0,
    cols,
    words: r.words.trim() && !name && !r.like && !x.quick ? meant(d, r.words, x) : [],
  };
}
const SHORT_: Record<string, string> = { pdflatex: 'pdf', xelatex: 'Xe', lualatex: 'Lua', platex: 'p', uplatex: 'up' };
/** What an engine answered for the package, by the lists. */
function answerOf(lists: Lists | null | undefined, engine: string, p: Pkg): Answer {
  const of = Object.entries(lists?.engines?.[engine] ?? {}).find(([, l]) => l.includes(p.at));
  return (of?.[0] ?? 'ask') as Answer;
}
/** What the engines say in one row of marks: one for each of LaTeX, one for all of another format. */
function engines(d: Data, p: Pkg, lists?: Lists | null): string {
  if (p.where === 1) return ''; // its bundle has the files
  if (!p.loads) return '<span class="muted">no file for any</span>';
  const mark = (label: string, l: string[]) => {
    const of = l.map((engine) => ({ engine, answer: answerOf(lists, engine, p) }));
    const looks = new Set(of.map((o) => ANSWERS[o.answer].look));
    return { label, of, look: looks.size > 1 ? 'no' : [...looks][0] };
  };
  const shown = (d.engines ?? []).filter(([, l], i) =>
    p.loads >> i & 1 || l.some((e) => answerOf(lists, e, p) !== 'ask')
  );
  const marks = shown.flatMap(([format, l]) =>
    format === 'latex' ? l.map((e) => mark(SHORT_[e] ?? engine_(e), [e])) : [mark(FORMATS[format] ?? format, l)]);
  const all = marks.flatMap((m) => m.of);
  if (all.every((o) => o.answer === 'ask')) return '';
  const says = (of: typeof all) => [...Map.groupBy(of, (o) => o.answer)]
    .map(([answer, l]) => `${ANSWERS[answer].with} ${l.map((o) => engine_(o.engine)).join(', ')}`).join('; ');
  const badge = (m: typeof marks[number]) => `<i class="tl-e-${m.look}" title="${esc(says(m.of))}">${esc(m.label)}</i>`;
  return `<span class="tl-eng" role="img" aria-label="${esc(says(all))}">${marks.map(badge).join('')}</span>`;
}
function rows(d: Data, f: Found, x: Extra, from: number, n: number): string {
  const { words, cols } = f, cell = (k: Sort, label: string, n: number | null, show = num) => !cols.some((c) => c[0] === k) ? '' : `<td class="tl-c-${k}${n === null ? ' tl-none' : ''}" data-l="${label}">${n === null ? '<span class="muted" title="not known">–</span>' : show(n)}</td>`;
  // a hit from text shows the words: in the short description, else in the passage that has most of them
  const said = (p: Pkg, tier: number) => {
    const short = tier >= TEXT && words.length ? passage(p.short, words, 400) : null, line = `<span class="tl-what">${short?.html ?? esc(p.short)}</span>`;
    if (tier !== TEXT || (short?.words ?? 0) >= words.length) return line;
    const long = passage(x.text?.[p.name] ?? '', words), topics = p.topics.map((t) => passage(topicName(d, d.topics[t]), words)).filter((t) => t !== null).sort((a, b) => b.words - a.words)[0];
    const best = (long?.words ?? 0) >= (topics?.words ?? 0) ? long && { from: 'description', ...long } : { from: 'topic', ...topics! }, n = best?.words ?? 0;
    return `${line}<span class="tl-quote"${n < words.length ? ` data-quote="${esc(p.name)}" data-words="${n}"` : ''}>${best && best.words > (short?.words ?? 0) ? quoted(best.from, '', best.html) : ''}</span>`;
  };
  return f.hits.slice(from, from + n).map(({ p, why, as, tier }) =>
    `<tr><th scope="row"><a href="${esc(link({ p: as ?? p.name }))}">${
      as || tier > TYPO || tier === DEFINES || tier === KERNEL ? esc(as ?? p.name) : marked(p.name, f.asked)
    }</a>${
      why
        ? ` <span class="tl-why">${
          f.asked && why.toLowerCase().includes(f.asked.toLowerCase()) ? marked(why, f.asked) : esc(why)
        }</span>`
        : ''
    }${said(p, tier)}</th>${
      cols.map(([k]) =>
        k === 'engines'
          ? `<td class="tl-c-engines">${engines(d, p, x.lists)}</td>`
          : k === 'state'
          ? `<td class="tl-c-state">${tag(stateText(d, p), hue(['state', STATES[p.where]]))}</td>`
          : ''
      ).join('')
    }${cell('needed', 'used by', p.needed)}${cell('cmds', 'commands', p.cmds)}${cell('finds', 'findings', p.finds)}${
      cell('ms', 'analysis', p.ms, secs)
    }${cell('day', 'analyzed', p.day, (n) => dateText(iso(n)))}${cell('size', 'download', p.size || null, bytes)}</tr>`
  ).join('');
}
/** From the packages a plot compares to all with the same finding. */
function longer(d: Data, chips: Chip[], lists?: Lists | null): string {
  const [, k, y] = /^(bad|changed)-(.+)$/.exec(chips.find((c) => c[0] === 'same')?.[1] ?? '') ?? [], all: Chip = [k === 'bad' ? 'bad' : 'broken', y], n = k && lists?.[all[0] as 'bad']?.[y]?.length;
  return n ? ` · <a href="${esc(search_('', [all], '-needed'))}">${k === 'bad' ? `all ${num(n)} with an error in ${y}` : `${num(n)} with commands gone or arguments changed`}</a>` : '';
}
/** Whether names like the one asked for are looked up as well: for a command, or a word that few others have. */
function looksOn(d: Data, q: string, x: Extra, f: Found): boolean {
  const r = read(d, q, x.lists), words = r.words.trim();
  if (r.like || !groupsOf(startOf(q)).length) return false;
  return !!nameOf(words) || (!/\s/.test(words) && f.cmds.length < FEW && f.hits.length < ROWS);
}
function results(d: Data, q: string, chips: Chip[], x: Extra, sort: string, shown: number, f = find(d, q, chips, x, sort), listed?: number): View {
  const r = read(d, q, x.lists), every = [...chips, ...r.chips], bare = (c: Chip): Chip => [c[0], c[1].replace(/^!/, '')], missing = every.filter((c) => keeps(d, bare(c), x.lists) === null), { hits, cmds } = f;
  // an engine's filter says how many that would fit were never run with it
  const unrun = every.filter((c) => c[0] === 'engine' || c[0] === 'sole').map((c): [string, string] => { const list = chips.map((o): Chip => o === c ? ['unrun', c[1]] : o), n = missing.length || !chips.includes(c) ? 0 : search(d, q, list, x).length; return [n ? ` · <a href="${esc(search_(q, list))}">${num(n)} not checked with ${engine_(c[1])}</a>` : '', c[1]]; }).map((u) => u[0]).join('');
  const head = f.cols.map(([k, t, note]) => {
    const now = sort === k ? 'ascending' : sort === `-${k}` ? 'descending' : 'none', next = now === 'none' ? (k === 'name' || k === 'state' ? k : `-${k}`) : now === 'ascending' ? (k === 'name' || k === 'state' ? `-${k}` : '') : (k === 'name' || k === 'state' ? '' : k);
    return `<th scope="col" aria-sort="${now}" class="tl-c-${k}"><button type="button" data-sort="${next}"${note ? ` title="${esc(note)}"` : ''}>${t}</button></th>`;
  }).join('');
  // a word asks for packages as well: a few commands stand before them
  const count = `${num(cmds.length)}${x.cut ? '+' : ''}`; // of a short beginning the most used are read
  const asks = nameOf(r.words.trim()) || r.like, some_ = Math.max(listed ?? 0, asks || !r.words.trim() || f.one ? GROUPS_ : FEW);
  return { title: [r.done === q || !r.chips.length ? q.trim() : r.done.trim(), ...every.map((c) => chipText(d, c))].filter(Boolean).join(', '), html: `<h2 class="tl-heard">Results</h2>${missing.length ? `<p class="tl-open">${x.lists === undefined ? 'Loading the lists…' : `No data for: ${esc(missing.map((c) => chipText(d, c)).join(', '))}.`}</p>` : ''}
${cmds.length ? `<section class="tl-which"><h3>Commands <span class="tl-n">${count}</span> <span class="tl-to-near">${looksOn(d, q, x, f) ? '' : toSimilar(f)}</span></h3><ul class="tl-plain">${lines(cmds.slice(0, some_), x, f.name, f.one)}</ul>${cmds.length > some_ ? `<button type="button" class="button ghost small tl-most">${x.cut ? 'Show more' : `Show all ${count}`}</button>` : ''}</section>` : ''}
<p class="muted tl-count" role="status">${asks && cmds.length ? hits.length ? `${some(hits.length, 'package')} with the name or its mention` : '' : some(hits.length, 'package')}${longer(d, chips, x.lists)}${unrun}</p>
${hits.length ? `<table class="tl-results"><thead><tr>${head}</tr></thead><tbody>${rows(d, f, x, 0, shown)}</tbody></table>${hits.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` : ''}<div class="tl-near">${missing.length ? '' : similar(f, x, looksOn(d, q, x, f))}</div>` };
}

/** Every package something else replaces. */
function superseded(d: Data): View {
  const title = 'Superseded', l = replaced(d), name = (n: string) => d.byName.has(n) ? to('p', n, esc(n)) : esc(n);
  return { title, html: `${crumbs([title])}<h2>${title} <span class="tl-n">${num(l.length)}</span></h2><table class="tl-instead"><thead><tr><th scope="col">Package</th><th scope="col">Superseded by</th>${l.some((i) => i[3]) ? '<th scope="col">Since</th>' : ''}<th scope="col">Used by</th></tr></thead><tbody>${l.map(([n, by, used, since]) => `<tr><th scope="row">${name(n)}</th><td>${name(by)}</td>${l.some((i) => i[3]) ? `<td>${esc(since)}</td>` : ''}<td>${num(used)}</td></tr>`).join('')}</tbody></table>` };
}
function inconsistencies(d: Data, list: [number, string, string][] | null, kind: string, shown: number): View {
  const title = 'Inconsistencies', top = crumbs([title]);
  if (!list) return { title, html: `${top}<h2>${title}</h2><p>Not known yet.</p>` };
  const label: Record<string, string> = { clash: 'name clash', gone: 'command gone', sig: 'signature changed' }, by = Map.groupBy(list, (i) => i[1]), of = kind ? by.get(kind) ?? [] : list;
  return { title, html: `${top}<h2>${title}</h2><div class="tl-badges">${[['', list.length] as const, ...[...by].map(([k, l]) => [k, l.length] as const)].map(([k, n]) => `<a class="tl-tag tl-${k === kind ? 'info' : 'muted'}" href="${esc(link(k ? { v: 'issues', k } : { v: 'issues' }))}"${k === kind ? ' aria-current="true"' : ''}><b>${num(n)}</b> ${esc(k ? label[k] ?? k : 'all')}</a>`).join('')}</div>
<ul class="tl-plain tl-issues">${of.slice(0, shown).map(([at, k, text]) => `<li>${to('p', d.packages[at]?.name ?? '', esc(d.packages[at]?.name))} ${tag(label[k] ?? k, mark('triangle', 'amber'))} ${esc(text)}</li>`).join('')}</ul>${of.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` };
}

// --- the check of CTAN's mirrors, a project of its own: what it published last, in its words, asked for once a visit ---

const CHECK = 'https://eagleoutice.github.io/ctan-check/';
/** Its states, the worst first, as it orders them. */
const MIRRORS: [string, string][] = [['MODIFIED', 'red'], ['DAMAGED', 'red'], ['OUTDATED', 'amber'], ['MISSING', 'amber'], ['DIFFERS', 'blue'], ['INCOMPLETE', 'grey'], ['OK', 'green'], ['BLOCKED', 'grey'], ['DOWN', 'grey']];
/** Its findings that are no harmless ones, in its words. */
const FOUND: Record<string, string> = { bad: 'other content', size: 'other size', damaged: 'broken', docs: 'docs or pictures', link: 'link' };
/** The mirrors by state; empty when the file is not as expected. */
function mirrors(text: string): string {
  const l = table(text), n = Map.groupBy(l, (m) => m.status), last = l.map((m) => m.checked ?? '').sort().at(-1) ?? '', known = MIRRORS.filter(([k]) => n.has(k));
  if (!known.length || !/^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(last)) return '';
  return `<section class="tl-card tl-mirrors"><h3><a href="${CHECK}" rel="noopener">CTAN mirrors</a> <span class="tl-n">${num(known.reduce((s, [k]) => s + n.get(k)!.length, 0))}</span></h3><div class="tl-badges">${known.map(([k, look]) => `<span class="tl-tag ${mark('circle', look)}"><b>${num(n.get(k)!.length)}</b> ${k}</span>`).join('')}</div><p class="tl-src">ctan-check, ${last.slice(0, 16).replace('T', ' ')} UTC</p></section>`;
}
/** The files of a package, by its place on CTAN, that differ on a mirror; empty when none does. */
function differing(text: string, at: string, date: string): string {
  const own = at.replace(/^\/|\/$/g, ''), l = own ? table(text).filter((f) => FOUND[f.finding] && f.mirror && (f.path === own || f.path === `${own}.zip` || f.path.startsWith(`${own}/`))) : [];
  if (!l.length) return '';
  return sec('mirrors', 'On CTAN mirrors', l.length, `<ul class="tl-plain">${l.map((f) => { const host = f.mirror.replace(/^\w+:\/\//, ''), kind = /^(.*), (?:size|time|md5)=/.exec(f.details)?.[1]; return `<li>${tag(FOUND[f.finding], mark('triangle', f.problem === 'SECURITY' ? 'red' : 'amber'))} ${code(f.path)} on <a href="${CHECK}mirror/${esc(host.replace(/[^\w.-]/g, '_'))}.html" rel="noopener">${esc(host)}</a>${kind ? ` <span class="muted">${esc(kind)}</span>` : ''}</li>`; }).join('')}</ul><p class="tl-src"><a href="${CHECK}" rel="noopener">ctan-check</a>, ${esc(date)}</p>`);
}

// --- the engine: all data and all search, in a worker ---

interface State { q: string; chips: Chip[]; sort: string; p?: string; c?: string; s?: string; y?: string; v?: string; k?: string; file?: string; as?: string; o?: string }
const stateOf = (hash: string): State => {
  const u = new URLSearchParams(hash.replace(/^#/, '')), one = Object.fromEntries(u) as Record<string, string>;
  return { ...one, q: one.q ?? '', chips: [...u].filter(([k]) => (KINDS as readonly string[]).includes(k)) as Chip[], sort: one.sort ?? '' };
};
interface Ask { id: number; hash: string; n: number; all: boolean; g?: number; typed?: boolean }
/** What the engine says: a view (the next stage of one replaces it), more rows, or passages for rows shown. */
type Offer = [kind: string, value: string, text: string, look: string, n: number | null];
/** `few`: the numbers stand on so many packages alone, a small part of those that could be counted. */
interface Shown { name: string; look: string; few?: number; filters: { of: Offer; on: boolean }[] }
/** The filters at hand and those taken, which keep their place: one that is not at hand comes last in its group. */
function filterGroups(d: Data, chips: Chip[], lists?: Lists | null): Shown[] {
  const key = (c: Chip) => c.join('\n'),
    known = new Set(vocabulary(d, lists).map(key)),
    taken = new Set(chips.map(key));
  const groups = new Map(LEGEND.map((g) => [g.name, { look: g.look, l: g.at(d).filter((c) => known.has(key(c))) }]));
  for (const chip of chips) {
    const { name, look } = groupOfKind(chip[0]), group = groups.get(name) ?? { look, l: [] };
    if (!group.l.some((c) => key(c) === key(chip))) group.l.push(chip);
    groups.set(name, group);
  }
  const shown = (c: Chip) => ({ of: offer(d, c, lists), on: taken.has(key(c)) });
  const useful = (filter: Shown['filters'][number]) => filter.on || filter.of.at(-1) !== 0;
  const answered = d.stats.answered ?? 0, few = 2 * answered < d.packages.filter((p) => p.loads).length;
  return [...groups].map(([name, { look, l }]) => ({
    name,
    look,
    few: name === 'Engine' && few ? answered : undefined,
    filters: l.map(shown).filter(useful),
  })).filter((group) => group.filters.length);
}
const offer = (d: Data, c: Chip, lists?: Lists | null): Offer => [...c, chipText(d, c), hue(c), size_(d, c, lists)];
const counted = (n: number | null) => n === null ? '' : `<small>${num(n)}</small>`;
const packages_ = (text: string, n: number | null) => esc(n === null ? text : `${text}, ${some(n, 'package')}`);
function offerRow(offered: Offer[]): string {
  const button = ([, , text, look, n]: Offer, i: number) =>
    `<button type="button" class="tl-offer ${look}" data-o="${i}" aria-label="add filter ${packages_(text, n)}">${
      esc(text)
    }${counted(n)}</button>`;
  return offered.map(button).join('');
}
/** The legend: the dot of a group takes all of its filters, its name folds it. */
function filterRows(groups: Shown[], folded: (group: Shown) => boolean): string {
  const toggle = ({ of: [k, v, text, , n], on }: Shown['filters'][number]) =>
    `<button type="button" class="tl-chip" data-filter="${esc(`${k}:${v}`)}" aria-pressed="${on}" aria-label="${
      packages_(text, n)
    }">${esc(text)}${counted(n)}</button>`;
  const group = (g: Shown) => {
    const { name, look, few, filters } = g,
      on = filters.filter((f) => f.on).length,
      open = !folded(g),
      label = esc(name);
    const held = few === undefined
      ? `${on ? `${on} of ` : ''}${filters.length}`
      : `${on ? `${on} on, ` : ''}${num(few)} checked`;
    return `<div class="tl-group tl-k-${look}${on ? ' tl-some' : ''}" role="group" aria-label="${label}">
<span class="tl-grouphead"><button type="button" class="tl-all" data-all="${label}" aria-pressed="${
      on === filters.length
    }" aria-label="all of ${label}" title="All of ${label}"></button><button type="button" class="tl-fold" data-fold="${label}" aria-expanded="${
      open
    }">${label} <small>${held}</small></button></span>${
      open ? `<span class="tl-toggles">${filters.map(toggle).join('')}</span>` : ''
    }</div>`;
  };
  if (!groups.length) return '';
  return `${groups.map(group).join('')}<small class="tl-how">any within a group, all across groups</small>`;
}
/** `gone`: a file of the data is not there any more, whatever was asked. `take`: the query without the filters written in it, and those as chips. `wrong`: pieces not understood, what is said of them, what may be meant. */
interface Say {
  id: number;
  take?: { from: string; q: string; chips: Chip[] };
  wrong?: [string, string, string][];
  view?: View;
  legend?: Shown[];
  offers?: Offer[];
  rows?: string;
  end?: boolean;
  quotes?: [string, string][];
  cmds?: string;
  cmdsEnd?: boolean;
  sigs?: [string, string][];
  /** the section of the similar commands, and what the heading of the others says of it */
  near?: [section: string, count: string];
  failed?: boolean;
  gone?: boolean;
  done?: boolean;
}
interface Engine { ask(a: Ask): void; more(id: number, from: number): void; cmds(id: number, from: number): void; sigs(id: number, names: string[], all: boolean): void; quotes(id: number, names: string[]): void; warm(name?: string): void; stop(): void }

/** The files of the data below `db/data`: those that stand `one` by one, and `many` by their kind, each in the shard of
    its name's hash. */
interface Manifest {
  one: Record<string, string>;
  many: Record<string, (string | null)[]>;
}
interface Store {
  /** The file `name`, null where there is none. What is broken or gone is an error, and asked for again. */
  get<T>(name: string): Promise<T | null>;
  /** The files that stand alone and whose names begin so. */
  under(start: string): Promise<string[]>;
}

/** The data of the manifest at `url`. `gone`: another build replaced it. */
function store(url: string, gone: () => void): Store {
  const loaded = new Map<string, Promise<unknown>>();
  const load = <T>(file: string, read: (r: Response) => Promise<unknown>): Promise<T> => {
    const known = loaded.get(file);
    if (known) return known as Promise<T>;
    const answer = fetch(new URL(file, url)).then((r) => {
      if (r.status === 404) gone();
      if (!r.ok) throw new Error(`${file}: ${r.status}`);
      return read(r);
    });
    loaded.set(file, answer);
    answer.catch(() => loaded.delete(file));
    return answer as Promise<T>;
  };
  const packed = <T>(hash: string) =>
    load<T>(`${hash}.bin`, (r) => new Response(r.body!.pipeThrough(new DecompressionStream('gzip'))).json());
  const manifest = () => load<Manifest>(url, (r) => r.json());
  return {
    async under(start) {
      return Object.keys((await manifest()).one).filter((name) => name.startsWith(start));
    },
    async get<T>(name: string) {
      const { one, many } = await manifest();
      if (one[name]) return packed<T>(one[name]);
      const [kind, of] = name.split('/'), shards = many[kind] ?? [], hash = shards[shard(of ?? '', shards.length)];
      return hash ? (await packed<Record<string, T>>(hash))[of] ?? null : null;
    },
  };
}

const TOGETHER = 200; // milliseconds the first draw waits for all of an answer, so that it stands still
const PAUSE = 250; // milliseconds without a key before similar names are looked up
const BELOW = 4; // files with longer beginnings, up to which a search reads them as well
/** Values by name in files by the first letters of the names (scripts/pkgdb/letters.py), as far as they are read. */
class Letters<T> {
  values: Record<string, T> = {};
  private asked = new Set<string>();
  private cut = new Set<string>();
  constructor(private data: Store, private kind: string) {}
  private file(start: string) {
    return `${this.kind}/${[...start].map((letter) => `-${letter.codePointAt(0)!.toString(16)}`).join('')}`;
  }
  /** Reads the names that begin with one of `starts`: `all` of them where they are few, else those of most weight.
      Whether any came. */
  async read(starts: string[], all: boolean): Promise<boolean> {
    const there = await this.data.under(`${this.kind}/`), wanted = new Set<string>();
    for (const start of new Set(starts.map((s) => s.toLowerCase()))) {
      const letters = [...start], own = this.file(start);
      for (let n = 0; n <= letters.length; n++) wanted.add(`${this.file(letters.slice(0, n).join(''))}.json`);
      const below = all ? there.filter((name) => name.startsWith(`${own}-`)) : [];
      if (below.length > BELOW) this.cut.add(start);
      else below.forEach((name) => wanted.add(name));
    }
    const fresh = there.filter((name) => wanted.has(name) && !this.asked.has(name));
    if (!fresh.length) return false;
    const found = await Promise.all(fresh.map((name) => this.data.get<Record<string, T>>(name).catch(() => null)));
    found.forEach((of, i) => { if (of) this.asked.add(fresh[i]); });
    // a new object: what was made of the names is kept by it
    this.values = Object.assign({ ...this.values }, ...found);
    return true;
  }
  /** Whether there are more names with this beginning than were read. */
  more = (start: string) => this.cut.has(start.toLowerCase());
}

function engine(base: string, say: (s: Say) => void): Engine {
  const here = new Set<string>(), x: Extra = { sigs: new Map() }, quotes = new Map<string, [string, string, string][]>();
  const data = store(base, () => say({ id: 0, gone: true }));
  const names = new Letters<number[]>(data, 'n'), past = new Letters<Past[string]>(data, 'e'), words = new Letters<number[]>(data, 'w');
  const maybe = <T>(name: string) => data.get<T>(name).then((of) => { here.add(name); return of; }).catch(() => null);
  const ready = Promise.all([data.get<Index>('index.json'), maybe<string[]>('files.json')]).then(([i, files]) => decode(i!, files ?? []));
  let described: Promise<boolean> | undefined;
  /** Reads the description of each package; true the first time. */
  const describe = (d: Data): Promise<boolean> => {
    if (described) return described.then(() => false);
    described = maybe<string[]>('short.json').then((short) => {
      if (!short) { described = undefined; return false; }
      for (const p of d.packages) p.short = short[p.at] ?? '';
      forget(d);
      return true;
    });
    return described;
  };
  const shardOf = (d: Data, p: Pkg) => `d-${shard(p.where === 4 ? p.name.replaceAll('/', '~') : p.name, d.shards)}.json`, facts = (d: Data, p: Pkg) => maybe<Record<string, Detail>>(shardOf(d, p));
  let now: { a: Ask; f?: Found } | null = null, was: { a: Ask; f?: Found } | null = null as { a: Ask; f?: Found } | null, next: Ask | null = null;

  /** What the search needs beyond the rows; true when something came. */
  const fill = async (d: Data, asks: string, own: Chip[]): Promise<boolean> => {
    const r = read(d, asks, x.lists), words = r.words.trim();
    const chips = [...own, ...r.chips].map(([kind, value]): Chip => [kind, value.replace(/^!/, '')]);
    const of = (kind: string) => chips.filter((c) => c[0] === kind).map((c) => c[1]);
    const jobs: Promise<boolean>[] = [describe(d)];
    if (x.lists === undefined) jobs.push(maybe<Lists>('lists.json').then((lists) => { x.lists = lists; return true; }));
    // only a phrase or a word left out needs the text of every description
    if ((r.phrases.length || r.not.length) && !x.text) {
      jobs.push(maybe<Record<string, string>>('text.json').then((text) => { x.text = text ?? {}; return true; }));
    }
    const when = chips.some((c) => WHEN.has(c[0]));
    if (words || r.like || of('pkg').length || when) jobs.push(commandNames(startOf(asks), of('pkg'), when));
    if (words && !nameOf(words) && !r.like) jobs.push(textWords(words));
    // who loads a package, and what it loads, stand with the package
    for (const kind of ['loads', 'usedby'] as const) {
      for (const name of of(kind)) if (!x.lists?.[kind]?.[name]) jobs.push(relations(d, kind, name));
    }
    const came = (await Promise.all(jobs)).includes(true) || !!x.quick;
    x.quick = false;
    return came;
  };
  /** Reads the commands whose names begin with `start`, all those of the packages `within`, and with `when` their past. */
  const commandNames = async (start: string, within: string[], when: boolean): Promise<boolean> => {
    const d = await ready, own: Names = {};
    for (const name of within) {
      const sat = await maybe<Sat>(`p/${path(name)}.json`), at = d.byName.get(name)?.at;
      if (at === undefined) continue;
      const gone = Object.values(sat?.tls ?? {}).flatMap((change) => change.gone ?? []);
      for (const command of [...(sat?.cmds ?? []).map((c) => c.n), ...(when ? gone : [])]) own[command] = [at];
    }
    const starts = [start, ...Object.keys(own).map(plainName)], had = x.names;
    const read = await Promise.all([names.read([start], true), when ? past.read(starts, true) : false]);
    if (had && !read.includes(true) && !within.length) return false;
    x.names = { ...own, ...names.values };
    x.cut = !within.length && names.more(start);
    if (when) [x.past, x.ever] = [past.values, undefined];
    return true;
  };
  /** Reads which texts have the words; one half typed stands for those that begin so. */
  const textWords = async (asks: string): Promise<boolean> => {
    const list = wordsOf(asks), open = /[\p{L}]$/u.test(asks), whole = open ? list.slice(0, -1) : list;
    const read = [words.read(whole.map(wordStem), false)];
    if (open && list.length) read.push(words.read([wordStem(list.at(-1)!)], true));
    const came = (await Promise.all(read)).includes(true) || !x.index;
    if (came) x.index = { vocab: Object.keys(words.values), posts: words.values };
    return came;
  };
  const relations = async (d: Data, kind: 'loads' | 'usedby', name: string): Promise<boolean> => {
    const p = d.byName.get(name), f = p && (await facts(d, p))?.[name];
    const of = (kind === 'loads' ? f?.needed : f?.uses ?? f?.deps) ?? [];
    const rows_ = of.flatMap((n) => d.byName.get(n)?.at ?? []);
    x.lists = { ...x.lists, [kind]: { ...x.lists?.[kind], [name]: rows_ } };
    return true;
  };
  /** What a package's description or the text of a command says with most of the words asked for, after how many it has;
      a word that only the manual has leads there. */
  const quote = async (d: Data, name: string, asked: Meant[]): Promise<[string, string]> => {
    let texts = quotes.get(name), most = 0, html = '';
    if (!texts) quotes.set(name, texts = await maybe<[string, string, string][]>(`t/${path(name)}.json`) ?? []);
    for (const [source, at, text] of texts) {
      const found = passage(text, asked);
      if (found && found.words > most) [most, html] = [found.words, quoted(source, at, found.html)];
    }
    const manual = texts.find(([source]) => source === 'manual')?.[1], row = d.byName.get(name)?.at;
    const told = asked.filter(({ stems }) => [...stems.keys()].some((stem_) => inManual(x.index?.posts[stem_], row)));
    if (manual && most < asked.length && told.length) {
      html += `${html && '<br>'}<a href="${esc(DOC(manual))}" rel="noopener">${esc(manual)}</a> has ${listed_(told.map((m) => m.word))}`;
      most = asked.length;
    }
    return [name, html && `${most}\n${html}`];
  };

  /** Adds the commands with similar names below what is shown; those already there stay where they are. */
  const lookOn = async (d: Data, id: number, s: State, f: Found) => {
    await new Promise((r) => setTimeout(r, PAUSE));
    if (now?.a.id !== id) return;
    const found = await Promise.all(groupsOf(startOf(s.q)).map((group) => maybe<Names>(`g/${group}.json`)));
    if (now?.a.id !== id) return;
    x.names = Object.assign({}, ...found, x.names);
    const shown = new Set(f.cmds.map((g) => g.name));
    f.near = find(d, s.q, s.chips, x, s.sort).near.filter((g) => !shown.has(g.name));
    say({ id, near: [similar(f, x, false), toSimilar(f)] });
  };

  const run = async (a: Ask) => {
    const d = await ready.catch(() => null), s = stateOf(a.hash), id = a.id, mine = () => now?.a.id === id;
    if (!mine()) return;
    if (!d) { say({ id, failed: true, done: true }); return; }
    // the filters written out become chips; the one at the end when it is done
    const take = () => { const r = read(d, s.q, x.lists); if (r.done !== s.q) { const chips = [...s.chips, ...r.chips.filter((c) => !s.chips.some((o) => o.join() === c.join()) && !read(d, r.done, x.lists).chips.some((o) => o.join() === c.join()))]; if (mine()) say({ id, take: { from: s.q, q: r.done, chips } }); s.q = r.done; s.chips = chips; } };
    const box = () => ({
        wrong: read(d, s.q, x.lists).wrong,
        legend: s.p || s.y || s.v ? [] : filterGroups(d, s.chips, x.lists),
        offers: offers(d, s.q, s.chips, x).map((c) => offer(d, c, x.lists)),
      }),
      tell = (view: View, done = true) => {
        if (mine()) say({ id, view, done, ...box() });
      };
    if (s.q && !a.typed) s.q = `${s.q.trimEnd()} `;
    if (s.q) take();
    const own = s.p ? holder(d, s.p) : null, lost = s.p && !own ? s.p : '';
    if (lost) s.q = nearest(d, lost, x);
    if (own) {
      const { p, file } = own;
      if (!here.has(shardOf(d, p))) tell(pkg(d, p, null, null, '', '', false, file), false);
      let sat: Sat | null | undefined = p.cmds === null ? null : undefined;
      const later = sat === null ? null : maybe<Sat>(`p/${path(p.name)}.json`).then((t) => { sat = t; }), all = await facts(d, p), f = all?.[p.name] ?? { v: [], r: [] };
      if (!mine()) return;
      if (!all) { say({ id, failed: true, done: true }); return; }
      if (a.all && f.treeAll) {
        const tree = await maybe<[string, number][]>(`files/${path(p.name)}.json`);
        if (tree) Object.assign(f, { tree, treeAll: tree.length });
        if (!mine()) return;
      }
      const long = f.long;
      if (later) {
        await Promise.race([later, new Promise((r) => setTimeout(r, 60))]);
        if (!mine()) return;
      }
      if (sat === undefined) {
        tell(pkg(d, p, f, sat, long, s.c, a.all, file), false);
        await later;
        if (!mine()) return;
      }
      tell(pkg(d, p, f, sat ?? null, long, s.c, a.all, file));
    } else if (s.y) tell(release(d, Number(s.y), s.c ?? ''));
    else if (s.v === 'superseded') tell(superseded(d));
    else if (s.v === 'issues') { const list = await maybe<[number, string, string][]>('issues.json'); tell(inconsistencies(d, list, s.k ?? '', a.n)); }
    else if (s.q.trim() || s.chips.length || s.sort) {
      // the names at once, the words of the manuals as soon as they are here
      if (s.q.trim() && !x.index) x.quick = true;
      // a piece still being written asks for nothing: the last answer stays
      const open = () => { const r = read(d, s.q, x.lists); return !!a.typed && !!was && (r.open !== null || r.wrong.length > 0); };
      if (open() && x.lists !== undefined) { if (now?.a.id === id) now.f = was!.f; say({ id, done: true, ...box() }); return; }
      const again = (done: boolean) => { const f = find(d, s.q, s.chips, x, s.sort); if (now?.a.id === id) now.f = f; const v = results(d, s.q, s.chips, x, s.sort, a.n, f, a.g); tell(lost ? { ...v, title: lost, html: `${crumbs([lost])}<div class="tl-head"><h2 tabindex="-1">No package “${esc(lost)}”</h2></div>${v.html}` } : v, done); return f; };
      const more = fill(d, s.q, s.chips).then((c) => { take(); return c; }), soon = await Promise.race([more.then(() => true), new Promise<boolean>((r) => setTimeout(() => r(false), TOGETHER))]);
      if (!mine()) return;
      // drawn once where all is at hand
      let f = again(soon);
      if (!soon && await more && mine()) f = again(true); else if (!soon && mine()) say({ id, done: true });
      if (mine() && looksOn(d, s.q, x, f)) await lookOn(d, id, s, f);
    } else tell(overview(d));
  };
  return {
    // of the keys typed while one was answered only the last is
    ask(a) { if (!next) setTimeout(() => { const b = next!; next = null; was = now; now = { a: b }; run(b); }, 0); next = a; },
    async more(id, from) { const d = await ready; if (now?.a.id !== id || !now.f) return; const f = now.f; say({ id, rows: rows(d, f, x, from, ROWS), end: from + ROWS >= f.hits.length }); },
    async cmds(id, from) { await ready; if (now?.a.id !== id || !now.f) return; const l = now.f.cmds; say({ id, cmds: lines(l.slice(from, from + GROUPS_ * 5), x, now.f.name, now.f.one), cmdsEnd: from + GROUPS_ * 5 >= l.length }); },
    async sigs(id, names, all) {
      await ready;
      const l = now?.a.id === id ? [...now.f?.cmds ?? [], ...now.f?.near ?? []].filter((g) => names.includes(g.name)) : [];
      await Promise.all([...new Set(l.flatMap((g) => unread(g, x, all)))].map((p) => maybe<Sat>(`p/${path(p.name)}.json`).then((t) => { x.sigs!.set(p.name, new Map((t?.cmds ?? []).map((c) => [idOf(c), c]))); })));
      if (now?.a.id === id) say({ id, sigs: l.map((g) => [g.name, line(g, x, all, now?.f?.name, now?.f?.one)]) });
    },
    async quotes(id, names) {
      const d = await ready;
      const asked = now?.a.id === id ? now.f?.words : undefined;
      if (!asked) return;
      const found = await Promise.all(names.map((name) => quote(d, name, asked)));
      if (now?.a.id === id) say({ id, quotes: found.filter((q) => q[1]) });
    },
    async warm(name) {
      const d = await ready.catch(() => null);
      if (!d) return;
      if (name !== undefined) { const p = d.byName.get(name); if (p) facts(d, p); return; }
      // fetched and indexed before the first key
      await Promise.all([describe(d), names.read([''], false), words.read([''], false)]);
    },
    stop() {},
  };
}
type Call = { m: 'start'; base: string; esc: string } | { m: 'ask'; a: Ask } | { m: 'more'; id: number; from: number } | { m: 'cmds'; id: number; from: number } | { m: 'sigs'; id: number; names: string[]; all: boolean } | { m: 'quotes'; id: number; names: string[] } | { m: 'warm'; name?: string };
/** The engine in a worker made from this script; in the page where there are none. */
function hire(base: string, src: string, escape: string, say: (s: Say) => void): Engine {
  const here = () => engine(base, say);
  if (!src || !escape || typeof Worker === 'undefined') return here();
  let w: Worker, plain: Engine | null = null, last: Ask | null = null, heard = false;
  try { w = new Worker(src); } catch { return here(); }
  w.onmessage = (e: MessageEvent<Say>) => { heard = true; say(e.data); };
  w.onerror = () => { if (!heard && !plain) { w.terminate(); plain = here(); if (last) plain.ask(last); } };
  const post = (c: Call) => w.postMessage(c);
  post({ m: 'start', base, esc: escape });
  return { ask(a) { last = a; if (plain) plain.ask(a); else post({ m: 'ask', a }); }, more(id, from) { if (plain) plain.more(id, from); else post({ m: 'more', id, from }); }, cmds(id, from) { if (plain) plain.cmds(id, from); else post({ m: 'cmds', id, from }); }, sigs(id, names, all) { if (plain) plain.sigs(id, names, all); else post({ m: 'sigs', id, names, all }); }, quotes(id, names) { if (plain) plain.quotes(id, names); else post({ m: 'quotes', id, names }); }, warm(name) { if (plain) plain.warm(name); else post({ m: 'warm', name }); }, stop() { w.terminate(); } };
}

// --- the page ---

/** What `now.json` says: where the data is and the scripts that read it. */
interface Now { data: string; scripts: string[] }
const LOADED = 'satex-db-scripts';
/** Loads the page again where other scripts read the data now; once for the same ones, a mirror may still send the old page. */
function outdated({ scripts }: Now): boolean {
  const mine = [...document.scripts].map((s) => s.src);
  if (scripts.every((name) => mine.some((src) => src.endsWith(`/${name}`)))) return false;
  try {
    if (sessionStorage.getItem(LOADED) !== scripts.join()) {
      sessionStorage.setItem(LOADED, scripts.join());
      location.reload();
    }
  } catch { /* without storage it could load for ever */ }
  return true;
}
const RENEWED = 5 * 60 * 1000; // milliseconds between two looks for other data
const AGAIN = '<button type="button" data-again>Try again</button>';
const LOST = `<p>The data is not available. ${AGAIN}</p>`;
const SOURCE = typeof document === 'undefined' ? '' : (document.currentScript as HTMLScriptElement | null)?.src ?? '';

/** A filter as it is written in the box. */
const written = ([k, v]: Chip) => { const not = v[0] === '!' ? '-' : '', w = not ? v.slice(1) : v, f = k === 'in' ? 'in' : Object.keys(FIELDS).find((n) => FIELDS[n][0] === k); return f ? `${not}${f}:${/\s/.test(w) ? `"${w}"` : w}` : ''; };

function page(o: PageOptions): void {
  const $ = <T extends HTMLElement>(s: string) => o.root.querySelector(s) as T;
  const view = $('#tl-view'),
    input = $<HTMLInputElement>('#tl-search'),
    tip = $('#tl-tip'),
    box = $('#tl-box'),
    legend_ = $('#tl-legend'),
    offers_ = $('#tl-offers'),
    clear = $('#tl-clear'),
    paint_ = $('#tl-paint'),
    wrong = $('#tl-wrong'),
    help = $<HTMLDialogElement>('#tl-help');
  /** The query in colours, behind the letters typed. */
  let bad: string[] = [];
  const paint = () => {
    const l = pieces(input.value), any = l.some((b) => b.not || (b.k !== 'word' && b.k !== 'gap'));
    paint_.innerHTML = any || bad.length ? l.map((b) => { const cut = b.k === 'field' ? b.t.indexOf(':') + 1 : b.not ? 1 : 0, look = bad.includes(b.t) ? ' class="tl-p-bad"' : ''; return `<span${look}>${b.k === 'gap' ? esc(b.t) : `${cut ? `<i class="tl-p-${b.not ? 'not' : 'field'}">${esc(b.t.slice(0, cut))}</i>` : ''}<i class="tl-p-${b.k}">${esc(b.t.slice(cut))}</i>`}</span>`; }).join('') : '';
    input.classList.toggle('tl-painted', paint_.innerHTML !== '');
    paint_.scrollLeft = input.scrollLeft;
  };
  for (const e of ['input', 'scroll', 'keyup', 'select']) input.addEventListener(e, () => { if (e === 'input') bad = []; paint(); });
  let base = new URL(o.base, location.href).href, data = store(base, () => renew()), turn = 0, plots: Plots = {}, html = '', shown = 0, waits = false, groups_: Shown[] = [], offered: Offer[] = [];
  // a phone has room for the names of the groups alone
  const phone = matchMedia('(max-width: 48rem)').matches, folds = new Map<string, boolean>();
  const folded = ({ name, few }: Shown) => folds.get(name) ?? (phone || few !== undefined);
  // how far each address was scrolled, how many rows it showed and which link was followed, for Back
  const seen = new Map<string, { y: number; n: number; g?: number; all?: boolean; at?: string }>();
  // a search in the query (`?q=tikz&topic=font`) is the same as one behind the `#`
  const asked = new URLSearchParams(location.search), theme = asked.get('theme');
  asked.delete('theme');
  if (!location.hash && ['q', 'p', 'y', 'v', ...KINDS].some((k) => asked.has(k))) history.replaceState(null, '', `${location.pathname}${theme ? `?theme=${encodeURIComponent(theme)}` : ''}#${asked}`);
  let here = location.hash, way: 'type' | 'step' | 'new' | 'stay' = 'new', from = 0;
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
  let grows = false;
  /** Asks with `ask` for what the elements in view need, together, by their `data-KEY`. */
  const inView = (key: string, ask: (names: string[]) => void) => {
    let want: string[] = [];
    const flush = () => { if (want.length) ask(want); want = []; };
    return new IntersectionObserver((seen, self_) => {
      for (const { target, isIntersecting } of seen) {
        if (!isIntersecting) continue;
        self_.unobserve(target);
        if (!want.length) setTimeout(flush, 0);
        want.push((target as HTMLElement).dataset[key]!);
      }
    }, { rootMargin: '300px' });
  };
  const sigs = inView('sig', (names) => hand.sigs(turn, names, false)), quotes = inView('quote', (names) => hand.quotes(turn, names));
  const options = inView('models', () => models_());
  const unsigned = () => view.querySelectorAll('[data-sig]').forEach((li) => sigs.observe(li));
  const unquoted = () => view.querySelectorAll('[data-quote]').forEach((row) => quotes.observe(row));
  const most = new IntersectionObserver((l) => { if (l.some((e) => e.isIntersecting)) furthest(); }, { rootMargin: '800px' }), listed = () => view.querySelector('.tl-which ul')?.children.length ?? 0;
  /** The next commands; once asked for, the rest follows the reader. */
  const furthest = () => { if (!grows) { grows = true; hand.cmds(turn, listed()); } };
  const checked = new Map<string, Promise<string>>();
  const check = (name: string) => { let p = checked.get(name); if (!p) checked.set(name, p = fetch(CHECK + name, { signal: AbortSignal.timeout(5000), credentials: 'omit' }).then((r) => r.ok ? r.text() : '').catch(() => '')); return p; };
  /** What the check of the mirrors says of what is shown; nothing where it is not reached. */
  const mirrored = async () => {
    const at = view.querySelector('.tl-dist-at')?.textContent, id = turn, facts = view.querySelector('.tl-facts');
    if (!(at && facts) && location.hash.length > 1) return;
    const all = await check('mirrors.csv'), day = table(all).map((m) => m.checked ?? '').sort().at(-1)?.slice(0, 10) ?? '';
    const put_ = at ? /^\d{4}-\d\d-\d\d$/.test(day) ? differing(await check(`history/${day}-files.csv`), at, day) : '' : mirrors(all);
    if (put_ && id === turn && !view.querySelector('.tl-mirrors, #s-mirrors')) (at ? view.querySelector('.tl-facts') : view.querySelector('.tl-lists'))?.insertAdjacentHTML('afterend', put_);
  };
  /** Fills the section of the options, whose file, release and option the address names. */
  const models_ = () => {
    const at = view.querySelector<HTMLElement>('[data-models]'), name = at?.dataset.models ?? '';
    if (!at) return;
    const { file = at.dataset.main!, as = '', o: feature = '' } = state();
    const link_ = (p: { file: string; year: string; feature: string }) =>
      link({ p: at.dataset.page!, s: 'options', file: p.file, as: p.year, ...(p.feature ? { o: p.feature } : {}) });
    self.satexOptions.attach(at, (older) => data.get(`${older ? 'h' : 'm'}/${path(name)}.json`), { file, year: as, feature }, link_, (p: Parameters<typeof link_>[0]) => {
      history.replaceState(null, '', link_(p));
      here = location.hash;
    });
  };
  const nameOfPart = (part: HTMLDetailsElement) => part.id || (part.querySelector('summary')?.textContent ?? '');
  const opened = () => [...view.querySelectorAll<HTMLDetailsElement>('details[open]')].map(nameOfPart);
  const put = (v: View) => {
    if (v.html === html) return;
    const had = view.contains(document.activeElement) ? document.activeElement! : null, on = had?.tagName === 'H2' ? 'h2' : had?.hasAttribute('href') ? `a[href="${CSS.escape(had.getAttribute('href')!)}"]` : '';
    const open = way === 'stay' ? opened() : [];
    tip.hidden = true;
    more.disconnect(); sigs.disconnect(); most.disconnect();
    grows = false;
    quotes.disconnect(); options.disconnect();
    plots = v.plots ?? {};
    view.innerHTML = html = v.html;
    for (const part of view.querySelectorAll('details')) if (open.includes(nameOfPart(part))) part.open = true;
    draw();
    shown = view.querySelectorAll('.tl-results tbody tr').length;
    const next = shown && view.querySelector('.tl-more');
    if (next) more.observe(next);
    unsigned();
    mirrored();
    unquoted();
    // the address of an option leads there, else they are read when they come into view
    const models = view.querySelector('[data-models]');
    if (state().o || state().s === 'options') models_();
    else if (models) options.observe(models);
    const rest = listed() > GROUPS_ && view.querySelector('.tl-most');
    if (rest) most.observe(rest);
    if (on) view.querySelector<HTMLElement>(on)?.focus({ preventScroll: true });
    const box_ = view.querySelector<HTMLInputElement>('#tl-only');
    held ||= had?.id === 'tl-only';
    if (box_ && only) { box_.value = only; if (held) box_.focus({ preventScroll: true }); narrow(); }
    if (box_) held = false;
    document.title = `${v.title ? `${v.title} · ` : ''}TeX Live and CTAN · SaTeX`;
  };
  const drawn_ = new Map<HTMLElement, string>();
  const set_ = (at: HTMLElement, now: string) => {
    if (drawn_.get(at) === now) return;
    drawn_.set(at, now);
    at.innerHTML = now;
  };
  const filters = () => {
    const on = document.activeElement as HTMLElement | null, held = legend_.contains(on) ? { ...on!.dataset } : null;
    const same = (b: HTMLElement) => (['filter', 'all', 'fold'] as const).every((k) => b.dataset[k] === held![k]);
    set_(offers_, offerRow(offered));
    set_(legend_, filterRows(groups_, folded));
    if (held) ([...legend_.querySelectorAll('button')].find(same) ?? input).focus({ preventScroll: true });
  };
  /** Takes the filters that are off, or drops all where none is. */
  const toggle = (filters: Shown['filters']) => {
    const s = state(), of = new Set(filters.map((f) => f.of.slice(0, 2).join('\n')));
    const off = filters.filter((f) => !f.on).map((f): Chip => [f.of[0], f.of[1]]);
    go(s.q, off.length ? [...s.chips, ...off] : s.chips.filter((c) => !of.has(c.join('\n'))), true, s.sort, true);
  };
  const say = (s: Say) => {
    if (s.gone) renew();
    if (s.id !== turn) return;
    if (s.take) {
      if (input.value !== s.take.from && input.value.trim() !== s.take.from.trim()) return;
      const back = input.value.length - (input.selectionStart ?? 0), on = document.activeElement === input;
      input.value = s.take.q;
      if (on) input.setSelectionRange(Math.max(0, input.value.length - back), Math.max(0, input.value.length - back));
      history.replaceState(null, '', search_(s.take.q, s.take.chips, state().sort) || location.pathname + location.search);
      here = location.hash;
      clear.hidden = false;
      paint();
      return;
    }
    if (s.wrong) {
      bad = s.wrong.map((w) => w[0]);
      const html_ = s.wrong.map(([t, says, better]) => `${esc(says)}${better ? ` → <button type="button" data-was="${esc(t)}" data-put="${esc(better)}">${esc(better)}</button>` : ''}`).join(' · ');
      if (wrong.innerHTML !== html_) wrong.innerHTML = html_;
      wrong.hidden = !html_;
      paint();
    }
    if (s.failed) {
      renew().then((other) => { if (!other && s.id === turn) view.innerHTML = html = LOST; });
      return;
    }
    if (s.legend) { groups_ = s.legend; offered = s.offers ?? []; filters(); }
    // the page there stays until the whole one of the new data is
    if (s.view && (way !== 'stay' || s.done)) {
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
    if (s.cmds !== undefined) {
      const rest = view.querySelector<HTMLElement>('.tl-most'), at = document.activeElement === rest ? listed() : -1;
      grows = false;
      view.querySelector('.tl-which ul')?.insertAdjacentHTML('beforeend', s.cmds);
      html = '';
      seen.set(here, { n: ROWS, ...seen.get(here), y: scrollY, g: listed() });
      if (at >= 0) view.querySelectorAll<HTMLElement>('.tl-which li')[at]?.querySelector('a')?.focus({ preventScroll: true });
      most.disconnect();
      if (s.cmdsEnd) rest?.remove(); else if (rest) most.observe(rest);
      unsigned();
    }
    if (s.near !== undefined) {
      for (const [i, place] of ['.tl-near', '.tl-to-near'].entries()) {
        const at = view.querySelector(place);
        if (at) at.innerHTML = s.near[i]!;
      }
      html = '';
      unsigned();
    }
    for (const [name, text] of s.sigs ?? []) {
      const li = [...view.querySelectorAll<HTMLElement>('.tl-which li')].find((e) => e.dataset.sig === name || e.dataset.all === name), on = li?.contains(document.activeElement) ? Math.max(0, [...li.querySelectorAll('a, button')].indexOf(document.activeElement!)) : -1;
      if (!li) continue;
      li.innerHTML = text;
      delete li.dataset.sig; delete li.dataset.all;
      if (on >= 0) li.querySelectorAll<HTMLElement>('a, button')[on]?.focus({ preventScroll: true });
    }
    for (const [name, text] of s.quotes ?? []) {
      const e = view.querySelector<HTMLElement>(`[data-quote="${CSS.escape(name)}"]`), cut = text.indexOf('\n');
      if (e && Number(text.slice(0, cut)) > Number(e.dataset.words)) { e.innerHTML = text.slice(cut + 1); delete e.dataset.quote; }
    }
  };
  let answered = 0;
  const hired = () => hire(base, SOURCE, document.querySelector<HTMLScriptElement>('script[src*="escape"]')?.src ?? '', say);
  let hand = hired();
  /** Asks again for what is shown, at the place it is shown. */
  const again = () => {
    hand.stop();
    hand = hired();
    way = 'stay';
    show();
  };
  let asking: Promise<boolean> | null = null;
  /** Goes on with the data that replaced the page's own, if other data is there now. */
  const renew = (): Promise<boolean> => {
    const ask = async () => {
      const now: Now | null = await fetch('now.json', { cache: 'no-cache' }).then((r) => (r.ok ? r.json() : null)).catch(() => null);
      const newest = now ? new URL(now.data, location.href).href : base;
      const other = !!now && newest !== base && !outdated(now);
      if (other) {
        base = newest;
        data = store(base, () => renew());
        again();
      }
      return other;
    };
    asking ??= ask().finally(() => { asking = null; });
    return asking;
  };
  setInterval(() => { if (!document.hidden) renew(); }, RENEWED);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) renew(); });

  const show = () => {
    const hash = location.hash, s = state(), kept = seen.get(hash);
    document.documentElement.classList.toggle('tl-deep', hash.length > 1);
    here = hash;
    from = way === 'stay' ? scrollY : way === 'step' ? kept?.y ?? 0 : 0;
    waits = false;
    // while a key is typed the box is the person's
    if (way !== 'type' && way !== 'stay' && input.value.trim() !== s.q.trim()) input.value = s.q;
    paint();
    clear.hidden = !input.value && !s.chips.length;
    const back = way === 'step' ? kept : way === 'stay' ? { n: Math.max(shown, ROWS), g: listed() || undefined } : undefined;
    hand.ask({ id: ++turn, hash, n: back?.n ?? ROWS, all: !!kept?.all, g: back?.g, typed: way === 'type' || way === 'stay' });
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
    const sort = t.closest('[data-sort]'),
      chip = t.closest<HTMLElement>('.tl-chip'),
      all = t.closest<HTMLElement>('.tl-all'),
      fold = t.closest<HTMLElement>('.tl-fold'),
      offer = t.closest<HTMLElement>('.tl-offer'),
      tool = t.closest<HTMLElement>('[data-tool]'),
      s = state();
    // a filter taken stands for the words that found it
    if (t.closest('[data-again]')) again();
    else if (offer) { const [k, v] = offered[Number(offer.dataset.o)], l = pieces(input.value.trim()), q = l.some((b) => b.k === 'field') ? `${l.slice(0, -1).map((b) => b.t).join('').trim()} `.trimStart() : ''; input.value = q; go(q, [...s.chips, [k, v]], true, '', true); input.focus({ preventScroll: true }); }
    else if (chip) {
      const is = ({ of: [k, v] }: Shown['filters'][number]) => `${k}:${v}` === chip.dataset.filter;
      toggle(groups_.flatMap((g) => g.filters.filter(is)));
    }
    else if (all) toggle(groups_.find((g) => g.name === all.dataset.all)!.filters);
    else if (fold) {
      folds.set(fold.dataset.fold!, fold.ariaExpanded === 'true');
      filters();
    }
    else if (t.closest('#tl-ask')) help.showModal();
    else if (t.closest('[data-put]')) { const b = t.closest<HTMLElement>('[data-put]')!, q = `${pieces(input.value).map((p) => p.t === b.dataset.was ? b.dataset.put : p.t).join('').trim()} `; input.value = q; go(q, s.chips, false, s.sort, true); input.focus(); }
    else if (t.closest('#tl-clear')) { input.value = ''; go('', [], true); input.focus(); }
    else if (sort) go(s.q, s.chips, false, sort.getAttribute('data-sort')!, true);
    else if (tool) save(tool.closest<HTMLElement>('[data-fig]')!.dataset.fig!, tool.dataset.tool === 'raw');
    else if (t.closest('[data-near]')) {
      const near = view.querySelector('.tl-near'), bar = o.root.querySelector('#tl-top');
      const covered = bar && getComputedStyle(bar).position === 'sticky' ? bar.clientHeight : 0;
      // rows between get their height only when they come near the view, some frames later
      const there = (frames: number) => {
        if (near) scrollBy({ top: near.getBoundingClientRect().top - covered, behavior: 'instant' });
        if (frames) requestAnimationFrame(() => there(frames - 1));
      };
      there(12);
    }
    else if (t.closest('.tl-most')) furthest();
    else if (t.closest('[data-by]')) { const li = t.closest('li')!, name = t.closest<HTMLElement>('[data-by]')!.dataset.by!; li.dataset.all = name; hand.sigs(turn, [name], true); }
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
      for (const f of s.querySelectorAll<HTMLDetailsElement>('.tl-family')) { f.hidden = !f.querySelector('.tl-cmd:not([hidden])'); f.open = q !== ''; }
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
    const k = e as KeyboardEvent, key = k.key, hits = [...view.querySelectorAll<HTMLAnchorElement>('.tl-which li .tl-sig, .tl-results th > a')], row = hits.indexOf(document.activeElement as HTMLAnchorElement), s = state();
    if (e.target === input) {
      if (key === 'ArrowDown' && hits.length) hits[0].focus();
      else if (key === 'Enter' && !k.isComposing) {
        // a filter at the end is taken, one half written by its first value; else the first hit opens
        const end = pieces(input.value.trim()).at(-1), first = offers_.querySelector<HTMLElement>('.tl-offer');
        if (end?.k !== 'field') hits[0]?.click(); else if (end.open || !first) { if (end.v) { input.value = `${input.value.trim()} `; go(input.value, s.chips, false, s.sort, true); } } else first.click();
      }
      else if (key === 'Escape' && (input.value || s.chips.length)) { input.value = ''; go('', [], true); }
      else if (key === 'Backspace' && s.chips.length && input.selectionStart === 0 && input.selectionEnd === 0) {
        // the last filter goes back into the box as text, marked: once more, and it is gone
        const t = written(s.chips.at(-1)!);
        input.value = t + (input.value ? ` ${input.value}` : '');
        go(input.value, s.chips.slice(0, -1), true, s.sort, true);
        input.setSelectionRange(0, t.length);
      }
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
  help.querySelector('dl')!.innerHTML = Object.entries(FIELDS).filter(([, f]) => f[2]).map(([, [, eg, says]]) => `<div><dt><button type="button" data-try="${esc(eg)}">${esc(eg)}</button></dt><dd>${esc(says)}</dd></div>`).join('');
  help.addEventListener('click', (e) => {
    const t = e.target as HTMLElement, b = t.closest<HTMLElement>('[data-try]');
    if (b) { help.close(); input.value = `${b.dataset.try!} `; go(input.value, [], true, '', true); input.focus(); } else if (t === help || t.closest('[data-shut]')) help.close();
  });
  if (document.activeElement === input) hand.warm();
  show();
}

self.satexTexlive = {
  sound,
  decode,
  search,
  named,
  offers,
  arguments: arguments_,
  groups,
  groupsOf,
  line,
  find,
  read,
  pieces,
  marked,
  written,
  mirrors,
  differing,
  history: history_,
  stem: wordStem,
  passage: (d: Data, q: string, x: Extra, text: string) => passage(text, meant(d, q, x))?.html,
  hue,
  group: (topic: string) => groupOf(topic)[0],
  related,
  shard,
  shares,
  chipText,
  size: size_,
  filterGroups,
  filterRows,
  addressOf,
  holder,
  nearest,
  drawn,
  numbers,
  csv,
  overview,
  release,
  pkg,
  page,
  store,
  Letters,
};

if (typeof document === 'undefined' && 'importScripts' in self) {
  let mine: Engine;
  addEventListener('message', (e: MessageEvent<Call>) => {
    const c = e.data;
    if (c.m === 'start') { (self as unknown as { importScripts(url: string): void }).importScripts(c.esc); mine = engine(c.base, (s) => (self as unknown as { postMessage(s: Say): void }).postMessage(s)); }
    else if (c.m === 'ask') mine.ask(c.a); else if (c.m === 'more') mine.more(c.id, c.from); else if (c.m === 'cmds') mine.cmds(c.id, c.from); else if (c.m === 'sigs') mine.sigs(c.id, c.names, c.all); else if (c.m === 'quotes') mine.quotes(c.id, c.names); else mine.warm(c.name);
  });
}
