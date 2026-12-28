import assert from 'node:assert/strict';
import { test, rng } from './harness.mjs';

const T = self.satexDialogs.table, op = self.satexPdfEdit.tableOp;
const cell = (text, span = 1, spec = '') => ({ text, span, spec });
const row = (cells, before = [], end = '\\\\') => ({ before, inline: false, cells, end, comment: '', raw: '' });
const grid = () => ({
  env: 'tabular', cols: [{ align: 'l', arg: '', pre: '', post: '' }, { align: 'p', arg: '3cm', pre: '', post: '' }, { align: 'X', arg: '', pre: '', post: '' }], seps: ['|', '', '@{}', ''],
  rows: [row([cell('a'), cell('b'), cell('c')], ['\\toprule']), row([cell('d'), cell('e'), cell('f')], ['\\midrule']), row([cell('g'), cell('h'), cell('i')], [], '\\\\[2pt]')],
  after: ['\\bottomrule'], style: { indent: '  ', spaced: true, aligned: false, inline_rules: false },
});
const texts = (s) => s.rows.map((r) => r.cells.map((c) => c.text).join(' '));

test('insert a column: a cell per row, the neighbour\'s kind', () => {
  const s = grid();
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 2 }));
  assert.deepEqual(s.cols.map((c) => c.align + c.arg), ['l', 'p3cm', 'p3cm', 'X']);
  assert.equal(s.seps.length, 5);
  assert.deepEqual(texts(s), ['a b  c', 'd e  f', 'g h  i']);
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 0 }));
  assert.equal(s.cols[0].align, 'l');
  assert.ok(s.rows.every((r) => T.width(r) === 5));
});

test('delete a column under a span shrinks it', () => {
  const s = grid();
  s.rows[0].cells = [cell('a'), cell('wide', 2, 'c')];
  assert.ok(op(T, s, { what: 'col', act: 'delete', at: 2 }));
  assert.deepEqual(s.rows[0].cells, [cell('a'), cell('wide', 1, 'c')]);
  assert.deepEqual(texts(s).slice(1), ['d e', 'g h']);
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 2 }));
  s.rows[0].cells[1].span = 2;
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 2 }));
  assert.equal(s.rows[0].cells[1].span, 3);
});

test('move a row: cells, the rule under it and its row end travel', () => {
  const s = grid();
  assert.ok(op(T, s, { what: 'row', act: 'move', at: 0, to: 1 }));
  assert.deepEqual(texts(s), ['d e f', 'a b c', 'g h i']);
  assert.deepEqual(s.rows.map((r) => r.before), [['\\toprule'], [], ['\\midrule']]);
  assert.ok(op(T, s, { what: 'row', act: 'move', at: 2, to: 0 }));
  assert.deepEqual(texts(s), ['g h i', 'd e f', 'a b c']);
  assert.equal(s.rows[0].end, '\\\\[2pt]');
  assert.deepEqual(s.rows[0].before, ['\\toprule']);
  const back = grid();
  assert.ok(op(T, back, { what: 'row', act: 'move', at: 0, to: 2 }) && op(T, back, { what: 'row', act: 'move', at: 2, to: 0 }));
  assert.deepEqual(back, grid(), 'there and back is no change');
});

test('move a column: its rule and its partial rules travel', () => {
  const s = grid();
  s.rows[1].before = ['\\cline{1-1}', '\\cmidrule{2-3}'];
  assert.ok(op(T, s, { what: 'col', act: 'move', at: 0, to: 1 }));
  assert.deepEqual(s.cols.map((c) => c.align), ['p', 'l', 'X']);
  assert.deepEqual(s.seps, ['|', '@{}', '', '']);
  assert.deepEqual(s.rows[1].before, ['\\cline{2-2}', '\\cmidrule{2-3}']);
  assert.ok(op(T, s, { what: 'col', act: 'move', at: 1, to: 0 }));
  assert.deepEqual(s, (() => { const g = grid(); g.rows[1].before = ['\\cline{1-1}', '\\cmidrule{2-3}']; return g; })(), 'there and back is no change');
});

test('refused edits change nothing', () => {
  const s = grid();
  s.rows[1].cells = [cell('d'), cell('e'), cell('\\multirow{2}{*}{f}')];
  s.rows[2].cells[2] = cell('');
  s.rows[0].cells = [cell('a'), cell('wide', 2, 'c')];
  const was = JSON.stringify(s);
  for (const o of [{ what: 'col', act: 'move', at: 0, to: 2 }, { what: 'row', act: 'move', at: 0, to: 2 }, { what: 'col', act: 'delete', at: 3 },
    { what: 'row', act: 'move', at: 1, to: 1 }, { what: 'row', act: 'insert', at: 9 }, { what: 'col', act: 'move', at: 1, to: -1 }]) {
    assert.equal(op(T, s, o), false, JSON.stringify(o));
    assert.equal(JSON.stringify(s), was, JSON.stringify(o));
  }
  const one = { ...grid(), cols: [grid().cols[0]], seps: ['', ''], rows: [row([cell('x')])] };
  assert.equal(op(T, one, { what: 'col', act: 'delete', at: 0 }), false);
  assert.equal(op(T, one, { what: 'row', act: 'delete', at: 0 }), false);
});

test('random control runs keep the grid', () => {
  const R = rng(71);
  for (let k = 0; k < 200; k++) {
    const s = grid();
    if (R.chance(0.5)) s.rows[R.int(3)].cells = [cell('m', 2, 'c'), cell('z')];
    for (let j = 0; j < 8; j++) {
      const what = R.pick(['row', 'col']), n = what === 'row' ? s.rows.length : s.cols.length, act = R.pick(['insert', 'delete', 'move']);
      op(T, s, { what, act, at: R.int(n + (act === 'insert' ? 1 : 0)), to: R.int(n) });
      assert.equal(s.seps.length, s.cols.length + 1);
      assert.ok(s.rows.every((r) => T.width(r) === s.cols.length), JSON.stringify(s.rows.map((r) => r.cells.map((c) => c.span))));
    }
  }
});

test('partial rules follow inserted and deleted columns', () => {
  const s = grid();
  s.rows[1].before = ['\\cline{2-3}'];
  s.after = ['\\cmidrule(lr){3-3}', '\\bottomrule'];
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 0 }));
  assert.deepEqual([s.rows[1].before, s.after], [['\\cline{3-4}'], ['\\cmidrule(lr){4-4}', '\\bottomrule']]);
  assert.ok(op(T, s, { what: 'col', act: 'insert', at: 3 }));
  assert.deepEqual([s.rows[1].before, s.after], [['\\cline{3-5}'], ['\\cmidrule(lr){5-5}', '\\bottomrule']]);
  assert.ok(op(T, s, { what: 'col', act: 'delete', at: 4 }));
  assert.deepEqual([s.rows[1].before, s.after], [['\\cline{3-4}'], ['\\bottomrule']]);
  assert.ok(op(T, s, { what: 'col', act: 'delete', at: 0 }));
  assert.deepEqual(s.rows[1].before, ['\\cline{2-3}']);
});

test('table controls stay while the pointer moves toward them', () => {
  const mv = self.satexPdfEdit.tabMove, on = { t: 0, col: 1, row: 2, cgap: null, rgap: null };
  assert.deepEqual(mv(on, { t: 0, col: null, row: null, cgap: null, rgap: 3 }), on);
  assert.deepEqual(mv(on, { t: 0, col: 2, row: 0, cgap: null, rgap: null }), on);
  assert.deepEqual(mv(on, { t: 1, col: 0, row: 0, cgap: null, rgap: null }), { t: 1, col: null, row: null, cgap: null, rgap: null });
  assert.deepEqual(mv(null, { t: 0, col: 0, row: 0, cgap: null, rgap: null }), { t: 0, col: null, row: null, cgap: null, rgap: null });
  assert.equal(mv(on, null), null);
});

test('the hover reach of a table includes the gutter and band of its controls', () => {
  const reach = self.satexPdfEdit.tabReach, b = { x: 200, y: 500, w: 100, h: 10, d: 5 };
  assert.ok(reach(b, 220, 500));
  assert.ok(reach(b, 200 - 40, 500), 'row ×: left of the table');
  assert.ok(reach(b, 250, 505 + 25), 'column ×: under the table');
  assert.ok(!reach(b, 200 - 70, 500) && !reach(b, 250, 505 + 40) && !reach(b, 250, 500 - 30));
});

const tall = (mr = '\\multirow{2}{*}{Grp}') => ({ ...grid(), rows: [row([cell('Title', 3, 'c')], ['\\toprule']), row([cell(mr), cell('a'), cell('1')]), row([cell(''), cell('b'), cell('2')]), row([cell('x'), cell('y'), cell('z')])] });

test('a row move into, out of or through a \\multirow is refused', () => {
  for (const mr of ['\\multirow{2}{*}{Grp}', '\\multirow[c]{2}{*}{Grp}', '\\multirow{2}*{Grp}', '\\multirow{2}{*}[-2pt]{Grp}', '\\rowcolor{gray} \\multirow{2}{2cm}{Grp}']) {
    const s = tall(mr), was = JSON.stringify(s);
    for (const [r, d] of [[1, 1], [0, 1], [3, -1], [2, 1]]) assert.equal(T.moveRow(s, r, d), false, `${mr}: ${r} by ${d}`);
    assert.equal(JSON.stringify(s), was);
    T.deleteRows(s, 2, 2); T.insertRow(s, 2);
    assert.equal(T.inner(s.rows[1].cells[0]), 'Grp');
  }
  const s = tall('\\multirow[c]{2}{*}[-2pt]{Grp}');
  T.insertRow(s, 2);
  assert.equal(s.rows[1].cells[0].text, '\\multirow[c]{3}{*}[-2pt]{Grp}');
});

test('rows inserted into and deleted from a \\multirow', () => {
  const s = tall();
  T.insertRow(s, 2);
  assert.deepEqual(texts(s), ['Title', '\\multirow{3}{*}{Grp} a 1', '  ', ' b 2', 'x y z']);
  T.insertRow(s, 1); T.insertRow(s, 5);
  assert.equal(T.rowsOf(s.rows[2].cells[0]), 3, 'a row above or below it is none of its own');
  T.deleteRows(s, 2, 2);
  assert.equal(s.rows[2].cells[0].text, '\\multirow{2}{*}{Grp}');
  T.deleteRows(s, 2, 2);
  assert.equal(s.rows[2].cells[0].text, 'Grp');
  const b = { ...grid(), rows: [row([cell('\\multirow{2}{*}{B}', 2, 'c'), cell('1')]), row([cell('', 2, 'c'), cell('2')])] };
  T.insertRow(b, 1);
  assert.deepEqual(b.rows[1].cells, [cell('', 2, 'c'), cell('')]);
});

test('\\endhead and \\rowcolor are no text of the first cell', () => {
  const long = (first = '\\endhead\n1') => ({ ...grid(), rows: [row([cell('A'), cell('B'), cell('C')], ['\\hline']), row([cell(first), cell('2'), cell('3')], ['\\hline']), row([cell('4'), cell('5'), cell('6')])] });
  let s = long();
  assert.equal(T.inner(s.rows[1].cells[0]), '1');
  T.setInner(s.rows[1].cells[0], 'x');
  assert.equal(s.rows[1].cells[0].text, '\\endhead\nx');
  T.clear(s, [1, 0, 1, 2]);
  assert.equal(s.rows[1].cells[0].text, '\\endhead\n');
  for (const [head, rest] of [['\\endfirsthead\n\\hline\n', 'A'], ['\\endfoot % foot\n  \\hline \\endlastfoot\n', '{\\bf x}'], ['\\rowcolor[gray]{.9}[0pt][0pt] ', 'x'], ['\\endhead ', '[1]']]) {
    const c = cell(head + rest);
    assert.equal(T.inner(c), rest);
    T.setInner(c, 'y');
    assert.equal(c.text, `${head}y`);
  }
  assert.equal(T.inner(cell('\\hlinewd x')), '\\hlinewd x', 'a longer name is another command');
  for (const [f, want] of [[(s) => T.merge(s, [1, 0, 1, 1]), '1 2 3'], [(s) => T.align(s, [1, 0, 1, 0], 'r'), '1 2 3'], [(s) => T.insertCol(s, 0), ' 1 2 3'], [(s) => T.deleteCols(s, 0, 0), '2 3'], [(s) => T.moveCol(s, 0, 1), '2 1 3']]) {
    f(s = long());
    assert.deepEqual([s.rows[1].before, texts(s)[1]], [['\\hline', '\\endhead'], want]);
  }
  s = long('\\endhead\n\\multicolumn{3}{c}{Wide}'); s.rows[1].cells.length = 1;
  s.rows[2].cells = [cell('\\caption{C}')];
  T.insertCol(s, 1);
  assert.deepEqual([s.rows[1].cells, s.rows[2].cells], [[cell('Wide', 4, 'c')], [cell('\\caption{C}')]]);
});

test('section ends keep their place, a row colour its row', () => {
  const long = () => ({ ...grid(), rows: [row([cell('A'), cell('B'), cell('C')]), row([cell('\\endhead\n\\rowcolor{red} 1'), cell('2'), cell('3')], ['\\hline']), row([cell('4'), cell('5'), cell('6')])] });
  const seen = (s) => s.rows.map((r) => [...T.between(r), T.inner(r.cells[0])].join(' '));
  for (const move of [(s, r, d) => T.moveRow(s, r, d), (s, r, d) => op(T, s, { what: 'row', act: 'move', at: r, to: r + d })]) {
    let s = long();
    assert.ok(move(s, 1, 1));
    assert.deepEqual(seen(s), ['A', '\\hline \\endhead 4', '\\rowcolor{red} 1']);
    s = long();
    assert.ok(move(s, 1, -1));
    assert.deepEqual(seen(s), ['\\rowcolor{red} 1', '\\hline \\endhead A', '4']);
  }
  let s = long();
  T.insertRow(s, 1);
  assert.deepEqual(seen(s), ['A', '\\hline \\endhead ', '\\rowcolor{red} 1', '4']);
  T.deleteRows(s, 0, 2);
  assert.deepEqual(seen(s), ['\\endhead 4']);
  s = long();
  T.deleteRows(s, 1, 2);
  assert.deepEqual(s.after, ['\\endhead', '\\bottomrule']);
  s = long();
  T.importText(s, 'a,b\nc,d\ne,f');
  assert.deepEqual(seen(s), ['a', '\\hline \\endhead \\rowcolor{red} c', 'e']);
});

test('partial rules follow the dialog\'s column edits', () => {
  const s = grid();
  s.rows[1].before = ['\\cline{2-3}', '\\cmidrule[1pt](lr){1-1}'];
  T.insertCol(s, 0);
  assert.deepEqual(s.rows[1].before, ['\\cline{3-4}', '\\cmidrule[1pt](lr){2-2}']);
  T.deleteCols(s, 2, 3);
  assert.deepEqual(s.rows[1].before, ['\\cmidrule[1pt](lr){2-2}']);
  assert.ok(T.moveCol(s, 1, -1));
  assert.deepEqual(s.rows[1].before, ['\\cmidrule[1pt](lr){1-1}']);
  const im = grid();
  im.rows[1].before = ['\\cline{1-3}', '\\cline{3-3}'];
  T.importText(im, 'a,b\nc,d');
  assert.deepEqual(im.rows[1].before, ['\\cline{1-2}']);
});

test('a pasted value with a comma stays one cell', () => {
  assert.deepEqual(T.pasted('1,5'), [['1,5']]);
  assert.deepEqual(T.pasted('1,5\r\n'), [['1,5']]);
  assert.deepEqual(T.pasted('a, b\nc, d', true), [['a, b'], ['c, d']]);
  assert.deepEqual(T.pasted('1,5\t2'), [['1,5', '2']]);
  assert.deepEqual(T.pasted('a,b\nc,d'), [['a', 'b'], ['c', 'd']]);
});

test('paste over merged cells loses nothing', () => {
  let s = tall();
  T.paste(s, 1, 0, [['G']]);
  assert.equal(s.rows[1].cells[0].text, '\\multirow{2}{*}{G}');
  T.paste(s, 1, 0, [['p', 'q'], ['r', 's']]);
  assert.deepEqual(texts(s), ['Title', 'p q 1', 'r s 2', 'x y z']);
  T.paste(s, 0, 0, [['1', '2', '3']]);
  assert.equal(texts(s)[0], '1 2 3');
  s = tall();
  T.paste(s, 1, 0, T.parseCSV(T.toCSV(s, '\t', [1, 0, 2, 2], true)));
  assert.deepEqual(s, tall());
});

test('a column move takes a short row\'s cell along', () => {
  const s = grid();
  s.rows[1].cells = [cell('d')];
  assert.ok(T.moveCol(s, 0, 1));
  assert.deepEqual(texts(s), ['b a c', ' d', 'h g i']);
});
