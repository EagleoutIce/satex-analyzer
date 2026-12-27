// The Database page (texlive.ts) on data scripts/tlpdb_site.py makes, its search on rows of the real lists, and that
// script's own tests.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from './harness.mjs';

const T = self.satexTexlive;
const SCRIPTS = fileURLToPath(new URL('../../../scripts', import.meta.url));
const python = (code, ...args) => execFileSync('python3', ['-c', `import sys; sys.path.insert(0, ${JSON.stringify(SCRIPTS)}); ${code}`, ...args], { env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });

/** The data of the script tests' two releases: `name => parsed JSON`. */
function data() {
  const dir = mkdtempSync(join(tmpdir(), 'tl-'));
  process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
  python('import test_tlpdb_site as t, tlpdb_site as s; t.lists(sys.argv[1]); s.write(sys.argv[1], sys.argv[1] + "/out")', dir);
  return (name) => JSON.parse(readFileSync(join(dir, 'out', name), 'utf8'));
}

test('texlive: the lists script', () => {
  execFileSync('python3', ['-m', 'unittest', 'discover', '-s', SCRIPTS, '-p', 'test_tlpdb_site.py'], { stdio: 'pipe', env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });
});

test('texlive: search, chips and changes', () => {
  const json = data(), d = T.decode(json('index.json'), json('short.json'));
  const got = (q, chips = [], x = {}) => T.search(d, q, chips, x).map((h) => h.p.name);
  assert.deepEqual(got('newname'), ['newname']);
  assert.deepEqual(got('both.sty'), ['newname', 'oldname'], 'a file finds its package, what the newest release has first');
  assert.deepEqual(got('two lines'), [], 'long descriptions only once loaded');
  assert.deepEqual(got('two lines', [], { text: { kept: 'Long text of two lines.' } }), ['kept']);
  assert.deepEqual(got('', [['new', '2020']]), ['newname', 'odd']);
  assert.deepEqual(got('', [['gone', '2020']]), ['gone', 'oldname']);
  assert.deepEqual(got('cha', [['topic', 'maths'], ['license', 'lppl']]), ['changed']);
  assert.equal(T.shard('kept', 32), Number(python('import tlpdb_site as s; print(s.shard("kept"))')));
});

const F = JSON.parse(readFileSync(new URL('./fixtures/texlive-search.json', import.meta.url), 'utf8'));
/** Rows of the real lists: those the queries touch in full, all others of CTAN and TeX Live by name. */
const real = () => {
  const rest = F.rest.split(' '), d = T.decode({ ...F.index, packages: [...F.index.packages, ...rest.map((n) => [n, 0, 0, [], [], 0, 3, 3])] }, F.short), at = (n) => d.byName.get(n).at;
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
  assert.equal(why('tikz'), 'part of pgf, provides tikz.sty');
  assert.equal(T.search(d, 'tikz', [], x)[0].as, 'tikz');
  assert.equal(why('tabularx'), 'part of tools');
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
  const row = (n, sat) => [n, 1, 0, [], [], 1, 0, 0, 0, sat], d = T.decode({ years: [2026], topics: [], licenses: [], releases: [], stats: {}, shards: 1, packages: [row('a', [5, 0, 0, 0]), row('b', [5, 0, 0, 90]), row('c', 0)] }, [['', 'a.sty'], ['', 'b.sty'], ['', 'c.sty']]);
  const list = (v) => T.search(d, '', [['has', v]], {}).map((h) => h.p.name);
  assert.deepEqual([list('clean'), list('unlinted'), list('open')], [['b'], ['a'], ['c']]);
});

test('texlive: chips of a distribution and of the releases since a year', () => {
  const row = (n, years, where, ships) => [n, years, 0, [], [], 1, 0, where, 0, 0, 0, ships], d = T.decode({ years: [2025, 2026], topics: [], licenses: [], releases: [], stats: {}, shards: 1, dists: [{ name: 'TeX Live', key: 'texlive' }, { name: 'MiKTeX', key: 'miktex' }], packages: [row('a', 3, 0, 1), row('b', 2, 0, 0), row('c', 0, 3, 1)] }, [['', ''], ['', ''], ['', '']]);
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
  assert.ok(s('').length > 3);
});

test('texlive: what changed per package, the breaking first, each once', () => {
  const { d } = real(), y = d.years.at(-1), over = (common) => { const data = { ...d, stats: { ...d.stats, sat: { common } } }; return [data, T.overview(data)]; };
  const pairs = [[y - 4, y - 1], [y - 1, y]].map(([from, to]) => ({ from, to, gone: 1, added: 9, lost: 1, altered: 1, grew: 1 })), rows = [['tools', y - 1, y, 0, 0, 5], ['hyperref', y - 4, y - 1, 1, 0, 2], ['hyperref', y - 1, y, 0, 0, 1], ['booktabs', y - 4, y - 1, 0, 1, 0]];
  const [data, { plots, html }] = over({ changes: { packages: 60, pairs, rows } });
  assert.deepEqual(plots.changes.rows.map((m) => m[0]), ['hyperref', 'booktabs', 'tools'], 'equal ones by use');
  assert.match(html, />3 of 60 packages<\/a>.*1 commands gone.*1 with changed arguments.*8 new/);
  assert.deepEqual(T.numbers(plots.changes)[1], ['hyperref', String(y - 4), String(y - 1), 1, 0, 2]);
  for (const w of [300, 900]) {
    const svg = T.drawn(plots.changes, w);
    assert.equal(svg.match(/<a class="tl-col" href="#p=[a-z]+&amp;s=history"/g).length, 3);
    assert.ok(svg.includes(`>${y - 4}–${y - 1}<`) && svg.includes('>1<') && svg.includes('>+5<'));
  }
  assert.ok(!over({ changes: { packages: 60, pairs } })[1].plots.changes && !over({ changes: { packages: 9, pairs, rows } })[1].plots.changes);
  const lists = { common: { changed: { [y - 1]: [7, 8], [y]: [8] } } }, chips = [...new URLSearchParams(/href="#([^"]+)">3 of 60/.exec(html)[1].replaceAll('&amp;', '&'))].filter(([k]) => k === 'same');
  assert.equal(T.search(data, '', chips, { lists }).length, 2);
  assert.equal(T.chipText(data, chips[0]), `commands changed from ${y - 4} to ${y - 1}, of the 60 compared`);
  assert.equal(T.chipText(data, chips[1]), `commands changed in ${y}, of the 60 compared`);
});

test('texlive: what a package needs before it loads is a fact, not an error', () => {
  const { d } = real(), html = (s) => T.pkg(d, d.byName.get('hyperref'), { v: [], r: [] }, { cmds: [], works: { [d.years.at(-1)]: 'ok' }, ...s }).html;
  const all = html({ needs: ['xcolor.sty', 'no-such-class.cls'], shell: true, engines: { pdflatex: 'ok' } });
  assert.match(all, /<a [^>]*href="#p=xcolor"[^>]*>xcolor<\/a>, <code>no-such-class\.cls<\/code> first/);
  assert.match(all, /<code>-shell-escape<\/code>/);
  assert.doesNotMatch(all, /fails|lualatex/);
  assert.match(html({ only: 'uplatex' }), /uplatex only/);
  const own = T.pkg(d, d.byName.get('hyperref'), { v: [], r: [] }, { cmds: [], ran: [2026], works: {}, says: { 2026: 'Package perltex Error: Use <perltex>.' } });
  assert.match(own.html, /perltex says: <q>Use &lt;perltex&gt;\.<\/q>/);
  assert.match(T.drawn(own.plots.life, 900), /2026: perltex says: /);
  assert.doesNotMatch(all, / says: /);
  assert.doesNotMatch(html({ ran: [2022, 2026], works: { 2026: 'ok' }, says: { 2022: 'Package fontspec Error: No.' } }), /<q>/);
  const two = html({ only: null, runsin: ['lualatex', 'xelatex'], engines: { lualatex: 'ok', xelatex: 'ok', pdflatex: 'error' } });
  assert.match(two, /<dt>Needs<\/dt><dd>.*lualatex.* or .*xelatex/);
  assert.doesNotMatch(two, /pdflatex fails| only</);
  assert.doesNotMatch(html({ needs: null, shell: null }), /shell-escape|<\/a> first/);
  assert.match(html({ yours: ['\\xcolorcmd'] }), /Commands you may define<\/h3> <span class="tl-n">1<.*\\xcolorcmd/s);
  assert.doesNotMatch(html({ yours: [] }), /you may define/);
  assert.match(html({ changed: 'unchecked', redefines: ['\\item'] }), /Commands it changes<\/h3> <span class="tl-n">\?<\/span>/);
  assert.match(html({ changed: [{ n: '\\item' }] }), /Commands it changes<\/h3> <span class="tl-n">1</);
  assert.doesNotMatch(html({ changed: [] }), /Commands it changes/);
  const some = { cmds: [{ n: '\\href' }], issues: [{ k: 'clash', t: 'x' }] }, part = html({ ...some, unchecked: ['signatures', 'lint', 'engines'] });
  assert.match(part, /Arguments not checked yet\./);
  assert.match(html({ cmds: [{ n: '\\href', doc: 'a =`\\toprule`=, b' }] }), /a <code>\\toprule<\/code>, b/);
  assert.match(part, /Findings<\/h3> <span class="tl-n">1 \+ \?</);
  assert.match(html({ unchecked: ['lint'] }), /Findings<\/h3> <span class="tl-n">\?<.*Lint not checked yet\./s);
  assert.doesNotMatch(html({ unchecked: ['lint'] }), /None\./);
  assert.match(html({ ...some, issues: [], lint: [] }), /Findings<\/h3> <span class="tl-n">0<.*None\./s);
  assert.doesNotMatch(html({ ...some, lint: [] }), /not checked/);
  assert.doesNotMatch(html({ ...some, lintAll: 0 }), /not checked/);
  const said = (doc) => /<p>([^]*?)<\/p>/.exec(html({ cmds: [{ n: '\\href', doc }] }).split('id="c-')[1])[1];
  assert.equal(said('such as =`\\midrule` = =`\\addlinespace`[.5em] `\\midrule`=.'), 'such as <code>\\midrule</code> <code>\\addlinespace</code>[.5em] <code>\\midrule</code>.');
  assert.equal(said('set width =`\\x` now'), 'set width =<code>\\x</code> now');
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
  const { d } = real(), map = { nodes: ['pgf', 'xcolor', 'hyperref'], used: [592, 458, 356], edges: [[0, 1]], more: [[2, 1]], at: [[11, 2, [[3, 0], [5, 1], [8, 0]]], [4, 2, [[1, 0], [2, 1], null]]] }, s = T.overview({ ...d, stats: { ...d.stats, map } }).plots.map;
  const wide = T.drawn(s, 1200), slim = T.drawn(s, 340);
  assert.equal(wide.match(/class="tl-spot/g).length, 3); assert.equal(slim.match(/class="tl-spot/g).length, 2, 'the narrow one leaves some out');
  assert.match(wide, /href="#p=pgf" tabindex="0" aria-label="pgf: used by 592 packages, loads xcolor"/);
  assert.equal(wide.match(/tabindex="0"/g).length, 1, 'one stop for the keyboard');
  assert.deepEqual(T.numbers(s)[3], ['hyperref', 356, 'xcolor']);
});

test('texlive: no line of the map crosses a package or its name', () => {
  const { d } = real(), at = [[0, 0], [5, 0], [10, 0], ...[1, 3, 5, 7, 9].map((x) => [x, 1]), ...[1, 4, 5.5, 8].map((x) => [x, 2]), [5, 3]].map(([x, y]) => [x + .5, y]), n = at.length;
  const map = { nodes: at.map((_, k) => `package-${k}`), used: at.map((_, k) => 900 - 60 * k), edges: [[0, 12], [1, 12], [2, 12], [1, 9], [4, 12], [0, 11], [2, 8]], more: [[5, 12], [12, 1]], at: [[11, 4, at]] }, s = T.overview({ ...d, stats: { ...d.stats, map } }).plots.map;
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
    assert.equal(svg.match(/class="tl-w-ok"/g).length, 1); assert.equal(svg.match(/class="tl-w-bad"/g).length, 1); assert.equal(svg.match(/class="tl-w-open"/g).length, n - 2);
    assert.ok(!svg.includes('<x>'));
  }
  const half = T.pkg(d, p, x, { cmds: [], ran: [y] }).plots.life;
  assert.deepEqual([half.works.at(-1), half.works[0]], ['', null]);
  assert.match(T.drawn(half, 1200), /not settled yet/); assert.match(T.drawn(half, 330), /: not run yet/);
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
  for (const w of [260, 900]) { const svg = T.drawn(g, w); assert.match(svg, />\+ 339 more</); assert.equal(svg.match(/<a class="tl-node/g).length, g.loads.length + g.needs.length + 1); }
  assert.match(v.html, /id="s-needed"/, 'and all as a list');
});

test('texlive: a load under a condition is dashed, counted apart and named', () => {
  const { d } = real(), page = (when, uses = ['xcolor', 'ifxetex', 'pgf']) => T.pkg(d, { ...d.byName.get('booktabs'), needed: 0 }, { v: [], r: [], uses, when }), g = page({ xcolor: 'table', pgf: 'tikz' }).plots.graph;
  assert.deepEqual([g.loads[0].length, g.some, g.opts], [2, 2, true], 'the plain ones first');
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
  assert.match(v.html, /<h2 tabindex="-1">tikz<span class="tl-in">, in <a href="#p=pgf">pgf<\/a><\/span><\/h2>[^]*\\usepackage\{tikz\}/);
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
  assert.match(v, /<a href="#p=hyperref">hyperref<\/a> <small>x &lt; y<\/small><\/th><td title="not known">.*?<td title="error">/);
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
  const { d } = real(), p = d.byName.get('hyperref'), v = T.pkg(d, p, { v: [], r: [] }, { cmds: [{ n: '\\href', man: 1 }, { n: '\\Hurl' }], changed: [{ n: '\\item' }], redefines: ['\\item'], only: 'lualatex' }).html;
  assert.ok(v.indexOf('id="c-%5Chref"') < v.indexOf('id="s-changed"') && v.indexOf('id="s-changed"') < v.indexOf('id="c-%5Citem"'));
  assert.doesNotMatch(v, /Redefines/, 'said once');
  assert.match(v, /lualatex only/);
});

test('texlive: a browser can add the search', () => {
  const xml = readFileSync(new URL('../opensearch.xml', import.meta.url), 'utf8').replaceAll('{{site}}', 'https://a.example/x').replaceAll('{{icon}}', 'i.svg');
  const out = JSON.parse(python('import json, xml.etree.ElementTree as t; r = t.fromstring(sys.argv[1]); n = "{http://a9.com/-/spec/opensearch/1.1/}"; print(json.dumps({"root": r.tag == n + "OpenSearchDescription", "name": r.find(n + "ShortName").text, "about": r.find(n + "Description").text, "urls": [u.get("template") for u in r.findall(n + "Url")]}))', xml));
  assert.ok(out.root && out.name.length <= 16 && out.about.length <= 1024);
  assert.ok(out.urls.includes('https://a.example/x/texlive/index.html?q={searchTerms}'));
  assert.match(readFileSync(new URL('../texlive.html', import.meta.url), 'utf8'), /<link rel="search" type="application\/opensearchdescription\+xml"/);
});

test('texlive: what is not known is not zero', () => {
  const index = { years: [2025, 2026], releases: [], topics: [], licenses: [], shards: 1, packages: [['a', 3, 0, [], [], 1], ['b', 3, 0, [], [], 1, 0, 0, 0, [5, 0, 0, 90]]] }, d = T.decode(index, [['', 'a.sty'], ['', 'b.sty']]);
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
  const root = { querySelector: (q) => (nodes[q] ??= el()), addEventListener() {} };
  const location = { hash: '', pathname: '/texlive/', search: '' };
  const had = ['fetch', 'location', 'document', 'history', 'addEventListener', 'ResizeObserver', 'IntersectionObserver', 'CSS', 'scrollTo', 'scrollY'].map((k) => [k, globalThis[k]]);
  let pop;
  Object.assign(globalThis, { location, scrollY: 0, scrollTo() {}, ResizeObserver: class { observe() {} }, addEventListener: (t, f) => { if (t === 'popstate') pop = f; },
    IntersectionObserver: class { observe() {} disconnect() {} }, CSS: { escape: (s) => s },
    document: { title: '', activeElement: null, body: null, querySelector: () => null, getElementById: () => null, documentElement: { classList: { toggle() {} } } }, history: { pushState() {}, replaceState() {} },
    fetch: async (url) => { try { const v = json(url.replace('data/', '')); return { ok: true, json: async () => v }; } catch { return { ok: false, status: 404 }; } } });
  try {
    const wait = () => new Promise((ok) => setTimeout(ok, 160));
    T.page({ root, base: 'data/' });
    await wait();
    const view = () => nodes['#tl-view'].innerHTML;
    assert.match(view(), /Packages in TeX Live/);
    for (const [hash, want] of [['#p=odd', '&lt;script&gt;'], ['#p=changed', '+new.sty'], ['#y=2020', 'newname'], ['#q=odd', '&lt;script&gt;'], ['#p=%3Cimg%3E', '&lt;img&gt;'], ['#y=%3Cimg%3E', 'No release'], ['#q=%3Cimg%3E&topic=%3Cimg%3E', 'Nothing found'], ['#v=issues&k=%3Cimg%3E', 'Not known yet'], ['#p=kept&c=%3Cimg%3E', '&lt;img&gt;'], ['#p=kept', 'not analyzed yet']]) {
      location.hash = hash;
      pop();
      await wait();
      assert.ok(view().includes(want), `${hash}: ${view().slice(0, 300)}`);
      assert.ok(!/<script|<img|javascript:/i.test(view() + nodes['#tl-filters'].innerHTML), hash);
    }
    location.hash = '#p=changed';
    pop();
    await wait();
    assert.match(view(), /href="https:\/\/texdoc\.org\/serve\/changed\.pdf\/0"/);
    assert.match(view(), /href="https:\/\/ctan\.org\/tex-archive\/macros\/latex\/contrib\/x"/);
  } finally { for (const [k, v] of had) globalThis[k] = v; }
});

test('a call shows no argument the package reads for itself', () => {
  assert.equal(T.arguments('[⟨arg1⟩]{⟨arg2⟩}{⟨definition body⟩}{⟨arg4⟩}\\q_nil …'), ' …');
  assert.equal(T.arguments('[⟨arg1⟩]{⟨definition body⟩}'), '[⟨arg1⟩]{⟨arg2⟩}');
  assert.equal(T.arguments('{⟨⟨listmacro⟩⟩}…'), '{⟨listmacro⟩}…', 'a part read is a part said');
  assert.equal(T.arguments('[⟨arg1⟩ = \\f@nch@ocf]{⟨arg2⟩}'), '[⟨arg1⟩ = \\f@nch@ocf]{⟨arg2⟩}', 'a default may be the package\'s own');
});
