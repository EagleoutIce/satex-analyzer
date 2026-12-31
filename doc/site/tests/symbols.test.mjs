import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { test, load } from './harness.mjs';
import { source } from '../load.mjs';

load('./draw.js');
const { searchWords, nameRank } = self.satexDraw;

test('punctuation around a word of the search is dropped, a search of punctuation stays', () => {
  assert.deepEqual(['arrow', 'up!!', '(sum),', '<=', '\\{', 'long-arrow'].map(searchWords),
    [['arrow'], ['up'], ['sum'], ['<='], ['{'], ['long', 'arrow']]);
});

test('a word ranks by its best place in the name and description', () => {
  const uparrow = { name: '\\uparrow', text: 'uparrow uparrow upward arrow' };
  const upmapsto = { name: '\\upmapsto', text: 'upmapsto upmapsto arrows' };
  assert.equal(nameRank(uparrow, ['arrow', 'up']), nameRank(upmapsto, ['arrow', 'up']));
  assert.equal(nameRank(uparrow, ['arrow']), 1);
  assert.equal(nameRank(uparrow, ['uparrow']), -2);
  assert.equal(nameRank(uparrow, ['skull']), null);
});

const python = (code) => execFileSync('python3', ['-c', `import sys, json; sys.argv = ["build.py"]; import build; print(json.dumps(${code}))`], { cwd: new URL('..', import.meta.url), env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }).toString();

test('a symbol picture holds neither the caption over it nor the hairline at its edge', () => {
  const item = (txt, top, left, w) => `{"txt": "${txt}", "top": ${top}, "h": 14, "left": ${left}, "w": ${w}}`;
  const cell = item('\\\\\\\\ni', 100, 400, 30);
  const caption = item('Binary Relations', 70, 300, 120), row = [item('inf', 82, 350, 20), item('\\\\\\\\inf', 82, 400, 30)];
  assert.equal(python(`build.between_words(60, 154, ${cell}, 300, [${caption}], [${cell}])`).trim(), '[84, 154]');
  assert.equal(python(`build.between_words(60, 154, ${cell}, 300, [${row}], [${cell}, ${row[1]}])`).trim(), '[60, 154]');
  // the text after a table with one row, as under resmes' \resmes
  const after = item('This symbol notates', 136, 203, 412);
  assert.equal(python(`build.between_words(60, 154, ${cell}, 190, [${after}], [${cell}])`).trim(), '[60, 136]');
  assert.equal(python('[build.symbol_piece([0, 58, 59, 60, 61], 27), build.symbol_piece([5, 6, 7, 40, 41, 42], 27)]').trim(), '[[58, 61], [5, 7]]');
});

test('the symbol list reads its tables in the fonts of either edition', () => {
  const item = (txt, top, left, font) => ({ txt, top, left, font });
  for (const [text, pkg, caps] of [['SFRM1000', 'SFSS1000', 'CMCSC10'], ['LMRoman10', 'LMSans10', 'LMRomanCaps10']]) {
    const page = [item('Table 9:', 100, 130, text), item('stix', 102, 211, pkg), item('Hebrew', 100, 237, text),
      item('A', 98, 300, text.replace('1000', '0700').replace(/10$/, '7')), item('Letters . . . 129', 100, 320, text),
      item('Table', 300, 400, caps), item('9:', 300, 440, caps)];
    const got = python(`[build.symbol_tables([${JSON.stringify(page)}], None), build.table_captions(${JSON.stringify(page)})]`);
    assert.deepEqual(JSON.parse(got), [{ 9: [['stix'], 'Hebrew A Letters'] }, [[300, 9]]]);
  }
});

test('a table of the symbol list that is not read is named', () => {
  const faults = (toc, captions, read) => python(`build.unread_tables(${toc}, ${captions}, ${read})`);
  const toc = '{1: ([], "Special"), 2: ([], "Greek"), 3: ([], "Arrows")}', captions = '{1: (20, 1), 2: (30, 3), 3: (31, 3), 4: (40, 12)}';
  assert.equal(faults(toc, captions, '{2, 3}').trim(), '[]');
  assert.match(faults(toc, captions, '{2}'), /table 3 \(Arrows\) on page 31 gave no symbol/);
  assert.match(faults(toc, '{1: (20, 1), 2: (30, 3)}', '{2}'), /table 3 \(Arrows\) has no caption/);
  assert.equal(faults('{1: ([], "a"), 3: ([], "c")}', '{1: (20, 1), 3: (31, 3)}', '{3}').trim(), '[]', 'a number may be skipped');
  assert.match(faults('{1: ([], "a"), 3: ([], "c")}', captions, '{3}'), /table 2 on page 30 is not in the list/);
  assert.match(faults('{1: ([], "a"), 2: ([], "b")}', captions, '{2}'), /table 3 on page 31 is not in the list/);
  assert.match(faults('{}', '{}', 'set()'), /no list of tables/);
});

test('the matcher sees the farthest part of a shape beside its mean distance, but no single stray point', () => {
  const src = source('./draw.js');
  const at = src.indexOf('function gaps('), end = src.indexOf('\n      }\n', at) + 8;
  const code = src.slice(at, end), [settings] = /DRAW\d*(?=\.trim)/.exec(code);
  const gaps = new Function(settings, 'counts', `${code}; return gaps;`)({ trim: 0.05 }, new Uint16Array(256));
  const field = [0, 0, 0, 9];
  assert.deepEqual(gaps([0, 1, 2], field), [0, 0]);
  assert.deepEqual(gaps([0, 1, 3], field), [3, 9]);
  const [near, stray] = [0, 3];
  assert.equal(gaps([...Array(19).fill(near), stray], field)[1], 0);
  assert.equal(gaps([...Array(18).fill(near), stray, stray], field)[1], 9);
});
