// The server's edits are places (line, character) of the text it had when asked. The reader types on while a
// fix button, a rename or a package load is under way; written then, it lands in other words and breaks them.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';

const src = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
/** The function starting at `head`, to the line closing it. */
const body = (head) => {
  const at = src.indexOf(head);
  assert.ok(at >= 0, `missing: ${head}`);
  const indent = /^ */.exec(src.slice(src.lastIndexOf('\n', at) + 1))[0];
  return `${src.slice(at, src.indexOf(`\n${indent}}`, at))}\n}`;
};
const edit = (line, a, b, newText) => ({ range: { start: { line, character: a }, end: { line, character: b } }, newText });

test('edits fit while the text up to their last line is unchanged', () => {
  const M = self.satexMade, then = 'a\n\\it x\nz\n';
  const edits = [edit(1, 0, 3, '\\itshape')];
  assert.ok(M.fits(edits, 'u', 'anything'), 'made of the current text: no stamp');
  M.stamp({ changes: { u: edits } }, new Map([['u', then]]));
  assert.ok(M.fits(edits, 'u', then));
  assert.ok(M.fits(edits, 'u', 'a\n\\it x\nz, typed below\n'));
  assert.ok(!M.fits(edits, 'u', `new line\n${then}`), 'moved down');
  assert.ok(!M.fits(edits, 'u', 'a\n\\item x\nz\n'), 'its line typed on');
  assert.ok(M.fits(edits, 'other', 'x'), 'a file with no text then');
  M.stamp(edits, new Map([['u', 'newer']]));
  assert.ok(M.fits(edits, 'u', then), 'the first stamp stays');
});

test('a workspace edit of an older text writes nothing', () => {
  const state = { texts: { 'm.tex': 'one\ntwo\n', 'r.bib': 'x\n' }, files: ['m.tex', 'r.bib'] };
  let open = 'typed\none\ntwo\n', wrote = 0;
  const applyEdit = new Function('state', 'uri', 'editor', 'opened', 'edited', 'store', 'textNow', `${body('function applyEdit(edit)')}; return applyEdit;`)(
    state, (n = 'm.tex') => n, { apply: () => wrote++, text: () => open }, new Set(), (t) => `${t}!`, () => wrote++,
    (t) => t === 'm.tex' ? open : state.texts[t]);
  const answer = self.satexMade.stamp({ changes: { 'r.bib': [edit(0, 0, 1, 'y')], 'm.tex': [edit(1, 0, 3, 'TWO')] } }, new Map(Object.entries(state.texts)));
  assert.equal(applyEdit(answer), -1);
  assert.equal(wrote, 0, 'not the other file either');
  assert.equal(state.texts['r.bib'], 'x\n');
  open = state.texts['m.tex'];
  assert.equal(applyEdit(answer), 2);
});

test('the answers with places are stamped with the texts the server had', async () => {
  const state = { texts: { 'm.tex': 'sent', 'o.tex': 'file' } };
  const lsp = new Function('state', 'uri', 'opened', 'lastTexts', 'ask_', `${src.slice(src.indexOf('const serverTexts'), src.indexOf('\n', src.indexOf('const serverTexts')))}\n${body('function lsp(method, params, notify')}; return lsp;`)(
    state, (n = 'm.tex') => n, new Set(['m.tex']), new Map([['m.tex', 'sent']]), () => Promise.resolve([{ edit: { changes: {} } }]));
  const asked = lsp('textDocument/codeAction', {});
  state.texts['o.tex'] = 'later';
  const [a] = await asked;
  assert.deepEqual([...self.satexMade.of(a.edit.changes)], [['m.tex', 'sent'], ['o.tex', 'file']]);
});

test('a package load answered for an older preamble is asked again', async () => {
  let open = '\\documentclass{article}\n\\begin{document}\n', again = 0, loaded = 0;
  const then = open;
  const answer = () => Promise.resolve(self.satexMade.stamp({ additionalTextEdits: [edit(1, 0, 0, '\\usepackage{x}\n')] }, new Map([['u', then]])));
  const loadLater = new Function('uri', 'lsp', 'editor', 'pdfLoads', 'setTimeout', `${body('function loadLater(i, place')}; return loadLater;`)(
    () => 'u', answer, { text: () => open }, () => loaded++, () => again++);
  const item = { label: 'x', data: { load: true } }, place = { turn: (f) => f() };
  open = `% typed\n${then}`;
  loadLater(item, place);
  await new Promise((ok) => setTimeout(ok));
  assert.deepEqual([loaded, again], [0, 1]);
  open = `${then}typed in the body`;
  loadLater(item, place);
  await new Promise((ok) => setTimeout(ok));
  assert.deepEqual([loaded, again], [1, 1]);
});
