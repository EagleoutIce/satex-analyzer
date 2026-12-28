// Guards against typing into a file that only spells the clicked words and that no line of the shown document loaded.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';

const src = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
const body = (head) => { const at = src.indexOf(head); assert.ok(at >= 0, `missing: ${head}`); return src.slice(at, src.indexOf('\n  };', at) + 5); };
const placed = (boxFiles) => new Function('pdfBoxFiles', 'pdf', `${body('const pdfReads = (b) =>')}\n${/const pdfPlaced = .*;$/m.exec(src)[0]}\nreturn pdfPlaced;`)(() => boxFiles, null);

test('a file the build was sent and did not load is no place', () => {
  const b = { root: 'a.tex', texts: { 'a.tex': '\\title{A Sample}\n% \\usepackage{mypackage}\n\\maketitle', 'mypackage.sty': 'Sample' } };
  assert.equal(placed(['a.tex'])({ file: 'mypackage.sty' }, b), null);
  assert.equal(placed(['a.tex'])({ file: 'other.tex' }, b), null, 'not even sent');
  assert.equal(placed(['a.tex'])(null, b), null);
});

test('what the build read is a place: boxes set there, or a load naming it', () => {
  const b = { root: 'a.tex', texts: { 'a.tex': '\\usepackage[x]{graphicx, mypackage}\n\\input{sec/one}', 'mypackage.sty': '\\input{words.tex}', 'words.tex': '', 'sec/one.tex': '', 'set.tex': '' } };
  for (const file of ['a.tex', 'mypackage.sty', 'words.tex', 'sec/one.tex', 'set.tex']) assert.deepEqual(placed(['a.tex', 'set.tex'])({ file }, b), { file }, file);
});
