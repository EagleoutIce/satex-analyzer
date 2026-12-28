import type { Block, Box, Arc, Family, Fate, Given, History, Models, Packed, Place, Row } from './texlive-model';

const {
  unpacked, options, SWITCHES, last, anchor, placed, yearsOf, rowsOf, familiesOf, kin, boxesOf, arcsOf, latex, csv, fateOf,
} = self.satexModel;

const esc = (s: unknown) => self.satexEsc(s);
const count = (n: number, one: string) => `${n.toLocaleString('en-US')} ${one}${n === 1 ? '' : 's'}`;
const FIELD: Record<string, string> = {
  implies: 'switches on',
  applies: 'gives',
  passes: 'passes on',
  excludes: 'cannot be used with',
  group: 'in its choice',
  initial: 'on by itself',
  usage: 'when it may be set',
};
const written = (value: unknown) => Array.isArray(value) ? value.join(', ') : value == null ? '' : String(value);

const SHOWN = 4;
type Link = (feature: string) => string;

const feature_ = (name: string, link: Link) =>
  `<a href="${esc(link(name))}" data-feature="${esc(name)}"><code>${esc(last(name))}</code></a>`;
function listed(parts: string[]): string {
  if (parts.length <= SHOWN + 1) return parts.join(', ');
  const rest = parts.slice(SHOWN);
  return `${parts.slice(0, SHOWN).join(', ')} <details><summary>and ${rest.length} more</summary> ${rest.join(', ')}</details>`;
}

type Words = Partial<Record<keyof Row, string>>;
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

function about(row: Row, link: Link): string {
  const parts = [...said(row, INSIDE, link), UNSURE[row.effects ?? ''] ?? '', place(row)];
  return parts.filter(Boolean).map((part) => `<li>${part}</li>`).join('');
}

const traits = (row: Row, fresh: Set<string>) =>
  [
    Object.keys(RULES).some((k) => (row[k as keyof Row] as string[] | undefined)?.length) ? 'rules' : '',
    UNSURE[row.effects ?? ''] ? 'unsure' : '',
    fresh.has(row.feature) ? 'fresh' : '',
    `type-${row.type}`,
  ].filter(Boolean).join(' ');

const TITLES = { choice: 'Choose one', switch: 'Switches', value: 'Values' };
interface Shown { fresh: Set<string>; link: Link }

const button = (row: Row, value = '', mark = '') =>
  `<button type="button" class="tl-opt" data-give="${esc(row.feature)}"${value ? ` data-value="${esc(value)}"` : ''} aria-pressed="false">${
    esc(value || (last(row.feature) === '*' ? 'any other' : last(row.feature)))
  }${mark ? ` <small>${mark}</small>` : ''}</button>`;
const entry = (row: Row, { fresh }: Shown) =>
  `<li class="tl-cmd" id="${esc(anchor(row.feature))}" data-name="${esc(row.feature.toLowerCase())}" data-is="${esc(traits(row, fresh))}">`;

function shapeOf(row: Row): string {
  if (row.choices?.length) return ` = ${row.choices.map((value) => button(row, value)).join(' ')}`;
  if (row.type !== 'value') return '';
  return ` = <input data-of="${esc(row.feature)}" placeholder="${esc(row.default ?? 'value')}" aria-label="value of ${esc(last(row.feature))}">`;
}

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

const MANY = 24;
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

function model(families: Family[], shown: Shown): string {
  const blocks = (family: Family) => family.blocks.map((block) => blockOf(block, shown)).join('');
  if (families.length === 1) return blocks(families[0]);
  return families.map((family) => {
    const size = family.blocks.reduce((n, block) => n + block.rows.length, 0);
    const name = `<summary><code>${esc(family.name)}</code> <span class="muted">${size}</span></summary>`;
    return `<details class="tl-family" open>${name}${blocks(family)}</details>`;
  }).join('');
}

type State = 'given' | 'along' | 'either' | 'replaced' | 'clash';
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

function empty(history: History, year: string): string {
  if (year in history.open) return `SaTeX did not read all options of this release: ${history.open[year]}.`;
  return year in history.in ? 'No options in this release.' : 'Not analyzed in this release.';
}

const FATES: Record<Fate, string> = {
  none: 'not there', new: 'new', same: 'as before', changed: 'changed', gone: 'gone', open: 'not known',
};
const sign = (fate: Fate, label = '') => `<i class="tl-fate tl-fate-${fate}"${label && ` role="img" aria-label="${label}"`}></i>`;

function difference(field: string, was: unknown, now: unknown): string {
  if (field === 'group' && !(was && now)) return now ? 'now one of a choice' : 'no longer one of a choice';
  const list = (value: unknown) => Array.isArray(value) ? value.map(String) : value == null ? [] : [String(value)];
  const [before, after] = [list(was), list(now)];
  const went = before.filter((v) => !after.includes(v)).map((v) => `<del>${esc(v)}</del>`);
  const came = after.filter((v) => !before.includes(v)).map((v) => `<ins>${esc(v)}</ins>`);
  return `${FIELD[field] ?? field} ${listed([...went, ...came])}`;
}

function changes(history: History): string {
  const years = yearsOf(history);
  const touched = new Set(history.steps.flatMap((s) => [...s.added, ...s.removed, ...Object.keys(s.changed)]));
  const cell = (feature: string, year: string) => {
    const fate = fateOf(history, feature, year);
    return `<td title="${FATES[fate]}">${sign(fate, FATES[fate])}</td>`;
  };
  const what = (feature: string) =>
    history.steps.filter((s) => feature in s.changed).map((s) => {
      const parts = Object.entries(s.changed[feature]).map(([field, [was, now]]) => difference(field, was, now));
      return `${esc(s.year)}: ${parts.join('; ')}`;
    }).join('<br>');
  const lines = [...touched].map((feature) => {
    const cells = years.map((year) => cell(feature, year)).join('');
    return `<tr><th scope="row"><code>${esc(last(feature))}</code></th>${cells}<td>${what(feature)}</td></tr>`;
  });
  const head = ['Option', ...years, 'Change'].map((title) => `<th scope="col">${esc(title)}</th>`).join('');
  const table = (of: string[]) =>
    `<div class="tl-wide-table"><table class="tl-fates"><thead><tr>${head}</tr></thead><tbody>${of.join('')}</tbody></table></div>`;
  const signs = (['new', 'same', 'changed', 'gone'] as const).map((fate) => `<span>${sign(fate)} ${FATES[fate]}</span>`);
  const rest = lines.slice(FEW);
  return `<h3>Changes</h3><p class="tl-saves tl-signs">${signs.join('')}</p>${table(lines.slice(0, FEW))}${
    rest.length ? `<details><summary>${rest.length} more</summary>${table(rest)}</details>` : ''
  }`;
}

function ticks(history: History, years: string[]): string {
  const changed = new Set(history.steps.map((s) => s.year));
  const tick = (year: string) => {
    const n = history.sizes[history.in[year]] ?? null;
    const says = `${n === null ? 'not known' : count(n, 'option')}${changed.has(year) ? ', changed' : ''}`;
    return `<span title="${esc(says)}"${changed.has(year) ? ' class="on"' : ''}>${esc(year)}<small>${n ?? '?'}</small></span>`;
  };
  return `<span class="tl-ticks">${years.map(tick).join('')}</span>`;
}

const SORTS: Record<Box['sort'], string> = { choice: 'choose one', switch: 'switch', value: 'value', family: 'several options' };
const [HIGH, GAP, LETTER] = [26, 8, 7.3];
const LABEL = 26;

function placesOf(boxes: Box[], width: number, room: number) {
  const most = Math.min(LABEL, Math.floor((width - 18) / LETTER));
  let x = 0, y = room;
  return boxes.map(({ label }) => {
    const text = label.length > most ? `${label.slice(0, most - 1)}…` : label, wide = text.length * LETTER + 18;
    if (x > 0 && x + wide > width) [x, y] = [0, y + HIGH + room];
    x += wide + GAP;
    return { x: x - wide - GAP, y, wide, text };
  });
}

function picture(families: Family[], width: number): string {
  const boxes = boxesOf(families), arcs = arcsOf(boxes);
  if (boxes.length < 2) return '';
  const room = arcs.length ? 34 : 10, at = placesOf(boxes, width, room);
  const drawnArc = ({ from, to, apart }: Arc) => {
    const [a, b] = [at[from], at[to]], [start, end] = [a.x + a.wide / 2, b.x + b.wide / 2], top = Math.min(a.y, b.y) - room;
    const path = `M${start} ${a.y}C${start} ${top} ${end} ${top} ${end} ${b.y}`;
    return `<path data-ends="${from} ${to}" class="${apart ? 'tl-apart' : 'tl-along'}" d="${path}"/>`;
  };
  const drawnBox = ({ id, label, sort }: Box, i: number) => {
    const { x, y, wide, text } = at[i];
    const rect = `<rect x="${x}" y="${y}" width="${wide}" height="${HIGH}" rx="6"/>`;
    return `<a href="#" data-box="${i}" data-goes="${esc(id)}" class="tl-box-${sort}"><title>${esc(label)}</title>${rect}<text x="${
      x + 9
    }" y="${y + 17}">${esc(text)}</text></a>`;
  };
  const sorts = (Object.keys(SORTS) as Box['sort'][]).filter((sort) => boxes.some((box) => box.sort === sort));
  const line = (look: string, words: string) =>
    `<span><svg width="26" height="8" aria-hidden="true"><path class="${look}" d="M0 4H26"/></svg>${words}</span>`;
  const legend = [
    ...sorts.map((sort) => `<span class="tl-box-${sort}"><i></i>${SORTS[sort]}</span>`),
    arcs.some((arc) => !arc.apart) ? line('tl-along', 'switches on') : '',
    arcs.some((arc) => arc.apart) ? line('tl-apart', 'does not work with') : '',
  ];
  const high = at.at(-1)!.y + HIGH + 4;
  return `<figure class="tl-map"><svg viewBox="0 0 ${width} ${high}" width="${width}" role="group" aria-label="the options and the rules between them">${
    arcs.map(drawnArc).join('')
  }${boxes.map(drawnBox).join('')}</svg><figcaption>${legend.join('')}</figcaption></figure>`;
}

const FEW = 12;
const FILTERS = { rules: 'has rules', unsure: 'not exact', fresh: 'new or changed' };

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

function asOf(file: string, history: History, year: string, link: Link, width: number): string {
  const rows = rowsOf(history, year), families = familiesOf(rows);
  if (!rows.length) return `<p>${esc(empty(history, year))}</p>`;
  const step = history.steps.find((s) => s.year === year);
  const fresh = new Set([...step?.added ?? [], ...Object.keys(step?.changed ?? {})]);
  const saves = ['json', 'csv'].map((form) =>
    `<button type="button" class="button ghost small" data-save="${form}">${form.toUpperCase()}</button>`
  );
  return `<p class="tl-saves">${count(options(rows).length, 'option')}, download as ${saves.join(' ')}, as UVL with <code>satex query feature-model ${
    esc(file)
  } --format uvl</code></p>${picture(families, width)}${rows.length > FEW ? finder(rows, fresh) : ''}<p class="tl-saves">Click options to see what they do together.</p>${
    model(families, { fresh, link })
  }<div class="tl-trial" aria-live="polite"></div>`;
}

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

function view(models: Models, { file, year }: Place, link: Link, width: number): string {
  const history = models[file], years = yearsOf(history);
  const slider = `<div class="tl-slider"><label for="tl-release">TeX Live <output>${esc(year)}</output></label><span><input type="range" id="tl-release" min="0" max="${
    years.length - 1
  }" value="${years.indexOf(year)}" aria-valuetext="${esc(year)}">${ticks(history, years)}</span></div>`;
  return `${Object.keys(models).length > 1 ? choice(models, file) : ''}${
    years.length > 1 ? slider : ''
  }<div class="tl-as-of">${asOf(file, history, year, link, width)}</div>${history.steps.length ? changes(history) : ''}`;
}

const LOST = '<p>The options could not be loaded. <button type="button" data-again>Try again</button></p>';
type Load = (older: boolean) => Promise<Packed | null>;

async function attach(root: HTMLElement, load: Load, asked: Place, link: (p: Place) => string, keep: (p: Place) => void) {
  const newest = await load(false).catch(() => null);
  if (!newest) { root.innerHTML = LOST; return; }
  const all = unpacked(newest);
  let older: Promise<void> | undefined;
  const readOlder = async () => {
    const found = await load(true);
    if (!found) throw new Error('no older models');
    for (const [file, { models }] of Object.entries(unpacked(found))) Object.assign(all[file].models, models);
  };
  const reached = async ({ file, year }: Place): Promise<boolean> => {
    const history = all[file], here = () => !(year in history.in) || history.in[year] in history.models;
    if (!here()) await (older ??= readOlder()).catch(() => { older = undefined; });
    return here();
  };
  const models = 'alone' in root.dataset ? { [asked.file]: all[asked.file] } : all;
  let now = placed(models, asked), given: Given[] = [];
  const to = (feature: string) => link({ ...now, feature });
  const rows = () => rowsOf(models[now.file], now.year);
  const entryOf = (feature: string) => document.getElementById(anchor(feature));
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
  const tried = () => {
    const { states } = outcome(rows(), given, to), values = new Map(given.map((g) => [g.feature, g.value]));
    for (const li of root.querySelectorAll<HTMLElement>('.tl-cmd')) li.dataset.state = states.get(li.id.slice(anchor('').length)) ?? '';
    for (const at of root.querySelectorAll<HTMLElement>('[data-give]')) {
      const value = values.get(at.dataset.give!);
      at.setAttribute('aria-pressed', String(value !== undefined && (at.dataset.value ?? value) === value));
    }
    root.querySelector('.tl-trial')!.innerHTML = trial(now.file, rows(), given, to, models[now.file].use);
  };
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
  const draw = async () => {
    const asked_ = now, here = await reached(now);
    if (now === asked_) root.innerHTML = here ? view(models, now, to, root.clientWidth) : LOST;
  };
  const open = async (file: string) => {
    now = placed(models, { ...now, file, feature: '' });
    given = [];
    await draw();
    root.querySelector<HTMLElement>('[data-file][aria-pressed="true"]')?.focus();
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
    goes: (id) => {
      const at = document.getElementById(id);
      for (let part = at?.closest('details'); part; part = part.parentElement?.closest('details')) part.open = true;
      if (id.startsWith(anchor(''))) go(id.slice(anchor('').length));
      else at?.scrollIntoView({ block: 'center' });
    },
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
  const light = (event: Event) => {
    const map = root.querySelector('.tl-map'), box = (event.target as Element).closest<SVGElement>('[data-box]')?.dataset.box;
    map?.classList.toggle('tl-dimmed', box !== undefined);
    for (const arc of map?.querySelectorAll<SVGElement>('[data-ends]') ?? []) {
      arc.classList.toggle('tl-its', arc.dataset.ends!.split(' ').includes(box ?? ''));
    }
  };
  root.addEventListener('pointerover', light);
  root.addEventListener('focusin', light);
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
  const move = async (year: string) => {
    now.year = year;
    const here = await reached(now);
    if (now.year !== year) return;
    root.querySelector('.tl-as-of')!.innerHTML = here ? asOf(now.file, models[now.file], year, to, root.clientWidth) : LOST;
    given = given.filter((g) => rows().some((row) => row.feature === g.feature));
    if (rows().length) tried();
    keep(now);
  };
  root.addEventListener('input', (event) => {
    event.stopPropagation();
    const slider = event.target as HTMLInputElement;
    if (slider.closest('.tl-find')) { pick(); return; }
    if ('files' in slider.dataset) {
      for (const chip of slider.nextElementSibling!.children as HTMLCollectionOf<HTMLElement>) chip.hidden = !chip.textContent!.includes(slider.value.trim());
      return;
    }
    if (slider.dataset.of) { give(slider.dataset.of, slider.value || null); return; }
    const year = yearsOf(models[now.file])[Number(slider.value)];
    slider.setAttribute('aria-valuetext', year);
    root.querySelector('output')!.textContent = year;
    move(year);
  });
  await draw();
  if (now.feature) find(now.feature);
}

const satexOptions = { outcome, view, attach };
declare global {
  interface Window { satexOptions: typeof satexOptions }
}
self.satexOptions = satexOptions;
