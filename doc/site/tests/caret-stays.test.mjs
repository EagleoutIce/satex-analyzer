import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const src = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
const line = /const pdfCaretStays = .*;$/m.exec(src)?.[0] ?? '';

test('a caret the build places nowhere stays as drawn, one the person moved does not', () => {
  const stays = new Function(`${line} return pdfCaretStays;`)();
  const c = { file: 'a.tex', at: 6 }, last = { file: 'a.tex', c };
  c.at = 7;
  assert.equal(stays(last, c), last, 'typed on, or over a closer');
  assert.equal(stays(last, { ...c }), null, 'another click');
  assert.equal(stays(last, Object.assign(c, { file: 'b.tex' })), null, 'another file');
  assert.equal(stays(null, c), null, 'never drawn, or moved by a key');
});
