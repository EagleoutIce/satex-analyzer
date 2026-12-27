// The symbol search (draw.ts searchWords, nameRank) and pictures.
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

// Pins: 'arrow up' put \upmapsto above \uparrow, whose name holds `arrow` inside before its description starts it.
test('a word ranks by its best place in the name and description', () => {
  const uparrow = { name: '\\uparrow', text: 'uparrow uparrow upward arrow' };
  const upmapsto = { name: '\\upmapsto', text: 'upmapsto upmapsto arrows' };
  assert.equal(nameRank(uparrow, ['arrow', 'up']), nameRank(upmapsto, ['arrow', 'up']));
  assert.equal(nameRank(uparrow, ['arrow']), 1);
  assert.equal(nameRank(uparrow, ['uparrow']), -2);
  assert.equal(nameRank(uparrow, ['skull']), null);
});

// The symbol list's pictures (build.py below_words, symbol_piece): each was cut from the page around its command.
const python = (code) => execFileSync('python3', ['-c', `import sys, json; sys.argv = ["build.py"]; import build; print(json.dumps(${code}))`], { cwd: new URL('..', import.meta.url), env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }).toString();

test('a symbol picture holds neither the caption over it nor the hairline at its edge', () => {
  const item = (txt, top, left, w) => `{"txt": "${txt}", "top": ${top}, "h": 14, "left": ${left}, "w": ${w}}`;
  const cell = item('\\\\\\\\ni', 100, 400, 30);
  // the caption over the cell cuts its box; a symbol of letters in the row above, beside its command, does not
  const caption = item('Binary Relations', 70, 300, 120), row = [item('inf', 82, 350, 20), item('\\\\\\\\inf', 82, 400, 30)];
  assert.equal(python(`build.below_words(60, ${cell}, 300, [${caption}], [${cell}])`).trim(), '84');
  assert.equal(python(`build.below_words(60, ${cell}, 300, [${row}], [${cell}, ${row[1]}])`).trim(), '60');
  assert.equal(python('[build.symbol_piece([0, 58, 59, 60, 61], 27), build.symbol_piece([5, 6, 7, 40, 41, 42], 27)]').trim(), '[[58, 61], [5, 7]]');
});

// Pins: a drawn up arrow ranked |, † and ] before \uparrow: its head, a few points far from a bar, hardly moves a mean.
test('the matcher sees the farthest point of a shape beside its mean distance', () => {
  const src = source('./draw.js');
  const at = src.indexOf('function gaps('), end = src.indexOf('\n      }\n', at) + 8;
  const gaps = new Function(`${src.slice(at, end)}; return gaps;`)();
  const field = [0, 0, 0, 9];
  assert.deepEqual(gaps([0, 1, 2], field), [0, 0]);
  assert.deepEqual(gaps([0, 1, 3], field), [3, 9]);
});
