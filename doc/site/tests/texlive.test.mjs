import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';
import { test } from './harness.mjs';

const T = self.satexTexlive;
const SCRIPTS = fileURLToPath(new URL('../../../scripts', import.meta.url));
const python = (code, ...args) => execFileSync('python3', ['-c', `import sys; sys.path.insert(0, ${JSON.stringify(SCRIPTS)}); ${code}`, ...args], { env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });

function data() {
  const dir = mkdtempSync(join(tmpdir(), 'tl-'));
  process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
  python('import test_tlpdb_site as t, tlpdb_site as s; t.lists(sys.argv[1]); s.write(t.SATEX, sys.argv[1], sys.argv[1] + "/out")', dir);
  const json = (name) => JSON.parse(readFileSync(join(dir, 'out', name), 'utf8'));
  return Object.assign(json, { names: () => readdirSync(join(dir, 'out')).filter((name) => name.endsWith('.json')) });
}

test('texlive: the lists script', () => {
  execFileSync('python3', ['-m', 'unittest', 'discover', '-s', SCRIPTS, '-p', 'test_tlpdb_site.py'], { stdio: 'pipe', env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });
});

test('texlive: the store finds a file by itself, one in a shard, and says what is gone', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'tl-')), real = globalThis.fetch;
  process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
  const files = '{"index.json": b"[1]", "p/a.json": b"[2]", "p/μ~b.json": b"[3]", "m/big.json": json.dumps(list(range(20000))).encode()}';
  const code = `import json, pathlib; from pkgdb import shards; print(shards.written(${files}, pathlib.Path(sys.argv[1], "data")))`;
  const manifest = String(python(code, dir)).trim(), asked = [];
  let gone = 0;
  globalThis.fetch = async (url) => {
    asked.push(url);
    const at = fileURLToPath(url);
    return existsSync(at) ? new Response(readFileSync(at)) : new Response('', { status: 404 });
  };
  try {
    const data = T.store(new URL(`data/${manifest}`, pathToFileURL(`${dir}/`)).href, () => gone++);
    assert.deepEqual(await data.get('index.json'), [1]);
    assert.deepEqual(await Promise.all([data.get('p/a.json'), data.get('p/μ~b.json')]), [[2], [3]]);
    assert.equal((await data.get('m/big.json')).length, 20000, 'a large one has no shard');
    assert.deepEqual([await data.get('p/none.json'), await data.get('none.json'), gone], [null, null, 0]);
    const before = asked.length;
    await data.get('p/a.json');
    assert.equal(asked.length, before, 'each shard once');
    const other = T.store(new URL(`data/${manifest}`, pathToFileURL(`${dir}/`)).href, () => gone++);
    const { one } = JSON.parse(readFileSync(join(dir, 'data', manifest)));
    writeFileSync(join(dir, 'data', `${one['index.json']}.bin`), readFileSync(join(dir, 'data', `${one['m/big.json']}.bin`)).subarray(0, 900));
    await assert.rejects(other.get('index.json'), 'one that is cut is an error');
    rmSync(join(dir, 'data', `${one['m/big.json']}.bin`));
    await assert.rejects(other.get('m/big.json'));
    assert.equal(gone, 1);
    assert.deepEqual(await other.get('p/a.json'), [2], 'the others are still there');
  } finally {
    globalThis.fetch = real;
  }
});

test('texlive: a search reads the names that begin so, not those of all packages', async () => {
  const files = JSON.parse(python(`import json; from pkgdb import letters
used = {"\\\\tikz": 9, "env:table": 8, "\\\\Tab": 1} | {f"\\\\t{b}{n}": 1 for b in "abcdefgh" for n in range(4000)}
print(json.dumps(letters.split("n", {name: [n] for name, n in used.items()}, lambda name: -used[name])))`));
  const asked = [], data = {
    under: async (start) => Object.keys(files).filter((name) => name.startsWith(start)),
    get: async (name) => { asked.push(name); return files[name] ?? null; },
  };
  const names = new T.Letters(data, 'n');
  assert.equal(await names.read(['tikz'], true), true);
  assert.deepEqual(names.values['\\tikz'], [9]);
  assert.equal(await names.read(['tikz'], true), false, 'nothing twice');
  await names.read(['Tab'], true);
  assert.ok(asked.length < 6 && !names.more('Tab'), asked.join());
  const begin = (of) => Object.keys(of).filter((name) => /^(\\|env:)tab/i.test(name)).length;
  assert.equal(begin(names.values), Object.values(files).reduce((sum, of) => sum + begin(of), 0), 'all of a beginning');
  await names.read(['t'], true);
  assert.ok(names.more('t') && asked.length < 6, 'of too many the most used, and it says so');
});

test('texlive: a name is found by three letters inside, also one with a typo', () => {
  const names = ['toprule', 'midrule', 'rule', 'section', 'includegraphics', 'top@rule', 'ab'];
  const files = JSON.parse(python(`import json; from pkgdb import letters
print(json.dumps(letters.inside({f"{chr(92)}{n}": [1] for n in json.loads(sys.argv[1])}, lambda name: 0)))`, JSON.stringify(names)));
  const found = (typed) => [...new Set(T.groupsOf(typed).flatMap((group) => Object.keys(files[`g/${group}.json`] ?? {})))];
  assert.deepEqual(found('rule').sort(), ['\\midrule', '\\rule', '\\toprule'], 'internal ones are left out');
  assert.ok(['topruel', 'tpprule', 'toprul'].every((typed) => found(typed).includes('\\toprule')));
  assert.ok(found('includgraphics').includes('\\includegraphics'));
  assert.ok(T.groupsOf('includegraphics').length <= 5);
});

test('texlive: of names with the word inside, one that is little more than it comes before a longer one of a more used package', () => {
  const { d } = real(), [much, less] = [...d.packages].sort((a, b) => b.needed - a.needed).filter((p) => p.name !== 'latex');
  const names = { '\\footnoterule': [much.at], '\\toprule': [less.at], '\\rule': [much.at] };
  assert.deepEqual(T.groups(T.named(d, '\\rule', names)).map((g) => [g.name, !!g.near]), [['\\rule', false], ['\\toprule', true], ['\\footnoterule', true]]);
});

test('texlive: search, chips and changes', () => {
  const json = data(), d = T.decode(json('index.json'), json('files.json'), json('short.json'));
  const got = (q, chips = [], x = {}) => T.search(d, q, chips, x).map((h) => h.p.name);
  assert.deepEqual(got('newname'), ['newname']);
  assert.deepEqual(got('both.sty'), ['newname', 'oldname'], 'a file finds its package, what the newest release has first');
  assert.deepEqual(got('two lines'), [], 'long descriptions only once loaded');
  assert.deepEqual(got('two lines', [], { text: { kept: 'Long text of two lines.' } }), ['kept']);
  assert.deepEqual(got('', [['new', '2020']]), ['newname', 'odd']);
  assert.deepEqual(got('', [['gone', '2020']]), ['gone', 'oldname']);
  assert.deepEqual(got('cha', [['topic', 'maths'], ['license', 'lppl']]), ['changed']);
  assert.equal(T.shard('kept', d.shards), Number(python('from pkgdb.schema import shard_of; print(shard_of("kept"))')));
});

const F = JSON.parse(readFileSync(new URL('./fixtures/texlive-search.json', import.meta.url), 'utf8'));
const ENGINES = [['latex', ['pdflatex', 'xelatex', 'lualatex', 'platex', 'uplatex'], 1], [
  'plain',
  ['tex', 'luatex'],
  1,
], ['context', ['context'], 0]];
const columns = (pairs) => [pairs.map((p) => p[1]), pairs.map((p) => p[0])];
const real = () => {
  const rest = F.rest.split(' '), d = T.decode({ ...F.index, packages: [...F.index.packages, ...rest.map((n) => [n, 0, 0, [], [], 0, 3, 3])] }, ...columns(F.short)), at = (n) => d.byName.get(n).at;
  const names = { '\\+fbox': [at('pgf')], '\\fbox': [at('fbox'), at('latex')], '\\section': [at('latex')], '\\toprule': [at('booktabs')], '\\tikz': [at('pgf')], '\\tikzset': [at('pgf')], '\\xmakefirstuc': [at('caption')], 'env:tabularx': [at('tools')], 'env:tikzcd': [at('tikz-cd')], 'env:algorithm': [at('algorithms'), at('algorithm2e')] };
  return { d, x: { names, text: { ...F.text, efbox: 'An \\fbox with options.' } } };
};

const FIRST = {
  tikz: 'pgf', TikZ: 'pgf', 'tikz.sty': 'pgf', '\\usepackage{tikz}': 'pgf', '\\usepackage[all]{hyperref}': 'hyperref', '\\documentclass{scrartcl}': 'scrartcl', pgf: 'pgf', tikzcd: 'tikz-cd', 'tikz-cd': 'tikz-cd',
  amsmath: 'amsmath', 'ams math': 'amsmath', amssymb: 'amsfonts', amsthm: 'amsthm', graphicx: 'graphicx', graphics: 'graphics', hyperref: 'hyperref', hyperrref: 'hyperref', hyperef: 'hyperref', HyperRef: 'hyperref',
  beamer: 'beamer', beemer: 'beamer', 'beamer.cls': 'beamer', booktabs: 'booktabs', tabularx: 'tabularx', array: 'array', longtable: 'longtable', xcolor: 'xcolor', color: 'color', geometry: 'geometry', babel: 'babel', fontspec: 'fontspec',
  inputenc: 'inputenc', 'article.cls': 'latex', koma: 'koma-script', scrartcl: 'scrartcl', memoir: 'memoir', biblatex: 'biblatex', natbib: 'natbib', clevref: 'cleveref', siunitx: 'siunitx', siunix: 'siunitx', tcolorbox: 'tcolorbox', algorithmic: 'algorithms',
  expl3: 'expl3', xparse: 'xparse', subcaption: 'subcaption', 'fancy header': 'fancyhdr', 'commutative diagrams': 'commutative-diagrams', 'multi row': 'multirow', mircotype: 'microtype', fbox: 'fbox',
  '\\fbox': 'latex', '\\section': 'latex', '\\toprule': 'booktabs', '\\tikzset': 'pgf', '\\begin{tabularx}': 'tools', 'env:tikzcd': 'tikz-cd', toprule: 'booktabs',
};
test('texlive: the first hit is the package meant', () => {
  const { d, x } = real(), wrong = [];
  assert.ok(Object.keys(FIRST).length >= 40);
  for (const [q, want] of Object.entries(FIRST)) {
    const hits = T.search(d, q, [], x);
    if (hits[0]?.p.name !== want) wrong.push(`${q}: ${hits.slice(0, 3).map((h) => h.p.name)} for ${want}`);
  }
  assert.deepEqual(wrong, []);
});

test('texlive: a hit says why', () => {
  const { d, x } = real(), why = (q) => T.search(d, q, [], x)[0].why;
  assert.equal(why('tikz'), 'package, part of pgf');
  assert.equal(T.search(d, 'tikz', [], x)[0].as, 'tikz');
  assert.equal(why('tabularx'), 'package, part of tools');
  assert.equal(why('\\fbox'), 'defines \\fbox');
  assert.equal(why('beemer'), 'similar name');
  assert.equal(why('hyperref'), '');
  const all = T.search(d, '\\fbox', [], x).map((h) => h.why);
  assert.ok(all.length > 1 && all.slice(1).every((w) => /^(\\fbox named in its description(, not analyzed yet)?|defines \\fbox)$/.test(w)), 'who mentions it comes after');
  assert.deepEqual(T.named(d, '\\tikz', x.names).map((h) => [h.name, h.p.name]), [['\\tikz', 'pgf'], ['\\tikzset', 'pgf']]);
});

test('texlive: over all of CTAN the exact name comes before a prefix, a prefix before text', () => {
  const { d, x } = real();
  assert.ok(d.packages.length > 7000, `${d.packages.length} rows`);
  for (const [q, name] of [['tikz', 'tikz'], ['beamer', 'beamer'], ['biblatex', 'biblatex'], ['amsmath', 'amsmath'], ['hyperref', 'hyperref']]) {
    const hits = T.search(d, q, [], x), shown = (h) => (h.as ?? h.p.name).toLowerCase(), starts = hits.map((h) => shown(h).startsWith(q));
    assert.equal(shown(hits[0]), name, q);
    const text = hits.findIndex((h) => !shown(h).includes(q) && !h.p.files.some((f) => f.includes(q)));
    assert.ok(starts.filter(Boolean).length > 1 || q === 'hyperref', q);
    assert.ok(text < 0 || starts.lastIndexOf(true) < text, `${q}: ${hits.slice(0, 12).map(shown)}`);
  }
});

test('texlive: a package that was not linted has unknown findings', () => {
  const row = (n, sat) => [n, 1, 0, [], [], 1, 0, 0, 0, sat], d = T.decode({ years: [2026], topics: [], licenses: [], releases: [], stats: {}, shards: 1, packages: [row('a', [5, null, 0]), row('b', [5, 0, 90]), row('c', 0)] }, ['a.sty', 'b.sty', 'c.sty']);
  const list = (v) => T.search(d, '', [['has', v]], {}).map((h) => h.p.name);
  assert.deepEqual([list('clean'), list('unlinted'), list('open')], [['b'], ['a'], ['c']]);
});

test('texlive: chips of a distribution and of the releases since a year', () => {
  const row = (n, years, where, ships) => [n, years, 0, [], [], 1, 0, where, 0, 0, 0, ships], d = T.decode({ years: [2025, 2026], topics: [], licenses: [], releases: [], stats: {}, shards: 1, dists: [{ name: 'TeX Live', key: 'texlive' }, { name: 'MiKTeX', key: 'miktex' }], packages: [row('a', 3, 0, 1), row('b', 2, 0, 0), row('c', 0, 3, 1)] }, ['', '', '']);
  const list = (...chips) => T.search(d, '', chips, {}).map((h) => h.p.name).sort();
  assert.deepEqual(list(['ships', 'miktex']), ['a', 'c']);
  assert.deepEqual(list(['ships', 'miktex'], ['lacks', 'texlive']), ['c']);
  assert.deepEqual(list(['since', '2025']), ['b']);
});

test('texlive: words find packages by what their text says, typos too', () => {
  const { d, x } = real(), wrong = [];
  const ASKED = {
    'draw trees': ['forest', 'qtree'], 'chemical formulas': ['mhchem', 'chemformula'], 'two column layout': ['adjmulticol'], 'crossword puzzle': ['crossword', 'crosswrd'], 'gantt chart': ['pgfgantt'],
    'highlight source code': ['minted', 'listings'], 'exam questions': ['exams'],
  };
  for (const [q, want] of Object.entries(ASKED)) { const five = T.search(d, q, [], x).slice(0, 5).map((h) => h.p.name); for (const w of want) if (!five.includes(w)) wrong.push(`${q}: ${five}, not ${w}`); }
  assert.deepEqual(wrong, []);
  const five = (q) => T.search(d, q, [], x).slice(0, 5).map((h) => h.p.name);
  for (const [typo, q] of [['bibliograhy styles', 'bibliography styles'], ['chemcal formulas', 'chemical formulas'], ['crosword puzle', 'crossword puzzle']]) assert.deepEqual(five(typo), five(q), typo);
  const chess = T.search(d, 'chess', [], x);
  assert.equal(chess[0].p.name, 'chess');
  assert.ok(chess[1].p.name.startsWith('chess'), 'names before text');
  assert.equal(T.search(d, 'hyperef', [], x)[0].p.name, 'hyperref');
});

test('texlive: a hit from text marks the words, also those of the index', () => {
  const { d, x } = real();
  assert.equal(T.passage(d, 'draw trees', x, 'Drawing <binary> trees.'), '<mark>Drawing</mark> &lt;binary&gt; <mark>trees</mark>.');
  assert.match(T.passage(d, 'bibliograhy', x, `${'x y '.repeat(80)}A bibliography of all.`), /^… .*A <mark>bibliography<\/mark> of all\.$/);
  assert.equal(T.passage(d, 'draw trees', x, 'Nothing here.'), undefined);
  const at = d.byName.get('booktabs').at, index = { vocab: ['xylograph'], posts: { xylograph: [at, 6] } };
  assert.deepEqual(T.search(d, 'xylogrph', [], { ...x, index }).map((h) => h.p.name), ['booktabs']);
  assert.deepEqual(T.search(d, 'xylograph', [], x), []);
});

test('texlive: the stems the index is made with', () => {
  const STEMS = { drawing: 'draw', trees: 'tre', formulas: 'formula', formulae: 'formula', columns: 'column', bibliographies: 'bibliography', styles: 'styl', chess: 'chess', setting: 'set', boxes: 'box', analysis: 'analysis', 'Übung': 'ubung' };
  assert.deepEqual(Object.fromEntries(Object.keys(STEMS).map((w) => [w, T.stem(w)])), STEMS);
});

test('texlive: a kind has one shape and what it says one colour', () => {
  assert.equal(T.hue(['tagging', 'compatible']).split(' ')[2], T.hue(['topic', 'tagged-pdf']).split(' ')[2]);
  assert.equal(T.hue(['format', 'lualatex']).split(' ')[2], T.hue(['engine', 'lualatex']).split(' ')[2]);
  assert.notEqual(T.hue(['format', 'latex']), T.hue(['format', 'context']));
  const shape = (...c) => T.hue(c).split(' ')[1];
  assert.equal(new Set([['kind', 'class'], ['format', 'latex'], ['engine', 'XeTeX'], ['ships', 'miktex'], ['new', '2026'], ['has', 'findings'], ['topic', 'maths']].map((c) => shape(...c))).size, 7, 'a shape a group');
  assert.equal(shape('state', 'ctan'), shape('ships', 'miktex'), 'one group, one shape');
  const { d } = real(), group = T.filterGroups({ ...d, dists: [{ key: 'texlive', name: 'TeX Live' }] }, []).find((g) => g.name === 'Distribution');
  assert.ok(group.filters.every((f) => f.of[3].includes(`tl-${group.shape} `)), 'the chips wear what their group does');
  assert.deepEqual(['font-otf', 'pgf-tikz', 'chemistry', 'japanese', 'tagged-pdf-incompatible', 'no-such'].map(T.group), ['fonts', 'graphics', 'science', 'languages', 'not tagged', 'other']);
});

test('texlive: cards fill their rows', () => {
  for (let n = 1; n < 14; n++) for (let most = 1; most <= Math.min(n, 5); most++) {
    const row = T.shares(n, most), even = T.shares(n, most, true);
    assert.equal(row.reduce((a, b) => a + b), n);
    assert.ok(row.every((k) => k <= most) && (n < 3 || most < 3 || !row.includes(1)), `${n} in ${most}: ${row}`);
    assert.equal(new Set(even).size, 1);
  }
});

test('texlive: chips of one kind widen, of two kinds narrow', () => {
  const { d } = real(), n = (...c) => T.search(d, '', c).length, topics = ['maths', 'graphics'];
  const [a, b] = topics.map((t) => n(['topic', t])), both = n(['topic', topics[0]], ['topic', topics[1]]);
  assert.ok(a && b && both >= Math.max(a, b) && both <= a + b);
  assert.ok(n(['topic', 'maths'], ['license', 'lppl1.3']) <= a);
  const lists = { rules: { r: [0, 1] } };
  assert.equal(T.search(d, '', [['rule', 'r']], { lists }).length, 2);
  assert.equal(T.search(d, '', [['rule', 'r']], { lists: null }).length, 0);
});

test('texlive: the box offers the filters the words name', () => {
  const { d, x } = real(), s = (q, chips = []) => T.offers(d, q, chips, x).map((c) => c.join());
  assert.ok(s('maths').includes('topic,maths'));
  assert.ok(!s('maths', [['topic', 'maths']]).includes('topic,maths'), 'one already chosen is not offered');
  assert.ok(s('new in 2025').includes('new,2025'));
  assert.deepEqual(s('\\top'), []);
  assert.deepEqual(s(''), [], 'the legend has the ones at hand');
});

test('texlive: a filter taken stays in its place, one that is not at hand joins its group', () => {
  const { d } = real(), of = (...chips) => T.filterGroups(d, chips);
  const group = (l, name) => l.find((g) => g.name === name)?.filters.map((f) => [f.of[1], f.on]);
  const none = of(), taken = of(['kind', 'class'], ['topic', 'chess'], ['license', 'lppl'], ['same', 'loads']);
  assert.deepEqual(group(taken, 'Kind').map((f) => f[0]), group(none, 'Kind').map((f) => f[0]));
  assert.deepEqual(group(taken, 'Kind').filter((f) => f[1]), [['class', true]]);
  assert.deepEqual(group(taken, 'Topic').filter((f) => f[1]), [['chess', true]]);
  assert.equal(group(taken, 'License'), undefined, 'a chip that the box says gets no pill of its own');
  assert.deepEqual(group(taken, 'Same'), [['loads', true]], 'one that it cannot say does');
  const html = T.filterRows(taken, (g) => g.name === 'Topic');
  assert.match(html, /data-filter="kind:class" aria-pressed="true"/);
  assert.match(html, /data-fold="Topic" aria-expanded="false">Topic <small>1 of \d+</);
  assert.deepEqual(html.match(/data-filter="topic:[^"]*/g), ['data-filter="topic:chess'], 'folded, the ones on stay');
});

test('texlive: the chips are engines, each with its programs, and say how many were analyzed', () => {
  const { d } = real(), all = d.packages.filter((p) => p.loads).length, latex = ['latex', ['pdflatex', 'xelatex'], 1];
  const lists = { engines: { pdflatex: { ok: [0] }, pdftex: { ok: [1] }, xelatex: { ok: [0] } } };
  const programs = [['pdfTeX', ['pdftex', 'pdflatex'], 2], ['XeTeX', ['xetex', 'xelatex'], 1], ['pTeX', ['ptex', 'platex'], 0]];
  const groups = (answered, ...chips) => T.filterGroups({ ...d, engines: [latex], programs, stats: { ...d.stats, answered } }, chips, lists);
  const header = (answered, ...chips) => /Engine <small>([^<]*)/.exec(T.filterRows(groups(answered, ...chips), () => false))[1];
  assert.equal(header(21), '21 analyzed so far');
  assert.equal(header(21, ['engine', 'XeTeX']), '1 on, 21 analyzed so far');
  assert.equal(header(all), '2');
  const marks = groups(all).find((g) => g.name === 'Engine').filters;
  assert.deepEqual(marks.map((f) => [f.of[1], !!f.unasked]), [['pdflatex', false], ['xelatex', false]]);
  const more = T.filterGroups({ ...d, engines: [latex, ['plain', ['pdftex', 'ptex'], 1]] }, [], lists), rows = T.filterRows(more, () => false);
  assert.deepEqual(more.find((g) => g.name === 'Engine').filters.map((f) => [f.of[1], !!f.unasked]), [['pdflatex', false], ['xelatex', false], ['pdftex', false], ['ptex', true]], 'every program has its chip');
  assert.match(rows, /data-filter="engine:ptex"[^>]*title="pTeX: TeX for Japanese/, 'a name says what it is');
  assert.match(rows, /data-filter="engine:ptex"[^>]*>pTeX <small>0 analyzed</);
  const folded = T.filterRows(groups(all, ['engine', 'xelatex']), (g) => g.name !== 'Kind');
  assert.match(folded, /data-filter="engine:xelatex"/, 'a filter that is on stays in sight');
  assert.doesNotMatch(folded, /engine:pdflatex|any within/);
});

test('texlive: the chosen columns in their order, sorting with the unknown last both ways', () => {
  const { d, x } = real(), some = d.packages.slice(0, 6).map((p, i) => ({ ...p, year: [2024, 0, 2019, 2026, 0, 2022][i], changed: i === 3 ? 20500 : null, where: i === 1 ? 3 : i === 2 ? 2 : 0, present: i === 2 ? 3 : p.present }));
  const hits = some.map((p) => ({ p, tier: 0, why: '' })), by = (sort) => T.sorted(d, hits, sort).map((h) => some.indexOf(h.p));
  assert.deepEqual(by('changed'), [2, 5, 0, 3, 1, 4]);
  assert.deepEqual(by('-changed'), [3, 0, 5, 2, 1, 4]);
  assert.deepEqual(T.moved(['a', 'b', 'c'], 'c', -1), ['a', 'c', 'b']);
  assert.deepEqual(T.moved(['a', 'b', 'c'], 'a', -1), ['a', 'b', 'c']);
  assert.deepEqual(T.moved(['a', 'b', 'c'], 'z', 1), ['a', 'b', 'c']);
  const found = T.find(d, '', [], { cols: ['size', 'license', 'nothing'] }, '-changed');
  assert.deepEqual(found.cols.map((c) => c[0]), ['size', 'license', 'changed'], 'what the address sorts by shows too');
  assert.deepEqual(T.find(d, '', [], x, '').cols.map((c) => c[0]), ['engines', 'changed', 'cmds', 'day', 'size']);
  const html = T.rows(d, { ...found, hits }, {}, 0, 6);
  assert.match(html, /data-l="last change">2019</, 'a year where no day is known');
  assert.match(html, /data-l="last change">16 Feb 2026</);
  assert.match(html, />only on CTAN</);
  assert.match(html, />gone since 2021</);
  assert.doesNotMatch(html, /tl-c-state/);
  assert.match(T.picker(['size']), /data-col="size" draggable="true"><label><input type="checkbox" checked>/);
  assert.match(T.picker(['size']), /data-col="engines"><label><input type="checkbox"> /);
});

test('texlive: a mark for every program, grouped by format', () => {
  const { d } = real(), p = { ...d.packages[0], where: 0, loads: 3, cmds: 2 }, e = { ...d, engines: [['latex', ['pdflatex', 'platex'], 1], ['plain', ['ptex', 'uptex', 'euptex'], 1]] };
  const found = T.find(e, '', [], { cols: ['engines'] }, ''), lists = { engines: { ptex: { ok: [p.at] }, uptex: { fails: [p.at] } } };
  const html = T.rows(e, { ...found, hits: [{ p, tier: 0, why: '' }] }, { lists }, 0, 1);
  assert.deepEqual([...html.matchAll(/<i class="tl-e-(\w+)"[^>]*>([^<]*)</g)].map((m) => `${m[2]} ${m[1]}`), ['pdf ask', 'p ask', 'p ok', 'up bad', 'e-up ask']);
  assert.match(html, /aria-label="[^"]* upTeX"/);
});

test('texlive: a value is asked for, left out or neither, and formats and programs stand in one group', () => {
  const { d } = real(), e = { ...d, engines: [['latex', ['pdflatex', 'xelatex'], 1], ['plain', ['tex'], 1]] };
  const of = (chips, needles) => ({ groups: T.filterGroups(e, chips), html: T.filterRows(T.filterGroups(e, chips), () => false, needles) });
  const value = (chips, k, v) => of(chips).groups.flatMap((g) => g.filters).filter((f) => f.of[0] === k && f.of[1] === v);
  const step = (text, chips, k, v, out) => T.stepped(text, chips, value(chips, k, v), out);
  assert.deepEqual(step('tikz', [], 'kind', 'font', false), { text: 'tikz kind:font', chips: [] });
  assert.deepEqual(step('tikz', [], 'kind', 'font', true), { text: 'tikz -kind:font', chips: [] });
  assert.deepEqual(step('tikz', [['kind', 'font']], 'kind', 'font', true).chips, [], 'left out instead of asked for');
  assert.deepEqual(step('tikz', [['kind', '!font']], 'kind', 'font', true), { text: 'tikz', chips: [] }, 'a second time takes it back');
  const out = of([['kind', '!font']]);
  assert.match(out.html, /data-filter="kind:font" aria-pressed="false" data-excluded aria-label="without Fonts"/);
  assert.match(out.html, />not <s>Fonts<\/s>/);
  assert.equal(out.html.match(/data-filter="kind:font"/g).length, 1, 'one control for a value');
  assert.ok(out.groups.every((g) => g.name !== 'Format'));
  const engine = of([]).groups.find((g) => g.name === 'Engine');
  assert.deepEqual(engine.filters.map((f) => `${f.row} ${f.of[1]}`), ['latex pdflatex', 'latex xelatex', 'plain tex']);
  assert.match(of([]).html, /data-format="latex" data-all-of="Engine" aria-pressed="false"[^>]*>LaTeX</);
  assert.ok(of([['format', 'latex']]).groups.find((g) => g.name === 'Engine').filters.some((f) => f.of[0] === 'format' && f.on), 'an old link shows its chip there');
});

test('texlive: a program stays the program it is, its family is written with its capitals', () => {
  const { d } = real(), e = { ...d, engines: [['latex', ['pdflatex'], 1], ['plain', ['pdftex'], 1]], programs: [['pdfTeX', ['pdftex', 'pdflatex'], 1]] };
  const of = (text) => JSON.stringify(T.read(e, text).uses);
  assert.match(of('engine:pdftex'), /"pdftex"/);
});

test('texlive: a command of another case never stands before the letters as typed', () => {
  const { d } = real(), of = (names) => T.named(d, '\\draw', Object.fromEntries(names.map((n) => [n, [0]]))).map((h) => h.name);
  assert.deepEqual(of(['\\Draw', '\\drawline']), ['\\drawline', '\\Draw']);
  assert.deepEqual(of(['\\Draw', '\\drawline', '\\draw']), ['\\draw', '\\drawline', '\\Draw']);
});

test('texlive: a command says where alone it works, in its row and in the search', () => {
  const { d } = real(), sat = { analyzed: {}, cmds: [{ n: '\\draw', use: '\\draw', in: ['tikzpicture', '\\tikz'] }, { n: '\\everywhere' }] };
  const html = T.pkg(d, d.byName.get('hyperref'), { v: [], r: [] }, sat).html;
  assert.equal(html.match(/in tikzpicture, \\tikz\{…\}/g)?.length, 1);
  const row = (x) => T.line({ name: '\\draw', by: [d.packages[0]] }, x);
  assert.match(row({ inside: { '\\draw': { [d.packages[0].at]: ['tikzpicture'] } } }), /in tikzpicture/);
  assert.doesNotMatch(row({}), /in tikzpicture/);
});

test("texlive: a command's detail shows the options of the key families it reads", () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const keys = [{ n: '/tikz/line width', kind: 'code', type: 'length', default: '0.4pt', doc: 'Width of a line.' }, { n: '/tikz/align', kind: 'code', type: 'choice' }, { n: '/tikz/align/left', kind: 'code' }, { n: '/pgf/other', kind: 'code' }, ...Array.from({ length: 30 }, (_, i) => ({ n: `/tikz/k${i}`, kind: 'code' }))];
  const sat = { analyzed: {}, keys, cmds: [{ n: '\\draw', use: '\\draw', fam: ['/tikz'] }, { n: '\\fill', use: '\\fill', fam: ['/tikz'] }, { n: '\\other', use: '\\other' }] };
  const html = T.pkg(d, p, { v: [], r: [] }, sat, '', '\\draw').html, shown = html.slice(html.indexOf('tl-taken'), html.indexOf('<details><summary>All'));
  assert.match(shown, /line width<\/b>[\s\S]*⟨length⟩[\s\S]*default: 0\.4pt[\s\S]*Width of a line\./);
  assert.equal(shown.match(/class="tl-key"/g).length, 6, 'the first few, the documented one before them');
  assert.match(html, /All 32 options<\/summary><input [^>]*aria-label="filter the options of \\draw"/);
  assert.doesNotMatch(html.slice(html.indexOf('tl-taken')), />other</, 'another family');
  assert.match(T.pkg(d, p, { v: [], r: [] }, sat).html, /id="c-%5Cfill"[\s\S]*?>32 options<\/a>/, 'a row links to its options');
  assert.deepEqual([T.askedOption('\\draw['), T.askedOption('\\draw[red, line w'), T.askedOption('draw'), T.askedOption('\\draw[a]b')], [{ name: '\\draw', typed: '' }, { name: '\\draw', typed: 'line w' }, null, null]);
  const asked = T.optionsView(p, sat.cmds[0], T.optionsOf(sat, sat.cmds[0]), 'line w').html;
  assert.match(asked, /class="tl-n">1<[\s\S]*class="tl-sig"[\s\S]*line width/);
  // a pack made before the families were asked: the package's keys, not told as the command's
  assert.match(T.optionsView(p, sat.cmds[2], keys, 'line', false).html, /Keys of hyperref [\s\S]*takes is not known yet[\s\S]*line width/);
  assert.match(T.optionsView(p, sat.cmds[0], T.optionsOf(sat, sat.cmds[0]), 'zz').html, /No option has <code>zz<\/code>/);
});

test('texlive: the home of a name several packages define follows from who takes it over, its manual and its use', () => {
  const [pgf, seq, upca] = ['pgf', 'spectralsequences', 'upca'].map((name, at) => ({ name, at, short: '', needed: 0 }));
  const g = { name: '\\draw', by: [pgf, seq, upca] }, sigs = new Map([['pgf', new Map([['\\draw', { n: '\\draw', man: 1 }]])], ['upca', new Map([['\\draw', { n: '\\draw', use: '\\draw[⟨x⟩]' }]])]]);
  const html = T.line(g, { sigs, loads: new Map([['spectralsequences', new Set(['pgf'])]]) });
  const by = [...html.matchAll(/class="tl-by"><span class="tl-p"><a [^>]*>([^<]*)</g)].map((m) => m[1]);
  assert.deepEqual(by, ['pgf', 'upca'], 'pgf alone first, though only upca has a usage');
  assert.match(html, /tl-users"><span class="muted">also in<\/span> <span class="tl-p"><a [^>]*>spectralsequences</);
  const manual = T.line({ name: '\\x', by: [upca, pgf] }, { sigs: new Map([['upca', new Map([['\\x', { n: '\\x' }]])], ['pgf', new Map([['\\x', { n: '\\x', man: 1 }]])]]) });
  assert.ok(manual.indexOf('>pgf<') < manual.indexOf('>upca<'), 'of those loaded as often, the one with the manual');
});

test('texlive: how a file is loaded, what it asks for and what it launches', () => {
  const { d: all } = real(), d = { ...all, engines: [['latex', ['pdflatex'], 1]] }, p = d.byName.get('hyperref'), x = { v: [], r: [], engines: { pdflatex: 'fails: no' } };
  const sat = { analyzed: {}, main: 'hyperref.sty', via: { 'hyperref.sty': '\\usepackage{a}\n\\usepackage{hyperref}', 'x.utils.sty': '\\useforestlibrary{x}' }, programs: { run: ['inkscape'], asks: true, allowed: false } };
  const said = (s) => T.pkg(d, p, x, s).html;
  assert.match(said(sat), /\\usepackage\{a\}/);
  assert.match(said(sat), /Loaded with \\useforestlibrary<\/h3>[\s\S]*?c=file%3Ax\.utils\.sty">x</);
  assert.match(said(sat), /runs programs: inkscape/);
  assert.match(said(sat), /has=beyond/);
  assert.match(said({ ...sat, via: {}, demands: 'Needs X' }), /asks for something first/);
  const lists = { programs: { runs: [p.at], allowed: [], beyond: [p.at] } };
  assert.deepEqual(T.search(d, '', [['has', 'beyond']], { lists }).map((h) => h.p.name), ['hyperref']);
});

test('texlive: a pattern that searched only some of the command names says so', () => {
  const { d } = real(), html = (q, cut) => T.results(d, q, [], { names: {}, cut }, '', 10).html;
  assert.match(html('/foo.*bar/', true), /only in the names loaded so far/);
  assert.doesNotMatch(html('/foo.*bar/', false), /loaded so far/);
  assert.doesNotMatch(html('tikz', true), /loaded so far/);
});

test('texlive: a name that means something else inside, environments, and what was not tried', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const sat = { analyzed: {}, untried: 2, cmds: [
    { n: '\\fill', use: '\\fill' }, { n: '\\fill', use: '\\fill', in: ['tikzpicture'], again: 1 },
    { n: '\\item', use: '\\item', also: ['itemize'] }, { n: 'env:tcolorbox', k: 'environment', use: '\\begin{tcolorbox}' },
  ] };
  const html = T.pkg(d, p, { v: [], r: [] }, sat).html, ids = [...html.matchAll(/ id="(c-[^"]*)"/g)].map((m) => m[1]);
  assert.equal(new Set(ids).size, ids.length, 'no anchor twice');
  assert.match(html, /means something else in itemize/);
  assert.match(html, /2 commands with an argument were not tried/);
  assert.match(html, /id="s-environments"[\s\S]*\\begin\{tcolorbox\}/);
  const [a, b] = d.packages, row = T.line({ name: '\\fill', by: [a, b] }, { inside: { '\\fill': { [b.at]: ['tikzpicture'] } } });
  assert.match(row, new RegExp(`>${b.name}</a> <span class="tl-where">in tikzpicture<`));
  assert.doesNotMatch(row, new RegExp(`>${a.name}</a> <span`));
});

test('texlive: tagged PDF in four words, unknown is not unsupported', () => {
  const { d } = real(), topics = ['tagged-pdf', 'tagged-pdf-partially', 'tagged-pdf-incompatible'];
  const e = { ...d, topics: [...d.topics, ...topics], packages: d.packages.slice(0, 8).map((p, i) => ({ ...p, at: i, files: i === 7 ? [] : ['a.sty'], topics: i < 3 ? [d.topics.length + i] : [] })) };
  const lists = { tagging: { incompatible: [3], 'partially-compatible': [0], unknown: [4] } }, at = (v, l) => T.search(e, '', [['tagging', v]], { lists: l }).map((h) => h.p.at).sort();
  assert.deepEqual(['supported', 'partly', 'unsupported', 'unknown'].map((v) => at(v, {})), [[0], [1], [2], [3, 4, 5, 6]]);
  assert.deepEqual(['supported', 'partly', 'unsupported', 'unknown'].map((v) => at(v, lists)), [[], [0, 1], [2, 3], [4, 5, 6]]);
  assert.equal(T.chipText(e, ['tagging', 'unsupported']), 'tagging not supported');
});

test('texlive: a group with many values has a field to search them', () => {
  const { d } = real(), e = { ...d, topics: Array.from({ length: 30 }, (_, i) => `t-${i}`), packages: d.packages.map((p, i) => ({ ...p, topics: [i % 30] })) };
  const html = (needle) => T.filterRows(T.filterGroups(e, []), (g) => g.name !== 'Topic', { Topic: needle });
  assert.match(html(''), /data-find="Topic"/);
  assert.equal(html('').match(/data-filter="topic:/g).length, 12);
  assert.match(html(''), /tl-rest">\+18</);
  assert.deepEqual(html('t-29').match(/data-filter="topic:[^"]*/g), ['data-filter="topic:t-29']);
  assert.doesNotMatch(html('<x>'), /<x>/);
});

test('texlive: what says nothing yet is not there: a filter without a package, plots of few analyzed ones', () => {
  const { d: all } = real(), d = { ...all, packages: all.packages.map((p) => ({ ...p, finds: null })) };
  const findings = (chips = []) => T.filterGroups(d, chips).find((g) => g.name === 'Facts')?.filters.map((f) => f.of[1]).filter((v) => v === 'findings' || v === 'clean') ?? [];
  assert.ok(T.filterGroups(all, []).some((g) => g.name === 'Facts' && g.filters.some((f) => f.of[1] === 'clean')));
  assert.deepEqual(findings(), []);
  assert.deepEqual(findings([['has', 'findings']]), ['findings'], 'one that is taken can be left');
  const map = { nodes: ['pgf'], used: [9], edges: [], more: [], at: [] }, classes = [['scrartcl.cls', 7], ['beamer.cls', 4], ['article.cls', 1]];
  const of = (answered) => T.overview({ ...d, stats: { ...d.stats, map, classes, answered } });
  const few = of(12), many = of(200), plain = many.html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  assert.ok(!few.plots.map && !/Most used classes/.test(few.html));
  assert.ok(many.plots.map);
  assert.match(plain, /Most used classes scrartcl 7 beamer 4 article 1/);
  assert.match(many.html, /href="#p=scrartcl\.cls"/);
});

test('texlive: any of the filters of a group, each group narrows', () => {
  const { d } = real(), last = String(d.years.at(-1)), n = (...c) => T.search(d, '', c).length;
  const added = n(['new', last]), gone = n(['gone', last]);
  assert.equal(n(['new', last], ['gone', last]), added + gone);
  assert.ok(n(['new', last], ['gone', last], ['kind', 'class']) < added);
});

test('texlive: what changed per package, the breaking first, over all releases', () => {
  const { d } = real(), y = d.years.at(-1), over = (common) => { const data = { ...d, stats: { ...d.stats, sat: { common } } }; return [data, T.overview(data)]; };
  const pairs = [[y - 4, y - 1], [y - 1, y]].map(([from, to]) => ({ from, to, gone: 1, added: 9, lost: 1, altered: 1, grew: 1 })), rows = [['tools', y - 1, y, 0, 0, 5], ['hyperref', y - 4, y - 1, 1, 0, 2], ['hyperref', y - 1, y, 0, 0, 1], ['booktabs', y - 4, y - 1, 0, 1, 0]];
  const [data, { plots, html }] = over({ changes: { packages: 60, pairs, rows } });
  assert.deepEqual(plots.changes.rows.map((m) => m[0]), ['hyperref', 'hyperref', 'booktabs', 'tools'], 'equal ones by use');
  assert.deepEqual(plots.changes.years, d.years, 'every release, also those not analyzed');
  assert.match(html, />3 of 60 packages<\/a>.*−1 gone, 1 with changed arguments.*\+8 new.*not analyzed yet: 2019/);
  assert.deepEqual(T.numbers(plots.changes)[1], ['hyperref', String(y - 4), String(y - 1), 1, 0, 2]);
  for (const w of [300, 900]) {
    const svg = T.drawn(plots.changes, w);
    assert.equal(svg.match(/<a class="tl-col" href="#p=[a-z]+&amp;s=history"/g).length, 4, 'a field per package and pair that changed');
    assert.equal(svg.match(/tl-still/g).length, 2, 'compared and the same');
    assert.ok(svg.includes('>−1<') && svg.includes('>+5<'));
    for (const at of d.years) assert.match(svg, new RegExp(`>(?:${at}|’${String(at).slice(2)})<`));
  }
  assert.ok(!over({ changes: { packages: 60, pairs } })[1].plots.changes && !over({ changes: { packages: 9, pairs, rows } })[1].plots.changes);
  const lists = { common: { changed: { [y - 1]: [7, 8], [y]: [8] } } }, chips = [...new URLSearchParams(/href="#([^"]+)">3 of 60/.exec(html)[1].replaceAll('&amp;', '&'))].filter(([k]) => k === 'same');
  assert.equal(T.search(data, '', chips, { lists }).length, 2);
  assert.equal(T.chipText(data, chips[0]), `commands changed from ${y - 4} to ${y - 1}, of the 60 compared`);
  assert.equal(T.chipText(data, chips[1]), `commands changed in ${y}, of the 60 compared`);
});

test('texlive: a package that does not load is listed by what that says about it', () => {
  const { d } = real(), bad = (message, takes, tex) => ['bad', message, takes, ...tex ? [tex] : []], x = bad('Package x Error: no', '', 'error');
  const names = [['tex', { 2024: null, 2025: x, 2026: x }], ['ours', { 2026: bad('Package x Error: no', '', 'ok') }], ['lua', { 2026: bad('Undefined control sequence \\luatexversion', '', 'error') }],
    ['xe', { 2026: bad('odd', 'XeTeX only', 'error') }], ['fixed', { 2025: x }], ['open', { 2025: x, 2026: null }], ['untold', { 2026: bad('odd', '') }]];
  const loads = { names, years: [2024, 2025, 2026], bad: [0, 3, 5], ok: [0, 0, 0], packages: 50 };
  const html = T.overview({ ...d, stats: { ...d.stats, sat: { common: { loads } } } }).html;
  const list = html.slice(html.indexOf('Packages that do not load in 2026')).split('</section>')[0];
  assert.deepEqual([...list.matchAll(/<h4>(.*?) <span class="tl-n">(\d+)|>(\w+)<\/a> <small>(.*?)<\/small><em>(.*?)<\/em>/g)].map((m) => m.slice(1).filter(Boolean).join(' | ')),
    ['Only SaTeX stops, TeX loads them | 1', 'ours | no | 2026', 'TeX stops too | 1', 'tex | no | 2025–2026',
      'Made for another engine | 2', 'lua | Undefined control sequence \\luatexversion | 2026', 'xe | XeTeX only | 2026']);
  assert.ok(!/fixed|open|untold|<svg/.test(list));
});

test('texlive: what a run found is shown, and what it did not find is not', () => {
  const { d } = real(), html = (s) => T.pkg(d, d.byName.get('hyperref'), { v: [], r: [] }, { cmds: [], works: { [d.years.at(-1)]: 'ok' }, ...s }).html;
  assert.match(html({ shell: true }), /<code>-shell-escape<\/code>/);
  assert.doesNotMatch(html({ shell: null }), /shell-escape/);
  assert.match(html({ changed: [{ n: '\\item' }] }), /Commands it changes<\/h3> <span class="tl-n">1</);
  assert.doesNotMatch(html({ changed: [] }), /Commands it changes/);
  const some = { cmds: [{ n: '\\href' }], issues: [{ k: 'other', t: 'x' }] },
    part = html({ ...some, unchecked: ['signatures', 'lint'] });
  assert.match(html({ cmds: [{ n: '\\href', doc: 'a =`\\toprule`=, b' }] }), /a <code>\\toprule<\/code>, b/);
  assert.match(part, /SaTeX(?:'|&#39;)s findings<\/h3> <span class="tl-n">1, not linted</);
  assert.match(html({ unchecked: ['lint'] }), /SaTeX(?:'|&#39;)s findings<\/h3> <span class="tl-n">not linted</);
  assert.match(html({ ...some, issues: [], lint: [] }), /SaTeX(?:'|&#39;)s findings<\/h3> <span class="tl-n">0<.*None\./s);
  const said = (doc) => /<p>([^]*?)<\/p>/.exec(html({ cmds: [{ n: '\\href', doc }] }).split('id="c-')[1])[1];
  assert.equal(said('such as =`\\midrule` = =`\\addlinespace`[.5em] `\\midrule`=.'), 'such as <code>\\midrule</code> <code>\\addlinespace</code>[.5em] <code>\\midrule</code>.');
  assert.equal(said('set width =`\\x` now'), 'set width =<code>\\x</code> now');
});

const words = (html) => html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
test('texlive: an analysis that did not come is not one that is missing', () => {
  const { d } = real(), p = d.byName.get('hyperref'), said = (cmds) => words(T.pkg(d, { ...p, cmds }, { v: [], r: [] }, null).html);
  assert.match(said(9), /could not be loaded/);
  assert.doesNotMatch(said(null), /could not be loaded/);
});
test('texlive: each engine a package was loaded in says whether it loads', () => {
  const d = { ...real().d, engines: ENGINES },
    p = { ...d.byName.get('hyperref'), loads: 0b001 },
    row = (engines, of = p) => words(T.pkg(d, of, { v: [], r: [], engines }, null).html);
  assert.match(
    row({
      pdflatex: 'fails: Fatal Package x Error: Needs XeTeX.',
      xelatex: 'ok',
      lualatex: 'error: Undefined control sequence.',
    }),
    /pdfLaTeX raises an error XeLaTeX loads LuaLaTeX raises an error pdfLaTeX: Fatal/,
  );
  assert.match(
    row({ pdflatex: 'ok', tex: 'error: No', luatex: 'ok' }),
    /pdfLaTeX loads TeX raises an error LuaTeX loads TeX: No/,
  );
  assert.match(row({ pdflatex: 'open: the 3 token loop' }), /pdfLaTeX cannot be decided pdfLaTeX: the 3 token loop/);
  assert.match(row({ context: 'ok' }, { ...p, loads: 0b100 }), /ConTeXt loads/);
  assert.doesNotMatch(row({ pdflatex: 'ok' }), /ConTeXt/, 'not loaded in it, nothing to say');
  assert.doesNotMatch(row(undefined, { ...p, loads: 0 }), /not checked|not analyzed/i, 'a font has nothing to load');
});

test('texlive: a page says when its package was analyzed and which version', () => {
  const { d } = real(),
    p = d.byName.get('hyperref'),
    says = (analyzed, x = {}) =>
      /<p class="tl-when">(.*?)<\/p>/.exec(T.pkg(d, p, { v: [], r: [], ...x }, analyzed && { cmds: [], analyzed }).html)
        ?.[1].replace(/<[^>]+>/g, '');
  assert.equal(
    says({ day: 20814, by: '0.2.11', version: '1.6', of: 2026 }),
    'Analyzed on 27 Dec 2026 with SaTeX 0.2.11 · version 1.6 from TeX Live 2026',
  );
  assert.equal(says({ by: '0.2.9', of: 2026 }), 'Analyzed with SaTeX 0.2.9, day not recorded · from TeX Live 2026');
  assert.match(
    says({ day: 20814, rev: 5, now: 9 }),
    /An older version than the one shipped now: revision 5, now 9\./,
  );
  assert.match(says({ day: 20814, why: 'stopped after 90 s' }), /not complete: stopped after 90 s/);
  p.cmds = null;
  assert.match(says(null), /^SaTeX has not analyzed this package yet\.$/);
});

test('texlive: packages by the day of their analysis', () => {
  const row = (
    n,
    day,
    loads = 1,
    kind = 0,
  ) => [n, 1, 0, [], [], 1, 0, 0, 0, day ? [1, 0, 0, 5] : 0, 0, 0, 0, kind, 0, loads, day];
  const d = T.decode({
    years: [2026],
    topics: [],
    licenses: [],
    releases: [{ year: 2026, total: 5, added: 0, removed: 0, updated: 0 }],
    stats: {},
    shards: 1,
    kinds: ['package', 'font'],
    engines: ENGINES,
    packages: [row('a', 20814), row('b', 20780), row('c', 0), row('f', 0, 0, 1), row('m', 0, 4)],
  });
  const list = (...c) => T.search(d, '', [c]).map((h) => h.p.name).join('');
  assert.deepEqual([
    list('day', '2026'),
    list('day', '2026-12'),
    list('day', '2026-11-23'),
    list('has', 'open'),
    list('has', 'foreign'),
  ], ['ab', 'a', 'b', 'c', 'm']);
  assert.equal(T.chipText(d, ['day', '2026-11-23']), 'analyzed on 23 Nov 2026');
  assert.equal(
    T.find(d, '', [], {}, '-day').hits.map((h) => h.p.name).join(''),
    'abcfm',
    'the newest first, the unknown last',
  );
  assert.match(
    words(T.overview(d).html),
    /SaTeX analyzed 2 of the 4 with a file to load, last on 27 Dec 2026\s*\. 1 not analyzed yet\s*\. 1 for a format SaTeX does not read/,
  );
});

test('texlive: a description keeps its lists, code its placeholders, a date its line', () => {
  const { d } = real(),
    p = d.byName.get('hyperref'),
    html = (x, s = null, long = '') => T.pkg(d, p, { v: ['1'], r: [], d: ['2020-01-12'], ...x }, s, long).html;
  assert.match(
    html({}, null, 'To mention a few:\n- one\n- two\n\nEnd.'),
    /<p>To mention a few:<\/p><ul><li>one<\/li><li>two<\/li><\/ul><p>End\.<\/p>/,
  );
  assert.match(
    html({}, { cmds: [{ n: '\\href', doc: 'It is `\\k{`⟨a⟩`/.cd,`⟨b⟩`}`, and `x` ⟨c⟩ `y`' }] }),
    /It is <code>\\k\{⟨a⟩\/\.cd,⟨b⟩\}<\/code>, and <code>x<\/code> ⟨c⟩ <code>y<\/code>/,
  );
  const dates = d.years.map(() => '2020-01-12');
  assert.match(html({ d: dates }), /<dd>1 of 12 Jan 2020 in TeX Live 2026</);
  assert.match(html({ d: dates, onCtan: '2' }), /in TeX Live 2026, 2 on CTAN</);
  assert.doesNotMatch(html({ d: dates, onCtan: '1' }), /on CTAN</);
  assert.match(words(html({ tree: [['tex/a', 1]], treeAll: 669 })), /1 of 669 files shown\. Show all/);
});

test('texlive: gone from TeX Live and gone since its newest release are the same packages', () => {
  const row = (n, present, where) => [n, present, 0, [], [], 0, 0, where],
    d = T.decode({
      years: [2025, 2026],
      topics: [],
      licenses: [],
      releases: [],
      stats: {},
      shards: 1,
      packages: [row('a', 3, 0), row('b', 1, 2), row('renamed', 0, 2), row('c', 0, 3)],
    });
  const list = (...c) => T.search(d, '', [c]).map((h) => h.p.name).sort().join();
  assert.equal(list('gone', '2026'), 'b,renamed');
  assert.equal(list('state', 'was'), list('gone', '2026'));
});

test('texlive: commands with the same text stand together, and say where they belong', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const cmds = [{ n: '\\a', doc: 'A rule.' }, { n: '\\b' }, {
    n: '\\c',
    doc: 'A rule.',
  }];
  const html = (on) => T.pkg(d, p, { v: [], r: [] }, { cmds }, '', on).html,
    list = (on) => words(/<ul class="tl-cmds">.*?<\/ul>/s.exec(html(on))[0]);
  assert.equal(list('').trim(), '\\a \\c A rule. \\b');
});

test('texlive: an author is a name, a filter says how many it keeps', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  assert.match(
    words(T.pkg(d, p, { v: [], r: [], authors: [['A. Bee', 0], ['C. Dee', 1]] }, null).html),
    /Authors A\. Bee , C\. Dee (?!,?\s*\d)/,
  );
  const e = { ...d, packages: [...d.packages], programs: [['XeTeX', ['xetex', 'xelatex'], 5]] };
  assert.equal(T.size(e, ['engine', 'XeTeX']), 5, 'the number before the lists are there');
});

test('texlive: links of one kind are told apart', () => {
  const { d } = real(), p = d.byName.get('hyperref'), names = (contact) => [...T.pkg(d, p, { v: [], r: [], contact }).html.matchAll(/class="tl-go"[^>]*>([^<]*)</g)].map((m) => m[1]).filter((t) => t !== 'CTAN');
  assert.deepEqual(names({ repository: 'https://github.com/a/b', bugs: 'https://github.com/a/b/issues' }), ['Repository', 'Issues']);
  assert.deepEqual(names({ repository: 'https://github.com/a/b', home: 'https://gitlab.com/a/b' }), ['GitHub', 'GitLab']);
  assert.deepEqual(names({ repository: 'https://github.com/a/b', home: 'https://github.com/a/c' }), ['GitHub 1', 'GitHub 2']);
  assert.deepEqual(names({ repository: 'https://github.com/a/b', home: 'http://www.github.com/a/b.git/' }), ['Repository']);
});

test('texlive: a range of years reads as one', () => {
  const { d } = real();
  assert.deepEqual(['1-2000', '2005-2010', '2014'].map((v) => T.chipText(d, ['dated', v])), ['last version up to 2000', 'last version of 2005–2010', 'last version of 2014']);
});

test('texlive: the releases are one plot, what is new and removed in numbers', () => {
  const { d } = real(), s = T.overview(d).plots.releases, r = d.releases.at(-1), svg = T.drawn(s, 900);
  assert.ok(svg.includes(`>+${r.added}<`) && svg.includes(`>−${r.removed}<`));
  const rows = T.numbers(s);
  assert.deepEqual(rows[0], ['TeX Live', 'unchanged', 'updated', 'new', 'all', 'removed']);
  assert.equal(T.csv([['a,b', 'c"d']]), '"a,b","c""d"\r\n');
});

test('texlive: the map leads to each package and names what it loads', () => {
  const { d } = real(), map = { nodes: ['pgf', 'xcolor', 'hyperref'], used: [592, 458, 356], edges: [[0, 1]], more: [[2, 1]], at: [[11, 2, [[3, 0], [5, 1], [8, 0]]], [4, 2, [[1, 0], [2, 1], null]]] }, s = T.overview({ ...d, stats: { ...d.stats, map, answered: 200 } }).plots.map;
  const wide = T.drawn(s, 1200), slim = T.drawn(s, 340);
  assert.equal(wide.match(/class="tl-spot/g).length, 3); assert.equal(slim.match(/class="tl-spot/g).length, 2, 'the narrow one leaves some out');
  assert.match(wide, /href="#p=pgf" tabindex="0" aria-label="pgf: used by 592 packages, loads xcolor"/);
  assert.equal(wide.match(/tabindex="0"/g).length, 1, 'one stop for the keyboard');
  assert.deepEqual(T.numbers(s)[3], ['hyperref', 356, 'xcolor']);
});

test('texlive: no line of the map crosses a package or its name', () => {
  const { d } = real(), at = [[0, 0], [5, 0], [10, 0], ...[1, 3, 5, 7, 9].map((x) => [x, 1]), ...[1, 4, 5.5, 8].map((x) => [x, 2]), [5, 3]].map(([x, y]) => [x + .5, y]), n = at.length;
  const map = { nodes: at.map((_, k) => `package-${k}`), used: at.map((_, k) => 900 - 60 * k), edges: [[0, 12], [1, 12], [2, 12], [1, 9], [4, 12], [0, 11], [2, 8]], more: [[5, 12], [12, 1]], at: [[11, 4, at]] }, s = T.overview({ ...d, stats: { ...d.stats, map, answered: 200 } }).plots.map;
  for (const w of [1090, 1230, 1580]) {
    const svg = T.drawn(s, w), num = (t, k) => Number(new RegExp(` ${k}="([\\d.]+)"`).exec(t)[1]);
    const boxes = [...svg.matchAll(/data-k="(\d+)"[^]*?(<circle[^>]*>)(<rect[^>]*>)/g)].map(([, k, c, r]) => [k, [num(c, 'cx') - num(c, 'r'), num(c, 'cy') - num(c, 'r'), 2 * num(c, 'r'), 2 * num(c, 'r')], ['x', 'y', 'width', 'height'].map((a) => num(r, a))]);
    assert.equal(boxes.length, n);
    for (const [, a, b, path] of svg.matchAll(/data-a="(\d+)" data-b="(\d+)" d="([^"]+)"/g)) {
      const spots = []; let x = 0, y = 0;
      for (const [, c, args] of path.matchAll(/([MVC])([^MVC]*)/g)) {
        const v = args.split(' ').map(Number);
        if (c === 'M') [x, y] = v;
        else if (c === 'V') { for (let t = 0; t <= 1; t += .1) spots.push([x, y + t * (v[0] - y)]); y = v[0]; }
        else { for (let t = 0; t <= 1; t += .05) { const u = 1 - t, f = (p, i) => u ** 3 * p + 3 * u * u * t * v[i] + 3 * u * t * t * v[i + 2] + t ** 3 * v[i + 4]; spots.push([f(x, 0), f(y, 1)]); } [x, y] = [v[4], v[5]]; }
      }
      for (const [k, ...l] of boxes) if (k !== a && k !== b) for (const [bx, by, bw, bh] of l) assert.ok(!spots.some(([x, y]) => x > bx && x < bx + bw && y > by && y < by + bh), `${w} px: ${a} to ${b} runs through ${k}`);
    }
  }
});

test('texlive: the first chart switches between CTAN, a distribution and the releases, each by new, updated and unchanged', () => {
  const { d } = real(), e = { ...d, ctan: {}, dists: [{ key: 'texlive', name: 'TeX Live' }, { key: 'miktex', name: 'MiKTeX' }], packages: d.packages.filter((p) => p.present).map((p, i) => ({ ...p, where: i % 5, ships: Number(i % 3 > 0) })) };
  const all = { ...e, packages: Array.from({ length: Math.ceil(2000 / e.packages.length) }, () => e.packages).flat() }, v = T.overview(all);
  assert.deepEqual([...v.html.matchAll(/<figure (hidden )?class="tl-fig" data-fig="(ctan|miktex|releases)"/g)].map((m) => [m[2], !m[1]]), [['ctan', true], ['miktex', false], ['releases', false]], 'CTAN first');
  for (const [way, ship] of [['ctan', ['ships', 'ctan']], ['miktex', ['ships', 'miktex']]]) v.plots[way].cols.forEach(({ up, tip }, i) => {
    const year = String(all.years[i]), hits = T.search(all, '', [ship, ['in', year]]).length, parts = Object.fromEntries(up);
    assert.equal(up.reduce((a, [, n]) => a + n, 0), hits, `${way} ${year}: the bar is what the filter finds`);
    assert.ok(tip.startsWith(`${year}: `));
    if (i) assert.equal(parts.added, T.search(all, '', [ship, ['new', year]]).length, `${way} ${year}: the new ones`);
    assert.ok(up.every(([, n]) => n >= 0));
  });
  assert.ok(!T.overview({ ...e, packages: e.packages.slice(0, 50) }).plots.ctan, 'not of a handful');
  assert.equal(T.chipText(all, ['ships', 'ctan']), 'on CTAN');
});

test('texlive: only Kind is unfolded at first, and old place links show their chip', () => {
  assert.deepEqual(['Kind', 'Format', 'Distribution'].map((n) => T.foldedAtFirst(n, false)), [false, true, true]);
  assert.equal(T.foldedAtFirst('Kind', true), true);
  assert.equal(T.foldedAtFirst('Kind', false, true), true);
  const { d } = real(), groups = T.filterGroups(d, [['state', 'was']]);
  assert.ok(!groups.some((g) => g.name === 'Place'));
  assert.ok(groups.find((g) => g.name === 'Distribution').filters.some((f) => f.on && f.of[0] === 'state'));
});

test('texlive: a package over the releases: what is not known is not said', () => {
  const { d } = real(), p = { ...d.byName.get('hyperref'), present: 2 ** d.years.length - 1, updated: 0 }, n = d.years.length, y = d.years.at(-1);
  const x = { v: d.years.map((_, i) => i < 2 ? '1' : '2'), r: [] }, s = { cmds: [], tls: { [d.years[2]]: { to: y, new: ['\\a', '\\b'], gone: ['\\c'], sig: [] } }, works: { [y]: 'ok', [d.years[1]]: 'Undefined <x>' } }, l = T.pkg(d, p, x, s).plots.life;
  assert.deepEqual([l.came.at(-1), l.went.at(-1), l.came[1], l.works[0], l.from.at(-1)], [2, 1, null, null, 2]);
  for (const w of [330, 1200]) {
    const svg = T.drawn(l, w);
    assert.equal(svg.match(/class="tl-run"/g).length, 2, 'a bar per version'); assert.match(svg, /\+2</); assert.match(svg, /−1</);
    assert.equal(svg.match(/class="tl-w-ok"/g).length, 1); assert.equal(svg.match(/class="tl-w-bad"/g).length, 1); assert.equal(svg.match(/data-tip="\d+: (?:loads|error)/g).length, 2, 'a release not run has no mark');
    assert.ok(!svg.includes('<x>'));
  }
  const half = T.pkg(d, p, x, { cmds: [], ran: [y] }).plots.life;
  assert.deepEqual([half.works.at(-1), half.works[0]], ['', null]);
  for (const w of [330, 1200]) assert.equal(T.drawn(half, w).match(/cannot be decided/g).length, 2, 'one mark, its name and its tip');
  assert.ok(!/commands/.test(T.drawn(half, 1200)), 'one run says nothing of a change');
  assert.ok(!/commands|loads/.test(T.drawn(T.pkg(d, p, x).plots.life, 1200)), 'no lane without data');
});

test('texlive: more than forty commands are folded behind their filter', () => {
  const { d } = real(), p = d.byName.get('hyperref'), v = (n) => T.pkg(d, p, { v: [], r: [] }, { cmds: Array.from({ length: n }, (_, i) => ({ n: `\\c${'abcdefghij'[i % 10]}${'x'.repeat(i)}` })) }).html;
  assert.match(v(41), /id="s-commands"><summary/); assert.match(v(41), /tl-narrow" data-fold/);
  assert.match(v(40), /id="s-commands" open/);
});

test('texlive: what a load brings is a tree, each under the one that loads it', () => {
  const { d } = real(), p = { ...d.byName.get('booktabs'), needed: 0 };
  const loads = [['package', 'graphicx', 'booktabs', '', 'read'], ['package', 'graphics', 'graphicx', '', 'read'], ['package', 'trig', 'graphics', '', 'read'], ['package', 'keyval', 'trig', '', 'read'], ['package', 'xcolor', 'booktabs', '', 'read']];
  const page = (more = {}, x = {}) => T.pkg(d, p, { v: [], r: [], ...x }, { cmds: [], loads, ...more }).html;
  const html = page({ when: { xcolor: 'table' } });
  assert.match(html, /<li><span><a href="#p=graphicx"[^>]*>graphicx<\/a><\/span><ul class="tl-needs"><li><span><a href="#p=graphics"/);
  assert.match(html, /<li class="tl-cond"><span>.*?xcolor<\/a> <small>only with the option table</);
  assert.match(html, /<summary>\+ 1 more<\/summary>/, 'the fourth level is folded');
  assert.match(T.pkg(d, p, { v: [], r: [] }, { cmds: [] }).html, /^(?![^]*id="s-graph")/, 'nothing to show, no picture');
  const old = T.pkg({ ...d, stats: { ...d.stats, instead: [['trig', 'graphics', 1]] } }, p, { v: [], r: [] }, { cmds: [], loads }).html;
  assert.match(old, /superseded by <a href="#p=graphics">/);
});

test('texlive: who loads a package is said in packages, the rest a link away', () => {
  const { d } = real(), names = d.packages.slice(0, 40).map((p) => p.name), p = { ...d.byName.get('hyperref'), needed: 350 };
  const { html } = T.pkg(d, p, { v: [], r: [], needed: names });
  assert.match(html, /<h3>Used by<\/h3><p>350 packages load it<\/p>/);
  assert.equal(html.match(/<ul class="tl-builders">(.*?)<\/ul>/)[1].match(/<li>/g).length, 8);
  assert.match(html, /href="#loads=hyperref&amp;sort=-needed">All 350</);
});

test('texlive: a file opens the package that holds it, an unknown name the nearest', () => {
  const { d } = real();
  for (const [name, p] of [['tikz', 'pgf'], ['graphicx', 'graphics'], ['amssymb', 'amsfonts'], ['array', 'tools'], ['tikz.sty', 'pgf']]) assert.deepEqual([T.holder(d, name)?.p.name, T.holder(d, name)?.file], [p, name.replace(/(\.sty)?$/, '.sty')]);
  assert.equal(T.holder(d, 'HyperRef').p.name, 'hyperref');
  assert.equal(T.holder(d, 'tikzz'), null);
  assert.ok(T.search(d, T.nearest(d, 'nosuchthing', {})).length > 0);
  const v = T.pkg(d, d.byName.get('pgf'), { v: [], r: [] }, null, '', '', false, 'tikz.sty');
  assert.equal(v.title, 'tikz, in pgf');
  assert.match(v.html, /<h2 tabindex="-1">tikz<\/h2>.*part of <a href="#p=pgf">pgf<\/a>[^]*\\usepackage\{tikz\}/);
});

test('texlive: a class has a page with its own facts, its bundle the way there', () => {
  const index = { ...real().d, packages: [['latex', 1, 1, [], [], 0], ['book', 0, 0, [], [], 0, 3, 1]] };
  const d = T.decode(index, ['alltt.sty book.cls', '']);
  const latex = d.byName.get('latex'), at = T.holder(d, 'book');
  assert.deepEqual([at.p.name, at.file], ['latex', 'book.cls']);
  const ran = { engines: { pdflatex: 'ok' }, versions: { 2026: '1.4n' }, users: ['pgf'] };
  const sat = {
    cmds: [{ n: '\\chapter', o: [1] }, { n: '\\alltt', o: [0] }],
    modeled: ['article.cls', 'book.cls'],
    own: { 'alltt.sty': { users: [] }, 'book.cls': ran },
    lint: [['warning', 'one', 'book.cls', 3, 'of book'], ['warning', 'two', 'alltt.sty', 4, 'of alltt']],
  };
  const { html } = T.pkg(d, latex, { v: [], r: [], engines: { lualatex: 'ok' } }, sat, '', '', false, 'book.cls');
  assert.match(html, /\\documentclass\{book\}/);
  assert.match(html, /part of <a href="#p=latex">/);
  assert.match(html, /href="#p=book&amp;c=%5Cchapter"/);
  assert.match(html, /data-page="book" data-main="book.cls" data-alone/);
  assert.match(html, /<h3>Options and keys<\/h3><\/summary><p>Rules between options are not checked against TeX yet\.<\/p>/);
  assert.match(html, /of book/);
  assert.doesNotMatch(html, /alltt|LuaLaTeX/);
  const bundle = T.pkg(d, latex, { v: [], r: [] }, sat).html;
  assert.match(bundle, /<li><a href="#p=book"><code>\\documentclass\{book\}/, 'one row a file');
  const own = { 'latex.cls': { users: [], loads: [['package', 'alltt', 'latex']] }, 'alltt.sty': { users: [], ident: '2021/01/29 v2.0g defines alltt environment' }, 'book.cls': ran };
  const parts = T.pkg(d, latex, { v: [], r: [] }, { ...sat, main: 'latex.cls', own }).html;
  assert.match(parts, /<span>defines alltt environment<\/span>.*?<\/ul><\/details>/, 'what only the package loads is folded away');
  assert.match(parts, /1 internal file</);
});

test('texlive: a page names CTAN and a manual only as the lists do', () => {
  const { d } = real(), latex = d.byName.get('latex'), docs = [['latexrelease.pdf', ''], ['classes.pdf', '']];
  const html = (more, file = '') => T.pkg(d, latex, { v: [], r: [], docs, ...more }, null, '', '', false, file).html;
  assert.match(html({ key: 'latex' }), /ctan\.org\/pkg\/latex"[^>]*>CTAN<\/a><\/span><span class="tl-dist-is">listed/);
  assert.match(html({ key: 'latex', ctan: '/macros' }), /CTAN<\/a><\/span><span class="tl-dist-is">included/);
  assert.doesNotMatch(html({}), /ctan\.org\/pkg/);
  assert.match(html({}), /CTAN<\/span><span class="tl-dist-is">not included/);
  assert.doesNotMatch(html({}), /tl-manual/, 'none of two alike is the manual');
  assert.match(html({ docs: [['latex.pdf', '']] }), /tl-manual/);
  assert.doesNotMatch(html({ docs: [['latex.pdf', '']] }, 'book.cls'), /tl-manual/, 'nothing says it is of this file');
});

test('texlive: of two files with one name the address says whose', () => {
  const index = { ...real().d, packages: [['one', 1, 1, [], [], 0], ['two', 1, 1, [], [], 0]] };
  const d = T.decode(index, ['a.sty x.sty', 'x.sty y.sty']);
  const x = (name) => ({ p: d.byName.get(name), file: 'x.sty' });
  assert.deepEqual([T.holder(d, 'x'), T.holder(d, 'two/x.sty')], [x('one'), x('two')]);
  assert.deepEqual([T.addressOf(d, x('one')), T.addressOf(d, x('two'))], ['x', 'two/x.sty']);
});

test('texlive: a topic that repeats a fact is left out', () => {
  const { d } = real(), t = (n) => d.topics.indexOf(n), p = { ...d.byName.get('hyperref'), topics: [t('luatex'), t('tagged-pdf'), t('hyper')] }, topics = (s) => [...T.pkg(d, p, { v: [], r: [] }, { cmds: [], ...s }).html.matchAll(/href="#topic=([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(topics({ tagging: 'compatible', only: 'lualatex' }), ['hyper']);
  assert.deepEqual(topics({ tagging: 'unchecked' }), ['tagged-pdf', 'luatex', 'hyper'], 'its support is a row of its own');
  assert.match(T.pkg(d, p, { v: [], r: [] }, { cmds: [], tagging: 'unchecked' }).html, /<dt>Tagged PDF<\/dt><dd><a href="#topic=tagged-pdf">supported</, 'as CTAN lists it');
  const fx = T.pkg(d, p, { v: [], r: [] }, { cmds: [], effects: [' ', '\t', '\ufeff', '\u0301', '_'].map((c) => [`catcode of ${c}`, 'was Other', 1]) }).html;
  for (const said of ['space', 'tab', 'U+FEFF', '◌\u0301', '_']) assert.ok(fx.includes(`catcode of ${said}<`), said);
});

test('texlive: only settled failures are named, by their cause', () => {
  const { d } = real(), html = (names) => T.overview({ ...d, stats: { ...d.stats, sat: { common: { loads: { packages: 60, years: [2025, 2026], ok: [59, 58], bad: [0, 3], names } } } } }).html;
  const bad = ['bad', 'Package a Error: x < y. See the a package documentat', '', 'ok'], v = html([['hyperref', { 2025: null, 2026: bad }], ['tools', { 2026: bad }], ['booktabs', { 2026: bad }], ['pgf', { 2026: null }]]);
  assert.match(v, /<a href="#p=hyperref">hyperref<\/a> <small>x &lt; y<\/small><em>2026<\/em>/);
  assert.doesNotMatch(v, />pgf<\/a> <small>/);
  for (const names of [undefined, [], [['pgf', { 2026: null }], ['tools', { 2026: bad }]]]) assert.doesNotMatch(html(names), /do not load/, 'fewer than three rows are no panel');
});

test('texlive: one new command is a small bar, forty a large one', () => {
  const height = (n) => { const y = [2025, 2026], svg = T.drawn({ t: 'life', href: 'x', years: y, at: y.map((v, i) => ({ version: String(i), date: '', changed: true, tip: '' })), came: [null, n], went: [null, 0], from: [0, 0], tips: ['', ''], works: [null, null] }, 900); return Number(/class="tl-b-added"[^>]* height="([\d.]+)"/.exec(svg)[1]); };
  assert.ok(height(1) < 10, String(height(1)));
  assert.ok(height(40) > 30, String(height(40)));
});

test('texlive: each distribution in the same form, the README among the links, files by folder', () => {
  const { d } = real(), dists = [{ key: 'texlive', name: 'TeX Live' }, { key: 'miktex', name: 'MiKTeX' }], p = { ...d.byName.get('booktabs'), ships: 1 };
  const v = T.pkg({ ...d, dists }, p, { v: ['1'], r: [1], ctan: '/macros/latex/contrib/booktabs', readme: 'README.md', docs: [['booktabs.pdf', '']], ship: { miktex: { name: 'booktabs', date: '2020-01-15' } }, tree: [['tex/latex/booktabs/booktabs.sty', 6000], ['doc/latex/booktabs/README', 900], ['doc/latex/booktabs/booktabs.pdf', 290000]] }).html;
  assert.equal(v.match(/<li class="tl-dist /g).length, 3);
  assert.match(v, /href="https:\/\/ctan\.org\/tex-archive\/macros\/latex\/contrib\/booktabs\/README\.md"[^>]*>README</);
  assert.match(v, /<details class="tl-tree" open><summary>TeX /);
  assert.match(v, /<details class="tl-tree"><summary>Documentation <span class="tl-n">2 files<\/span><em>291 kB/);
});

test('texlive: what a package defines and what it changes are two lists', () => {
  const { d } = real(),
    p = d.byName.get('hyperref'),
    v =
      T.pkg(d, p, { v: [], r: [] }, {
        cmds: [{ n: '\\href', man: 1 }, { n: '\\Hurl' }],
        changed: [{ n: '\\item' }],
        redefines: ['\\item'],
      }).html;
  assert.ok(v.indexOf('id="c-%5Chref"') < v.indexOf('id="s-changed"') && v.indexOf('id="s-changed"') < v.indexOf('id="c-%5Citem"'));
  assert.doesNotMatch(v, /Redefines/, 'said once');
});

test('texlive: a browser can add the search', () => {
  const xml = readFileSync(new URL('../opensearch.xml', import.meta.url), 'utf8').replaceAll('{{site}}', 'https://a.example/x').replaceAll('{{icon}}', 'i.svg');
  const out = JSON.parse(python('import json, xml.etree.ElementTree as t; r = t.fromstring(sys.argv[1]); n = "{http://a9.com/-/spec/opensearch/1.1/}"; print(json.dumps({"root": r.tag == n + "OpenSearchDescription", "name": r.find(n + "ShortName").text, "about": r.find(n + "Description").text, "urls": [u.get("template") for u in r.findall(n + "Url")]}))', xml));
  assert.ok(out.root && out.name.length <= 16 && out.about.length <= 1024);
  assert.ok(out.urls.includes('https://a.example/x/db/?q={searchTerms}'));
  for (const page of ['template', 'texlive', 'search', 'draw']) assert.match(readFileSync(new URL(`../${page}.html`, import.meta.url), 'utf8').split('</head>')[0], /\{\{opensearch\}\}/, page);
});

test('texlive: every page has the one header, footer and browser search; the old address leads on', () => {
  const run = (change) => python(`
import pathlib, tempfile, re
import importlib.util as u
sys.path.insert(0, sys.argv[1]); import build as b, semantics as sem
t = open(sys.argv[1] + "/template.html").read(); f = {k: re.search(rf"<{k}\\b.*?</{k}>", t, re.S)[0] for k in ("header", "footer")}
with tempfile.TemporaryDirectory() as d:
    out = pathlib.Path(d); lost = b.not_found("https://a.example/x")
    for name in ("index.html", "db/index.html", "wiki/a.html", "draw/index.html", "texlive/index.html", lost[0]):
        root = lost[-1] if name == lost[0] else "../" * name.count("/"); (out / name).parent.mkdir(exist_ok=True)
        text = f'<head><link rel="search" href="{root}opensearch.xml"></head>' + (f["header"] + "<main></main>" + f["footer"]).replace("{{repository}}", "https://r").replace("{{root}}", root).replace("{{texlivenav}}", f'<a href="{root}db/index.html">Database</a>')
        (out / name).write_text(b.MOVED if name.startswith("texlive") else text)
    at = out / "wiki/a.html"; at.write_text(at.read_text().replace(*sys.argv[2].split("|")) if sys.argv[2] else at.read_text())
    try: b.check_chrome(out, True, {lost[0]: lost[-1]}); print("whole")
    except sem.Missing as e: print(e)
`, new URL('..', import.meta.url).pathname, change).toString().trim();
  assert.equal(run(''), 'whole');
  assert.match(run('MIT license|x'), /wiki\/a\.html has 0 of the site's footers/);
  assert.match(run('Playground|Play'), /the header of wiki\/a\.html is not that of 404\.html/);
  assert.match(run('opensearch|x'), /wiki\/a\.html does not name opensearch\.xml/);
  const moved = /<script>([\s\S]*?)<\/script>/.exec(readFileSync(new URL('../build.py', import.meta.url), 'utf8').split('MOVED = ')[1])[1];
  let to = '';
  new Function('location', moved)({ search: '?q=tikz', hash: '#p=pgf', replace: (u) => { to = u; } });
  assert.equal(to, '../db/index.html?q=tikz#p=pgf');
});

test('texlive: the landing page shows what the database it was built with says', () => {
  const shown = python(`
import json, pathlib, tempfile
sys.path.insert(0, sys.argv[1]); import build as b
from pkgdb import letters, schema, shards
cmd = b.DB_COMMANDS[0]
row = ["a", *[0] * schema.Column.NEEDED_BY]
files = {"index.json": {"packages": [row]}, "short.json": ["Says a"], f"d-{schema.shard_of('a')}.json": {"a": {"d": ["2026-01-02"]}}, "p/a.json": {"cmds": [{"n": cmd, "use": cmd + "[x]"}], "works": {"2026": "ok"}}}
files |= letters.split("n", {cmd: [0]}, lambda name: 0)
with tempfile.TemporaryDirectory() as d:
    folder = pathlib.Path(d, "data")
    print(b.database_window(folder / shards.written({name: json.dumps(of).encode() for name, of in files.items()}, folder), "db/"))
`, new URL('..', import.meta.url).pathname).toString();
  for (const said of ['1 packages define', '[x]', 'Says a', 'version 2026-01-02', 'TeX Live 2026']) assert.ok(shown.includes(said), said);
});

test('texlive: what is not known is not zero', () => {
  const index = { years: [2025, 2026], releases: [], topics: [], licenses: [], shards: 1, packages: [['a', 3, 0, [], [], 1], ['b', 3, 0, [], [], 1, 0, 0, 0, [5, 0, 0, 90]]] }, d = T.decode(index, ['a.sty', 'b.sty']);
  assert.equal(d.packages[0].finds, null);
  assert.deepEqual(T.search(d, '', [['has', 'clean']]).map((h) => h.p.name), ['b']);
  assert.deepEqual(T.search(d, '', [['has', 'open']]).map((h) => h.p.name), ['a']);
});

test('texlive: a year has its place in the plots, at every width', () => {
  const { d } = real(), p = { ...d.byName.get('hyperref'), present: 2 ** d.years.length - 1 }, life = T.pkg(d, p, { v: d.years.map(String), r: [] }).plots.life;
  for (const w of [232, 400, 640, 900, 1500]) for (const s of [T.overview(d).plots.releases, life]) {
    const at = [...T.drawn(s, w).matchAll(/data-year="(\d+)" x="([\d.]+)"(?: y="([\d.]+)")?/g)].map((m) => [Number(m[2]), Number(m[3])]);
    assert.ok(at.length > 2);
    for (let i = 1; i < at.length; i++) assert.ok(Math.abs(at[i][0] - at[i - 1][0]) >= 24 || Math.abs(at[i][1] - at[i - 1][1]) >= 24, `${w} px`);
  }
});

test('texlive: the page escapes what the lists say', async () => {
  const json = data();
  const el = () => ({ textContent: '', innerHTML: '', value: '', placeholder: '', hidden: true, clientWidth: 900, dataset: {}, classList: { toggle() {} }, children: [], addEventListener() {}, setAttribute() {}, removeAttribute() {}, contains: () => false, querySelector: () => null, querySelectorAll: () => [], focus() {}, insertAdjacentHTML(at, html) { this.innerHTML = at === 'afterbegin' ? html + this.innerHTML : this.innerHTML + html; } });
  const nodes = {};
  const root = { querySelector: (q) => (nodes[q] ??= q === '#tl-help' ? { ...el(), querySelector: el } : el()), addEventListener() {} };
  const location = { hash: '', href: 'http://x/db/', pathname: '/db/', search: '' }, names = json.names();
  const had = ['fetch', 'location', 'document', 'history', 'addEventListener', 'ResizeObserver', 'IntersectionObserver', 'CSS', 'scrollTo', 'scrollY', 'setInterval', 'sessionStorage'].map((k) => [k, globalThis[k]]);
  let pop, seen, now = 'first', gone = '', scripts = ['texlive-1.js'], loads = 0;
  const kept = new Map(), sessionStorage = { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v) };
  location.reload = () => { loads++; };
  Object.assign(globalThis, { setInterval() {}, location, sessionStorage, scrollY: 0, scrollTo() {}, ResizeObserver: class { observe() {} }, addEventListener: (t, f) => { if (t === 'popstate') pop = f; },
    IntersectionObserver: class { observe() {} disconnect() {} }, CSS: { escape: (s) => s },
    document: { addEventListener: (_, f) => { seen = f; }, title: '', activeElement: null, body: null, scripts: [{ src: 'https://a.org/texlive-1.js' }], querySelector: () => null, getElementById: () => null, documentElement: { classList: { toggle() {} } } }, history: { pushState() {}, replaceState() {} },
    fetch: async (url) => {
      const [, build, name] = /data\/(\w+)\.json$|data\/(\w+~.*)\.bin$/.exec(url) ?? [];
      if (url === 'now.json') return Response.json({ data: `data/${now}.json`, scripts });
      if (build === now) return Response.json({ one: Object.fromEntries(names.map((n) => [n, `${now}~${n}`])), many: {} });
      const file = name?.startsWith(`${now}~`) && name.slice(now.length + 1);
      if (!file || gone && file.startsWith(gone)) return new Response('', { status: 404 });
      const text = JSON.stringify(json(file));
      return new Response(gzipSync(now === 'new' ? text.replaceAll('newname', 'newest') : text));
    } });
  try {
    const wait = () => new Promise((ok) => setTimeout(ok, 160));
    T.page({ root, base: 'data/first.json' });
    await wait();
    const view = () => nodes['#tl-view'].innerHTML;
    assert.match(view(), /Packages in TeX Live/);
    for (const [hash, want] of [['#p=odd', '&lt;script&gt;'], ['#p=changed', '+new.sty'], ['#y=2020', 'newname'], ['#q=odd', '&lt;script&gt;'], ['#p=%3Cimg%3E', '&lt;img&gt;'], ['#y=%3Cimg%3E', 'No release'], ['#q=%3Cimg%3E&topic=%3Cimg%3E', '0 packages'], ['#v=issues&k=%3Cimg%3E', 'Not known yet'], ['#p=kept&c=%3Cimg%3E', '&lt;img&gt;'], ['#p=kept', 'has not analyzed this package yet']]) {
      location.hash = hash;
      pop();
      await wait();
      assert.ok(view().includes(want), `${hash}: ${view().slice(0, 300)}`);
      assert.ok(!/<script|<img|javascript:/i.test(view() + nodes['#tl-legend'].innerHTML), hash);
    }
    location.hash = '#p=changed';
    pop();
    await wait();
    assert.match(view(), /href="https:\/\/texdoc\.org\/serve\/changed\.pdf\/0"/);
    assert.match(view(), /href="https:\/\/ctan\.org\/tex-archive\/macros\/latex\/contrib\/x"/);

    const open = async (hash) => { location.hash = hash; pop(); await wait(); await wait(); };
    await open('#y=2020');
    now = 'new';
    seen();
    await wait();
    assert.ok(view().includes('newest') && !view().includes('newname'), 'an open page shows the data that replaced its own');
    [now, scripts] = ['store', ['texlive-2.js']];
    seen();
    await wait();
    seen();
    await wait();
    assert.equal(loads, 1, 'data for another script loads the page again, once');
    assert.ok(view().includes('newest'), 'and what is shown stays until then');
    [now, scripts] = ['first', ['texlive-1.js']];
    await open('#p=odd');
    assert.ok(view().includes('&lt;script&gt;'), 'a file that is gone leads to the data that is there now');
    gone = 'd-';
    now = 'other';
    await open('#p=changed');
    assert.match(view(), /Could not load d-\d+\.json.*data-again/, 'an error only where the data there now has it not');
  } finally { for (const [k, v] of had) globalThis[k] = v; }
});

test('a call shows no argument the package reads for itself', () => {
  assert.equal(T.arguments('[⟨arg1⟩]{⟨arg2⟩}{⟨definition body⟩}{⟨arg4⟩}\\q_nil …'), ' …');
  assert.equal(T.arguments('[⟨arg1⟩]{⟨definition body⟩}'), '[⟨arg1⟩]{⟨arg2⟩}');
  assert.equal(T.arguments('{⟨⟨listmacro⟩⟩}…'), '{⟨listmacro⟩}…', 'a part read is a part said');
  assert.equal(T.arguments('[⟨arg1⟩ = \\f@nch@ocf]{⟨arg2⟩}'), '[⟨arg1⟩ = \\f@nch@ocf]{⟨arg2⟩}', 'a default may be the package\'s own');
});

test('texlive: a command once with all its packages, a line for each way to call it', () => {
  const { d } = real(), two = d.packages.filter((p) => p.where === 0 && p.name !== 'latex').slice(0, 3), names = { '\\Foo': [two[0].at], '\\foo': two.map((p) => p.at), '\\foobar': [two[1].at], 'env:foo': [two[0].at], 'fn:sin': [two[2].at], '\\xfoo': [two[0].at] };
  const found = T.groups(T.named(d, '\\foo', names));
  assert.deepEqual(found.map((g) => g.name).slice(0, 2), ['\\foo', '\\foobar'], 'itself, then longer ones, another case last');
  assert.equal(found.at(-1).name, '\\xfoo', 'inside a name last');
  assert.equal(found[0].by.length, 3);
  assert.ok(found[0].by.every((p, i, l) => !i || l[i - 1].needed >= p.needed), 'the most used first');
  assert.deepEqual(T.groups(T.named(d, 'sin', names)).map((g) => g.name), ['fn:sin'], 'a word alone finds a function of that name');
  assert.deepEqual(T.groups(T.named(d, '\\fobar', { '\\foobar': [two[1].at] })).map((g) => g.name), ['\\foobar'], 'a typo');
  const cmd = (use, more = {}) => new Map([['\\foo', { n: '\\foo', use, ...more }]]), text = (h) => h.replace(/<[^>]+>/g, '');
  const sigs = new Map([
    [found[0].by[0].name, cmd('\\foo[⟨a⟩]{⟨b⟩}', { k: 'function' })],
    [found[0].by[1].name, cmd('\\foo{⟨b⟩}')],
  ]);
  const all = T.line(found[0], { sigs }).split('<div class="tl-row">').slice(1);
  assert.equal(all.length, 2, 'two ways to call it');
  assert.match(text(all[0]), /^\\foo\[⟨a⟩\]\{⟨b⟩\}function/);
  assert.match(text(all[1]), /^\\foo\{⟨b⟩\}/);
  assert.match(all[1], new RegExp(`also in</span> <span class="tl-p"><a [^>]*>${found[0].by[2].name}</a>`), 'nothing said of arguments not known');
  assert.ok(!text(all[0]).includes('also in'));
  assert.match(T.line({ name: '\\foo', by: d.packages.slice(0, 9) }, {}), /data-by="\\foo"[^>]*>\+3</, 'the rest a key away');
});

test('texlive: a row is one short line, each package with where it has the name', () => {
  const [a, b] = ['a', 'b'].map((name, at) => ({ name, at, short: 'what it does', needed: 0 }));
  const use = '\\x{⟨arg1⟩}](⟨arg2⟩)[⟨arg3⟩ = 0]{⟨arg4⟩}{⟨arg5⟩}{⟨arg6⟩}{⟨arg7⟩}{⟨arg8⟩}{⟨arg9⟩}{⟨arg10⟩}{⟨arg11⟩}{⟨arg12⟩}';
  const sigs = new Map([['a', new Map([['\\x', { n: '\\x', use }]])]]), inside = { '\\x': { 0: ['\\cmd', 'env', 'other'], 1: ['pic'] } };
  const html = T.line({ name: '\\x', by: [a, b] }, { sigs, inside }), text = html.replace(/<[^>]+>/g, '');
  assert.match(text, /^\\x\{…\}\]\(…\)\[… = 0\](\{…\})+…/, 'no numbered arguments, cut after a group');
  assert.match(html, />a<\/a> <span class="tl-where" tabindex="0" data-tip="in env, other, \\cmd\{…\}">/, 'environments first');
  assert.match(html, /<span aria-hidden="true">in env <small>\+2<\/small><\/span><span class="sr">in env, other, /, 'all of them for a screen reader');
  assert.match(html, />b<\/a> <span class="tl-where">in pic</, 'each package its own');
  assert.ok(!html.includes('what it does'), 'no description for several packages');
  assert.match(T.line({ name: '\\y', by: [a] }, {}), /tl-what1">what it does</);
  assert.doesNotMatch(T.line({ name: '\\y', by: [a] }, {}, false, '', false, false), /what it does/, 'said by a row above');
  const longer = new Map([['\\x', { n: '\\x', use: `${use}{⟨arg13⟩}` }]]);
  const two = T.line({ name: '\\x', by: [a, b] }, { sigs: new Map([...sigs, ['b', longer]]) });
  assert.equal(two.split('class="tl-row"').length - 1, 2, 'two ways to call it that differ only behind the cut');
});

test('texlive: kinds, formats and what replaces what', () => {
  const { d } = real(), rows = [['foo', 1, 0, [], [], 1], ['bar', 1, 0, [], [], 1], ['font-a', 1, 0, [0], [], 1], ['x-beamer', 1, 0, [], [], 1], ['tool', 1, 0, [], [], 1]], i = { years: [2026], releases: [], topics: ['font-serif'], licenses: [], shards: 1, packages: rows }, short = [['', 'foo.cls foo-x.sty'], ['', 'bar.sty extra.cls'], ['', 'font-a.sty'], ['', 'beamerthemex.sty'], ['', '']];
  assert.deepEqual(T.decode(i, ...columns(short)).packages.map((p) => p.what), ['class', 'package', 'font', 'theme', 'other'], 'by files and topics where the data does not say');
  const given = T.decode({ ...i, kinds: ['tool', 'bib'], formats: ['latex', 'context'], packages: rows.map((r, k) => [...r, 0, 0, 0, 0, 0, 0, 0, k ? 1 : 0, k % 4]) }, ...columns(short));
  assert.deepEqual(given.packages.map((p) => p.what), ['tool', 'bib', 'bib', 'bib', 'bib']);
  assert.deepEqual(T.search(given, '', [['format', 'context'], ['kind', 'bib']]).map((h) => h.p.name).sort(), ['font-a', 'x-beamer']);
  assert.equal(T.chipText(given, ['format', 'context']), 'ConTeXt');
  const list = [['caption2', 'caption', 5, '3.0'], ['a', 'b', 4], ['b', 'c', 3, 2020], ['x', 'y', 2], ['y', 'x', 1]], html = T.overview({ ...d, stats: { ...d.stats, instead: list } }).html, text = html.slice(html.indexOf('Superseded')).replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  assert.match(text, /^Superseded 3 caption2 → caption 3\.0 5 still use it a → c 4 still use it b → c 2020 3 still use it /, 'the end of the chain, no loop');
  assert.match(html, /<a class="tl-more-of" href="#loads=caption2&amp;sort=-needed">/);
});

test('texlive: phrases, words left out, patterns, letters in order', () => {
  const { d, x } = real(), n = (q, more = {}) => T.search(d, q, [], { ...x, ...more }).map((h) => h.p.name);
  const all = n('table'), less = n('table -long');
  assert.ok(less.length && less.length < all.length && !less.some((p) => /long/.test(p)));
  const p = d.packages.find((q) => q.short.split(' ').length > 3), words = p.short.split(' ').slice(0, 3).join(' ');
  if (!/["\\*]/.test(words)) assert.ok(n(`"${words}"`).includes(p.name));
  assert.ok(n('/^pgf/').every((s, i) => i || /^pgf/.test(s)) && n('/^pgf/')[0].startsWith('pgf'));
  assert.equal(n('pg*')[0].slice(0, 2), 'pg');
  const names = { '\\includegraphics': [1], '\\include@graphics': [1], '\\section': [2], '\\section*': [2], '\\subsection': [2] }, cmds = (q) => T.groups(T.named(d, q, names)).map((g) => g.name);
  assert.deepEqual(cmds('\\inclgr'), ['\\includegraphics', '\\include@graphics'], 'those for the author first');
  assert.equal(cmds('includgraphics')[0], '\\includegraphics', 'a word with a typo');
  assert.deepEqual(cmds('\\section*'), ['\\section*']);
  assert.deepEqual(cmds('\\sub*'), ['\\subsection']);
  assert.deepEqual(cmds('/section$/'), ['\\section', '\\subsection']);
  assert.deepEqual(cmds(`in:${d.packages[2].name}`).length, 3, 'a package alone lists what it has');
  assert.equal(T.marked('includegraphics', 'graph'), 'include<mark>graph</mark>ics');
  assert.equal(T.marked('\\toprule', 'toprule'), '\\<mark>toprule</mark>', 'the whole name is a match, too');
  assert.equal(T.marked('includegraphics', 'inclgr'), '<mark>incl</mark>ude<mark>gr</mark>aphics');
  assert.equal(T.marked('<b>', 'x'), '&lt;b&gt;');
});

test('texlive: a pattern anchored at letters says which names to fetch', () => {
  const { d } = real(), start = (q) => T.startOf(T.read(d, q));
  assert.equal(start('/^\\\\pgfmath.*set/'), 'pgfmath');
  assert.equal(start('/^pgf/'), 'pgf');
  for (const q of ['/^ab?c/', '/^a|b/', '/set$/', '/pgf/']) assert.equal(start(q), '', q);
});

test('texlive: keys as a tree, a clash by what it means, the documentation first', () => {
  const { d } = real(), p = d.byName.get('hyperref'), other = d.packages.find((q) => q.needed > 50 && q !== p).name, page = (s, x = {}) => T.pkg(d, p, { v: [], r: [], ...x }, { cmds: [], ...s }).html, plain = (h) => h.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  const v = page({ keys: [{ n: 'hyperref/x@y' }, { n: 'hyperref/colorlinks', kind: 'option', type: 'bool', default: 'true', initial: 'false', doc: 'Colours the text of links.', not: ['ocgcolorlinks'] }, { n: 'hyperref/Field/align', kind: 'key', type: 'value' }, { n: 'hyperref/Field/style', kind: 'key', type: 'choice' }, { n: 'hyperref/Field/style/round', kind: 'key', type: 'flag' }] }), t = plain(v);
  assert.match(t, /Options and keys 3 Name Takes Value What it does colorlinks true \| false initial: false Colours the text of links\. not with ocgcolorlinks/);
  assert.match(t, /Field 2 .*style round/, 'a value is no key of its own');
  assert.match(plain(page({ keys: [{ n: '/errors/x' }, { n: 'mine' }] })), /Options and keys 1 .*mine/, 'no keys of others');
  const clash = (n, more) => ({ k: 'clash', n, other, ...more });
  const c = page({ issues: [clash('\\foo', {}), clash('\\bar', { how: 'wraps' })] });
  assert.match(plain(c), /Names other packages define too 2 /);
  assert.match(plain(c), /\\foo not compared .*\\bar one loads the other/);
  assert.ok(!/name clash/.test(c) && c.includes(`href="#p=${other}"`), 'only another meaning is a finding');
  const at = ['tex/latex/a/a.sty', 7], theirs = ['tex/latex/b/b.sty', 9];
  const two = [clash('\\same', { how: 'same' }), clash('\\bar', { how: 'differs', args: true, at, theirs })];
  const found = page({ issues: two });
  assert.match(plain(found), /SaTeX(?:'|&#39;)s findings 1 .*1 name clash \\bar other arguments hyperref a\.sty:7 , /);
  assert.match(found, /href="https:\/\/git\.texlive\.info\/texlive\/tree\/Master\/texmf-dist\/tex\/latex\/b\/b\.sty#n9"/);
  const g = page({ cmds: [{ n: '\\href', use: '\\href{⟨url⟩}{⟨text⟩}', doc: 'Makes the text a link to the address.' }, { n: '\\x', use: '\\x', doc: '^^A%% x.dtx -- part of something' }] }, { docs: [['hyperref.pdf', ''], ['hyperref-doc.pdf', 'Manual, PDF version']] });
  assert.match(g, /class="tl-manual" href="[^"]*hyperref-doc\.pdf/);
  assert.ok(g.indexOf('tl-guide') < g.indexOf('tl-dists'));
  assert.doesNotMatch(g, /the manual names/, 'no command is picked where the manual names none');
  const cmds = [{ n: '\\x', use: '\\x', doc: '^^A%% x.dtx -- part of something' }];
  assert.doesNotMatch(page({ cmds }, { told: ['\\x'] }), /x\.dtx/, 'a file\'s head is no documentation');
});

test('texlive: a release asks what the command was then', () => {
  const { d } = real(), [a, b] = d.packages.filter((p) => p.where === 0 && p.name !== 'latex' && p.present === d.packages[0].present).slice(0, 2), names = { '\\foo': [a.at, b.at], '\\foonew': [a.at] };
  const past = { '\\foo': [[b.at, [0, 0], 0, [[2024, 2025]]]], '\\foonew': [[a.at, [2024, 2025], 0, []]], '\\foogone': [[b.at, [0, 0], [2022, 2023], []]] }, cmds = (q, ...c) => T.find(d, q, c, { names, past, text: {}, sigs: new Map() }, '').cmds.map((g) => `${g.name} ${g.by.length}`);
  assert.deepEqual(cmds('\\foo'), ['\\foo 2', '\\foonew 1'], 'the newest release has no gone ones');
  assert.deepEqual(cmds('\\foo', ['in', '2022']).sort(), ['\\foo 2', '\\foogone 1']);
  assert.deepEqual(cmds('\\foo', ['since', '2022']), ['\\foonew 1']);
  assert.deepEqual(cmds('\\foo', ['gone', '2025']), ['\\foogone 1']);
  assert.deepEqual(cmds('\\foo', ['broken', '2025']), ['\\foo 1']);
  const sigs = new Map([[a.name, new Map([['\\foo', { n: '\\foo', use: '\\foo[⟨a⟩]{⟨b⟩}', was: [[2022, '\\foo{⟨b⟩}'], [2020, '\\foo']] }]])]]), at = (year) => T.line({ name: '\\foo', by: [a] }, { sigs, year }).replace(/<[^>]+>/g, '');
  assert.match(at(2021), /^\\foo\{⟨b⟩\}/);
  assert.match(at(2025), /^\\foo\[⟨a⟩\]\{⟨b⟩\}/);
});

test('texlive: what changed between two releases that were run is given to neither', () => {
  const { d } = real(), at = d.packages[0].at, names = { '\\foo': [at] };
  const past = { '\\foo': [[at, [2022, 2025], 0, []]] };
  const found = (...chip) => T.find(d, '\\foo', [chip], { names, past, text: {}, sigs: new Map() }, '').cmds;
  for (const chip of [['new', '2025'], ['in', '2023'], ['since', '2023'], ['in', '!2024']]) {
    assert.match(T.line(found(...chip)[0], { sigs: new Map() }), /\(came between 2022 and 2025\)/, chip.join());
  }
  for (const chip of [['in', '2025'], ['since', '2022']]) {
    assert.doesNotMatch(T.line(found(...chip)[0], { sigs: new Map() }), /between/, chip.join());
  }
  assert.deepEqual([...found('in', '2022'), ...found('new', '2022'), ...found('gone', '2025')], []);
});

test('texlive: a package that was tried and a release that was not run say so', () => {
  const { d } = real(), p = { ...d.byName.get('hyperref'), cmds: null };
  const tried = T.pkg(d, p, { v: [], r: [], open: 'stopped after 15 s' }, null).html;
  assert.match(tried, /Not analyzed: stopped after 15 s/);
  assert.doesNotMatch(tried, /not analyzed yet/i);
  const page = T.pkg(d, p, { v: [], r: [] }, { cmds: [], analyzed: { of: 2026 }, unchecked: ['signatures', 'lint'] }).html;
  assert.equal(page.match(/not linted/g).length, 1, 'said once');
  assert.match(page, /arguments not analyzed/);
  const e = { ...d, stats: { ...d.stats, sat: { ...d.stats.sat, years: { 2023: 'list', 2025: 'run' } } } };
  assert.match(T.release(e, 2023, '').html, /SaTeX has not analyzed this release yet/);
  assert.doesNotMatch(T.release(e, 2025, '').html, /has not analyzed/);
});

test('texlive: a used package before a name nobody loads, commands before packages', () => {
  const { d } = real(), at = (n) => d.byName.get(n).at, used = d.packages.find((p) => p.needed > 100 && !/draw/.test(`${p.low} ${p.short} ${p.files}`)), names = { '\\drawbox': [used.at], '\\draw': [used.at], '\\x@draw': [used.at], '\\withdraw': [used.at] };
  const f = T.find(d, 'draw', [], { names, text: {}, sigs: new Map() }, '');
  assert.deepEqual(f.cmds.map((g) => g.name), ['\\draw', '\\drawbox'], 'the exact one, then those that begin so');
  assert.deepEqual(f.near.map((g) => g.name), ['\\withdraw', '\\x@draw'], 'apart those that have it inside, internal names last');
  assert.equal(f.hits[0].p, used, 'what defines \\draw');
  assert.ok(f.hits.slice(1, 4).every((h) => h.p.low.includes('draw')), 'then the names');
  assert.equal(at(used.name), used.at);
});

test('texlive: comments of the code are no documentation, the manual orders the commands', () => {
  for (const t of ['`\\NEWfeature`*v3.1 Under certain circumstances', 'no \\@onlypreamble\\caption@declare@option since 3', 'Takes two arguments and keeps the first.', 'From File: $Id: x.dtx 1 $', 'user commands for the above:']) assert.equal(T.sound(t), '', t);
  assert.ok(T.sound('Typesets a line of the given thickness.'));
  const { d } = real(), html = T.pkg(d, d.byName.get('hyperref'), { v: [], r: [], told: ['\\often', '\\first'] }, { cmds: [{ n: '\\first', k: 'macro', use: '\\first{⟨a⟩}' }, { n: '\\often', k: 'macro', use: '\\often{⟨a⟩}' }] }).html, first = html.slice(html.indexOf('tl-first'));
  assert.ok(first.indexOf('\\often') < first.indexOf('\\first'));
});

test('texlive: the options of a release, and why there are none', () => {
  const { page, first, later } = JSON.parse(python(`import json; from pkgdb import columns, models; of = json.load(open(sys.argv[1]))
runs = {(f, int(y), "load"): {"defs": {}, "model": m} for f, by in of.items() for y, m in by.items()}
page = models.shown(models.history(runs, {}))
first, later = map(columns.packed, models.parts(page))
print(json.dumps({"page": page, "first": first, "later": later}))`, fileURLToPath(new URL('./fixtures/texlive-models.json', import.meta.url))));
  const M = self.satexModel, models = M.unpacked(first), older = M.unpacked(later);
  assert.deepEqual(Object.keys(models['cwpuzzle.sty'].models), ['1'], 'the newest release first');
  for (const [file, of] of Object.entries(older)) Object.assign(models[file].models, of.models);
  for (const [file, of] of Object.entries(page)) assert.deepEqual(models[file].models, { ...of.models }, 'nothing is lost');
  const plain = (html) => html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  const at = (file, year) => self.satexOptions.view(models, M.placed(models, { file, year, feature: '' }), (feature) => `#o=${feature}`, 900);
  const now = at('cwpuzzle.sty', ''), was = plain(at('cwpuzzle.sty', '2025'));
  assert.match(plain(now), /TeX Live 2026 2025 8 2026 11 11 options, download as JSON CSV/);
  assert.match(plain(now), /Choose one french german ngerman/);
  assert.match(plain(now), /Option 2025 2026 Change Huge french huge german 2026: now one of a choice/);
  assert.match(was, /8 options/);
  assert.doesNotMatch(was.slice(0, was.indexOf('Changes')), /french/);
  assert.match(plain(at('picture.sty', '2025')), /SaTeX did not read all options of this release: stopped after 15 s\./);
  assert.doesNotMatch(at('picture.sty', '2026'), /Changes/, 'an option of a release cut off did not come with the next');
  assert.equal(M.placed(models, { file: 'x.sty', year: '1999', feature: '' }).year, '2026');
  assert.match(M.csv(models['cwpuzzle.sty'].models[1]), /^feature,/);
});

test('texlive: the picture has a box for each option or choice, and an arc for each rule between two', () => {
  const flag = (feature, more) => ({ feature, type: 'flag', kind: 'option', parent: feature.split('/')[0], ...more });
  const size = { group: ['size'] };
  const drawn = (rows) => {
    const history = { models: [rows], sizes: [rows.length], in: { 2026: 0 }, open: {}, steps: [] };
    return self.satexOptions.view({ 'a.sty': history }, { file: 'a.sty', year: '2026', feature: '' }, String, 600);
  };
  const boxes = (html) => [...html.matchAll(/<title>(.*?)<\/title>/g)].map((m) => m[1]);
  const arcs = (html) => [...html.matchAll(/data-ends="(\d+ \d+)" class="tl-(\w+)"/g)].map((m) => m.slice(1).join(' '));
  const few = drawn([
    flag('a/x', { ...size, excludes: ['a/y', 'a/z'] }),
    flag('a/y', size),
    flag('a/z', { excludes: ['a/x'], implies: ['a/v'] }),
    flag('a/v'),
  ]);
  assert.deepEqual(boxes(few), ['x | y', 'z', 'v']);
  assert.deepEqual(arcs(few), ['0 1 apart', '1 2 along'], 'what a choice says already is no arc');
  const many = Array.from({ length: 70 }, (_, i) => flag(`${i % 2 ? 'a' : 'b'}/${i}`));
  assert.deepEqual(boxes(drawn(many)), ['b (35)', 'a (35)']);
});

test('texlive: what became of an option, from the changes and the newest release alone', () => {
  const step = (year, more) => ({ year, since: String(year - 1), added: [], removed: [], changed: {}, ...more });
  const steps = [step('2026', { removed: ['a/old'], changed: { 'a/x': {} } }), step('2024', { added: ['a/new', 'a/old'] })];
  const history = { models: { 2: [{ feature: 'a/x' }, { feature: 'a/new' }] }, sizes: [1, 3, 2], in: { 2023: 0, 2024: 1, 2025: 1, 2026: 2 }, open: { 2022: 'time' }, steps };
  const fates = (feature) => ['2022', '2023', '2024', '2025', '2026'].map((year) => self.satexModel.fateOf(history, feature, year));
  assert.deepEqual(fates('a/x'), ['open', 'same', 'same', 'same', 'changed']);
  assert.deepEqual(fates('a/new'), ['open', 'none', 'new', 'same', 'same']);
  assert.deepEqual(fates('a/old'), ['open', 'none', 'new', 'same', 'gone']);
});

test('texlive: options tried together', () => {
  const rows = [
    { feature: 'a/x', type: 'flag', kind: 'option', group: ['\\size'], excludes: ['a/z'] },
    { feature: 'a/y', type: 'flag', kind: 'option', group: ['\\size'], implies: ['a/v'] },
    { feature: 'a/w', type: 'flag', kind: 'option', group: ['\\size'], initial: true },
    { feature: 'a/z', type: 'flag', kind: 'option' },
    { feature: 'a/v', type: 'value', kind: 'option' },
    { feature: '/a/k', type: 'value', kind: 'key' },
    { feature: 'a/k', type: 'value', kind: 'key' },
  ];
  const M = self.satexModel, given = (...names) => names.map((feature) => ({ feature, value: feature.endsWith('k') ? '1, 2' : '' }));
  const states = (...names) => Object.fromEntries(self.satexOptions.outcome(rows, given(...names), (f) => f).states);
  assert.deepEqual(states('a/y'), { 'a/y': 'given', 'a/v': 'along', 'a/w': 'replaced' });
  assert.deepEqual(states('a/x', 'a/y'), { 'a/x': 'either', 'a/y': 'either', 'a/v': 'along', 'a/w': 'replaced' });
  assert.deepEqual(states('a/z', 'a/x'), { 'a/z': 'clash', 'a/x': 'clash', 'a/w': 'replaced' });
  assert.equal(M.latex('a.cls', rows, given('a/x', '/a/k')), '\\documentclass[x]{a}\n\\pgfkeys{/a/k={1, 2}}');
  assert.equal(M.latex('a.sty', rows, given('a/k')), null);
});

test('texlive: a name says how each package stands to it, the strongest first', () => {
  const { d, x } = real(), at = (n) => d.byName.get(n).at;
  const lists = { redefines: { '\\section': [[at('hyperref'), 'hyperref.sty', 7]] }, mentions: { '\\section': [at('caption')] } };
  const hits = T.search(d, '\\section', [], { ...x, lists }).map((h) => [h.p.name, h.why]);
  assert.deepEqual(hits.slice(1), [['hyperref', 'redefines \\section, hyperref.sty:7'], ['caption', '\\section named in its description, not analyzed yet']]);
});

test('texlive: the check of the mirrors in its own words, nothing when its files are not as known', () => {
  const list = 'web,checked,status,warning\nhttps://a.org/ctan,2026-12-25T12:48:08Z,OK,\nhttp://b.org,2026-12-24T01:00:00Z,OUTDATED,"44 hours, behind"\n', html = T.mirrors(list);
  assert.match(html.replace(/<[^>]+>/g, ''), /^2 CTAN mirrors1 outdated1 ok$/);
  for (const bad of ['', '<!doctype html>\n<p>gone', 'web,checked,state\na,b,c\n', 'web,checked,status\na,never,OK\n']) assert.equal(T.mirrors(bad), '');
  const files = 'mirror,problem,path,size,modified,md5,finding,details\nhttps://a.org/ctan,check,macros/latex/contrib/foo.zip,1,"2026/01/01 00:00:00",x,damaged,"fails its own check, size=1 time=x"\nhttps://a.org/ctan,check,macros/latex/contrib/foobar/x.sty,1,,x,damaged,\nhttps://a.org/ctan,check,macros/latex/contrib/foo/README,1,,x,minor,"only dates, size=2"\n';
  const one = T.differing(files, '/macros/latex/contrib/foo', '2026-12-25');
  assert.match(one, /broken<\/span> <code>macros\/latex\/contrib\/foo\.zip<\/code> on <a href="[^"]*mirror\/a\.org_ctan\.html"/);
  assert.ok(!/foobar|README/.test(one), 'not of another package, not what is harmless');
  assert.equal(T.differing(files, '/fonts/x', ''), '');
  assert.equal(T.differing(files, '', ''), '');
});

test('texlive: the overview says of how many packages the analyzed are, and names those no engine has a file for', () => {
  const { d } = real(), none = d.packages.filter((p) => p.cmds === null && p.where === 0 && !p.loads);
  const said = T.overview(d).html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  const html = T.overview(d).html.split('</section>')[0];
  assert.ok(said.includes(`${d.packages.length.toLocaleString('en')} packages`));
  assert.equal(html.split('class="tl-whole"').length, 2, 'one bar');
  assert.ok(html.includes('<details class="tl-sum-more">') && !html.includes('<details open'), 'the rest is folded');
  assert.equal(T.search(d, '', [['has', 'unloadable']]).length, none.length);
  assert.equal(said.includes('No file for any engine'), none.length > 0);
});

test('texlive: a load counts the bytes that come, of a total the manifest gave before', async () => {
  const rows = [...Array(20000).keys()], packed = gzipSync(JSON.stringify(rows)), small = gzipSync('[1]');
  const one = { 'index.json': 'a', 'files.json': 'b' }, real = globalThis.fetch;
  let manifest = { one, many: {}, size: { 'index.json': packed.length, 'files.json': small.length } }, fail = false;
  globalThis.fetch = async (url) => {
    const file = String(url).split('/').pop(), bytes = file === 'a.bin' ? packed : small;
    if (file === 'm.json') return new Response(JSON.stringify(manifest));
    if (fail) return new Response('', { status: 500 });
    let at = 0;
    return new Response(new ReadableStream({ pull(c) { if (at < bytes.length) c.enqueue(bytes.subarray(at, at += 7000)); else c.close(); } }));
  };
  const load = async (names) => {
    const told = [], broke = [];
    const data = T.store('http://x/data/m.json', () => {}, (a) => told.push(a), (f) => broke.push(f));
    await data.expect(names);
    const got = await Promise.all(names.map((n) => data.get(n))).catch(() => null);
    return { told, broke, got, data };
  };
  try {
    const all = packed.length + small.length, first = await load(['index.json', 'files.json']);
    assert.deepEqual([first.told[0].got, first.told[0].total, first.told[0].slot], [0, all, 'index.json'], 'the total is known first');
    assert.ok(first.told.length > 3 && first.told.every((a, i) => a.total === all && (!i || a.got >= first.told[i - 1].got)), 'it rises');
    assert.deepEqual([first.told.at(-1).got, first.told.at(-1).unpacking, first.told.filter((a) => a.unpacking).length], [all, true, 1]);
    const n = first.told.length;
    await first.data.expect(['index.json']);
    await first.data.get('index.json');
    assert.equal(first.told.length, n, 'what is there already says nothing');

    manifest = { one, many: {} };
    const old = await load(['index.json']);
    assert.ok(old.got && old.told.every((a) => a.total === null), 'an old manifest has no percentage');
    manifest = { one, many: {}, size: { 'index.json': 10 } };
    const other = await load(['index.json']);
    assert.equal(other.told.at(-1).total, null, 'nor has a file longer than said');

    fail = true;
    const lost = await load(['index.json']);
    assert.deepEqual([lost.got, lost.broke], [null, ['index.json (a.bin)']]);
    fail = false;
    assert.deepEqual((await lost.data.get('index.json')).length, rows.length, 'it can be tried again');
  } finally {
    globalThis.fetch = real;
  }
});

test('texlive: the bar says sizes and percent, never 100 before the page is there', () => {
  assert.deepEqual(T.arrival('package list', { got: 1.2e6, total: 2.1e6 }), { text: 'Package list, 1.2 of 2.1 MB, 57%', done: 0.57 });
  assert.equal(T.arrival('lists', { got: 150000, total: 150000 }).done, 0.99);
  assert.deepEqual(T.arrival('lists', { got: 3000, total: null }), { text: 'Lists, 3 kB', done: null });
  assert.deepEqual(T.arrival('lists', { got: 9, total: 9, unpacking: true }), { text: 'Unpacking the lists…', done: null });
});

const idsOf = (html) => [...html.matchAll(/<details class="tl-sec tl-cluster[^"]*" id="s-([^"]*)"/g)].map((m) => m[1]);
const titlesOf = (html) => [...html.matchAll(/<summary><h4>(.*?)<\/h4> <span class="tl-n">([\d,]+)</g)].map((m) => [m[1], Number(m[2])]);
const many = (n, more) => Array.from({ length: n }, (_, i) => ({ n: `\\${more.n ?? 'm'}${'abcdefghij'[i % 10]}${'x'.repeat(i)}`, ...more, ...{ n: `\\${more.n ?? 'm'}${'x'.repeat(i)}` } }));

test('texlive: a long list is grouped by the file that defines it, and where a command alone works', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const sat = { analyzed: {}, files: ['tex/latex/a/main.sty', 'tex/latex/a/lib.tex', 'tex/latex/a/one.tex', 'tex/latex/a/two.tex'], own: { 'main.sty': { ident: '2020/01/01 v1 The main file', users: [] } },
    cmds: [...many(30, { n: 'm', f: 0 }), ...many(20, { n: 'l', f: 1 }), { n: '\\solo', f: 2 }, { n: '\\lone', f: 3 }, ...many(4, { n: 'i', f: 0, in: ['tikzpicture', '\\tikz'] }), { n: '\\odd', f: 0, in: ['itemize'] }] };
  const html = T.pkg(d, p, { v: [], r: [] }, sat).html;
  assert.deepEqual(titlesOf(html), [['main.sty', 30], ['lib.tex', 20], ['Other files', 2], ['Only in tikzpicture, \\tikz{…}', 4], ['Only in itemize', 1]]);
  assert.match(html, /<span class="tl-said">The main file<\/span>/);
  assert.match(html, /id="s-commands" open/, 'the groups fold, not the section around them');
  assert.doesNotMatch(html, /tl-cluster[^>]* open/);
  const [first] = idsOf(html);
  assert.equal(first, 'commands~hyperref~main.sty');
  assert.ok(html.includes(`href="#${String(new URLSearchParams({ p: 'hyperref', s: first })).replace('&', '&amp;')}" aria-label="link to the group main.sty"`), 'each group has its address');
  assert.match(T.pkg(d, p, { v: [], r: [] }, sat, '', '\\solo').html, /s=commands%7Ehyperref%7Eother">hyperref</, "a command's page leads back to its group");
  assert.match(html, /<nav class="tl-jump"[^>]*><a href="#p=hyperref&amp;s=commands">57 commands<\/a>/);
});

test('texlive: commands of one file are grouped by what they are, a short list not at all', () => {
  const { d } = real(), p = d.byName.get('hyperref'), sat = (n) => ({ analyzed: {}, files: ['a.cls'], cmds: [...many(n, { n: 'm', f: 0 }), ...many(5, { n: 'l', f: 0, k: 'length' })] });
  assert.deepEqual(titlesOf(T.pkg(d, p, { v: [], r: [] }, sat(40)).html), [['Macros', 40], ['Lengths', 5]]);
  assert.deepEqual(idsOf(T.pkg(d, p, { v: [], r: [] }, sat(30)).html), []);
  const big = T.pkg(d, p, { v: [], r: [] }, sat(250)).html;
  assert.equal(big.match(/id="c-/g).length, 205, 'a group shows its first two hundred');
  assert.match(big, />Show all 250</);
});

test("texlive: a command has a page of its own, with all the data says of it", () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const sat = { analyzed: {}, files: ['tex/a.sty'], own: { 'a.sty': { users: [] }, 'b.sty': { users: [] } }, issues: [{ k: 'clash', n: '\\a', other: 'other-pkg', how: 'differs' }], tls: { 2025: { to: 2026, new: ['\\a'] } },
    cmds: [{ n: '\\a', sig: 'sO{1pt}d()m', o: [1], man: 1, f: 0, l: 7, fx: Array.from({ length: 9 }, (_, i) => `\\chg${i}`) }, { n: '\\a', in: ['tikzpicture'], again: 1 }, { n: '\\b' }] };
  const view = T.pkg(d, p, { v: [], r: [] }, sat, '', '\\a'), said = words(view.html);
  assert.equal(view.title, 'hyperref › \\a');
  assert.match(view.html, /<h2 tabindex="-1">\\a<\/h2>/);
  assert.doesNotMatch(view.html, /id="s-commands"|class="tl-dists"/, 'the command alone, not its package');
  assert.match(said, /Arguments \* optional star \[…\] optional, 1pt if left out \(…\) optional \{…\} required /);
  assert.match(said, /Changes \\chg0, .*\\chg8 .*Releases new in 2026, not in 2025 .*Defined by loading b .*Also defined by other-pkg other text .*names it/);
  assert.match(said, /Works only in tikzpicture .*Arguments not known/, 'both meanings of the name');
  const row = T.pkg(d, p, { v: [], r: [] }, sat).html;
  assert.equal(row.match(/class="tl-tag tl-fx">\\chg/g).length, 6, 'a row says the first changes only');
  assert.match(words(row), /\+3 more changes/);
});

test("texlive: a command's page lists its group, and an address with nothing known says so", () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const sat = { analyzed: {}, cmds: [...many(40, { n: 'm' }), { n: '\\x', k: 'length' }, { n: '\\y', k: 'length' }, { n: '\\z', k: 'length' }] };
  assert.match(words(T.pkg(d, p, { v: [], r: [] }, sat, '', '\\y').html), /In the same group \\x \\z $/, 'its group, not the list');
  const none = T.pkg(d, p, { v: [], r: [] }, sat, '', '\\nowhere').html;
  assert.match(none, /Nothing is known of <code>\\nowhere<\/code> in hyperref\./);
  assert.doesNotMatch(/<nav class="tl-crumbs".*?<\/nav>/s.exec(none)[0], /nowhere/, 'no breadcrumb for what is not shown');
});

test('texlive: a file shows what works only inside an environment it gives', () => {
  const { d } = real(), pgf = d.byName.get('pgf');
  const sat = { analyzed: {}, own: { 'pgf.sty': { users: [] }, 'tikz.sty': { users: [] } }, cmds: [
    { n: 'env:tikzpicture', k: 'environment', o: [1] }, { n: '\\draw', in: ['tikzpicture', '\\tikz'] }, { n: '\\pic', in: ['elsewhere'] }] };
  const html = T.pkg(d, pgf, { v: [], r: [] }, sat, '', '', false, 'tikz.sty').html;
  assert.match(html, /\\draw<\/b>/);
  assert.doesNotMatch(html, /\\pic<\/b>/);
  assert.match(T.pkg(d, pgf, { v: [], r: [] }, sat, '', '\\draw', false, 'tikz.sty').html, /<h2 tabindex="-1">\\draw<\/h2>/);
});

test('texlive: what is loaded by a command of its own has a section, a group a command and a page a file', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const names = ['calc', 'positioning', 'arrows.meta', ...Array.from({ length: 30 }, (_, i) => `lib${i}`)];
  const via = Object.fromEntries(names.map((n) => [`tikzlibrary${n}.code.tex`, `\\usepackage{tikz}\n\\usetikzlibrary{${n}}`]));
  via['other.tex'] = '\\usepackage{hyperref}\n\\usetheme{Boxes}';
  via['german.ldf'] = '\\usepackage[german]{hyperref}';
  via['apa.bbx'] = '\\usepackage[bibstyle=apa]{hyperref}';
  const sat = { analyzed: {}, main: 'hyperref.sty', via, files: ['tex/tikzlibrarycalc.code.tex'], cmds: [{ n: '\\calcthing', f: 0 }] };
  const html = T.pkg(d, p, { v: [], r: [] }, sat).html, head = html.slice(0, html.indexOf('id="s-'));
  assert.doesNotMatch(head, /usetikzlibrary|usetheme/, 'nothing of them at the top');
  assert.match(head, /s=libraries">36 files</);
  assert.match(html, /<h4>Loaded with <code>\\usetikzlibrary<\/code> <span class="tl-n">33</);
  assert.match(html, /Loaded with <code>\\usepackage\[…\]\{hyperref\}<\/code>[\s\S]*?>german</);
  assert.match(html, /Loaded with <code>\\usepackage\[bibstyle=…\]\{hyperref\}<\/code>[\s\S]*?>apa</);
  assert.match(html, />calc<\/a> <small class="muted">1 command</);
  assert.match(html, /Filter 33 libraries[\s\S]*<summary>9 more</);
  const file = T.pkg(d, p, { v: [], r: [] }, sat, '', 'file:tikzlibrarycalc.code.tex');
  assert.equal(file.title, 'hyperref › calc');
  const tikz = T.pkg(d, d.byName.get('pgf'), { v: [], r: [] }, { analyzed: {}, own: { 'tikz.sty': { users: [] } }, cmds: [], via }, '', '', false, 'tikz.sty').html;
  assert.match(tikz, /Loaded with \\usetikzlibrary<\/h3>/, 'a file lists what is loaded after it');
  assert.doesNotMatch(tikz, /usetheme/);
  assert.match(file.html, /data-copy="\\usepackage\{tikz\}\n\\usetikzlibrary\{calc\}"/);
  assert.match(file.html, /\\calcthing/);
});

test('texlive: files that say nothing of themselves stand side by side, and a version is no purpose', () => {
  const { d } = real(), p = d.byName.get('hyperref');
  const own = Object.fromEntries([['pages.sty', { ident: '2011/01/05 ver 0.02', users: [] }], ['main.sty', { ident: '2020/01/01 v1 Links', users: [] }], ...Array.from({ length: 40 }, (_, i) => [`f${i}.sty`, { ident: '', users: [] }])]);
  const html = T.pkg(d, p, { v: [], r: [] }, { analyzed: {}, main: 'main.sty', own }).html, parts = html.slice(html.indexOf('id="s-parts"'));
  assert.doesNotMatch(parts, /ver 0\.02/);
  assert.match(parts, /<ul class="tl-told"><li><a [^>]*><code>\\usepackage\{main\}<\/code><\/a><span>Links<\/span><\/li><\/ul>/);
  assert.match(parts, /Filter 41 files[\s\S]*<ul class="tl-grid">[\s\S]*<summary>17 more</);
});

test('texlive: a release says its numbers, links its years and lists, and says what is new', () => {
  const { d } = real(), year = d.years.at(-1), html = T.release(d, year, '').html;
  for (const y of d.years) assert.ok(html.includes(`<a href="#y=${y}"${y === year ? ' aria-current="page"' : ''}>${y}</a>`), `${y} is a way`);
  assert.match(html, new RegExp(`<dt>Packages</dt><dd><a href="#in=${year}"`));
  assert.match(html, new RegExp(`<dt>New</dt><dd><a href="#y=${year}&amp;c=added"|<dt>New</dt><dd>0<`));
  const told = { ...d, packages: d.packages.map((p) => ({ ...p, short: `about ${p.name}` })) };
  const sections = T.release(told, year, '').html.split('<details ').slice(1), of = (c) => sections.find((s) => s.includes(`data-c="${c}"`));
  assert.ok(!of('added').includes('<li>') || /<li><a [^>]*>([^<]+)<\/a> <small>about \1<\/small>/.test(of('added')), 'a new package says what it is');
  assert.ok(!of('updated').includes('<small>'), 'the updated ones are too many for that');
});

test('texlive: the card of a package holds only what the data knows', () => {
  const { d } = real(), p = { ...d.byName.get('hyperref'), short: 'Links in LaTeX', cmds: 12, needed: 3, changed: 20000 };
  const html = T.card(d, p, {});
  assert.match(html, /<b>hyperref<\/b>/);
  assert.match(html, /Links in LaTeX/);
  assert.match(html, /<dt>Engines<\/dt>/);
  assert.match(html, /<dt>Last change<\/dt><dd>4 Oct 2024/);
  assert.match(html, /<dt>Commands<\/dt><dd>12<\/dd>/);
  assert.match(html, /<dt>Used by<\/dt><dd>3 packages<\/dd>/);
  const bare = T.card(d, { ...p, cmds: null, needed: 0, changed: null, year: 0 }, {});
  assert.doesNotMatch(bare, /Last change|Commands|Used by/);
});

test('texlive: the overview says what changed last, and its bar, numbers and groups lead on', () => {
  const { d } = real(), dated = { ...d, packages: d.packages.map((p, i) => ({ ...p, changed: p.name === 'hyperref' ? 30000 : 10000 + i })) };
  const v = T.overview(dated), head = v.html.split('</section>')[0];
  assert.match(head, /Changed last<\/h3><ul><li><a href="#p=hyperref">hyperref<\/a>/);
  assert.match(head, /<a href="#sort=-changed">All by date<\/a>/);
  const bar = /<div class="tl-whole" aria-hidden="true">(.*?)<\/div>/.exec(head)[1];
  assert.match(bar, /^<a [^>]*href="#[^"]+" tabindex="-1" data-tip="[\d,]+ [^"]+"/);
  const svg = T.drawn(v.plots.releases, 900), year = d.releases.at(-1);
  assert.ok(!year.added || svg.includes(`<a class="tl-under-go" href="#y=${year.year}&amp;c=added" aria-label="${year.year}: ${year.added.toLocaleString('en-US')} new">`), 'a number leads to its list');
});

test('texlive: the engine answers a release with what its new packages are, and a name with its card', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'tl-')), real_ = globalThis.fetch;
  process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
  // as the Pages build lays them out: the lists, then the shards the store reads them from
  const code = `import json, pathlib; import test_tlpdb_site as t, tlpdb_site as s; from pkgdb import shards; out = pathlib.Path(sys.argv[1], "out"); t.lists(sys.argv[1]); s.write(t.SATEX, sys.argv[1], str(out)); print(shards.written({str(f.relative_to(out)): f.read_bytes() for f in out.rglob("*.json")}, pathlib.Path(sys.argv[1], "data")))`;
  const manifest = String(python(code, dir)).trim().split('\n').at(-1);
  globalThis.fetch = async (url) => {
    const at = fileURLToPath(url);
    return existsSync(at) ? new Response(readFileSync(at)) : new Response('', { status: 404 });
  };
  try {
    const said = [];
    let heard = () => {};
    const engine = T.engine(new URL(`data/${manifest}`, pathToFileURL(`${dir}/`)).href, (s) => { said.push(s); heard(); });
    const until = (f) => new Promise((ok, bad) => {
      const slow = setTimeout(() => bad(new Error('the engine said nothing')), 10000);
      heard = () => { const s = said.find(f); if (s) { clearTimeout(slow); ok(s); } };
      heard();
    });
    const read = (name) => JSON.parse(readFileSync(join(dir, 'out', name), 'utf8'));
    const short = read('short.json'), { years } = read('index.json'), year = years.at(-1);
    engine.ask({ id: 1, hash: `#y=${year}`, n: 24, all: false });
    const { view } = await until((s) => s.view && s.done);
    assert.match(view.html, /<nav class="tl-years"/);
    assert.ok(view.html.split('<dt>').length > 2, 'its numbers');
    const told = /<li><a href="#p=[^"]+">[^<]+<\/a> <small>([^<]+)<\/small>/.exec(view.html);
    assert.ok(!view.html.includes('data-c="added" open') || told, 'a new package says what it is');
    const at = short.findIndex((s) => s), name = T.decode(read('index.json')).packages[at].name;
    engine.card(name);
    const { card } = await until((s) => s.card);
    assert.equal(card[0], name);
    assert.ok(card[1].includes(`<b>${name}</b>`) && card[1].includes('<dt>Engines</dt>'));
  } finally {
    globalThis.fetch = real_;
  }
});
