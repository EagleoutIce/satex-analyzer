export {};

type Chip = [kind: string, value: string];
interface Package {
  at: number;
  name: string;
  low: string;
  files: string[];
  needed: number;
  size: number;
  cmds: number | null;
  finds: number | null;
  year: number;
  where: number;
  present: number;
  day: number | null;
}
type Test = (p: Package) => boolean;

/** What the language asks the page about its data. */
interface Catalog {
  packages: Package[];
  releases: number[];
  /** The values of a chip kind, or `undefined` while the lists that name them are loading. */
  choices(kind: string): string[] | undefined;
  /** The value and every other name of it. */
  spellings(kind: string, value: string): string[];
  keeps(kind: string, value: string): Test | null;
  text(p: Package): string;
}

type Form = 'choice' | 'package' | 'name' | 'release' | 'date' | 'count' | 'size' | 'sort';
interface Field {
  name: string;
  form: Form;
  chip: string;
  about: string;
  example: string;
  /** How a comparison reads, as in "options changed before 2021". */
  says?: string;
  /** An old spelling: read, but neither listed nor offered. */
  old?: true;
  number?(p: Package): number | null;
}

const release = (name: string, chip: string, says: string, about: string, example: string): Field =>
  ({ name, chip, says, about, example, form: 'release' });
const choice = (name: string, chip: string, about: string, example: string): Field =>
  ({ name, chip, about, example, form: 'choice' });
const FIELDS: Field[] = [
  { name: 'cmd', form: 'name', chip: '', about: 'a command, the same as typing \\name', example: 'cmd:section' },
  { name: 'env', form: 'name', chip: '', about: 'an environment', example: 'env:tikzpicture' },
  { name: 'fn', form: 'name', chip: '', about: 'a function of pgfmath', example: 'fn:sin' },
  { name: 'key', form: 'name', chip: '', about: 'a pgfkeys key', example: 'key:/tikz/scale' },
  {
    name: 'in', form: 'release', chip: 'in', says: 'in TeX Live',
    about: 'what one package defines (in:pgf), or what a TeX Live release has (in:2022)', example: 'in:pgf',
  },
  choice('kind', 'kind', 'package, class, theme, font, bibliography, tool or manual', 'kind:class'),
  choice('topic', 'topic', 'a topic of CTAN', 'topic:graphics'),
  { name: 'loads', form: 'package', chip: 'loads', about: 'the packages that load this one', example: 'loads:xcolor' },
  {
    name: 'usedby', form: 'package', chip: 'usedby', says: 'used by', number: (p) => p.needed,
    about: 'what a package loads (usedby:beamer), or how many packages load it (usedby:>100)', example: 'usedby:>100',
  },
  choice('engine', 'engine', 'loads with this engine', 'engine:lualatex'),
  choice('only', 'sole', 'loads with this engine and fails with every other', 'only:lualatex'),
  choice('fails', 'fails', 'fails with this engine and loads with another', 'fails:pdflatex'),
  choice('unchecked', 'unrun', 'not yet tried with this engine', 'unchecked:xelatex'),
  choice('format', 'format', 'written for LaTeX, ConTeXt, plain TeX and so on', 'format:context'),
  release('new', 'new', 'added', 'the release that added the package', 'new:>=2023'),
  release('gone', 'gone', 'gone', 'no longer in this release; gone:>2022 left after 2022', 'gone:2025'),
  release('changed', 'broken', 'commands changed in', 'commands gone or with other arguments', 'changed:2025'),
  release('options', 'options', 'options changed', 'options added, removed or changed', 'options:<2022'),
  release('bad', 'bad', 'errors in', 'fails with an error in this release', 'bad:2019'),
  {
    name: 'version', form: 'release', chip: 'dated', says: 'last version',
    number: (p) => p.where === 0 && p.year > 1900 ? p.year : null,
    about: 'the year of the newest version', example: 'version:<2005',
  },
  {
    name: 'analyzed', form: 'date', chip: 'day', says: 'analyzed',
    about: 'when SaTeX analyzed it', example: 'analyzed:>=2026-12',
  },
  {
    name: 'size', form: 'size', chip: '', says: 'size', number: (p) => p.size,
    about: 'the size of its files', example: 'size:>10MB',
  },
  {
    name: 'commands', form: 'count', chip: '', says: 'commands defined', number: (p) => p.cmds,
    about: 'how many commands it defines', example: 'commands:>500',
  },
  {
    name: 'findings', form: 'count', chip: '', says: 'findings', number: (p) => p.finds,
    about: 'how many findings SaTeX has', example: 'findings:>10',
  },
  choice('has', 'has', 'findings, clean, analyzed, clash, superseded, replacement and other facts', 'has:replacement'),
  choice('tagging', 'tagging', 'how well it works with tagged PDF', 'tagging:compatible'),
  choice('rule', 'rule', 'the lint rule of a finding', 'rule:expl3-scope'),
  choice('severity', 'severity', 'how severe a finding is', 'severity:error'),
  choice('license', 'license', 'its license', 'license:mit'),
  choice('author', 'by', 'an author on CTAN', 'author:tantau'),
  choice('place', 'state', 'in TeX Live, part of another package, only on CTAN or elsewhere', 'place:ctan'),
  choice('ships', 'ships', 'the TeX distribution that has it', 'ships:miktex'),
  {
    name: 'sort', form: 'sort', chip: '',
    about: 'the order of the hits, -usedby for the most used first', example: 'sort:-usedby',
  },
  { ...choice('lacks', 'lacks', 'the same as -ships:', 'lacks:texlive'), old: true },
  { ...release('since', 'since', 'new since', 'in the newest release and not in this one', 'since:2022'), old: true },
];
const ALIAS: Record<string, string> = {
  licence: 'license', year: 'in', pkg: 'in', package: 'in', command: 'cmd', environment: 'env', func: 'fn',
  type: 'kind', works: 'engine', needs: 'loads',
};
const SAME: Record<string, string> = { luahbtex: 'luatex', plaintex: 'plain' };
const SORTS = ['name', 'usedby', 'size', 'commands', 'findings', 'state'];
/** A prefix of `http:` and the like is a word, not a misspelled field. */
const NOT_FIELDS = new Set(['http', 'https', 'file', 'xint']);

const byName = new Map(FIELDS.map((f) => [f.name, f]));
const fieldOf = (name: string) => {
  const low = name.toLowerCase();
  return byName.get(Object.hasOwn(ALIAS, low) ? ALIAS[low] : low);
};

// ---------------------------------------------------------------------------------------------------- lexer

type TokenKind = 'space' | 'open' | 'close' | 'or' | 'and' | 'not' | 'field' | 'value' | 'phrase' | 'pattern'
  | 'command' | 'word' | 'scope';
interface Token { at: number; end: number; kind: TokenKind; text: string }

const LEXEMES: [TokenKind, RegExp][] = [
  ['space', /\s+/y],
  ['pattern', /\/(?:\\.|[^/\s\\])+\/(?=\s|\)|$)/y],
  ['open', /\(/y],
  ['close', /\)/y],
  ['not', /-(?=[^\s)-])/y],
  ['phrase', /"[^"]*"?/y],
  ['scope', /[^\s()":\\/-][^\s()":\\]*::/y],
  ['command', /\\(?:begin\s*\{[^}\s]*\}?|[^\s()"][^\s()"]*)?/y],
  ['word', /[^\s()"]+/y],
];
const VALUE = /"[^"]*"?|(?:[^\s()"]|\([^\s()]*\))*/y;

function matchAt(re: RegExp, text: string, at: number): string | undefined {
  re.lastIndex = at;
  return re.exec(text)?.[0];
}

function lex(text: string): Token[] {
  const out: Token[] = [];
  let at = 0;
  const take = (kind: TokenKind, length: number) => {
    out.push({ at, end: at + length, kind, text: text.slice(at, at + length) });
    at += length;
  };
  while (at < text.length) {
    const field = matchAt(/[A-Za-z]+:(?!:)/y, text, at);
    if (field && fieldOf(field.slice(0, -1))) {
      take('field', field.length);
      const value = matchAt(VALUE, text, at);
      if (value) take('value', value.length);
      continue;
    }
    for (const [kind, re] of LEXEMES) {
      const found = matchAt(re, text, at);
      if (!found) continue;
      const operator = kind === 'word' && /^(?:or|and|not)$/.exec(found.toLowerCase())?.[0];
      take(operator ? operator as TokenKind : kind, found.length);
      break;
    }
  }
  return out;
}

// ---------------------------------------------------------------------------------------------------- parser

type Compare = '' | '<' | '<=' | '>' | '>=' | '..';
type Node =
  | { op: 'and' | 'or'; of: Node[] }
  | { op: 'not'; of: Node }
  | { op: 'term'; field: Field; value: string; at: number; end: number }
  | { op: 'word'; word: string; at: number; end: number }
  | { op: 'phrase'; phrase: string; open: boolean; at: number; end: number }
  | { op: 'pattern'; like: RegExp };

interface Problem { at: number; end: number; says: string; better: string[]; note?: true }

const DEEPEST = 32;
const NOTHING: Node = { op: 'and', of: [] };

const wild = (t: string) =>
  new RegExp(`^${t.split('*').map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`, 'i');
const regex = (t: string) => {
  try {
    return new RegExp(t.slice(1, -1), 'i');
  } catch {
    return null;
  }
};
const unquoted = (v: string) => v.replaceAll('"', '');

function parse(text: string): { tree: Node; problems: Problem[] } {
  const tokens = lex(text).filter((t) => t.kind !== 'space'), problems: Problem[] = [];
  let i = 0;
  const problem = (t: Token, says: string, better: string[] = []) =>
    problems.push({ at: t.at, end: t.end, says, better });
  const group = (op: 'and' | 'or', of: Node[]): Node => of.length === 1 ? of[0] : { op, of };

  const either = (depth: number): Node => {
    const of = [both(depth)];
    while (tokens[i]?.kind === 'or') {
      const or = tokens[i++];
      if (i === tokens.length || tokens[i].kind === 'close') problem(or, 'nothing after “or”');
      else of.push(both(depth));
    }
    return group('or', of);
  };
  const both = (depth: number): Node => {
    const of: Node[] = [];
    while (i < tokens.length && tokens[i].kind !== 'or') {
      if (tokens[i].kind === 'close') {
        if (depth) break;
        problem(tokens[i++], 'a “)” without “(”');
        continue;
      }
      const node = one(depth);
      // `pgf::x` among other terms is the same list as `in:pgf x`
      if (node !== NOTHING) of.push(...node.op === 'and' ? node.of : [node]);
    }
    return group('and', of);
  };
  const one = (depth: number): Node => {
    const t = tokens[i++];
    switch (t.kind) {
      case 'and': return NOTHING;
      case 'not': {
        if (i === tokens.length || tokens[i].kind === 'close' || tokens[i].kind === 'or') return NOTHING;
        const of = depth < DEEPEST ? one(depth + 1) : NOTHING;
        return of === NOTHING ? NOTHING : { op: 'not', of };
      }
      case 'open': {
        if (depth >= DEEPEST) return NOTHING;
        const inner = either(depth + 1);
        if (tokens[i]?.kind === 'close') i++;
        else problem(t, 'a “(” without “)”');
        return inner;
      }
      case 'field': return field(t);
      case 'scope': {
        const of: Node = { op: 'term', field: byName.get('in')!, value: t.text.slice(0, -2), at: t.at, end: t.end };
        const next = tokens[i];
        const named = next?.at === t.end && (next.kind === 'word' || next.kind === 'command');
        return named ? { op: 'and', of: [of, one(depth)] } : of;
      }
      case 'phrase': {
        const open = t.text.length < 2 || !t.text.endsWith('"');
        const phrase = unquoted(t.text).trim().toLowerCase();
        if (open) problem(t, 'a quote without its end');
        return phrase && !open ? { op: 'phrase', phrase, open, at: t.at, end: t.end } : NOTHING;
      }
      case 'pattern': {
        const like = regex(t.text);
        return like ? { op: 'pattern', like } : word(t);
      }
      case 'word': return word(t);
      case 'command': return word(t);
      default: return NOTHING;
    }
  };
  const word = (t: Token): Node => {
    const named = /^([a-z]+):(?!:)/i.exec(t.text)?.[1];
    if (named && named.length > 3 && !NOT_FIELDS.has(named.toLowerCase())) {
      const near = [...byName.keys(), ...Object.keys(ALIAS)].find((k) => edits(named.toLowerCase(), k, 1) <= 1);
      if (near) {
        problem(t, `no filter “${named}”`, [t.text.replace(named, fieldOf(near)!.name)]);
        return NOTHING;
      }
    }
    if (t.kind === 'word' && /\*/.test(t.text) && /[^*]/.test(t.text)) return { op: 'pattern', like: wild(t.text) };
    return { op: 'word', word: t.text, at: t.at, end: t.end };
  };
  const field = (t: Token): Node => {
    const of = fieldOf(t.text.slice(0, -1))!, next = tokens[i];
    const value = next?.kind === 'value' && next.at === t.end ? next : null;
    if (value) i++;
    const v = unquoted(value?.text ?? ''), end = value?.end ?? t.end;
    if (of.form === 'name') {
      const name = of.name === 'cmd' ? v && `\\${v.replace(/^\\/, '')}` : v && `${of.name}:${v}`;
      return name ? { op: 'word', word: name, at: t.at, end } : NOTHING;
    }
    return { op: 'term', field: of, value: v, at: t.at, end };
  };
  const tree = either(0);
  return { tree, problems };
}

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
    old = row;
    row = next;
  }
  return row[b.length];
}

// ---------------------------------------------------------------------------------------------------- values

const plain = (s: string) => s.toLowerCase().replace(/[\s_-]+/g, '');
const wanted = (v: string) => plain(SAME[v.toLowerCase()] ?? v);
const stem = (f: string) => f.replace(/\.\w+$/, '');

function packageNamed(c: Catalog, name: string): Package | undefined {
  const low = name.toLowerCase();

  const holders = () => c.packages.filter((p) => p.files.some((f) => stem(f).toLowerCase() === low));
  return c.packages.find((p) => p.low === low) ?? holders().sort((a, b) => b.needed - a.needed)[0];
}

const takesPackage = (f: Field) => f.form === 'package' || f.name === 'in';
function takesAmount(f: Field, value: string): boolean {
  if (f.form === 'date' || f.form === 'count' || f.form === 'size') return true;
  if (takesPackage(f)) return ordered(value) || /^\d+$/.test(value);
  return f.form === 'release';
}

/** How well `spelled` fits what was typed, `typed` already plain: 0 is exact, 9 not at all. */
function fit(spelled: string[], typed: string): number {
  const l = spelled.map(plain);
  if (l.includes(typed)) return 0;
  if (l.some((s) => s.startsWith(typed))) return 1;
  return typed.length > 1 && l.some((s) => s.includes(typed)) ? 2 : 9;
}

/** The values of `field` that fit what was typed, the best first; with none, those a typo away. */
function candidates(c: Catalog, field: Field, typed: string, most: number): string[] {
  const want = wanted(typed);
  if (takesPackage(field)) {
    const low = typed.toLowerCase();
    const exact = (p: Package) => Number(p.low === low);
    const found = c.packages.filter((p) => p.low.startsWith(low))
      .sort((a, b) => exact(b) - exact(a) || b.needed - a.needed);
    if (found.length || low.length < 3) return found.slice(0, most).map((p) => p.name);
    return near(c.packages.map((p) => p.name), low, most);
  }
  const all = field.form === 'sort' ? [...SORTS, ...SORTS.map((s) => `-${s}`)] : c.choices(field.chip) ?? [];
  const spelled = (v: string) => field.form === 'sort' ? [v] : c.spellings(field.chip, v);
  const found = all.map((v) => [fit(spelled(v), want), v] as const).filter(([n]) => n < 9).sort((a, b) => a[0] - b[0]);
  return found.length ? found.slice(0, most).map(([, v]) => v) : near(all, want, most);
}
function near(all: string[], typed: string, most: number): string[] {
  const max = typed.length > 3 ? 2 : 1;
  return all.map((v) => [edits(v.toLowerCase(), typed, max), v] as const).filter(([n]) => n <= max)
    .sort((a, b) => a[0] - b[0]).slice(0, most).map(([, v]) => v);
}

/** The values that `typed` names: one for a name, several for a wildcard, none for a wrong one. */
function chosen(c: Catalog, field: Field, typed: string): string[] | undefined {
  if (takesPackage(field)) {
    if (typed.includes('*')) return c.packages.filter((p) => wild(typed).test(p.name)).map((p) => p.name);
    const found = packageNamed(c, typed);
    return found ? [found.name] : [];
  }
  const all = c.choices(field.chip);
  if (!all) return undefined;
  if (typed.includes('*')) return all.filter((v) => c.spellings(field.chip, v).some((s) => wild(typed).test(s)));
  // as it is written before in any case: `pdftex` is the plain program, `pdfTeX` the engine with its LaTeX
  if (all.includes(typed)) return [typed];
  const want = wanted(typed);
  return all.filter((v) => c.spellings(field.chip, v).map(plain).includes(want)).slice(0, 1);
}

// ---------------------------------------------------------------------------------------------------- comparisons

interface Range { compare: Compare; from: string; to: string }
function rangeOf(value: string): Range {
  const m = /^(<=|>=|<|>)?(.*)$/.exec(value)!, between = m[1] ? null : /^(.*?)\.\.(.*)$/.exec(m[2]);
  if (between) return { compare: '..', from: between[1], to: between[2] };
  return { compare: (m[1] ?? '') as Compare, from: m[2], to: m[2] };
}
const ordered = (value: string) => /^[<>]|\.\./.test(value);

const UNITS: Record<string, number> = { '': 1, b: 1, k: 1e3, kb: 1e3, m: 1e6, mb: 1e6, g: 1e9, gb: 1e9 };
const SHAPE: Record<string, RegExp> = {
  release: /^\d{4}$/,
  date: /^\d{4}(?:-\d\d(?:-\d\d)?)?$/,
  count: /^\d+$/,
  size: /^\d+(?:\.\d+)?\s*(?:[kmg]b?|b)?$/i,
};
const NEEDS: Record<string, string> = {
  release: 'a year', date: 'a date as 2026-12-24', count: 'a number', size: 'a size as 10MB',
};

function amount(form: Form, v: string): number {
  if (form !== 'size') return Number(v);
  const [, n, unit] = /^([\d.]+)\s*(\D*)$/.exec(v)!;
  return Number(n) * UNITS[unit.toLowerCase()];
}
function holds<T extends number | string>(compare: Compare, x: T, from: T, to: T): boolean {
  switch (compare) {
    case '<': return x < from;
    case '<=': return x <= from;
    case '>': return x > from;
    case '>=': return x >= from;
    case '..': return x >= from && x <= to;
    default: return x === from;
  }
}

const WORDS_FOR: Record<Compare, [time: string, amount: string]> = {
  '': ['in', 'exactly'], '<': ['before', 'fewer than'], '<=': ['up to', 'at most'], '>': ['after', 'more than'],
  '>=': ['from', 'at least'], '..': ['from', 'from'],
};
/** A comparison in words, as in "options changed before 2021". */
function sentence(field: Field, value: string): string {
  const { compare, from, to } = rangeOf(value), timed = field.form === 'release' || field.form === 'date';
  if (field.name === 'usedby') {
    return `used by ${WORDS_FOR[compare][1]} ${from}${compare === '..' ? ` to ${to}` : ''} packages`;
  }
  const how = WORDS_FOR[compare][timed ? 0 : 1];
  const word = compare === '' && field.says?.endsWith(' in') ? '' : how;
  return [field.says, word, from, compare === '..' ? `to ${to}` : ''].filter(Boolean).join(' ');
}

// ---------------------------------------------------------------------------------------------------- meaning

/** What a term keeps, and the chips that say the same. */
interface Filter { test: Test; chips: Chip[] }
/** One way to match: words to rank by and what every hit passes. */
interface Branch { words: string; like: RegExp | null; tests: Filter[] }
interface Query {
  branches: Branch[];
  /** Every chip a term asks for, whatever its sign: what has to be loaded. */
  uses: Chip[];
  /** The top level as far as chips show it: those of one entry are alternatives. */
  shown: Chip[][];
  problems: Problem[];
  sort: string;
  /** Whether it looks into the long descriptions. */
  long: boolean;
  /** Whether the last term is still being typed. */
  open: boolean;
}

const MOST_BRANCHES = 32;
const never: Test = () => false;

function read(c: Catalog, text: string): Query {
  const { tree, problems } = parse(text), uses: Chip[] = [];
  let sort = '', long = false, open = false;
  const typing = (end: number) => end === text.length;

  const wrong = (node: { at: number; end: number }, message: string, better: string[] = []) => {
    if (typing(node.end)) open = true;
    else problems.push({ at: node.at, end: node.end, says: message, better });
  };
  const chipsTest = (chips: Chip[]): Test => {
    uses.push(...chips);
    const tests = chips.map(([k, v]) => c.keeps(k, v) ?? never);
    return (p) => tests.some((t) => t(p));
  };

  const years = (field: Field, range: Range): number[] => {
    const all = field.chip === 'new' ? c.releases.slice(1) : c.releases;
    const [from, to] = [Number(range.from), Number(range.to)];
    return all.filter((y) => holds(range.compare, y, from, to));
  };
  /** The year of the first release without the package. */
  const removal = (p: Package): number | null => {
    const newest = c.releases.length - 1;
    if (!p.present) return p.where === 2 ? c.releases[newest] : null;
    return p.present >> newest ? null : c.releases[32 - Math.clz32(p.present)];
  };
  const emptyNote = (node: { at: number; end: number }, field: Field, value: string) => {
    const having = c.releases.filter((y) => c.packages.some(c.keeps(field.chip, String(y)) ?? never));
    const said = `${sentence(field, value)}: none among the analyzed packages`;
    problems.push({
      at: node.at, end: node.end, note: true, better: having.map((y) => `${field.name}:${y}`),
      says: having.length ? `${said}. Some are known for` : said,
    });
  };

  const compared = (node: Node & { op: 'term' }): Filter | null => {
    const { field } = node, range = rangeOf(node.value), form = field.form === 'package' ? 'count' : field.form;
    const bad = [range.from, range.to].find((v) => !SHAPE[form].test(v));
    if (bad !== undefined) {
      wrong(node, `${field.name} needs ${NEEDS[form]}, not “${bad}”`);
      return null;
    }
    const exact = !ordered(node.value);
    if (field.chip === 'day') {
      if (exact) return { test: chipsTest([['day', range.from]]), chips: [['day', range.from]] };
      const test: Test = (p) => {
        if (p.day === null) return false;
        const day = new Date(p.day * 864e5).toISOString(), x = day.slice(0, range.from.length);
        if (range.compare !== '..') return holds(range.compare, x, range.from, range.to);
        return x >= range.from && day.slice(0, range.to.length) <= range.to;
      };
      return { test, chips: [] };
    }
    const [from, to] = [amount(form, range.from), amount(form, range.to)];
    if (field.name === 'gone') {
      const compare = range.compare || '<=';
      const test: Test = (p) => {
        const y = removal(p);
        return y !== null && holds(compare, y, from, to);
      };
      return { test, chips: exact ? [['gone', range.from]] : [] };
    }
    if (field.number) {
      const of = field.number;
      const test: Test = (p) => {
        const n = of(p);
        return n !== null && holds(range.compare, n, from, to);
      };
      return { test, chips: exact && field.chip === 'dated' ? [['dated', range.from]] : [] };
    }
    const chips = years(field, range).map((y): Chip => [field.chip, String(y)]);
    const test = chipsTest(chips);
    if (chips.every(([k, v]) => c.keeps(k, v) !== null) && !c.packages.some(test)) emptyNote(node, field, node.value);
    return { test, chips: exact ? [[field.chip, range.from]] : [] };
  };

  const meaning = (node: Node & { op: 'term' }): Filter | null => {
    const { field, value } = node;
    if (!value) {
      if (typing(node.end)) open = true;
      return null;
    }
    if (takesAmount(field, value)) return compared(node);
    if (field.form === 'sort') {
      if (SORTS.includes(value.replace(/^-/, ''))) sort = value;
      else wrong(node, `no order “${value}”`, candidates(c, field, value, 4).map((v) => `sort:${v}`));
      return null;
    }
    const kind = field.name === 'in' ? 'pkg' : field.chip;
    const chips: Chip[] = [];
    for (const one of value.split(',').filter(Boolean)) {
      const found = field.old ? undefined : chosen(c, field, one);
      if (found === undefined) chips.push([kind, one]);
      else if (found.length) chips.push(...found.map((v): Chip => [kind, v]));
      else {
        const what = takesPackage(field) ? 'package' : field.name;
        const short = text.slice(node.at, node.end).endsWith('::');
        const better = candidates(c, field, one, 3).map((v) => short ? `${v}::` : `${field.name}:${quoted(v)}`);
        wrong(node, `no ${what} “${one}”`, better);
        return null;
      }
    }
    return { test: chipsTest(chips), chips };
  };

  const meant = new Map<Node, Filter | null>();
  const term = (node: Node & { op: 'term' }) => {
    let t = meant.get(node);
    if (t === undefined) meant.set(node, t = meaning(node));
    return t;
  };
  const ranked = (node: Node): boolean => {
    switch (node.op) {
      case 'word': case 'phrase': case 'pattern': return true;
      case 'and': case 'or': return node.of.some(ranked);
      default: return false;
    }
  };
  const has = (p: Package, words: string) => c.text(p).includes(words);
  /** What a node keeps, or `null` when it restricts nothing. */
  const testOf = (node: Node): Test | null => {
    switch (node.op) {
      case 'term': return term(node)?.test ?? null;
      case 'word': {
        long = true;
        const low = node.word.toLowerCase();
        return (p) => has(p, low);
      }
      case 'phrase': long = true; return (p) => has(p, node.phrase);
      case 'pattern': return (p) => node.like.test(p.name) || p.files.some((f) => node.like.test(f));
      case 'not': {
        const of = testOf(node.of);
        return of && ((p) => !of(p));
      }
      case 'and': case 'or': {
        const of = node.of.map(testOf).filter((t) => t !== null);
        if (!of.length) return null;
        return node.op === 'and' ? (p) => of.every((t) => t(p)) : (p) => of.some((t) => t(p));
      }
    }
  };
  const blank = (): Branch => ({ words: '', like: null, tests: [] });
  const join = (a: Branch, b: Branch): Branch => ({
    words: [a.words, b.words].filter(Boolean).join(' '),
    like: a.like ?? b.like,
    tests: [...a.tests, ...b.tests],
  });
  const negated = ([k, v]: Chip): Chip => [k, `!${v}`];
  const chipsOf = (node: Node): Chip[] => {
    if (node.op === 'term') return term(node)?.chips ?? [];
    return node.op === 'not' && node.of.op === 'term' ? chipsOf(node.of).map(negated) : [];
  };
  const filtered = (node: Node): Filter[] => {
    const test = testOf(node);
    return test ? [{ test, chips: chipsOf(node) }] : [];
  };
  /** The alternatives of a node, each ranked by its own words. */
  const branches = (node: Node): Branch[] => {
    if (!ranked(node)) return [{ ...blank(), tests: filtered(node) }];
    switch (node.op) {
      case 'word': return [{ ...blank(), words: node.word }];
      case 'pattern': return [{ ...blank(), like: node.like }];
      case 'phrase': return [{ ...blank(), words: node.phrase, tests: filtered(node) }];
      case 'or': return node.of.flatMap(branches).slice(0, MOST_BRANCHES);
      case 'and': return node.of.map(branches).reduce(
        (all, next) => all.flatMap((a) => next.map((b) => join(a, b))).slice(0, MOST_BRANCHES),
        [blank()],
      );
      default: return [{ ...blank(), tests: filtered(node) }];
    }
  };

  const all = branches(tree);
  const top = tree.op === 'and' ? tree.of : [tree];
  const shown = top.flatMap((node) => {
    const of = node.op === 'not' ? [node.of] : node.op === 'or' ? node.of : [node];
    const terms = of.filter((n) => n.op === 'term');
    if (terms.length !== of.length) return [];
    const chips = terms.flatMap(chipsOf);
    return chips.length ? [node.op === 'not' ? chips.map(negated) : chips] : [];
  });
  return { branches: all, uses, shown, problems, sort, long, open };
}

// ---------------------------------------------------------------------------------------------------- the box

const quoted = (v: string) => /[\s()]/.test(v) ? `"${v}"` : v;
const fieldFor = (chip: string) => FIELDS.find((f) => f.chip === (chip === 'pkg' ? 'in' : chip));
/** The text of a chip, empty for one that no term says. */
function written([kind, value]: Chip): string {
  const not = value[0] === '!', field = fieldFor(kind);
  return field ? `${not ? '-' : ''}${field.name}:${quoted(not ? value.slice(1) : value)}` : '';
}

/** The text of chips of an old address: alternatives of one group in one term or one bracket. */
function writtenAll(chips: Chip[], rest: string, group: (kind: string) => string): string {
  if (!chips.some(written)) return rest;
  const after = rest && parse(rest).tree.op === 'or' ? `(${rest})` : rest;
  const said = chips.filter(written);
  const no = said.filter((c) => c[1][0] === '!'), yes = said.filter((c) => c[1][0] !== '!');
  const groups = [...Map.groupBy(yes, (c) => group(c[0])).values()].map((l) => {
    const fields = [...Map.groupBy(l, (c) => c[0]).values()]
      .map((same) => `${written([same[0][0], ''])}${same.map((c) => quoted(c[1])).join(',')}`);
    return fields.length > 1 ? `(${fields.join(' or ')})` : fields[0];
  });
  return [...groups, ...no.map(written), after].filter(Boolean).join(' ');
}

/** The text after a chip below the box was pressed: on, it joins its group; off, it leaves it. */
function toggled(text: string, chips: Chip[], on: boolean, group: (kind: string) => string): string {
  let out = text;
  for (const [kind, value] of chips) out = on ? added(out, [kind, value], group) : removed(out, [kind, value]);
  return out.replace(/\s+/g, ' ').replace(/^ | $/g, '');
}
interface Written { at: number; end: number; field: Field; values: string[]; not: boolean }
function terms(text: string): Written[] {
  const tokens = lex(text);
  return tokens.flatMap((t, i) => {
    const value = tokens[i + 1], field = t.kind === 'field' ? fieldOf(t.text.slice(0, -1)) : undefined;
    if (!field || value?.kind !== 'value') return [];
    const not = tokens[i - 1]?.kind === 'not';
    return [{ at: not ? tokens[i - 1].at : t.at, end: value.end, field, values: unquoted(value.text).split(','), not }];
  });
}
const sameField = (w: Written, kind: string) => w.field === (kind === 'pkg' ? byName.get('in') : fieldFor(kind));
function removed(text: string, [kind, value]: Chip): string {
  const not = value[0] === '!', want = wanted(not ? value.slice(1) : value);
  const same = (w: Written) => sameField(w, kind) && w.not === not && w.values.some((v) => wanted(v) === want);
  const found = terms(text).find(same);
  if (!found) return text;
  const left = found.values.filter((v) => wanted(v) !== want);
  const now = left.length ? `${not ? '-' : ''}${found.field.name}:${left.map(quoted).join(',')}` : '';
  let [before, after] = [text.slice(0, found.at), text.slice(found.end)];
  if (!now) {
    const joined = /(?:^|\s+)or\s*$/i.exec(before) ?? null, next = /^\s*or(?:\s+|$)/i.exec(after);
    if (joined) before = before.slice(0, joined.index);
    else if (next) after = after.slice(next[0].length);
  }
  return `${before}${now}${after}`.replace(/\(\s*([^\s()]+)\s*\)/g, '$1').replace(/\(\s*\)/g, '');
}
function added(text: string, [kind, value]: Chip, group: (kind: string) => string): string {
  const one = written([kind, value]), mates = terms(text).filter((w) => !w.not && group(w.field.chip) === group(kind));
  const mate = value[0] === '!' ? undefined : mates.at(-1);
  if (!mate) return `${parse(text).tree.op === 'or' ? `(${text})` : text} ${one}`;
  if (sameField(mate, kind)) return `${text.slice(0, mate.end)},${quoted(value)}${text.slice(mate.end)}`;
  const either = `${text.slice(mate.at, mate.end)} or ${one}`;
  const opened = /\($|\bor\s+$/i.test(text.slice(0, mate.at).trimEnd());
  const bracketed = opened || /^\s*(?:\)|or\b)/i.test(text.slice(mate.end));
  return `${text.slice(0, mate.at)}${bracketed ? either : `(${either})`}${text.slice(mate.end)}`;
}

/** The text without its `sort:` terms, for an order chosen at a column. */
const unsorted = (text: string) => terms(text).filter((w) => w.field.name === 'sort').reverse()
  .reduce((out, w) => `${out.slice(0, w.at).trimEnd()}${out.slice(w.end)}`.trimStart(), text);

interface Span { text: string; look: string; chip?: Chip; why?: string }
/**
 * The text in pieces that cover it exactly, for the coloured layer: `bad` the problems, `caret` where one types.
 * A finished field term is one piece, drawn as a chip, unless the caret is in it.
 */
function spans(text: string, caret: number, bad: Problem[] = []): Span[] {
  const tokens = lex(text), pairs = brackets(tokens), out: Span[] = [];
  const why = (at: number, end: number) => bad.find((b) => !b.note && at < b.end && end > b.at)?.says;
  const bracket = (t: Token) => t.kind === 'open' || t.kind === 'close';
  const near = tokens.findIndex((t) => bracket(t) && (caret === t.at || caret === t.end));
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i], value = tokens[i + 1];
    const field = t.kind === 'field' ? fieldOf(t.text.slice(0, -1)) : undefined;
    const end = field && value?.kind === 'value' ? value.end : t.end;
    const finished = value?.kind === 'value' && !(caret > t.at && caret <= end) && !why(t.at, end);
    if (field && field.form !== 'name' && finished) {
      const v = unquoted(value.text).split(',')[0];
      const pkg = field.name === 'in' && !SHAPE.release.test(v) && !ordered(v);
      const chip: Chip = [pkg ? 'pkg' : field.chip || field.name, v];
      out.push({ text: text.slice(t.at, end), look: 'chip', chip });
      i++;
      continue;
    }
    let look: string = t.kind;
    const lone = (t.kind === 'open' || t.kind === 'close') && !pairs.has(i);
    if (t.kind === 'word' && /^[A-Za-z]{2,}:/.test(t.text) && !fieldOf(t.text.split(':')[0])) look = 'unknown';
    if (near >= 0 && (i === near || i === pairs.get(near))) look += ' tl-p-match';
    const said = why(t.at, t.end) ?? (lone ? 'a bracket without its partner' : undefined);
    out.push({ text: t.text, look, why: said });
  }
  return out;
}
function brackets(tokens: Token[]): Map<number, number> {
  const open: number[] = [], out = new Map<number, number>();
  tokens.forEach((t, i) => {
    if (t.kind === 'open') open.push(i);
    else if (t.kind === 'close' && open.length) {
      const from = open.pop()!;
      out.set(from, i).set(i, from);
    }
  });
  return out;
}

// ---------------------------------------------------------------------------------------------------- completion

/** `from`, where it replaces more than the word at the caret. */
interface Item { put: string; label: string; about: string; count?: number | null; chip?: Chip; from?: number }
interface Completion { from: number; to: number; items: Item[]; pick: boolean }
interface Source {
  catalog: Catalog;
  /** The packages that the rest of the query keeps. */
  hits(rest: string): Package[];
  /** Command names, of one package or of all, the most used first. */
  names(start: string, within?: string): Promise<string[]>;
  /** Filters that plain words name. */
  offers(words: string): Chip[];
  text(chip: Chip): string;
  label(name: string): string;
}

const MOST_ITEMS = 12;
type Count = (test: Test | null) => number | null;
const item = (put: string, label: string, about = '', more: Partial<Item> = {}): Item =>
  ({ put, label, about, ...more });

async function complete(s: Source, text: string, caret: number): Promise<Completion> {
  const tokens = lex(text), at = tokens.findIndex((t) => t.kind !== 'space' && caret > t.at && caret <= t.end);
  const token = tokens[at], before = tokens[at - 1];
  const fieldToken = token?.kind === 'field' && caret === token.end ? token
    : token?.kind === 'value' ? before : undefined;
  if (fieldToken) {
    const field = fieldOf(fieldToken.text.slice(0, -1))!;
    const value = token.kind === 'value' ? token : { at: caret, end: caret, text: '' };
    return values(s, text, field, fieldToken.at, value, caret);
  }
  const typable: TokenKind[] = ['word', 'command', 'or', 'and', 'not'];
  const typed = token && typable.includes(token.kind)
    ? token : undefined;
  const from = typed?.at ?? caret, to = typed?.end ?? caret, start = text.slice(from, caret);
  const scope = scopeOf(tokens, from);
  const items: Item[] = [];
  const space = to === text.length ? ' ' : '';
  const backslash = start.startsWith('\\');
  if (backslash || scope) {
    const names = await s.names(start.replace(/^\\/, ''), scope);
    const low = start.replace(/^\\/, '').toLowerCase();
    const bare = (n: string) => n.replace(/^(?:\\|env:|fn:|key:\/?)/, ''), want = start.replace(/^\\/, '');
    const found = names.filter((n) => bare(n).toLowerCase().startsWith(low) && (!backslash || n[0] === '\\'))
      .sort((a, b) => Number(/[@_]/.test(a)) - Number(/[@_]/.test(b))
        || self.satexCase(bare(a), want) - self.satexCase(bare(b), want));
    const about = scope ? `of ${scope}` : 'command';
    items.push(...found.slice(0, MOST_ITEMS).map((n) => item(n + space, s.label(n), about)));
  }
  const before_ = text.slice(0, from).trimEnd();
  if (!backslash && !scope) {
    const low = start.toLowerCase();
    if (before_ && !/(?:\bor|\bnot|\()$/i.test(before_)) {
      if ('or'.startsWith(low)) items.push(item('or ', 'or', 'either side'));
    }
    if (low && 'not'.startsWith(low)) items.push(item('not ', 'not', 'without the next term'));
    const spellings = (f: Field) => [f.name, ...Object.keys(ALIAS).filter((a) => ALIAS[a] === f.name)];
    const fields = FIELDS.filter((f) => !f.old && spellings(f).some((n) => n.startsWith(low)));
    items.push(...fields.slice(0, low ? 6 : FIELDS.length).map((f) => item(`${f.name}:`, `${f.name}:`, f.about)));
    if (low) {
      const offered = s.offers(start).slice(0, 4);
      const named = tokens[at - 1]?.kind === 'space' && tokens[at - 2]?.kind === 'word' ? tokens[at - 2] : undefined;
      const field = named && fieldOf(named.text);
      // `topic table`: the filter takes the place of both words
      const both = ([kind]: Chip) => field && (field.chip || field.name) === kind ? { from: named.at } : {};
      items.push(...offered.map((c) => item(written(c) + space, written(c), s.text(c), { chip: c, ...both(c) })));
    }
    if (low.length > 1) {
      const packages = candidates(s.catalog, byName.get('loads')!, start, 5)
        .filter((n) => n.toLowerCase().startsWith(low));
      items.push(...packages.map((n) => item(n + space, n, 'package')));
    }
  }
  return { from, to, items, pick: false };
}
/** The package whose names are asked for at `from`: `pgf::` right before it, or an `in:pgf` of the query. */
function scopeOf(tokens: Token[], from: number): string | undefined {
  const glued = tokens.find((t) => t.kind === 'scope' && t.end === from);
  if (glued) return glued.text.slice(0, -2);
  const at = tokens.findIndex((t, i) =>
    t.kind === 'field' && fieldOf(t.text.slice(0, -1))?.name === 'in' && tokens[i + 1]?.kind === 'value');
  const value = at < 0 ? '' : tokens[at + 1].text;
  return value && !/^[<>\d]|[,*.]{2}|,/.test(value) && tokens[at + 1].end < from ? value : undefined;
}
interface Value { at: number; end: number; text: string }
async function values(s: Source, text: string, field: Field, start: number, token: Value, caret: number):
  Promise<Completion> {
  const all = text.slice(token.at, caret), comma = all.lastIndexOf(',') + 1;
  const operator = /^(?:<=|>=|<|>)?/.exec(all.slice(comma))![0];
  const from = token.at + comma + operator.length, typed = text.slice(from, caret).replace(/^"/, '');
  const space = token.end === text.length ? ' ' : '';
  const done = (items: Item[], pick: boolean): Completion => ({ from, to: token.end, items, pick });
  if (field.form === 'name') {
    const names = await s.names(typed);
    const prefix = field.name === 'cmd' ? '\\' : `${field.name}:`;
    const want = prefix + typed, low = want.toLowerCase();
    const found = names.filter((n) => n.toLowerCase().startsWith(low))
      .sort((a, b) => self.satexCase(a, want) - self.satexCase(b, want));
    return done(found.slice(0, MOST_ITEMS).map((n) => item(n.slice(prefix.length) + space, s.label(n))), false);
  }
  const rest = `${text.slice(0, start).replace(/(?:-|\bnot\s+)$/i, '')}${text.slice(token.end)}`;
  const base = s.hits(rest), count: Count = (test) => test && base.filter(test).length;
  const year = /^\d+$/.test(typed);
  if (takesPackage(field) ? operator || year : takesAmount(field, typed)) {
    return done(amounts(s, field, operator, typed, space, count), false);
  }
  const found = candidates(s.catalog, field, typed, 40);
  const kind = field.name === 'in' ? 'pkg' : field.chip;
  const items = found.slice(0, MOST_ITEMS).map((v) => {
    const chip: Chip = [kind, v];
    const label = field.form === 'sort' ? v : s.text(chip);
    const about = label.toLowerCase() === v.toLowerCase() ? '' : label;
    return item(quoted(v) + space, v, about, field.form === 'sort' ? {} : {
      count: count(s.catalog.keeps(kind, v)), chip,
    });
  });
  const exact = found.some((v) => wanted(v) === wanted(typed));
  const none = (i: Item) => Number(i.count === 0);
  return done(items.filter((i) => !none(i) || exact || typed).sort((a, b) => none(a) - none(b)), !!typed && !exact);
}
function amounts(s: Source, field: Field, operator: string, typed: string, space: string, count: Count): Item[] {
  const sample = field.form === 'release' ? [...s.catalog.releases].reverse().map(String)
    : field.form === 'size' ? ['100kB', '1MB', '10MB', '100MB']
    : field.form === 'date' ? ['2026-12', '2026']
    : ['10', '100', '1000', '0'];
  const usual = field.form === 'release' || field.form === 'date' ? ['', '>=', '<'] : ['>', '<'];
  const offered = (operator ? [''] : usual).flatMap((op) => sample.slice(0, op ? 3 : MOST_ITEMS).map((v) => [op, v]));
  return offered.filter(([, v]) => v.startsWith(typed)).slice(0, MOST_ITEMS).map(([op, v]) => {
    const value = `${operator || op}${v}`;
    const tests = read(s.catalog, `${field.name}:${value} `).branches[0]?.tests ?? [];
    const test: Test | null = tests.length ? (p) => tests.every((t) => t.test(p)) : null;
    return item(`${op}${v}${space}`, value, sentence(field, value), { count: count(test) });
  });
}

// ---------------------------------------------------------------------------------------------------- help

/** Questions people ask, each a query that answers it. */
const EXAMPLES: [asks: string, query: string][] = [
  ['Which packages define \\includegraphics?', '\\includegraphics'],
  ['What is \\toprule of booktabs?', 'booktabs::\\toprule'],
  ['What draws trees, but not for beamer?', 'draw trees -beamer'],
  ['Which text says these words in a row?', '"commutative diagram"'],
  ['Which names begin with tikz?', 'tikz*'],
  [
    'Which classes load with a Unicode engine and are clean?',
    'kind:class (engine:lualatex or engine:xelatex) -has:findings',
  ],
  ['What is new for graphics?', 'topic:graphics new:>=2024'],
  ['Which much used packages are not yet tagging compatible?', 'usedby:>20 -tagging:compatible'],
  ['What replaces an old package?', 'has:replacement sort:-usedby'],
  ['Whose options changed in 2025 or later?', 'options:>=2025'],
  ['Which fonts are large?', 'kind:font size:>10MB'],
  ['Which names match a regular expression?', '/^\\\\pgfmath.*set/'],
];
const listed = () => FIELDS.filter((f) => !f.old);

// ---------------------------------------------------------------------------------------------------- the page

interface BoxParts {
  input: HTMLInputElement;
  paint: HTMLElement;
  removes: HTMLElement;
  list: HTMLElement;
  wrong: HTMLElement;
  help: HTMLDialogElement;
}
interface BoxHost {
  hue(chip: Chip): string;
  escape(text: string): string;
  complete(text: string, caret: number, asked: number): void;
  count(queries: string[]): void;
}

/** The search box: its colours and chips, the list of completions, the problems and the help. */
function attach({ input, paint, removes, list, wrong, help }: BoxParts, host: BoxHost) {
  const esc = (s: string) => host.escape(s);
  let problems: Problem[] = [], offered: Completion | null = null, active = -1, asked = 0, composing = false;

  const draw = () => {
    const caret = document.activeElement === input ? input.selectionStart ?? -1 : -1;
    const parts = composing ? [] : spans(input.value, caret, problems);
    let at = 0;
    paint.innerHTML = parts.map((s) => {
      const from = at;
      at += s.text.length;
      const look = s.chip ? `tl-p-chip ${host.hue(s.chip)}` : `tl-p-${s.look}${s.why ? ' tl-p-bad' : ''}`;
      return `<span class="${look}" data-from="${from}" data-to="${at}">${esc(s.text)}</span>`;
    }).join('');
    input.classList.toggle('tl-painted', !composing);
    place();
  };
  const place = () => {
    paint.scrollLeft = input.scrollLeft;
    removes.innerHTML = [...paint.querySelectorAll<HTMLElement>('.tl-p-chip')].map((s) => {
      const x = s.offsetLeft + s.offsetWidth - paint.scrollLeft;
      if (x < 0 || x > paint.clientWidth) return '';
      const at = `data-from="${s.dataset.from}" data-to="${s.dataset.to}"`;
      const label = `aria-label="remove ${esc(s.textContent!)}"`;
      return `<button type="button" tabindex="-1" style="left:${x}px" ${at} ${label}>×</button>`;
    }).join('');
  };
  /** Replaces a part of the text as typing does, so that undo takes it back. */
  const replace = (from: number, to: number, put: string) => {
    input.focus({ preventScroll: true });
    input.setSelectionRange(from, to);
    if (document.execCommand(put ? 'insertText' : 'delete', false, put)) return;
    input.setRangeText(put, from, to, 'end');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  };

  const hide = () => {
    offered = null;
    active = -1;
    list.hidden = true;
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
  };
  /** Hides the list, and drops the answer that is still on its way. */
  const close = () => {
    asked++;
    hide();
  };
  const mark = () => {
    for (const [i, li] of [...list.children].entries()) li.setAttribute('aria-selected', String(i === active));
    const on = list.children[active] as HTMLElement | undefined;
    if (on) input.setAttribute('aria-activedescendant', on.id);
    else input.removeAttribute('aria-activedescendant');
    on?.scrollIntoView({ block: 'nearest' });
  };
  let explicit = false;
  /** Asks for completions; `wanted` when the reader asked for them himself. */
  const ask = (wanted = false) => {
    explicit = wanted;
    host.complete(input.value, input.selectionStart ?? input.value.length, ++asked);
  };
  const show = (c: Completion, of: number) => {
    if (of !== asked || document.activeElement !== input) return;
    const typed = c.from < (input.selectionStart ?? 0) || input.value[c.from - 1] === ':';
    if (!c.items.length || !(typed || explicit)) {
      hide();
      return;
    }
    offered = c;
    active = c.pick ? 0 : -1;
    list.innerHTML = c.items.map(row).join('');
    list.hidden = false;
    input.setAttribute('aria-expanded', 'true');
    mark();
  };
  const row = (i: Item, n: number) => {
    const count = i.count === undefined || i.count === null ? '' : `<small>${i.count.toLocaleString('en')}</small>`;
    const look = i.chip ? host.hue(i.chip) : '';
    return `<li role="option" id="tl-item-${n}" data-n="${n}"><b class="${look}">${esc(i.label)}</b>`
      + `<span>${esc(i.about)}</span>${count}</li>`;
  };
  const take = (n: number) => {
    const c = offered, chosen = c?.items[n];
    if (!c || !chosen) return;
    close();
    replace(chosen.from ?? c.from, c.to, chosen.put);
  };

  /** Whether the key was one of the box's own. */
  const key = (e: KeyboardEvent): boolean => {
    if (e.isComposing) return false;
    if (e.key === ' ' && e.ctrlKey) {
      ask(true);
      return true;
    }
    if (offered) {
      const n = offered.items.length;
      if (e.key === 'ArrowDown') active = (active + 1) % n;
      else if (e.key === 'ArrowUp') active = active <= 0 ? n - 1 : active - 1;
      else if (e.key === 'Enter' && active >= 0) take(active);
      else if (e.key === 'Tab' && !e.shiftKey) take(Math.max(active, 0));
      else if (e.key === 'Escape') close();
      else {
        if (e.key === 'Enter') close();
        return false;
      }
      mark();
      return true;
    }
    return e.key === 'Backspace' && selectChip();
  };
  /** Backspace behind a chip selects it first; the next one deletes it. */
  const selectChip = (): boolean => {
    const at = input.selectionStart ?? 0;
    if (at !== input.selectionEnd) return false;
    const chip = [...paint.querySelectorAll<HTMLElement>('.tl-p-chip')]
      .find((s) => at > Number(s.dataset.to) && !input.value.slice(Number(s.dataset.to), at).trim());
    if (chip) input.setSelectionRange(Number(chip.dataset.from), at, 'backward');
    return !!chip;
  };

  input.addEventListener('input', () => {
    problems = [];
    wrong.hidden = true;
    draw();
    if (!composing) ask();
  });
  input.addEventListener('keydown', (e) => {
    if (!key(e)) return;
    e.preventDefault();
    e.stopPropagation();
  });
  input.addEventListener('compositionstart', () => { composing = true; close(); draw(); });
  input.addEventListener('compositionend', () => { composing = false; draw(); ask(); });
  input.addEventListener('scroll', place);
  input.addEventListener('blur', () => { close(); draw(); });
  let caret = -1;
  document.addEventListener('selectionchange', () => {
    if (document.activeElement !== input || input.selectionStart === caret) return;
    caret = input.selectionStart ?? -1;
    if (offered && (caret < offered.from || caret > offered.to)) hide();
    draw();
  });
  list.addEventListener('pointerdown', (e) => e.preventDefault());
  list.addEventListener('click', (e) => {
    const row = (e.target as Element).closest<HTMLElement>('[data-n]');
    if (row) take(Number(row.dataset.n));
  });
  removes.addEventListener('pointerdown', (e) => e.preventDefault());
  removes.addEventListener('click', (e) => {
    const b = (e.target as Element).closest('button');
    if (!b) return;
    const from = Number(b.dataset.from), to = Number(b.dataset.to), after = input.value.slice(to);
    const start = after.trim() ? from : input.value.slice(0, from).trimEnd().length;
    replace(start, to + after.length - after.trimStart().length, '');
    close();
  });

  const say = (all: Problem[]) => {
    problems = all;
    wrong.innerHTML = all.map((p) => {
      const button = (b: string) =>
        `<button type="button" data-from="${p.at}" data-to="${p.end}" data-put="${esc(b)}">${esc(b)}</button>`;
      const better = p.better.map(button);
      const rest = better.length ? `${p.note ? ':' : ' →'} ${better.join(' ')}` : '';
      return `<span class="${p.note ? 'tl-note' : 'tl-problem'}">${esc(p.says)}${rest}</span>`;
    }).join('');
    wrong.hidden = !all.length;
    draw();
  };
  wrong.addEventListener('click', (e) => {
    const b = (e.target as Element).closest<HTMLElement>('[data-put]');
    if (!b) return;
    replace(Number(b.dataset.from), Number(b.dataset.to), b.dataset.put!);
    close();
  });


  const tried = (q: string) => `<button type="button" data-try="${esc(q)}">${esc(q)}</button>`;
  const example = ([asks, q]: [string, string]) =>
    `<li><span>${esc(asks)}</span>${tried(q)}<small data-count="${esc(q)}"></small></li>`;
  help.querySelector('.tl-examples')!.innerHTML = EXAMPLES.map(example).join('');
  help.querySelector('dl')!.innerHTML = listed().map((f) =>
    `<div><dt>${esc(f.name)}:</dt><dd>${esc(f.about)}${tried(f.example)}</dd></div>`
  ).join('');
  help.addEventListener('click', (e) => {
    const t = e.target as HTMLElement, b = t.closest<HTMLElement>('[data-try]');
    if (b) {
      help.close();
      replace(0, input.value.length, `${b.dataset.try!} `);
      close();
    } else if (t === help || t.closest('[data-shut]')) help.close();
  });
  const open = () => {
    close();
    help.showModal();
    host.count(EXAMPLES.map(([, q]) => q));
  };
  const counted = (counts: [query: string, hits: string][]) => {
    for (const [query, hits] of counts) {
      const at = help.querySelector(`[data-count="${CSS.escape(query)}"]`);
      if (at) at.textContent = hits;
    }
  };

  return { draw, say, show, close, open, counted };
}

const api = {
  FIELDS, EXAMPLES, listed, lex, parse, read, written, writtenAll, toggled, unsorted, spans, complete, attach, edits, stem,
};
type Api = typeof api;
declare global {
  var satexQuery: Api;
  namespace satexQueryTypes {
    type Catalog_ = Catalog; type Query__ = Query; type Branch_ = Branch; type Problem_ = Problem;
    type Completion_ = Completion; type Source_ = Source; type Span_ = Span; type Box_ = ReturnType<typeof attach>;
  }
}
self.satexQuery = api;
