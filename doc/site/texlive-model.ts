export {};

export interface Row {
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
  path?: string;
  line?: number;
}
export interface Step {
  year: string;
  since: string;
  added: string[];
  removed: string[];
  changed: Record<string, Record<string, [unknown, unknown]>>;
}
export interface History {
  models: Record<number, Row[]>;
  sizes: number[];
  in: Record<string, number>;
  open: Record<string, string>;
  steps: Step[];
  use?: [preamble: string, name: string];
}
export type Models = Record<string, History>;

export interface Packed {
  texts: string[];
  lists: number[][];
  columns: { texts: Record<string, number[]>; lists: Record<string, number[]>; plain: Record<string, unknown[]> };
  files: Record<string, Omit<History, 'models'> & { models: Record<number, number[]> }>;
}
const sums = (differences: number[]) => {
  let sum = 0;
  return differences.map((d) => sum += d);
};

function unpacked({ texts, lists, columns, files }: Packed): Models {
  const rows = (columns.texts.feature ?? []).map((at) => ({ feature: texts[at - 1] })) as (Row & Record<string, unknown>)[];
  const fill = (of: Record<string, number[]>, values: unknown[]) => {
    for (const [field, places] of Object.entries(of)) places.forEach((at, i) => { if (at) rows[i][field] = values[at - 1]; });
  };
  fill(columns.texts, texts);
  fill(columns.lists, lists.map((list) => sums(list).map((at) => texts[at])));
  for (const [field, values] of Object.entries(columns.plain)) {
    values.forEach((value, i) => { if (value !== null) rows[i][field] = value; });
  }
  for (const row of rows) if (row.overrides) row.overrides = row.overrides.filter((other) => other !== row.feature);
  const model = (places: number[]) => sums(places).map((at) => rows[at]);
  const read = ([file, of]: [string, Packed['files'][string]]): [string, History] => {
    const models = Object.entries(of.models).map(([at, places]) => [at, model(places)] as const);
    return [file, { ...of, models: Object.fromEntries(models) }];
  };
  return Object.fromEntries(Object.entries(files).map(read));
}

const anchor = (feature: string) => `f:${feature}`;
const last = (feature: string) => feature.slice(feature.lastIndexOf('/') + 1);
const options = (rows: Row[]) => rows.filter((row) => row.kind !== 'choice' && row.kind !== 'group');

export interface Place { file: string; year: string; feature: string }

function placed(models: Models, asked: Place): Place {
  const file = asked.file in models ? asked.file : Object.keys(models)[0], of = models[file];
  const year = asked.year in of.in || asked.year in of.open ? asked.year : newestOf(of);
  return { ...asked, file, year };
}

const newestOf = (history: History) => Object.keys(history.in).sort().at(-1)!;
const yearsOf = (history: History) => [...new Set([...Object.keys(history.in), ...Object.keys(history.open)])].sort();
const rowsOf = (history: History, year: string) => history.models[history.in[year]] ?? [];

export interface Block { id: string; sort: 'choice' | 'switch' | 'value'; rows: Row[] }
export interface Family { name: string; blocks: Block[] }
const SWITCHES = new Set(['flag', 'bool', 'style']);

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

const COMMON = 4;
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

export interface Box { id: string; label: string; sort: Block['sort'] | 'family'; rows: Row[] }
const FULL = 60;

function boxesOf(families: Family[]): Box[] {
  const single = (row: Row, sort: Box['sort']): Box => ({ id: anchor(row.feature), label: last(row.feature), sort, rows: [row] });
  const ofBlock = ({ id, sort, rows }: Block): Box[] => {
    if (sort !== 'choice') return rows.map((row) => single(row, sort));
    return [{ id, label: rows.map((row) => last(row.feature)).join(' | '), sort, rows }];
  };
  const boxes = families.flatMap((family) => family.blocks.flatMap(ofBlock));
  if (boxes.length <= FULL) return boxes;
  return families.map(({ name, blocks }): Box => {
    const rows = blocks.flatMap((block) => block.rows);
    return { id: blocks[0].id, label: `${name} (${rows.length})`, sort: 'family', rows };
  });
}

export interface Arc { from: number; to: number; apart: boolean }
function arcsOf(boxes: Box[]): Arc[] {
  const place = new Map(boxes.flatMap(({ rows }, i) => rows.map((row) => [row.feature, i] as const)));
  const arcs = new Map<string, Arc>();
  const add = (from: number, names: string[] = [], apart: boolean) => {
    for (const to of names.flatMap((name) => place.get(name) ?? [])) {
      const [a, b] = apart ? [Math.min(from, to), Math.max(from, to)] : [from, to];
      if (a !== b) arcs.set(`${a} ${b} ${apart}`, { from: a, to: b, apart });
    }
  };
  boxes.forEach(({ rows }, i) =>
    rows.forEach((row) => {
      add(i, row.excludes, true);
      add(i, row.implies, false);
    })
  );
  return [...arcs.values()];
}

export interface Given { feature: string; value: string }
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

function csv(rows: Row[]): string {
  const columns = [...new Set(rows.flatMap((row) => Object.keys(row)))] as (keyof Row)[];
  const cell = (value: unknown) => {
    const text = Array.isArray(value) ? value.join('; ') : value === undefined ? '' : String(value);
    return /[",\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
  };
  return `${[columns, ...rows.map((row) => columns.map((c) => row[c]))].map((l) => l.map(cell).join(',')).join('\n')}\n`;
}

export type Fate = 'none' | 'new' | 'same' | 'changed' | 'gone' | 'open';
function fateOf(history: History, feature: string, year: string): Fate {
  if (!(year in history.in)) return 'open';
  const step = history.steps.find((s) => s.year === year);
  if (step?.added.includes(feature)) return 'new';
  if (step?.removed.includes(feature)) return 'gone';
  if (step && feature in step.changed) return 'changed';
  const next = history.steps.findLast((s) => s.year > year && [...s.added, ...s.removed].includes(feature));
  const there = next ? next.removed.includes(feature) : rowsOf(history, newestOf(history)).some((row) => row.feature === feature);
  return there ? 'same' : 'none';
}

const satexModel = {
  unpacked, options, SWITCHES, last, anchor, placed, yearsOf, newestOf, rowsOf, familiesOf, kin, boxesOf, arcsOf, latex, csv, fateOf,
};
declare global {
  interface Window { satexModel: typeof satexModel }
}
self.satexModel = satexModel;
