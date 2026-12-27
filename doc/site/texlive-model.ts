// The feature model of a package on the Database page: its options and keys as of a release, the rules between them,
// and what changed from release to release. The data are the rows of `satex query feature-model`.
export {};

/** One option, key or value. Without `effects` its effects are known exactly. */
interface Row {
  feature: string;
  parent?: string;
  kind?: string;
  type?: string;
  default?: string;
  choices?: string[];
  implies?: string[];
  applies?: string[];
  sets?: string[];
  loads?: string[];
  passes?: string[];
  governs?: string[];
  errors?: string[];
  overrides?: string[];
  group?: string[];
  excludes?: string[];
  may_exclude?: string[];
  initial?: boolean;
  usage?: string;
  may?: boolean;
  effects?: 'may' | 'unknown' | 'none';
  /** where it is defined, below `texmf-dist/` */
  path?: string;
  line?: number;
}
/** What changed in `year`, compared with the release `since`: `changed` `{feature: {field: [before, after]}}`. */
interface Step {
  year: string;
  since: string;
  added: string[];
  removed: string[];
  changed: Record<string, Record<string, [unknown, unknown]>>;
}
/** A file's models: each once, `in` the place of a release's among them, `open` why a release has none, `steps` the
    newest first. `use`: the preamble that loads a file which extends a package, and the name it has there. */
interface History {
  models: Row[][];
  in: Record<string, number>;
  open: Record<string, string>;
  steps: Step[];
  use?: [preamble: string, name: string];
}
type Models = Record<string, History>;

const esc = (s: unknown) => self.satexEsc(s);
const count = (n: number, one: string) => `${n.toLocaleString('en-US')} ${one}${n === 1 ? '' : 's'}`;
const last = (feature: string) => feature.slice(feature.lastIndexOf('/') + 1);

/** The fields that [`Step`] compares, in words. */
const FIELD: Record<string, string> = {
  implies: 'switches on',
  applies: 'gives',
  passes: 'passes on',
  excludes: 'cannot be used with',
  initial: 'on by itself',
  usage: 'when it may be set',
};
const written = (value: unknown) => Array.isArray(value) ? value.join(', ') : value == null ? '' : String(value);

/** The options and keys, without their values and the families above them. */
const options = (rows: Row[]) => rows.filter((row) => row.kind !== 'choice' && row.kind !== 'group');

const SHOWN = 4;
const anchor = (feature: string) => `f:${feature}`;
/** The address of a feature on this page. */
type Link = (feature: string) => string;

const feature_ = (name: string, link: Link) =>
  `<a href="${esc(link(name))}" data-feature="${esc(name)}"><code>${esc(last(name))}</code></a>`;
/** `parts` as a list, the end of a long one folded. */
function listed(parts: string[]): string {
  if (parts.length <= SHOWN + 1) return parts.join(', ');
  const rest = parts.slice(SHOWN);
  return `${parts.slice(0, SHOWN).join(', ')} <details><summary>and ${rest.length} more</summary> ${rest.join(', ')}</details>`;
}

type Words = Partial<Record<keyof Row, string>>;
/** The rules by their field: those a reader acts on, then what an option does inside. */
const RULES: Words = {
  excludes: 'does not work with',
  may_exclude: 'may not work with',
  implies: 'switches on',
  applies: 'gives',
  loads: 'loads',
  passes: 'passes on',
  errors: 'raises',
};
const INSIDE: Words = { sets: 'sets', governs: 'changes the commands' };
const FEATURES = new Set<keyof Row>(['excludes', 'may_exclude', 'implies']);

function said(row: Row, words: Words, link: Link): string[] {
  const value = (field: keyof Row, v: string) => FEATURES.has(field) ? feature_(v, link) : `<code>${esc(v)}</code>`;
  const values = (field: keyof Row) => (row[field] ?? []) as string[];
  return (Object.keys(words) as (keyof Row)[]).filter((field) => values(field).length)
    .map((field) => `${words[field]} ${listed(values(field).map((v) => value(field, v)))}`);
}

const UNSURE: Partial<Record<string, string>> = {
  may: 'SaTeX had to guess some values, so these rules may not always hold',
  unknown: 'SaTeX could not follow what it does',
};

/** TeX Live's own copy of a file, at a line. It is today's: an old release may have had other lines. */
const source = (row: Row) => `https://tug.org/svn/texlive/trunk/Master/texmf-dist/${row.path}?view=markup#l${row.line}`;
const place = (row: Row) =>
  row.path && row.line
    ? `defined in <a href="${esc(source(row))}" target="_blank" rel="noopener">${esc(last(row.path))}, line ${row.line}</a>`
    : '';

/** What an option does inside, why that is not sure, and where it is defined. */
function about(row: Row, link: Link): string {
  const parts = [...said(row, INSIDE, link), UNSURE[row.effects ?? ''] ?? '', place(row)];
  return parts.filter(Boolean).map((part) => `<li>${part}</li>`).join('');
}

/** What a filter of the options looks for. */
const traits = (row: Row, fresh: Set<string>) =>
  [
    Object.keys(RULES).some((k) => (row[k as keyof Row] as string[] | undefined)?.length) ? 'rules' : '',
    UNSURE[row.effects ?? ''] ? 'unsure' : '',
    fresh.has(row.feature) ? 'fresh' : '',
    `type-${row.type}`,
  ].filter(Boolean).join(' ');

/** Options shown together: those of which one counts, or all others of one sort. */
interface Block { id: string; sort: 'choice' | 'switch' | 'value'; rows: Row[] }
interface Family { name: string; blocks: Block[] }

const TITLES = { choice: 'Choose one', switch: 'Switches', value: 'Values' };
const SWITCHES = new Set(['flag', 'bool', 'style']);

/** The options with one parent. An option of several groups stands in the largest. */
function blocksOf(rows: Row[], id: string): Block[] {
  const groups = Map.groupBy(rows.flatMap((row) => (row.group ?? []).map((set) => ({ set, row }))), (of) => of.set);
  const taken = new Set<Row>(), blocks: Omit<Block, 'id'>[] = [];
  for (const of of [...groups.values()].sort((a, b) => b.length - a.length)) {
    const free = of.map((o) => o.row).filter((row) => !taken.has(row));
    if (free.length < 2) continue;
    free.forEach((row) => taken.add(row));
    blocks.push({ sort: 'choice', rows: free });
  }
  const others = Map.groupBy(rows.filter((row) => !taken.has(row)), (row) => SWITCHES.has(row.type ?? '') ? 'switch' : 'value');
  for (const sort of ['switch', 'value'] as const) {
    if (others.has(sort)) blocks.push({ sort, rows: others.get(sort)! });
  }
  return blocks.map((block, i) => ({ ...block, id: `${id}-${i}` }));
}

const familiesOf = (rows: Row[]): Family[] =>
  [...Map.groupBy(options(rows), (row) => row.parent ?? '')].map(([name, of], i) => ({ name, blocks: blocksOf(of, `b${i}`) }));

/** What the entries of one model share. */
interface Shown { fresh: Set<string>; link: Link }

const button = (row: Row, value = '', mark = '') =>
  `<button type="button" class="tl-opt" data-give="${esc(row.feature)}"${value ? ` data-value="${esc(value)}"` : ''} aria-pressed="false">${
    esc(value || (last(row.feature) === '*' ? 'any other' : last(row.feature)))
  }${mark ? ` <small>${mark}</small>` : ''}</button>`;
const entry = (row: Row, { fresh }: Shown) =>
  `<li class="tl-cmd" id="${esc(anchor(row.feature))}" data-name="${esc(row.feature.toLowerCase())}" data-is="${esc(traits(row, fresh))}">`;

/** What stands after the name of an option for its value. */
function shapeOf(row: Row): string {
  if (row.choices?.length) return ` = ${row.choices.map((value) => button(row, value)).join(' ')}`;
  if (row.type !== 'value') return '';
  return ` = <input data-of="${esc(row.feature)}" placeholder="${esc(row.default ?? 'value')}" aria-label="value of ${esc(last(row.feature))}">`;
}

/** An option in one line, with what it does inside behind a fold. */
function line(row: Row, shown: Shown): string {
  const marks = [
    row.initial ? 'default' : '',
    row.default && !SWITCHES.has(row.type ?? '') ? `${row.default} if you give no value` : '',
    row.usage === 'load' ? 'only while loading' : '',
    row.may ? 'not always there' : '',
  ].filter(Boolean).map((text) => `<span class="tl-tag">${esc(text)}</span>`);
  const more = about(row, shown.link);
  return `${entry(row, shown)}${button(row)}${shapeOf(row)} ${marks.join(' ')} ${said(row, RULES, shown.link).join(' · ')}${
    more ? ` <details><summary>what it sets</summary><ul>${more}</ul></details>` : ''
  }</li>`;
}

const COMMON = 4; // letters at the start of names that make them kin
/** The members of a long choice by what their names have in common: `a0paper` and `a4paper`, `ansiapaper` and
    `ansibpaper`. Those that share nothing come last. */
function kin(rows: Row[]): Row[][] {
  const names = rows.map((row) => last(row.feature));
  const stem = (name: string) => {
    if (/^\D+\d/.test(name)) return name.replace(/\d+/, '#');
    const start = name.slice(0, COMMON);
    return names.filter((n) => n.startsWith(start) && !/\d/.test(n)).length > 2 ? start : '';
  };
  const sets = [...Map.groupBy(rows, (row) => stem(last(row.feature)))];
  const alone = ([name, of]: [string, Row[]]) => !name || of.length === 1;
  return [...sets.filter((set) => !alone(set)).map(([, of]) => of), sets.filter(alone).flatMap(([, of]) => of)].filter((of) => of.length);
}

const MANY = 24; // members of a choice that are shown at once
/** Options of which one counts, as chips. */
function chips(rows: Row[], shown: Shown): string {
  const chip = (row: Row) => {
    const error = row.errors?.length ? `<small class="tl-error" tabindex="0">raises an error<span role="tooltip">${esc(row.errors[0])}</span></small>` : '';
    return `${entry(row, shown)}${button(row, '', row.initial ? 'default' : '')}${error}</li>`;
  };
  const list = (of: Row[]) => `<ul class="tl-members">${of.map(chip).join('')}</ul>`;
  const about_ = '<div class="tl-about"></div>';
  if (rows.length <= MANY) return `${list(rows)}${about_}`;
  const all = `<button type="button" class="button ghost small" data-all>show all ${rows.length}</button>`;
  return `<div class="tl-tall">${kin(rows).map(list).join('')}</div>${all}${about_}`;
}

function blockOf(block: Block, shown: Shown): string {
  const lines = () => `<ul class="tl-lines">${block.rows.map((row) => line(row, shown)).join('')}</ul>`;
  return `<section class="tl-block" id="${block.id}"><h4>${TITLES[block.sort]}</h4>${
    block.sort === 'choice' ? chips(block.rows, shown) : lines()
  }</section>`;
}

/** A model by the families of its keys; a single one goes without its name. */
function model(families: Family[], shown: Shown): string {
  const blocks = (family: Family) => family.blocks.map((block) => blockOf(block, shown)).join('');
  if (families.length === 1) return blocks(families[0]);
  return families.map((family) => {
    const size = family.blocks.reduce((n, block) => n + block.rows.length, 0);
    const name = `<summary><code>${esc(family.name)}</code> <span class="muted">${size}</span></summary>`;
    return `<details class="tl-family" open>${name}${blocks(family)}</details>`;
  }).join('');
}

/** An option as one would give it, `value` empty for its name alone. */
interface Given { feature: string; value: string }
type State = 'given' | 'along' | 'either' | 'replaced' | 'clash';
/** What comes of the options given: how each option they touch stands, and what to say about it. */
interface Outcome { states: Map<string, State>; says: { bad: boolean; html: string }[] }

function outcome(rows: Row[], given: Given[], link: Link): Outcome {
  const at = new Map(rows.map((row) => [row.feature, row])), on = given.map((g) => at.get(g.feature)!);
  const states = new Map<string, State>(), says: Outcome['says'] = [];
  const name = (feature: string) => feature_(feature, link);
  const say = (bad: boolean, html: string) => says.push({ bad, html });
  for (const row of on) for (const feature of row.implies ?? []) states.set(feature, 'along');
  for (const row of on) states.set(row.feature, 'given');
  for (const set of new Set(on.flatMap((row) => row.group ?? []))) {
    const inSet = (row: Row) => row.group?.includes(set), members = on.filter(inSet).map((row) => row.feature);
    for (const row of rows.filter((r) => r.initial && inSet(r) && !states.has(r.feature))) states.set(row.feature, 'replaced');
    if (members.length < 2) continue;
    members.forEach((feature) => states.set(feature, 'either'));
    say(false, `Only one of ${members.map(name).join(', ')} counts.`);
  }
  for (const [i, a] of on.entries()) {
    if (a.implies?.length) say(false, `${name(a.feature)} switches on ${listed(a.implies.map(name))}.`);
    if (a.errors?.length) say(true, `${name(a.feature)} raises ${listed(a.errors.map((e) => `<code>${esc(e)}</code>`))}.`);
    if (a.type === 'value' && !a.default && !given[i].value) say(false, `${name(a.feature)} needs a value.`);
    for (const b of on.slice(i + 1)) {
      if (!a.excludes?.includes(b.feature) && !b.excludes?.includes(a.feature)) continue;
      states.set(a.feature, 'clash').set(b.feature, 'clash');
      say(true, `${name(a.feature)} and ${name(b.feature)} do not work together.`);
    }
  }
  return { states, says };
}

/** The LaTeX that gives `given` to a file, null for keys that only a command of the package sets. `use` as in
    [`History`]. */
function latex(file: string, rows: Row[], given: Given[], use?: History['use']): string | null {
  const kinds = new Map(rows.map((row) => [row.feature, row.kind])), stem = file.replace(/\..*$/, '');
  const braced = (value: string) => /[,=\s]/.test(value) ? `{${value}}` : value;
  const written = (name: string, value: string) => value ? `${name}=${braced(value)}` : name;
  const paths = given.filter((g) => g.feature.startsWith('/')), named = given.filter((g) => !g.feature.startsWith('/'));
  if (named.some((g) => kinds.get(g.feature) === 'key')) return null;
  const list = named.map((g) => written(last(g.feature), g.value)).join(', ');
  const load = file.endsWith('.cls') ? 'documentclass' : 'usepackage';
  return [
    use ? use[0] : /\.(cls|sty)$/.test(file) ? `\\${load}${list ? `[${list}]` : ''}{${stem}}` : '',
    paths.length ? `\\pgfkeys{${paths.map((g) => written(g.feature, g.value)).join(', ')}}` : '',
  ].filter(Boolean).join('\n');
}

/** What the options given so far make of a document, empty without any. */
function trial(file: string, rows: Row[], given: Given[], link: Link, use?: History['use']): string {
  if (!given.length) return '';
  const text = latex(file, rows, given, use), { says } = outcome(rows, given, link);
  const code = text === null
    ? '<span>These keys are set with a command of the package.</span>'
    : `<pre><code>${esc(text)}</code></pre><button type="button" class="button small" data-copy>Copy</button>`;
  const list = says.map(({ bad, html }) => `<li${bad ? ' class="tl-bad"' : ''}>${html}</li>`).join('');
  return `<div class="tl-line">${code}<button type="button" class="button ghost small" data-clear>Clear</button></div>${
    list ? `<ul>${list}</ul>` : ''
  }`;
}

/** Why a release shows no options. */
function empty(history: History, year: string): string {
  if (year in history.open) return `SaTeX did not read all options of this release: ${history.open[year]}.`;
  return year in history.in ? 'No options in this release.' : 'Not analyzed in this release.';
}

function changes(step: Step): string {
  const names = (l: string[]) => l.map((f) => `<code>${esc(last(f))}</code>`).join(', ');
  const from = ([field, [was, now]]: [string, [unknown, unknown]]) => {
    if (field === 'group') return !was ? 'now one of a choice' : !now ? 'no longer one of a choice' : 'the choice it is part of';
    return `${FIELD[field] ?? field} <del>${esc(written(was) || 'nothing')}</del> <ins>${esc(written(now) || 'nothing')}</ins>`;
  };
  const said = [
    step.added.length ? `<li><b>Added</b> ${names(step.added)}</li>` : '',
    step.removed.length ? `<li><b>Removed</b> ${names(step.removed)}</li>` : '',
    ...Object.entries(step.changed).map(([f, of]) =>
      `<li><b>Changed</b> <code>${esc(last(f))}</code>: ${Object.entries(of).map(from).join('; ')}</li>`
    ),
  ];
  return `<h4>${esc(step.year)} <span class="muted">compared with ${esc(step.since)}</span></h4><ul class="tl-plain">${
    said.join('')
  }</ul>`;
}

/** The releases below the slider, each with its number of options; one in which they changed is marked. */
function ticks(history: History, years: string[]): string {
  const changed = new Set(history.steps.map((s) => s.year));
  const tick = (year: string) => {
    const n = year in history.in ? options(rowsOf(history, year)).length : null;
    const says = `${n === null ? 'not known' : count(n, 'option')}${changed.has(year) ? ', changed' : ''}`;
    return `<span title="${esc(says)}"${changed.has(year) ? ' class="on"' : ''}>${esc(year)}<small>${n ?? '?'}</small></span>`;
  };
  return `<span class="tl-ticks">${years.map(tick).join('')}</span>`;
}

/** The rows as CSV, lists separated by `; `. */
function csv(rows: Row[]): string {
  const columns = [...new Set(rows.flatMap((row) => Object.keys(row)))] as (keyof Row)[];
  const cell = (value: unknown) => {
    const text = Array.isArray(value) ? value.join('; ') : value === undefined ? '' : String(value);
    return /[",\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
  };
  return `${[columns, ...rows.map((row) => columns.map((c) => row[c]))].map((l) => l.map(cell).join(',')).join('\n')}\n`;
}

/** What is shown: the file, the release and the feature the address names. */
interface Place { file: string; year: string; feature: string }

/** The place shown for the one asked for: another file or release where the package has not that one. */
function placed(models: Models, asked: Place): Place {
  const file = asked.file in models ? asked.file : Object.keys(models)[0], of = models[file];
  const year = asked.year in of.in || asked.year in of.open ? asked.year : Object.keys(of.in).sort().at(-1)!;
  return { ...asked, file, year };
}

const yearsOf = (history: History) => [...new Set([...Object.keys(history.in), ...Object.keys(history.open)])].sort();
const rowsOf = (history: History, year: string) => history.models[history.in[year]] ?? [];

const FEW = 12; // options one sees at a glance
const FILTERS = { rules: 'has rules', unsure: 'not exact', fresh: 'new or changed' };

/** The box and the filters above the options. */
function finder(rows: Row[], fresh: Set<string>): string {
  const types = [...new Set(options(rows).map((row) => row.type ?? ''))].filter(Boolean).sort();
  const there = new Set(rows.flatMap((row) => traits(row, fresh).split(' ')));
  const checks = Object.entries(FILTERS).filter(([k]) => there.has(k)).map(([k, words]) =>
    `<label><input type="checkbox" value="${k}"> ${words}</label>`
  );
  return `<div class="tl-find"><input type="search" placeholder="Find an option" aria-label="find an option"><select aria-label="type"><option value="">any type</option>${
    types.map((type) => `<option value="type-${esc(type)}">${esc(type)}</option>`).join('')
  }</select>${checks.join('')}</div>`;
}

/** The options of a file as of a release, to save and to read. */
function asOf(file: string, history: History, year: string, link: Link): string {
  const rows = rowsOf(history, year);
  if (!rows.length) return `<p>${esc(empty(history, year))}</p>`;
  const step = history.steps.find((s) => s.year === year);
  const fresh = new Set([...step?.added ?? [], ...Object.keys(step?.changed ?? {})]);
  const saves = ['json', 'csv'].map((form) =>
    `<button type="button" class="button ghost small" data-save="${form}">${form.toUpperCase()}</button>`
  );
  return `<p class="tl-saves">${count(options(rows).length, 'option')}, download as ${saves.join(' ')}, as UVL with <code>satex query feature-model ${
    esc(file)
  } --format uvl</code></p>${rows.length > FEW ? finder(rows, fresh) : ''}<p class="tl-saves">Click options to see what they do together.</p>${
    model(familiesOf(rows), { fresh, link })
  }<div class="tl-trial" aria-live="polite"></div>`;
}

/** The files to choose from: classes and styles, then those that extend a package, by the command that loads them. */
function choice(models: Models, file: string): string {
  const heading = ({ use }: History) => use ? use[0].split('\n').at(-1)!.replace(use[1], '…') : '';
  const chip = (f: string) =>
    `<button type="button" class="button ghost small" data-file="${esc(f)}" title="${esc(f)}" aria-pressed="${f === file}">${
      esc(models[f].use?.[1] ?? f)
    }</button>`;
  const groups = [...Map.groupBy(Object.keys(models), (f) => heading(models[f]))].sort(([a], [b]) => a < b ? -1 : 1);
  return groups.map(([command, files]) => {
    const long = files.length > MANY, open = files.includes(file) && command ? ' open' : '';
    const find = long ? '<input type="search" data-files placeholder="Filter" aria-label="filter the files">' : '';
    const chips_ = `<div class="tl-chips">${files.map(chip).join('')}</div>`;
    return command
      ? `<details class="tl-files"${open}><summary><code>${esc(command)}</code> <span class="muted">${files.length}</span></summary>${find}${chips_}</details>`
      : `<div class="tl-files">${find}${chips_}</div>`;
  }).join('');
}

/** A file's options in a release, the way to other files and releases, and what changed. */
function view(models: Models, { file, year }: Place, link: Link): string {
  const history = models[file], years = yearsOf(history);
  const slider = `<div class="tl-slider"><label for="tl-release">TeX Live <output>${esc(year)}</output></label><span><input type="range" id="tl-release" min="0" max="${
    years.length - 1
  }" value="${years.indexOf(year)}" aria-valuetext="${esc(year)}">${ticks(history, years)}</span></div>`;
  return `${Object.keys(models).length > 1 ? choice(models, file) : ''}${
    years.length > 1 ? slider : ''
  }<div class="tl-as-of">${asOf(file, history, year, link)}</div>${history.steps.length ? `<h3>Changes</h3>${history.steps.map(changes).join('')}` : ''}`;
}

/** Fills `root` with the models of the package at `url` and keeps `asked` in step through `keep`. */
async function attach(root: HTMLElement, url: string, asked: Place, link: (p: Place) => string, keep: (p: Place) => void) {
  const all: Models | null = await fetch(url).then((answer) => answer.ok ? answer.json() : null).catch(() => null);
  if (!all) { root.innerHTML = '<p>The options are not available.</p>'; return; }
  // the page of one file has the options of that file alone
  const models = 'alone' in root.dataset ? { [asked.file]: all[asked.file] } : all;
  let now = placed(models, asked), given: Given[] = [];
  const to = (feature: string) => link({ ...now, feature });
  const rows = () => rowsOf(models[now.file], now.year);
  const entryOf = (feature: string) => document.getElementById(anchor(feature));
  /** Shows below a choice what one of its members does. */
  const tell = (feature: string) => {
    const at = entryOf(feature)?.closest('.tl-block')?.querySelector('.tl-about'), row = rows().find((r) => r.feature === feature);
    if (!at || !row) return;
    const parts = said(row, RULES, to).map((part) => `<li>${part}</li>`).join('') + about(row, to);
    at.innerHTML = `<b>${esc(last(feature))}</b><ul>${parts || '<li>No other effect was found.</li>'}</ul>`;
  };
  const find = (feature: string) => {
    const at = entryOf(feature);
    root.querySelector('.tl-on')?.classList.remove('tl-on');
    at?.classList.add('tl-on');
    at?.closest('.tl-tall')?.classList.add('tl-unfolded');
    tell(feature);
    at?.scrollIntoView({ block: 'center' });
  };
  /** Marks the options as the given ones leave them. */
  const tried = () => {
    const { states } = outcome(rows(), given, to), values = new Map(given.map((g) => [g.feature, g.value]));
    for (const li of root.querySelectorAll<HTMLElement>('.tl-cmd')) li.dataset.state = states.get(li.id.slice(anchor('').length)) ?? '';
    for (const at of root.querySelectorAll<HTMLElement>('[data-give]')) {
      const value = values.get(at.dataset.give!);
      at.setAttribute('aria-pressed', String(value !== undefined && (at.dataset.value ?? value) === value));
    }
    root.querySelector('.tl-trial')!.innerHTML = trial(now.file, rows(), given, to, models[now.file].use);
  };
  /** Gives an option, or takes it back when `value` is null. */
  const give = (feature: string, value: string | null) => {
    given = given.filter((g) => g.feature !== feature);
    if (value !== null) given.push({ feature, value });
    tried();
  };
  const press = (at: HTMLElement) => {
    const feature = at.dataset.give!, field = root.querySelector<HTMLInputElement>(`[data-of="${CSS.escape(feature)}"]`);
    give(feature, at.getAttribute('aria-pressed') === 'true' ? null : at.dataset.value ?? field?.value ?? '');
    tell(feature);
  };
  const save = (form: string) => {
    const text = form === 'csv' ? csv(rows()) : JSON.stringify(rows(), null, 1);
    const href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
    const download = `${now.file}-${now.year}.${form}`;
    Object.assign(document.createElement('a'), { href, download }).click();
    setTimeout(() => URL.revokeObjectURL(href), 60_000);
  };
  const open = (file: string) => {
    now = placed(models, { ...now, file, feature: '' });
    given = [];
    root.innerHTML = view(models, now, to);
    root.querySelector<HTMLElement>('[data-file][aria-pressed="true"]')!.focus();
    keep(now);
  };
  const go = (feature: string) => {
    now.feature = feature;
    find(feature);
    keep(now);
  };
  const clicks: Record<string, (value: string, at: HTMLElement) => void> = {
    feature: go,
    file: open,
    save,
    give: (_, at) => press(at),
    all: (_, at) => {
      at.previousElementSibling!.classList.add('tl-unfolded');
      at.remove();
    },
    copy: () => navigator.clipboard.writeText(latex(now.file, rows(), given, models[now.file].use)!),
    clear: () => {
      given = [];
      tried();
    },
  };
  root.addEventListener('click', (event) => {
    const { ctrlKey, metaKey, target } = event as MouseEvent;
    const at = (target as Element).closest<HTMLElement>(Object.keys(clicks).map((k) => `[data-${k}]`).join());
    if (!at || ctrlKey || metaKey) return;
    event.preventDefault();
    event.stopPropagation();
    const what = Object.keys(clicks).find((k) => k in at.dataset)!;
    clicks[what](at.dataset[what]!, at);
  });
  /** Leaves the options the box and the filters ask for, with those above them. */
  const pick = () => {
    const at = root.querySelector<HTMLElement>('.tl-find')!, words = at.querySelector('input')!.value.trim().toLowerCase();
    const checks = [...at.querySelectorAll<HTMLInputElement>('input:checked')].map((check) => check.value);
    const wanted = [at.querySelector('select')!.value, ...checks].filter(Boolean);
    const fits = (li: HTMLElement) => li.dataset.name!.includes(words) && wanted.every((v) => li.dataset.is!.split(' ').includes(v));
    const all = [...root.querySelectorAll<HTMLElement>('.tl-as-of .tl-cmd')], kept = new Set<Element>();
    for (const li of all) for (let up: Element | null = fits(li) ? li : null; up && up !== root; up = up.parentElement) kept.add(up);
    for (const part of root.querySelectorAll<HTMLElement>('.tl-as-of :is(.tl-cmd, .tl-block, .tl-family)')) part.hidden = !kept.has(part);
    root.classList.toggle('tl-picking', words !== '' || wanted.length > 0);
  };
  root.addEventListener('input', (event) => {
    event.stopPropagation();
    const slider = event.target as HTMLInputElement, history = models[now.file];
    if (slider.closest('.tl-find')) { pick(); return; }
    if ('files' in slider.dataset) {
      for (const chip of slider.nextElementSibling!.children as HTMLCollectionOf<HTMLElement>) chip.hidden = !chip.textContent!.includes(slider.value.trim());
      return;
    }
    if (slider.dataset.of) { give(slider.dataset.of, slider.value || null); return; }
    now.year = yearsOf(history)[Number(slider.value)];
    slider.setAttribute('aria-valuetext', now.year);
    root.querySelector('output')!.textContent = now.year;
    root.querySelector('.tl-as-of')!.innerHTML = asOf(now.file, history, now.year, to);
    given = given.filter((g) => rows().some((row) => row.feature === g.feature));
    if (rows().length) tried();
    keep(now);
  });
  root.innerHTML = view(models, now, to);
  if (now.feature) find(now.feature);
}

const satexModel = { options, placed, outcome, latex, view, csv, attach };
declare global {
  interface Window { satexModel: typeof satexModel }
}
self.satexModel = satexModel;
