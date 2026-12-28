// The Database page (texlive.ts) on data scripts/tlpdb_site.py makes, its search on rows of the real lists, and that
// script's own tests.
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

/** The data of the script tests' two releases: `name => parsed JSON`, and the `names` there are. */
function data() {
  const dir = mkdtempSync(join(tmpdir(), 'tl-'));
  process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
  python('import test_tlpdb_site as t, tlpdb_site as s; t.lists(sys.argv[1]); s.write(sys.argv[1], sys.argv[1] + "/out")', dir);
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
/** `[description, files]` of each as `decode` takes them. */
const columns = (pairs) => [pairs.map((p) => p[1]), pairs.map((p) => p[0])];
/** Rows of the real lists: those the queries touch in full, all others of CTAN and TeX Live by name. */
const real = () => {
  const rest = F.rest.split(' '), d = T.decode({ ...F.index, packages: [...F.index.packages, ...rest.map((n) => [n, 0, 0, [], [], 0, 3, 3])] }, ...columns(F.short)), at = (n) => d.byName.get(n).at;
  const names = { '\\+fbox': [at('pgf')], '\\fbox': [at('fbox'), at('latex')], '\\section': [at('latex')], '\\toprule': [at('booktabs')], '\\tikz': [at('pgf')], '\\tikzset': [at('pgf')], '\\xmakefirstuc': [at('caption')], 'env:tabularx': [at('tools')], 'env:tikzcd': [at('tikz-cd')], 'env:algorithm': [at('algorithms'), at('algorithm2e')] };
  return { d, x: { names, text: { ...F.text, efbox: 'An \\fbox with options.' } } };
};

// What a person types and the package they mean: exact name, file, command, start of the name, words, typo.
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
  assert.ok(all.length > 1 && all.slice(1).every((w) => /^(mentions|defines) \\fbox$/.test(w)), 'who mentions it comes after');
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
  // what is asked, and packages that must be among the first five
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
  // a word only a README has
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
  assert.equal(T.hue(['format', 'lualatex']), T.hue(['engine', 'lualatex']));
  assert.notEqual(T.hue(['format', 'latex']), T.hue(['format', 'context']));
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
  assert.ok(s('topic: gra').includes('topic,graphics'));
  assert.ok(s('new in 2025').includes('new,2025'));
  assert.deepEqual(s('\\top'), []);
  assert.deepEqual(s(''), [], 'the legend has the ones at hand');
});

test('texlive: a filter taken stays in its place, one that is not at hand joins its group', () => {
  const { d } = real(), of = (...chips) => T.filterGroups(d, chips);
  const group = (l, name) => l.find((g) => g.name === name)?.filters.map((f) => [f.of[1], f.on]);
  const none = of(), taken = of(['kind', 'class'], ['topic', 'chess'], ['license', 'lppl']);
  assert.deepEqual(group(taken, 'Kind').map((f) => f[0]), group(none, 'Kind').map((f) => f[0]));
  assert.deepEqual(group(taken, 'Kind').filter((f) => f[1]), [['class', true]]);
  assert.deepEqual(group(taken, 'Topic').at(-1), ['chess', true]);
  assert.deepEqual([group(none, 'License'), group(taken, 'License')], [undefined, [['lppl', true]]]);
  const html = T.filterRows(taken, (g) => g.name === 'Topic');
  assert.match(html, /data-filter="kind:class" aria-pressed="true"/);
  assert.match(html, /data-fold="Topic" aria-expanded="false">Topic <small>1 of 4</);
  assert.doesNotMatch(html, /data-filter="topic:/, 'folded to its header');
  assert.match(html, /data-all="License" aria-pressed="true"/);
});

test('texlive: numbers of engines that stand on few packages say so', () => {
  const { d } = real(), all = d.packages.filter((p) => p.loads).length, latex = ['latex', ['pdflatex', 'xelatex'], 1, [4, 5]];
  const lists = { engines: { pdflatex: { ok: [0] }, xelatex: { ok: [0] } } };
  const header = (answered, ...chips) => {
    const groups = T.filterGroups({ ...d, engines: [latex], stats: { ...d.stats, answered } }, chips, lists);
    return /Engine <small>([^<]*)/.exec(T.filterRows(groups, (g) => g.few !== undefined));
  };
  assert.equal(header(21)[1], '21 checked');
  assert.equal(header(21, ['engine', 'xelatex'])[1], '1 on, 21 checked');
  assert.equal(header(all)[1], '2');
});

test('texlive: what says nothing yet is not there: a filter without a package, plots of few analyzed ones', () => {
  const { d: all } = real(), d = { ...all, packages: all.packages.map((p) => ({ ...p, finds: null })) };
  const findings = (chips = []) => T.filterGroups(d, chips).find((g) => g.name === 'Findings')?.filters.map((f) => f.of[1]);
  assert.ok(T.filterGroups(all, []).some((g) => g.name === 'Findings'));
  assert.equal(findings(), undefined);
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

test('texlive: what a run found is shown, and what it did not find is not', () => {
  const { d } = real(), html = (s) => T.pkg(d, d.byName.get('hyperref'), { v: [], r: [] }, { cmds: [], works: { [d.years.at(-1)]: 'ok' }, ...s }).html;
  assert.match(html({ shell: true }), /<code>-shell-escape<\/code>/);
  assert.doesNotMatch(html({ shell: null }), /shell-escape/);
  assert.match(html({ changed: [{ n: '\\item' }] }), /Commands it changes<\/h3> <span class="tl-n">1</);
  assert.doesNotMatch(html({ changed: [] }), /Commands it changes/);
  const some = { cmds: [{ n: '\\href' }], issues: [{ k: 'other', t: 'x' }] },
    part = html({ ...some, unchecked: ['signatures', 'lint'] });
  assert.match(html({ cmds: [{ n: '\\href', doc: 'a =`\\toprule`=, b' }] }), /a <code>\\toprule<\/code>, b/);
  assert.match(part, /SaTeX(?:'|&#39;)s findings<\/h3> <span class="tl-n">1 \+ \?</);
  assert.match(html({ unchecked: ['lint'] }), /SaTeX(?:'|&#39;)s findings<\/h3> <span class="tl-n">\?</);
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
    list('has', 'unloadable'),
    list('has', 'foreign'),
  ], ['ab', 'a', 'b', 'c', 'f', 'm']);
  assert.equal(T.chipText(d, ['day', '2026-11-23']), 'analyzed on 23 Nov 2026');
  assert.equal(
    T.find(d, '', [], {}, '-day').hits.map((h) => h.p.name).join(''),
    'abcfm',
    'the newest first, the unknown last',
  );
  assert.match(
    words(T.overview(d).html),
    /Analyzed by SaTeX last on 27 Dec 2026 2 analyzed 1 not analyzed yet 1 for a format SaTeX does not read No file for any engine 1 Fonts/,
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
  assert.match(html({ d: d.years.map(() => '2020-01-12') }), /tl-date">2020-01-12</);
  assert.match(words(html({ tree: [['tex/a', 1]], treeAll: 669 })), /1 of 669 files shown\. Show all/);
});

test('texlive: a year no filter knows is answered with those there are', () => {
  const { d } = real();
  assert.match(T.read(d, 'gone:1999 ').wrong[0][1], /^no gone “1999”, only \d{4}, .*2026$/);
  assert.equal(T.read(d, 'license:xyzzy ').wrong[0][1], 'no license “xyzzy”');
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
  const e = { ...d, packages: [...d.packages], engines: [['latex', ['pdflatex', 'xelatex'], 1, [7, 5]]] };
  assert.equal(T.size(e, ['engine', 'xelatex']), 5);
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

test('texlive: the year of the last version is a filter', () => {
  const { d } = real(), of = (l) => ({ ...d, packages: d.packages.map((p, i) => ({ ...p, where: 0, year: l(i) })) }), v = T.overview(of((i) => i % 3 ? 2024 : 1995));
  assert.equal(v.plots.dated.n[0] + v.plots.dated.n[24], d.packages.length);
  assert.ok(T.drawn(v.plots.dated, 330).includes('dated=1-2000'));
  assert.equal(T.search(of((i) => i % 3 ? 2024 : 1995), '', [['dated', '2024']]).length, v.plots.dated.n[24]);
  assert.ok(!T.overview(of((i) => i < 50 ? 2024 : 0)).plots.dated, 'not of a handful');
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

test('texlive: loads on one side, who uses it on the other, the rest as a number', () => {
  const { d } = real(), names = d.packages.slice(0, 40).map((p) => p.name), p = { ...d.byName.get('hyperref'), needed: 350 }, v = T.pkg(d, p, { v: [], r: [], uses: names.slice(0, 5), needed: names });
  const g = v.plots.graph;
  assert.ok(g.loads.length <= 12 && g.needs.length <= 12 && g.needs.length + g.more[1] === 350);
  for (const w of [260, 900]) { const svg = T.drawn(g, w); assert.match(svg, />\+ 343 more</); assert.equal(svg.match(/<a class="tl-node/g).length, g.loads.length + g.needs.length + 1); }
  assert.match(v.html, /href="#loads=hyperref&amp;sort=-needed">Used by 350</, 'and all a click away');
});

test('texlive: a load under a condition is dashed, counted apart and named', () => {
  const { d } = real(), page = (when, uses = ['xcolor', 'ifxetex', 'pgf']) => T.pkg(d, { ...d.byName.get('booktabs'), needed: 0 }, { v: [], r: [], uses, when }), g = page({ xcolor: 'table', pgf: 'tikz' }).plots.graph;
  assert.deepEqual([g.loads[0][2], g.some, g.opts], [undefined, 2, true], 'the plain ones first');
  for (const w of [260, 900]) {
    const svg = T.drawn(g, w);
    assert.equal(svg.match(/tl-dashed/g).length, 2);
    assert.match(svg, />loads 1 · 2 with options</);
    assert.match(svg, /loaded with the option table/);
  }
  assert.match(T.drawn(page({ pgf: '' }).plots.graph, 900), />loads 2 · 1 under a condition</);
  const test = page({ xcolor: 'table, \\ifpdf \\else', pgf: '\\IfFileExists{x, y.sty}' });
  assert.match(T.drawn(test.plots.graph, 900), />loads 1 · 2 under a condition</);
  assert.match(T.drawn(test.plots.graph, 900), /loaded with the option table or behind \\ifpdf \\else"/);
  assert.match(T.drawn(test.plots.graph, 900), /loaded behind \\IfFileExists\{x, y\.sty\}"/);
  assert.doesNotMatch(T.drawn(page().plots.graph, 900), /tl-dashed| · /);
  assert.doesNotMatch(page().html, /id="s-loads"/, 'no list beside a graph that shows all');
  const run = T.pkg(d, d.byName.get('booktabs'), { v: [], r: [], uses: ['pgf'], when: { xcolor: 'table' } }, { cmds: [], loads: [['package', 'pgf', '', '', 'read']] }).plots.graph;
  assert.deepEqual(run.loads.map((l) => [l[0], l[2]]), [['pgf', undefined], ['xcolor', 'table']], 'a run without the option');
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
  // CTAN lists the class on its own, as part of latex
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
  assert.match(html, /<h3>Options and keys<\/h3> <span class="tl-tag tl-warn"[^>]*>WIP<\/span><\/summary><p>Work in progress: what options do together can still be wrong\.<\/p>/);
  assert.match(html, /of book/);
  assert.doesNotMatch(html, /alltt|LuaLaTeX/);
  const bundle = T.pkg(d, latex, { v: [], r: [] }, sat).html;
  assert.match(bundle, /<h4>Classes<\/h4><ul class="tl-names"><li><a href="#p=book">book<\/a>/);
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
  assert.deepEqual(topics({ tagging: 'unchecked' }), ['luatex', 'tagged-pdf', 'hyper']);
  assert.doesNotMatch(T.pkg(d, p, { v: [], r: [] }, { cmds: [], tagging: 'unchecked' }).html, /<dt>Tagged PDF/);
  const fx = T.pkg(d, p, { v: [], r: [] }, { cmds: [], effects: [' ', '\t', '\ufeff', '\u0301', '_'].map((c) => [`catcode of ${c}`, 'was Other', 1]) }).html;
  for (const said of ['space', 'tab', 'U+FEFF', '◌\u0301', '_']) assert.ok(fx.includes(`catcode of ${said}<`), said);
});

test('texlive: only settled failures are named, by their cause', () => {
  const { d } = real(), html = (names) => T.overview({ ...d, stats: { ...d.stats, sat: { common: { loads: { packages: 60, years: [2025, 2026], ok: [59, 58], bad: [0, 3], names } } } } }).html;
  const bad = ['bad', 'Package a Error: x < y. See the a package documentat', ''], v = html([['hyperref', { 2025: 'open', 2026: bad }], ['tools', { 2026: ['bad', 'raw', 'LuaTeX only'] }], ['booktabs', { 2026: bad }], ['pgf', { 2026: 'open' }]]);
  assert.match(v, /<a href="#p=hyperref">hyperref<\/a> <small>x &lt; y<\/small><\/th><td title="cannot be decided">.*?<td title="error">/);
  assert.match(v, /tools<\/a> <small>LuaTeX only<\/small>/);
  assert.doesNotMatch(v, />raw<|<th scope="row"><a href="#p=pgf">/);
  for (const names of [undefined, [], [['pgf', { 2026: 'open' }], ['tools', { 2026: bad }]]]) assert.doesNotMatch(html(names), /do not load/, 'fewer than three rows are no panel');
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
    out = pathlib.Path(d)
    for name in ("index.html", "db/index.html", "wiki/a.html", "draw/index.html", "texlive/index.html"):
        root = "../" * name.count("/"); (out / name).parent.mkdir(exist_ok=True)
        text = f'<head><link rel="search" href="{root}opensearch.xml"></head>' + (f["header"] + "<main></main>" + f["footer"]).replace("{{repository}}", "https://r").replace("{{root}}", root).replace("{{texlivenav}}", f'<a href="{root}db/index.html">Database</a>')
        (out / name).write_text(b.MOVED if name.startswith("texlive") else text if not name.startswith("draw") else text.split("<header")[0])
    at = out / "wiki/a.html"; at.write_text(at.read_text().replace(*sys.argv[2].split("|")) if sys.argv[2] else at.read_text())
    try: b.check_chrome(out, True); print("whole")
    except sem.Missing as e: print(e)
`, new URL('..', import.meta.url).pathname, change).toString().trim();
  assert.equal(run(''), 'whole');
  assert.match(run('MIT license|x'), /wiki\/a\.html has 0 of the site's footers/);
  assert.match(run('Playground|Play'), /the header of wiki\/a\.html is not that of db\/index\.html/);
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
  const el = () => ({ textContent: '', innerHTML: '', value: '', placeholder: '', hidden: true, clientWidth: 900, dataset: {}, classList: { toggle() {} }, children: [], addEventListener() {}, setAttribute() {}, removeAttribute() {}, contains: () => false, querySelector: () => null, querySelectorAll: () => [], focus() {} });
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
    // the files of the build `now`, each by the build's name and its own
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
    assert.match(view(), /not available.*data-again/, 'an error only where the data there now has it not');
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
  assert.deepEqual(found.map((g) => g.name).slice(0, 2), ['\\foo', '\\Foo'], 'itself, then another case');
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
  const all = T.line(found[0], { sigs }).split('<div>').slice(1);
  assert.equal(all.length, 2, 'two ways to call it');
  assert.match(text(all[0]), /^\\foo\[⟨a⟩\]\{⟨b⟩\}function/);
  assert.match(text(all[1]), /^\\foo\{⟨b⟩\}/);
  assert.match(all[1], new RegExp(`also in</span> <a [^>]*>${found[0].by[2].name}</a>`), 'nothing said of arguments not known');
  assert.ok(!text(all[0]).includes('also in'));
  assert.match(T.line({ name: '\\foo', by: d.packages.slice(0, 9) }, {}), /data-by="\\foo"[^>]*>\+3</, 'the rest a key away');
});

test('texlive: the check of the mirrors in its own words, nothing when its files are not as known', () => {
  const list = 'web,checked,status,warning\nhttps://a.org/ctan,2026-12-25T12:48:08Z,OK,\nhttp://b.org,2026-12-24T01:00:00Z,OUTDATED,"44 hours, behind"\n', html = T.mirrors(list);
  assert.match(html.replace(/<[^>]+>/g, ''), /^CTAN mirrors 21 OUTDATED1 OKctan-check, 2026-12-25 12:48 UTC$/);
  for (const bad of ['', '<!doctype html>\n<p>gone', 'web,checked,state\na,b,c\n', 'web,checked,status\na,never,OK\n']) assert.equal(T.mirrors(bad), '');
  const files = 'mirror,problem,path,size,modified,md5,finding,details\nhttps://a.org/ctan,check,macros/latex/contrib/foo.zip,1,"2026/01/01 00:00:00",x,damaged,"fails its own check, size=1 time=x"\nhttps://a.org/ctan,check,macros/latex/contrib/foobar/x.sty,1,,x,damaged,\nhttps://a.org/ctan,check,macros/latex/contrib/foo/README,1,,x,minor,"only dates, size=2"\n';
  const one = T.differing(files, '/macros/latex/contrib/foo', '2026-12-25');
  assert.match(one, /broken<\/span> <code>macros\/latex\/contrib\/foo\.zip<\/code> on <a href="[^"]*mirror\/a\.org_ctan\.html"/);
  assert.ok(!/foobar|README/.test(one), 'not of another package, not what is harmless');
  assert.equal(T.differing(files, '/fonts/x', ''), '');
  assert.equal(T.differing(files, '', ''), '');
});

test('texlive: kinds, formats and what replaces what', () => {
  const { d } = real(), rows = [['foo', 1, 0, [], [], 1], ['bar', 1, 0, [], [], 1], ['font-a', 1, 0, [0], [], 1], ['x-beamer', 1, 0, [], [], 1], ['tool', 1, 0, [], [], 1]], i = { years: [2026], releases: [], topics: ['font-serif'], licenses: [], shards: 1, packages: rows }, short = [['', 'foo.cls foo-x.sty'], ['', 'bar.sty extra.cls'], ['', 'font-a.sty'], ['', 'beamerthemex.sty'], ['', '']];
  assert.deepEqual(T.decode(i, ...columns(short)).packages.map((p) => p.what), ['class', 'package', 'font', 'theme', 'other'], 'by files and topics where the data does not say');
  const given = T.decode({ ...i, kinds: ['tool', 'bib'], formats: ['latex', 'context'], packages: rows.map((r, k) => [...r, 0, 0, 0, 0, 0, 0, 0, k ? 1 : 0, k % 4]) }, ...columns(short));
  assert.deepEqual(given.packages.map((p) => p.what), ['tool', 'bib', 'bib', 'bib', 'bib']);
  assert.deepEqual(T.search(given, '', [['format', 'context'], ['kind', 'bib']]).map((h) => h.p.name).sort(), ['font-a', 'x-beamer']);
  assert.equal(T.chipText(given, ['format', 'context']), 'ConTeXt');
  const list = [['caption2', 'caption', 5, '3.0'], ['a', 'b', 4], ['b', 'c', 3, 2020], ['x', 'y', 2], ['y', 'x', 1]], html = T.overview({ ...d, stats: { ...d.stats, instead: list } }).html, text = html.slice(html.indexOf('Superseded')).replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  assert.match(text, /^Superseded 3 caption2 → caption 3\.0 5 a → c 4 b → c 2020 3 /, 'the end of the chain, no loop');
});

test('texlive: filters written in the query are the chips', () => {
  const { d } = real(),
    lists = {
      engines: {
        xelatex: { ok: [1, 2, 3], fails: [4] },
        pdflatex: { ok: [2], fails: [1] },
        lualatex: { ok: [1, 2], fails: [] },
      },
    },
    e = { ...d, engines: ENGINES };
  const r = (q) => T.read(e, q, lists), chips = (q) => r(q).chips.map((c) => c.join(' ')).join();
  assert.equal(chips('kind:class tikz engine:XeLaTeX'), 'kind class,engine xelatex');
  assert.equal(r('kind:class tikz engine:XeLaTeX').words, 'tikz');
  assert.equal(r('kind:class tikz').done, 'tikz', 'a filter that is finished leaves the box');
  assert.equal(r('tikz kind:class').done, 'tikz kind:class', 'one at the end may go on');
  assert.equal(r('tikz kind:class ').done, 'tikz ');
  assert.equal(chips('-kind:font licence:lppl1.3 in:2022 -loads:PGF '), 'kind !font,license lppl1.3,in 2022,loads !pgf');
  assert.equal(r('kind:cla').open.v, 'cla', 'half a value asks for nothing yet');
  assert.deepEqual(T.offers(e, 'kind:cl', [], { lists }).map((c) => c.join()), ['kind,class']);
  assert.deepEqual(r('kind:clss x').wrong, [['kind:clss', 'no kind “clss”', 'kind:class']]);
  assert.deepEqual(r('licens:mit ').wrong, [['licens:mit', 'no filter “licens”', 'license:mit']]);
  assert.equal(r('https://ctan.org').wrong.length, 0);
  assert.equal(r('cmd:section').words, '\\section');
  assert.equal(r('env:tikz').words, 'env:tikz');
  assert.equal(r('"draw tre').open.k, 'phrase');
  for (const c of [['kind', '!font'], ['topic', 'maths'], ['loads', 'pgf'], ['in', '2022'], ['engine', 'xelatex']]) assert.equal(chips(`${T.written(c)} `), c.join(' '), 'there and back');
  const at = (...c) => T.search(e, '', c, { lists }).map((h) => h.p.at).sort((a, b) => a - b);
  assert.deepEqual(at(['engine', 'xelatex']), [1, 2, 3], 'all that load with it, not only with it');
  assert.deepEqual(at(['engine', 'xelatex'], ['engine', '!pdflatex']), [1, 3]);
  assert.deepEqual(at(['sole', 'xelatex']), [], 'the others must have failed, not be unchecked');
  assert.ok(!at(['unrun', 'xelatex']).some((n) => n > 0 && n < 5));
});

test('texlive: phrases, words left out, patterns, letters in order', () => {
  const { d, x } = real(), n = (q, more = {}) => T.search(d, q, [], { ...x, ...more }).map((h) => h.p.name);
  const all = n('table'), less = n('table -long');
  assert.ok(less.length && less.length < all.length && !less.some((p) => /long/.test(p)));
  const p = d.packages.find((q) => q.short.split(' ').length > 3), words = p.short.split(' ').slice(0, 3).join(' ');
  if (!/["\\*]/.test(words)) assert.ok(n(`"${words}"`).includes(p.name));
  assert.ok(n('/^pgf/').every((s, i) => i || /^pgf/.test(s)) && n('/^pgf/')[0].startsWith('pgf'));
  assert.equal(n('pg*')[0].slice(0, 2), 'pg');
  const names = { '\\includegraphics': [1], '\\include@graphics': [1], '\\section': [2], '\\section*': [2], '\\subsection': [2] }, cmds = (q, ...more) => T.groups(T.named(d, q, names, undefined, null, ...more)).map((g) => g.name);
  assert.deepEqual(cmds('\\inclgr'), ['\\includegraphics', '\\include@graphics'], 'those for the author first');
  assert.equal(cmds('includgraphics')[0], '\\includegraphics', 'a word with a typo');
  assert.deepEqual(cmds('\\section*'), ['\\section*']);
  assert.deepEqual(cmds('\\sub*'), ['\\subsection']);
  assert.deepEqual(cmds('/section$/'), ['\\section', '\\subsection']);
  assert.deepEqual(cmds(`in:${d.packages[2].name}`, true).length, 3, 'a package alone lists what it has');
  assert.equal(T.marked('includegraphics', 'graph'), 'include<mark>graph</mark>ics');
  assert.equal(T.marked('\\toprule', 'toprule'), '\\<mark>toprule</mark>', 'the whole name is a match, too');
  assert.equal(T.marked('includegraphics', 'inclgr'), '<mark>incl</mark>ude<mark>gr</mark>aphics');
  assert.equal(T.marked('<b>', 'x'), '&lt;b&gt;');
  assert.equal(T.pieces('-kind:font "a b" \\x /^a/').filter((b) => b.k !== 'gap').map((b) => b.k).join(), 'field,phrase,command,pattern');
  assert.equal(T.pieces('a  b:"c d" "e').map((b) => b.t).join(''), 'a  b:"c d" "e', 'no letter is lost');
});

test('texlive: keys as a tree, a clash by what it means, the documentation first', () => {
  const { d } = real(), p = d.byName.get('hyperref'), other = d.packages.find((q) => q.needed > 50 && q !== p).name, page = (s, x = {}) => T.pkg(d, p, { v: [], r: [], ...x }, { cmds: [], ...s }).html, plain = (h) => h.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');
  const v = page({ keys: [{ n: 'hyperref/x@y' }, { n: 'hyperref/colorlinks', kind: 'option', type: 'bool', default: 'true', initial: 'false', doc: 'Colours the text of links.', not: ['ocgcolorlinks'] }, { n: 'hyperref/Field/align', kind: 'key', type: 'value' }, { n: 'hyperref/Field/style', kind: 'key', type: 'choice' }, { n: 'hyperref/Field/style/round', kind: 'key', type: 'flag' }] }), t = plain(v);
  assert.match(t, /Options and keys 3 .*colorlinks = true \| false initial: false not with ocgcolorlinks Colours the text of links\./);
  assert.match(t, /Field 2 .*style = round/, 'a value is no key of its own');
  assert.match(plain(page({ keys: [{ n: '/errors/x' }, { n: 'mine' }] })), /Options and keys 1 .*mine/, 'no keys of others');
  const c = page({ issues: [{ k: 'clash', t: `\\foo is also defined by ${other}` }, { k: 'clash', n: '\\bar', other, how: 'wraps', file: 'x.sty', after: 'works' }] });
  assert.match(plain(c), /Names other packages define too 2 /);
  assert.match(plain(c), /not compared yet \\foo/);
  assert.match(plain(c), /x\.sty one loads the other \\bar loaded after: works/);
  assert.ok(!/name clash/.test(c) && c.includes(`href="#p=${other}"`), 'only another meaning is a finding');
  assert.match(plain(page({ issues: [{ k: 'clash', n: '\\bar', other, how: 'differs' }] })), /SaTeX(?:'|&#39;)s findings .*name clash .*another meaning/);
  const g = page({ cmds: [{ n: '\\href', use: '\\href{⟨url⟩}{⟨text⟩}', doc: 'Makes the text a link to the address.' }, { n: '\\x', use: '\\x', doc: '^^A%% x.dtx -- part of something' }] }, { docs: [['hyperref.pdf', ''], ['hyperref-doc.pdf', 'Manual, PDF version']] });
  assert.match(g, /class="tl-manual" href="[^"]*hyperref-doc\.pdf/);
  assert.ok(g.indexOf('tl-guide') < g.indexOf('tl-dists'));
  assert.equal(g.slice(g.indexOf('tl-first'), g.indexOf('</section>')).match(/<li>/g).length, 1, 'a file\'s head is no documentation');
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
  assert.equal(page.match(/not checked/g).length, 1, 'said once');
  assert.match(page, /arguments and lint not checked/);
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
