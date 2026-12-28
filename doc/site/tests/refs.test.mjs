import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';

const E = self.satexPdfEdit;
const FX = JSON.parse(readFileSync(new URL('./fixtures/refs-rows.json', import.meta.url), 'utf8'));
const AUX = ['\\newlabel{sec:a}{{1}{1}}\n\\newlabel{eq:a}{{1}{1}}\n\\newlabel{sec:b}{{2}{1}}\n\\newlabel{sec:c}{{3}{4}}\n\\newlabel{eq:b}{{2}{4}}',
  '\\bibcite{kn}{1}\n\\bibcite{la}{2}\n\\bibcite{ab}{3}'];
const facts = (name) => E.refFacts(FX[name].rows, () => FX[name].tex, AUX);
const words = (raw, f, labelled = () => false) => E.prose(raw, (c, a) => E.refSet(f, c, a, labelled)).map((q) => `${q.gap ? '_' : ''}${q.t}${q.dim ? '?' : ''}`).join(' ');

test('refs: a call the run set shows its text', () => {
  const f = facts('refs');
  assert.equal(E.refSet(f, 'ref', 'sec:b', () => false).t, '2');
  assert.equal(E.refSet(f, 'eqref', 'eq:a', () => false).t, '(1)');
  assert.equal(words('see \\ref{sec:b} now', f), 'see _2 _now');
});
test('refs: a new key takes the shape the command set elsewhere', () => {
  const f = facts('refs');
  assert.deepEqual(E.refSet(f, 'eqref', 'eq:b', () => false), { t: '(2)', sure: false });
  assert.deepEqual(E.refSet(f, 'ref', 'sec:c', () => false), { t: '3', sure: true });
  // `\pageref{sec:a}` set `1`, the number and the page alike: which group it sets is not known, a guess
  assert.equal(E.refSet(f, 'pageref', 'sec:c', () => false).sure, false);
});
test('refs: a label and an open key set nothing', () => {
  const f = facts('refs');
  assert.equal(words('x\\label{sec:a} y', f), 'x _y');
  assert.equal(words('x \\ref{sec', f), 'x _');
});
test('refs: pending and undefined keys', () => {
  const f = facts('cite');
  assert.equal(E.refSet(f, 'ref', 'nope', () => false).t, '??');
  assert.deepEqual(E.refSet(f, 'ref', 'fresh', (k) => k === 'fresh'), { t: '…', sure: false });
});
test('refs: citations', () => {
  const f = facts('cite');
  assert.equal(E.refSet(f, 'cite', 'kn', () => false).t, '[1]');
  assert.equal(E.refSet(f, 'cite', 'ab', () => false).t, '[3]');
  assert.deepEqual(E.refSet(f, 'cite', 'ab,la', () => false), { t: '[3, 2]', sure: false });
  assert.equal(words('as \\cite[p.~2]{kn,la} show', f), 'as _[1, 2, p. 2] _show');
});

test('labelWhere: a label\'s kind, number, section and page from the aux', () => {
  const E = self.satexPdfEdit, aux = [[
    '\\@writefile{toc}{\\contentsline {section}{\\numberline {1}Introduction}{1}{section.1}\\protected@file@percent }',
    '\\newlabel{sec:intro}{{1}{1}{Introduction}{section.1}{}}',
    '\\@writefile{toc}{\\contentsline {section}{\\numberline {2}Methodology}{2}{section.2}\\protected@file@percent }',
    '\\newlabel{fig:main}{{1}{2}{Architecture}{figure.caption.1}{}}',
    '\\newlabel{tab:plain}{{3}{4}}',
  ].join('\n')];
  assert.equal(E.labelWhere(aux, 'sec:intro'), 'Section 1 · Introduction · p. 1', 'a section: its own title');
  assert.equal(E.labelWhere(aux, 'fig:main'), 'Figure 1 · §2 Methodology · p. 2', 'a float: the section around it');
  assert.equal(E.labelWhere(aux, 'tab:plain'), 'Table 3 · §2 Methodology · p. 4', 'no hyperref: the kind by the key\'s prefix');
  assert.equal(E.labelWhere(aux, 'nope'), '', 'not in the aux: nothing');
});
