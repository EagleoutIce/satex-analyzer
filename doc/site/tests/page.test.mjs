import assert from 'node:assert/strict';
import { test, rng } from './harness.mjs';

const P = self.satexViews.page;
const at = (line) => ({ line, character: 0 });

test('pageBox: typearea\'s stripes for any DIV and BCOR', () => {
  const R = rng(61);
  for (let k = 0; k < 300; k++) {
    const pw = 30e6 + R.int(20e6), ph = 40e6 + R.int(20e6), div = 6 + R.int(10), bcor = R.int(1e6), two = R.chance(0.5);
    const st = { mode: 'koma', pw, ph, div, bcor, ran: null, left: 0, right: 0, top: 0, bottom: 0 };
    const b = P.pageBox(st, two), aw = pw - bcor, tw = aw * (div - 3) / div;
    assert.ok(Math.abs(b.left + tw + b.right - pw) < 1e-6 * pw, 'the margins and text fill the page');
    if (two) assert.ok(Math.abs(b.right - 2 * (b.left - bcor)) < 1e-6 * pw, 'outer twice the inner');
    else assert.ok(Math.abs(b.right - (b.left - bcor)) < 1e-6 * pw, 'one-sided: alike');
    assert.ok(Math.abs(b.top + b.bottom - 3 * ph / div) < 1e-6 * ph && Math.abs(b.bottom - 2 * b.top) < 1e-6 * ph);
    assert.equal(P.pageBox({ ...st, ran: { div, bcor } }, two).left, 0, 'as the run computed it until DIV or BCOR change');
  }
});

test('textArea: the run\'s lengths as the page\'s text area in bp', () => {
  const PT = 65536, INCH = 72.27, bp = (pt) => pt * 72 / INCH, same = (pt) => [pt * PT, pt * PT];
  const L = { topmargin: 16, headheight: 12, headsep: 25, textheight: 550, footskip: 30, textwidth: 345, oddsidemargin: 62, evensidemargin: -10 };
  const run = Object.fromEntries(Object.entries(L).map(([k, v]) => [k, same(v)]));
  const a = P.textArea({ run, twoside: true }), top = INCH + L.topmargin + L.headheight + L.headsep;
  const near = (x, want, what) => assert.ok(Math.abs(x - want) < 1e-3, `${what}: ${x}, want ${want}`);
  near(a.top, bp(top), 'top'); near(a.bottom, bp(top + L.textheight), 'bottom'); near(a.foot, bp(top + L.textheight + L.footskip), 'footer baseline');
  near(a.left, bp(INCH + L.oddsidemargin), 'odd left'); near(a.right, bp(INCH + L.oddsidemargin + L.textwidth), 'odd right'); near(a.even, bp(INCH + L.evensidemargin), 'even left');
  near(P.textArea({ run, twoside: false }).even, a.left, 'one-sided: even pages like odd');
  near(P.textArea({ run: { ...run, voffset: same(5), hoffset: same(-3) }, twoside: true }).top, bp(top + 5), '\\voffset moves it down');
  assert.equal(P.textArea({ run: { ...run, textheight: [500 * PT, 600 * PT] } }), null, 'an open \\textheight: no area');
  assert.equal(P.textArea({ run: { textwidth: run.textwidth } }), null, 'unknown lengths: no area');
  assert.equal(P.textArea({}), null, 'no run');
});

test('numberInForce: the last point at or before the line', () => {
  const R = rng(62);
  for (let k = 0; k < 200; k++) {
    const marks = Array.from({ length: R.int(3) }, (_, i) => ({ name: ['frontmatter', 'mainmatter', 'appendix'][i], row: 5 + R.int(50), at: at(1) }));
    const calls = Array.from({ length: R.int(3) }, () => ({ row: 5 + R.int(50), node: { kind: 'call', name: 'pagenumbering', args: [{ open: '{', text: 'roman' }] } }));
    const s = { numbering: { start: at(1), insert: at(1), marks, calls, per_chapter: false } };
    const rows = [['start', 0], ...marks.map((m, i) => [`m${i}`, m.row]), ...calls.map((c, i) => [`c${i}`, c.row])];
    let last = 0;
    for (let line = 1; line < 60; line++) {
      const id = P.numberInForce(s, line), row = Object.fromEntries(rows)[id];
      assert.ok(row <= line, `${id} at ${row} for line ${line}`);
      assert.ok(!rows.some(([, r]) => r > row && r <= line), 'none later at or before the line');
      assert.ok(row >= last, 'monotone');
      last = row;
    }
  }
});

test('header fields: written as calls, read back alike', () => {
  const R = rng(63), texts = ['', '', '\\thepage', 'Draft', '\\leftmark', 'A, B'];
  const call = (name, opt, args) => ({ kind: 'call', name, range: { start: at(2), end: at(3) }, text: '', args: [...(opt == null ? [] : [{ open: '[', text: opt }]), ...args.map((t) => ({ open: '{', text: t }))] });
  for (let k = 0; k < 200; k++) {
    const pkg = R.pick(['fancyhdr', 'scrlayer-scrpage']), two = pkg === 'fancyhdr' && R.chance(0.5);
    const m = P.headerOf({ package: pkg, calls: [] }, two);
    const sides = two ? ['E', 'O'] : ['O'], spots = pkg === 'fancyhdr' ? ['L', 'C', 'R'] : ['i', 'c', 'o'];
    for (const part of ['head', 'foot']) for (const side of sides) for (const spot of spots) { const t = R.pick(texts); if (t) m[part][side + spot] = t; }
    const calls = P.headerCalls(m, two, 1).map(([name, opt, args]) => call(name, opt, args)), back = P.headerOf({ package: pkg, calls }, two);
    for (const part of ['head', 'foot']) {
      const want = Object.fromEntries(Object.entries(m[part]).filter(([, v]) => v)), got = Object.fromEntries(Object.entries(back[part]).filter(([, v]) => v));
      assert.deepEqual(got, want, `${pkg} two=${two}: ${JSON.stringify(calls.map((c) => [c.name, c.args.map((a) => a.text)]))}`);
    }
  }
});

test('numberNodes: one node per change', () => {
  const R = rng(64), STY = ['', 'arabic', 'roman', 'Roman', 'alph'];
  for (let k = 0; k < 200; k++) {
    const call = { kind: 'call', name: 'pagenumbering', star: false, args: [{ open: '{', inner: null, text: 'alph' }], range: null, text: '' };
    const s = { numbering: { start: at(2), insert: at(1), per_chapter: false, reset: null, marks: [{ name: 'mainmatter', row: 5, at: at(6) }], calls: [{ row: 3, node: call }] } };
    const ids = ['start', 'm0', 'c0'], st0 = { numbers: { start: '', m0: '', c0: 'alph' }, perChapter: false };
    const st = { numbers: Object.fromEntries(ids.map((id) => [id, R.chance(0.5) ? st0.numbers[id] : R.pick(STY)])), perChapter: R.chance(0.3) };
    const nodes = P.numberNodes(s, st0, st), changed = ids.filter((id) => st.numbers[id] !== st0.numbers[id]).length + +st.perChapter;
    assert.equal(nodes.length, changed);
    if (st.numbers.c0 === '') assert.ok(nodes.some((n) => n.drop), 'the call dropped');
    for (const n of nodes.filter((x) => !x.drop && x.name === 'pagenumbering')) assert.ok(STY.includes(n.args.find((a) => a.open === '{').text));
  }
});

test('pageOf: the paper by the server\'s names for the run\'s size', () => {
  const W = 40258437, H = 52099153, run = { paperwidth: [W, W], paperheight: [H, H] };
  const papers = [{ name: 'a4paper', w: 39158276, h: 55380990 }, { name: 'ansiapaper', w: W, h: H }, { name: 'letterpaper', w: W, h: H, class: true }];
  const s = { run, papers, paper: ['letterpaper', 'ansiapaper'], geometry: { global: null } };
  assert.equal(P.pageOf(s).paper, 'letterpaper');
  assert.equal(P.pageOf({ ...s, papers: [], paper: [] }).paper, '', 'no list: custom');
});

test('styleNow: the page style in force as a sentence', () => {
  const side = (l, c, r) => ({ left: l, center: c, right: r });
  const plain = { head: { odd: side('', '', ''), even: side('', '', '') }, foot: { odd: side('', '\\thepage', ''), even: side('', '\\thepage', '') } };
  assert.equal(P.styleNow(plain, false), 'The page style in force prints: footer center `\\thepage`.');
  assert.equal(P.styleNow(plain, true), 'The page style in force prints: footer center (odd pages) `\\thepage`.', 'even pages alike: once');
  const empty = { head: { odd: side('', '', '') }, foot: { odd: side('', '', '') } };
  assert.equal(P.styleNow(empty, false), 'The page style in force prints no header or footer.');
  assert.equal(P.styleNow({ head: { odd: side(null, null, null) }, foot: { odd: side(null, null, null) } }, false), '', 'not known: nothing');
  assert.equal(P.styleNow(undefined, false), '');
});

test('taggedNote: only for tagging on and a package not compatible', () => {
  const t = { active: true, status: { geometry: 'compatible', typearea: 'unknown', fancyhdr: 'partial', 'scrlayer-scrpage': 'incompatible' } };
  assert.equal(P.taggedNote(t, 'geometry'), '');
  assert.equal(P.taggedNote(t, 'typearea'), '', 'not known: no claim');
  assert.match(P.taggedNote(t, 'fancyhdr'), /fancyhdr is only partly compatible/);
  assert.match(P.taggedNote(t, 'scrlayer-scrpage'), /not compatible/);
  assert.equal(P.taggedNote({ ...t, active: false }, 'fancyhdr'), '', 'tagging off: nothing');
});

test('failNote: a failed build after a widget write, new or from before', () => {
  const E = self.satexPdfEdit;
  const err = { severity: 'error', message: 'Too many }\'s', line: 13 };
  assert.equal(E.failNote([err], []), "The build after this change failed: Too many }'s at line 13");
  assert.equal(E.failNote([err], [{ ...err, line: 12 }]), "The build failed before this change too: Too many }'s at line 13", 'the same error before (its line moved)');
  assert.equal(E.failNote([{ severity: 'warning', message: 'w' }], []), null, 'no error: nothing');
  assert.equal(E.failNote([{ ...err, message: 'Too many }\'s.' }], null), "The build after this change failed: Too many }'s at line 13", 'its full stop dropped');
  assert.equal(E.failNote([err], null), "The build after this change failed: Too many }'s at line 13", 'no build shown before');
});
