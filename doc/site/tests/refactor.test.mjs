import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const R = self.satexRefactor, PA = self.satexPageActions;
const edit = (text, edits) => edits.filter(Boolean).sort((a, b) => b.from - a.from || b.to - a.to).reduce((t, e) => t.slice(0, e.from) + e.now + t.slice(e.to), text);
const paired = (t) => { const st = []; for (const m of t.matchAll(/\\(begin|end)\{([^}]*)\}/g)) { if (m[1] === 'begin') st.push(m[2]); else if (st.pop() !== m[2]) return false; } return !st.length; };
const PIC = 'Text before.\n\n\\begin{tikzpicture}\n  \\node (a) {Data Flow Graph};\n  \\draw (a) -- (0,1);\n\\end{tikzpicture}\n\nAfter.\n';

test('wrap: a picture into a figure, caret in the caption, label from its words', () => {
  const at = PIC.indexOf('\\node'), t = R.wrapTarget(PIC, at);
  assert.equal(t.env, 'tikzpicture'); assert.equal(t.kind, 'figure'); assert.equal(t.float, null);
  const r = R.wrap(PIC, t, PIC), out = edit(PIC, [r.edit]);
  assert.equal(out, 'Text before.\n\n\\begin{figure}[htbp]\n  \\centering\n  \\begin{tikzpicture}\n    \\node (a) {Data Flow Graph};\n    \\draw (a) -- (0,1);\n  \\end{tikzpicture}\n  \\caption{}\n  \\label{fig:data-flow-graph}\n\\end{figure}\n\nAfter.\n');
  assert.equal(out.slice(r.caret - 9, r.caret + 1), '\\caption{}');
  assert.match(edit(PIC, [R.wrap(PIC, t, '\\label{fig:data-flow-graph}').edit]), /\\label\{fig:data-flow-graph-2\}/);
});

test('wrap: tabular into a table, image with alt text', () => {
  const tab = '  \\begin{tabular}{lr}\n    Name & Size \\\\\n  \\end{tabular}\n', t = R.wrapTarget(tab, 5);
  assert.equal(edit(tab, [R.wrap(tab, t, '').edit]), '  \\begin{table}[htbp]\n    \\centering\n    \\caption{}\n    \\label{tab:name}\n    \\begin{tabular}{lr}\n      Name & Size \\\\\n    \\end{tabular}\n  \\end{table}\n');
  const img = 'See\n\\includegraphics[width=3cm]{img/run_times.pdf}\nnow', g = R.wrapTarget(img, 6);
  assert.equal(g.env, 'includegraphics');
  assert.equal(R.firstWords(img, g), 'run times');
  const out = edit(img, [R.wrap(img, g, '', 'Run times per document').edit]);
  assert.match(out, /\\includegraphics\[width=3cm, alt=\{Run times per document\}\]\{img\/run_times\.pdf\}/);
  assert.match(out, /\\label\{fig:run-times\}/);
  const bare = 'x \\includegraphics{a.png} y', b = edit(bare, [R.wrap(bare, R.wrapTarget(bare, 4), '', 'A').edit]);
  assert.match(b, /^x\n\\begin\{figure\}\[htbp\]\n  \\centering\n  \\includegraphics\[alt=\{A\}\]\{a\.png\}\n/);
  assert.ok(paired(b));
});

test('unwrap: the float goes, the content stays', () => {
  const fig = 'A\n\\begin{figure}[ht]\n  \\centering\n  \\begin{tikzpicture}\n    \\node (x) {X}; \\label{inner}\n  \\end{tikzpicture}\n  \\caption[S]{Long {nested} one}\\label{fig:x}\n\\end{figure}\nB';
  const t = R.wrapTarget(fig, fig.indexOf('\\node'));
  assert.equal(t.float.env, 'figure');
  const r = R.unwrap(fig, t.float), out = edit(fig, [r.edit]);
  assert.equal(out, 'A\n\\begin{tikzpicture}\n  \\node (x) {X}; \\label{inner}\n\\end{tikzpicture}\nB');
  assert.deepEqual(r.dropped, ['\\caption[S]{Long {nested} one}', '\\label{fig:x}']);
  const w = edit(PIC, [R.wrap(PIC, R.wrapTarget(PIC, PIC.indexOf('\\node')), '').edit]);
  assert.equal(edit(w, [R.unwrap(w, R.wrapTarget(w, w.indexOf('\\node')).float).edit]), PIC);
});

test('unwrap: none for a figure of subfigures', () => {
  const sub = 'A\n\\begin{figure}\n  \\begin{subfigure}{3cm}\n    \\includegraphics{a}\\caption{One}\n  \\end{subfigure}\n  \\caption{Both}\n\\end{figure}\nB';
  const groups = (text, word) => self.satexPageActions.plugins.find((k) => k.name === 'refactor-float').groups({ kind: 'source', at: text.indexOf(word) }, { text, all: text });
  const labels = (text, word) => groups(text, word).flatMap((g) => g.items.map((i) => i.label));
  assert.deepEqual(labels(sub, 'Both'), []);
  assert.deepEqual(labels(sub.replaceAll('subfigure', 'minipage'), 'Both'), ['Unwrap the figure']);
});

test('math: inline, display and equation into each other', () => {
  const s = 'Cost \\(a + b\\) here and \\$5.', m = R.mathAt(s, 8);
  assert.equal(m.kind, 'inline');
  assert.deepEqual(R.targets(m), ['display', 'equation', 'equation*', 'align', 'align*']);
  assert.equal(R.mathTo(s, m, 'display'), '\\[a + b\\]');
  assert.equal(R.mathTo(s, m, 'equation'), '\n\\begin{equation}\n  a + b\n\\end{equation}\n');
  const d = 'x\n\\[\n  e = mc^2\n\\]\ny', dm = R.mathAt(d, 6);
  assert.equal(dm.kind, 'display');
  const eq = edit(d, [{ from: dm.from, to: dm.to, now: R.mathTo(d, dm, 'equation*') }]);
  assert.equal(eq, 'x\n\\begin{equation*}\n  e = mc^2\n\\end{equation*}\ny');
  const back = R.mathAt(eq, 20);
  assert.equal(edit(eq, [{ from: back.from, to: back.to, now: R.mathTo(eq, back, 'display') }]), d);
  assert.equal(R.mathTo(d, dm, 'inline'), '\\(e = mc^2\\)');
  assert.equal(edit(s, [R.mathEdit(s, m, 'equation')]), 'Cost\n\\begin{equation}\n  a + b\n\\end{equation}\nhere and \\$5.');
  assert.equal(R.mathAt('a \\\\[2pt] b $x$', 12).body, 'x');
  assert.equal(R.mathAt('price \\$5 and $y$', 15).body, 'y');
  const l = '\\begin{equation}\\label{e} x = 1\\end{equation}';
  assert.deepEqual(R.targets(R.mathAt(l, 20)), ['align']);
});

test('math: rows into align at the relation, and back', () => {
  const g = '\\begin{gather}\n  f_{i=1} + x \\le y \\\\\n  a = b \\& c\\\\[2pt]\n  p &= q\n\\end{gather}', m = R.mathAt(g, 20);
  assert.deepEqual(R.rows(m.body).length, 3);
  assert.deepEqual(R.targets(m), ['align', 'align*', 'gather*', 'multline', 'multline*']);
  const a = R.mathTo(g, m, 'align');
  assert.equal(a, '\\begin{align}\n  f_{i=1} + x &\\le y \\\\\n  a &= b \\& c\\\\[2pt]\n  p &= q\n\\end{align}');
  const am = R.mathAt(a, 20);
  assert.equal(R.mathTo(a, am, 'gather'), '\\begin{gather}\n  f_{i=1} + x \\le y \\\\\n  a = b \\& c\\\\[2pt]\n  p = q\n\\end{gather}');
  const one = '\\[ T(n) = \\sum_i c_i \\le C \\]';
  assert.equal(R.mathTo(one, R.mathAt(one, 4), 'align*'), '\\begin{align*}\n  T(n) &= \\sum_i c_i \\le C\n\\end{align*}');
  const eq = '\\begin{equation}\\label{eq:c}\n  T = c\n\\end{equation}';
  assert.equal(R.mathTo(eq, R.mathAt(eq, 30), 'align'), '\\begin{align}\\label{eq:c}\n  T &= c\n\\end{align}');
  assert.ok(R.needsAms('align*') && R.needsAms('pmatrix') && !R.needsAms('equation') && !R.needsAms('display'));
});

test('math: amsmath loaded with the change', () => {
  const doc = '\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\nx\n\\end{document}';
  assert.deepEqual(R.pkgEdit(doc, doc, 'amsmath'), { edit: { from: 42, to: 42, now: '\\usepackage{amsmath}\n', loads: 'amsmath' } });
  assert.equal(doc.slice(0, 42), '\\documentclass{article}\n\\usepackage{tikz}\n');
  self.satexRun = () => ({ loaded: ['mathtools', 'amsmath'] });
  try { assert.deepEqual(R.pkgEdit(doc, `${doc}\n\\usepackage[fleqn]{mathtools}`, 'amsmath'), { have: true }); } finally { delete self.satexRun; }
  assert.deepEqual(R.pkgEdit(doc, `${doc}\n% \\usepackage{amsmath}`, 'amsmath').edit.from, 42);
  assert.deepEqual(R.pkgEdit('x', 'x', 'amsmath'), { line: '\\usepackage{amsmath}' });
});

test('math: grids and matrices', () => {
  const d = '\\[\n  a & b \\\\\n  c & d\n\\]', g = R.matrixAt(d, 6);
  assert.equal(g.grid, true);
  const out = edit(d, [{ from: g.from, to: g.to, now: R.matrixTo(d, g, 'pmatrix') }]);
  assert.equal(out, '\\[\n  \\begin{pmatrix}\n  a & b \\\\\n  c & d\n  \\end{pmatrix}\n\\]');
  const ar = '\\( \\begin{array}{cc} 1 & 0 \\\\ 0 & 1 \\end{array} \\)', x = R.matrixAt(ar, 20);
  assert.equal(x.env, 'array'); assert.equal(x.body, ' 1 & 0 \\\\ 0 & 1 ');
  assert.equal(R.matrixTo(ar, x, 'bmatrix'), '\\begin{bmatrix} 1 & 0 \\\\ 0 & 1 \\end{bmatrix}');
  const p = '$\\begin{pmatrix} 1 & 2 & 3 \\end{pmatrix}$', y = R.matrixAt(p, 18);
  assert.equal(R.matrixTo(p, y, 'array'), '\\begin{array}{ccc} 1 & 2 & 3 \\end{array}');
  assert.equal(R.matrixAt('\\begin{align} a &= b \\\\ c &= d \\end{align}', 16), null);
});

test('extract: a selection to a \\newcommand', () => {
  const doc = '\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\nThe SaTeX tool. SaTeX runs.\n\\end{document}';
  const a = doc.indexOf('SaTeX'), b = a + 5, one = R.extract(doc, doc, a, b, 'satex', false);
  assert.equal(edit(doc, one.edits), '\\documentclass{article}\n\\usepackage{xcolor}\n\\newcommand{\\satex}{SaTeX}\n\\begin{document}\nThe \\satex{} tool. SaTeX runs.\n\\end{document}');
  const all = R.extract(doc, doc, a, b, 'satex', true);
  assert.match(edit(doc, all.edits), /The \\satex\{\} tool\. \\satex\{\} runs\./);
  assert.equal(R.occurrences(doc, 'SaTeX').length, 2);
  assert.match(R.extract(doc, doc, a, b, 'usepackage', false).error, /used already/);
  assert.match(R.extract(doc, doc, a, b, 'sa1', false).error, /letters only/);
  assert.match(R.extract('{a} b', '{a} b', 1, 4, 'x', false).error, /balanced/);
  const ch = '% chapter\nSee x.\n', c = ch.indexOf('x');
  assert.equal(edit(ch, R.extract(ch, ch, c, c + 1, 'xx', false).edits), '% chapter\n\\newcommand{\\xx}{x}\nSee \\xx.\n');
});

test('plugins: one Refactor group per target', () => {
  const was = self.satexStore;
  self.satexStore = { get: () => null, set: () => {} };
  try {
    const ctx = { text: PIC, all: PIC, x: 0, y: 0, facts: null, write() {}, toast() {}, pick() {}, colAlign() {} };
    const gs = PA.groups({ kind: 'source', at: PIC.indexOf('\\node'), sel: null }, ctx);
    assert.deepEqual(gs.map((g) => g.title), ['Refactor']);
    assert.deepEqual(gs[0].items.map((i) => i.label), ['Wrap in a figure']);
    const ms = 'a \\[ x = 1 \\] b', mg = PA.groups({ kind: 'source', at: 5, sel: [5, 10] }, { ...ctx, text: ms, all: ms });
    assert.deepEqual(mg.map((g) => g.title), ['Format', 'Color', 'Font', 'Refactor'], 'the shared order: Format ▸ before Refactor ▸');
    assert.deepEqual(mg.find((g) => g.title === 'Refactor').items.map((i) => i.label), ['Math', 'Extract to \\newcommand…']);
    assert.ok(PA.plugins.filter((p) => p.category === 'refactor').length === 7, 'wrap, math, extract, move, section, format, link');
  } finally { self.satexStore = was; }
});

const wrapped = (text, max, at = text.length) => { const e = R.wrapLine(text, at, max); return e ? edit(text, [e]) : text; };

test('smart wrap never breaks inside inline verbatim', () => {
  assert.equal(wrapped('one two \\lstinline|three four| five', 24), 'one two\n\\lstinline|three four| five');
  assert.equal(wrapped('\\mintinline{py}|a = b| then more', 20), '\\mintinline{py}|a = b|\nthen more');
});

test('smart wrap: sentence end, then brace, then comma, then the last space', () => {
  assert.equal(wrapped('One idea. Two ideas more than that fit here', 30), 'One idea.\nTwo ideas more than that fit here');
  assert.equal(wrapped('See \\cite{knuth} for long words and more', 30), 'See \\cite{knuth}\nfor long words and more');
  assert.equal(wrapped('first, second and third and fourth', 30), 'first,\nsecond and third and fourth');
  assert.equal(wrapped('a bb cc dd ee ff gg hh ii jj kk ll', 20), 'a bb cc dd ee ff gg\nhh ii jj kk ll');
  assert.equal(wrapped('By A. Turing who wrote it all down once', 30), 'By A. Turing who wrote it all\ndown once');
  assert.equal(wrapped('short line', 30), 'short line');
  assert.equal(wrapped('  \\item one two three four five six', 21), '  \\item one two three\n  four five six');
});

test('smart wrap: inside braces fine; math, options, verb, comments, verbatim untouched', () => {
  assert.equal(wrapped('xx \\textbf{bold words here and there}', 24), 'xx \\textbf{bold words\nhere and there}');
  assert.equal(wrapped('aa $x + y = z + w + v$ bb', 12), 'aa\n$x + y = z + w + v$ bb');
  assert.equal(wrapped('aa \\(x + y = z\\) bb', 10), 'aa\n\\(x + y = z\\) bb');
  assert.equal(wrapped('\\includegraphics[width=3cm, alt={a b}]{f} z', 20), '\\includegraphics[width=3cm, alt={a b}]{f}\nz');
  assert.equal(wrapped('aa \\verb|x y z w| bb', 12), 'aa\n\\verb|x y z w| bb');
  assert.equal(wrapped('aa % a comment that is long', 10), 'aa\n% a comment that is long');
  assert.equal(wrapped('aaaa\\ bbbb', 6), 'aaaa\\ bbbb');
  const v = '\\begin{verbatim}\nthis line is long and has many spaces\n\\end{verbatim}';
  assert.equal(wrapped(v, 10, 20), v);
});

test('smart wrap: the document\'s own line length', () => {
  const lines = Array.from({ length: 20 }, (_, i) => 'x'.repeat(60 + (i % 5)));
  assert.equal(R.lineHabit(`${lines.join('\n')}\n`), 64);
  assert.equal(R.lineHabit('one paragraph per line '.repeat(30)), 80);
});

const DOC = '\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\section{Intro}\nFirst paragraph\nruns on.\n\nSecond one.\n\\end{document}\n';
const insert = (text, kind, t) => {
  const it = R.inserts.find((k) => k.kind === kind), s = R.insertSpot(text, t, !!it.flow, !!it.wrap, !!it.outer);
  const p = s && R.insertPlan(text, text, kind, s.at, s.mode);
  return p && { out: edit(text, p.edits), p };
};

test('insert: a table after the clicked paragraph, in a float, caret in its caption, widget at the tabular', () => {
  const { out, p } = insert(DOC, 'table', { block: { to: 6, what: 'paragraph' } });
  assert.match(out, /runs on\.\n\n\\begin\{table\}\[htbp\]\n  \\centering\n  \\caption\{\}\n  \\label\{tab:name\}\n  \\begin\{tabular\}\{ll\}\n    Name & Value \\\\\n    \\hline\n    a & 1 \\\\\n  \\end\{tabular\}\n\\end\{table\}\n\nSecond one\./);
  assert.equal(out.slice(p.caret - 9, p.caret + 1), '\\caption{}');
  assert.ok(out.startsWith('\\begin{tabular}', p.open));
  assert.equal(p.widget, 'table');
  assert.equal(p.edits.length, 1);
  assert.ok(paired(out));
});

test('insert: figures in a float, one edit, no load of their own', () => {
  const img = insert(DOC, 'figure-image', { block: { to: 8, what: 'paragraph' } });
  assert.equal(img.p.edits.length, 1);
  assert.match(img.out, /Second one\.\n\n\\begin\{figure\}\[htbp\]\n  \\centering\n  \\includegraphics\[width=0\.8\\linewidth\]\{example-image\}\n  \\caption\{\}\n  \\label\{fig:example-image\}\n\\end\{figure\}\n\\end\{document\}/);
  assert.equal(img.p.widget, 'image');
  assert.ok(img.out.startsWith('\\includegraphics', img.p.open));
  const pic = insert(DOC, 'figure-drawing', { block: { to: 8, what: 'paragraph' } });
  assert.equal(pic.p.edits.length, 1);
  assert.ok(!/usepackage\{tikz\}/.test(pic.out));
  assert.ok(pic.out.startsWith('\\begin{tikzpicture}', pic.p.open));
  assert.equal(pic.out.slice(pic.p.caret - 9, pic.p.caret + 1), '\\caption{}');
  assert.ok(paired(pic.out));
});

test('insert: the caret outside the body writes inside it', () => {
  const end = insert(DOC, 'table', { caret: DOC.length }).out;
  assert.match(end, /Second one\.\n\n\\begin\{table\}[^]*\\end\{table\}\n\\end\{document\}\n$/);
  const start = insert(DOC, 'itemize', { caret: DOC.indexOf('graphicx') }).out;
  assert.match(start, /\\begin\{document\}\n\n\\begin\{itemize\}[^]*\\end\{itemize\}\n\n\\section\{Intro\}/);
  assert.equal(R.insertSpot(DOC, { caret: DOC.length }, true), null, 'a mark needs a paragraph');
  assert.deepEqual(R.insertSpot('a part\n', { caret: 6 }, false), { at: 6, mode: 'caret' }, 'a file with no document environment');
  const noted = DOC.replace('Second one.', '% \\end{document}\nSecond one.'), at = noted.indexOf('Second one.') + 11;
  assert.deepEqual(R.insertSpot(noted, { caret: at }, false), { at, mode: 'caret' }, 'one in a comment ends nothing');
});

test('insert: blank place takes blocks, marks need a paragraph', () => {
  const at = DOC.indexOf('runs on.') + 8;
  assert.deepEqual(R.insertSpot(DOC, { place: at }, false), { at, mode: 'after' });
  assert.equal(R.insertSpot(DOC, { place: at }, true), null);
  assert.equal(R.insertSpot(DOC, { block: { to: 4, what: 'heading' } }, true), null);
  const { out } = insert(DOC, 'itemize', { place: at });
  assert.match(out, /runs on\.\n\n\\begin\{itemize\}\n  \\item \n\\end\{itemize\}\n\nSecond one\./);
});

test('insert: footnote after the sentence, citation before it with a tie', () => {
  const t = { block: { to: 6, what: 'paragraph' } };
  const f = insert(DOC, 'footnote', t);
  assert.match(f.out, /runs on\.\\footnote\{\}\n\nSecond/);
  assert.equal(f.out.slice(f.p.caret - 10, f.p.caret + 1), '\\footnote{}');
  assert.match(insert(DOC, 'cite', t).out, /runs on~\\cite\{\}\.\n/);
  const c = DOC.indexOf('Second ') + 7;
  assert.match(insert(DOC, 'ref', { caret: c }).out, /Second \\ref\{\}one\./);
});

test('insert: at the caret, displays on own lines, headings at the level before', () => {
  const c = DOC.indexOf('paragraph') + 9;
  const eq = insert(DOC, 'equation', { caret: c });
  assert.match(eq.out, /First paragraph\n\\begin\{equation\}\n  \\end\{equation\}\nruns on\./);
  const h = insert(DOC, 'heading', { caret: c });
  assert.match(h.out, /First paragraph\n\n\\section\{\}\n\nruns on\./);
  const sub = DOC.replace('\\section{Intro}', '\\subsection{Intro}');
  assert.match(insert(sub, 'heading', { caret: sub.indexOf('Second') }).out, /\n\\subsection\{\}\n\nSecond one\./);
  assert.ok(paired(insert(DOC, 'align', { caret: c }).out) && paired(h.out));
});

test('insert: every kind at every place keeps the document paired', () => {
  const lines = DOC.split('\n').length;
  for (const it of R.inserts) for (let n = 4; n < lines - 1; n++) for (const t of [{ block: { to: n, what: 'paragraph' } }, { caret: DOC.split('\n').slice(0, n).join('\n').length }]) {
    const r = insert(DOC, it.kind, t);
    if (!r) continue;
    assert.ok(paired(r.out), `${it.kind} at ${JSON.stringify(t)}`);
    assert.ok(r.p.edits.length === 1 && r.p.caret >= 0 && r.p.caret <= r.out.length && r.p.open >= 0, it.kind);
  }
});

test('insert: the menu rows by target, switched by the viewer', () => {
  const ctx = { text: DOC, all: DOC, x: 0, y: 0, facts: null, write() {}, toast() {}, pick() {}, colAlign() {}, insert() {} };
  const rows = (t, cfg) => PA.groups(t, ctx, cfg).filter((g) => g.title === 'Insert').flatMap((g) => g.items.flatMap((i) => i.items.map((r) => r.label)));
  assert.equal(rows({ kind: 'block', block: { file: 'a.tex', from: 5, to: 6, what: 'paragraph' } }).length, R.inserts.length);
  assert.ok(!rows({ kind: 'block', block: { file: 'a.tex', from: 5, to: 6, what: 'figure' } }).includes('Footnote'));
  assert.ok(!rows({ kind: 'block', place: 10, block: { file: 'a.tex', from: 5, to: 6, what: 'paragraph' } }).includes('Citation'));
  assert.ok(rows({ kind: 'caret', caret: 3 }).includes('Footnote'));
  assert.equal(rows({ kind: 'caret', caret: 3 }, { 'type_plugins.insert.enabled': false }).length, 0);
});

test('insert: rows nested by kind, hinted with their LaTeX', () => {
  const text = '\\begin{document}\n\\subsection{A}\nText.\n\\end{document}\n', ran = [];
  const ctx = { text, all: text, x: 0, y: 0, facts: null, write() {}, toast() {}, pick() {}, colAlign() {}, insert() {}, math: (k) => ran.push(k), mathInline: '$…$' };
  const menu = PA.groups({ kind: 'caret', caret: text.indexOf('Text') }, ctx).find((g) => g.title === 'Insert').items;
  assert.deepEqual(menu.map((g) => g.label), ['Math', 'Floats', 'Lists', 'Structure', 'References', 'Pictures']);
  const math = menu[0].items;
  assert.deepEqual(math.map((r) => [r.label, r.hint]).slice(0, 3), [['Inline math', '$…$'], ['Display math', '\\[…\\]'], ['Aligned', 'align*']]);
  math[1].run();
  assert.deepEqual(ran, ['display']);
  assert.equal(menu[3].items.find((r) => r.label === 'Section heading').hint, '\\subsection{…}');
  assert.equal(menu[1].items.find((r) => r.label === 'Table').hint, '\\begin{table} tabular');
  assert.ok(!PA.groups({ kind: 'block', place: 3, block: { file: 'a.tex', from: 1, to: 2, what: 'paragraph' } }, ctx).find((g) => g.title === 'Insert').items[0].items.some((r) => r.label === 'Inline math'));
});

test('insert: a block at the caret never splits a group', () => {
  const text = '\\begin{document}\n\\greet{world} and more\n\nNext.\n\\end{document}\n', at = text.indexOf('rld');
  assert.deepEqual(R.insertSpot(text, { caret: at }, false), { at: text.indexOf(' and more') + 9, mode: 'after' });
  assert.deepEqual(R.insertSpot(text, { caret: at }, true), { at, mode: 'caret' });
  const free = text.indexOf(' and');
  assert.deepEqual(R.insertSpot(text, { caret: free }, false), { at: free, mode: 'caret' });
  const { out } = insert(text, 'equation', { caret: at });
  assert.match(out, /\\greet\{world\} and more\n\n\\begin\{equation\}\n {2}\\end\{equation\}\n\nNext\./);
  assert.deepEqual(R.insertSpot('\\greet{wo', { caret: 8 }, false), { at: 8, mode: 'caret' }, 'a group never closed: at the caret');
});

// Intuition: a block needs paragraph mode and a float outer paragraph mode. With the caret in math, a tabular, a
// picture or any alignment (a body with a top-level `&`, which TeX takes only in an alignment, tex.web § 1128), the
// block goes after the line that box ends on; a float also leaves the float around it. A list item or a float's
// own body takes a display at the caret. Pins a figure written into a tabular cell or `$…$` ("Not in outer par mode").
test('insert: a block at the caret never lands in math, a table or a picture', () => {
  const after = (text, end) => ({ at: text.indexOf('\n', text.indexOf(end)), mode: 'after' });
  const spot = (text, mark, kind) => { const it = R.inserts.find((k) => k.kind === kind); return R.insertSpot(text, { caret: text.indexOf(mark) + 1 }, !!it.flow, !!it.wrap); };
  const tab = 'x\n\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}\ny\n';
  assert.deepEqual(spot(tab, 'b ', 'figure-image'), after(tab, '\\end{tabular}'), 'float: after the tabular');
  assert.deepEqual(spot(tab, 'b ', 'equation'), after(tab, '\\end{tabular}'), 'display: after the tabular');
  const flt = 'x\n\\begin{table}\n\\caption{c}\n\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}\n\\end{table}\ny\n';
  assert.deepEqual(spot(flt, 'b ', 'table'), after(flt, '\\end{table}'), 'a float never inside a float');
  assert.deepEqual(spot(flt, 'b ', 'itemize'), after(flt, '\\end{tabular}'), 'a list may stand in the float');
  const inl = 'so $a+b$ and more\n\nNext.\n';
  assert.deepEqual(spot(inl, 'a+', 'equation'), { at: inl.indexOf('\n'), mode: 'after' }, 'inline math');
  assert.deepEqual(spot(inl, 'a+', 'footnote'), { at: inl.indexOf('a+') + 1, mode: 'caret' }, 'a mark stays at the caret');
  const al = 'x\n\\begin{align}\n  a &= b\n\\end{align}\ny\n';
  assert.deepEqual(spot(al, 'a ', 'itemize'), after(al, '\\end{align}'));
  const own = 'x\n\\begin{mygrid}\n  a & b\n\\end{mygrid}\ny\n';
  assert.deepEqual(spot(own, 'a ', 'table'), after(own, '\\end{mygrid}'), 'an alignment of any name');
  const pic = 'x\n\\begin{tikzpicture}\n  \\node {A};\n\\end{tikzpicture}\ny\n';
  assert.deepEqual(spot(pic, 'node', 'figure-image'), after(pic, '\\end{tikzpicture}'));
  const box = 'x \\mbox{\\begin{tabular}{l} a \\end{tabular}} more\ny\n';
  assert.deepEqual(spot(box, ' a ', 'equation'), { at: box.indexOf(' more') + 5, mode: 'after' }, 'a box around the table, left too');
    assert.deepEqual(spot('x\n\\begin{itemize}\n  \\item one\n\\end{itemize}\n', 'one', 'equation').mode, 'caret', 'a list item takes it');
});

test('format: a selection wrapped, math-aware, unwrapped', () => {
  const text = '\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nSay \\textbf{hello} world and $x+y$.\n\\end{document}\n';
  const written = [];
  const ctx = { text, all: text, x: 0, y: 0, facts: null, write: (e) => written.push(edit(text, e)), toast() {}, pick() {}, colAlign() {} };
  const menu = (from, to) => Object.fromEntries(PA.groups({ kind: 'source', at: from, end: to, sel: [from, to] }, ctx).filter((g) => ['Format', 'Color', 'Font', 'Size'].includes(g.title)).map((g) => [g.title, g.items]));
  const w = text.indexOf('world'), m = menu(w, w + 5);
  assert.deepEqual(Object.keys(m), ['Format', 'Color', 'Font', 'Size']);
  assert.deepEqual(m.Format.map((r) => r.hint), ['\\textbf', '\\textit', '\\emph', '\\texttt', '\\textsc'], 'no underline without ulem or soul');
  m.Format[0].run();
  assert.match(written.pop(), /\\textbf\{world\} and/);
  m.Size.find((r) => r.label === 'large').run();
  assert.match(written.pop(), /\{\\large world\} and/);
  m.Color.find((r) => r.label === 'red').run();
  const colored = written.pop();
  assert.match(colored, /\\textcolor\{red\}\{world\}/); assert.match(colored, /\\usepackage\{xcolor\}\n/);
  const x = text.indexOf('x+y'), mm = menu(x, x + 3);
  assert.deepEqual(mm.Format.map((r) => r.hint), ['\\boldsymbol']);
  assert.ok(!mm.Size, 'no text sizes in math');
  assert.deepEqual(mm.Font.map((r) => r.hint), ['\\mathrm', '\\mathit', '\\mathbf', '\\mathsf', '\\mathtt', '\\mathcal', '\\mathbb · amssymb', '\\mathfrak · amssymb']);
  assert.deepEqual(mm.Font.map((r) => r.sample.text), ['xy', '𝑥𝑦', '𝐱𝐲', '𝗑𝗒', '𝚡𝚢', '𝓍𝓎', '𝕩𝕪', '𝔵𝔶']);
  mm.Font.find((r) => r.label === 'Blackboard bold').run();
  const bb = written.pop();
  assert.match(bb, /\$\\mathbb\{x\+y\}\$/); assert.match(bb, /\\usepackage\{amssymb\}\n/);
  mm.Color.find((r) => r.label === 'red').run();
  assert.match(written.pop(), /\$\{\\color\{red\}x\+y\}\$/, 'a group where the kernel date is unknown');
  const h = text.indexOf('hello'), um = menu(h + 1, h + 3);
  um.Format.find((r) => r.label === 'Remove formatting').run();
  assert.match(written.pop(), /Say hello world/);
});

test('insert: no blank line inside an environment, every kind, caret and after a paragraph', () => {
  for (const it of R.inserts) for (const t of [{ caret: DOC.indexOf('runs on') - 1 }, { block: { to: 6, what: 'paragraph' } }]) {
    const r = insert(DOC, it.kind, t);
    if (!r) continue;
    for (const m of r.out.matchAll(/\\begin\{(\w+\*?)\}[^]*?\\end\{\1\}/g)) if (m[1] !== 'document') assert.ok(!/\n[ \t]*\n/.test(m[0]), `${it.kind}: ${JSON.stringify(m[0])}`);
  }
});

test('math: Ctrl+M enters math, leaves it past its closer, unwraps a whole body', () => {
  const t = 'Let x be big.', at = t.indexOf('x');
  const on = R.mathToggle(t, at, at), w = edit(t, [on.edit]);
  assert.equal(w, 'Let \\(\\)x be big.');
  assert.equal(w.slice(on.caret), '\\)x be big.');
  const off = R.mathToggle(w, on.caret, on.caret);
  assert.equal(edit(w, [off.edit]), t);
  const f = 'see \\(x+y\\) here', inside = f.indexOf('+');
  const out = R.mathToggle(f, inside, inside);
  assert.equal(edit(f, [out.edit]), f);
  assert.equal(f.slice(out.caret), ' here');
  const s = 'take x+y now', a = s.indexOf('x'), b = a + 3, wr = edit(s, [R.mathToggle(s, a, b).edit]);
  assert.equal(wr, 'take \\(x+y\\) now');
  const un = R.mathToggle(wr, wr.indexOf('x'), wr.indexOf('x') + 3);
  assert.equal(edit(wr, [un.edit]), s);
  assert.equal(R.mathToggle(wr, wr.indexOf('x'), wr.indexOf('x') + 1), null);
});

test('format: a selection across a group end is wrapped in balanced parts (user 2026-11-22)', () => {
  const t = '\\textit{In the end everything we} do has its benefits', a = t.indexOf('everything'), b = t.indexOf(' has');
  const parts = R.pieces(t, a, b).map(([x, y]) => t.slice(x, y));
  assert.deepEqual(parts, ['everything we', ' do']);
  const u = 'plain words \\textbf{bold part} tail', c = u.indexOf('words'), d = u.indexOf(' part');
  assert.deepEqual(R.pieces(u, c, d).map(([x, y]) => u.slice(x, y)), ['words ', 'bold']);
  assert.deepEqual(R.pieces(u, 0, u.length).map(([x, y]) => u.slice(x, y)), [u]);
});

test('format: Ctrl+B wraps a selection and unwraps its own call', () => {
  const t = 'make bold later', a = t.indexOf('bold'), b = a + 4;
  const on = R.formatToggle(t, a, b, 'textbf'), w = edit(t, [on.edit]);
  assert.equal(w, 'make \\textbf{bold} later');
  assert.equal(w.slice(on.caret), '} later');
  const off = R.formatToggle(w, w.indexOf('bold'), w.indexOf('bold') + 4, 'textbf');
  assert.equal(edit(w, [off.edit]), t);
  assert.equal(edit(w, [R.formatToggle(w, w.indexOf('bold'), w.indexOf('bold') + 4, 'textit').edit]), 'make \\textbf{\\textit{bold}} later');
  assert.equal(edit(w, [R.formatToggle(w, w.indexOf('bold'), w.indexOf('bold') + 2, 'textbf').edit]), 'make bo\\textbf{ld} later');
  assert.equal(edit(w, [R.formatToggle(w, w.indexOf('bold') + 1, w.indexOf('bold') + 3, 'textbf').edit]), 'make \\textbf{b}ol\\textbf{d} later');
  assert.equal(edit(w, [R.formatToggle(w, w.indexOf('\\textbf'), w.indexOf('} later') + 1, 'textbf').edit]), t);
});

test('format: the selection stays so a second press undoes the first, for every toggle command', () => {
  for (const cmd of ['textbf', 'emph', 'texttt', 'underline']) {
    const t = 'make bold later', a = t.indexOf('bold');
    const on = R.formatToggle(t, a, a + 4, cmd), w = edit(t, [on.edit]);
    assert.equal(w.slice(on.anchor, on.caret), 'bold');
    const off = R.formatToggle(w, on.anchor, on.caret, cmd);
    assert.equal(edit(w, [off.edit]), t);
    assert.equal(edit(w, [off.edit]).slice(off.anchor, off.caret), 'bold');
  }
  const t = 'a x b', m = R.keyEdit(t, 2, 3, R.keyAction('math')), w = edit(t, [m.edit]);
  assert.equal(w.slice(m.anchor, m.caret), 'x');
  assert.equal(edit(w, [R.keyEdit(w, m.anchor, m.caret, R.keyAction('math')).edit]), t);
});

test('format: the page gate lets a toggle take its own command off', () => {
  const E = self.satexPdfEdit, w = 'Runs on \\textbf{generated} documents', a = w.indexOf('generated'), b = a + 9;
  const off = R.formatToggle(w, a, b, 'textbf'), e = [off.edit.from, off.edit.to, off.edit.now];
  assert.equal(edit(w, [off.edit]), 'Runs on generated documents');
  assert.equal(E.checked(w, e, { drop: '\\textbf' }), null);
  assert.match(E.checked(w, e, { drop: '\\textit' }) ?? '', /delete the command \\textbf/);
  assert.match(E.checked(w, e) ?? '', /delete the command \\textbf/);
});

test('shortcuts: values name actions, each edits the selection', () => {
  assert.deepEqual(R.keyAction('compile'), { kind: 'run', name: 'compile' });
  assert.deepEqual(R.keyAction('math'), { kind: 'math' });
  assert.deepEqual(R.keyAction('\\menu'), { kind: 'wrap', cmd: 'menu' });
  assert.deepEqual(R.keyAction('env: quote'), { kind: 'env', env: 'quote' });
  assert.deepEqual(R.keyAction('\\textcolor{red}{#1}'), { kind: 'template', text: '\\textcolor{red}{#1}' });
  const t = 'Say hello now.\n', a = t.indexOf('hello'), b = a + 5;
  const tpl = R.keyEdit(t, a, b, R.keyAction('\\textcolor{red}{#1}'));
  assert.equal(edit(t, [tpl.edit]), 'Say \\textcolor{red}{hello} now.\n');
  assert.equal(edit(t, [tpl.edit]).slice(tpl.caret), '} now.\n');
  const ins = R.keyEdit(t, a, a, R.keyAction('\\ldots{}'));
  assert.equal(edit(t, [ins.edit]).slice(0, ins.caret), 'Say \\ldots{}');
  const env = R.keyEdit('  a\n  b c\nd\n', 3, 6, R.keyAction('env:quote'));
  assert.equal(edit('  a\n  b c\nd\n', [env.edit]), '  \\begin{quote}\n    a\n    b c\n  \\end{quote}\nd\n');
  const c = R.keyEdit(t, a, a, R.keyAction('textbf'));
  assert.equal(edit(t, [c.edit]), 'Say \\textbf{}hello now.\n');
  assert.equal(c.caret, a + 8);
  assert.equal(R.keyEdit(t, a, b, R.keyAction('rename')), null);
});

test('shortcuts: a key and its exact modifiers name the command', () => {
  const B = { 'Mod-b': 'textbf', 'Mod-Shift-c': '\\textsc', 'Alt-u': 'underline' };
  const key = (k, mods = {}, code = undefined) => ({ key: k, code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });
  assert.equal(R.shortcut(B, key('b', { ctrlKey: true }), false), 'textbf');
  assert.equal(R.shortcut(B, key('b', { ctrlKey: true }), true), null);
  assert.equal(R.shortcut(B, key('b', { metaKey: true }), true), 'textbf');
  assert.equal(R.shortcut(B, key('B', { ctrlKey: true, shiftKey: true }), false), null);
  assert.equal(R.shortcut(B, key('C', { ctrlKey: true, shiftKey: true }), false), '\\textsc');
  assert.equal(R.shortcut({ 'Shift-F10': 'menu' }, key('F10', { shiftKey: true }), false), 'menu');
  assert.equal(R.shortcut(B, key('¨', { altKey: true }, 'KeyU'), true), 'underline');
  assert.equal(R.shortcut(B, key('b'), false), null);
  assert.equal(R.shortcut(B, { ...key('b', { ctrlKey: true }), isComposing: true }, false), null);
  assert.equal(R.shortcut(null, key('b', { ctrlKey: true }), false), null);
});

test('fontAt: the style in force from the groups and switches around a place', () => {
  const at = (t, w) => R.fontAt(t, t.indexOf(w));
  assert.deepEqual(at('make \\textbf{bold word} later', 'word'), { bold: true, italic: false, family: 'rm', size: 'normalsize' });
  assert.equal(at('make \\textbf{bold} later', 'later').bold, false);
  assert.deepEqual(at('{\\small\\itshape a \\ttfamily here} x', 'here'), { bold: false, italic: true, family: 'tt', size: 'small' });
  assert.equal(at('{\\small a} here', 'here').size, 'normalsize');
  assert.equal(at('\\emph{a \\emph{b} c}', 'b').italic, false);
  assert.deepEqual(at('\\documentclass{article}\\section{Title}', 'Title'), { bold: true, italic: false, family: 'rm', size: 'Large' });
  assert.equal(at('\\documentclass{scrartcl}\\subsection[short]{Title}', 'Title').family, 'sf');
  assert.equal(at('\\begin{small}\\textit{x} y\\end{small} z', 'y').size, 'small');
  assert.equal(at('\\begin{small} y\\end{small} z', 'z').size, 'normalsize');
  assert.equal(at('% \\bfseries\nplain', 'plain').bold, false);
  const D = '\\documentclass{article}\n\\begin{document}\n\\section{Start}\nPlain words and \\textbf{boldword here} end.\n';
  assert.deepEqual(at(D, 'boldword'), { bold: true, italic: false, family: 'rm', size: 'normalsize' });
  assert.deepEqual(at(D, '\\textbf'), { bold: false, italic: false, family: 'rm', size: 'normalsize' });
});

test('fontAt: the color in force from \\textcolor and \\color', () => {
  const at = (t, w) => R.fontAt(t, t.indexOf(w)).color;
  assert.equal(at('a \\textcolor{red}{here} b', 'here'), 'red');
  assert.equal(at('a \\textcolor{red}{x} here', 'here'), undefined);
  assert.equal(at('{\\color{blue!30} a here} b', 'here'), 'blue!30');
  assert.equal(at('{\\color{blue} a} here', 'here'), undefined);
});

test('alphabet: math letters, holes, digits', () => {
  assert.equal(R.alphabet('mathbb', 'RZ1'), 'ℝℤ𝟙');
  assert.equal(R.alphabet('mathcal', 'HA'), 'ℋ𝒜');
  assert.equal(R.alphabet('mathit', 'h2'), 'ℎ2', 'no italic digits');
  assert.equal(R.alphabet('mathfrak', 'Cg'), 'ℭ𝔤');
  assert.equal(R.alphabet('nosuch', 'ab'), 'ab');
});

test('math: letters as text, \\text or \\mbox', () => {
  const was = self.satexStore;
  self.satexStore = { get: () => null, set: () => {} };
  try {
    const run = (t, at, sel = null) => {
      const out = [], ctx = { text: t, all: t, x: 0, y: 0, facts: null, write: (e) => out.push(edit(t, e)), toast() {}, pick() {}, colAlign() {} };
      const row = PA.groups({ kind: 'source', at, sel }, ctx).find((g) => g.title === 'Refactor')?.items.find((i) => i.label === 'Math')?.items.find((i) => /as text$/.test(i.label));
      row?.run();
      return row && [row.label, out.pop()];
    };
    const plain = 'a $x where y$ b', ams = '\\usepackage{amsmath}\n' + plain;
    assert.deepEqual(run(plain, plain.indexOf('here')), ['“where” as text', 'a $x \\mbox{where} y$ b']);
    assert.deepEqual(run(ams, ams.indexOf('where') + 5), ['“where” as text', '\\usepackage{amsmath}\na $x \\text{where} y$ b']);
    const sel = ams.indexOf('where');
    assert.equal(run(ams, sel, [sel, sel + 7])[1], '\\usepackage{amsmath}\na $x \\text{where y}$ b');
    const cs = 'a $\\alpha$ b';
    assert.equal(run(cs, cs.indexOf('pha')), undefined, 'a command name is no word');
    assert.equal(run(plain, plain.indexOf('x') + 1), undefined, 'one letter is a variable');
  } finally { self.satexStore = was; }
});

test('move: a selection to a new file', () => {
  const doc = '\\documentclass{book}\n\\begin{document}\n\\chapter{One}\nText {a b} here.\n\\begin{itemize}\n\\item x\n\\end{itemize}\n\\end{document}\n', free = () => false;
  const a = doc.indexOf('\\chapter'), b = doc.indexOf('\\end{document}'), r = R.moveOut(doc, a, b, 'ch/one.tex', 'include', free);
  assert.equal(r.file, 'ch/one.tex'); assert.equal(r.body, doc.slice(a, b));
  assert.equal(edit(doc, [r.edit]), '\\documentclass{book}\n\\begin{document}\n\\include{ch/one}\n\\end{document}\n');
  const t = doc.indexOf('Text'), mid = R.moveOut(doc, t, t + 4, 'w', 'input', free);
  assert.equal(mid.body, 'Text%\n'); assert.match(edit(doc, [mid.edit]), /\n\\input\{w\} \{a b\} here\./);
  const no = (x, y, name = 'n', taken = free) => R.moveOut(doc, x, y, name, 'input', taken).error;
  assert.match(no(doc.indexOf('\\item'), b), /whole environments/);
  assert.match(no(doc.indexOf('{a b}'), doc.indexOf(' b}')), /balanced/);
  assert.match(no(t, t + 4, 'n', (f) => f === 'n.tex'), /already/);
  for (const bad of ['../x', '/x', 'a b', '']) assert.match(no(t, t + 4, bad), /file name/);
  assert.match(no(0, doc.length), /class and body/);
});

test('spell: Ctrl+B and Ctrl+M by the scope, plain TeX and LaTeX', () => {
  const t = 'make bold now\n\\bye\n', a = t.indexOf('bold'), b = a + 4, bold = R.keyAction('textbf');
  const plain = R.scope(['bf', 'it', 'tt', 'over', 'def'], t), latex = R.scope(['textbf', 'bfseries', 'bf', '('], t);
  const p = R.keyEdit(t, a, b, bold, plain), w = edit(t, [p.edit]);
  assert.equal(w, 'make {\\bf bold} now\n\\bye\n');
  assert.equal(w.slice(p.anchor, p.caret), 'bold');
  assert.equal(edit(w, [R.keyEdit(w, p.anchor, p.caret, bold, plain).edit]), t, 'again: unwrapped');
  assert.equal(edit(t, [R.keyEdit(t, a, b, bold, latex).edit]), 'make \\textbf{bold} now\n\\bye\n');
  assert.equal(R.keyEdit(t, a, b, bold, () => false), null, 'nothing fits: nothing written');
  assert.equal(R.keyEdit(t, a, b, R.keyAction('textsc'), plain), null, 'plain TeX has no small caps');
  assert.equal(edit(t, [R.keyEdit(t, a, b, R.keyAction('math'), plain).edit]), 'make $bold$ now\n\\bye\n');
  assert.equal(edit(t, [R.keyEdit(t, a, b, R.keyAction('math'), latex).edit]), 'make \\(bold\\) now\n\\bye\n');
  assert.equal(R.spell('textbf', R.scope(null, t)).pre, '{\\bf ');
  assert.equal(R.spell('textbf', R.scope(null, `\\documentclass{article}\n${t}`)).pre, '\\textbf{');
  assert.equal(R.spell('mymacro', R.scope(null, `\\def\\mymacro#1{#1}\n${t}`)).cs, 'mymacro', 'a \\def of the text counts');
});

test('spell: Format and Insert menus in plain TeX', () => {
  const text = 'Say hello world.\n\\bye\n', written = [];
  const ctx = { text, all: text, x: 0, y: 0, facts: null, has: R.scope(['bf', 'it', 'tt', 'sl', 'rm', 'footnote'], text), write: (e) => written.push(edit(text, e)), toast() {}, pick() {}, colAlign() {}, insert() {} };
  const w = text.indexOf('world'), fmt = PA.groups({ kind: 'source', at: w, end: w + 5, sel: [w, w + 5] }, ctx).find((g) => g.title === 'Format').items;
  assert.equal(fmt[0].hint, '{\\bf …}');
  fmt[0].run();
  assert.equal(written.pop(), 'Say hello {\\bf world}.\n\\bye\n');
  assert.ok(fmt.find((r) => r.label === 'Small caps').disabled);
  const ins = PA.groups({ kind: 'caret', caret: 3 }, ctx).find((g) => g.title === 'Insert')?.items.flatMap((g) => g.items.map((r) => r.label)) ?? [];
  assert.ok(!ins.some((l) => /list|Figure|Table|heading|Equation/.test(l)), ins.join(', '));
});

test('spell: extract and alphabets ask the run', () => {
  const doc = '\\documentclass{article}\n\\usepackage{unicode-math}\n\\begin{document}\ndate and $R$\n\\end{document}\n', a = doc.indexOf('date');
  const run = R.scope(['date', 'newcommand', 'mathbb', 'usepackage', 'textbf'], doc);
  assert.ok('error' in R.extract(doc, doc, a, a + 4, 'date', false, run));
  assert.ok('edits' in R.extract(doc, doc, a, a + 4, 'today', false, run));
  const plain = 'x date y\n\\bye\n', p = R.extract(plain, plain, 2, 6, 'dd', false, R.scope(['def'], plain));
  assert.equal(p.edits[0].now, '\\def\\dd{date}\n');
  const written = [], r = doc.indexOf('R$');
  const ctx = { text: doc, all: doc, x: 0, y: 0, facts: null, has: run, write: (e) => written.push(edit(doc, e)), toast() {}, pick() {}, colAlign() {} };
  PA.groups({ kind: 'source', at: r, end: r + 1, sel: [r, r + 1] }, ctx).find((g) => g.title === 'Font').items.find((i) => i.label === 'Blackboard bold').run();
  assert.doesNotMatch(written.pop(), /amssymb/);
});

test('respell: composed LaTeX in the scope\'s spelling', () => {
  const plain = R.scope(['bf', 'over', 'sqrt', 'alpha'], 'x\n\\bye\n'), latex = () => true;
  assert.equal(R.respell('\\frac{\\sqrt{x}}{\\frac{1}{\\alpha}}', plain), '{\\sqrt{x} \\over {1 \\over \\alpha}}');
  assert.equal(R.respell('\\textbf{a \\(x\\)} b', plain), '{\\bf a $x$} b');
  assert.equal(R.respell('\\frac{a}{b}', latex), '\\frac{a}{b}');
  assert.equal(R.respell('\\textsc{a}', plain), null);
  assert.equal(R.respell('x^{2} \\mathbb{R}', plain), 'x^{2} \\mathbb{R}', 'a symbol is the loader\'s');
});

test('format: a custom size loads anyfontsize where the fonts lack it', () => {
  const text = '\\documentclass{article}\n\\begin{document}\nSay world.\n\\end{document}\n', written = [], w = text.indexOf('world');
  const ctx = { text, all: text, x: 0, y: 0, facts: null, write: (e) => written.push(edit(text, e)), toast() {}, pick() {}, colAlign() {} };
  const ask = PA.ask;
  try {
    for (const [v, load] of [['13pt', true], ['12pt', false], ['4mm', true]]) {
      PA.ask = (x, y, now, what, done) => done(v);
      PA.groups({ kind: 'source', at: w, end: w + 5, sel: [w, w + 5] }, ctx).find((g) => g.title === 'Size').items.find((r) => r.label === 'Custom size…').run();
      const out = written.pop();
      assert.match(out, new RegExp(`\\\\fontsize\\{${v}\\}`));
      assert.equal(/\\usepackage\{anyfontsize\}/.test(out), load, v);
    }
  } finally { PA.ask = ask; }
});

test('insert: a block after an insert, the caret left in its template, goes after that block', () => {
  const then = (kind, next) => {
    const first = insert(DOC, kind, { place: DOC.indexOf('Second') });
    return insert(first.out, next, { caret: first.p.caret }).out;
  };
  assert.match(then('description', 'heading'), /\\item\[\] \n\\end\{description\}\n\n\\(sub)*section\{\}/);
  assert.match(then('itemize', 'heading'), /\\item \n\\end\{itemize\}\n\n\\(sub)*section\{\}/);
  assert.match(then('table', 'align'), /\\end\{table\}\n\n\\begin\{align\}/);
  assert.match(then('figure-image', 'heading'), /\\end\{figure\}\n\n\\(sub)*section\{\}/);
  // a description's label takes no block
  assert.match(then('description', 'equation'), /\\item\[\] \n\s*\\begin\{equation\}/);
});

test('insert: cancel takes back only what is still as inserted', () => {
  const before = 'a\n\\end{document}\n', tpl = '\n\\begin{table}\n  \\caption{}\n\\end{table}\n';
  const after = edit(before, [{ from: 1, to: 2, now: tpl }]), piece = { now: tpl, was: '\n' };
  assert.equal(R.takeBack(before, after, after, piece), before);
  assert.equal(R.takeBack(before, after, after.replace('a\n', 'typed a\n'), piece), before.replace('a\n', 'typed a\n'));
  assert.equal(R.takeBack(before, after, after.replace('\\end{document}', 'typed\n\\end{document}'), piece), 'a\ntyped\n\\end{document}\n');
  assert.equal(R.takeBack(before, after, after.replace('\\caption{}', '\\caption{Mine}'), piece), null);
  const doc = (t) => `\\begin{document}\n${t}`, load = '\\usepackage{x}\n';
  assert.equal(R.takeBack(doc(before), doc(after), load + doc(after), piece, false), doc(before));
  assert.equal(R.takeBack(doc(before), doc(after), load + doc(after), piece, true), load + doc(before));
});
