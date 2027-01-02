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
/** The kind, the message, what it needs, and what the TeX of the release says. */
type Stopped = [string, string, string?, string?];
interface Common { loads?: { packages: number; years: number[]; ok: number[]; bad: number[]; names?: [string, Record<string, string | Stopped>][] }; changes?: { packages: number; pairs: { from: number; to: number; lost: number; altered: number; grew: number; gone: number; added: number }[]; rows?: Moved[] } }
type Moved = [name: string, from: number, to: number, gone: number, changed: number, added: number];
interface SatRelease { ok: number; bad: number; findings?: number; packages?: number }
interface SatStats {
  years?: Record<string, 'run' | 'list'>;
  used?: [string, number][];
  releases?: (SatRelease | null)[]; note?: string; common?: Common;
  cover?: [number, number]; linted?: number; tl?: number; machine?: string; rules?: [string, number, number][]; severity?: Record<string, number>;
  tagging?: Record<string, number>;
  broken?: Broken[];
  options?: string[];
  clash?: [number, number];
}
interface Map_ { nodes: string[]; used: number[]; edges: [number, number][]; more: [number, number][]; at: [columns: number, rows: number, at: ([number, number] | null)[]][] }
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
interface Index {
  kinds?: string[];
  formats?: string[];
  engines?: [format: string, programs: string[], analyzed: number][];
  programs?: [engine: string, programs: string[], loads: number][];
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
  /** The day of the last version, in days since 1970, null where at most its year is known. */
  changed: number | null;
}
interface Part { p: Pkg; file: string }
interface Data extends Omit<Index, 'packages'> {
  packages: Pkg[];
  byName: Map<string, Pkg>;
  byFile: Map<string, Part[]>;
  stats: Stats;
}
type Rows = Record<string, number[]>;
interface Lists {
  programs?: Rows;
  common?: { loads?: number[]; changes?: number[]; bad?: Rows; open?: Rows; changed?: Rows };
  bad?: Rows;
  rules?: Rows;
  broken?: Rows;
  engines?: Record<string, Partial<Record<Answer, number[]>>>;
  loads?: Rows;
  options?: Rows;
  mentions?: Rows;
  usedby?: Rows;
  people?: Rows;
  tagging?: Rows;
  folders?: Rows;
  severity?: Rows;
  clash?: number[];
  redefines?: Record<string, [row: number, file: string, line: number][]>;
  superseded?: number[];
}
type Names = Record<string, number[]>;
type Past = Record<string, [row: number, came: Span, went: Span | 0, changed: Span[]][]>;
type Span = [before: number, after: number];
interface Extra { cols?: string[]; past?: Past | null; ever?: Names; year?: number; sigs?: Map<string, Map<string, Cmd>>; loads?: Map<string, Set<string>>; text?: Record<string, string>; index?: Index_ | null; quotes?: Map<string, [string, string, string][]>; names?: Names; inside?: Record<string, Record<string, string[]>>; cut?: boolean; lists?: Lists | null; quick?: boolean }
type Chip = [string, string];
interface Hit { p: Pkg; tier: number; why: string; as?: string; score?: number }
interface NameHit { name: string; p: Pkg; note?: string; near?: boolean }
interface Group { name: string; by: Pkg[]; notes?: Map<Pkg, string>; near?: boolean }
const byTold = ({ told = [] }: { told?: string[] }) => new Map(told.map((name, i) => [name, told.length - i]));
interface Detail {
 told?: string[];  v: (string | null)[]; r: (number | null)[]; s?: (number | null)[]; d?: string[]; n?: (number | null)[]; c?: (number | null)[]; files?: string[]; run?: number; docs?: [string, string][];
  ch?: Record<string, string[]>;
  ctan?: string;
  onCtan?: string;
  catalogue?: string;
  also?: string;
  contact?: Record<string, string>;
  fc?: Record<string, [string[], string[]]>;
  deps?: string[];
  needed?: string[];
  in?: string;
  until?: number;
  key?: string;
  open?: string;
  why?: string;
  title?: string;
  url?: string;
  ship?: Record<string, Ship>;
  authors?: [name: string, active: number][];
  since?: string;
  long?: string;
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
  o?: number[];
  /** Where alone it works: environments, and commands whose argument or group it is. */
  in?: string[];
  /** The key families its argument reads: its options are the package's `keys` of them. */
  fam?: string[];
  /** The name has another meaning outside `in`, and the places where it means something else. */
  again?: 1;
  also?: string[];
}
type Place_ = [path: string, line?: number];
interface Issue { k: string; t?: string; n?: string; other?: string; how?: string; at?: Place_; theirs?: Place_; args?: boolean }
interface Key { n: string; kind?: string; type?: string; default?: string | 1; initial?: string; choices?: string[]; doc?: string; needs?: string[]; not?: string[]; loads?: string | string[] }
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
interface Own extends Pick<Sat, 'ident' | 'loads' | 'works' | 'ran' | 'tls'> {
  engines?: Record<string, string>;
  versions?: Record<string, string>;
  users: string[];
}
interface Sat {
  tl?: number; main?: string; ident?: string; run?: { steps?: number; ms?: number; rel?: number; complete?: boolean; stopped?: string; lintMs?: number }; files?: string[]; cmds?: Cmd[]; changed?: Cmd[] | 'unchecked'; only?: string; runsin?: string[] | null; shell?: boolean | null; built?: boolean | null; works?: Record<string, string>; ran?: (number | string)[];
  modeled?: string[];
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
  /** How a file not loaded by its name is loaded, what the main one asks for first, and what it launches. */
  via?: Record<string, string>;
  demands?: string;
  programs?: { run: string[]; asks: boolean; allowed: boolean | null };
  /** Commands with an argument that were not tried for the places they work in. */
  untried?: number;
  lint?: [string, string, string, number, string][];
  lintAll?: number;
  issues?: Issue[];
  tls?: Record<string, Change>;
}
interface Step { year: number; until: number; version: string; date: string; state: '' | 'first' | 'added' | 'updated' | 'same' | 'removed'; came: string[]; went: string[]; what: string[] | null }
type ChangeKind = 'added' | 'updated' | 'removed';
interface PageOptions { root: HTMLElement; base: string }
interface Lookup { commands: { name: string; by: string[] }[]; packages: { name: string; short: string }[] }
interface Api {
  find_(base: string): (q: string) => Promise<Lookup>;
  decode(i: Index, files?: string[], short?: string[]): Data; search(d: Data, q: string, chips?: Chip[], x?: Extra): Hit[]; named(d: Data, q: string, names: Names): NameHit[]; offers(d: Data, q: string, chips: Chip[], x?: Extra): Chip[]; arguments(use: string): string; mirrors(text: string): string; differing(text: string, at: string, date: string): string; groups(l: NameHit[]): Group[]; find(d: Data, q: string, c: Chip[], x: Extra, sort: string): Found; read(d: Data, q: string, x?: Extra): Query; marked(t: string, q: string): string; line(g: Group, x: Extra, all?: boolean): string; askedOption(q: string): { name: string; typed: string } | null; optionsOf(s: Sat, c: Cmd): Key[]; optionsView(p: Pkg, c: Cmd, l: Key[], typed: string, known?: boolean): View;
  card(d: Data, p: Pkg, lists?: Lists | null): string;
  engine(base: string, say: (s: Say) => void): Engine;
  history(d: Data, p: Pkg, x: Detail): Step[];
  stem(word: string): string;
  passage(d: Data, q: string, x: Extra, text: string): string | undefined;
  startOf: typeof startOf;
  results: typeof results; stepped: typeof stepped; foldedAtFirst: typeof foldedAtFirst; moved: typeof moved; picker: typeof picker; rows: typeof rows; sorted: typeof sorted;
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
  store(url: string, gone: () => void, tell?: (a: Arriving) => void, broke?: (file: string) => void): Store;
  arrival: typeof arrival;
  Letters: typeof Letters;
  groupsOf: typeof groupsOf;
  sound(t?: string): string; drawn(s: Spec, w: number): string; numbers(s: Spec): (string | number)[][]; csv(rows: (string | number)[][]): string; overview(d: Data): View; release(d: Data, year: number, open: string): View; pkg(d: Data, p: Pkg, x: Detail | null, s?: Sat | null): View; page(o: PageOptions): void;
}
declare global { interface Window { satexTexlive: Api } }

/** The file of a package's details. */
const shardOf = (d: Data, p: Pkg) => `d-${shard(p.where === 4 ? p.name.replaceAll('/', '~') : p.name, d.shards)}.json`;
/** A package's commands that are still on their way. */
const COMING = 'coming';
const CHANGES: ChangeKind[] = ['added', 'updated', 'removed'], ROWS = 24, CMDS = 200, GROUPS_ = 40, FEW = 6;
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

const mark = (shape: string, colour: string) => `tl-q tl-${shape} tl-k-${colour}`;
/** The marker of each kind of filter; a kind that is not named has a circle. */
const SHAPES: Record<string, string> = {
  kind: 'square', format: 'diamond', engine: 'hexagon', sole: 'hexagon', ships: 'circle', lacks: 'circle', state: 'circle',
  new: 'chevron', since: 'chevron', gone: 'chevron', broken: 'chevron', options: 'chevron', dated: 'chevron',
  has: 'triangle', severity: 'triangle', rule: 'triangle', bad: 'triangle', fails: 'triangle', same: 'triangle',
  topic: 'tab',
};
const shapeOf = (kind: string) => SHAPES[kind] ?? 'circle';
const GROUPS: [string, string, RegExp][] = [
  ['tagged PDF', 'green', /^tagged-pdf$|^accessib/], ['tagged in part', 'amber', /^tagged-pdf-part/], ['not tagged', 'red', /^tagged-pdf-/],
  ['fonts', 'violet', /^font|^(?:mf|metafont|typeface|calligraphy|symbol)/],
  ['graphics', 'magenta', /graphic|^pgf|pstricks|diagram|colou?r|^(?:tree|decoration|picture|boxing|plot|chart|mp-|metapost|presentation|poster|games|barcode)/],
  ['science', 'teal', /^(?:maths?|physics|chemi|calculation|numbers|engineering|biology|linguistic|computer|statist|algorithm|theorem|units|proof|logic|electr|astronomy|listing)/],
  ['languages', 'green', /lingual|^(?:chinese|japanese|korean|french|german|greek|latin|arabic|hebrew|cyrillic|russian|english|spanish|italian|persian|turkish|vietnamese|thai|dutch|polish|czech|hyphenation|unicode|cjk|indic|devanagari|bengali|tibetan|albanian|amharic|basque|breton|catalan|coptic|icelandic|sanskrit|urdu|marathi|mongolian|kurdish|slovak|welsh|translation|bidi|other-lang)|(?:ian|ish)$/],
  ['programming', 'grey', /^(?:macro|lua|use-lua|keyval|debug|package|latex3|latex-devel|ext-code|exec|data|file|version|pars|program|prepro|cond|env-query|io-|log-|string|litprog|csv|db-|optimise|compilation|counter|code|pseudocode|synt|verbatim|shortcut|typeset-tool|etex|random|install|bugfix|metadata|parallel$)/],
  ['documents', 'blue', /^(?:class|doc|diss|journal|book|exam|exercise|letter|cv|notes|bib|layout|table|list|float|index|glossary|footnote|label-ref|toc|headline|humanities|teaching|editorial|collection|date-time|std-conform|sectioning|heading|verse|critical|legal|calendar|form|recipe|music|page|text-|typeset|align|multicol|titlepage|abstract|appendix|acronym|abbrev|caption|quot|subfloat|tut|report|cover|cite|crit|ref-|review|proposal|material|magazine|publi|book|ebook|line-|marginal|geometry|line-nos|endnote|outline|card|parallel|dictionary|theology|philosophy|emphasis|underline|watermark|logo)/],
];
const groupOf = (topic: string) => GROUPS.find(([, , re]) => re.test(topic)) ?? ['other', 'grey', /./];
const family = (n: string) =>
  /lua/.test(n)
    ? 'magenta'
    : /xe/.test(n)
    ? 'violet'
    : /^e?u?p(?:la)?tex|^platex/.test(n)
    ? 'green'
    : /context/.test(n)
    ? 'brown'
    : /^latex|pdf/.test(n)
    ? 'blue'
    : /plain|generic|^(?:op|ams)?tex$/.test(n)
    ? 'teal'
    : 'grey';
const severe = (s: string) => /^error/.test(s) ? 'red' : /^warn/.test(s) ? 'amber' : 'blue';
const tagged = (s: string) => /^(?:compatible|supported)/.test(s) ? 'green' : /^part/.test(s) ? 'amber' : /incompatible|unsupported/.test(s) ? 'red' : 'grey';
const hue = ([kind, value]: Chip) => mark(shapeOf(kind), value[0] === '!' ? 'grey' : colour(kind, value));
function colour(k: string, v: string): string {
  switch (k) {
    case 'state': return LOOK[STATES.indexOf(v)] ?? 'grey';
    case 'kind': return WHATS[v]?.[1] ?? 'grey';
    case 'ships': case 'new': case 'since': return 'green';
    case 'topic': return groupOf(v)[1];
    case 'tagging': return tagged(v);
    case 'format': case 'engine': case 'sole': return family(v.toLowerCase());
    case 'severity': return severe(v);
    case 'fails': case 'bad': return 'red';
    case 'has': return v === 'clean' ? 'green' : v === 'open' || v === 'foreign' || v === 'unloadable' ? 'grey' : v === 'analyzed' || v === 'unlinted' ? 'blue' : 'amber';
    case 'broken': case 'options': case 'gone': return 'magenta';
    case 'rule': case 'dated': return 'amber';
    case 'same': return v.startsWith('bad') ? 'red' : v.startsWith('changed') ? 'amber' : 'grey';
    case 'day': case 'pkg': case 'loads': case 'usedby': return 'blue';
  }
  return 'grey';
}
const HAS: Record<string, string> = {
  findings: 'has findings',
  clean: 'no findings',
  analyzed: 'analyzed',
  unlinted: 'not linted yet',
  open: 'not analyzed yet',
  foreign: 'for a format SaTeX does not read',
  unloadable: 'no file for any engine',
  untagged: 'tagged PDF unknown',
  undated: 'last version without a date',
  clash: 'name clash',
  runs: 'runs programs',
  allowed: 'runs only programs TeX Live allows',
  beyond: 'runs programs TeX Live does not allow',
  superseded: 'loads a superseded package',
  replacement: 'has a successor',
};
const NEEDS_LISTS = new Set(['by', 'format', 'engine', 'sole', 'fails', 'unrun', 'bad', 'tagging', 'rule', 'severity', 'broken', 'options']);

const YEARLY = new Set(['bad', 'broken', 'options']);

const ENOUGH = 200, SOME = 50;
const squeeze = (s: string) => s.replace(/[-_\s.]/g, '');

function kindOf(name: string, files: string[], topics: string[]): string {
  const cls = files.filter((f) => f.endsWith('.cls')), sty = files.length - cls.length, on = (re: RegExp) => topics.some((t) => re.test(t));
  if (cls.some((f) => f.toLowerCase() === `${name}.cls`)) return 'class';
  if (files.length && files.filter((f) => /^beamer.*theme/.test(f)).length * 2 > files.length) return 'theme';
  if (cls.length && (!sty || on(/^class$/))) return 'class';
  if (on(/^font(?!enc|-use|-sel|-supp)/)) return 'font';
  if (on(/^bi(?:btex|blatex|blio)/) && !cls.length) return 'bib';
  return sty ? 'package' : 'other';
}
const WHATS: Record<string, [string, string]> = {
  package: ['Packages', 'blue'],
  class: ['Classes', 'teal'],
  theme: ['Themes', 'magenta'],
  font: ['Fonts', 'violet'],
  bib: ['Bibliography', 'green'],
  lang: ['Languages', 'green'],
  tool: ['Tools', 'grey'],
  doc: ['Manuals', 'blue'],
  other: ['Others', 'grey'],
};
/** What each program and format is, for who points at its name. */
const ABOUT: Record<string, string> = {
  latex: 'Lamport\'s macros over TeX, with document classes and packages',
  pdflatex: 'LaTeX run by pdfTeX, 8-bit fonts, writes PDF', xelatex: 'LaTeX run by XeTeX, Unicode and the fonts of the system', lualatex: 'LaTeX run by LuaTeX, Unicode, system fonts and Lua code',
  platex: 'LaTeX run by e-pTeX, for Japanese with vertical text', uplatex: 'LaTeX run by e-upTeX, for Japanese in Unicode',
  plain: 'Knuth\'s own small set of macros over TeX, without classes or packages',
  tex: 'Knuth\'s original program, writes DVI', pdftex: 'TeX that writes PDF, with microtypography', xetex: 'TeX with Unicode and the fonts of the system', luatex: 'pdfTeX with Unicode and Lua built in',
  ptex: 'TeX for Japanese, with vertical text', uptex: 'pTeX in Unicode, also for Chinese and Korean', euptex: 'upTeX with the extensions of e-TeX',
  amstex: 'Spivak\'s macros for mathematics over plain TeX, made for the AMS before amsmath',
  context: 'a system of its own beside LaTeX, by PRAGMA ADE, for full control of the layout',
  optex: 'plain TeX for LuaTeX by Petr Olšák, with fonts, colors, references and slides built in',
};
const about = (v: string) => ABOUT[v.toLowerCase().replace(/[^a-z]/g, '')];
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
        changed = 0,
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
        changed: changed || null,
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
  const parts = packages.filter((p) => p.where !== 1).flatMap((p) => p.files.map((file): Part => ({ p, file })));
  const classFirst = ({ file }: Part) => file.endsWith('.cls') ? 0 : file.endsWith('.sty') ? 1 : 2;
  parts.sort((a, b) => classFirst(a) - classFirst(b) || b.p.needed - a.p.needed);
  const byFile: Data['byFile'] = new Map();
  for (const part of parts) {
    for (const name of new Set([part.file, self.satexQuery.stem(part.file)].map((n) => n.toLowerCase()))) {
      byFile.set(name, [...byFile.get(name) ?? [], part]);
    }
  }
  return byFile;
}

function addressOf(d: Data, { p, file }: Part): string {
  const short = [self.satexQuery.stem(file), file].find((name) => {
    const found = holder(d, name);
    return found?.p === p && (found.file || mainFile(p)) === file;
  });
  return short ?? `${p.name}/${file}`;
}

const mainFile = (p: Pkg) => p.files.find((f) => self.satexQuery.stem(f).toLowerCase() === p.low) ?? (p.files.length === 1 ? p.files[0] : undefined);

function formatOf(d: Data, engine: string): [at: number, programs: string[]] {
  const all = d.engines ?? [], at = Math.max(0, all.findIndex(([, l]) => l.includes(engine)));
  return [at, all[at]?.[1] ?? []];
}
const programsOf = (d: Data, engine: string) => d.programs?.find(([name]) => name === engine)?.[1] ?? [engine];
function loading(d: Data, lists: Lists | null | undefined, engine: string): number[] | undefined {
  const of = programsOf(d, engine).flatMap((program) => lists?.engines?.[program] ?? []);
  return of.length ? of.flatMap((answers) => answers.ok ?? []) : undefined;
}
const waits = (d: Data, p: Pkg) =>
  p.cmds === null && (d.engines ? d.engines.some((e, i) => e[2] && p.loads >> i & 1) : p.loads > 0);
const iso = (day: number) => new Date(day * 864e5).toISOString().slice(0, 10);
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

/** Whether CTAN has it today, by itself or in a package of another name. */
const listed = (p: Pkg) => p.where === 0 || p.where === 1 || p.where === 3;
const shipped = (p: Pkg, k: number) => k === 0 ? p.where < 2 : (p.ships >> k - 1 & 1) === 1;

function keeps(d: Data, [kind, v]: Chip, lists?: Lists | null): ((p: Pkg) => boolean) | null {
  const at = d.years.indexOf(Number(v)), rows = (r?: number[]) => { if (!r) return null; const s = new Set(r); return (p: Pkg) => s.has(p.at); };
  switch (kind) {
    case 'state': return (p) => STATES[p.where] === v;
    case 'ships': case 'lacks': {
      const k = (d.dists ?? []).findIndex((x) => x.key === v), want = kind === 'ships';
      if (v === 'ctan') return (p) => listed(p) === want;
      return k < 0 ? null : (p) => shipped(p, k) === want;
    }
    case 'topic': { const t = d.topics.indexOf(v); return (p) => p.topics.includes(t); }
    case 'license': { const t = d.licenses.indexOf(v); return (p) => p.licenses.includes(t); }
    case 'in': return (p) => has(p, at);
    case 'new': return (p) => addedAt(p, at);
    case 'since': return (p) => at >= 0 && has(p, d.years.length - 1) && !has(p, at);
    case 'gone':
      return (p) => at > 0 && (p.present ? p.present >> at === 0 : p.where === 2 && at === d.years.length - 1);
    case 'dated': { const [a, b = a] = v.split('-').map(Number); return (p) => p.year >= a && p.year <= b && listed(p); }
    case 'has':
      if (v === 'runs' || v === 'allowed' || v === 'beyond') return lists?.programs ? rows(lists.programs[v]) : null;
      if (v === 'findings') return (p) => (p.finds ?? 0) > 0;
      if (v === 'clean') return (p) => p.finds === 0;
      if (v === 'unlinted') return (p) => p.cmds !== null && p.finds === null;
      if (v === 'analyzed') return (p) => p.cmds !== null;
      if (v === 'open') return (p) => p.where === 0 && waits(d, p);
      if (v === 'unloadable') return (p) => p.cmds === null && p.where === 0 && !p.loads;
      if (v === 'foreign') return (p) => p.where === 0 && p.cmds === null && p.loads > 0 && !waits(d, p);
      if (v === 'undated') return (p) => listed(p) && !(p.year > 1900);
      if (v === 'untagged') return (p) => p.where === 0 && p.files.length > 0 && !p.topics.some((t) => /^tagged-pdf/.test(d.topics[t]));
      if (v === 'replacement') {
        const old = new Set(d.stats.instead?.map(([name]) => name));
        return (p) => old.has(p.name);
      }
      return rows(lists?.[v as 'clash']);
    case 'kind': return v === 'class' ? (p) => p.what === v || p.files.some((f) => f.endsWith('.cls')) : v === 'package' ? (p) => p.what === v || (p.what === 'class' && p.files.some((f) => f.endsWith('.sty'))) : (p) => p.what === v;
    case 'format': {
      const l = [v, ...v === 'latex' || v === 'plain' ? ['generic'] : []], on = d.formats?.reduce((s, f, k) => l.includes(f) ? s | 1 << k : s, 0);
      return d.formats?.includes(v) ? (p) => (p.formats & on!) !== 0 : rows(lists?.folders?.[v] && l.flatMap((f) => lists.folders![f] ?? []));
    }
    // a program nobody ran keeps nothing: no answer is not a lack of data
    case 'engine': return lists?.engines ? rows(loading(d, lists, v) ?? []) : null;
    case 'sole': {
      const e = lists?.engines,
        ok = rows(loading(d, lists, v)),
        others = formatOf(d, v)[1].filter((k) => k !== v && e?.[k]).map((k) =>
          new Set([...e![k].fails ?? [], ...e![k].error ?? []])
        );
      return ok && others.length ? (p) => ok(p) && others.every((o) => o.has(p.at)) : null;
    }
    case 'unrun': {
      const programs = programsOf(d, v), of = programs.flatMap((program) => lists?.engines?.[program] ?? []);
      const bits = programs.reduce((mask, program) => mask | 1 << formatOf(d, program)[0], 0);
      const run = new Set(of.flatMap((e) => (['ok', 'fails', 'error'] as Answer[]).flatMap((k) => e[k] ?? [])));
      return of.length ? (p) => p.where < 2 && (p.loads & bits) > 0 && !run.has(p.at) : null;
    }
    case 'day': return (p) => p.day !== null && iso(p.day).startsWith(v);
    case 'pkg': return (p) => p.name === v;
    case 'loads': return rows(lists?.loads?.[v]);
    case 'usedby': return rows(lists?.usedby?.[v]);
    case 'by': return rows(lists?.people?.[v]);
    case 'fails': return rows(lists?.engines?.[v]?.fails);
    case 'bad': return rows(lists?.bad?.[v]);
    case 'tagging': {
      if (!TAGGED.includes(v)) return rows(lists?.tagging?.[v]);
      const words = taggedRows(d, lists);
      return (p) => words[p.at] === v && p.files.length > 0;
    }
    case 'rule': return rows(lists?.rules?.[v]);
    case 'severity': return rows(lists?.severity?.[v]);
    case 'broken': return rows(lists?.broken?.[v]);
    case 'options': return rows(lists?.options?.[v]);
    case 'same': { const [k, y] = v.split('-'), l = lists?.common; return rows(y ? l?.[k as 'bad']?.[y] : l?.[k as 'loads']); }
  }
  return null;
}

type Group_ = { name: string; look: string; kinds: string[]; at(d: Data): Chip[] };
const chipsOf = (k: string, values: (string | number)[]) => values.map((v): Chip => [k, String(v)]);
/** A group of filters starts folded, but for Kind on a wide screen where nothing is searched: the results come first. */
const foldedAtFirst = (name: string, phone: boolean, searched = false) => phone || searched || name !== 'Kind';
/** How well a package works with tagged PDF. What nothing says is unknown, never unsupported. */
const TAGGED = ['supported', 'partly', 'unsupported', 'unknown'];
const taggedAs = (status: string) => taggedWords(status) === 'not supported' ? 'unsupported' : taggedWords(status) === 'partly supported' ? 'partly' : 'supported';
/** The word of each row: the LaTeX Project's status where the lists have it, else what CTAN's topics say. */
function taggedRows(d: Data, lists?: Lists | null): string[] {
  const said = new Map<number, string>();
  for (const [status, rows_] of Object.entries(lists?.tagging ?? {})) if (!/^un(known|checked)/.test(status)) for (const at of rows_) said.set(at, taggedAs(status));
  return d.packages.map((p) => {
    const topic = said.has(p.at) ? '' : p.topics.map((t) => d.topics[t]).find((n) => /^tagged-pdf/.test(n));
    return said.get(p.at) ?? (topic ? taggedAs(topic) : 'unknown');
  });
}
/** CTAN's topics, the most used first. The ones of tagged PDF have their own group. */
function topicsByUse(d: Data): Chip[] {
  const used = new Map<number, number>();
  for (const p of d.packages) for (const t of p.topics) used.set(t, (used.get(t) ?? 0) + 1);
  return chipsOf('topic', [...used].filter(([t]) => !/^tagged-pdf/.test(d.topics[t])).sort((a, b) => b[1] - a[1]).map(([t]) => d.topics[t]));
}
/** Where a package can be got, CTAN last. */
const distributions = (d: Data) => [...(d.dists ?? []).map((x) => x.key), 'ctan'];
const LEGEND: Group_[] = [
  {
    name: 'Kind',
    look: 'blue',
    kinds: ['kind'],
    at: () => chipsOf('kind', ['package', 'class', 'theme', 'font', 'bib']),
  },
  {
    // a format is a row of this group, its name switches all its programs: a `format:` chip of a link shows here too
    name: 'Engine',
    look: 'violet',
    kinds: ['engine'],
    at: (d) => chipsOf('engine', (d.engines ?? []).flatMap((e) => e[1])),
  },
  {
    name: 'Distribution',
    look: 'green',
    // `state` has no chips of its own here: a link that carries one shows it in this group
    kinds: ['ships', 'state'],
    at: (d) => chipsOf('ships', distributions(d)),
  },
  {
    name: 'Changes',
    look: 'magenta',
    kinds: ['new', 'gone', 'broken', 'options'],
    at: (d) => ['new', 'gone', 'broken', 'options'].flatMap((k) => chipsOf(k, d.years.slice(-1))),
  },
  { name: 'Tagging', look: 'teal', kinds: ['tagging'], at: () => chipsOf('tagging', TAGGED) },
  { name: 'Facts', look: 'red', kinds: ['has'], at: () => chipsOf('has', ['findings', 'clean', 'analyzed', 'open', 'replacement', 'clash', 'runs', 'allowed', 'beyond']) },
  { name: 'Topic', look: 'grey', kinds: ['topic'], at: topicsByUse },
];
const groupOfKind = (kind: string): Group_ =>
  LEGEND.find((g) => g.kinds.includes(kind)) ??
    { name: (LABEL[kind] ?? kind).replace(/^./, (c) => c.toUpperCase()), look: 'grey', kinds: [kind], at: () => [] };

// Chips of one group are alternatives, groups must all match, and a `!` value excludes.
function filter(d: Data, chips: Chip[], lists?: Lists | null): (p: Pkg) => boolean {
  const of = (c: Chip) => keeps(d, c, lists) ?? (() => false), not = chips.filter((c) => c[1][0] === '!').map((c) => of([c[0], c[1].slice(1)]));
  const by = [...Map.groupBy(chips.filter((c) => c[1][0] !== '!'), (c) => groupOfKind(c[0]).name).values()].map((l) =>
    l.map(of)
  );
  return (p) => by.every((l) => l.some((f) => f(p))) && !not.some((f) => f(p));
}

const nameOf = (q: string) => {
  const env = /^\\begin\s*\{([^}]*)\}?/.exec(q) ?? /^env(?:ironment)?:\s*(.*)$/i.exec(q);
  return env ? `env:${env[1]}` : /^(?:fn|key):/.test(q) ? q : /^\\./.test(q) ? q : /^\/\w/.test(q) ? `key:${q}` : null;
};
const plainName = (name: string) => name.replace(/^(?:\\|env:|fn:|key:\/?)/, '') || name;
type Query = satexQueryTypes.Query__;
type Branch = satexQueryTypes.Branch_;

const catalogs = new WeakMap<Data, { lists: unknown; text: unknown; catalog: satexQueryTypes.Catalog_; read: Map<string, Query> }>();
function catalogOf(d: Data, x: Extra) {
  const had = catalogs.get(d);
  if (had && had.lists === x.lists && had.text === x.text) return had;
  const choices = new Map<string, string[]>(), lists = x.lists;
  const catalog: satexQueryTypes.Catalog_ = {
    packages: d.packages,
    releases: d.years,
    choices(kind) {
      if (NEEDS_LISTS.has(kind) && lists === undefined) return undefined;
      if (!choices.size) for (const [k, v] of vocabulary(d, lists)) choices.set(k, [...choices.get(k) ?? [], v]);
      return choices.get(kind) ?? [];
    },
    spellings: (kind, v) => [v, chipText(d, [kind, v]), kind === 'topic' ? topicName(d, v) : ''],
    // a release without a row in the lists has no such package
    keeps(kind, v) {
      const test = keeps(d, [kind, v], lists);
      if (test) return (p) => test(d.packages[p.at]);
      return lists && YEARLY.has(kind) ? () => false : null;
    },
    text: (p) => `${p.name} ${d.packages[p.at].short} ${x.text?.[p.name] ?? ''}`.toLowerCase(),
  };
  const now = { lists, text: x.text, catalog, read: new Map<string, Query>() };
  catalogs.set(d, now);
  return now;
}
function read(d: Data, q: string, x: Extra = {}): Query {
  const { catalog, read: had } = catalogOf(d, x);
  let r = had.get(q);
  if (!r) {
    if (had.size > 50) had.clear();
    had.set(q, r = self.satexQuery.read(catalog, q));
  }
  return r;
}
const chipsIn = (b: Branch) => b.tests.flatMap((t) => t.chips);
const wordsIn = (r: Query) => [...new Set(r.branches.flatMap((b) => b.words.split(/\s+/)))].filter(Boolean).join(' ');
const passes = (b: Branch, p: Pkg) => b.tests.every((t) => t.test(p));

function startOf(r: Query): string {
  const words = wordsIn(r), asks = nameOf(words) ?? words.split(' ')[0];
  // a pattern anchored at letters says which names to fetch; one that may skip a letter or take another way does not
  const source = r.branches.length === 1 ? r.branches[0].like?.source ?? '' : '';
  if (!words && !source.includes('|')) return /^\^(?:\\\\)?([a-z]+)(?![a-z?*{])/i.exec(source)?.[1] ?? '';
  return /^\\?\*/.test(asks) ? '' : plainName(asks).replace(/\*.*/, '');
}
const shownName = (n: string) => n.startsWith('env:') ? `\\begin{${n.slice(4)}}` : n.replace(/^(?:fn|key):/, '');
const idOf = (c: Cmd) => c.k === 'environment' && !c.n.startsWith('env:') ? `env:${c.n}` : c.n;

const EXACT = 0, LOOSE = 0.5, OWNER = 1, KERNEL = 1.5, DEFINES = 2, REDEFINES = 2.5, PREFIX = 3, OWNS_PREFIX = 4, WORD = 5, INSIDE = 6, TYPO = 7, TEXT = 8, MENTIONS = 9;

function search(d: Data, asks: string, chips: Chip[] = [], x: Extra = {}): Hit[] {
  const fits = filter(d, chips, x.lists);
  const each = read(d, asks, x).branches.map((b) => matching(d, b.words, b.like, (p) => fits(p) && passes(b, p), x));
  if (each.length === 1) return each[0];
  const best = new Map<Pkg, Hit>();
  for (const hit of each.flat()) if (!(best.get(hit.p)?.tier! <= hit.tier)) best.set(hit.p, hit);
  return [...best.values()].sort((a, b) => a.tier - b.tier || b.p.needed - a.p.needed || (a.p.low < b.p.low ? -1 : 1));
}
/** The hits of one alternative of a query, the best first. */
function matching(d: Data, query: string, like: RegExp | null, keep: (p: Pkg) => boolean, x: Extra): Hit[] {
  const q = query.trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean), key = squeeze(q), last = d.years.length - 1;
  const all = (p: Pkg) => `${p.low} ${p.short} ${x.text?.[p.name] ?? ''}`.toLowerCase();
  if (like) return alike(d, like, words, keep, x);
  const hits: Hit[] = [], left: Pkg[] = [], name = nameOf(query.trim());
  const asked = /^\\(?:usepackage|requirepackage|documentclass)(?:\[[^\]]*\])?\{([^},]*)/.exec(q)?.[1];
  if (asked) return matching(d, asked, null, keep, x);
  const defines = new Set(name ? x.names?.[name] ?? [] : x.names && words.length === 1 ? [...x.names[`\\${query.trim()}`] ?? [], ...x.names[`env:${query.trim()}`] ?? []] : []);
  const text = q && !name && !x.quick ? inText(d, query, x) : null;
  const redefined = new Map((x.lists?.redefines?.[name ?? `\\${query.trim()}`] ?? []).map(([at, file, line]) => [at, { file, line }]));
  const said = (command: string, relation: Relation_) => self.satexRelations.said(shownName(command), relation);
  for (const p of d.packages) {
    if (!keep(p)) continue;
    const add = (tier: number, why = '') => { hits.push({ p, tier, why }); };
    if (!q) { add(EXACT); continue; }
    if (p.low === q) { add(EXACT); continue; }
    const own = p.files.find((f) => { const l = f.toLowerCase(); return l === q || self.satexQuery.stem(l) === q; });
    if (own) add(OWNER, `provides ${own}`);
    else if (key.length > 1 && p.key === key) add(LOOSE);
    else if (defines.has(p.at)) add(p.name === 'latex' ? KERNEL : DEFINES, said(name ?? (x.names?.[`\\${query.trim()}`]?.includes(p.at) ? `\\${query.trim()}` : `env:${query.trim()}`), { is: 'defines' }));
    else if (redefined.has(p.at)) add(REDEFINES, said(name ?? `\\${query.trim()}`, { is: 'redefines', ...redefined.get(p.at)! }));
    else if (name) {
      const bare = q.replace(/^\\/, '');
      if (x.lists?.mentions?.[`\\${bare}`]?.includes(p.at)) add(MENTIONS, said(name, { is: 'described', analyzed: p.cmds !== null }));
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
  if (key.length > 3 && words.length === 1 && !name && !hits.some((h) => h.tier < TEXT)) {
    const max = key.length > 7 ? 2 : 1, bare = squeeze(q.replace(/\.(sty|cls)$/, ''));
    const near = (p: Pkg) => Math.min(self.satexQuery.edits(p.key, bare, max), ...p.files.map((f) => self.satexQuery.edits(squeeze(self.satexQuery.stem(f.toLowerCase())), bare, max)));
    const by = new Map(hits.map((h) => [h.p, h]));
    for (const p of left) if (near(p) <= max || (key.length < 9 && p.key[0] === key[0] && p.key.length < 2 * key.length && inOrder(p.key, key))) { const h = by.get(p); if (h) { h.tier = TYPO; h.why = 'similar name'; } else hits.push({ p, tier: TYPO, why: 'similar name' }); }
  }
  const best = Math.max(0, ...hits.map((h) => h.score ?? 0)), weight = words.length === 1 ? 0.6 : 0, late = hits.some((h) => h.tier === TYPO || (h.tier <= OWNER && h.p.needed >= WIDE));
  const about = words.length === 1 ? wordStem(q) : '', posts = x.index?.posts[about] ?? [];
  const described = new Set(posts.filter((_, i) => i % 2 === 0 && posts[i + 1] >= DESCRIBED));
  const told = (p: Pkg) => described.has(p.at) || `${all(p)} ${p.topics.map((t) => topicName(d, d.topics[t])).join(' ').toLowerCase()}`.includes(about);
  const rank = new Map(hits.map((h) => [h, h.tier < PREFIX || h.tier === TYPO || h.tier === MENTIONS || !q || (h.tier === TEXT && (late || !about || !told(h.p))) ? h.tier : h.tier - (h.tier === TEXT ? Math.min(TEXT - PREFIX + 0.4, ((h.score ?? 0) / (best || 1)) ** 2 * (2 + weight * Math.log2(1 + h.p.needed))) : Math.min(h.tier - DEFINES - 0.1, weight * Math.log2(1 + h.p.needed)))]));
  hits.sort((a, b) => rank.get(a)! - rank.get(b)! || (b.score ?? 0) - (a.score ?? 0) || (q ? 0 : a.p.where - b.p.where) || b.p.needed - a.p.needed || Number(has(b.p, last)) - Number(has(a.p, last)) || (q ? a.p.name.length - b.p.name.length : 0) || (a.p.low < b.p.low ? -1 : a.p.low > b.p.low ? 1 : 0));
  const owner = hits.find((h) => h.tier === OWNER), exact = hits[0]?.tier === EXACT ? hits[0] : undefined, file = owner?.p.files.find((f) => self.satexQuery.stem(f).toLowerCase() === q);
  if (q && owner && file && !exact) { owner.as = self.satexQuery.stem(file); owner.why = `${called(file)}, part of ${owner.p.name}`; }
  else if (q && owner && exact?.p.where === 1) exact.why = `${file ? `${called(file)}, ` : ''}part of ${owner.p.name}`;
  return hits;
}

const called = (file: string) => file.endsWith('.cls') ? 'class' : file.endsWith('.sty') ? 'package' : 'file';

const lows = new WeakMap<Names, [name: string, low: string, bare: string][]>();
const lowOf = (names: Names) => { let l = lows.get(names); if (!l) lows.set(names, l = Object.keys(names).map((n) => [n, n.toLowerCase(), shownName(n).replace(/^\\(?=\w)/, '')])); return l; };
const fitsName = (like: RegExp, bare: string, n: string) => like.test(bare) || (n[0] === '\\' && like.test(n));
function alike(d: Data, like: RegExp, words: string[], keep: (p: Pkg) => boolean, x: Extra): Hit[] {
  const defines = new Map<number, string>(), hits: Hit[] = [];
  if (x.names) for (const [n, , bare] of lowOf(x.names)) if (fitsName(like, bare, n)) for (const at of x.names[n]) if (!defines.has(at)) defines.set(at, shownName(n));
  for (const p of d.packages) {
    if (!keep(p) || !words.every((w) => `${p.low} ${p.short}`.toLowerCase().includes(w))) continue;
    const file = p.files.find((f) => like.test(f) || like.test(self.satexQuery.stem(f)));
    if (like.test(p.name)) hits.push({ p, tier: EXACT, why: '' }); else if (file) hits.push({ p, tier: OWNER, why: `provides ${file}` }); else if (defines.has(p.at)) hits.push({ p, tier: DEFINES, why: `defines ${defines.get(p.at)}` });
  }
  return hits.sort((a, b) => a.tier - b.tier || b.p.needed - a.p.needed || (a.p.low < b.p.low ? -1 : 1));
}

const INSIDE_NAME = 3;
function named(d: Data, asks: string, names: Names, keep: (p: Pkg) => boolean = () => true, x: Extra = {}): NameHit[] {
  return read(d, asks, x).branches.flatMap((b) => {
    const within = chipsIn(b).some((c) => c[0] === 'pkg' && c[1][0] !== '!');
    return namedLike(d, b.words, b.like, names, (p) => keep(p) && passes(b, p), within);
  });
}
function namedLike(d: Data, query: string, like: RegExp | null, names: Names, keep: (p: Pkg) => boolean, within: boolean): NameHit[] {
  const typed = nameOf(query.trim()), want = typed && /[^*]\*$/.test(typed) && !Object.hasOwn(names, typed) ? typed.slice(0, -1) : typed, inner = (n: string) => /[@_]|__/.test(n) && !/[@_]/.test(query), order = (x: NameHit, y: NameHit) => Number(y.p.name === 'latex') - Number(x.p.name === 'latex') || y.p.needed - x.p.needed || (x.p.low < y.p.low ? -1 : 1);
  const by = (l: string[], near?: boolean) =>
    l.flatMap((name) => names[name].map((at): NameHit => ({ name, p: d.packages[at], near })).filter((h) => h.p && keep(h.p)).sort(order));
  if (like || (!query.trim() && within)) {
    const l = lowOf(names).filter(([n, , bare]) => (!like || fitsName(like, bare, n)) && names[n].some((at) => d.packages[at] && keep(d.packages[at]))).map(([n]) => n);
    const key = new Map(l.map((n) => [n, `${Number(inner(n))}${n.toLowerCase()}`]));
    return by(l.sort((a, b) => key.get(a)! < key.get(b)! ? -1 : 1));
  }
  if (!want) {
    const word = query.trim(), lower = word.toLowerCase();
    if (!/^[\w@*:-]+$/.test(word)) return [];
    const exact = ['\\', 'env:', 'fn:', 'key:'].map((k) => k + word).filter((n) => Object.hasOwn(names, n));
    // a few letters mean a name only as a whole, but one package has few names to begin with
    if (word.length < 3 && !within) return by(exact);
    const more: [weight: number, name: string, inside: boolean][] = [];
    for (const [n, l, bare_] of lowOf(names)) {
      if (!l.includes(lower) || n.startsWith('key:') || exact.includes(n)) continue;
      const b = bare_.toLowerCase(), at = b.indexOf(lower);
      if (at >= 0) more.push([(b === lower ? -2 : at ? 1.5 : 0) + b.length / 40 + (inner(n) ? 8 : 0) - 0.5 * Math.log2(1 + Math.max(0, ...names[n].map((k) => d.packages[k]?.needed ?? 0))), n, at > 0]);
    }
    if (!exact.length && !more.length) return namedLike(d, `\\${word}`, null, names, keep, false);
    more.sort((a, b) => a[0] - b[0] || (a[1] < b[1] ? -1 : 1));
    const those = (inside: boolean) => more.filter((m) => m[2] === inside).map((m) => m[1]);
    return [...by([...exact, ...those(false)]), ...by(those(true), true)];
  }
  const low = want.toLowerCase(), bare = low.replace(/^(\\|env:|fn:|key:)/, ''), hits: [number, string][] = [];
  if (!bare && !within) return [];
  for (const [n, l] of lowOf(names)) {
    const c = self.satexCase(n, want);
    const tier = c < 2 ? c : l === low ? 2 : l.startsWith(low) ? 2.6 : l.startsWith(low.slice(0, 1)) && bare.length > 2 && l.includes(bare) ? 3 : 4;
    // no document can write `\+fbox`: an index's leftovers
    if (tier < 4 && !/^\\[^\p{L}@_:]./u.test(n)) hits.push([tier, n]);
  }
  if (bare.length > 3 && !hits.some(([t]) => t < 3)) {
    const max = bare.length > 7 ? 2 : 1, sort = low.slice(0, low.length - bare.length);
    for (const [n, l] of lowOf(names)) { if (l.startsWith(sort) && !l.includes(bare) && self.satexQuery.edits(l.slice(sort.length), bare, max) <= max) hits.push([3.5, n]); }
  }
  if (bare.length > 2 && !hits.length) for (const [n, l] of lowOf(names)) { if (l.startsWith(low.slice(0, low.length - bare.length + 1)) && l.length < 4 * bare.length && inOrder(l, low)) hits.push([3.8, n]); }
  const uses = new Map(hits.map(([, n]) => [n, Math.max(...names[n].map((at) => d.packages[at]?.needed ?? 0))]));
  const last = new Map(hits.map(([, n]) => [n, Number(inner(n))]));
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

/** What the site's own search shows of the database: the commands `q` names and the packages it finds. */
function lookup(data: Store): (q: string) => Promise<Lookup> {
  const names = new Letters<number[]>(data, 'n'), inside = new Letters<Record<string, string[]>>(data, 'in');
  let ready: Promise<Data> | null = null;
  return async (q) => {
    ready ??= Promise.all([data.get<Index>('index.json'), data.get<string[]>('files.json').catch(() => []), data.get<string[]>('short.json').catch(() => [])])
      .then(([i, files, short]) => decode(i!, files ?? [], short ?? [])).catch((e) => { ready = null; throw e; });
    // a name's file goes by its letters, without `\`, `env:`, `fn:` or `key:`
    const d = await ready, typed = plainName(nameOf(q) ?? q), word = /^[\w@*:/-]+$/.test(typed) ? typed : '';
    if (word) await Promise.all([names, inside].map((l) => l.read([word, `\\${word}`], true)));
    const commands = groups(named(d, q, names.values)).slice(0, 8)
      .map((g) => {
      const by = [...new Set(g.by)], each = placed_(inside.values, g.name, by);
      return { name: g.name, by: by.map((p, i) => each[i] ? `${p.name} (${each[i]})` : p.name) };
    });
    const packages = search(d, q, [], { names: names.values }).slice(0, 8).map((h) => ({ name: h.p.name, short: h.p.short }));
    return { commands, packages };
  };
}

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
const inOrder = (name: string, want: string) => { let i = 0; for (const c of want) { i = name.indexOf(c, i) + 1; if (!i) return false; } return true; };

function inManual(posts: number[] = [], row?: number): boolean {
  for (let i = 0; i + 1 < posts.length; i += 2) if (posts[i] === row) return posts[i + 1] <= MANUAL;
  return false;
}
const listed_ = (words: string[]) => words.map((w) => `<mark>${esc(w)}</mark>`).join(', ').replace(/, (?=[^,]*$)/, ' and ');
// scripts/texwords.py: at most what a word weighs that is in a manual, at least one in a package's description
const MANUAL = 4, DESCRIBED = 7;
interface Index_ { vocab: string[]; posts: Record<string, number[]> }
const STOP = new Set('the and for with this that from are can not you use package latex tex file command'.split(' '));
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
  if (!out.has(stem_) && max) for (const v of near) { const e = self.satexQuery.edits(v, stem_, max); if (e <= max) out.set(v, Math.max(out.get(v) ?? 0, e > 1 ? .5 : .7)); }
  return out;
}
const wordsOf = (q: string) => { const w = q.toLowerCase().match(WORDS) ?? [], kept = w.filter((x) => !STOP.has(x)); return [...new Set(kept.length ? kept : w)]; };

type Local = Map<string, Map<number, number>>;
const locals = new WeakMap<object, Local>(), NONE = {};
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
      if (stems.size > 40) stems = new Map([...stems].sort((a, b) => b[1] - a[1] || a[0].length - b[0].length).slice(0, 40));
      if (meantBy.size > 200) meantBy.clear();
      meantBy.set(key, stems);
    }
    return { word, stems };
  });
}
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
  const most = Math.max(0, ...[...score.values()].map((v) => v.n)), least = most < list.length ? most : list.length > 2 ? list.length - 1 : list.length;
  return new Map([...score].filter(([, v]) => v.n >= least).map(([at, v]) => [at, v.n * 1000 + v.s * (1 + .04 * Math.log2(1 + d.packages[at].needed))]));
}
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
const distName = (d: Data, id: string) => d.dists?.find((x) => x.key === id)?.name ?? ({ texlive: 'TeX Live', miktex: 'MiKTeX', ctan: 'CTAN' } as Record<string, string>)[id] ?? id;
const stateText = (d: Data, p: Pkg) => p.where === 0 ? `TeX Live ${d.years[d.years.length - 1]}` : p.where === 1 ? 'in another package' : p.where === 2 ? `until ${lastYear(d, p) || '?'}` : p.where === 3 ? 'only on CTAN' : 'repository';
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
  if (k === 'unrun') return `not analyzed with ${engine_(v)}`;
  if (k === 'day') return `analyzed ${v.length > 7 ? 'on' : 'in'} ${dateText(v)}`;
  if (k === 'pkg') return `in ${v}`;
  if (k === 'loads') return `loads ${v}`;
  if (k === 'usedby') return `used by ${v}`;
  if (k === 'by') return `by ${v}`;
  if (k === 'tagging' && TAGGED.includes(v.replace(/^!/, ''))) {
    const word = { supported: 'supported', partly: 'partly', unsupported: 'not supported', unknown: 'not tested' }[v.replace(/^!/, '') as 'partly'];
    return v[0] === '!' ? `not tagging ${word}` : `tagging ${word}`;
  }
  if (k === 'state') return { tl: `in TeX Live ${d.years[d.years.length - 1]}`, part: 'part of another package', was: 'gone from TeX Live', ctan: 'only on CTAN', git: 'on GitHub' }[v] ?? v;
  if (k === 'has') return HAS[v] ?? v;
  if (k === 'kind') return WHATS[v]?.[0] ?? v;
  if (k === 'format') return FORMATS[v] ?? v;
  if (k === 'same') {
    const [what, y] = v.split('-'), c = d.stats.sat?.common, from = c?.changes?.pairs.find((b) => String(b.to) === y && b.from < b.to - 1)?.from, n = num((/^change/.test(what) ? c?.changes : c?.loads)?.packages ?? 0);
    return y ? `${{ bad: 'error in', open: 'cannot be decided in', changed: `commands changed ${from ? `from ${from} to` : 'in'}` }[what] ?? what} ${y}, of the ${n} compared` : `the ${n} compared`;
  }
  if (k === 'dated' && v.includes('-')) return v.startsWith('1-') ? `last version up to ${v.slice(2)}` : `last version of ${v.replace('-', '–')}`;
  if (k === 'topic') return SHORT[v] ?? `topic ${topicName(d, v)}`;
  if (k === 'ships' || k === 'lacks') return `${k === 'ships' ? '' : 'not '}${v === 'ctan' ? 'on' : 'in'} ${distName(d, v)}`;
  return `${LABEL[k] ?? k} ${v}`;
}

function daysOf(d: Data): string[] {
  const days = [...new Set(d.packages.flatMap((p) => p.day === null ? [] : [p.day]))].map(iso);
  return [...new Set(days.flatMap((day) => [day.slice(0, 4), day.slice(0, 7), day]))].sort().reverse();
}
function vocabulary(d: Data, lists?: Lists | null): Chip[] {
  const all = (k: string, l: (string | number)[]) => l.map((v): Chip => [k, String(v)]), years = [...d.years].reverse(), later = years.slice(0, -1), sat = d.stats.sat, known = d.packages.some((p) => p.cmds !== null);
  return [
    ...all('kind', Object.keys(WHATS).filter((k) => d.packages.some((p) => p.what === k))),
    ...all(
      'state',
      STATES.filter((s) => s === 'tl' || s === 'was' || (s === 'git' ? d.packages.some((p) => p.where === 4) : d.ctan)),
    ),
    ...all('ships', distributions(d)),
    ...all('lacks', distributions(d)),
    ...(known ? all('has', ['findings', 'clean', 'analyzed', 'open']) : []),
    ...(sat?.clash ? all('has', ['clash']) : []),
    ...all('has', ['runs', 'allowed', 'beyond'].filter((k) => lists?.programs?.[k]?.length)),
    ...(d.stats.instead?.length ? all('has', ['superseded', 'replacement']) : []),
    ...all('new', later),
    ...all('since', years.slice(1)),
    ...all('gone', later),
    ...all('in', years),
    ...all(
      'format',
      (d.formats ?? Object.keys(d.stats.folders ?? {})).filter((f) => !d.engines || d.engines.some((e) => e[0] === f)),
    ),
    ...['engine', 'sole', 'fails', 'unrun'].flatMap((k) => {
      const programs = (d.engines ?? []).flatMap((e) => e[1]), engines = (d.programs ?? []).map((e) => e[0]);
      const named = k === 'engine' || k === 'unrun' ? [...engines, ...programs] : programs;
      return all(k, named.filter((e) => k === 'engine' || !lists || loading(d, lists, e)));
    }),
    ...all('day', daysOf(d)),
    ...all('bad', d.years.filter((_, i) => sat?.releases?.[i]).reverse()),
    ...all('options', sat?.options ?? []),
    ...all('broken', (sat?.broken ?? []).filter((b) => b.gone + b.sig).map((b) => b.to)),
    ...all('tagging', [...TAGGED, ...Object.keys(sat?.tagging ?? {}).filter((t) => !TAGGED.includes(t))]),
    ...all('severity', Object.keys(sat?.severity ?? {})),
    ...all('topic', d.topics),
    ...all('license', d.licenses),
    ...all('by', Object.keys(lists?.people ?? {})),
    ...all('rule', (sat?.rules ?? []).map((r) => r[0])),
  ]
    .filter(([k]) => !NEEDS_LISTS.has(k) || lists !== null);
}

function offers(d: Data, asks: string, chips: Chip[], x: Extra = {}): Chip[] {
  const r = read(d, asks, x), query = r.branches.length === 1 && !r.uses.length ? r.branches[0].words : '';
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

const loadedBy = (d: Data, engine: string) => d.programs?.find(([name]) => name === engine)?.[2] ?? null;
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
  // what is not known yet is asked again once the lists are there
  if (n !== null) counts.set(d.packages, known.set(key, n));
  return n;
}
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
const path = (name: string) => name.replaceAll('/', '~');
const code = (s: string) => `<code>${esc(s)}</code>`;

function ticks(max: number, n = 4): number[] {
  const raw = Math.max(max, 1) / n, base = 10 ** Math.floor(Math.log10(raw)), step = Math.max(1, [1, 2, 5, 10].map((m) => m * base).find((s) => s >= raw * 0.999)!);
  const list = [0];
  while (list[list.length - 1] < max) list.push(list[list.length - 1] + step);
  return list;
}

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
interface Col { up: [string, number][]; tip: string; top?: string; href?: string }
const column = (x: number, w: number, k: string, top: number, tall: number) => `<rect class="tl-b-${k}" x="${(x - w / 2).toFixed(1)}" y="${top.toFixed(1)}" width="${w.toFixed(1)}" height="${tall.toFixed(1)}"/>`;
const shot = (tip: string, href: string | undefined, body: string) => { const said = `aria-label="${esc(tip.replaceAll('\n', ', '))}" data-tip="${esc(tip)}"`; return href ? `<a class="tl-col" href="${esc(href)}" ${said}>${body}</a>` : `<g class="tl-col" tabindex="0" role="img" ${said}>${body}</g>`; };
/** A row of numbers under the bars: its colour, name, a text per column and where that leads. */
type Under = [kind: string, name: string, texts: (string | null)[], hrefs?: (string | null)[]];
function columns(w: number, years: (number | string)[], label: string, unit: string, cols: (Col | null)[], under: Under[] = [], h = TALL): string {
  const sum = (c: Col | null) => c?.up.reduce((s, [, n]) => s + n, 0) ?? 0, low = under.length ? under.length * 17 - 14 : 0, [axes, x, at_, band] = frame(w, h - low, ticks(Math.max(...cols.map(sum)) * 1.08), years, unit, num, under.length ? '' : undefined), bw = Math.min(72, band - 4), base = at_(0);
  const rows = under.map(([k, name, l, hrefs], n) => {
    const y = h - under.length * 17 + 12 + n * 17, text = (t: string, i: number) => {
      const href = hrefs?.[i], said = esc(band < 34 && /^[+−]/.test(t) ? t.slice(1) : t), drawn = `<text class="tl-under tl-u-${k}" x="${x(i).toFixed(1)}" y="${y}" text-anchor="middle"${href ? '' : ' aria-hidden="true"'}>${said}</text>`;
      return href ? `<a class="tl-under-go" href="${esc(href)}" aria-label="${esc(`${years[i]}: ${t.slice(1)} ${name}`)}">${drawn}</a>` : drawn;
    };
    return `<text aria-hidden="true" class="tl-under tl-u-${k}" x="0" y="${y}">${esc(name)}</text>${l.map((t, i) => t ? text(t, i) : '').join('')}`;
  }).join('');
  return svg(w, h, label, axes + cols.map((c, i) => {
    let at = 0;
    const y = at_, up = (c?.up ?? []).map(([k, n]) => { if (!n) return ''; const low = y(at), high = y(at += n); return column(x(i), bw, k, high, Math.max(1, low - high - (at < sum(c) ? 1 : 0))); }).join('');
    return shot(c?.tip ?? `${years[i]}: unknown`, c?.href, `<rect class="tl-hit" x="${x(i) - band / 2}" y="${PAD.t}" width="${band}" height="${base - PAD.t}"/>${up}${c && band >= 34 ? `<text class="tl-sum-of" x="${x(i).toFixed(1)}" y="${(y(sum(c)) - 5).toFixed(1)}" text-anchor="middle">${c.top ?? num(sum(c))}</text>` : ''}`);
  }).join('') + rows);
}
interface Life { href: string; years: number[]; at: ({ version: string; date: string; first: boolean; changed: boolean; tip: string } | null)[]; came: (number | null)[]; went: (number | null)[]; from: number[]; tips: string[]; works: (string | null)[] }
const outcome = (v: string | null, ok = 'ok') => v === null ? '' : v === '' ? 'cannot be decided' : v === 'ok' ? ok : `error: ${v}`;
const sign = (x: number, y: number, v: string | null) => v === '' ? `<circle class="tl-w-ran" cx="${x}" cy="${y}" r="9"/><text class="tl-w-ask" x="${x}" y="${y + 4}" text-anchor="middle">?</text>` : v === null ? '' : v === 'ok' ? `<circle class="tl-w-ok" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 4} ${y}l3 3.2 5.4-6"/>` : `<circle class="tl-w-bad" cx="${x}" cy="${y}" r="9"/><path class="tl-w-sign" d="M${x - 3.4} ${y - 3.4}l6.8 6.8m0-6.8l-6.8 6.8"/>`;
function life(w: number, s: Life): string {
  const n = s.years.length, cmds = s.came.some((c) => c !== null), works = s.works.some((c) => c !== null), label = `${s.years[0]} to ${s.years[n - 1]}: ${some(s.at.filter((a) => a?.changed).length, 'version')}`;
  const said = (i: number) => outcome(s.works[i], 'loads without an error'), fit = (t: string, room: number) => { const k = Math.floor(room / 7.4); return t.length > k ? `${t.slice(0, Math.max(1, k - 1))}…` : t; };
  const runs: [number, number][] = [];
  s.at.forEach((a, i) => { if (!a) return; const last = runs[runs.length - 1]; if (last && last[1] === i - 1 && !a.changed) last[1] = i; else runs.push([i, i]); });
  const L = cmds || works ? 84 : 0, band = (w - L) / n;
  if (band >= 62) {
    const top = 26, tall = [...s.came, ...s.went].some(Boolean) ? 78 : 34, y1 = top + 44, h = y1 + (cmds ? tall : 0) + (works ? 34 : 0) - (cmds || works ? 0 : 14), x = (i: number) => L + band * i, lane = (y: number, t: string) => `<text aria-hidden="true" class="tl-side" x="0" y="${y}">${t}</text>`;
    const up = Math.max(0, ...s.came.map((c) => c ?? 0)), down = Math.max(0, ...s.went.map((c) => c ?? 0)), unit = (tall - 34) / Math.max(10, up + down), zero = tall < 78 ? y1 + 8 : y1 + tall - 17 - down * unit;
    const amounts = cmds ? `${lane(zero + 4, 'commands')}${tall < 78 ? '' : `<line class="tl-zero" x1="${L}" x2="${w}" y1="${zero.toFixed(1)}" y2="${zero.toFixed(1)}"/>`}${s.years.map((year, i) => {
      const [a, b] = [s.came[i], s.went[i]];
      if (a === null || b === null) return '';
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

function atlas(w: number, m: Map_ & { look: string[] }): string {
  const [cols, rows, at] = m.at.find(([c]) => c * (c > 8 ? 98 : 84) <= w) ?? m.at[m.at.length - 1], cw = w / cols, top = m.used[0], size = (k: number) => 5 + 19 * Math.sqrt(m.used[k] / top);
  const cut = (t: string) => { const n = Math.floor((cw - 4) / 7); return t.length > n ? `${t.slice(0, n - 1)}…` : t; }, half = (k: number) => Math.max(size(k), cut(m.nodes[k]).length * 3.4 + 5), GAP = 44;
  const row = Array.from({ length: rows }, (_, r) => m.nodes.flatMap((_, k) => at[k]?.[1] === r ? [k] : [])), big = row.map((l) => Math.max(...l.map(size))), ys: number[] = [];
  big.forEach((b, r) => ys.push(r ? ys[r - 1] + big[r - 1] + 19 + GAP + b : b + 3));
  const h = ys[rows - 1] + big[rows - 1] + 22, x = (k: number) => at[k]![0] * cw, y = (k: number) => ys[at[k]![1]], there = ([a, b]: [number, number]) => at[a] && at[b], taken: number[][] = row.map(() => []);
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

const whenOf = (w?: string, set = (t: string) => t) => {
  if (w === undefined) return '';
  const l = [...new Set(w.split(/, (?![^{]*\})/).filter(Boolean))], tests = l.filter((t) => t.includes('\\')), names = l.filter((t) => !t.includes('\\'));
  return [names.length ? `with the option${names.length > 1 ? 's' : ''} ${set(names.join(', '))}` : '', tests.length ? `behind ${tests.slice(0, 3).map(set).join(', ')}${tests.length > 3 ? ` and ${tests.length - 3} more` : ''}` : ''].filter(Boolean).join(' or ') || 'under a condition';
};

function moves(w: number, s: { years: number[]; pairs: [number, number][]; rows: Moved[] }): string {
  const { years, pairs } = s, list = [...new Set(s.rows.map((m) => m[0]))].slice(0, LINES), top = 22, longest = Math.max(...list.map((n) => n.length)) * 7.4 + 12, step = (name: number) => (w - name - 34) / Math.max(1, years.length - 1);
  // The numbers of neighbouring releases need their width: where it is short, a name stands above its row.
  const beside = Math.min(longest, w * .34), shown = s.rows.filter((m) => list.includes(m[0])), digits = Math.max(...shown.flatMap((m) => [m[3] + m[4], m[5]]).map((n) => num(n).length)) + 1, across = (name: number) => Math.min(...pairs.map(([a, b]) => step(name) * (years.indexOf(b) - years.indexOf(a)))) - 3;
  const above = across(beside) < digits * 7.4, name = above ? 0 : beside, cell = step(name), high = across(name) < 2 * digits * 7.4 + 8, title = above ? 18 : 0, tall = high ? 38 : 30, row = tall + title;
  const x = (y: number) => name + 17 + cell * Math.max(0, years.indexOf(y)), known = new Set(pairs.flat()), cut = (t: string) => { const n = Math.floor((name || w) / 7.4) - 1; return t.length > n ? `${t.slice(0, n - 1)}…` : t; };
  const year = (y: number) => {
    const t = `<text class="${known.has(y) ? 'tl-side' : 'tl-gap'}" x="${x(y).toFixed(1)}" y="13" text-anchor="middle">${cell < 34 ? `’${String(y).slice(2)}` : y}</text>`;
    return `<a class="tl-year-go" href="${esc(link({ y }))}" aria-label="TeX Live ${y}">${t}</a>`;
  };
  const axis = years.map((y) => `${year(y)}${known.has(y) ? `<line class="tl-grid" x1="${x(y).toFixed(1)}" x2="${x(y).toFixed(1)}" y1="${top - 4}" y2="${top + list.length * row}"/>` : ''}`).join('');
  return svg(w, top + list.length * row + 2, `commands gone, changed and new per package, ${years[0]} to ${years[years.length - 1]}`, `${axis}${list.map((n, i) => {
    const y = top + i * row + title, of = s.rows.filter((m) => m[0] === n);
    return `<a class="tl-row-link" href="${esc(link({ p: n, s: 'history' }))}"><text class="tl-row-of" x="0" y="${above ? y - 4 : y + tall / 2 + 4}">${esc(cut(n))}</text></a>${pairs.map(([from, to]) => {
      const m = of.find((o) => o[1] === from && o[2] === to), x0 = x(from) + 1.5, wide = x(to) - x(from) - 3, mid = x0 + wide / 2;
      if (!m) return `<line class="tl-still" x1="${(mid - 5).toFixed(1)}" x2="${(mid + 5).toFixed(1)}" y1="${y + tall / 2}" y2="${y + tall / 2}"/>`;
      const [, , , gone, changed, added] = m, lost = gone + changed, less = lost ? `−${num(lost)}` : '', more = added ? `+${num(added)}` : '', both = less && more;
      const text = (t: string, k: string, tx: number, ty: number) => t && t.length * 7.4 <= wide + 3 ? `<text class="tl-under tl-u-${k}" x="${tx.toFixed(1)}" y="${ty}" text-anchor="middle">${t}</text>` : '';
      return shot(`${n}, ${from} to ${to}\n${num(gone)} commands gone\n${num(changed)} with changed arguments\n${num(added)} new`, link({ p: n, s: 'history' }), `<rect class="tl-move${lost ? ' tl-lost' : ''}" style="--s:${Math.round(6 + 16 * Math.min(1, Math.log2(1 + (lost || added)) / 6))}%" x="${x0.toFixed(1)}" y="${y + 1}" width="${wide.toFixed(1)}" height="${tall - 2}" rx="4"/>${both && high ? text(less, 'removed', mid, y + 15) + text(more, 'added', mid, y + 31) : both ? text(less, 'removed', mid - digits * 3.7 - 1.5, y + tall / 2 + 4) + text(more, 'added', mid + digits * 3.7 + 1.5, y + tall / 2 + 4) : text(less, 'removed', mid, y + tall / 2 + 4) + text(more, 'added', mid, y + tall / 2 + 4)}`);
    }).join('')}`;
  }).join('')}`);
}

type Spec =
  | { t: 'columns'; years: (number | string)[]; label: string; unit: string; cols: (Col | null)[]; parts: [string, string][]; under?: Under[]; h?: number }
  | { t: 'life' } & Life
  | { t: 'map' } & Map_ & { look: string[] }
  | { t: 'moves'; years: number[]; pairs: [number, number][]; rows: Moved[] }
const drawn = (s: Spec, w: number): string => s.t === 'columns' ? columns(w, s.years, s.label, s.unit, s.cols, s.under, s.h) : s.t === 'life' ? life(w, s) : s.t === 'map' ? atlas(w, s) : moves(w, s);
function numbers(s: Spec): (string | number)[][] {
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
  {
    const under = (s.under ?? []).filter((u) => !s.parts.some((p) => p[1] === u[1]));
    return [['TeX Live', ...s.parts.map((p) => p[1]), 'all', ...under.map((u) => u[1])], ...s.years.map((y, i) => { const c = s.cols[i], n = (k: string) => c?.up.find((u) => u[0] === k)?.[1] ?? ''; return [String(y), ...s.parts.map((p) => n(p[0])), c ? c.up.reduce((a, u) => a + u[1], 0) : '', ...under.map((u) => u[2][i] ?? '')]; })];
  }
}
const csv = (rows: (string | number)[][]) => rows.map((r) => r.map((c) => /[",\n]/.test(String(c)) ? `"${String(c).replaceAll('"', '""')}"` : c).join(',')).join('\r\n') + '\r\n';

type Plots = Record<string, Spec>;
interface View { html: string; plots?: Plots; title?: string }
const slot = (name: string, h: number | string = TALL) => `<div class="tl-plot" data-plot="${name}" data-h="${h}"></div>`;
const TOOLS = '<div class="tl-tools"><button type="button" data-tool="csv" title="Download as CSV" aria-label="download the numbers as CSV"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v8M4.8 7L8 10.2 11.2 7M3 13.5h10"/></svg></button><button type="button" data-tool="raw" title="Open the numbers in a new tab" aria-label="open the numbers in a new tab"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M9 2.5h4.5V7M13.2 2.8L7.5 8.5M6.5 3.5H3v9.5h9.5V9.5"/></svg></button></div>';
const figure = (name: string, title: string, s: Spec, h = TALL, key = '') => {
  const [head, ...rows] = numbers(s), f = (c: string | number) => typeof c === 'number' ? num(c) : c || 'unknown';
  return `<figure class="tl-fig" data-fig="${name}"><figcaption><h3>${esc(title)}</h3>${key}</figcaption>${slot(name, h)}${TOOLS}<table class="tl-heard"><caption>${esc(title)}</caption><thead><tr>${head.map((c) => `<th scope="col">${esc(c)}</th>`).join('')}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c, i) => i ? `<td>${esc(f(c))}</td>` : `<th scope="row">${esc(c)}</th>`).join('')}</tr>`).join('')}</tbody></table></figure>`;
};
const legend = (parts: [string, string][]) => `<span class="tl-key">${parts.map(([k, t]) => `<span><i class="tl-b-${k}"></i>${esc(t)}</span>`).join('')}</span>`;

/** Links of one kind are told apart by their host, and by a number where that is the same. */
function named_(l: [string, string][]): [string, string][] {
  const host = (url: string) => { const h = /^https?:\/\/(?:www\.)?([^/:?#]+)/.exec(url)?.[1].toLowerCase() ?? url; return { github: 'GitHub', gitlab: 'GitLab', codeberg: 'Codeberg', bitbucket: 'Bitbucket' }[h.split('.')[0]] ?? h; }, twice = (l: [string, string][], t: string) => l.filter((o) => o[1] === t).length > 1;
  const by = l.map(([url, t]): [string, string] => [url, !twice(l, t) ? t : t === 'Repository' ? host(url) : `${t} (${host(url)})`]), n: Record<string, number> = {};
  return by.map(([url, t]) => [url, twice(by, t) ? `${t} ${n[t] = (n[t] ?? 0) + 1}` : t]);
}

interface Item { label: string; href: string; note?: string; n?: number; more?: [text: string, href: string]; look?: string; title?: string; mono?: boolean }
const LINES = 10;
function answer(title: string, all: string, count: number | null, items: Item[]): string {
  const max = Math.max(1, ...items.map((i) => i.n ?? 0));
  const li = items.slice(0, items[0]?.n === undefined ? 2 * LINES : LINES).map((i) => `<li${i.look ? ` class="${i.look}"` : ''}><a href="${esc(i.href)}"${i.title ? ` aria-description="${esc(i.title)}"` : ''}><span class="tl-name">${i.mono ? code(i.label) : esc(i.label)}</span>${i.n === undefined ? `<span class="tl-note1">${esc(i.note ?? '')}</span>` : `<i><b style="width:${(100 * i.n / max).toFixed(1)}%"></b></i><em>${num(i.n)}</em>`}</a>${i.more ? `<a class="tl-more-of" href="${esc(i.more[1])}">${esc(i.more[0])}</a>` : ''}</li>`).join('');
  return `<section class="tl-card${items[0]?.n === undefined ? ' tl-words' : ''}"><h3>${all ? `<a href="${esc(all)}">${esc(title)}</a>` : esc(title)}${count === null ? '' : ` <span class="tl-n">${num(count)}</span>`}</h3><ol>${li}</ol></section>`;
}
/** One bar for the parts of a whole. A part is pressed with a pointer only: the words below say and link the same. */
const parts = (list: [string, number, string, string, string?][]) => `<div class="tl-whole" aria-hidden="true">${list.filter((p) => p[1]).map(([label, n, kind, href]) => `<a class="${kind}" href="${esc(href)}" tabindex="-1" data-tip="${esc(`${num(n)} ${label}`)}" style="flex-grow:${n}"></a>`).join('')}</div>`;

const stillUse = (name: string, n: number): [string, string] =>
  [`${num(n)} still ${n === 1 ? 'uses' : 'use'} it`, search_('', [['loads', name]], '-needed')];

function replaced(d: Data): [string, string, number, string][] {
  const l = d.stats.instead ?? [], next = new Map(l.map(([n, by]) => [n, by]));
  return l.flatMap(([n, by, used, since]): [string, string, number, string][] => {
    const seen = new Set([n]);
    let end = by;
    while (!seen.has(end) && next.has(end)) { seen.add(end); end = next.get(end)!; }
    return seen.has(end) ? [] : [[n, end, used, end === by && since ? String(since) : '']];
  });
}
/** A number of packages and the search that lists them. */
type Tally = [label: string, n: number, look: string, href: string, note?: string];
const tally = ([label, n, , href, note]: Tally) => `<a href="${esc(href)}"${note ? ` title="${esc(note)}"` : ''}><b>${num(n)}</b>${label && ` ${esc(label)}`}</a>`;
/** What the card keeps folded: the analysis, the other distributions and what no engine has a file for. */
function details(d: Data, others: Tally[], run: number, open: number): string {
  const said: string[] = [];
  if (run) {
    const last = d.packages.reduce((n, p) => Math.max(n, p.day ?? 0), 0), on = iso(last);
    const when = last ? `, last on <a href="${esc(search_('', [['day', on]], '-needed'))}">${dateText(on)}</a>` : '';
    const count = (k: string, label: string): Tally => [label, d.packages.filter(filter(d, [['has', k]])).length, '', search_('', [['has', k]], '-day')];
    const rest = [count('open', 'not analyzed yet'), count('foreign', 'for a format SaTeX does not read')];
    said.push(`SaTeX analyzed ${tally(['', run, '', search_('', [['has', 'analyzed']], '-day')])} of the ${num(run + open + rest[1][1])} with a file to load${when}.`,
      ...rest.filter((c) => c[1]).map((c) => `${tally(c)}.`));
  }
  const none = Object.keys(WHATS).map((k): Tally => {
    const chips: Chip[] = [['has', 'unloadable'], ['kind', k]];
    return [WHATS[k][0].toLowerCase(), d.packages.filter(filter(d, chips)).length, '', search_('', chips)];
  }).filter((c) => c[1]);
  const lines = [said.join(' '), others.filter((c) => c[1]).map(tally).join(', '), none.length ? `No file for any engine: ${none.map(tally).join(', ')}.` : ''];
  const text = lines.filter(Boolean).map((l) => `<p>${l}</p>`).join('');
  return text && `<details class="tl-sum-more"><summary>Details</summary>${text}</details>`;
}
const LATELY = 6;
/** The packages whose last version is the newest, where its day is known. */
function lately(d: Data): string {
  const l = d.packages.filter((p) => p.changed !== null).sort((a, b) => b.changed! - a.changed! || (a.low < b.low ? -1 : 1)).slice(0, LATELY);
  if (l.length < 2) return '';
  const item = (p: Pkg) => `<li>${to('p', p.name, esc(p.name))} <small>${dateText(iso(p.changed!))}</small></li>`;
  return `<div class="tl-lately"><h3>Changed last</h3><ul>${l.map(item).join('')}</ul><a href="${esc(search_('', [], '-changed'))}">All by date</a></div>`;
}
/** The packages that do not load in the newest release, by what that says about them. Without TeX's own word on the
 * same document nothing is said. */
function failures(d: Data): string {
  const loads = d.stats.sat?.common?.loads, newest = loads?.years.at(-1);
  if (!loads || !newest) return '';
  const ENGINE = /\blua|\bxe\(?(la)?\)?tex|pdf\(?(la)?\)?tex|\bengine/i; // as package_pages.py reads a message
  const groups: [string, string, string[]][] = [['ok', 'Only SaTeX stops, TeX loads them', []], ['error', 'TeX stops too', []], ['engine', 'Made for another engine', []]];
  for (const [name, of] of loads.names ?? []) {
    const v = of[newest];
    if (!Array.isArray(v) || !v[3]) continue;
    const [, message, takes = '', tex] = v;
    const kind = tex === 'ok' ? 'ok' : takes.endsWith(' only') || ENGINE.test(message) ? 'engine' : 'error';
    let since = loads.years.length - 1;
    while (since > 0 && Array.isArray(of[loads.years[since - 1]])) since--;
    const why = takes || message.replace(/^(?:(?:Fatal|Critical) )?(?:(?:Package|Class) \S+|LaTeX) Error: /, '').replace(/ \(\S+\) .*$|\.? See the .*$/, '');
    const years = loads.years[since] === newest ? String(newest) : `${loads.years[since]}–${newest}`;
    groups.find((g) => g[0] === kind)![2].push(`<li>${to('p', name, esc(name))} <small>${esc(why)}</small><em>${years}</em></li>`);
  }
  const all = groups.reduce((n, g) => n + g[2].length, 0);
  if (all < 3) return '';
  const list = groups.filter((g) => g[2].length).map(([, title, rows]) => `<h4>${title} <span class="tl-n">${num(rows.length)}</span></h4><ul>${rows.slice(0, 4).join('')}</ul>`).join('');
  return `<section class="tl-fig tl-out"><figcaption><h3>Packages that do not load in ${newest}</h3></figcaption>${list}<p><a href="${esc(search_('', [['same', `bad-${newest}`]], '-needed'))}">All that stop in ${newest}</a></p></section>`;
}
function overview(d: Data): View {
  const last = d.years.length - 1, newest = d.years[last], first = d.years[0], sat = d.stats.sat, c = d.ctan, plots: Plots = {}, one = (k: string, v: string | number) => search_('', [[k, String(v)]]);
  const count = (...chips: Chip[]) => { const keep = filter(d, chips); return d.packages.filter(keep).length; }, state = (v: string) => [count(['state', v]), hue(['state', v]), one('state', v)] as [number, string, string];
  const whole: [string, number, string, string, string?][] = c ? [[`in TeX Live ${newest}`, ...state('tl')], ['in another package', ...state('part'), 'CTAN lists it, TeX Live ships it inside another package'], ['only on CTAN', ...state('ctan')], ['gone from TeX Live', ...state('was')], ['from repositories', ...state('git')]]
    : [[`in TeX Live ${newest}`, count(['in', String(newest)]), hue(['state', 'tl']), one('in', newest)], ['gone from TeX Live', count(['gone', String(newest)]), hue(['state', 'was']), one('gone', newest)]];
  const run = count(['has', 'analyzed']), open = count(['has', 'open']);
  const others = (d.dists ?? []).slice(1).map((x): Tally => [`in ${x.name}`, count(['ships', x.key]), '', one('ships', x.key)]);
  const head = `<section class="tl-sum" aria-label="packages"><h2 class="tl-total"><a href="#sort=-needed">${num(d.packages.length)} packages</a></h2>${
    parts(whole)
  }<p class="tl-sum-key">${whole.filter((c) => c[1]).map((c) => `<span class="${c[2]}">${tally(c)}</span>`).join('')}</p>${lately(d)}${details(d, others, run, open)}</section>`;

  // TeX Live alone tells a package's history: CTAN and MiKTeX show that of the packages they have
  const ways: [name: string, label: string, title: string, key: string][] = [];
  const history = (name: string, label: string, title: string, rows: Release[], unknown = 0, lead = (y: number) => link({ y })) => {
    const under = (k: string, of: string, f: (r: Release) => number, sign: string): Under => [k, of, rows.map((r, i) => i ? `${sign}${num(f(r))}` : null), name === 'releases' ? rows.map((r, i) => i && f(r) ? link({ y: r.year, c: k }) : null) : undefined];
    plots[name] = { t: 'columns', years: d.years, label: `${title} per release`, unit: 'packages', parts: PARTS, h: 290, under: [under('added', 'new', (r) => r.added, '+'), under('removed', 'removed', (r) => r.removed, '−')], cols: rows.map((r, i) => ({ up: i ? [['same', r.total - r.added - r.updated], ['updated', r.updated], ['added', r.added]] : [['same', r.total]], href: lead(r.year), tip: [`${r.year}: ${num(r.total)} packages`, ...(i ? [`${num(r.updated)} updated`, `${num(r.added)} new`, `${num(r.removed)} removed`] : [])].join('\n') })) };
    ways.push([name, label, title, legend(PARTS) + (unknown ? `<span class="tl-key" title="never in TeX Live, whose releases this chart counts">+ ${num(unknown)} without a release</span>` : '')]);
  };
  const of = (name: string, label: string, title: string, chips: Chip[], in_: (p: Pkg) => boolean) => {
    const all = d.packages.filter(in_), known = all.filter((p) => p.present), n = (f: (p: Pkg) => boolean) => known.reduce((t, p) => t + Number(f(p)), 0);
    if (known.length >= ENOUGH) history(name, label, title, d.years.map((year, i) => ({ year, total: n((p) => has(p, i)), added: n((p) => addedAt(p, i)), removed: n((p) => removedAt(p, i)), updated: n((p) => has(p, i) && !addedAt(p, i) && (p.updated >> i & 1) === 1) })), all.length - known.length, (y) => search_('', [['in', String(y)], ...chips], '-needed'));
  };
  if (c) of('ctan', 'CTAN', 'Packages on CTAN', [['ships', 'ctan']], listed);
  (d.dists ?? []).forEach((x, k) => k && of(x.key, x.name, `Packages in ${x.name}`, [['ships', x.key]], (p) => shipped(p, k)));
  history('releases', 'TeX Live', 'Packages in TeX Live', d.releases);
  const switch_ = (on: string) => ways.length > 1 ? `<span class="tl-ways" role="group" aria-label="Packages of">${ways.map(([name, label]) => `<button type="button" data-way="${name}" aria-pressed="${name === on}">${esc(label)}</button>`).join('')}</span>` : '';
  const wide = [`<div class="tl-switched">${ways.map(([name, , title, key], i) => figure(name, title, plots[name], 290, switch_(name) + key).replace('<figure ', i ? '<figure hidden ' : '<figure ')).join('')}</div>`], m = d.stats.map;
  const known = (d.stats.answered ?? 0) >= ENOUGH;
  if (known && m?.nodes.length) {
    const group = (n: string) => { const p = d.byName.get(n), t = p?.topics.map((t) => d.topics[t]).filter((t) => !/^tagged-pdf/.test(t)).map(groupOf).find((g) => g[1] !== 'grey'); return t ?? groupOf(''); }, groups = m.nodes.map(group);
    plots.map = { t: 'map', ...m, look: groups.map((g) => g[1]) };
    wide.push(figure('map', 'Core packages and their relations', plots.map, 0, `<span class="tl-key">${[...new Map(groups.map((g) => [g[0], g])).values()].sort((a, b) => Number(a[1] === 'grey') - Number(b[1] === 'grey')).map((g) => `<button type="button" class="${mark(shapeOf('topic'), g[1])}" data-group="${g[1]}" aria-pressed="false">${esc(g[0])}</button>`).join('')}</span>`));
  }
  const figs: string[] = [];
  const moved = sat?.common?.changes;
  if (moved?.rows?.length && moved.packages >= SOME) {
    const total = (n: string) => moved.rows!.reduce((t, m) => m[0] === n ? t + m[3] + m[4] : t, 0), lost = new Map([...new Set(moved.rows.map((m) => m[0]))].map((n) => [n, total(n)])), uses = (m: Moved) => d.byName.get(m[0])?.needed ?? 0;
    const rows = [...moved.rows].sort((a, b) => lost.get(b[0])! - lost.get(a[0])! || uses(b) - uses(a) || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] - b[1])), sum = (k: 3 | 4 | 5) => rows.reduce((n, m) => n + m[k], 0), all = moved.pairs.filter((b) => b.lost + b.altered + b.grew).map((b): Chip => ['same', `changed-${b.to}`]), pairs = moved.pairs.map((b): [number, number] => [b.from, b.to]), without = d.years.filter((y) => !pairs.flat().includes(y));
    plots.changes = { t: 'moves', years: d.years, pairs, rows };
    figs.push(figure('changes', 'Commands changed between releases', plots.changes, 0, `<span class="tl-key"><span><a href="${esc(search_('', all, '-needed'))}">${num(lost.size)} of ${some(moved.packages, 'package')}</a></span><span class="tl-u-removed">−${num(sum(3))} gone${sum(4) ? `, ${num(sum(4))} with changed arguments` : ''}</span><span class="tl-u-added">+${num(sum(5))} new</span>${without.length ? `<span>not analyzed yet: ${without.join(', ')}</span>` : ''}</span>`));
  }
  const out = failures(d);
  if (out) figs.push(out);
  const byUse = (a: Pkg, b: Pkg) => b.needed - a.needed || (a.low < b.low ? -1 : 1), used = (l: Pkg[], look = ''): Item[] => [...l].sort(byUse).slice(0, LINES).map((p) => ({ label: p.name, href: link({ p: p.name }), n: p.needed, look, title: `${p.short}, used by ${some(p.needed, 'package')}` }));
  const styles = d.packages.filter((p) => p.where === 0 && p.files.length), kinds = ([['works', 'green', ['tagged-pdf']], ['in part', 'amber', ['tagged-pdf-partially']], ['does not', 'red', ['tagged-pdf-incompatible', 'tagged-pdf-unsupported']]] as [string, string, string[]][]).map(([t, look, keys]) => { const known = keys.filter((k) => d.topics.includes(k)), chips = known.map((k): Chip => ['topic', k]); return { t, look, chips, l: chips.length ? styles.filter(filter(d, chips)) : [] }; });
  if (kinds.some((k) => k.l.length)) {
    const all = [...kinds, { t: 'not tested', look: 'grey', chips: [['has', 'untagged']] as Chip[], l: styles.filter(filter(d, [['has', 'untagged']])) }], uses = all.map((k) => k.l.reduce((s, p) => s + p.needed, 0)), most = [Math.max(...all.map((k) => k.l.length), 1), Math.max(...uses, 1)];
    const bar = (n: number, i: number) => `<i><b style="width:${(100 * n / most[i]).toFixed(1)}%"></b></i><em>${num(n)}</em>`;
    figs.push(`<section class="tl-card tl-two"><h3 title="The packages of TeX Live with a file to load, as the LaTeX Project and CTAN say. Not tested: neither says anything of them yet.">Tagged PDF</h3><p class="tl-cols" aria-hidden="true"><span></span><span>packages</span><span>uses</span></p><ol>${all.map((k, i) => `<li class="${mark('square', k.look)}"><a href="${esc(search_('', k.chips, '-needed'))}" aria-label="${esc(`${k.t}: ${some(k.l.length, 'package')}, ${num(uses[i])} uses`)}"><span class="tl-name">${esc(k.t)}</span>${bar(k.l.length, 0)}${bar(uses[i], 1)}</a></li>`).join('')}</ol></section>`);
    const not = all[2];
    if (not.l.length) figs.push(`<div class="tl-column">${figs.pop()}${answer('Most used without tagging support', search_('', not.chips, '-needed'), not.l.length, used(not.l, mark('square', 'red')))}</div>`);
  }
  const packages = d.packages.filter((p) => p.what === 'package' && p.needed && p.files.length), instead = replaced(d);
  const classes = (d.stats.classes ?? []).slice(0, LINES).map(([file, n]): Item => (
    { label: self.satexQuery.stem(file), href: link({ p: file }), n, title: `${file}, used by ${some(n, 'package')}` }
  ));
  const cards = packages.length > 2 ? [answer('Most used packages', search_('', [['kind', 'package']], '-needed'), null, used(packages))] : [];
  if (known && classes.length > 2) cards.push(answer('Most used classes', search_('', [['kind', 'class']], '-needed'), null, classes));
  if (instead.length > 2) cards.push(answer('Superseded', link({ v: 'superseded' }), instead.length, instead.map(([n, by, k, since]) => ({
    label: n,
    href: link({ p: n }),
    note: `→ ${by}${since ? ` ${since}` : ''}`,
    more: k ? stillUse(n, k) : undefined,
    title: `${n}, superseded by ${by}${since ? ` since ${since}` : ''}`,
  }))));
  const what = Object.keys(WHATS).map((k) => ({ label: WHATS[k][0], href: one('kind', k), n: count(['kind', k]), look: hue(['kind', k]) })).filter((i) => i.n);
  const [releases, ...map] = wide, kinds_ = what.length > 1 ? [answer('Kinds', '', null, what)] : [];
  const large = map.length ? [`<div class="tl-column">${releases}${kinds_.join('')}</div>`, ...map] : [releases, ...kinds_];
  return { plots, html: `${head}<div class="tl-figs tl-large">${large.join('')}</div><div class="tl-figs tl-lists" data-tile="lists">${[...figs, ...cards].join('')}</div>` };
}

function shares(n: number, most: number, even = false): number[] {
  const c = even ? Array.from({ length: most }, (_, i) => most - i).find((k) => n % k === 0)! : n % most && most > 3 && n % (most - 1) === 0 ? most - 1 : most, row = Array<number>(Math.floor(n / c)).fill(c), rest = n % c;
  if (rest === 1 && c > 2 && row.length) row.splice(-1, 1, Math.ceil((c + 1) / 2), Math.floor((c + 1) / 2)); else if (rest) row.push(rest);
  return row;
}

const sound = (t = '') => /^(?:[[{<]\S*$|\^\^|[%*]|-|From File:|Takes \w+ arguments? and keeps |A command that can be used only in the preamble |Package \S+ |no \S+ option)|\\NEW|~?\\(?:scs|cs|cmd)\b|\*?v\d+\.\d+ |[\w`\\]@\w|\\\w+"\w|[?:]$|\$Id/.test(t) ? '' : t;
function joined(t: string): string {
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

/** A release's list of changes: new and removed packages say what they are, the updated ones are too many for that. */
function changeList(c: ChangeKind, l: Pkg[], open: boolean): string {
  const body = c === 'updated' ? names(l.map((p) => p.name))
    : `<ul class="tl-names tl-told">${l.map((p) => `<li>${to('p', p.name, esc(p.name))}${p.short ? ` <small>${esc(p.short)}</small>` : ''}</li>`).join('')}</ul>`;
  return `<details class="tl-sec" data-c="${c}"${open ? ' open' : ''}><summary><h3>${c}</h3> <span class="tl-n">${num(l.length)}</span></summary>${body}</details>`;
}
/** A number of the release that is also the way to what it counts. */
const stat = (label: string, value: string, href = '') => `<div><dt>${esc(label)}</dt><dd>${href ? `<a href="${esc(href)}">${esc(value)}</a>` : esc(value)}</dd></div>`;
function release(d: Data, year: number, open: string): View {
  const i = d.years.indexOf(year);
  if (i < 0) return { html: `${crumbs(['No such release'])}<p>No release ${esc(year)}.</p>` };
  const r = d.releases[i], b = d.stats.sat?.broken?.find((x) => x.to === year && x.packages >= ENOUGH);
  const unrun = d.stats.sat?.years?.[year] === 'list'
    ? `<p class="muted">SaTeX has not analyzed this release yet.</p>\n`
    : '';
  const years = `<nav class="tl-years" aria-label="releases">${d.years.map((y) => `<a href="${link({ y })}"${y === year ? ' aria-current="page"' : ''}>${y}</a>`).join('')}</nav>`;
  const found = i ? CHANGES.map((c): [ChangeKind, Pkg[]] => [c, changed(d, i, c)]) : [];
  const stats = [
    stat('Packages', num(r.total), search_('', [['in', String(year)]])),
    ...found.map(([c, l]) => stat(c === 'added' ? 'New' : c === 'removed' ? 'Removed' : 'Updated', num(l.length), l.length ? link({ y: year, c }) : '')),
    ...(r.size ? [stat('Download', bytes(r.size))] : []),
    ...(r.kernel ? [stat('LaTeX kernel', `${r.kernel}${r.patch ? `, patch level ${r.patch}` : ''}`)] : []),
  ].join('');
  const lists = i ? found.map(([c, l]) => changeList(c, l, open === c || (!open && c === 'added'))).join('') : `<p class="muted">The oldest release here, nothing to compare with.</p>`;
  const gone = b ? `<p class="tl-lead"><a href="${esc(search_('', [['broken', String(year)]]))}">${some(b.gone, 'command')} gone and ${num(b.sig)} changed</a> since ${b.from}.</p>` : '';
  return { title: `TeX Live ${r.year}`, html: `${crumbs([`TeX Live ${r.year}`])}<div class="tl-head"><h2>TeX Live ${r.year}</h2>${years}</div>
${unrun}<dl class="tl-stats">${stats}</dl>${gone}${lists}` };
}

/** What the page says of a package in the card beside its name: only what the data holds. */
function card(d: Data, p: Pkg, lists?: Lists | null): string {
  const facts: [string, string][] = [
    ['Engines', engines(d, p, lists)],
    ...(changedText(p) ? [['Last change', esc(changedText(p))] as [string, string]] : []),
    ...(p.cmds !== null ? [['Commands', num(p.cmds)] as [string, string]] : []),
    ...(p.needed ? [['Used by', some(p.needed, 'package')] as [string, string]] : []),
  ];
  const gone = placed(d, p);
  return `<div class="tl-hover"><p><b>${esc(p.name)}</b> <span>${esc(p.what)}${gone ? `, ${esc(gone)}` : ''}</span></p>${p.short ? `<p>${esc(p.short)}</p>` : ''}<dl>${facts.map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl></div>`;
}

const DOC = (name: string) => `https://texdoc.org/serve/${encodeURIComponent(name)}/0`;
const cmdId = (n: string) => `c-${encodeURIComponent(n)}`;
const KIND: Record<string, string> = { macro: 'command' };

/** A usage ending in an internal token (`\q_nil`) before `…` was read inside the package's own code: show only `…`. */
function arguments_(use: string): string {
  if (/[}\]?*>]\s*\\[^\s{}[\]]*[_@:][^\s{}[\]]*\s*…$/.test(use)) return ' …';
  let n = 0;
  return use.replace(/⟨⟨([^⟨⟩]*)⟩⟩/g, '⟨$1⟩').replace(/⟨([^⟨⟩]*)⟩/g, (all, what: string) => {
    n++;
    return what === 'definition body' ? `⟨arg${n}⟩` : all;
  });
}
function call(c: Cmd, asked = '', year = 0, cut = (args: string, _name: string) => args): string | null {
  const name = shownName(idOf(c)), use = (year && c.was?.toSorted((a, b) => a[0] - b[0]).find((w) => w[0] >= year)?.[1]) || c.use;
  return use?.startsWith(name) ? `<b>${marked(name, asked)}</b>${esc(cut(arguments_(use.slice(name.length)), name))}` : null;
}
const scope = (c: Cmd) => `${c.k === 'function' ? tag('function', 'fx') : ''}${c.gives ? tag(`gives ${c.gives}`, 'ok') : ''}`;

/** `in tikzpicture, \\tikz{…}`: a name with a backslash works inside what it is given. */
const within_ = (l: string[]) => `in ${l.map((n) => n.startsWith('\\') ? `${n}{…}` : n).join(', ')}`;
/** What each part of an xparse-like signature asks the writer for, `null` where a part is not one of these. */
function argumentsOf(sig = ''): [shape: string, says: string][] | null {
  const group = String.raw`\{((?:[^{}]|\{[^{}]*\})*)\}`;
  const forms: [RegExp, (m: string[]) => [string, string]][] = [
    [/^m/, () => ['{…}', 'required']],
    [/^o/, () => ['[…]', 'optional']],
    [RegExp(`^O${group}`), (m) => ['[…]', m[1] ? `optional, ${m[1]} if left out` : 'optional, empty if left out']],
    [/^s/, () => ['*', 'optional star']],
    [/^t(\\[A-Za-z@]+|\S)/, (m) => [m[1], `optional ${m[1]}`]],
    [/^d(\S)(\S)/, (m) => [`${m[1]}…${m[2]}`, 'optional']],
    [RegExp(`^D(\\S)(\\S)${group}`), (m) => [`${m[1]}…${m[2]}`, m[3] ? `optional, ${m[3]} if left out` : 'optional, empty if left out']],
    [/^r(\S)(\S)/, (m) => [`${m[1]}…${m[2]}`, 'required']],
    [/^g/, () => ['{…}', 'optional']],
    [/^v/, () => ['|…|', 'required, read as typed']],
    [/^l/, () => ['…{', 'all text up to the next group']],
    [RegExp(`^u${group}`), (m) => [`…${m[1]}`, `all text up to ${m[1]}`]],
    [RegExp(`^e${group}`), (m) => [m[1], `optional, after ${[...m[1]].join(' or ')}`]],
    [/^⟨cs⟩/, () => ['⟨command⟩', 'a command name']],
    [/^\[=\]/, () => ['=', 'optional equals sign']],
    [/^⟨number⟩/, () => ['⟨number⟩', 'a number']],
    [/^⟨dimen⟩/, () => ['⟨length⟩', 'a length']],
    [/^‹(.)›/u, (m) => [m[1], `the character ${m[1]}`]],
    [/^…/, () => ['…', 'and more, not told']],
  ];
  const found: [string, string][] = [];
  let rest = sig.trim();
  while (rest) {
    let match: RegExpExecArray | null = null;
    const form = forms.find(([like]) => (match = like.exec(rest)));
    if (!form) return null;
    found.push(form[1](match!));
    rest = rest.slice(match![0].length).trimStart();
  }
  return found;
}

const FX_SHOWN = 6, MATES = 40;
/** What a row and a command's page say of it in short. */
function commandTags(c: Cmd, s: Sat): string[] {
  const chips: string[] = [];
  for (const [year, t] of Object.entries(s.tls ?? {}).sort((a, b) => Number(b[0]) - Number(a[0]))) {
    if (t.new?.includes(c.n)) chips.push(tag(`new in ${t.to ?? s.tl ?? ''}`, 'ok', `not in ${year}`));
    const sig = t.sig?.find((x) => x[0] === c.n);
    if (sig) chips.push(tag(`changed in ${t.to ?? s.tl ?? ''}`, 'warn', `${sig[1] || 'no arguments'} before, ${sig[2] || 'no arguments'} now`));
  }
  if (c.k && c.k !== 'macro' && c.k !== 'environment' && c.k !== 'function') chips.push(tag(KIND[c.k] ?? c.k, 'fx'));
  for (const [until, use] of c.was ?? []) if (use !== c.use) chips.push(tag(`until ${until}: ${use}`, 'muted'));
  if (scope(c)) chips.push(scope(c));
  if (c.in?.length) chips.push(tag(within_(c.in), 'tl-fx tl-in', c.again ? 'there it means this, outside something else' : 'it works only there'));
  if (c.also?.length) chips.push(tag(`means something else ${within_(c.also)}`, 'muted'));
  if (c.maybe) chips.push(tag('not always defined', 'muted', 'defined on some paths only'));
  for (const f of (c.fx ?? []).slice(0, FX_SHOWN)) { const [t, ...more] = Array.isArray(f) ? f : [f]; chips.push(tag(String(t), 'fx', more.join(' '))); }
  const unshown = (c.fx?.length ?? 0) - FX_SHOWN;
  if (unshown > 0) chips.push(tag(`+${num(unshown)} more changes`, 'muted'));
  return chips;
}
const placeOf = (c: Cmd, s: Sat) => {
  const path = c.f === undefined ? undefined : s.files?.[c.f];
  return path ? self.satexPlace(path, c.l) : '';
};

/** A row of a command list. `data-of` says whose data the panel reads. */
function command(c: Cmd, s: Sat, p: Pkg): string {
  const id = idOf(c), name = shownName(id), chips = commandTags(c, s), to_ = esc(link({ p: p.page ?? p.name, c: id }));
  const sig = `<a class="tl-sig" href="${to_}">${call(c) ?? `<b>${esc(name)}</b>`}</a>`;
  const options = optionsOf(s, c);
  if (options.length) chips.push(`<a class="tl-tag tl-fx" href="${to_}">${some(options.length, 'option')}</a>`);
  const place = placeOf(c, s);
  return `<div id="${esc(cmdId(id))}${c.again ? '-in' : ''}" data-of="${esc(p.name)}"${p.page ? ` data-in="${esc(p.files[0])}"` : ''}>${sig}${place ? ` <small class="tl-at">${place}</small>` : ''}${
    chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''
  }</div>`;
}

const meanings = (s: Sat, id: string) => [...s.cmds ?? [], ...(Array.isArray(s.changed) ? s.changed : [])].filter((c) => idOf(c) === id);

/** All the data says of the command or environment `id`, each of its meanings: its page, and the panel beside a list.
 * `mates` are the others of its group, `manual` the address of the package's manual. */
function commandBody(id: string, s: Sat, p: Pick<Pkg, 'name' | 'page'>, mates: string[], manual = ''): string {
  const found = meanings(s, id), page = p.page ?? p.name, name = shownName(id);
  if (!found.length) return '';
  const own = Object.keys(s.own ?? {});
  const others = (s.issues ?? []).filter((i) => i.k === 'clash' && i.n === found[0].n);
  const meaning = (c: Cmd) => {
    const facts: string[] = [];
    const fact = (title: string, body: string) => { if (body) facts.push(`<dt>${title}</dt><dd>${body}</dd>`); };
    const taken_ = argumentsOf(c.sig), options = optionsOf(s, c), givers = (c.o ?? []).flatMap((at) => own[at] ?? []);
    fact('Works only in', (c.in ?? []).map((place) => code(place.startsWith('\\') ? `${place}{…}` : place)).join(' '));
    fact('Arguments', taken_?.length ? `<ol class="tl-args">${taken_.map(([shape, says]) => `<li>${code(shape)} ${esc(says)}</li>`).join('')}</ol>` : c.use ? '' : '<span class="muted">not known</span>');
    fact('Changes', (c.fx ?? []).map((f) => esc(Array.isArray(f) ? f.join(' ') : f)).join(', '));
    fact('Defined in', placeOf(c, s));
    const releases = Object.entries(s.tls ?? {}).flatMap(([year, t]) => {
      const to_ = esc(t.to ?? s.tl ?? ''), sig = t.sig?.find((x) => x[0] === c.n);
      return [t.new?.includes(c.n) ? `new in ${to_}, not in ${esc(year)}` : '', sig ? `changed in ${to_}: ${code(sig[1] || 'no arguments')} before, ${code(sig[2] || 'no arguments')} now` : ''].filter(Boolean);
    });
    fact('Releases', releases.join('<br>'));
    if (own.length > 1 && givers.length && givers.length < own.length) fact('Defined by loading', givers.map((file) => code(self.satexQuery.stem(file))).join(' '));
    fact('Also defined by', [...new Map(others.map((i) => [i.other!, i.how ?? '']))].map(([other, how]) => `${to('p', other, esc(other))} <span class="muted">${esc(HOW[how]?.[0] ?? how)}</span>`).join(', '));
    if (c.man) fact('Manual', manual ? `<a href="${esc(manual)}" rel="noopener">the manual names it</a>` : 'names it');
    const doc = sound(c.doc), chips = commandTags({ ...c, in: undefined, fx: undefined }, s);
    return `<section class="tl-meaning"><p class="tl-call">${call(c) ?? `<b>${esc(name)}</b>`}</p>${chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''}${doc ? `<p>${prose(doc)}</p>` : ''}<dl class="tl-about">${facts.join('')}</dl>${
      options.length ? `<h3>Options</h3>${taken(options, name)}` : s.modeled ? `<p><a href="${esc(link({ p: page, s: 'options' }))}">Options of the package</a></p>` : ''
    }</section>`;
  };
  const near = mates.filter((m) => m !== id).slice(0, MATES);
  const mate = (m: string) => `<li><a class="tl-sig" href="${esc(link({ p: page, c: m }))}">${esc(shownName(m))}</a></li>`;
  const related = near.length ? `<div class="tl-near"><h3>In the same group</h3><ul class="tl-grid">${near.map(mate).join('')}</ul></div>` : '';
  return `${found.map(meaning).join('')}${related}`;
}
function commandList(list: Cmd[], s: Sat, p: Pkg): string {
  const entry = (l: Cmd[]) => {
    const doc = sound(l[0].doc);
    return `<li class="tl-cmd">${l.map((c) => command(c, s, p)).join('')}${
      doc ? `<p>${prose(doc)}</p>` : ''
    }</li>`;
  };
  return [...Map.groupBy(list, (c) => sound(c.doc) || idOf(c)).values()].map(entry).join('');
}
/** A list this long is shown in groups. A group smaller than `SMALL` joins a common one. */
const GROUP_FROM = 40, SMALL = 3, ONE_FILE = 0.9, PLACES = 3;
const KINDS_OF: Record<string, string> = { macro: 'Macros', alias: 'Aliases', register: 'Registers', length: 'Lengths', switch: 'Switches', function: 'Functions', environment: 'Environments' };
interface Cluster { key: string; title: string; said?: string; in?: boolean; cmds: Cmd[] }

/** The clusters of `list` by `key`, the small ones gathered in one called `rest`, which stands last. */
function gathered(list: Cmd[], key: (c: Cmd) => string, title: (key: string) => string, rest: string): Cluster[] {
  const all = [...Map.groupBy(list, key)];
  const small = all.filter(([, l]) => l.length < SMALL);
  const pool = small.length > 1 ? small.flatMap(([, l]) => l) : [];
  const kept = all.filter(([, l]) => !pool.length || l.length >= SMALL).map(([k, cmds]) => ({ key: k, title: title(k), cmds }));
  return pool.length ? [...kept, { key: 'other', title: rest, cmds: pool }] : kept;
}

/** A group's heading for commands that work only in `places`: the first few of many. */
const onlyTitle = (places: string[]) => `Only ${within_(places.slice(0, PLACES))}${places.length > PLACES ? ` and ${num(places.length - PLACES)} more` : ''}`;

/** Groups of `list` by what the data says of each command: where alone it works, else the file that defines it, and
 * where nearly all are in one file, what it is. None where that makes one group, or the list is short. The list's order
 * is kept, so the group of the most used command comes first. */
function clusters(list: Cmd[], s: Sat): Cluster[] {
  if (list.length <= GROUP_FROM) return [];
  const inside = list.filter((c) => c.in?.length), free = list.filter((c) => !c.in?.length);
  const fileOf = (c: Cmd) => s.files?.[c.f ?? -1]?.split('/').at(-1) ?? '';
  const byFile = [...Map.groupBy(free, fileOf).values()].map((l) => l.length);
  const files = byFile.filter((n) => n >= SMALL).length > 1 && Math.max(...byFile) < ONE_FILE * free.length;
  const found = files
    ? gathered(free, fileOf, (file) => file || 'File not known', 'Other files')
        .map((g) => ({ ...g, said: purpose(s.own?.[g.key]?.ident) }))
    : gathered(free, (c) => c.k ?? 'macro', (kind) => KINDS_OF[kind] ?? kind, 'Other kinds');
  const places = gathered(inside, (c) => c.in!.join(' '), () => '', 'Only inside something else')
    .map((g) => g.key === 'other' ? g : { ...g, in: true, title: onlyTitle(g.cmds[0].in!) });
  const all = [...found, ...places];
  return all.length > 1 ? all : [];
}

/** The folds of a list's groups, side by side while folded, each with an address of its own. */
function grouped(id: string, groups: Cluster[], s: Sat, p: Pkg, all: boolean): string {
  const page = p.page ?? p.name;
  const folds = groups.map((g) => {
    const at = `${id}~${page}~${g.key}`;
    const part = all ? g.cmds : g.cmds.slice(0, CMDS);
    const said = g.said ? ` <span class="tl-said">${esc(g.said)}</span>` : '';
    const more = g.cmds.length > part.length ? `<button type="button" class="button ghost small tl-all">Show all ${num(g.cmds.length)}</button>` : '';
    return `<details class="tl-sec tl-cluster${g.in ? ' tl-cluster-in' : ''}" id="s-${esc(at)}"><summary><h4>${esc(g.title)}</h4> <span class="tl-n">${num(g.cmds.length)}</span>${said} <a class="tl-anchor" href="${esc(link({ p: page, s: at }))}" aria-label="link to the group ${esc(g.title)}">#</a></summary><ul class="tl-cmds">${commandList(part, s, p)}</ul>${more}</details>`;
  });
  return `<div class="tl-clusters">${folds.join('')}</div>`;
}

/** Where alone each of `by` has the name, `''` for everywhere. */
const placed_ = (inside: Extra['inside'], name: string, by: Pkg[]) => {
  const at = by.map((p) => inside?.[name]?.[p.at]);
  return at.map((l) => l ? within_(l) : '');
};
/** Whose a name is that several packages define. `users` load another of them and have it as that one does, or
 * without a usage of their own: they take it over. The first of `own` is its home: the most loaded, of those loaded as
 * often one whose manual has the command. */
function homes(g: Group, x: Extra): { own: Pkg[]; users: Pkg[] } {
  const seen = (p: Pkg) => x.sigs?.get(p.name)?.get(g.name), usage = (p: Pkg) => { const c = seen(p); return c ? call(c, '', x.year) ?? '' : ''; };
  const loads = (p: Pkg, q: Pkg) => !!x.loads?.get(p.name)?.has(q.name);
  const takes = (p: Pkg, q: Pkg) => p !== q && loads(p, q) && !loads(q, p) && (!usage(p) || usage(p) === usage(q));
  const users = g.by.filter((p) => g.by.some((q) => takes(p, q)));
  // `g.by` has the most loaded first: the manual decides between those loaded as often (a manual alone made
  // `unitsdef` the home of `\SI`)
  const tie = (a: Pkg, b: Pkg) => a.needed === b.needed ? Number(!!seen(b)?.man) - Number(!!seen(a)?.man) : 0;
  return { own: g.by.filter((p) => !users.includes(p)).sort(tie), users };
}
/** The arguments that fit a row after `name`, cut after a whole group. */
function brief(use: string, name: string): string {
  const most = Math.max(6, 38 - name.length);
  const text = use.replace(/⟨arg\d+⟩/g, '…').replace(/…{2,}/g, '…');
  if (text.length <= most) return text;
  let depth = 0, end = 0;
  for (let i = 0; i < most; i++) {
    if ('[{(⟨<'.includes(text[i])) depth++;
    else if (']})⟩>'.includes(text[i]) && depth && !--depth) end = i + 1;
  }
  return `${text.slice(0, end).replace(/…$/, '')}…`;
}
/** The places where alone a package has the name. Shows one, environments before commands, and all on focus. */
function onlyIn(places: string[] = []): string {
  if (!places.length) return '';
  const isCommand = (place: string) => Number(place.startsWith('\\'));
  const sorted = [...places].sort((a, b) => isCommand(a) - isCommand(b));
  const full = esc(within_(sorted));
  const more = sorted.length - 1;
  if (!more) return `<span class="tl-where">${full}</span>`;
  const first = esc(within_(sorted.slice(0, 1)));
  const seen = `<span aria-hidden="true">${first} <small>+${num(more)}</small></span>`;
  return `<span class="tl-where" tabindex="0" data-tip="${full}">${seen}<span class="sr">${full}</span></span>`;
}
/** One row for each way to call a name. `tell`: the description of its only package was not said by the row above. */
function line(g: Group, x: Extra, all = false, asked = '', one = false, tell = true): string {
  const seen = (p: Pkg) => x.sigs?.get(p.name)?.get(g.name);
  const usage = (p: Pkg, cut?: typeof brief) => {
    const c = seen(p);
    return c ? call(c, asked, x.year, cut) ?? '' : '';
  };
  const { own, users } = homes(g, x);
  const found = [...Map.groupBy(own, (p) => usage(p))];
  // the home's way first, and those without a usage of their own told as others that have the name
  const ways = found.filter(([sig], i) => !i || sig), other = found.filter(([sig], i) => i && !sig).flatMap((w) => w[1]);
  const of = (p: Pkg) => {
    const parts: string[] = [];
    if (!one) parts.push(`<a href="${esc(link({ p: p.name, c: g.name }))}">${esc(p.name)}</a>`);
    const note = g.notes?.get(p);
    if (!one && note) parts.push(`<span class="muted">(${note})</span>`);
    const at = onlyIn(x.inside?.[g.name]?.[p.at]);
    if (at) parts.push(at);
    return parts.length ? `<span class="tl-p">${parts.join(' ')}</span>` : '';
  };
  const by = (l: Pkg[]) => {
    const most = all ? l.length : 6, rest = l.length - most;
    return `${l.slice(0, most).map(of).join(' ')}${rest > 0 && !one ? ` <button type="button" data-by="${esc(g.name)}" aria-label="show ${num(rest)} more packages">+${num(rest)}</button>` : ''}`;
  };
  const also = (l: Pkg[], more = '') => l.length && !one ? `<span class="tl-by${more}"><span class="muted">also in</span> ${by(l)}</span>` : '';
  return ways.map(([, l], i) => {
    const c = seen(l[0]);
    const name = usage(l[0], brief) || `<b>${marked(shownName(g.name), asked)}</b>`;
    const href = esc(link({ p: l[0].name, c: g.name }));
    const how = `<a class="tl-sig" href="${href}">${name}</a>${c ? scope(c) : ''}`;
    const told = [`<span class="tl-by">${by(l)}</span>`];
    if (i === ways.length - 1) told.push(also(other));
    if (i === 0) told.push(also(users, ' tl-users'));
    if (tell && !one && g.by.length === 1) told.push(`<span class="tl-what1">${esc(l[0].short)}</span>`);
    return `<div class="tl-row"><span class="tl-how">${how}</span><span class="tl-of">${told.join('')}</span></div>`;
  }).join('');
}
/** Whether row `i` is the first of its list to have its package alone: a description is said once. */
const tells = (l: Group[], i: number) => l[i].by.length === 1 && l.findIndex((g) => g.by.length === 1 && g.by[0] === l[i].by[0]) === i;
const unread = (g: Group, x: Extra, all = false) => g.by.filter((p) => p.cmds !== null).slice(0, all ? undefined : 12).filter((p) => !x.sigs?.has(p.name));
const lines = (l: Group[], x: Extra, asked = '', one = false, from = 0, to = l.length) => l.slice(from, to).map((g, i) => `<li${unread(g, x).length ? ` data-sig="${esc(g.name)}"` : ''}>${line(g, x, false, asked, one, tells(l, from + i))}</li>`).join('');
const sec = (id: string, title: string, n: number | string | null, body: string, open = true, mark = '') => `<details class="tl-sec" id="s-${id}"${open ? ' open' : ''}><summary><h3>${esc(title)}</h3>${mark}${n === null ? '' : ` <span class="tl-n">${typeof n === 'string' ? n : num(n)}</span>`}</summary>${body}</details>`;
const WIP = 'Rules between options are not checked against TeX yet.';
const copy = (text: string) => `<span class="tl-cp">${code(text)}<button type="button" class="tl-copy" data-copy="${esc(text)}" title="Copy" aria-label="copy ${esc(text)}"><svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5"/></svg></button></span>`;

const onCtan = (p: Pkg, x: Detail | null) => !!x?.key || !!x?.ctan || p.where === 1 || p.where === 3;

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

function holder(d: Data, name: string): Part | null {
  const q = name.trim().toLowerCase(), named = d.byName.get(name) ?? d.packages.find((p) => p.low === q);
  if (named && named.where !== 1) return { p: named, file: '' };
  const slash = name.lastIndexOf('/'), bundle = d.byName.get(name.slice(0, slash)), file = name.slice(slash + 1);
  if (bundle?.files.includes(file)) return { p: bundle, file };
  const part = d.byFile.get(q)?.[0];
  if (part) return mainFile(part.p) === part.file ? { p: part.p, file: '' } : part;
  return named ? { p: named, file: '' } : null;
}

function narrowed(d: Data, { p, file }: Part, x: Detail | null, s: Sat | null | undefined): [Pkg, Detail | null, Sat | null | undefined] {
  const own = s?.own?.[file], place = Object.keys(s?.own ?? {}).indexOf(file), users = own?.users ?? [];
  const lint = s?.lint?.filter((finding) => finding[2] === file);
  // what works only inside a command or environment has no place of its own: it is the file's that gives that one
  const given = new Set(s?.cmds?.filter((c) => c.o?.includes(place)).map((c) => idOf(c).replace(/^env:/, '')));
  const mine = (cmds?: Cmd[]) => cmds?.filter((c) => c.o ? c.o.includes(place) : c.in?.some((where_) => given.has(where_)));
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
    // what is loaded after this file, as its preamble says
    via: Object.fromEntries(Object.entries(s.via ?? {}).filter(([, how]) => how.split('\n').includes(`\\usepackage{${self.satexQuery.stem(file)}}`))),
  };
  return [part, detail, sat];
}

function nearest(d: Data, name: string, x: Extra): string {
  let q = name.trim();
  while (q.length > 3 && !search(d, q, [], x).length) q = q.slice(0, -1);
  return q;
}

const seen_ = (t: string) => t.replace(/ ([\p{C}\p{Z}\p{M}])$/u, (_, c: string) => ` ${{ ' ': 'space', '\t': 'tab' }[c] ?? (/\p{M}/u.test(c) ? `◌${c}` : `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`)}`);

type Answer = 'ok' | 'fails' | 'error' | 'open' | 'ask';
const ANSWERS: Record<Answer, { look: 'ok' | 'bad' | 'no' | 'ask'; text: string; with: string }> = {
  ok: { look: 'ok', text: 'loads', with: 'loads with' },
  fails: { look: 'bad', text: 'raises an error', with: 'raises an error with' },
  error: { look: 'no', text: 'raises an error', with: 'raises an error with' },
  open: { look: 'ask', text: 'cannot be decided', with: 'cannot be decided with' },
  ask: { look: 'ask', text: 'not analyzed', with: 'not analyzed with' },
};
function answered(state = 'ask'): { answer: Answer; words: string } {
  const at = state.indexOf(': ');
  const words = at < 0 ? '' : state.slice(at + 2).replace(/\s+/g, ' ').trim();
  return { answer: (at < 0 ? state : state.slice(0, at)) as Answer, words };
}
function engineRow(d: Data, p: Pkg, x: Detail, asked = false): string {
  const states = x.engines ?? {};
  const runs = (d.engines ?? []).flatMap(([, l]) => l).filter((e) => e in states)
    .map((e) => ({ name: engine_(e), ...answered(states[e]) }));
  if (!runs.length) return '';
  const badge = (run: typeof runs[number]) => {
    const { look, text } = ANSWERS[run.answer];
    // a file that says what it needs first is not broken
    return `<li class="tl-e-${asked && look !== 'ok' ? 'ask' : look}"><b>${run.name}</b> <span>${asked && look !== 'ok' ? 'asks for something first' : text}</span></li>`;
  };
  const said = [...Map.groupBy(runs.filter((run) => run.words), (run) => run.words)];
  const quotes = said.map(([words, of]) =>
    `<p class="tl-open">${of.map((run) => run.name).join(', ')}: <q>${esc(words)}</q></p>`
  );
  return `<ul class="tl-engines" aria-label="engines">${runs.map(badge).join('')}</ul>${
    quotes.join('')
  }`;
}
function origin(d: Data, p: Pkg, x: Detail, s: Sat | null | undefined): string {
  const a = s?.analyzed;
  if (s === undefined || (!a && !p.loads)) return '';
  if (!s && p.cmds !== null) return `<p class="tl-when">The analysis could not be loaded. ${AGAIN}</p>`;
  const facts = a ? analysis(p, a) : [missing_(d, p, x)];
  const older = a?.now ? ` <b>An older version than the one shipped now: revision ${a.rev}, now ${a.now}.</b>` : '';
  const why = a?.why ? `not complete: ${a.why}` : '';
  const args = s?.unchecked?.includes('signatures') ? 'arguments not analyzed' : '';
  const line = [...facts, why, args].filter(Boolean).map(esc).join(' · ');
  return line ? `<p class="tl-when">${line}${older}</p>` : '';
}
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

const strip_ = (n: string) => n.replace(/^\//, ''), lastPart = (n: string) => n.slice(n.lastIndexOf('/') + 1), upPart = (n: string) => n.slice(0, Math.max(0, n.lastIndexOf('/')));
/** Keys by their path, the values that are keys of their own told as their choice's. */
function keyMap(given: Key[]): Map<string, Key> {
  const all = new Map<string, Key>();
  for (const k of given) if (!k.n.includes('@')) { const n = k.kind ? strip_(k.n) : k.n; if (!all.has(n)) all.set(n, { ...k, n }); }
  for (const [n, k] of [...all]) { const o = all.get(upPart(n)); if (o && (o.type === 'choice' || o.kind === 'choice') && (k.type === 'flag' || !k.type)) { (o.choices = [...o.choices ?? []]).includes(lastPart(n)) || o.choices.push(lastPart(n)); all.delete(n); } }
  return all;
}
function keyRow(k: Key, cls = 'tl-cmd tl-key'): string {
const n = lastPart(k.n), vals = k.choices?.length ? k.choices : k.type === 'bool' ? ['true', 'false'] : null, type = vals ? vals.slice(0, 12).map(esc).join(' <i>|</i> ') + (vals.length > 12 ? ' <i>…</i>' : '') : k.type === 'flag' || !k.type || k.type === 'choice' ? '' : `⟨${esc(k.type)}⟩`;
  const bare = typeof k.default === 'string' && k.default && !(k.type === 'bool' && k.default === 'true') ? k.default : '';
  const chips = [k.default === 1 ? tag('on', 'ok', 'set without being asked for') : '', ...(k.needs ?? []).map((o) => tag(`needs ${o}`, 'fx')), ...(k.not ?? []).map((o) => tag(`not with ${o}`, 'warn')), ...[k.loads ?? []].flat().map((o) => `<a class="tl-tag tl-fx" href="${esc(link({ p: String(o) }))}">loads ${esc(o)}</a>`)].filter(Boolean);
  const unset = [k.initial ? tag(`initial: ${k.initial}`, 'fx') : '', bare ? tag(`default: ${bare}`, 'fx', 'its value when written without one') : ''].filter(Boolean).join(' ');
  return `<li class="${cls}"><code class="tl-kn"><b>${n === '*' ? 'any other' : esc(n)}</b></code><span class="tl-kt">${type}</span><span class="tl-kd">${unset}</span><div class="tl-kw">${k.doc ? `<p>${prose(k.doc)}</p>` : ''}${chips.length ? `<div class="tl-chips">${chips.join('')}</div>` : ''}</div></li>`;
}
const KEY_HEAD = '<li class="tl-key tl-key-head" aria-hidden="true"><span>Name</span><span>Takes</span><span>Value</span><span>What it does</span></li>';
const FIRST_OPTIONS = 6, MANY_OPTIONS = 20;
/** The options of `c`: the keys of the families its argument reads that the package has, documented ones first. */
function optionsOf(s: Sat, c: Cmd): Key[] {
  const families = new Set((c.fam ?? []).map(strip_));
  const found = families.size ? [...keyMap(s.keys ?? []).values()].filter((k) => families.has(upPart(k.n))) : [];
  // documented ones first, then those written in letters before `'` and `>`
  const sign = (k: Key) => Number(!/^\p{L}/u.test(lastPart(k.n)));
  return found.sort((a, b) => Number(!a.doc) - Number(!b.doc) || sign(a) - sign(b));
}
const keyList = (l: Key[]) => `<ul class="tl-cmds tl-keys">${l.map((k) => keyRow(k, 'tl-key')).join('')}</ul>`;
/** The first of a command's options, the others behind one click, with a filter where they are many. */
function taken(l: Key[], name: string): string {
  const rest = l.slice(FIRST_OPTIONS);
  const find = l.length > MANY_OPTIONS ? `<input type="search" class="tl-find-key" placeholder="Filter the options" aria-label="filter the options of ${esc(name)}" autocomplete="off" spellcheck="false">` : '';
  return `<div class="tl-taken">${keyList(l.slice(0, FIRST_OPTIONS))}${rest.length ? `<details><summary>All ${num(l.length)} options</summary>${find}${keyList(rest)}</details>` : ''}</div>`;
}
/** Hides the options that do not have the filter's text in their name, the first ones too. */
function filterOptions(box: HTMLInputElement): void {
  const want = box.value.trim().toLowerCase();
  for (const li of box.closest('.tl-taken')!.querySelectorAll<HTMLElement>('li.tl-key:not(.tl-key-head)')) li.hidden = !li.querySelector('.tl-kn')!.textContent!.toLowerCase().includes(want);
}
/** `\draw[line w`: the command and what is typed of the option it asks for. */
function askedOption(q: string): { name: string; typed: string } | null {
  const [, name, list] = /^\\?([A-Za-z@]+\*?)\s*\[([^\]]*)\]?$/.exec(q.trim()) ?? [];
  return name ? { name: `\\${name}`, typed: list.slice(list.lastIndexOf(',') + 1).split('=')[0].trim().toLowerCase() } : null;
}
function optionsView(p: Pkg, c: Cmd, l: Key[], typed: string, known = true): View {
  const name = shownName(idOf(c)), found = l.filter((k) => lastPart(k.n).toLowerCase().includes(typed)).sort((a, b) => Number(!lastPart(a.n).toLowerCase().startsWith(typed)) - Number(!lastPart(b.n).toLowerCase().startsWith(typed)));
  const title = known ? `Options of ${name}` : `Keys of ${p.name}`;
  const note = known ? '' : `<p class="muted">Which of them ${code(name)} takes is not known yet.</p>`;
  return { title, html: `<h2 class="tl-heard">Results</h2><section class="tl-which"><h3>${known ? `Options of ${code(name)}` : esc(title)} <span class="tl-n">${num(found.length)}</span></h3><ul class="tl-plain"><li><a class="tl-sig" href="${esc(link({ p: p.page ?? p.name, c: idOf(c) }))}"><b>${esc(name)}</b></a> <span class="tl-by">${esc(p.name)}</span></li></ul>${note}${found.length ? keyList(found.slice(0, CMDS)) : `<p class="muted" role="status">No option has ${code(typed)} in its name.</p>`}</section>` };
}

function keyTree(s: Sat, own: string[], most: number): { n: number; html: string; more: boolean } {
  const foreign = /^(?:errors|handlers|(?:pgf|tikz)(?:\/|$))/, given = (s.keys ?? []).filter((k) => !foreign.test(strip_(k.n)) || own.some((o) => strip_(k.n).startsWith(`${o}/`)));
  const all = keyMap(given);
  const name = (f: string) => { const o = own.find((x) => f === x || f.startsWith(`${x}/`)); return o === undefined ? f : f.slice(o.length + 1); };
  const by = [...Map.groupBy(all.values(), (k) => name(upPart(k.n)))].sort((a, b) => Number(!!a[0]) - Number(!!b[0]) || b[1].length - a[1].length);
  let left = most;
  const html = by.map(([f, l]) => { const part = l.slice(0, Math.max(0, left)); left -= part.length; const list = `<ul class="tl-cmds tl-keys">${KEY_HEAD}${part.map((k) => keyRow(k)).join('')}</ul>`; return !part.length ? '' : by.length === 1 || !f ? list : `<details class="tl-family"><summary>${code(f)} <span class="tl-n">${num(l.length)}</span></summary>${list}</details>`; }).join('');
  return { n: all.size, html, more: all.size > most };
}

const HARMS = ['differs', '', 'wraps', 'same'];
const HOW: Record<string, [says: string, look: string]> = {
  differs: ['other text', 'warn'], wraps: ['one loads the other', 'muted'], same: ['the same', 'ok'], '': ['not compared', 'muted'],
};
const where = (at?: Place_) => at ? ` <small class="tl-at">${self.satexPlace(...at)}</small>` : '';
/** One row a command: who defines it besides `own`, each at its place, the harmful ones first. */
function shared(d: Data, own: string, l: Issue[]): string {
  const harm = (of: Issue[]) => Math.min(...of.map((i) => HARMS.indexOf(i.how ?? '')));
  const rows = [...Map.groupBy(l, (i) => i.n!)].sort(([a, x], [b, y]) => harm(x) - harm(y) || (a < b ? -1 : 1));
  const by = (name: string, at?: Place_) => `${d.byName.has(name) ? to('p', name, esc(name)) : esc(name)}${where(at)}`;
  const row = ([name, of]: [string, Issue[]]) => {
    const how = of[harm(of) === 0 ? of.findIndex((i) => i.how === 'differs') : 0].how ?? '';
    const [says, look] = HOW[how];
    const defines = [by(own, of[0].at), ...of.map((i) => by(i.other!, i.theirs))].join(', ');
    return `<li><a href="${esc(link({ p: own, c: name }))}">${code(shownName(name))}</a> ${tag(of.some((i) => i.args) ? 'other arguments' : says, look)} <span class="tl-defines">${defines}</span></li>`;
  };
  return `<ul class="tl-plain tl-shared">${rows.map(row).join('')}</ul>`;
}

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

function guide(p: Pkg, x: Detail, s: Sat | null | undefined, long: string, at: string, manual?: [string, string]): string {
  const docs = x.docs ?? [], others = docs.filter((f) => f !== manual), url = (f: string) => f.endsWith('.pdf') ? DOC(f) : at ? `${at}/${encodeURI(f)}` : '', short = (f: string) => f.slice(f.lastIndexOf('/') + 1);
  const books = others.map(([f, t]) => `<li>${url(f) ? out(url(f), t && t.length < 60 ? t : short(f)) : esc(short(f))}</li>`), said = long.toLowerCase();
  const told = byTold(x);
  const text = (c: Cmd) => /^[a-z]/.test(c.doc ?? '') ? '' : sound(c.doc);
  const named = (s?.cmds ?? []).filter((c) => !c.int && told.has(c.n) && !/[@_:]/.test(c.n) && call(c));
  const first = named.sort((a, b) => told.get(b.n)! - told.get(a.n)!).slice(0, 6);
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
      ? `<div><h3>Commands the manual names most</h3><ul class="tl-plain tl-first">${
        [...Map.groupBy(first, (c) => text(c) || idOf(c)).values()].map(shownFirst).join('')
      }</ul></div>`
      : ''
  }</section>`;
}

const SAYS = /[^.]*\b(?:supersed|deprecat|obsolete|replaced)[^.]*\./i;

const partOf = (p: Pkg, file: string) =>
  `${tag(called(file))}<span class="tl-tag">part of ${to('p', p.name, esc(p.name))}</span>`;

const LEVELS = 3, BUILDERS = 8;
type Load = { name: string; kind: string; date: string; missing: boolean; when?: string; under: Load[] };

/** What a load of `p` brings, each file once and under the one that loads it first. The package's own files are the
 * package itself. */
function loadTree(p: Pkg, x: Detail, s: Sat | null | undefined): Load[] {
  const own = new Set([p.name, ...p.files.map((f) => self.satexQuery.stem(f))]), when = s?.when ?? x.when ?? {};
  const loads = s?.loads?.length ? s.loads : (x.uses ?? x.deps ?? []).map((n) => ['package', n, p.name, '', 'read']);
  const all = [...loads, ...Object.keys(when).filter((n) => !loads.some((l) => l[1] === n)).map((n) => ['package', n, p.name, '', 'read'])];
  const from = new Map<string, typeof all>();
  for (const load of all) {
    const by = own.has(String(load[2])) || !load[2] ? p.name : String(load[2]);
    from.set(by, [...from.get(by) ?? [], load]);
  }
  const top: Load[] = [], seen = new Set(own), queue: [string[], Load[]][] = [[[p.name, ...own], top]];
  for (const [names, into] of queue) {
    for (const [kind, name, , date, found] of names.flatMap((n) => from.get(n) ?? [])) {
      const n = String(name);
      if (seen.has(n)) continue;
      seen.add(n);
      const load = { name: n, kind: kind && kind !== 'package' ? String(kind) : '', date: String(date ?? ''), missing: found === 'missing', when: when[n], under: [] };
      into.push(load);
      queue.push([[n], load.under]);
    }
  }
  return top;
}

const count = (loads: Load[]): number => loads.reduce((n, load) => n + 1 + count(load.under), 0);

function tree(d: Data, loads: Load[], newer: Map<string, string>, level = 1): string {
  const item = (load: Load) => {
    const { name, kind, date, missing, when, under } = load, by = newer.get(name);
    const notes = [kind, when !== undefined && (when ? `only ${whenOf(when)}` : 'only under a condition')].filter(Boolean).join(', ');
    const old = by ? ` <span class="tl-tag ${mark('triangle', 'amber')}" title="${esc(`superseded by ${by}`)}">superseded by ${holder(d, by) ? to('p', by, esc(by)) : esc(by)}</span>` : '';
    const below = !under.length ? '' : level < LEVELS ? tree(d, under, newer, level + 1)
      : `<details class="tl-more-loads"><summary>+ ${num(count(under))} more</summary>${tree(d, under, newer, level + 1)}</details>`;
    const link_ = holder(d, name) ? to('p', name, esc(name), [d.byName.get(name)?.short, date && `from ${date}`].filter(Boolean).join(', ')) : code(name);
    return `<li${when === undefined ? '' : ' class="tl-cond"'}><span>${link_}${notes ? ` <small>${esc(notes)}</small>` : ''}${missing ? ` ${tag('missing', 'warn')}` : ''}${old}</span>${below}</li>`;
  };
  return `<ul class="tl-needs">${loads.map(item).join('')}</ul>`;
}

/** Who loads `p`, the most used first, out of the packages satex has analyzed. */
function builders(d: Data, p: Pkg, x: Detail): string {
  const needs = [...new Set(x.needed ?? [])].filter((n) => n !== p.name).sort((a, b) => (d.byName.get(b)?.needed ?? 0) - (d.byName.get(a)?.needed ?? 0));
  const total = Math.max(p.needed, needs.length);
  if (!total) return '';
  const analyzed = d.packages.filter((q) => q.cmds !== null).length, built = needs.filter((n) => d.byName.get(n)?.cmds != null);
  const shown = (built.length ? built : needs).slice(0, BUILDERS);
  const said = built.length ? `${num(built.length)} of ${num(analyzed)} analyzed packages load it` : `${some(total, 'package')} load it`;
  const rest = total > shown.length ? ` <a href="${esc(search_('', [['loads', p.name]], '-needed'))}">All ${num(total)}</a>` : '';
  return `<h3>Used by</h3><p>${said}</p><ul class="tl-builders">${shown.map((n) => `<li>${to('p', n, esc(n))}</li>`).join('')}</ul>${rest ? `<p>${rest}</p>` : ''}`;
}

function dependencies(d: Data, p: Pkg, x: Detail, s: Sat | null | undefined): string {
  const loads = loadTree(p, x, s), used = builders(d, p, x), newer = new Map(replaced(d).map(([old, by]) => [old, by]));
  if (!loads.length && !used) return '';
  const got = loads.length ? `<h3>Loading it also loads</h3>${tree(d, loads, newer)}` : '';
  return `<section class="tl-deps" id="s-graph" aria-label="what it loads and who uses it"><div>${got}</div><div>${used}</div></section>`;
}

/** The version TeX Live has and where it differs the one of CTAN. */
function versionLine(version: string, dated: string, release: string, ctan?: string): string {
  if (!version) return ctan ? `${esc(ctan)} on CTAN` : '';
  const here = `${esc(version)}${dated ? ` of ${esc(dateText(dated))}` : ''}${release ? ` in ${release}` : ''}`;
  return ctan && ctan !== version ? `${here}, ${esc(ctan)} on CTAN` : here;
}

const taggedWords = (status: string) =>
  /incompatible|unsupported|^tagged-pdf-no/.test(status) ? 'not supported' : /part/.test(status) ? 'partly supported' : 'supported';

/** What `\ProvidesPackage` says of a file, without the date and version before it. */
const purpose = (ident = '') => ident.replace(/^\s*\d{4}[-/]\d\d?[-/]\d\d?\s*/, '').replace(/^(?:v|V|version )?\.?\d[\w.-]*\s*/, '')
  .replace(/^\([^)]*\)\s*/, '').replace(/^(?:v|ver|version)?\.?\s*\d[\w.-]*(?:\s*\([^)]*\))?$/i, '');

/** A list this long shows so many and folds the others, with a filter. */
const SHOWN_NAMES = 24;
/** Names side by side in as many columns as fit. */
function wrapped(items: string[], what: string): string {
  const list = (l: string[]) => `<ul class="tl-grid">${l.join('')}</ul>`;
  const rest = items.slice(SHOWN_NAMES);
  if (!rest.length) return list(items);
  const find = `<input type="search" class="tl-find-name" placeholder="Filter ${num(items.length)} ${what}" aria-label="filter the ${what}" autocomplete="off" spellcheck="false">`;
  return `<div class="tl-many-names">${find}${list(items.slice(0, SHOWN_NAMES))}<details><summary>${num(rest.length)} more</summary>${list(rest)}</details></div>`;
}

const PLAIN = ['\\usepackage', '\\documentclass'];
interface Loading { file: string; how: string; command: string; name: string }
/** The files not loaded by their own name, each with the command of its last line and the name it gives that. A file
 * with a row of its own among the classes and packages is told there. */
function loadedBy_(s: Sat | null | undefined, p: Pkg): Loading[] {
  const own = Object.keys(s?.own ?? {}), main = s?.main ?? mainFile(p);
  return Object.entries(s?.via ?? {}).flatMap(([file, how]) => {
    if (file === main) return [];
    const last = how.trim().split('\n').at(-1)!.trim();
    const [, command, options, named] = /^(\\[A-Za-z@]+\*?)\s*(?:\[([^\]]*)\])?\s*\{([^{}]*)\}$/.exec(last) ?? [];
    if (PLAIN.includes(command) && own.length > 1 && own.includes(file)) return [];
    // `\usepackage[german]{babel}` and `[bibstyle=apa]{biblatex}`: the option is what is loaded, the package the command's
    const [, key = '', value = options] = /^(?:([^=,]+=))?([^=,]+)$/.exec(options ?? '') ?? [];
    const asOption = value && named && self.satexQuery.stem(main ?? '') === named;
    return [{ file, how, command: asOption ? `${command}[${key}…]{${named}}` : command ?? '', name: asOption ? value : named ?? self.satexQuery.stem(file) }];
  });
}
/** What such files are called: a command that ends in `library` loads libraries. */
const calledAll = (l: Loading[]) => l.every((f) => /library$/.test(f.command)) ? 'libraries' : 'files';
const definedIn = (s: Sat, file: string) => (s.cmds ?? []).filter((c) => !c.int && s.files?.[c.f ?? -1]?.split('/').at(-1) === file);

/** One file loaded by a command of its own: its preamble and what it defines. Its page, and the panel. */
function fileBody(file: string, s: Sat, p: Pick<Pkg, 'name' | 'page'>): string {
  const how = s.via?.[file] ?? '', cmds = definedIn(s, file);
  const list = cmds.length ? `<h3>Commands <span class="tl-n">${num(cmds.length)}</span></h3><ul class="tl-grid">${cmds.map((c) => `<li><a class="tl-sig" href="${esc(link({ p: p.page ?? p.name, c: idOf(c) }))}">${esc(shownName(idOf(c)))}</a></li>`).join('')}</ul>` : '<p class="muted">No command of its own is known.</p>';
  return `<p class="muted">Put this before <code>\\begin{document}</code>:</p><p class="tl-preamble">${copy(how)}</p><p class="muted">File ${code(file)}</p>${list}`;
}

/** The section of what is loaded by commands of their own, one group a command. */
function librariesShown(s: Sat, p: Pkg, loaded: Loading[]): string {
  const page = p.page ?? p.name;
  const byCommand = [...Map.groupBy(loaded, (f) => f.command)];
  const item = (f: Loading) => {
    const n = definedIn(s, f.file).length;
    return `<li class="tl-lib" data-of="${esc(p.name)}"><a class="tl-sig" href="${esc(link({ p: page, c: `file:${f.file}` }))}">${esc(f.name)}</a>${n ? ` <small class="muted">${some(n, 'command')}</small>` : ''}</li>`;
  };
  const group = ([command, l]: [string, Loading[]]) => {
    const list = wrapped(l.sort((a, b) => a.name.localeCompare(b.name)).map(item), calledAll(l));
    return byCommand.length > 1 ? `<h4>${command ? `Loaded with ${code(command)}` : 'Loaded another way'} <span class="tl-n">${num(l.length)}</span></h4>${list}` : list;
  };
  const one = byCommand.length === 1 && byCommand[0][0];
  return sec('libraries', one ? `Loaded with ${one}` : 'Loaded by other commands', loaded.length, byCommand.map(group).join(''));
}

/** The files of `p` that documents load by name: those with something to say first, then the names alone. A file that
 * only other files of the package load is internal. */
function partsShown(d: Data, p: Pkg, s: Sat | null | undefined): string {
  const own = s?.own ?? {}, files = Object.keys(own);
  if (files.length < 2) return '';
  const main = s?.main ?? mainFile(p), loaded = new Set(files.flatMap((f) => (own[f].loads ?? []).map((l) => String(l[1]))));
  const commands = Map.groupBy(s?.cmds ?? [], (c) => s?.files?.[c.f!]?.split('/').at(-1) ?? '');
  const users = (file: string) => own[file].users.length;
  const internal = (file: string) => file !== main && !users(file) && loaded.has(self.satexQuery.stem(file));
  const loadOf = (file: string) => `${file.endsWith('.cls') ? '\\documentclass' : '\\usepackage'}{${self.satexQuery.stem(file)}}`;
  /** What the file needs besides its own name. */
  const needs = (file: string) => {
    const how = file === main ? '' : s?.via?.[file]?.trim() ?? '';
    const lines = how.split('\n'), last = lines.at(-1)!;
    const plain = lines.slice(0, -1).every((line) => line.startsWith('\\documentclass'));
    return how && PLAIN.some((c) => last.startsWith(c)) && !(plain && last === loadOf(file)) ? how : '';
  };
  const byLibrary = new Set(loadedBy_(s, p).map((f) => f.file));
  const says = (file: string) => !!(purpose(own[file].ident) || commands.get(file)?.length || users(file) || needs(file));
  const href = (file: string) => esc(link({ p: addressOf(d, { p, file }) }));
  const row = (file: string) => {
    const n = commands.get(file)?.length ?? 0, said = purpose(own[file].ident), by = users(file), how = needs(file);
    const facts = [n ? `<a href="${href(file)}">${some(n, 'command')}</a>` : '', by ? `used by ${some(by, 'package')}` : ''].filter(Boolean);
    return `<li><a href="${href(file)}">${code(loadOf(file))}</a>${said ? `<span>${esc(said)}</span>` : ''}${facts.length ? `<small>${facts.join(' · ')}</small>` : ''}${how ? `<span class="tl-via">needs ${copy(how)}</span>` : ''}</li>`;
  };
  const bare = (file: string) => `<li><a href="${href(file)}" title="${esc(loadOf(file))}">${code(file.endsWith('.sty') ? self.satexQuery.stem(file) : file)}</a></li>`;
  const listed = (of: string[]) => {
    const told = of.filter(says), rest = of.filter((f) => !says(f));
    const rows = told.length ? `<ul class="tl-told">${told.map(row).join('')}</ul>` : '';
    return `${rows}${rest.length ? wrapped(rest.map(bare), 'files') : ''}`;
  };
  const order = (a: string, b: string) => Number(b === main) - Number(a === main) || users(b) - users(a) || a.localeCompare(b);
  const mine = files.filter((f) => !byLibrary.has(f));
  const shown = mine.filter((f) => !internal(f)).sort(order), hidden = mine.filter(internal);
  return `<section class="tl-parts" id="s-parts"><h3>Classes and packages <span class="tl-n">${num(shown.length)}</span></h3>${listed(shown)}${
    hidden.length ? `<details><summary>${some(hidden.length, 'internal file')}</summary>${listed(hidden)}</details>` : ''
  }</section>`;
}

/** What the main file says it needs. */
const asksFor = (s: Sat | null | undefined) => s?.demands ? `<p class="tl-open">It says how it wants to be loaded: <q>${esc(s.demands)}</q></p>` : '';
/** What the files launch with shell escape, and whether TeX Live's restricted shell lets them. */
function launched(of: Sat['programs']): string {
  if (!of?.run.length) return '';
  const link_ = (v: string, text: string, look: string, title: string) => `<a class="tl-tag tl-${look}" href="${esc(search_('', [['has', v]]))}" title="${title}">${esc(text)}</a>`;
  return `<p class="tl-runs">${link_('runs', `runs programs: ${of.run.join(', ')}`, 'warn', of.asks ? 'it behaves differently with shell escape off' : 'it launches them without asking whether it may')} ${
    of.allowed ? link_('allowed', 'all on TeX Live’s list for the restricted shell', 'ok', 'from that release’s shell_escape_commands')
    : of.allowed === false ? link_('beyond', 'not all on TeX Live’s list for the restricted shell', 'warn', 'from that release’s shell_escape_commands')
    : tag('unknown whether TeX Live allows them', 'muted')
  }</p>`;
}
function pkg(d: Data, p: Pkg, x: Detail | null, told: Sat | null | typeof COMING = null, long = '', on = '', all = false, file = ''): View {
  let s: Sat | null | undefined = told === COMING ? null : told;
  const holding = s;
  if (file) [p, x, s] = narrowed(d, { p, file }, x, s);
  const last = d.years.length - 1, newest = d.years[last], plots: Plots = {}, sections: string[] = [];
  const as = file ? self.satexQuery.stem(file) : '', main = file || (s?.main ?? mainFile(p));
  const load = s?.via?.[main ?? ''] ?? (main?.endsWith('.sty') ? `\\usepackage{${self.satexQuery.stem(main)}}` : main?.endsWith('.cls') ? `\\documentclass{${self.satexQuery.stem(main)}}` : '');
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
      : ` <a href="${esc(search_('', [['kind', p.what]]))}">${esc(WHATS[p.what]?.[0] ?? p.what)}</a>`
  }`;
  const top = `${crumbs(...(as ? [[p.name, link({ p: p.name })], [as]] : [[p.name]]) as [string, string?][])}
<div class="tl-head"><h2 tabindex="-1">${esc(as || p.name)}</h2>${badge}</div><p class="tl-short">${esc(x?.short ?? p.short)}</p>${load ? `<p class="tl-load">${copy(load)}</p>` : ''}${asksFor(s)}${launched(s?.programs)}`;
  if (!x) return { title: as ? `${as}, in ${p.name}` : p.name, html: `${top}${dists(d, p, null)}${told === COMING ? waiting(shardOf(d, p), `details of ${p.name}`) : ''}` };

  const version = [...x.v ?? []].reverse().find((v) => v) ?? x.at?.version ?? '', goes: [string, string][] = [], at = x.ctan ? `https://ctan.org/tex-archive${encodeURI(x.ctan)}` : '', go = (url: string, label: string) => { if (/^https?:/.test(url)) goes.push([url, label]); };
  const docs = x.docs ?? [], manual = file ? undefined : docs.find(([f, t]) => f.endsWith('.pdf') && /\b(?:manual|documentation|guide)\b/i.test(t ?? '') && !/^(?:source|code)/i.test(t)) ?? docs.find(([f]) => f === x.manual) ?? docs.find(([f]) => self.satexQuery.stem(f).toLowerCase() === p.low && f.endsWith('.pdf')), readme = x.readme ?? docs.find(([f]) => /^readme/i.test(f.slice(f.lastIndexOf('/') + 1)))?.[0];
  if (readme) go(/^https?:/.test(readme) ? readme : at && `${at}/${encodeURI(readme)}`, 'README');
  if (p.where < 4 && onCtan(p, x)) go(`https://ctan.org/pkg/${encodeURIComponent(x.catalogue ?? x.key ?? p.name)}`, 'CTAN');
  const same = (url: string) => url.replace(/^https?:\/\/(www\.)?/, '').replace(/(\.git)?\/?$/, '').toLowerCase(), seen = new Set<string>(), LABEL: Record<string, string> = { bugs: 'Issues', home: 'Home page', repository: 'Repository', development: 'Development', support: 'Support', announce: 'News' };
  for (const [k, url] of [['repository', x.url ?? ''], ...Object.entries(x.contact ?? {})]) if (url && !seen.has(same(url))) { seen.add(same(url)); go(url, k === 'home' && /git(hub|lab)|codeberg|bitbucket/.test(url) ? 'Repository' : LABEL[k] ?? k); }
  const links = named_(goes).map(([url, label]) => `<a class="tl-go" href="${esc(url)}" rel="noopener">${esc(label)}</a>`);

  const facts: string[] = [], fact = (k: string, v: string, wide = false) => { if (v) facts.push(`<div${wide ? ' class="tl-wide"' : ''}><dt>${esc(k)}</dt><dd>${v}</dd></div>`); }, newestOf = (v?: (number | null)[]) => [...v ?? []].reverse().find((n) => n !== null) ?? null;
  const dated = x.d?.[last] || x.at?.date || '', size = newestOf(x.s);
  fact('Version', versionLine(version, dated, p.where === 0 ? `TeX Live ${newest}` : '', x.onCtan));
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
  if (s?.built) fact('Used', 'read while a format is built');
  const support = s?.tagging && !/^un/.test(s.tagging) ? s.tagging : p.topics.map((t) => d.topics[t]).find((n) => /^tagged-pdf/.test(n));
  if (support) fact('Tagged PDF', `<a href="${esc(search_('', [support === s?.tagging ? ['tagging', support] : ['topic', support]]))}">${taggedWords(support)}</a>`);

  const engines = s?.only ? [s.only] : s?.runsin ?? [], topics = p.topics.map((t) => d.topics[t])
    .filter((n) => !/^tagged-pdf/.test(n) && !(n === 'luatex' && engines.includes('lualatex')) && !(n === 'xetex' && engines.includes('xelatex')));
  fact('Topics', topics.map((n) => `<a href="${esc(search_('', [['topic', n]]))}">${esc(topicName(d, n))}</a>`).join(', '), true);
  let story = '';
  if (p.present) {
    const at = d.years.map((_, i) => has(p, i) ? { version: x.v?.[i] ?? '', date: x.d?.[i] ?? '', first: i === 0, changed: !has(p, i - 1) || (x.v?.[i] ? x.v[i] !== x.v[i - 1] : (p.updated >> i & 1) === 1), tip: '' } : null);
    at.forEach((a, i) => { if (a?.changed) { let to = i; while (at[to + 1] && !at[to + 1]!.changed) to++; a.date ||= at.slice(i, to + 1).find((k) => k?.date)?.date ?? ''; a.tip = `${d.years[i]}${to > i ? ` to ${d.years[to]}` : ''}: ${a.version ? `version ${a.version}` : a.date ? `version of ${a.date}` : 'updated'}${a.version && a.date ? `, of ${a.date}` : ''}`; } });
    const between = d.years.map((y) => Object.entries(s?.tls ?? {}).find(([k, t]) => Number(k) && (t.to ?? newest) === y)), n = (l?: unknown[]) => l?.length ?? 0;
    plots.life = { t: 'life', href: p.name, years: d.years, at, came: between.map((b) => b ? n(b[1].new) : null), went: between.map((b) => b ? n(b[1].gone) : null), from: between.map((b, i) => b ? Math.max(0, d.years.indexOf(Number(b[0]))) : i - 1), tips: between.map((b, i) => b ? `${b[0]} to ${d.years[i]}: ${some(n(b[1].new), 'new command')}, ${num(n(b[1].gone))} gone, ${num(n(b[1].sig))} changed` : ''), works: d.years.map((y) => s?.works?.[y] ?? (s?.ran?.some((r) => Number(r) === y) ? '' : null)) };
    story = figure('life', `${as || p.name} in TeX Live`, plots.life, 0);
  }
  /** What the page has, each told at the top with a link to it. */
  const jumps: string[] = [], jump = (id: string, label: string) => jumps.push(`<a href="${esc(link({ p: p.page ?? p.name, s: id }))}">${esc(label)}</a>`);
  /** The sections before `split` are what a reader needs first, the others follow the history chart. */
  let split = Infinity;

  let found = '';
  if (told === COMING) sections.push(waiting(`p/${path(p.name)}.json`, `commands of ${p.name}`));
  if (s) {
    const told = byTold(x);
    const sign = (c: Cmd) => /^\\[^\p{L}@]/u.test(c.n), cmds = [...s.cmds ?? []].sort((a, b) => Number(sign(a)) - Number(sign(b)) || (told.get(b.n) ?? 0) - (told.get(a.n) ?? 0) || (b.u ?? 0) - (a.u ?? 0));
    const open = cmds.filter((c) => !c.int), inner = cmds.filter((c) => c.int), env = open.filter((c) => c.k === 'environment'), rest = open.filter((c) => c.k !== 'environment');
    // the address of a command, or of a file loaded by its own command, shows that alone
    const alone = (name: string, kind: string, back: string, body: string): View => {
      const page = p.page ?? p.name, steps: [string, string?][] = [...(as ? [[p.name, link({ p: p.name })] as [string, string]] : []), [as || p.name, link({ p: page, s: back })], [name]];
      return {
        title: `${as || p.name} › ${name}`,
        html: `${crumbs(...steps)}<div class="tl-head"><h2 tabindex="-1">${esc(name)}</h2>${tag(kind)}<span class="tl-tag">of ${to('p', page, esc(as || p.name))}</span></div><div class="tl-command">${body}</div>`,
      };
    };
    const file_ = on.startsWith('file:') ? on.slice(5) : '';
    const loading = file_ ? loadedBy_(s, p).find((l) => l.file === file_) : undefined;
    if (loading) return alone(loading.name, called(file_), 'libraries', fileBody(file_, s, p));
    if (on && meanings(s, on).length) {
      const moved_ = Array.isArray(s.changed) ? s.changed : [];
      const lists = [['commands', rest], ['environments', env], ['changed', moved_], ['internal', inner]] as const;
      const [id, l] = lists.find(([, l]) => l.some((c) => idOf(c) === on)) ?? ['commands', rest];
      const group = id === 'internal' ? undefined : clusters(l, s).find((g) => g.cmds.some((c) => idOf(c) === on));
      const back = group ? `${id}~${p.page ?? p.name}~${group.key}` : id;
      const kind = meanings(s, on)[0].k === 'environment' ? 'environment' : 'command';
      const load_ = load ? `<p class="tl-load">${copy(load)}</p>` : '';
      return alone(shownName(on), kind, back, `${load_}${commandBody(on, s, p, (group?.cmds ?? l).map(idOf), manual ? DOC(manual[0]) : '')}`);
    }
    const list = (id: string, title: string, l: Cmd[], show = true) => {
      if (!l.length) return;
      if (id === 'commands' || id === 'environments') jump(id, some(l.length, id.slice(0, -1)));
      // internal commands stay one folded list: their groups' addresses would lie in a closed section
      const groups = id === 'internal' ? [] : clusters(l, s);
      if (groups.length) {
        sections.push(sec(id, title, l.length, grouped(id, groups, s, p, all)));
        return;
      }
      const part = all ? l : l.slice(0, CMDS);
      sections.push(
        sec(
          id,
          title,
          l.length,
          `<ul class="tl-cmds">${commandList(part, s, p)}</ul>${
            l.length > part.length
              ? `<button type="button" class="button ghost small tl-all">Show all ${num(l.length)}</button>`
              : ''
          }`,
          show,
        ),
      );
    };
    const fold = open.length > 40;
    if (open.length > 12) sections.push(`<label class="tl-narrow"${fold ? ' data-fold' : ''}><input type="search" id="tl-only" placeholder="Filter ${some(open.length, 'command')} and the options" aria-label="filter commands and options" autocomplete="off" spellcheck="false"></label>`);
    list('commands', 'Commands', rest, !fold);
    if (s.untried) sections.push(`<p class="muted tl-untried">${some(s.untried, 'command with an argument was', 'commands with an argument were')} not tried for where ${s.untried === 1 ? 'its' : 'their'} inner commands work.</p>`);
    list('environments', 'Environments', env, !fold);
    const moved = Array.isArray(s.changed) ? s.changed : [];
    list('changed', 'Commands it changes', moved, !fold && moved.length <= 40);
    const tree = keyTree(s, [...new Set([p.name, ...p.files.map(self.satexQuery.stem)])].sort((a, b) => b.length - a.length), all ? Infinity : CMDS);
    if (s.modeled || tree.n) jump('options', s.modeled ? 'options' : some(tree.n, 'option'));
    if (s.modeled) sections.push(sec('options', 'Options and keys', null, `<p>${WIP}</p><div data-models="${esc(p.name)}" data-page="${esc(p.page ?? p.name)}" data-main="${esc(s.main)}"${file ? ' data-alone' : ''}>${waiting(`m/${path(p.name)}.json`, `options of ${p.name}`)}</div>`, true));
    else if (tree.n) sections.push(sec('options', 'Options and keys', tree.n, `<div class="tl-clusters">${tree.html}</div>${tree.more ? `<button type="button" class="button ghost small tl-all">Show all ${num(tree.n)}</button>` : ''}`, !fold && tree.n <= 40));
    split = sections.length;
    list('internal', 'Internal commands', inner, false);
    const gone = Object.entries(s.tls ?? {}).flatMap(([y, t]) => (t.gone ?? []).map((n) => ({ n, y })));
    if (gone.length) sections.push(sec('gone', 'Commands that are gone', gone.length, `<ul class="tl-grid">${gone.map(({ n, y }) => `<li class="tl-cmd" id="${esc(cmdId(n))}"><code><b>${esc(shownName(n))}</b></code> <span class="muted">last in ${esc(y)}</span></li>`).join('')}</ul>`, gone.length <= 60));
    const fx = s.effects ?? [], again = s.changed ? [] : s.redefines ?? [];
    if (fx.length || again.length) sections.push(sec('effects', 'Loading it also changes', fx.length + again.length, `${fx.length ? `<ul class="tl-plain">${fx.map(([t, w, n]) => `<li>${tag(seen_(t), 'fx')} ${esc(w)}${n > 1 ? ` <span class="muted">${num(n)} times</span>` : ''}</li>`).join('')}</ul>` : ''}${again.length ? `<p>Redefines ${again.slice(0, 80).map((n) => code(shownName(n))).join(' ')}${again.length > 80 ? ` and ${num(again.length - 80)} more` : ''}</p>` : ''}`, fx.length + again.length <= 60));
    const clash = (s.issues ?? []).filter((i) => i.k === 'clash'), real = clash.filter((i) => i.how === 'differs');
    const issues = (s.issues ?? []).filter((i) => i.k !== 'clash').map((i) => `<li>${tag(i.k, mark('triangle', 'amber'))} ${prose((i.t ?? '').replace(/\bsatex\b/g, 'SaTeX'))}</li>`);
    const clashes = new Set(real.map((i) => i.n)).size, others = new Set(clash.map((i) => i.n)).size - clashes;
    if (clashes) issues.push(`<li>${tag(some(clashes, 'name clash', 'name clashes'), mark('triangle', 'amber'))}${shared(d, p.name, real)}</li>`);
    if (others > 0) sections.push(sec('shared', 'Names other packages define too', others, shared(d, p.name, clash.filter((i) => !real.some((r) => r.n === i.n))), false));
    const lint = (s.lint ?? []).map(([sev, rule, file, at, msg]) => `<li>${tag(sev, hue(['severity', sev]))} ${esc(msg)} <span class="muted">${self.satexPlace(s.files?.find((f) => f.endsWith(`/${file}`)) ?? file, at)}, <a href="${esc(search_('', [['rule', rule]]))}">${esc(rule)}</a></span></li>`), n = s.lintAll ?? lint.length;
    const bare = s.unchecked?.includes('lint') || (p.finds === null && !s.lint && s.lintAll === undefined);
    const count = n + issues.length + Math.max(0, clashes - 1), found_ = bare ? count ? `${num(count)}, not linted` : 'not linted' : count;
    const run = s.run?.ms === undefined ? '' : `<p${d.stats.sat?.machine ? ` title="${esc(d.stats.sat.machine)}"` : ''}>SaTeX read the package in ${secs(s.run.ms)}${s.run.lintMs !== undefined ? ` and linted it in ${secs(s.run.lintMs)}` : ''}.${s.run.stopped ? ` Not all of it: ${esc(s.run.stopped)}.` : ''}</p>`;
    if (issues.length || p.finds !== null || s.run || s.lint || s.lintAll !== undefined || bare) found = sec('findings', "SaTeX's findings", found_, run + (n + issues.length ? `<ul class="tl-plain">${issues.join('')}${lint.join('')}</ul>${n > lint.length ? `<p class="muted">The first ${num(lint.length)} of ${num(n)}.</p>` : ''}` : '<p class="muted">None.</p>'), n + issues.length > 0 && n + issues.length <= 30);
  }
  // an address of a command this page has nothing of says so, and leads where it is
  if (on && told !== COMING) {
    const whole = file && holding && meanings(holding, on).length;
    sections.unshift(`<p class="tl-open" role="status">Nothing is known of ${code(shownName(on))} in ${esc(as || p.name)}.${whole ? ` ${to('p', p.name, `It is in ${esc(p.name)}`)}` : ''}</p>`);
    split += 1;
  }
  split = Math.min(split, sections.length);
  const loaded = s ? loadedBy_(s, p) : [];
  if (loaded.length) jump('libraries', `${num(loaded.length)} ${loaded.length === 1 ? calledAll(loaded).replace(/ies$/, 'y').replace(/s$/, '') : calledAll(loaded)}`);
  sections.splice(split, 0, loaded.length ? librariesShown(s!, p, loaded) : '', file ? '' : partsShown(d, p, s), dependencies(d, p, x, s));
  if (found) jump('findings', 'findings');
  sections.push(found);

  if (p.present) {
    const events = history_(d, p, x).reverse(), changes = (y: number) => Object.entries(s?.tls ?? {}).filter(([k, t]) => (t.to ?? newest) === y && Number(k)).flatMap(([, t]) => [...(t.new ?? []).map((n) => `+${shownName(n)}`), ...(t.gone ?? []).map((n) => `−${shownName(n)}`), ...(t.sig ?? []).map((n) => `${shownName(n[0])} ${n[1] || 'no arguments'} → ${n[2] || 'no arguments'}`)]);
    const few = (l: string[]) => `<small>${l.slice(0, 8).map(code).join(' ')}${l.length > 8 ? ` and ${num(l.length - 8)} more` : ''}</small>`;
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
  const tree = files(p, x);
  if (tree) jump('files', some(x.treeAll ?? x.tree?.length ?? p.files.length, 'file'));
  sections.push(tree);
  const near = p.topics.length ? related(d, p) : [];
  if (near.length) sections.push(sec('related', 'Related by topic', null, names(near.map((r) => r.name))));

  return {
    plots,
    title: as ? `${as}, in ${p.name}` : p.name,
    html: `${top}${jumps.length > 1 ? `<nav class="tl-jump" aria-label="on this page">${jumps.join('')}</nav>` : ''}${guide(p, x, s, long, at, manual)}${x.why ? `<p class="tl-open">${esc(x.why)}</p>` : ''}${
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
        }, says CTAN.${p.needed ? ` <a href="${esc(stillUse(p.name, p.needed)[1])}">${stillUse(p.name, p.needed)[0]}</a>` : ''}</p>`
        : ''
    }${engineRow(d, p, x, !!s?.demands && !s.via?.[s.main ?? ''])}${origin(d, p, x, s)}${dists(d, p, x)}${
      links.length ? `<p class="tl-gos">${links.join('')}</p>` : ''
    }<dl class="tl-facts">${facts.join('')}</dl>${sections.slice(0, split).join('')}${story}${sections.slice(split).join('')}`,
  };
}

/** A command of a list, or a file loaded by a command of its own, opens in a panel beside the list, a sheet on a narrow
 * screen. Its address is its page, so a reload or a shared link shows that. Escape, Back and the button close it, the
 * arrows walk the list. */
function commandPanel(): void {
  let panel: HTMLElement | null = null, from: HTMLAnchorElement | null = null, list = '', turn_ = 0;
  let read: { base: string; store: Store } | null = null;
  const ITEM = ':is(.tl-cmd [data-of], .tl-lib) > a.tl-sig';
  const data = async (name: string): Promise<Sat | null> => {
    const now: Now = await fetch('now.json').then((r) => r.json());
    const base = new URL(now.data, location.href).href;
    if (read?.base !== base) read = { base, store: store(base, () => {}) };
    return read.store.get<Sat>(`p/${path(name)}.json`);
  };
  const asked = (a: Element) => new URLSearchParams(a.getAttribute('href')!.slice(1));
  const rows = (a: Element) => [...a.closest('.tl-sec:not(.tl-cluster)')?.querySelectorAll<HTMLAnchorElement>(ITEM) ?? []].filter((r) => !r.closest('.tl-cmd[hidden], .tl-lib[hidden]'));
  const marked_ = (a: Element | null) => a?.closest('.tl-cmd, .tl-lib');
  const shut = () => {
    if (!panel) return;
    panel.remove();
    panel = null;
    turn_++;
    marked_(from)?.classList.remove('tl-on');
    from?.focus({ preventScroll: true });
  };
  const show = async (a: HTMLAnchorElement) => {
    const row = a.closest<HTMLElement>('[data-of]')!, href = a.getAttribute('href')!, id = asked(a).get('c')!, page = asked(a).get('p')!;
    const file = id.startsWith('file:') ? id.slice(5) : '', name = file ? a.textContent! : shownName(id);
    marked_(from)?.classList.remove('tl-on');
    from = a;
    marked_(a)!.classList.add('tl-on');
    // the folds around the row are opened, and the row stays in sight
    for (let fold = a.closest('details'); fold; fold = fold.parentElement!.closest('details')) fold.open = true;
    a.scrollIntoView({ block: 'nearest' });
    if (!panel) {
      panel = document.createElement('aside');
      panel.setAttribute('role', 'dialog');
      document.getElementById('tl')!.append(panel);
    }
    // the side the row is not on
    panel.className = `tl-panel${a.getBoundingClientRect().left > document.documentElement.clientWidth / 2 ? ' tl-left' : ''}`;
    panel.setAttribute('aria-label', name);
    const head = `<div class="tl-panel-head"><h2 tabindex="-1">${esc(name)}</h2><a href="${esc(href)}" data-page>Its page</a><button type="button" data-shut aria-label="close" title="Close (Esc)">×</button></div>`;
    panel.innerHTML = `${head}<p class="muted" role="status">Loading…</p>`;
    panel.querySelector('h2')!.focus({ preventScroll: true });
    const mine = ++turn_, raw = await data(row.dataset.of!).catch(() => null);
    if (mine !== turn_ || !panel) return;
    const s = raw && row.dataset.in ? { ...raw, tls: raw.own?.[row.dataset.in]?.tls } : raw;
    const of = { name: row.dataset.of!, page };
    const mates = [...a.closest('ul')?.querySelectorAll(ITEM) ?? []].map((m) => asked(m).get('c')!);
    const body = s && (file ? fileBody(file, s, of) : commandBody(id, s, of, mates, document.querySelector('.tl-manual')?.getAttribute('href') ?? ''));
    panel.innerHTML = `${head}${body || `<p role="alert">Could not be loaded. ${AGAIN}</p>`}`;
    panel.querySelector('h2')!.focus({ preventScroll: true });
  };
  const open = (a: HTMLAnchorElement) => {
    if (!panel) list = location.hash;
    history[panel ? 'replaceState' : 'pushState']({ panel: list }, '', a.getAttribute('href'));
    show(a);
  };
  const taken_ = (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
  };
  addEventListener('click', (e) => {
    if (e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    const t = e.target as Element, a = t.closest<HTMLAnchorElement>('a[href^="#"]');
    if (panel?.contains(t)) {
      if (t.closest('[data-shut]')) history.back();
      // its own page: the address is there already, the page has only to show it
      else if (a?.dataset.page !== undefined) {
        taken_(e);
        shut();
        dispatchEvent(new PopStateEvent('popstate'));
      } else if (a) {
        const next = from && rows(from).find((r) => r.getAttribute('href') === a.getAttribute('href'));
        if (next) { taken_(e); open(next); } else shut();
      }
      return;
    }
    const item = a?.closest('#tl-view :is(.tl-cmd [data-of], .tl-lib)');
    if (!item || !asked(a!).get('c')) return;
    taken_(e);
    open(item.querySelector<HTMLAnchorElement>(':scope > a.tl-sig')!);
  }, true);
  addEventListener('keydown', (e) => {
    if (!panel || /^(INPUT|SELECT|TEXTAREA)$/.test((e.target as Element).tagName) || e.ctrlKey || e.metaKey || e.altKey) return;
    const by = e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1 : 0;
    if (e.key === 'Escape') history.back();
    else if (by && from) {
      const all = rows(from), next = all[all.indexOf(from) + by];
      if (next) open(next);
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);
  // the list under the panel stays as it is: the page is not asked to show it again
  addEventListener('popstate', (e) => {
    const of = (e as PopStateEvent).state?.panel;
    if (panel && location.hash === list) { shut(); e.stopImmediatePropagation(); }
    else if (!panel && of !== undefined && of === list && from?.isConnected) { show(from); e.stopImmediatePropagation(); }
    else shut();
  }, true);
  // typing a search leaves the list the panel belongs to
  addEventListener('input', (e) => { if ((e.target as Element).id === 'tl-search') shut(); }, true);
}
/** Hides the names that do not have the filter's text, and unfolds the others while it has one. */
function filterNames(box: HTMLInputElement): void {
  const want = box.value.trim().toLowerCase(), all = box.closest('.tl-many-names')!;
  for (const li of all.querySelectorAll('li')) li.hidden = !li.textContent!.toLowerCase().includes(want);
  all.querySelector('details')!.open = want !== '';
}
if (typeof window !== 'undefined' && typeof document !== 'undefined') {
  commandPanel();
  addEventListener('input', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.classList?.contains('tl-find-name')) filterNames(t);
    else if (t.classList?.contains('tl-find-key') && t.closest('.tl-panel')) filterOptions(t);
  });
}

type Sort = 'name' | 'engines' | 'changed' | 'state' | 'needed' | 'cmds' | 'finds' | 'ms' | 'day' | 'size' | 'license' | 'topics' | 'miktex' | 'first';
type Columns = [Sort, string, string][];
/** The columns a reader can choose, those shown at first before the others. Package is always the first one. */
const COLUMNS: Columns = [
  ['engines', 'Engines', 'what became of it, loaded alone'],
  ['changed', 'Last change', 'date of the last version, its year where no date is known'],
  ['cmds', 'Commands', 'commands it defines for the user'],
  ['day', 'Analyzed', 'day of the last analysis by SaTeX'],
  ['size', 'Download', ''],
  ['needed', 'Used by', 'packages that load it or whose TeX Live entry lists it'],
  ['finds', 'Findings', 'lint findings'],
  ['ms', 'Analysis time', 'reading and linting it with SaTeX'],
  ['license', 'Licence', ''],
  ['topics', 'Topics', ''],
  ['miktex', 'MiKTeX', 'whether MiKTeX ships it'],
  ['first', 'First release', 'the first TeX Live release here that has it'],
];
const SHOWN: string[] = COLUMNS.slice(0, 5).map((c) => c[0]);
/** The columns as chosen, each once and only known ones. */
const columnsOf = (chosen: string[] = SHOWN): Columns => [...new Set(chosen)].flatMap((k) => COLUMNS.filter((c) => c[0] === k));
/** `chosen` with column `k` moved by `by` places, kept inside. */
function moved(chosen: string[], k: string, by: number): string[] {
  const at = chosen.indexOf(k), l = chosen.filter((c) => c !== k);
  if (at < 0) return chosen;
  l.splice(Math.max(0, Math.min(l.length, at + by)), 0, k);
  return l;
}
const TEXTUAL: ReadonlySet<string> = new Set(['name', 'state', 'license', 'topics']);
const firstYear = (d: Data, p: Pkg) => p.present ? d.years[31 - Math.clz32(p.present & -p.present)] : null;
const changedOn = (p: Pkg) => p.changed ?? (p.year > 1900 ? Date.UTC(p.year, 0, 1) / 864e5 : null);
const changedText = (p: Pkg) => p.changed !== null ? dateText(iso(p.changed)) : p.year > 1900 ? String(p.year) : null;
const miktexAt = (d: Data) => (d.dists ?? []).findIndex((x) => x.key === 'miktex');
function sortValue(d: Data, p: Pkg, key: Sort, lists?: Lists | null): number | string | null {
  switch (key) {
    case 'name': return p.low;
    case 'state': return p.where;
    case 'changed': return changedOn(p);
    case 'first': return firstYear(d, p);
    case 'license': return d.licenses[p.licenses[0]]?.toLowerCase() ?? null;
    case 'topics': return p.topics.length ? topicName(d, d.topics[p.topics[0]]).toLowerCase() : null;
    case 'miktex': return miktexAt(d) < 0 ? null : Number(shipped(p, miktexAt(d)));
    case 'size': return p.size || null;
    case 'engines': {
      const of = (d.engines ?? []).flatMap((e) => e[1]).map((e) => answerOf(lists, e, p)).filter((a) => a !== 'ask');
      return of.length ? of.filter((a) => a === 'ok').length : null;
    }
    default: return p[key];
  }
}
/** `hits` by a column, `-` before it for the other way round. Unknown values come last both ways. */
function sorted(d: Data, hits: Hit[], sort: string, lists?: Lists | null): Hit[] {
  const down = sort.startsWith('-'), key = (down ? sort.slice(1) : sort) as Sort;
  if (key !== 'name' && key !== 'state' && !COLUMNS.some((c) => c[0] === key)) return hits;
  const of = new Map(hits.map((h) => [h, sortValue(d, h.p, key, lists)]));
  return [...hits].sort((a, b) => {
    const x = of.get(a)!, y = of.get(b)!;
    return x === null || y === null ? Number(x === null) - Number(y === null) : (down ? -1 : 1) * (x < y ? -1 : x > y ? 1 : 0);
  });
}
/** The head of a column: a click sorts, another turns it, a third gives the order of the search back. */
function heading([k, t, note]: Columns[number], sort: string): string {
  const now = sort === k ? 'ascending' : sort === `-${k}` ? 'descending' : 'none', first = TEXTUAL.has(k) ? k : `-${k}`;
  const next = now === 'none' ? first : sort === first ? TEXTUAL.has(k) ? `-${k}` : k : '';
  return `<th scope="col" aria-sort="${now}" class="tl-c-${k}"><button type="button" data-sort="${next}"${note ? ` title="${esc(note)}"` : ''}>${t}</button></th>`;
}
/** The control that switches columns on and off and orders them. */
function picker(chosen: string[] = SHOWN): string {
  const on = columnsOf(chosen), all = [...on, ...COLUMNS.filter((c) => !on.includes(c))];
  const item = (c: Columns[number]) => {
    const [k, t] = c, shown = on.includes(c), name = esc(t.toLowerCase());
    const move = (by: number, arrow: string, way: string) => `<button type="button" data-move="${by}" aria-label="move ${name} ${way}">${arrow}</button>`;
    return `<li data-col="${k}"${shown ? ' draggable="true"' : ''}><label><input type="checkbox"${shown ? ' checked' : ''}> ${esc(t)}</label>${shown ? `<span>${move(-1, '↑', 'up')}${move(1, '↓', 'down')}</span>` : ''}</li>`;
  };
  return `<details class="tl-pick"><summary>Columns</summary><div><ol>${all.map(item).join('')}</ol><button type="button" class="button ghost small" data-cols-reset>Reset</button></div></details>`;
}

const quoted = (from: string, at: string, html: string) => `<b>${esc(from === 'readme' ? 'README' : from)}${at && at.toLowerCase() !== from ? ` ${esc(at)}` : ''}</b> ${html}`;

const SIMILAR = 12, MOST_SIMILAR = 200;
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
const toSimilar = (f: Found) => f.near.length ? `<button type="button" data-near>${num(Math.min(f.near.length, MOST_SIMILAR))} similar</button>` : '';
const GROUPS_READ = 5;
function groupsOf(name: string): string[] {
  const low = name.toLowerCase(), every = Array.from({ length: Math.max(0, low.length - 2) }, (_, i) => low.slice(i, i + 3));
  const all = [...new Set(every)].filter((group) => /^[\p{L}\p{N}]+$/u.test(group));
  if (all.length <= GROUPS_READ) return all;
  return Array.from({ length: GROUPS_READ }, (_, i) => all[Math.round(i * (all.length - 1) / (GROUPS_READ - 1))]);
}

const WHEN = new Set(['in', 'new', 'since', 'gone', 'broken']);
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
function commands(d: Data, b: Branch, chips: Chip[], x: Extra, within: boolean): NameHit[] {
  const every = [...chips, ...chipsIn(b)], when = every.filter((c) => WHEN.has(c[0]));
  const page = filter(d, chips, x.lists);
  if (!x.past || !when.length) return namedLike(d, b.words, b.like, x.names!, (p) => page(p) && passes(b, p), within);
  x.ever ??= { ...Object.fromEntries(Object.entries(x.past).map(([n, l]) => [n, l.map((p) => p[0])])), ...x.names };
  const by = [...Map.groupBy(when, (c) => groupOfKind(c[0]).name).values()], past = x.past;
  const other = filter(d, chips.filter((c) => !WHEN.has(c[0])), x.lists);
  const tests = b.tests.filter((t) => !t.chips.some((c) => WHEN.has(c[0])));
  const keep = (p: Pkg) => other(p) && tests.every((t) => t.test(p));
  return namedLike(d, b.words, b.like, x.ever, keep, true).flatMap((h) => {
    const answers = by.map((l) => l.map((c) => then_(past, c, h.name, h.p.at)));
    if (!answers.every((l) => l.some(Boolean))) return [];
    const sure = answers.every((l) => l.includes(true));
    return [sure ? h : { ...h, note: between(past, h.name, h.p.at) }];
  });
}

interface Found {
  hits: Hit[];
  cmds: Group[];
  /** The name asked in one package, as others define it, and the package that lacks it. */
  elsewhere: Group[];
  missing: { pkg: string; name: string } | null;
  near: Group[];
  filtered: boolean;
  words: Meant[];
  cols: Columns;
  asked: string;
  name: string;
  one?: boolean;
}
const WIDE = 20;
function find(d: Data, q: string, chips: Chip[], x: Extra, sort: string): Found {
  const r = read(d, q, x), order = r.sort || sort;
  const hits = sorted(d, search(d, q, chips, x), order, x.lists);
  // a column the address sorts by is shown, chosen or not
  const key = order.replace('-', ''), chosen = columnsOf(x.cols);
  const cols = [...chosen, ...COLUMNS.filter((c) => c[0] === key && !chosen.includes(c))];
  const words = wordsIn(r), name = r.branches.length === 1 ? nameOf(words) : null;
  const like = r.branches.some((t) => t.like), every = [...chips, ...r.branches.flatMap(chipsIn)];
  const within = every.filter((c) => c[0] === 'pkg' && c[1][0] !== '!');
  x.year = Number(every.find((c) => c[0] === 'in')?.[1]) || 0;
  const forCommands = name || like || within.length || (words && !hits.some((h) => h.tier <= OWNER && h.p.needed >= WIDE));
  const found = x.names && forCommands ? r.branches.flatMap((t) => commands(d, t, chips, x, within.length > 0)) : [];
  const all = groups([...new Map(found.map((h) => [`${h.name}\n${h.p.name}`, h])).values()]);
  const elsewhere = name && within.length === 1 && x.names && Object.hasOwn(x.names, name)
    ? x.names[name].map((at): NameHit => ({ name, p: d.packages[at] }))
      .filter((h) => h.p && h.p.name !== within[0][1]).sort((a, b) => b.p.needed - a.p.needed)
    : [];
  return {
    hits,
    one: within.length === 1,
    asked: words,
    name: name ? name.replace(/^(\\|env:|fn:|key:)|\*$/g, '') : '',
    cmds: all.filter((g) => !g.near),
    near: all.filter((g) => g.near),
    elsewhere: groups(elsewhere),
    missing: name && within.length === 1 && !hits.length && !all.some((g) => !g.near) ? { pkg: within[0][1], name } : null,
    filtered: every.length > 0,
    cols,
    words: words && !name && !like && !x.quick ? meant(d, words, x) : [],
  };
}
/** The short name of a program within its format. */
const SHORT_: Record<string, string> = { pdflatex: 'pdf', xelatex: 'Xe', lualatex: 'Lua', platex: 'p', uplatex: 'up', tex: 'TeX', pdftex: 'pdf', xetex: 'Xe', luatex: 'Lua', ptex: 'p', uptex: 'up', euptex: 'e-up', amstex: 'AMS', context: 'ConTeXt', optex: 'OpTeX' };
function answerOf(lists: Lists | null | undefined, engine: string, p: Pkg): Answer {
  const of = Object.entries(lists?.engines?.[engine] ?? {}).find(([, l]) => l.includes(p.at));
  return (of?.[0] ?? 'ask') as Answer;
}
/** A mark for each program that has a file of the package to load or has answered, those of a format together. */
function engines(d: Data, p: Pkg, lists?: Lists | null): string {
  const why = (text: string) => `<span class="muted">${text}</span>`;
  if (p.where === 1) return why('in another package');
  if (!p.loads) return why('no file for any');
  const badge = (engine: string) => {
    const answer = answerOf(lists, engine, p), says = `${ANSWERS[answer].with} ${engine_(engine)}`;
    return `<i class="tl-e-${ANSWERS[answer].look}" title="${esc(says)}" aria-label="${esc(says)}" role="img">${esc(SHORT_[engine] ?? engine)}</i>`;
  };
  const groups = (d.engines ?? []).flatMap(([format, programs], i) => {
    const shown = programs.filter((e) => p.loads >> i & 1 || answerOf(lists, e, p) !== 'ask');
    if (!shown.length) return [];
    const label = shown.length === 1 && SHORT_[shown[0]] === FORMATS[format] ? '' : `<small>${esc(format === 'plain' ? 'plain' : FORMATS[format] ?? format)}</small>`;
    return [`<span>${label}${shown.map(badge).join('')}</span>`];
  });
  return groups.length ? `<span class="tl-eng">${groups.join('')}</span>` : why(p.cmds === null ? 'not analyzed yet' : 'no answer yet');
}
/** What the name says of where a package is, nothing for one that TeX Live has. */
function placed(d: Data, p: Pkg): string {
  if (p.where < 2) return '';
  const gone = d.years[32 - Math.clz32(p.present)];
  return p.where === 2 ? gone ? `gone since ${gone}` : 'gone from TeX Live' : p.where === 3 ? 'only on CTAN' : 'repository';
}
function cellOf(d: Data, x: Extra, p: Pkg, [k, label]: Columns[number]): string {
  const value = (): string | null => {
    switch (k) {
      case 'engines': return engines(d, p, x.lists);
      case 'changed': return changedText(p);
      case 'day': return p.day === null ? null : dateText(iso(p.day));
      case 'size': return p.size ? bytes(p.size) : null;
      case 'ms': return p.ms === null ? null : secs(p.ms);
      case 'license': return p.licenses.length ? esc(p.licenses.map((l) => d.licenses[l]).join(', ')) : null;
      case 'topics': return p.topics.length ? esc(p.topics.slice(0, 3).map((t) => topicName(d, d.topics[t])).join(', ')) : null;
      case 'miktex': return miktexAt(d) < 0 ? null : shipped(p, miktexAt(d)) ? 'yes' : 'no';
      case 'first': return firstYear(d, p)?.toString() ?? null;
      default: { const n = sortValue(d, p, k) as number | null; return n === null ? null : num(n); }
    }
  }, v = value();
  const why = (k === 'cmds' || k === 'day') && p.cmds === null ? k === 'cmds' ? 'unknown, the package is not analyzed' : 'not analyzed' : 'unknown';
  return `<td class="tl-c-${k}${v === null ? ' tl-none' : ''}" data-l="${esc(label.toLowerCase())}">${v ?? `<span class="muted" title="${why}">–</span>`}</td>`;
}
function rows(d: Data, f: Found, x: Extra, from: number, n: number): string {
  const { words, cols } = f;
  const said = (p: Pkg, tier: number) => {
    const short = tier >= TEXT && words.length ? passage(p.short, words, 400) : null, line = `<span class="tl-what">${short?.html ?? esc(p.short)}</span>`;
    if (tier !== TEXT || (short?.words ?? 0) >= words.length) return line;
    const long = passage(x.text?.[p.name] ?? '', words), topics = p.topics.map((t) => passage(topicName(d, d.topics[t]), words)).filter((t) => t !== null).sort((a, b) => b.words - a.words)[0];
    const best = (long?.words ?? 0) >= (topics?.words ?? 0) ? long && { from: 'description', ...long } : { from: 'topic', ...topics! }, n = best?.words ?? 0;
    return `${line}<span class="tl-quote"${n < words.length ? ` data-quote="${esc(p.name)}" data-words="${n}"` : ''}>${best && best.words > (short?.words ?? 0) ? quoted(best.from, '', best.html) : ''}</span>`;
  };
  return f.hits.slice(from, from + n).map(({ p, why, as, tier }) => {
    const place = placed(d, p);
    return `<tr><th scope="row"><a href="${esc(link({ p: as ?? p.name }))}">${
      as || tier > TYPO || tier === DEFINES || tier === KERNEL ? esc(as ?? p.name) : marked(p.name, f.asked)
    }</a>${place ? ` ${tag(place, hue(['state', STATES[p.where]]))}` : ''}${
      why
        ? ` <span class="tl-why">${
          f.asked && why.toLowerCase().includes(f.asked.toLowerCase()) ? marked(why, f.asked) : esc(why)
        }</span>`
        : ''
    }${said(p, tier)}</th>${cols.map((c) => cellOf(d, x, p, c)).join('')}</tr>`;
  }).join('');
}
function longer(d: Data, chips: Chip[], lists?: Lists | null): string {
  const [, k, y] = /^(bad|changed)-(.+)$/.exec(chips.find((c) => c[0] === 'same')?.[1] ?? '') ?? [], all: Chip = [k === 'bad' ? 'bad' : 'broken', y], n = k && lists?.[all[0] as 'bad']?.[y]?.length;
  return n ? ` · <a href="${esc(search_('', [all], '-needed'))}">${k === 'bad' ? `all ${num(n)} with an error in ${y}` : `${num(n)} with commands gone or arguments changed`}</a>` : '';
}
function looksOn(d: Data, q: string, x: Extra, f: Found): boolean {
  const r = read(d, q, x);
  if (r.branches.some((b) => b.like) || !groupsOf(startOf(r)).length) return false;
  return !!nameOf(f.asked) || (!/\s/.test(f.asked) && f.cmds.length < FEW && f.hits.length < ROWS);
}
function results(d: Data, q: string, chips: Chip[], x: Extra, sort: string, shown: number, f = find(d, q, chips, x, sort), listed?: number): View {
  const r = read(d, q, x), { hits, cmds } = f, { keeps } = catalogOf(d, x).catalog;
  const every = [...chips, ...r.branches.flatMap(chipsIn)];
  const missing = [...chips, ...r.uses].filter(([k, v]) => keeps(k, v.replace(/^!/, '')) === null);
  const group = (kind: string) => groupOfKind(kind).name;
  const unrun = every.filter((c) => c[0] === 'engine' || c[0] === 'sole').map((c) => {
    const list = chips.map((o): Chip => o.join() === c.join() ? ['unrun', c[1]] : o);
    const q_ = list.some((o) => o[0] === 'unrun') ? q
      : self.satexQuery.toggled(self.satexQuery.toggled(q, [c], false, group), [['unrun', c[1]]], true, group);
    const n = missing.length ? 0 : search(d, q_, list, x).length;
    return n ? ` · <a href="${esc(search_(q_, list))}">${num(n)} not analyzed with ${engine_(c[1])}</a>` : '';
  }).join('');
  sort = r.sort || sort;
  const head = heading(['name', 'Package', ''], sort) + f.cols.map((c) => heading(c, sort)).join('');
  const count = `${num(cmds.length)}${x.cut ? '+' : ''}`;
  const asks = nameOf(f.asked) || r.branches.some((b) => b.like), some_ = Math.max(listed ?? 0, asks || !f.asked || f.one ? GROUPS_ : FEW);
  const matched = countLine(f, !!asks);
  const lacks = f.missing && !missing.length ? undefinedIn(d, f.missing.pkg, f.missing.name) : '';
  return { title: [q.trim(), ...chips.map((c) => chipText(d, c))].filter(Boolean).join(', '), html: `<h2 class="tl-heard">Results</h2>${missing.length ? `<p class="tl-open">${x.lists === undefined ? '' : `No data for: ${esc(missing.map((c) => chipText(d, c)).join(', '))}.`}</p>${x.lists === undefined ? waiting('lists.json', 'lists') : ''}` : ''}
${cmds.length ? `<section class="tl-which"><h3>Commands <span class="tl-n">${count}</span> <span class="tl-to-near">${looksOn(d, q, x, f) ? '' : toSimilar(f)}</span></h3><ul class="tl-plain">${lines(cmds.slice(0, some_), x, f.name, f.one)}</ul>${cmds.length > some_ ? `<button type="button" class="button ghost small tl-most">${x.cut ? 'Show more' : `Show all ${count}`}</button>` : ''}</section>` : ''}
${f.elsewhere.length ? `<section class="tl-which"><h3>In other packages</h3><ul class="tl-plain">${lines(f.elsewhere, x, f.name)}</ul></section>` : ''}
<p class="${lacks ? 'tl-lacks' : 'muted tl-count'}" role="status">${lacks || matched}${longer(d, chips, x.lists)}${unrun}</p>${partly(r, x)}
${hits.length ? `${picker(x.cols)}<table class="tl-results"><thead><tr>${head}</tr></thead><tbody>${rows(d, f, x, 0, shown)}</tbody></table>${hits.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` : ''}<div class="tl-near">${missing.length ? '' : similar(f, x, looksOn(d, q, x, f))}</div>` };
}

/** A pattern looks only at the command names fetched: where those are not all it may find, that is said. */
function partly(r: Query, x: Extra): string {
  if (!x.cut || !r.branches.some((b) => b.like)) return '';
  const start = startOf(r);
  return `<p class="muted tl-partly">Commands were searched only in the names loaded so far, not in all${start ? ` that start with ${code(start)}` : ''}. More letters after ^ search all that start with them.</p>`;
}

/** How many packages matched, left out where the commands are the answer. */
function countLine({ hits, cmds, near, one }: Found, asksName: boolean): string {
  if (!hits.length && (cmds.length || near.length)) return '';
  if (cmds.length && asksName) return `${some(hits.length, 'package')} with the name or its mention`;
  return cmds.length && one ? '' : some(hits.length, 'package');
}

function undefinedIn(d: Data, pkg: string, name: string): string {
  const what = name.startsWith('env:') ? `environment ${name.slice(4)}` : shownName(name);
  return d.byName.get(pkg)?.cmds === null
    ? `SaTeX has not analyzed ${esc(pkg)}, so what it defines is unknown.`
    : `${esc(pkg)} defines no ${code(what)} after loading.`;
}

function superseded(d: Data): View {
  const title = 'Superseded', l = replaced(d), name = (n: string) => d.byName.has(n) ? to('p', n, esc(n)) : esc(n);
  return { title, html: `${crumbs([title])}<h2>${title} <span class="tl-n">${num(l.length)}</span></h2><table class="tl-instead"><thead><tr><th scope="col">Package</th><th scope="col">Superseded by</th>${l.some((i) => i[3]) ? '<th scope="col">Since</th>' : ''}<th scope="col">Still used by</th></tr></thead><tbody>${l.map(([n, by, used, since]) => `<tr><th scope="row">${name(n)}</th><td>${name(by)}</td>${l.some((i) => i[3]) ? `<td>${esc(since)}</td>` : ''}<td>${used ? `<a href="${esc(stillUse(n, used)[1])}">${some(used, 'package')}</a>` : '0 packages'}</td></tr>`).join('')}</tbody></table>` };
}
function inconsistencies(d: Data, list: [number, string, string][] | null, kind: string, shown: number): View {
  const title = 'Inconsistencies', top = crumbs([title]);
  if (!list) return { title, html: `${top}<h2>${title}</h2><p>Not known yet.</p>` };
  const label: Record<string, string> = { clash: 'name clash', gone: 'command gone', sig: 'signature changed' }, by = Map.groupBy(list, (i) => i[1]), of = kind ? by.get(kind) ?? [] : list;
  return { title, html: `${top}<h2>${title}</h2><div class="tl-badges">${[['', list.length] as const, ...[...by].map(([k, l]) => [k, l.length] as const)].map(([k, n]) => `<a class="tl-tag tl-${k === kind ? 'info' : 'muted'}" href="${esc(link(k ? { v: 'issues', k } : { v: 'issues' }))}"${k === kind ? ' aria-current="true"' : ''}><b>${num(n)}</b> ${esc(k ? label[k] ?? k : 'all')}</a>`).join('')}</div>
<ul class="tl-plain tl-issues">${of.slice(0, shown).map(([at, k, text]) => `<li>${to('p', d.packages[at]?.name ?? '', esc(d.packages[at]?.name))} ${tag(label[k] ?? k, mark('triangle', 'amber'))} ${esc(text)}</li>`).join('')}</ul>${of.length > shown ? '<button type="button" class="button ghost small tl-more">Show more</button>' : ''}` };
}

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
const CHECK = 'https://eagleoutice.github.io/ctan-check/';
const MIRRORS: [string, string][] = [['MODIFIED', 'red'], ['DAMAGED', 'red'], ['OUTDATED', 'amber'], ['MISSING', 'amber'], ['DIFFERS', 'blue'], ['INCOMPLETE', 'grey'], ['OK', 'green'], ['BLOCKED', 'grey'], ['DOWN', 'grey']];
const FOUND: Record<string, string> = { bad: 'other content', size: 'other size', damaged: 'broken', docs: 'docs or pictures', link: 'link' };
function mirrors(text: string): string {
  const l = table(text), n = Map.groupBy(l, (m) => m.status), last = l.map((m) => m.checked ?? '').sort().at(-1) ?? '', known = MIRRORS.filter(([k]) => n.has(k));
  if (!known.length || !/^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(last)) return '';
  return `<p class="tl-mirrors" title="ctan-check, ${last.slice(0, 16).replace('T', ' ')} UTC"><a href="${CHECK}" rel="noopener">${num(known.reduce((s, [k]) => s + n.get(k)!.length, 0))} CTAN mirrors</a>${known.map(([k, look]) => `<span class="tl-q ${mark('circle', look)}"><b>${num(n.get(k)!.length)}</b> ${k.toLowerCase()}</span>`).join('')}</p>`;
}
function differing(text: string, at: string, date: string): string {
  const own = at.replace(/^\/|\/$/g, ''), l = own ? table(text).filter((f) => FOUND[f.finding] && f.mirror && (f.path === own || f.path === `${own}.zip` || f.path.startsWith(`${own}/`))) : [];
  if (!l.length) return '';
  return sec('mirrors', 'On CTAN mirrors', l.length, `<ul class="tl-plain">${l.map((f) => { const host = f.mirror.replace(/^\w+:\/\//, ''), kind = /^(.*), (?:size|time|md5)=/.exec(f.details)?.[1]; return `<li>${tag(FOUND[f.finding], mark('triangle', f.problem === 'SECURITY' ? 'red' : 'amber'))} ${code(f.path)} on <a href="${CHECK}mirror/${esc(host.replace(/[^\w.-]/g, '_'))}.html" rel="noopener">${esc(host)}</a>${kind ? ` <span class="muted">${esc(kind)}</span>` : ''}</li>`; }).join('')}</ul><p class="tl-src"><a href="${CHECK}" rel="noopener">ctan-check</a>, ${esc(date)}</p>`);
}

interface State { q: string; chips: Chip[]; sort: string; p?: string; c?: string; s?: string; y?: string; v?: string; k?: string; file?: string; as?: string; o?: string }
const stateOf = (hash: string): State => {
  const u = new URLSearchParams(hash.replace(/^#/, '')), one = Object.fromEntries(u) as Record<string, string>;
  return { ...one, q: one.q ?? '', chips: [...u].filter(([k]) => (KINDS as readonly string[]).includes(k)) as Chip[], sort: one.sort ?? '' };
};
interface Ask { id: number; hash: string; n: number; all: boolean; g?: number; typed?: boolean; cols?: string[] }
type Offer = [kind: string, value: string, text: string, look: string, n: number | null];
interface Shown { name: string; look: string; shape: string; few?: number; filters: { of: Offer; on: boolean; not?: boolean; unasked?: boolean; row?: string }[] }
function filterGroups(d: Data, chips: Chip[], lists?: Lists | null): Shown[] {
  const key = (c: Chip) => c.join('\n'),
    known = new Set(vocabulary(d, lists).map(key)),
    taken = new Set(chips.map(key));
  const groups = new Map(LEGEND.map((g) => [g.name, { look: g.look, shape: shapeOf(g.kinds[0]), l: g.at(d).filter((c) => known.has(key(c))) }]));
  const pilled = chips.filter(([k, v]) => k === 'format' || groups.has(groupOfKind(k).name) || !self.satexQuery.written([k, v]));
  for (const [k, v] of pilled) {
    // one that is left out shows as the chip of the value, marked so
    const chip: Chip = [k, v.replace(/^!/, '')];
    const { name, look } = k === 'format' ? groupOfKind('engine') : groupOfKind(k), group = groups.get(name) ?? { look, shape: shapeOf(k), l: [] };
    if (!group.l.some((c) => key(c) === key(chip))) group.l.push(chip);
    groups.set(name, group);
  }
  const unasked = (c: Chip) => c[0] === 'engine' && !!lists?.engines && !loading(d, lists, c[1]);
  const row = (c: Chip) => c[0] === 'engine' ? d.engines?.find((e) => e[1].includes(c[1]))?.[0] : undefined;
  const shown = (c: Chip) => ({ of: offer(d, c, lists), on: taken.has(key(c)), ...taken.has(key([c[0], `!${c[1]}`])) && { not: true }, ...unasked(c) && { unasked: true }, ...row(c) && { row: row(c) } });
  const useful = (filter: Shown['filters'][number]) => filter.on || filter.not || filter.unasked || filter.of.at(-1) !== 0;
  const answered = d.stats.answered ?? 0, few = 2 * answered < d.packages.filter((p) => p.loads).length;
  return [...groups].map(([name, { look, shape, l }]) => ({
    name,
    look,
    shape,
    few: name === 'Engine' && few ? answered : undefined,
    filters: l.map(shown).filter(useful),
  })).filter((group) => group.filters.length);
}
const offer = (d: Data, c: Chip, lists?: Lists | null): Offer => [...c, chipText(d, c), hue(c), size_(d, c, lists)];
const counted = (n: number | null) => n === null ? '' : `<small>${num(n)}</small>`;
const packages_ = (text: string, n: number | null) => esc(n === null ? text : `${text}, ${some(n, 'package')}`);
/** A group with more values than this has a field to search them, and shows only this many. */
const MANY = 12;
/** The group says `topic` and `tagging` already. */
const said = (k: string, text: string) => k === 'topic' || k === 'tagging' ? text.replace(/^(topic|tagging) /, '') : text;
function filterRows(groups: Shown[], folded: (group: Shown) => boolean, needles: Record<string, string> = {}): string {
  const toggle = ({ of: [k, v, text, , n], on, not, unasked }: Shown['filters'][number]) => {
    const name = esc(`${k}:${v}`), shown = esc(said(k, text)), next = not ? 'click to take it back' : on ? 'click to leave it out' : 'click to ask for it, twice to leave it out';
    return `<button type="button" class="tl-chip tl-k-${colour(k, v)}" data-filter="${name}" aria-pressed="${on}"${not ? ' data-excluded' : ''} aria-label="${
      not ? esc(`without ${text}`) : packages_(text, n)
    }" title="${k === 'engine' && about(v) ? esc(`${text}: ${about(v)}\n`) : ''}${next}${not ? '' : ', or press -'}">${not ? `not <s>${shown}</s>` : shown}${unasked ? ' <small>0 analyzed</small>' : counted(n)}</button>`;
  };
  const group = (g: Shown) => {
    const { name, look, shape, few, filters } = g,
      on = filters.filter((f) => f.on || f.not).length,
      open = !folded(g),
      label = esc(name);
    const held = few === undefined
      ? `${on ? `${on} of ` : ''}${filters.length}`
      : `${on ? `${on} on, ` : ''}${num(few)} analyzed so far`;
    const searched = open && filters.length > MANY && !filters.some((f) => f.row), needle = (needles[name] ?? '').trim().toLowerCase();
    const found = filters.filter((f) => f.on || f.not || open && (!needle || `${f.of[1]} ${f.of[2]}`.toLowerCase().includes(needle)));
    const listed_ = searched ? found.filter((f, i) => f.on || f.not || i < MANY) : found;
    const field = searched ? `<input type="search" class="tl-seek" data-find="${label}" value="${esc(needles[name] ?? '')}" placeholder="search ${esc(name.toLowerCase())}" aria-label="search the values of ${label}">` : '';
    const rows_ = [...Map.groupBy(listed_, (f) => f.row ?? '')].map(([format, l]) => {
      if (!format) return l.map(toggle).join('');
      const all = filters.filter((f) => f.row === format);
      return `<span class="tl-format"><button type="button" class="tl-whole-format" data-format="${esc(format)}" data-all-of="${label}" aria-pressed="${all.every((f) => f.on)}" title="${esc(`${FORMATS[format] ?? format}${about(format) ? `: ${about(format)}` : ''}\nclick for all of it`)}">${esc(FORMATS[format] ?? format)}</button>${l.map(toggle).join('')}</span>`;
    }).join('');
    const more = found.length - listed_.length;
    return `<div class="tl-group tl-s-${shape} tl-k-${look}${on ? ' tl-some' : ''}" role="group" aria-label="${label}">
<span class="tl-grouphead"><button type="button" class="tl-all" data-all="${label}" aria-pressed="${
      filters.every((f) => f.on)
    }" aria-label="all of ${label}" title="All of ${label}"></button><button type="button" class="tl-fold" data-fold="${label}" aria-expanded="${
      open
    }">${label} <small>${held}</small></button></span>${
      open || on ? `<span class="tl-toggles" data-of="${label}">${field}${rows_}${more ? `<small class="tl-rest">+${num(more)}</small>` : ''}</span>` : ''
    }</div>`;
  };
  return groups.map(group).join('');
}
/** A click on `values`, or on their `−`: what was asked already is taken back, else they are asked for, or left out. */
function stepped(text: string, chips: Chip[], values: Shown['filters'], out: boolean): { text: string; chips: Chip[] } {
  const off = values.every((f) => out ? f.not : f.on), of = values.map((f): Chip => [f.of[0], f.of[1]]);
  const both = of.flatMap(([k, v]): Chip[] => [[k, v], [k, `!${v}`]]);
  const want = off ? [] : of.map(([k, v]): Chip => [k, out ? `!${v}` : v]);
  const group = (kind: string) => groupOfKind(kind).name, query = self.satexQuery;
  return {
    text: query.toggled(query.toggled(text, both, false, group), want, true, group),
    chips: chips.filter((c) => !both.some((b) => b.join() === c.join())),
  };
}
interface Say {
  id: number;
  completion?: { of: number; found: satexQueryTypes.Completion_ };
  counts?: [query: string, hits: string][];
  card?: [name: string, html: string];
  wrong?: satexQueryTypes.Problem_[];
  view?: View;
  legend?: Shown[];
  rows?: string;
  end?: boolean;
  quotes?: [string, string][];
  cmds?: string;
  cmdsEnd?: boolean;
  sigs?: [string, string][];
  near?: [section: string, count: string];
  failed?: boolean;
  gone?: boolean;
  done?: boolean;
  load?: Arriving;
  broke?: string;
}
interface Engine { ask(a: Ask): void; more(id: number, from: number): void; cmds(id: number, from: number): void; sigs(id: number, names: string[], all: boolean): void; quotes(id: number, names: string[]): void; warm(name?: string): void; card(name: string): void; complete(text: string, caret: number, of: number, hash: string): void; count(queries: string[]): void; stop(): void }

interface Manifest {
  one: Record<string, string>;
  many: Record<string, (string | null)[]>;
  size?: Record<string, number>;
}
interface Store {
  get<T>(name: string): Promise<T | null>;
  under(start: string): Promise<string[]>;
  /** Counts `names` as one load, named by the first: their bytes are known before any arrives. */
  expect(names: string[]): Promise<void>;
}
/** Bytes of a load that came; `total` null where the manifest has no size, never a guess. */
interface Arriving { slot: string; got: number; total: number | null; unpacking?: boolean }
type Bytes_ = Arriving & { left: number };

/** A place for a load's bar until the page replaces it; `arrival` fills it in. */
const waiting = (slot: string, what: string) => `<div class="tl-wait" data-wait="${esc(slot)}" data-what="${esc(what)}"><span class="sx-progress sx-busy" role="progressbar" aria-label="Loading the ${esc(what)}" aria-valuemin="0" aria-valuemax="100"><span class="sx-fill"></span></span><p class="muted">Loading the ${esc(what)}…</p></div>`;

/** The words and the fill of a load's bar: 100 % is never shown, unpacking is said as such. */
function arrival(what: string, { got, total, unpacking }: Arriving): { text: string; done: number | null } {
  if (unpacking) return { text: `Unpacking the ${what}…`, done: null };
  const mb = (total ?? got) >= 1e6, size = (n: number) => mb ? (n / 1e6).toFixed(1) : String(Math.round(n / 1e3)), unit = mb ? 'MB' : 'kB';
  const name = what[0]!.toUpperCase() + what.slice(1), percent = total ? Math.min(99, Math.floor((100 * got) / total)) : null;
  return percent === null
    ? { text: `${name}, ${size(got)} ${unit}`, done: null }
    : { text: `${name}, ${size(got)} of ${size(total!)} ${unit}, ${percent}%`, done: percent / 100 };
}

function store(url: string, gone: () => void, tell: (a: Arriving) => void = () => {}, broke: (file: string) => void = () => {}): Store {
  const loaded = new Map<string, Promise<unknown>>();
  const load = <T>(file: string, name: string, read: (r: Response) => Promise<unknown>): Promise<T> => {
    const known = loaded.get(file);
    if (known) return known as Promise<T>;
    const answer = fetch(new URL(file, url)).then((r) => {
      if (r.status === 404) gone();
      if (!r.ok) throw new Error(`${file}: ${r.status}`);
      return read(r);
    });
    loaded.set(file, answer);
    answer.catch(() => { loaded.delete(file); broke(name); });
    return answer as Promise<T>;
  };
  const expected = new Map<string, Bytes_>(), rest: Bytes_ = { slot: '*', got: 0, total: null, left: 0 };
  const said = ({ left, ...a }: Bytes_) => tell(a);
  const packed = <T>(hash: string, name: string) => {
    const file = `${hash}.bin`;
    return load<T>(file, `${name} (${file})`, async (r) => {
      const tally = expected.get(file) ?? rest;
      if (tally === rest) rest.left++;
      let open = true;
      const over = () => { if (open) { open = false; expected.delete(file); if (!--tally.left) { said({ ...tally, unpacking: true }); if (tally === rest) rest.got = 0; } } };
      const counted = r.body!.pipeThrough(new TransformStream<Uint8Array, Uint8Array>({
        transform(chunk, out) {
          tally.got += chunk.byteLength;
          // another build's file under the same name: no percentage of it
          if (tally.total !== null && tally.got > tally.total) tally.total = null;
          said(tally);
          out.enqueue(chunk);
        },
        flush: over,
      }));
      try { return await new Response(counted.pipeThrough(new DecompressionStream('gzip') as ReadableWritablePair<Uint8Array, Uint8Array>)).json(); } finally { over(); }
    });
  };
  const manifest = () => load<Manifest>(url, url.split('/').pop()!, (r) => r.json());
  const fileOf = ({ one, many }: Manifest, name: string): string | null => {
    if (one[name]) return one[name];
    const [kind, of] = name.split('/'), shards = many[kind!] ?? [];
    return shards[shard(of ?? '', shards.length)] ?? null;
  };
  return {
    async under(start) {
      return Object.keys((await manifest()).one).filter((name) => name.startsWith(start));
    },
    async expect(names: string[]) {
      const m = await manifest(), files = new Map<string, number | undefined>();
      for (const name of names) {
        const hash = fileOf(m, name), file = `${hash}.bin`;
        if (hash && !loaded.has(file) && !expected.has(file)) files.set(file, m.size?.[name]);
      }
      if (!files.size) return;
      const sizes = [...files.values()], total = sizes.every((n) => n) ? sizes.reduce((a, b) => a! + b!, 0)! : null;
      const tally: Bytes_ = { slot: names[0]!, got: 0, total, left: files.size };
      for (const file of files.keys()) expected.set(file, tally);
      said(tally);
    },
    async get<T>(name: string) {
      const m = await manifest(), hash = fileOf(m, name);
      if (!hash) return null;
      if (m.one[name]) return packed<T>(hash, name);
      return (await packed<Record<string, T>>(hash, name))[name.split('/')[1]!] ?? null;
    },
  };
}

const TOGETHER = 200;
const PAUSE = 250;
const BELOW = 4;
class Letters<T> {
  values: Record<string, T> = {};
  private asked = new Set<string>();
  private cut = new Set<string>();
  constructor(private data: Store, private kind: string) {}
  private file(start: string) {
    return `${this.kind}/${[...start].map((letter) => `-${letter.codePointAt(0)!.toString(16)}`).join('')}`;
  }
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
    this.values = Object.assign({ ...this.values }, ...found);
    return true;
  }
  more = (start: string) => this.cut.has(start.toLowerCase());
}

function engine(base: string, say: (s: Say) => void): Engine {
  const here = new Set<string>(), x: Extra = { sigs: new Map(), loads: new Map() }, quotes = new Map<string, [string, string, string][]>();
  const data = store(base, () => say({ id: 0, gone: true }), (load) => say({ id: 0, load }), (broke) => say({ id: 0, broke }));
  const expect = (...names: string[]) => { data.expect(names).catch(() => {}); };
  const names = new Letters<number[]>(data, 'n'), inside = new Letters<Record<string, string[]>>(data, 'in'), past = new Letters<Past[string]>(data, 'e'), words = new Letters<number[]>(data, 'w');
  const maybe = <T>(name: string) => data.get<T>(name).then((of) => { here.add(name); return of; }).catch(() => null);
  expect('index.json', 'files.json');
  const ready = Promise.all([data.get<Index>('index.json'), maybe<string[]>('files.json')]).then(([i, files]) => decode(i!, files ?? []));
  let described: Promise<boolean> | undefined;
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
  const facts = (d: Data, p: Pkg) => maybe<Record<string, Detail>>(shardOf(d, p));
  let now: { a: Ask; f?: Found } | null = null, was: { a: Ask; f?: Found } | null = null as { a: Ask; f?: Found } | null, next: Ask | null = null;

  /** Reads the lists, and says whether they were not there yet. */
  const listed = async (): Promise<boolean> => {
    if (x.lists !== undefined) return false;
    expect('lists.json');
    const lists = await maybe<Lists>('lists.json');
    x.lists ??= lists;
    return true;
  };
  /** What completion reads: the lists, and the command names of one package or of all, the most used first. */
  const source = (d: Data, chips: Chip[]): satexQueryTypes.Source_ => ({
    catalog: catalogOf(d, x).catalog,
    hits: (rest) => search(d, rest, chips, x).map((h) => h.p),
    async names(start, within) {
      if (within) {
        const own = holder(d, within)?.p.name ?? within;
        return (await maybe<Sat>(`p/${path(own)}.json`))?.cmds?.map(idOf) ?? [];
      }
      await names.read([start], true);
      const low = start.toLowerCase(), found = Object.keys(names.values).filter((n) => plainName(n).toLowerCase().startsWith(low));
      const used = new Map(found.map((n) => [n, Math.max(0, ...names.values[n].map((at) => d.packages[at]?.needed ?? 0))]));
      return found.sort((a, b) => used.get(b)! - used.get(a)!);
    },
    offers: (words) => offers(d, words, chips, x),
    text: (c) => chipText(d, c),
    label: shownName,
  });
  const fill = async (d: Data, asks: string, own: Chip[]): Promise<boolean> => {
    const lists = await listed();
    const r = read(d, asks, x), words = wordsIn(r), like = r.branches.some((b) => b.like);
    const chips = [...own, ...r.uses].map(([kind, value]): Chip => [kind, value.replace(/^!/, '')]);
    const of = (kind: string) => chips.filter((c) => c[0] === kind).map((c) => c[1]);
    const jobs: Promise<boolean>[] = [describe(d)];
    // Fetch every description only for a phrase or an excluded word.
    if (r.long && !x.text) {
      jobs.push(maybe<Record<string, string>>('text.json').then((text) => { x.text = text ?? {}; return true; }));
    }
    const when = chips.some((c) => WHEN.has(c[0]));
    if (words || like || of('pkg').length || when) jobs.push(commandNames(startOf(r), of('pkg'), when));
    if (words && !nameOf(words) && !like) jobs.push(textWords(words));
    for (const kind of ['loads', 'usedby'] as const) {
      for (const name of of(kind)) if (!x.lists?.[kind]?.[name]) jobs.push(relations(d, kind, name));
    }
    const came = (await Promise.all(jobs)).includes(true) || lists || !!x.quick;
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
    const read = await Promise.all([names.read([start], true), when ? past.read(starts, true) : false, inside.read([start], true)]);
    if (had && !read.includes(true) && !within.length) return false;
    x.names = { ...own, ...names.values };
    x.inside = inside.values;
    x.cut = !within.length && names.more(start);
    if (when) [x.past, x.ever] = [past.values, undefined];
    return true;
  };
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

  const lookOn = async (d: Data, id: number, s: State, f: Found) => {
    await new Promise((r) => setTimeout(r, PAUSE));
    if (now?.a.id !== id) return;
    const found = await Promise.all(groupsOf(startOf(read(d, s.q, x))).map((group) => maybe<Names>(`g/${group}.json`)));
    if (now?.a.id !== id) return;
    x.names = Object.assign({}, ...found, x.names);
    const shown = new Set(f.cmds.map((g) => g.name));
    f.near = find(d, s.q, s.chips, x, s.sort).near.filter((g) => !shown.has(g.name));
    say({ id, near: [similar(f, x, false), toSimilar(f)] });
  };

  /** Shows the options of the command in the most used package that knows any; false where none does. */
  const optionsAsked = async (d: Data, { name, typed }: { name: string; typed: string }, mine: () => boolean, tell: (view: View) => void) => {
    await names.read([name.slice(1), name], true);
    const by = (names.values[name] ?? []).map((at) => d.packages[at]).filter(Boolean).sort((a, b) => b.needed - a.needed).slice(0, 4);
    let unknown: View | null = null;
    for (const p of by) {
      const sat = await maybe<Sat>(`p/${path(p.name)}.json`), c = [...sat?.cmds ?? [], ...Array.isArray(sat?.changed) ? sat.changed : []].find((c) => idOf(c) === name);
      if (!mine()) return true;
      const options = c && optionsOf(sat!, c);
      if (options?.length) { tell(optionsView(p, c!, options, typed)); return true; }
      const keys = c && !c.fam && [...keyMap(sat!.keys ?? []).values()];
      if (keys && keys.length) unknown ??= optionsView(p, c, keys, typed, false);
    }
    if (unknown) tell(unknown);
    return !!unknown;
  };

  const run = async (a: Ask) => {
    const d = await ready.catch(() => null), s = stateOf(a.hash), id = a.id, mine = () => now?.a.id === id;
    if (!mine()) return;
    if (!d) { say({ id, failed: true, done: true }); return; }
    const box = () => {
        const r = read(d, s.q, x);
        return { wrong: r.problems, legend: s.p || s.y || s.v ? [] : filterGroups(d, [...s.chips, ...r.shown.flat()], x.lists) };
      },
      tell = (view: View, done = true) => {
        if (mine()) say({ id, view, done, ...box() });
      };
    if (s.q && !a.typed) s.q = `${s.q.trimEnd()} `;
    const own = s.p ? holder(d, s.p) : null, lost = s.p && !own ? s.p : '';
    if (lost) s.q = nearest(d, lost, x);
    if (own) {
      const { p, file } = own;
      if (!here.has(shardOf(d, p))) tell(pkg(d, p, null, COMING, '', '', false, file), false);
      let sat: Sat | null | undefined = p.cmds === null ? null : undefined;
      if (sat !== null) expect(`p/${path(p.name)}.json`);
      expect(shardOf(d, p));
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
        tell(pkg(d, p, f, COMING, long, s.c, a.all, file), false);
        await later;
        if (!mine()) return;
      }
      tell(pkg(d, p, f, sat ?? null, long, s.c, a.all, file));
    } else if (s.y) {
      await describe(d);
      if (mine()) tell(release(d, Number(s.y), s.c ?? ''));
    }
    else if (s.v === 'superseded') tell(superseded(d));
    else if (s.v === 'issues') { const list = await maybe<[number, string, string][]>('issues.json'); tell(inconsistencies(d, list, s.k ?? '', a.n)); }
    else if (askedOption(s.q) && await optionsAsked(d, askedOption(s.q)!, mine, tell)) return;
    else if (s.q.trim() || s.chips.length || s.sort) {
      if (s.q.trim() && !x.index) x.quick = true;
      x.cols = a.cols;
      const open = () => { const r = read(d, s.q, x); return !!a.typed && !!was && r.open; };
      if (open() && x.lists !== undefined) { if (now?.a.id === id) now.f = was!.f; say({ id, done: true, ...box() }); return; }
      const again = (done: boolean) => { const f = find(d, s.q, s.chips, x, s.sort); if (now?.a.id === id) now.f = f; const v = results(d, s.q, s.chips, x, s.sort, a.n, f, a.g); if (!done) v.html = waiting('*', 'rest of the search data') + v.html; tell(lost ? { ...v, title: lost, html: `${crumbs([lost])}<div class="tl-head"><h2 tabindex="-1">No package “${esc(lost)}”</h2></div>${v.html}` } : v, done); return f; };
      const more = fill(d, s.q, s.chips), soon = await Promise.race([more.then(() => true), new Promise<boolean>((r) => setTimeout(() => r(false), TOGETHER))]);
      if (!mine()) return;
      let f = again(soon);
      if (!soon && await more && mine()) f = again(true); else if (!soon && mine()) say({ id, done: true });
      if (mine() && looksOn(d, s.q, x, f)) await lookOn(d, id, s, f);
    } else tell(overview(d));
  };
  return {
    // Only the last of the queries asked while one was being answered is run.
    ask(a) { if (!next) setTimeout(() => { const b = next!; next = null; was = now; now = { a: b }; run(b); }, 0); next = a; },
    async more(id, from) { const d = await ready; if (now?.a.id !== id || !now.f) return; const f = now.f; say({ id, rows: rows(d, f, x, from, ROWS), end: from + ROWS >= f.hits.length }); },
    async cmds(id, from) {
      await ready;
      if (now?.a.id !== id || !now.f) return;
      const { cmds, name, one } = now.f;
      const to = from + GROUPS_ * 5;
      say({ id, cmds: lines(cmds, x, name, one, from, to), cmdsEnd: to >= cmds.length });
    },
    async sigs(id, names, all) {
      const d = (await ready)!;
      const l = now?.a.id === id ? [...now.f?.cmds ?? [], ...now.f?.near ?? []].filter((g) => names.includes(g.name)) : [];
      await Promise.all([...new Set(l.flatMap((g) => unread(g, x, all)))].map((p) => maybe<Sat>(`p/${path(p.name)}.json`).then((t) => { x.sigs!.set(p.name, new Map((t?.cmds ?? []).map((c) => [idOf(c), c]))); x.loads!.set(p.name, new Set((t?.loads ?? []).flatMap((l) => l[4] === 'read' ? holder(d, l[1]!)?.p.name ?? [] : []))); })));
      const told = (g: Group) => { const f = now!.f!, of = f.cmds.includes(g) ? f.cmds : f.near; return tells(of, of.indexOf(g)); };
      if (now?.a.id === id) say({ id, sigs: l.map((g) => [g.name, line(g, x, all, now?.f?.name, now?.f?.one, told(g))]) });
    },
    async quotes(id, names) {
      const d = await ready;
      const asked = now?.a.id === id ? now.f?.words : undefined;
      if (!asked) return;
      const found = await Promise.all(names.map((name) => quote(d, name, asked)));
      if (now?.a.id === id) say({ id, quotes: found.filter((q) => q[1]) });
    },
    async card(name) {
      const d = await ready.catch(() => null);
      if (!d) return;
      await Promise.all([describe(d), listed()]);
      const p = d.byName.get(name) ?? holder(d, name)?.p;
      if (p) say({ id: 0, card: [name, card(d, p, x.lists)] });
    },
    async warm(name) {
      const d = await ready.catch(() => null);
      if (!d) return;
      if (name !== undefined) { const p = d.byName.get(name); if (p) facts(d, p); return; }
      // fetched and indexed before the first key
      await Promise.all([describe(d), names.read([''], false), words.read([''], false)]);
    },
    async complete(text, caret, of, hash) {
      const d = await ready.catch(() => null);
      if (!d) return;
      await listed();
      const chips = stateOf(hash).chips;
      for (const [kind, name] of read(d, text, x).uses) {
        if ((kind === 'loads' || kind === 'usedby') && !x.lists?.[kind]?.[name]) await relations(d, kind, name);
      }
      say({ id: 0, completion: { of, found: await self.satexQuery.complete(source(d, chips), text, caret) } });
    },
    async count(queries) {
      const d = await ready.catch(() => null);
      if (!d) return;
      const counts: [string, string][] = [];
      for (const q of queries) {
        await fill(d, `${q} `, []);
        const f = find(d, `${q} `, [], x, '');
        counts.push([q, !f.hits.length && f.cmds.length ? some(f.cmds.length, 'command') : some(f.hits.length, 'package')]);
        say({ id: 0, counts });
      }
    },
    stop() {},
  };
}
type Call = { m: 'start'; base: string; needs: string[] } | { m: 'ask'; a: Ask } | { m: 'more'; id: number; from: number } | { m: 'cmds'; id: number; from: number } | { m: 'sigs'; id: number; names: string[]; all: boolean } | { m: 'quotes'; id: number; names: string[] } | { m: 'warm'; name?: string } | { m: 'card'; name: string } | { m: 'complete'; text: string; caret: number; of: number; hash: string } | { m: 'count'; queries: string[] };
function hire(base: string, src: string, needs: string[], say: (s: Say) => void): Engine {
  const here = () => engine(base, say);
  if (!src || needs.includes('') || typeof Worker === 'undefined') return here();
  let w: Worker, plain: Engine | null = null, last: Ask | null = null, heard = false;
  try { w = new Worker(src); } catch { return here(); }
  w.onmessage = (e: MessageEvent<Say>) => { heard = true; say(e.data); };
  w.onerror = () => { if (!heard && !plain) { w.terminate(); plain = here(); if (last) plain.ask(last); } };
  const post = (c: Call) => w.postMessage(c);
  post({ m: 'start', base, needs });
  return { ask(a) { last = a; if (plain) plain.ask(a); else post({ m: 'ask', a }); }, more(id, from) { if (plain) plain.more(id, from); else post({ m: 'more', id, from }); }, cmds(id, from) { if (plain) plain.cmds(id, from); else post({ m: 'cmds', id, from }); }, sigs(id, names, all) { if (plain) plain.sigs(id, names, all); else post({ m: 'sigs', id, names, all }); }, quotes(id, names) { if (plain) plain.quotes(id, names); else post({ m: 'quotes', id, names }); }, warm(name) { if (plain) plain.warm(name); else post({ m: 'warm', name }); }, card(name) { if (plain) plain.card(name); else post({ m: 'card', name }); }, complete(text, caret, of, hash) { if (plain) plain.complete(text, caret, of, hash); else post({ m: 'complete', text, caret, of, hash }); }, count(queries) { if (plain) plain.count(queries); else post({ m: 'count', queries }); }, stop() { w.terminate(); } };
}

interface Now { data: string; scripts: string[] }
const LOADED = 'satex-db-scripts';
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
const RENEWED = 5 * 60 * 1000;
const AGAIN = '<button type="button" data-again>Try again</button>';
const LOST = `<p>The data is not available. ${AGAIN}</p>`;
const SOURCE = typeof document === 'undefined' ? '' : (document.currentScript as HTMLScriptElement | null)?.src ?? '';

function page(o: PageOptions): void {
  const $ = <T extends HTMLElement>(s: string) => o.root.querySelector(s) as T;
  const view = $('#tl-view'),
    input = $<HTMLInputElement>('#tl-search'),
    tip = $('#tl-tip'),
    box = $('#tl-box'),
    legend_ = $('#tl-legend'),
    clear = $('#tl-clear'),
    wrong = $('#tl-wrong'),
    help = $<HTMLDialogElement>('#tl-help');
  const query = self.satexQuery, group = (kind: string) => groupOfKind(kind).name;
  const typing = query.attach(
    { input, paint: $('#tl-paint'), removes: $('#tl-removes'), list: $('#tl-complete'), wrong, help },
    {
      hue,
      escape: esc,
      complete: (text, caret, of) => hand.complete(text, caret, of, location.hash),
      count: (queries) => hand.count(queries),
    },
  );
  let base = new URL(o.base, location.href).href, data = fetching(), turn = 0, plots: Plots = {}, html = '', shown = 0, waits = false, groups_: Shown[] = [];
  function fetching() { return store(base, () => renew(), (load) => say({ id: 0, load }), (broke) => say({ id: 0, broke })); }
  const arrived = new Map<string, Arriving>();
  let broke = '';
  /** Fills in the bars the view has, and names a file that did not come. */
  const loads = () => {
    for (const at of view.querySelectorAll<HTMLElement>('[data-wait]')) {
      const a = arrived.get(at.dataset.wait!);
      if (!a) continue;
      const bar = at.querySelector<HTMLElement>('.sx-progress')!, { text, done } = arrival(at.dataset.what!, a);
      self.satexProgress.set(bar, done);
      bar.setAttribute('aria-valuetext', text);
      at.querySelector('p')!.textContent = text;
    }
    if (broke && !view.querySelector('.tl-broke')) view.insertAdjacentHTML('afterbegin', `<p class="tl-broke" role="alert">Could not load ${esc(broke)}. ${AGAIN}</p>`);
  };
  const phone = matchMedia('(max-width: 48rem)').matches, folds = new Map<string, boolean>();
  let searched = false;
  const folded = ({ name }: Shown) => folds.get(name) ?? foldedAtFirst(name, phone, searched);
  /** A search that begins or ends folds the groups anew; one opened during it stays open. */
  const searching = (now: boolean) => { if (now !== searched) { searched = now; folds.clear(); } };
  const COLS = 'satex-db-columns';
  const chosen = (): string[] | undefined => { try { const l: unknown = JSON.parse(localStorage.getItem(COLS) ?? 'null'); return Array.isArray(l) ? l.map(String) : undefined; } catch { return undefined; } };
  /** Keeps a choice of columns and draws the table anew, the focus staying on the control used. */
  let focus_ = '';
  const choose = (cols: string[] | null, focus: string) => {
    try { if (cols) localStorage.setItem(COLS, JSON.stringify(cols)); else localStorage.removeItem(COLS); } catch {}
    focus_ = focus;
    way = 'stay';
    show();
  };
  const at = (e: Element) => e.closest<HTMLElement>('[data-col]')!.dataset.col!;
  o.root.addEventListener('change', (e) => {
    const box = e.target as HTMLInputElement;
    if (!box.closest('.tl-pick')) return;
    const k = at(box), now = columnsOf(chosen()).map((c) => c[0] as string);
    choose(box.checked ? [...now, k] : now.filter((c) => c !== k), `[data-col="${k}"] input`);
  });
  let dragged = '';
  o.root.addEventListener('dragstart', (e) => { const li = (e.target as Element).closest?.<HTMLElement>('.tl-pick li'); if (li) { dragged = li.dataset.col!; e.dataTransfer!.setData('text/plain', dragged); } });
  o.root.addEventListener('dragover', (e) => { if (dragged && (e.target as Element).closest?.('.tl-pick li[draggable]')) e.preventDefault(); });
  o.root.addEventListener('dragend', () => { dragged = ''; });
  o.root.addEventListener('drop', (e) => {
    const li = (e.target as Element).closest?.<HTMLElement>('.tl-pick li[draggable]');
    if (!li || !dragged) return;
    e.preventDefault();
    const now = columnsOf(chosen()).map((c) => c[0] as string);
    choose(moved(now, dragged, now.indexOf(li.dataset.col!) - now.indexOf(dragged)), '');
    dragged = '';
  });
  /** Which packages the first chart shows, kept while the page is open. */
  let way_ = '';
  const pick = () => {
    if (!view.querySelector(`[data-way="${way_}"]`)) return;
    for (const f of view.querySelectorAll<HTMLElement>('.tl-switched > .tl-fig')) f.hidden = f.dataset.fig !== way_;
    draw();
  };
  const seen = new Map<string, { y: number; n: number; g?: number; all?: boolean; at?: string }>();
  const asked = new URLSearchParams(location.search), theme = asked.get('theme');
  asked.delete('theme');
  if (!location.hash && ['q', 'p', 'y', 'v', ...KINDS].some((k) => asked.has(k))) history.replaceState(null, '', `${location.pathname}${theme ? `?theme=${encodeURIComponent(theme)}` : ''}#${asked}`);
  let here = location.hash, way: 'type' | 'step' | 'new' | 'stay' = 'new', from = 0;
  const state = () => stateOf(location.hash);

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
  const further = () => { if (waits || !shown) return; waits = true; hand.more(turn, shown); };
  let grows = false;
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
  const furthest = () => { if (!grows) { grows = true; hand.cmds(turn, listed()); } };
  const checked = new Map<string, Promise<string>>();
  const check = (name: string) => { let p = checked.get(name); if (!p) checked.set(name, p = fetch(CHECK + name, { signal: AbortSignal.timeout(5000), credentials: 'omit' }).then((r) => r.ok ? r.text() : '').catch(() => '')); return p; };
  const mirrored = async () => {
    const at = view.querySelector('.tl-dist-at')?.textContent, id = turn, facts = view.querySelector('.tl-facts');
    if (!(at && facts) && location.hash.length > 1) return;
    const all = await check('mirrors.csv'), day = table(all).map((m) => m.checked ?? '').sort().at(-1)?.slice(0, 10) ?? '';
    const put_ = at ? /^\d{4}-\d\d-\d\d$/.test(day) ? differing(await check(`history/${day}-files.csv`), at, day) : '' : mirrors(all);
    if (put_ && id === turn && !view.querySelector('.tl-mirrors, #s-mirrors')) (at ? view.querySelector('.tl-facts') : view.querySelector('.tl-lists'))?.insertAdjacentHTML('afterend', put_);
  };
  const models_ = () => {
    const at = view.querySelector<HTMLElement>('[data-models]'), name = at?.dataset.models ?? '';
    if (!at) return;
    data.expect([`m/${path(name)}.json`]).catch(() => {});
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
  const PARTS = 'satex-db-sections';
  const kept = (): Record<string, number> => { try { return JSON.parse(localStorage.getItem(PARTS) ?? '{}'); } catch { return {}; } };
  const keep = (id: string, how: number) => { try { localStorage.setItem(PARTS, JSON.stringify({ ...kept(), [id]: how })); } catch { } };
  const parts = () => [...view.querySelectorAll<HTMLElement>('.tl-sec[id], #s-parts, #s-graph, #s-docs')];
  /** A section switched off stays off (0), one folded (1) or unfolded (2) stays so. What a link points at is shown. */
  const shownParts = () => {
    const all = parts(), had = kept(), asked = state().s;
    view.querySelector('.tl-secs')?.remove();
    if (all.length < 2) return;
    for (const part of all) {
      const how = had[part.id], wanted = part.id === `s-${asked}` || !!part.querySelector('.tl-on');
      part.hidden = how === 0 && !wanted;
      if (part instanceof HTMLDetailsElement && how && !wanted) part.open = how === 2;
    }
    const name = (part: HTMLElement) => part.querySelector('h3')?.textContent || part.getAttribute('aria-label') || part.id.slice(2);
    all[0].insertAdjacentHTML('beforebegin', `<div class="tl-secs" role="group" aria-label="sections shown"><span>Sections</span>${all.map((part) => `<button type="button" data-part="${esc(part.id)}" aria-pressed="${!part.hidden}">${esc(name(part))}</button>`).join('')}</div>`);
  };
  const put = (v: View) => {
    if (v.html === html) return;
    const had = view.contains(document.activeElement) ? document.activeElement! : null, on = had?.tagName === 'H2' ? 'h2' : had?.hasAttribute('href') ? `a[href="${CSS.escape(had.getAttribute('href')!)}"]` : '';
    const open = way === 'stay' ? opened() : [];
    tip.hidden = true;
    uncard();
    more.disconnect(); sigs.disconnect(); most.disconnect();
    grows = false;
    quotes.disconnect(); options.disconnect();
    plots = v.plots ?? {};
    view.innerHTML = html = v.html;
    for (const part of view.querySelectorAll('details')) if (open.includes(nameOfPart(part))) part.open = true;
    shownParts();
    if (focus_) { view.querySelector<HTMLElement>(`.tl-pick ${focus_}`)?.focus(); focus_ = ''; }
    draw();
    pick();
    shown = view.querySelectorAll('.tl-results tbody tr').length;
    const next = shown && view.querySelector('.tl-more');
    if (next) more.observe(next);
    unsigned();
    mirrored();
    unquoted();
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
    loads();
    document.title = `${v.title ? `${v.title} · ` : ''}CTAN package database · SaTeX`;
  };
  const drawn_ = new Map<HTMLElement, string>();
  const set_ = (at: HTMLElement, now: string) => {
    if (drawn_.get(at) === now) return;
    drawn_.set(at, now);
    at.innerHTML = now;
  };
  const needles: Record<string, string> = {};
  const filters = () => {
    const on = document.activeElement as HTMLElement | null, held = legend_.contains(on) ? { ...on!.dataset } : null;
    const same = (b: HTMLElement) => (['filter', 'all', 'fold', 'find', 'format'] as const).every((k) => b.dataset[k] === held![k]);
    searching(state().q.trim() !== '');
    set_(legend_, filterRows(groups_, folded, needles));
    if (!held) return;
    const next = [...legend_.querySelectorAll<HTMLElement>('button, input')].find(same) ?? input;
    next.focus({ preventScroll: true });
    if (next instanceof HTMLInputElement && next.dataset.find) next.setSelectionRange(next.value.length, next.value.length);
  };
  const toggle = (values: Shown['filters'], out = false) => {
    const s = state(), { text, chips: kept } = stepped(input.value, s.chips, values, out);
    // the next word typed stands apart from the filter put in
    input.value = text.replace(/(\S)$/, '$1 ');
    typing.close();
    go(input.value, kept, true, s.sort, true);
  };
  // The card of a package beside the name under the pointer or the keyboard. Touch has none: a tap opens the page.
  const DWELL = 400, cardable = (a: Element | null): [HTMLAnchorElement, string] | null => {
    const name = a && !a.matches('[data-tip], .tl-col, .tl-spot') && /^#p=([^&]+)$/.exec(a.getAttribute('href') ?? '')?.[1];
    return name ? [a as HTMLAnchorElement, decodeURIComponent(name.replaceAll('+', ' '))] : null;
  };
  let carded: [HTMLAnchorElement, string] | null = null;
  const uncard = (ms = 0) => {
    if (!carded) return;
    carded[0].removeAttribute('aria-describedby');
    carded = null;
    self.satexTip?.card.hide(ms);
  };
  const recard = (a: Element | null) => {
    const next = cardable(a);
    if (next?.[0] === carded?.[0]) return;
    uncard(120);
    if (!next || !self.satexTip) return;
    self.satexTip.card.el.hidden = true;
    carded = next;
    self.satexTip.card.later(() => hand.card(next[1]), DWELL);
  };
  view.addEventListener('pointerover', (e) => { if (e.pointerType === 'mouse') recard((e.target as Element).closest('a')); });
  view.addEventListener('pointerleave', () => uncard(120));
  view.addEventListener('focusin', (e) => { const t = e.target as Element; recard(t.matches(':focus-visible') ? t.closest('a') : null); });
  view.addEventListener('focusout', () => uncard(120));
  addEventListener('scroll', () => { if (carded && self.satexTip?.card.el.hidden === false && !carded[0].matches(':focus-visible')) uncard(); }, { passive: true });

  const say = (s: Say) => {
    if (s.card && carded?.[1] === s.card[0] && carded[0].isConnected && self.satexTip) {
      const { card } = self.satexTip;
      card.el.id = 'tl-hovercard';
      carded[0].setAttribute('aria-describedby', card.el.id);
      card.show(carded[0], s.card[1]);
    }
    if (s.gone) renew();
    if (s.completion) typing.show(s.completion.found, s.completion.of);
    if (s.counts) typing.counted(s.counts);
    if (s.load) { arrived.set(s.load.slot, s.load); loads(); }
    if (s.broke) { broke = s.broke; loads(); }
    if (s.id !== turn) return;
    if (s.wrong) typing.say(s.wrong);
    if (s.failed) {
      renew().then((other) => { if (!other && s.id === turn) view.innerHTML = html = broke ? `<p role="alert">Could not load ${esc(broke)}. ${AGAIN}</p>` : LOST; });
      return;
    }
    if (s.legend) { groups_ = s.legend; filters(); }
    if (s.view && (way !== 'stay' || s.done)) {
      const y = scrollY, first = answered !== s.id, kept = seen.get(location.hash);
      answered = s.id;
      put(s.view);
      const on = view.querySelector('.tl-on') as HTMLElement | null, part = state().s ? document.getElementById(`s-${state().s}`) as HTMLDetailsElement | null : null;
      if (way === 'type') scrollTo(0, Math.min(y, scrollY));
      else if (way === 'new' && part) { part.open = true; part.scrollIntoView({ block: 'start' }); }
      else if (way === 'new' && on) on.scrollIntoView({ block: 'center' });
      else if (first || y === from || Math.abs(y - scrollY) > 1) scrollTo(0, first || y === from ? from : y);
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
      unquoted();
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
  const needs = ['escape', 'texlive-relations', 'texlive-query'].map((name) => document.querySelector<HTMLScriptElement>(`script[src*="${name}"]`)?.src ?? '');
  const hired = () => hire(base, SOURCE, needs, say);
  let hand = hired();
  const again = () => {
    broke = html = '';
    arrived.clear();
    view.querySelector('.tl-broke')?.remove();
    hand.stop();
    hand = hired();
    way = 'stay';
    show();
  };
  let asking: Promise<boolean> | null = null;
  const renew = (): Promise<boolean> => {
    const ask = async () => {
      const now: Now | null = await fetch('now.json', { cache: 'no-cache' }).then((r) => (r.ok ? r.json() : null)).catch(() => null);
      const newest = now ? new URL(now.data, location.href).href : base;
      const other = !!now && newest !== base && !outdated(now);
      if (other) {
        base = newest;
        data = fetching();
        again();
      }
      return other;
    };
    asking ??= ask().finally(() => { asking = null; });
    return asking;
  };
  setInterval(() => { if (!document.hidden) renew(); }, RENEWED);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) renew(); });

  /** Chips of an address that the box can say move into it. */
  const boxed = () => {
    const s = state(), said = s.chips.filter((c) => query.written(c));
    if (!said.length) return;
    const text = query.writtenAll(said, s.q.trim(), group), rest = s.chips.filter((c) => !query.written(c));
    history.replaceState(null, '', search_(text, rest, s.sort) || location.pathname + location.search);
  };
  const show = () => {
    boxed();
    broke = '';
    arrived.delete('*');
    const hash = location.hash, s = state(), kept = seen.get(hash);
    document.documentElement.classList.toggle('tl-deep', hash.length > 1);
    here = hash;
    from = way === 'stay' ? scrollY : way === 'step' ? kept?.y ?? 0 : 0;
    waits = false;
    if (way !== 'type' && way !== 'stay' && input.value.trim() !== s.q.trim()) input.value = s.q;
    typing.draw();
    clear.hidden = !input.value && !s.chips.length;
    const back = way === 'step' ? kept : way === 'stay' ? { n: Math.max(shown, ROWS), g: listed() || undefined } : undefined;
    hand.ask({ id: ++turn, hash, n: back?.n ?? ROWS, all: !!kept?.all, g: back?.g, typed: way === 'type' || way === 'stay', cols: chosen() });
  };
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
  const named_chip = (name: string) => groups_.flatMap((g) => g.filters.filter(({ of: [k, v] }) => `${k}:${v}` === name));
  legend_.addEventListener('input', (e) => {
    const field = (e.target as HTMLElement).closest<HTMLInputElement>('.tl-seek');
    if (field) { needles[field.dataset.find!] = field.value; filters(); }
  });
  // `-` on a chip leaves its value out
  legend_.addEventListener('keydown', (e) => {
    const chip = (e.target as HTMLElement).closest<HTMLElement>('.tl-chip');
    if (chip && e.key === '-' && !e.ctrlKey && !e.metaKey) { e.preventDefault(); toggle(named_chip(chip.dataset.filter!), true); }
  });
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
      all = t.closest<HTMLElement>('.tl-all[data-all]'),
      fold = t.closest<HTMLElement>('.tl-fold'),
      tool = t.closest<HTMLElement>('[data-tool]'),
      s = state();
    const summary = t.closest('.tl-sec[id] > summary')?.parentElement as HTMLDetailsElement | undefined;
    if (summary) keep(summary.id, summary.open ? 1 : 2);
    if (t.closest('[data-again]')) again();
    else if (t.closest('[data-part]')) {
      const b = t.closest<HTMLElement>('[data-part]')!, on = b.ariaPressed !== 'true', part = parts().find((p) => p.id === b.dataset.part);
      // switched on again it is as the page has it
      keep(b.dataset.part!, on ? part instanceof HTMLDetailsElement && !part.open ? 1 : 2 : 0);
      b.ariaPressed = String(on);
      if (part) part.hidden = !on;
    }
    // off, with, without, off
    else if (chip) toggle(named_chip(chip.dataset.filter!), chip.ariaPressed === 'true' || chip.dataset.excluded !== undefined);
    else if (t.closest('[data-format]')) {
      const b = t.closest<HTMLElement>('[data-format]')!;
      toggle(groups_.find((g) => g.name === b.dataset.allOf)!.filters.filter((f) => f.row === b.dataset.format));
    }
    else if (all) toggle(groups_.find((g) => g.name === all.dataset.all)!.filters);
    else if (fold) {
      folds.set(fold.dataset.fold!, fold.ariaExpanded === 'true');
      filters();
    }
    else if (t.closest('[data-move]')) {
      const b = t.closest<HTMLElement>('[data-move]')!, k = at(b), by = Number(b.dataset.move);
      choose(moved(columnsOf(chosen()).map((c) => c[0]), k, by), `[data-col="${k}"] [data-move="${by}"]`);
    }
    else if (t.closest('[data-cols-reset]')) choose(null, '[data-cols-reset]');
    else if (t.closest('[data-way]')) {
      way_ = t.closest<HTMLElement>('[data-way]')!.dataset.way!;
      pick();
      view.querySelector<HTMLElement>(`.tl-fig:not([hidden]) [data-way="${way_}"]`)?.focus();
    }
    else if (t.closest('#tl-ask')) typing.open();
    else if (t.closest('#tl-clear')) { input.value = ''; typing.close(); go('', [], true); input.focus(); }
    else if (sort) {
      input.value = query.unsorted(s.q);
      go(input.value, s.chips, false, sort.getAttribute('data-sort')!, true);
      typing.draw();
    }
    else if (tool) save(tool.closest<HTMLElement>('[data-fig]')!.dataset.fig!, tool.dataset.tool === 'raw');
    else if (t.closest('[data-near]')) {
      const near = view.querySelector('.tl-near'), bar = o.root.querySelector('#tl-top');
      const covered = bar && getComputedStyle(bar).position === 'sticky' ? bar.clientHeight : 0;
      // Scroll again over several frames: rows get their height only once they come near the view.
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
    else if (!t.closest('a, button, input, label, summary, [title]') && !String(getSelection())) t.closest('.tl-results tbody tr')?.querySelector<HTMLAnchorElement>('th > a')?.click();
  });
  input.addEventListener('input', () => { const s = state(); go(input.value, s.chips, false, s.sort, true); });
  input.addEventListener('focus', () => hand.warm());
  const near = new Set<string>();
  view.addEventListener('pointerover', (e) => { const p = /^#p=([^&]+)/.exec((e.target as Element).closest('a')?.getAttribute('href') ?? '')?.[1]; if (p && !near.has(p)) { near.add(p); hand.warm(decodeURIComponent(p.replaceAll('+', ' '))); } });

  view.addEventListener('click', (e) => { const a = (e.target as Element).closest('a'), id = new URLSearchParams(location.hash.slice(1)).get('s'), l = id && a?.getAttribute('href') === location.hash ? document.getElementById(`s-${id}`) as HTMLDetailsElement | null : null; if (l) { l.open = true; l.scrollIntoView({ block: 'start' }); } });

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
    if (t.classList.contains('tl-find-key')) filterOptions(t);
    if (t.id !== 'tl-only') return;
    only = t.value;
    if (view.querySelector('.tl-all')) { seen.set(here, { n: ROWS, ...seen.get(here), y: scrollY, all: true }); way = 'type'; show(); } else narrow();
  });
  const near_ = (e: Event) => {
    const a = (e.target as Element).closest?.('.tl-spot'), map = a?.closest('svg') ?? view.querySelector('[data-plot=map] svg');
    if (!map) return;
    map.classList.toggle('tl-lit', !!a);
    const k = a?.getAttribute('data-k'), on = new Set([k]);
    map.querySelectorAll('path').forEach((l) => { const hit = !!a && (l.dataset.a === k || l.dataset.b === k); l.classList.toggle('tl-near', hit); if (hit) on.add(l.dataset.a).add(l.dataset.b); });
    map.querySelectorAll('.tl-spot').forEach((n) => n.classList.toggle('tl-near', !!a && on.has(n.getAttribute('data-k'))));
  };
  /** Picks out the packages of one group of the map: while its name is pointed at or focused, and after a press. */
  const grouped = (e: Event) => {
    const t = (e.target as Element).closest?.('[data-fig=map]'), map = t?.querySelector('[data-plot=map] svg'), name = (e.target as Element).closest?.<HTMLElement>('[data-group]');
    if (!map || !name) return;
    const press = e.type === 'click';
    if (press) {
      const on = name.ariaPressed !== 'true';
      t!.querySelectorAll<HTMLElement>('[data-group]').forEach((b) => { b.ariaPressed = String(on && b === name); });
    }
    // a press that takes the choice back clears the map, though the pointer is still on the name
    const pointed = e.type === 'pointerover' || e.type === 'focusin' || (press && name.ariaPressed === 'true') ? name : null;
    const look = (pointed ?? t!.querySelector('[data-group][aria-pressed="true"]'))?.getAttribute('data-group');
    const spots = [...map.querySelectorAll('.tl-spot')], on = new Set(spots.filter((n) => n.classList.contains(`tl-k-${look}`)).map((n) => n.getAttribute('data-k')));
    map.classList.toggle('tl-lit', !!look);
    map.querySelectorAll('path').forEach((l) => l.classList.toggle('tl-near', on.has(l.dataset.a!) && on.has(l.dataset.b!)));
    spots.forEach((n) => n.classList.toggle('tl-near', on.has(n.getAttribute('data-k'))));
  };
  view.addEventListener('pointerover', near_);
  view.addEventListener('focusin', near_);
  view.addEventListener('focusout', near_);
  for (const type of ['pointerover', 'pointerout', 'focusin', 'focusout', 'click']) view.addEventListener(type, grouped);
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
        if (query.lex(input.value).at(-1)?.kind !== 'value') hits[0]?.click();
        else { input.value = `${input.value} `; go(input.value, s.chips, false, s.sort, true); typing.draw(); }
      }
      else if (key === 'Escape' && (input.value || s.chips.length)) { input.value = ''; go('', [], true); }
      else return;
    } else if (row >= 0 && key === 'ArrowDown') hits[Math.min(row + 1, hits.length - 1)].focus();
    else if (row >= 0 && key === 'ArrowUp') (row ? hits[row - 1] : input).focus();
    else if (row >= 0 && (key === 'Home' || key === 'End')) hits[key === 'Home' ? 0 : hits.length - 1].focus();
    else {
      // the names of a release and the lists of the overview are walked the same way
      const t = e.target as Element, list = t.closest('.tl-names, .tl-card ol, .tl-lately ul');
      if (!list || !/^(ArrowDown|ArrowUp|Home|End)$/.test(key) || k.ctrlKey || k.metaKey) return;
      const all = [...list.querySelectorAll<HTMLAnchorElement>('a')], at = all.indexOf(t as HTMLAnchorElement);
      all[key === 'Home' ? 0 : key === 'End' ? all.length - 1 : Math.max(0, Math.min(all.length - 1, at + (key === 'ArrowDown' ? 1 : -1)))]?.focus();
    }
    e.preventDefault();
  });
  addEventListener('keydown', (e) => {
    if (e.key === '/' && !/^(INPUT|SELECT|TEXTAREA)$/.test((e.target as Element).tagName) && !e.ctrlKey && !e.metaKey) { e.preventDefault(); e.stopImmediatePropagation(); input.focus(); input.select(); }
    else if (e.key === 'Escape') { tip.hidden = true; uncard(); }
  }, true);
  const point = (e: Event) => {
    const t = (e.target as Element).closest?.('[data-tip]');
    tip.hidden = !t;
    if (!t) return;
    tip.textContent = t.getAttribute('data-tip');
    const r = t.getBoundingClientRect(), w = tip.offsetWidth, above = t.matches('.tl-spot') ? -4 : 12;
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

self.satexTexlive = {
  askedOption,
  optionsOf,
  optionsView,
  mirrors,
  differing,
  find_: (base) => lookup(store(new URL(base, location.href).href, () => {})),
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
  marked,
  history: history_,
  stem: wordStem,
  startOf,
  results,
  stepped,
  foldedAtFirst,
  moved,
  picker,
  rows,
  sorted,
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
  card,
  engine,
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
  arrival,
  Letters,
};

if (typeof document === 'undefined' && 'importScripts' in self) {
  let mine: Engine;
  addEventListener('message', (e: MessageEvent<Call>) => {
    const c = e.data;
    if (c.m === 'start') { (self as unknown as { importScripts(...urls: string[]): void }).importScripts(...c.needs); mine = engine(c.base, (s) => (self as unknown as { postMessage(s: Say): void }).postMessage(s)); }
    else if (c.m === 'ask') mine.ask(c.a); else if (c.m === 'more') mine.more(c.id, c.from); else if (c.m === 'cmds') mine.cmds(c.id, c.from); else if (c.m === 'sigs') mine.sigs(c.id, c.names, c.all); else if (c.m === 'quotes') mine.quotes(c.id, c.names); else if (c.m === 'complete') mine.complete(c.text, c.caret, c.of, c.hash); else if (c.m === 'count') mine.count(c.queries); else if (c.m === 'card') mine.card(c.name); else mine.warm(c.name);
  });
}
