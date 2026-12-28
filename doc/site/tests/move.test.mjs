import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const R = self.satexRefactor;
const edit = (text, edits) => [...edits].sort((a, b) => b.from - a.from || b.to - a.to).reduce((t, e) => t.slice(0, e.from) + e.now + t.slice(e.to), text);
const apply = (texts, p) => {
  assert.ok(!p.error, p.error);
  const out = { ...texts, ...p.add };
  for (const [f, es] of Object.entries(p.edits)) out[f] = edit(out[f], es);
  for (const f of p.remove ?? []) delete out[f];
  return out;
};
const move = (t, piece, to, k = 0) => {
  let a = -1;
  for (let i = 0; i <= k; i++) a = t.indexOf(piece, a + 1);
  const r = R.moveText(t, a, a + piece.length, typeof to === 'number' ? to : t.indexOf(to));
  if (r.error) return r;
  const out = edit(t, r.edits);
  assert.equal(out.slice(...r.sel), piece.trim(), 'sel names the moved text');
  return out;
};

test('moveText: words keep one space around them', () => {
  const t = 'The quick brown fox jumps.';
  assert.equal(move(t, 'quick', 'fox'), 'The brown quick fox jumps.');
  assert.equal(move(t, 'quick', '.'), 'The brown fox jumps quick.');
  assert.equal(move(t, 'jumps', 'quick'), 'The jumps quick brown fox.');
  assert.equal(move(t, 'The', t.indexOf('brown') + 4), 'quick brown The fox jumps.');
  assert.equal(move(t, 'quick', t.indexOf('quick') + 2).error, 'Drop it outside the selection');
});

test('moveText: sentences and paragraphs', () => {
  assert.equal(move('First one. Second two.', 'Second two.', 0), 'Second two. First one.');
  const t = 'A a.\n\nB b.\n\nC c.\n';
  assert.equal(move(t, 'C c.', 0), 'C c.\n\nA a.\n\nB b.\n');
  assert.equal(move(t, 'A a.', t.length - 2), 'B b.\n\nC c.\n\nA a.\n');
  assert.equal(move(t, 'C c.', t.indexOf('B b.')), 'A a.\n\nC c.\n\nB b.\n');
  const u = 'One\ntwo.\n\nThree\nfour\nfive.\n';
  assert.equal(move(u, 'One\ntwo.', u.indexOf('five')), 'Three\nfour\nfive.\n\nOne\ntwo.\n');
});

test('moveText: refuses spans that cut groups', () => {
  const t = 'x \\textbf{ab cd} y $a+b$ z';
  assert.match(move(t, 'cd} y', 0).error, /balanced braces/);
  assert.match(move(t, 'b$ z', 0).error, /whole formulas/);
  assert.equal(move(t, '$a+b$', 0), '$a+b$ x \\textbf{ab cd} y z');
  const v = 'Hello there.\n\\begin{verbatim}\ncode\n\\end{verbatim}\n';
  assert.match(move(v, 'Hello', v.indexOf('code')).error, /verbatim/);
});

const ONE = '\\documentclass{article}\n\\begin{document}\n\\section{A}\nAlpha.\n\n\\section{B}\nBeta.\n\n\\subsection{B1}\nBeta one.\n\n\\section{C}\nGamma.\n\n\\end{document}\n';
const doc1 = (t = ONE) => R.project({ 'main.tex': t }, 'main.tex', '');
const idx = (d, title) => d.heads.findIndex((h) => h.title === title);

test('sectionMove: up and down in one file', () => {
  let d = doc1();
  const up = apply(d.texts, R.sectionMove(d, idx(d, 'C'), -1))['main.tex'];
  assert.equal(up, ONE.replace('\\section{B}\nBeta.\n\n\\subsection{B1}\nBeta one.\n\n\\section{C}\nGamma.\n\n', '\\section{C}\nGamma.\n\n\\section{B}\nBeta.\n\n\\subsection{B1}\nBeta one.\n\n'));
  d = doc1(up);
  assert.equal(apply(d.texts, R.sectionMove(d, idx(d, 'C'), 1))['main.tex'], ONE);
  d = doc1();
  assert.match(R.sectionMove(d, idx(d, 'A'), -1).error, /First/);
  assert.match(R.sectionMove(d, idx(d, 'C'), 1).error, /Last/);
  assert.match(R.sectionMove(d, idx(d, 'B1'), -1).error, /First/);
  const tight = ONE.replace('Gamma.\n\n', 'Gamma.\n');
  d = doc1(tight);
  assert.match(apply(d.texts, R.sectionMove(d, idx(d, 'C'), -1))['main.tex'], /Gamma\.\n\n\\section\{B\}/);
});

const MAIN = '\\documentclass{book}\n\\begin{document}\n\\input{ch1}\n\\input{ch2}\n\\end{document}\n';
const CH1 = '\\chapter{One}\nText.\n\n\\section{S1}\nOne.\n\n\\section{S2}\nTwo.\n';
const CH2 = '\\chapter{Two}\nMore.\n';
const TEXTS = { 'main.tex': MAIN, 'ch1.tex': CH1, 'ch2.tex': CH2 };
const doc2 = (texts = TEXTS) => R.project(texts, 'main.tex', '');

test('sections across \\input files', () => {
  let d = doc2();
  assert.deepEqual(d.heads.filter((h) => h.level >= 0).map((h) => `${h.file}:${h.title}`), ['ch1.tex:One', 'ch1.tex:S1', 'ch1.tex:S2', 'ch2.tex:Two']);
  const sp = R.sectionSpan(d, idx(d, 'Two'));
  assert.equal(sp.file, 'main.tex');
  assert.equal(MAIN.slice(sp.from, sp.to), '\\input{ch2}\n');
  let out = apply(d.texts, R.sectionMove(d, idx(d, 'Two'), -1));
  assert.equal(out['main.tex'], MAIN.replace('\\input{ch1}\n\\input{ch2}\n', '\\input{ch2}\n\\input{ch1}\n'));
  assert.equal(out['ch1.tex'], CH1);
  assert.equal(CH1.slice(R.sectionSpan(d, idx(d, 'S2')).from), '\\section{S2}\nTwo.\n');
  out = apply(d.texts, R.sectionMove(d, idx(d, 'S2'), -1));
  assert.equal(out['ch1.tex'], '\\chapter{One}\nText.\n\n\\section{S2}\nTwo.\n\n\\section{S1}\nOne.\n');
  d = doc2(out);
  assert.equal(apply(d.texts, R.sectionMove(d, idx(d, 'S2'), 1))['ch1.tex'], CH1);
  d = doc2();
  const two = idx(d, 'Two');
  out = apply(d.texts, R.sectionTo(d, idx(d, 'S1'), d.size - '\\end{document}\n'.length));
  assert.equal(out['ch1.tex'], '\\chapter{One}\nText.\n\n\\section{S2}\nTwo.\n');
  assert.equal(out['main.tex'], MAIN.replace('\\input{ch2}\n', '\\input{ch2}\n\n\\section{S1}\nOne.\n\n'));
  assert.ok(two >= 0);
});

test('inline undoes moveOut, section to its own file', () => {
  const t = 'Before \\emph{x} and after.\nNext line.\n\nPara two.\n';
  for (const [a, b] of [[7, 15], [0, 27], [0, t.indexOf('Para')], [t.indexOf('Para'), t.length], [7, t.length - 1]]) {
    const r = R.moveOut(t, a, b, 'part', 'input', () => false);
    const texts = { 'main.tex': edit(t, [r.edit]), 'part.tex': r.body }, call = R.callAt(texts, '', 'main.tex', a);
    assert.equal(call.target, 'part.tex');
    assert.equal(apply(texts, R.inline(texts, call))['main.tex'], t, `span ${a}-${b}`);
  }
  const d = doc2(), out = apply(d.texts, R.sectionOut(d, idx(d, 'S1'), 'sec/s1', (f) => f in d.texts));
  assert.equal(out['ch1.tex'], '\\chapter{One}\nText.\n\n\\input{sec/s1}\n\n\\section{S2}\nTwo.\n');
  assert.equal(out['sec/s1.tex'], '\\section{S1}\nOne.\n');
  const call = R.callAt(out, '', 'ch1.tex', out['ch1.tex'].indexOf('\\input'));
  assert.equal(apply(out, R.inline(out, call))['ch1.tex'], CH1);
  assert.match(R.inline(TEXTS, { ...call, target: null, arg: 'nope' }).error, /nope/);
});

test('refactor-section: the rows each surface shows', () => {
  const PA = self.satexPageActions, was = self.satexStore;
  self.satexStore = { get: () => null, set: () => {} };
  try {
    const ctx = (file) => ({ text: TEXTS[file], all: '', x: 0, y: 0, facts: null, file, write() {}, toast() {}, pick() {}, colAlign() {}, files: { root: false, has: (f) => f in TEXTS, add() {} },
      project: () => ({ texts: TEXTS, root: 'main.tex', dir: '' }), apply: async () => true, renameFile() {} });
    const rows = (t, file) => PA.groups(t, ctx(file)).filter((g) => g.title === 'Refactor' || g.title === 'Section').flatMap((g) => g.items.map((i) => i.label));
    assert.deepEqual(rows({ kind: 'source', at: CH1.indexOf('\\section{S2}') + 3, end: null, sel: null }, 'ch1.tex'), ['Move section up', 'Move section to its own file…']);
    assert.deepEqual(rows({ kind: 'source', at: MAIN.indexOf('\\input{ch1}'), sel: null }, 'main.tex'), ['Inline ch1.tex', 'Inline ch1.tex and delete it', 'Rename ch1.tex…']);
    const outline = PA.groups({ kind: 'heading', file: 'ch2.tex', line: 1 }, ctx('main.tex'));
    assert.deepEqual(outline.map((g) => [g.title, g.inline]), [['Section', true]]);
    assert.deepEqual(outline[0].items.map((i) => i.label), ['Move chapter up', 'Inline ch2.tex', 'Inline ch2.tex and delete it', 'Rename ch2.tex…']);
    const toc = { 'main.tex': '\\documentclass{book}\n\\begin{document}\n\\tableofcontents\n\\input{ch1}\n\\input{ch2}\n\\end{document}\n', 'ch1.tex': CH1, 'ch2.tex': CH2 };
    const c = { ...ctx('main.tex'), text: toc['main.tex'], project: () => ({ texts: toc, root: 'main.tex', dir: '' }) };
    const g = PA.groups({ kind: 'block', block: { file: 'main.tex', from: 3, to: 3, what: 'heading' }, row: '0.2 S2 . . . . 3' }, c);
    assert.deepEqual(g.find((x) => x.title === 'Section' && x.inline).items.map((i) => i.label), ['Move section up', 'Move section to its own file…']);
  } finally { self.satexStore = was; }
});

test('project: verbatim text holds no headings', () => {
  const t = '\\section{A}\nSee \\lstinline|\\section{x} 100% & $| and \\verb+\\input{y}+.\n\\begin{verbatim}\n\\section{z}\n\\end{verbatim}\n\\section{B}\n';
  const d = R.project({ 'a.tex': t }, 'a.tex', '');
  assert.deepEqual(d.heads.map((h) => h.title), ['A', 'B']);
});
