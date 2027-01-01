import { slow } from '../profile.mjs';
import assert from 'node:assert/strict';
import { rng, test } from './harness.mjs';

const T = self.satexTexlive, Q = self.satexQuery;

// name, releases it is in (bit 0: 2020), packages that load it, commands, size in bytes, kind
const row = (name, present, needed, cmds, size) =>
  [name, present, 0, [], [], size, 0, 0, needed, cmds === null ? 0 : [cmds, 0, 0]];
const data = () => T.decode({
  years: [2020, 2021, 2022], topics: [], licenses: [], releases: [], stats: { sat: { options: [2022] } }, shards: 1,
  packages: [row('pgf', 7, 500, 900, 5e6), row('beamer', 7, 50, 300, 2e6), row('newish', 4, 0, 3, 1e3),
    row('gone', 1, 0, null, 1e3)],
}, ['pgf.sty tikz.sty', 'beamer.cls', 'newish.sty', 'gone.sty']);
const LISTS = { options: { 2022: [1] } };
const names = { '\\draw': [0, 1], '\\drawline': [0], '\\fill': [0], '\\frame': [1] };
const found = (q, x = {}) =>
  T.search(data(), q, [], { lists: LISTS, names, ...x }).map((h) => h.p.name).sort().join(' ');
const problems = (q) => T.read(data(), q, { lists: LISTS }).problems.map((p) => [p.says, p.better.join(' ')]);

test('query: side by side is and, then or, not, brackets and several values', () => {
  assert.equal(found('kind:class'), 'beamer');
  assert.equal(found('kind:class,package usedby:>10'), 'beamer pgf');
  assert.equal(found('kind:class or usedby:>100'), 'beamer pgf');
  assert.equal(found('not kind:class in:2022'), 'newish pgf');
  assert.equal(found('-kind:class in:2022'), 'newish pgf');
  assert.equal(found('(kind:class or usedby:>100) size:<3MB'), 'beamer');
  assert.equal(found('pgf or beamer'), 'beamer pgf', 'words are alternatives, too');
  assert.equal(found('(pgf or beamer) kind:class'), 'beamer');
});

test('query: years, numbers and sizes are compared', () => {
  assert.equal(found('new:2022'), 'newish');
  assert.equal(found('new:>=2021'), 'newish');
  assert.equal(found('in:2020..2021'), 'beamer gone pgf');
  assert.equal(found('gone:2022'), 'gone');
  assert.equal(found('gone:<=2021'), 'gone');
  assert.equal(found('gone:>2021'), '');
  assert.equal(found('options:<2023'), 'beamer');
  assert.equal(found('size:>=2MB'), 'beamer pgf');
  assert.equal(found('commands:<100'), 'newish');
  assert.equal(found('usedby:0'), 'gone newish');
  assert.deepEqual(problems('size:>big '), [['size needs a size as 10MB, not “big”', '']]);
});

test('query: a year without data is a note with those that have some, not an error', () => {
  const [note] = T.read(data(), 'options:2021 ', { lists: LISTS }).problems;
  assert.equal(note.note, true);
  assert.equal(note.says, 'options changed in 2021: none among the analyzed packages. Some are known for');
  assert.deepEqual(note.better, ['options:2022']);
});

test('query: what has a successor', () => {
  const d = data();
  d.stats.instead = [['gone', 'pgf', 3]];
  assert.deepEqual(T.search(d, 'has:replacement ', [], {}).map((h) => h.p.name), ['gone']);
});

test('query: a wrong value or field says so and offers the near ones', () => {
  assert.deepEqual(problems('kind:clas '), [['no kind “clas”', 'kind:class']]);
  assert.deepEqual(problems('licens:mit '), [['no filter “licens”', 'license:mit']]);
  assert.deepEqual(problems('in:pfg '), [['no package “pfg”', 'in:pgf']]);
  assert.deepEqual(problems('pfg::\\draw '), [['no package “pfg”', 'pgf::']]);
  assert.deepEqual(problems('kind:cla'), [], 'the last term may still be typed');
  assert.deepEqual(problems('https://ctan.org '), []);
  assert.deepEqual(problems('(pgf'), [['a “(” without “)”', '']]);
  assert.deepEqual(problems('pgf) or'), [['a “)” without “(”', ''], ['nothing after “or”', '']]);
});

test('query: pgf::\\draw is in:pgf \\draw', () => {
  const skip = (key, v) => (key === 'at' || key === 'end' ? undefined : v?.name ?? v);
  const tree = (q) => JSON.stringify(Q.parse(q).tree, skip);
  for (const [short, long] of [['pgf::\\draw', 'in:pgf \\draw'], ['pgf::', 'in:pgf'], ['pgf::dr', 'in:pgf dr'],
    ['x or pgf::\\draw y', 'x or in:pgf \\draw y']]) {
    assert.equal(tree(short), tree(long), short);
  }
  assert.equal(found('pgf::\\draw'), found('in:pgf \\draw'));
});

test('query: a command asked of a package leads with it, then the others', () => {
  const d = data(), x = { lists: LISTS, names };
  const f = T.find(d, 'pgf::\\draw', [], x, '');
  assert.deepEqual(f.cmds.map((g) => g.name), ['\\draw', '\\drawline']);
  assert.deepEqual(f.elsewhere.flatMap((g) => g.by.map((p) => p.name)), ['beamer']);
  assert.deepEqual(T.find(d, 'in:pgf \\frame', [], x, '').missing, { pkg: 'pgf', name: '\\frame' });
});

test('query: old addresses keep their meaning', () => {
  const group = (kind) => (kind === 'new' || kind === 'gone' ? 'Changes' : kind);
  const text = (chips, rest = '') => Q.writtenAll(chips, rest, group);
  assert.equal(text([['kind', 'class'], ['kind', 'theme'], ['in', '2022']]), 'kind:class,theme in:2022');
  assert.equal(text([['new', '2022'], ['gone', '2022']]), '(new:2022 or gone:2022)');
  assert.equal(text([['pkg', 'pgf'], ['kind', '!font']], 'a or b'), 'in:pgf -kind:font (a or b)');
  assert.equal(text([['since', '2020'], ['by', 'Till Tantau']]), 'since:2020 author:"Till Tantau"');
  assert.equal(text([['same', 'loads']]), '', 'a chip without a field stays a chip');
  assert.equal(found('since:2020'), 'newish');
});

test('query: a chip below the box writes into the text and takes out again', () => {
  const group = (kind) => (kind === 'new' || kind === 'gone' ? 'Changes' : kind);
  const press = (text, chip, on) => Q.toggled(text, [chip], on, group);
  assert.equal(press('', ['kind', 'class'], true), 'kind:class');
  assert.equal(press('tikz kind:class', ['kind', 'theme'], true), 'tikz kind:class,theme');
  assert.equal(press('tikz kind:class,theme', ['kind', 'class'], false), 'tikz kind:theme');
  assert.equal(press('new:2022 x', ['gone', '2022'], true), '(new:2022 or gone:2022) x');
  assert.equal(press('(new:2022 or gone:2022) x', ['gone', '2022'], false), 'new:2022 x');
  assert.equal(press('a or b', ['kind', 'class'], true), '(a or b) kind:class');
  assert.equal(press('-kind:font a', ['kind', '!font'], false), 'a');
  assert.equal(Q.unsorted('a sort:-usedby kind:class'), 'a kind:class');
});

test('query: the colours cover the text exactly, a finished term is one chip', () => {
  const text = 'pgf::\\draw (in:pgf or kind:class,theme) -"a b" x* /^y/ licens:mit';
  assert.equal(Q.spans(text, -1).map((s) => s.text).join(''), text);
  const chips = (caret) => Q.spans(text, caret).filter((s) => s.look === 'chip').map((s) => [s.text, ...s.chip]);
  assert.deepEqual(chips(-1), [['in:pgf', 'pkg', 'pgf'], ['kind:class,theme', 'kind', 'class']]);
  const inside = chips(text.indexOf('in:pgf') + 3).map((c) => c[0]);
  assert.deepEqual(inside, ['kind:class,theme'], 'the one with the caret is text');
  const looks = (q, caret = -1) => Q.spans(q, caret).filter((s) => s.look !== 'space').map((s) => s.look);
  assert.deepEqual(looks('not \\x or "a" yy:z'), ['not', 'command', 'or', 'phrase', 'unknown']);
  assert.deepEqual(looks('(a) (', 3), ['open tl-p-match', 'word', 'close tl-p-match', 'open']);
});

test('query: nonsense never throws and never hangs', () => {
  const random = rng(7);
  const pieces = ['(', ')', '-', 'or', 'not', ' ', '"', ':', '::', ',', '<', '>', '=', '..', '*', '/', '\\',
    'in', 'kind', 'options', 'size', 'sort', '2022', 'pgf', 'MB', 'é', '{', '['];
  const d = data(), start = performance.now();
  for (let i = 0; i < 3000; i++) {
    const text = Array.from({ length: random.int(14) }, () => random.pick(pieces)).join('');
    assert.equal(Q.spans(text, random.int(text.length + 1)).map((s) => s.text).join(''), text);
    T.search(d, text, [], { lists: LISTS, names });
    Q.toggled(text, [['kind', 'class']], true, (k) => k);
    Q.toggled(text, [['kind', 'class']], false, (k) => k);
  }
  for (const text of ['('.repeat(5000), '-'.repeat(5000), '(a or b) '.repeat(200)]) T.search(d, text, [], {});
  assert.ok(performance.now() - start < 20000 * slow());
});

test('query: every example and every field example of the help is read without a problem', () => {
  for (const q of [...Q.EXAMPLES.map(([, q]) => q), ...Q.listed().map((f) => f.example)]) {
    const said = Q.parse(q).problems;
    assert.deepEqual(said, [], q);
  }
  assert.ok(Q.EXAMPLES.length <= 12);
});

const source = () => {
  const d = data(), x = { lists: LISTS, names };
  const catalog = {
    packages: d.packages,
    releases: d.years,
    choices: (kind) => ({ kind: ['package', 'class', 'font'], options: ['2022'] })[kind] ?? [],
    spellings: (kind, v) => [v],
    keeps: (kind, v) => (p) => (kind === 'kind' ? p.what === v : kind === 'pkg' ? p.name === v : p.name === 'beamer'),
    text: (p) => p.name,
  };
  return {
    catalog,
    hits: (rest) => T.search(d, rest, [], x).map((h) => h.p),
    names: async (start, within) => Object.keys(names)
      .filter((n) => !within || names[n].includes(d.byName.get(within).at))
      .filter((n) => n.slice(1).startsWith(start)),
    offers: () => [],
    text: ([, v]) => v,
    label: (n) => n,
  };
};
/** What is offered with the caret at `|`. */
const offered = async (marked) => {
  const caret = marked.indexOf('|'), c = await Q.complete(source(), marked.replace('|', ''), caret);
  return c.items.map((i) => (i.count === undefined ? i.put.trim() : `${i.put.trim()} ${i.count}`));
};

test('query: completion at each position', async () => {
  assert.deepEqual(await offered('ki|'), ['kind:']);
  assert.deepEqual(await offered('kind:|'), ['package 3', 'class 1']);
  assert.deepEqual(await offered('beamer kind:|'), ['class 1'], 'counted under the rest of the query');
  assert.deepEqual(await offered('kind:package,cl|'), ['class 1']);
  assert.deepEqual(await offered('kind:klass|'), ['class 1'], 'the near ones of a wrong value');
  assert.deepEqual(await offered('\\dr|'), ['\\draw', '\\drawline']);
  assert.deepEqual(await offered('pgf::f|'), ['\\fill']);
  assert.deepEqual(await offered('in:pgf f|'), ['\\fill']);
  assert.deepEqual(await offered('pgf::|'), ['\\draw', '\\drawline', '\\fill']);
  assert.deepEqual(await offered('in:pg|'), ['pgf 1']);
  assert.ok((await offered('pgf o|')).includes('or'));
  assert.ok(!(await offered('o|')).includes('or'), 'nothing before it');
  assert.ok((await offered('no|')).includes('not'));
  assert.ok((await offered('bea|')).includes('beamer'));
  assert.deepEqual((await offered('options:|')).slice(0, 3), ['2022 1', '2021 1', '2020 1']);
  assert.ok((await offered('usedby:>|')).some((i) => i.startsWith('100 ')));
  assert.ok((await offered('|')).includes('kind:'));
  assert.ok(!(await offered('|')).includes('since:'), 'old spellings are not offered');
});

test('query: the name typed comes first, then those in its case, then the rest', async () => {
  // as `names` gives them, the most used first
  const s = { ...source(), names: async () => ['\\Draw', '\\DrawLabel', '\\drawline', '\\draw'], label: (n) => n };
  const got = async (q) => (await Q.complete(s, q, q.length)).items.map((i) => i.put.trim());
  assert.deepEqual(await got('\\draw'), ['\\draw', '\\drawline', '\\Draw', '\\DrawLabel']);
  assert.deepEqual(await got('cmd:draw'), ['draw', 'drawline', 'Draw', 'DrawLabel']);
});

test('query: a filter chosen behind the name of its field takes the place of both', async () => {
  const s = { ...source(), offers: (words) => 'table'.startsWith(words) ? [['topic', 'table']] : [] };
  const put = async (text) => {
    const c = await Q.complete(s, text, text.length), i = c.items.find((o) => o.chip?.[0] === 'topic');
    return text.slice(0, i.from ?? c.from) + i.put;
  };
  assert.equal(await put('topic table'), 'topic:table ');
  assert.equal(await put('beamer topic tab'), 'beamer topic:table ');
  assert.equal(await put('license table'), 'license topic:table ', 'another field stays');
  assert.equal(await put('long table'), 'long topic:table ');
});
