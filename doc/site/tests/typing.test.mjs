// Type mode's keys at the spots that matter (pdfedit.ts `key`): one table per theme, each row the text, the caret, the
// key and what the source then is (with the caret as `|`), or the reason the key is refused.
import assert from 'node:assert/strict';
import { test, apply } from './harness.mjs';

const E = self.satexPdfEdit;
/** Checks each `[text, at, key, want]`: `want` the text after the key with `|` at the caret, or a RegExp of the refusal. */
const table = (rows, o = {}) => {
  for (const [text, at, k, want] of rows) {
    const e = E.key(text, at, k, o), name = `${k} at ${JSON.stringify(text.slice(0, at) + '|' + text.slice(at))}`;
    if (want instanceof RegExp) { assert.equal(typeof e, 'string', `${name}: refused`); assert.match(e, want, name); continue; }
    assert.notEqual(typeof e, 'string', `${name}: ${e}`);
    const now = apply(text, e), caret = e[0] + e[3];
    assert.equal(now.slice(0, caret) + '|' + now.slice(caret), want, name);
  }
};

// Intuition: Enter in running text ends the paragraph, also where a line of the source ends or starts (the blank line
// joins the line break there). Pins Enter at a source line's end refused as "it would change the markup around it".
test('Enter: a paragraph at a line end or start', () => table([
  ['one\ntwo', 3, 'Enter', 'one\n\n|\ntwo'],
  ['one\ntwo', 4, 'Enter', 'one\n\n\n|two'],
  ['one \ntwo', 4, 'Enter', 'one \n\n|\ntwo'],
  ['one two', 3, 'Enter', 'one\n\n| two'],
  ['one two', 3, 'Shift+Enter', 'one\n| two'],
  ['\\emph{a\nb}', 7, 'Enter', /paragraph cannot end inside \\emph/],
  ['\\section{T}', 9, 'Enter', /paragraph cannot end inside \\section/],
  ['\\section{T}', 9, 'Shift+Enter', '\\section{\n|T}'],
  ['a $x$ b', 3, 'Enter', /one line/],
]));

// Intuition: a command's option is structure like its argument: its brackets stay, its command keeps it, nothing is
// typed between them. Pins `\cite[p.~3]{k}` losing its `[` to Delete, a letter after `\cite` writing `\cite{}z[p.~3]{k}`
// (the option and key turned text), and a blank line typed between the option and the argument.
test('options: brackets and their command stay together', () => table([
  ['\\cite[p.~3]{k} x', 5, 'Delete', /\\cite/],
  ['\\cite[p.~3]{k} x', 6, 'Backspace', /\\cite/],
  ['\\cite[p.~3]{k} x', 5, 'z', /markup around it/],
  ['\\cite[p.~3]{k} x', 5, ' ', /markup around it/],
  ['\\cite[p]{k}', 8, 'Enter', /part \] from its argument/],
  ['\\cite[p]{k}', 8, 'Shift+Enter', '\\cite[p]\n|{k}'],
  ['\\item[x] y', 7, ']', /unbalance/],
  ['\\item[x] y', 7, '[', '\\item[x[|] y'],
  ['\\item y', 6, '[', /unbalance/],
]));
// The gate itself, not only key: a splice that cuts an option's bracket or puts a blank line before an argument.
test('options: the gate refuses splices that part them', () => {
  const t = 'See \\cite[p.~6]{key1} now.';
  for (const [a, b, body] of [[9, 10, ''], [9, 12, ''], [9, 10, '\\%'], [15, 15, '\n\n'], [15, 16, ''], [9, 9, 'x']]) assert.equal(typeof E.checked(t, [a, b, body]), 'string', JSON.stringify(apply(t, [a, b, body])));
  assert.match(E.checked(t, [10, 13, 'pp.'], {}), /option/, "a key command's option is no text");
  assert.equal(E.checked('\\section[Sh]{Long}', [10, 11, 'x'], {}), null, "a heading's short title is text");
  assert.equal(E.checked(t, [15, 15, '\n'], {}), null, 'one line break: TeX skips it');
});

// Intuition: Backspace and Delete at a formula's edge take its character inside, a formula of one character whole, the
// same for `$…$`, `\(…\)` and `\[…\]`; never a lone delimiter. Pins Backspace after a closing `$` (and Delete before an
// opening one) refused, while `\)` already worked.
test('Backspace and Delete at math delimiters', () => table([
  ['a \\(x\\) b', 7, 'Backspace', 'a | b'],
  ['a \\(x\\) b', 2, 'Delete', 'a | b'],
  ['a \\(xy\\) b', 8, 'Backspace', 'a \\(x|\\) b'],
  ['a \\(xy\\) b', 2, 'Delete', 'a \\(|y\\) b'],
  ['a \\(xy\\) b', 4, 'Backspace', /unbalance/],
  ['a \\[x\\] b', 2, 'Delete', 'a | b'],
  ['a \\[xy\\] b', 8, 'Backspace', 'a \\[x|\\] b'],
  ['a $x$ b', 4, 'Backspace', 'a | b'],
  ['a $x$ b', 5, 'Backspace', 'a | b'],
  ['a $xy$ b', 6, 'Backspace', 'a $x|$ b'],
  ['a $xy$ b', 2, 'Delete', 'a $|y$ b'],
  ['a $x$ b', 2, 'Delete', 'a | b'],
  ['a $xy$ b', 5, 'Backspace', 'a $x|$ b'],
  ['a \\$x b', 4, 'Backspace', 'a |x b'],
  ['a $ $ b', 3, 'Backspace', 'a | b'],
]));

// Intuition: braces go only in pairs; an empty place is a caret stop: a key beside it goes into it, the key in it takes it
// whole, with the command it is the argument of. Behind a `}` Backspace takes the last character inside, never nothing
// (tester a3, 2026-12-20; the stop: user 2026-12-24, `\textbf{}|` was past reach).
test('Backspace and Delete at braces', () => table([
  ['a {} b', 3, 'Backspace', 'a | b'],
  ['a {} b', 3, 'Delete', 'a | b'],
  ['a {x} b', 3, 'Backspace', /unbalance/],
  ['a {x} b', 5, 'Backspace', 'a {|} b'],
  ['\\emph{x} b', 6, 'Backspace', /unbalance/],
  ['\\emph{} b', 6, 'Backspace', '| b'],
  ['\\emph{} b', 7, 'Backspace', '\\emph{|} b'],
  ['a \\emph{} b', 2, 'Delete', 'a \\emph{|} b'],
  ['\\emph{xy} b', 9, 'Backspace', '\\emph{x|} b'],
  ['\\frac{a}{} b', 10, 'Backspace', '\\frac{a}{|} b'],
  ['\\frac{a}{} b', 9, 'Backspace', '\\frac{|}{} b'],
  ['\\frac{}{} b', 7, 'Backspace', '\\frac{|}{} b'],
  ['\\(x^{2}\\) b', 7, 'Backspace', '\\(x^{|}\\) b'],
  ['\\(x^{}\\) b', 6, 'Backspace', '\\(x^{|}\\) b'],
  ['\\label{sec:a} b', 13, 'Backspace', /key/],
  ['\\begin{center}\n\\end{center}', 14, 'Backspace', /unbalance/],
]));

// Intuition: an escape is one character on the page, so one key takes it whole; a control word that is no escape stays.
test('Backspace and Delete at escapes', () => table([
  ['a \\_ b', 4, 'Backspace', 'a | b'],
  ['a \\_ b', 2, 'Delete', 'a | b'],
  ['a \\textbackslash{} b', 18, 'Backspace', 'a | b'],
  ['a \\% b', 2, 'Delete', 'a | b'],
  ['a \\\\ b', 4, 'Backspace', /command \\\\/],
]));

// Intuition: verbatim takes every character as it is and keeps its closer and, inline, its one line.
// an arrow key steps over what one key wrote: the caret stuck in front of `\%`
test('arrow keys: a character written as a command is one step', () => {
  for (const one of ['\\%', '\\&', '\\#', '\\_', '\\{', '\\}', '\\$', '\\textasciicircum{}', '\\textbackslash{}', '\\"u', "\\'{e}", '\\`a', 'a', 'é', '😀']) {
    const text = `x${one}y`, end = 1 + one.length;
    assert.equal(self.satexPdfEdit.charStep(text, 1, false), end, `right over ${one}`);
    assert.equal(self.satexPdfEdit.charStep(text, end, true), 1, `left over ${one}`);
  }
  // a line break, then a percent sign: two steps
  assert.equal(self.satexPdfEdit.charStep('a\\\\\\%', 5, true), 3);
  // a formula's delimiter is no character
  assert.equal(self.satexPdfEdit.charStep('\\(x\\)', 0, false), 1);
});
test('verbatim: keys as typed, closer kept', () => table([
  ['a \\verb|x{y| b', 10, 'Backspace', 'a \\verb|x|y| b'],
  ['a \\verb|x{y| b', 8, 'Backspace', 'a \\verb||x{y| b'],
  ['a \\verb|x{y| b', 11, 'Delete', 'a \\verb|x{y|| b'],
  ['a \\verb|x{y| b', 9, 'Enter', /one line/],
  ['a \\verb|x{y| b', 9, '|', 'a \\verb|x|{y| b'],
  ['\\begin{verbatim}\nab\n\\end{verbatim}', 18, 'Enter', '\\begin{verbatim}\na\n|b\n\\end{verbatim}'],
  ['\\begin{verbatim}\nab\n\\end{verbatim}', 17, '%', '\\begin{verbatim}\n%|ab\n\\end{verbatim}'],
]));

// Intuition: in text a special character is written so the page shows it; in math it goes in as typed but for the
// ones that would end the formula's structure.
test('characters: escaped in text, raw in math', () => table([
  ['a b', 1, '#', 'a\\#| b'],
  ['a b', 1, '&', 'a\\&| b'],
  ['a b', 1, '%', 'a\\%| b'],
  // a tie is what a LaTeX author types `~` for (`See~\\ref`): kept (user 2026-11-21, u-tilde-pdf)
  ['a b', 1, '~', 'a~| b'],
  ['a b', 1, '^', 'a\\textasciicircum{}| b'],
  ['a b', 1, '_', 'a\\_| b'],
  ['a b', 1, '{', 'a\\{| b'],
  ['a $x$ b', 3, '{', 'a ${|}x$ b'],
  ['a $x$ b', 3, '}', 'a $\\}|x$ b'],
  ['a $x$ b', 3, '&', 'a $\\&|x$ b'],
  ['a $x$ b', 3, '_', 'a $_|x$ b'],
]));

// Intuition: what is no text refuses typing: a comment, an environment's name, a key.
test('refused: comments, environment names, keys', () => table([
  ['% c\na', 2, 'x', /comment/],
  ['% c\na', 3, 'Delete', /comment/],
  ['\\begin{itemize}', 9, 'x', /./],
  ['\\label{a}', 7, 'x', /key/],
  ['\\ref{a} b', 6, 'Backspace', /key/],
]));

// Intuition: the fresh span (text typed since the caret was put) grows with edits in or at it and moves with edits
// before it; an edit elsewhere starts a new one. It decides which commands may still change.
test('grow: the fresh span follows the edits', () => {
  assert.deepEqual(E.grow(null, 3, 3, 2), [3, 5], 'a first edit');
  assert.deepEqual(E.grow([3, 5], 5, 5, 1), [3, 6], 'typed at its end');
  assert.deepEqual(E.grow([3, 6], 5, 6, 0), [3, 5], 'erased inside it');
  assert.deepEqual(E.grow([3, 5], 9, 9, 1), [9, 10], 'typed elsewhere: a new span');
  assert.deepEqual(E.grow([3, 5], 0, 1, 0), [2, 4], 'erased before it: it moves');
  assert.deepEqual(E.grow([3, 5], 7, 8, 0), [3, 5], 'erased after it: it stays');
  assert.equal(E.grow(null, 3, 4, 0), null, 'an erase alone types nothing');
  // a name typed since the caret was put may still change; an older one not
  assert.equal(E.naming('a \\em', 5, [2, 5]), true);
  assert.equal(E.naming('a \\em', 5, null), false);
  assert.equal(E.naming('a \\', 3, null), true, 'a lone backslash is a name begun');
  assert.equal(E.naming('a \\\\', 4, null), false, 'a line break is no name');
});

// Intuition: Tab steps cells, Enter adds a row only in a table; elsewhere Tab has nowhere to go.
test('tables: Enter adds a row, cells step', () => {
  const t = '\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\end{tabular}';
  table([[t, t.indexOf('b \\\\') + 1, 'Enter', t.replace('b \\\\\n', 'b \\\\\n| & \\\\\n')]]);
  assert.equal(typeof E.key(t, t.indexOf('a'), '&'), 'string', 'a typed & is refused: Tab steps');
  assert.deepEqual(E.broken('a b', 1, false), [1, 1, '\n\n', 2]);
  assert.deepEqual(E.broken('a b', 1, true), [1, 1, '\n', 1]);
  assert.match(E.broken('\\verb|ab| c', 7, false), /one line/);
});

// Intuition: Type mode's Right at a command argument's end leaves the command (caret after `}`), Left at its start leaves
// before it; Ctrl+B outside bold starts `\textbf{|}`, in it splits it in the middle and leaves it at either end. Pins a
// caret stuck at `}` (user 2026-11-21: "Right does not get me out of \textbf{world}").
test('a command argument: arrows leave it, Ctrl+B toggles', () => {
  const E = self.satexPdfEdit, t = 'Say \\textbf{world} now', open = t.indexOf('{') + 1, close = t.indexOf('}');
  assert.equal(E.leave(t, close, 1), close + 1);
  assert.equal(E.leave(t, open, -1), t.indexOf('\\textbf'));
  assert.equal(E.leave(t, open + 2, 1), null, 'inside the word: a plain step');
  assert.deepEqual(E.toggle(t, close, 'textbf'), [close, close, '', 1]);
  assert.deepEqual(E.toggle(t, open, 'textbf'), [t.indexOf('\\textbf'), t.indexOf('\\textbf'), '', 0]);
  assert.deepEqual(E.toggle(t, open + 2, 'textbf'), [open + 2, open + 2, '}\\textbf{', 1]);
  assert.deepEqual(E.toggle(t, 2, 'textbf'), [2, 2, '\\textbf{}', 8]);
  assert.deepEqual(E.toggle(t, open + 2, 'textit'), [open + 2, open + 2, '\\textit{}', 8], 'italic inside bold: nested');
  assert.equal(E.callAround('\\a{\\{x}', 5)?.name, 'a', 'an escaped brace is no group');
});

// Intuition: Ctrl+Right and Ctrl+Left step by words as an editor does: to a word's end (right) or start (left), over
// blanks, line ends and markup, never stopping in a command's name or a key. Pins Type mode's Ctrl+arrows moving one
// character (user 2026-11-22).
test('Ctrl+arrows: by words, never into code', () => {
  const t = 'Some plain words.\nNext \\textbf{bold} see \\ref{sec:a} end', why = (a, b) => E.editable(t, a, b, []);
  const right = (at) => E.wordStep(t, at, 1, why), left = (at) => E.wordStep(t, at, -1, why), at = (w, k = 0) => t.indexOf(w) + k;
  assert.equal(right(at('plain', 5)), at('words', 5), 'from a word end to the next word end');
  assert.equal(right(at('plain', 2)), at('plain', 5), 'in a word: its end');
  assert.equal(right(at('words', 5)), at('Next', 4), 'across the line end and the period');
  assert.equal(right(at('Next', 4)), at('bold', 4), 'over \\textbf{ into its argument');
  assert.equal(right(at('see', 3)), at('end', 3), 'over \\ref{sec:a}: a key is no word');
  assert.equal(left(at('see')), at('bold'), 'left: a word start, inside the argument');
  assert.equal(left(at('bold')), at('Next'), 'left over \\textbf{');
  assert.equal(left(at('Next')), at('words'), 'left across the line');
  assert.equal(left(at('end')), at('see'), 'left over the key');
  assert.equal(right(t.length), t.length, 'no word that way: stays');
  assert.equal(left(0), 0);
});

// Intuition: LaTeX reads a footnote's (and a margin note's) argument `\long`, so Enter there starts a paragraph inside
// it and the caret stays in the note. A short command's argument still refuses one, also around a footnote in it.
// Pins Enter at a footnote's end writing the paragraph after `}` in the body (user 2026-11-22 18:54).
test('Enter in a footnote: a paragraph inside it', () => {
  const t = 'Body.\\footnote{Foobar chicken!!} More.', m = 'A \\marginpar{note} b', n = 'A \\textbf{x\\footnote{y}} b';
  table([
    [t, t.indexOf('}'), 'Enter', 'Body.\\footnote{Foobar chicken!!\n\n|} More.'],
    [t, t.indexOf(' chicken'), 'Enter', 'Body.\\footnote{Foobar\n\n| chicken!!} More.'],
    [m, m.indexOf('}'), 'Enter', 'A \\marginpar{note\n\n|} b'],
    [n, n.indexOf('}'), 'Enter', /inside \\textbf/],
  ]);
});

// Intuition: an inline formula is one source line (TeX sets no line break in it): Enter at its end steps out past the
// closer, inside it does nothing. Left and Right in math stop in each `_{…}`/`^{…}` slot, an empty one too. Pins
// `\(\sum` Enter `_{42}^{}` (a raw line break in the formula) and Left after `^{}` not reaching the slot (user 20:37).
test('inline math: one line, slots as caret stops', () => {
  const t = 'In \\(\\sum_{42}^{}\\) ok', end = t.indexOf('\\)');
  table([[t, end, 'Enter', 'In \\(\\sum_{42}^{}\\)| ok'], [t, t.indexOf('_'), 'Enter', /one line/], ['a $x$ b', 4, 'Enter', 'a $x$| b']]);
  assert.equal(E.step(t, end, -1, []), end - 1, '^{}| Left: into the empty slot');
  assert.equal(E.step(t, end - 1, -1, []), t.indexOf('^'), '^{|} Left: before the script');
  assert.equal(E.step(t, t.indexOf('^'), 1, []), t.indexOf('^') + 2, 'Right over ^{ into its slot');
});

// Intuition: an arrow key always gets on, and only to places a reader sees text at: markup is crossed whole, a line break
// with its indent is one space, a note's text (set at the page's foot) is passed by its mark. Pins Right before `\textbf{`,
// `\ref{…}` or a formula staying put for good (hunt 2026-12-20).
test('arrows: a step never sticks at markup', () => {
  const walk = (t, dir, from = dir > 0 ? 0 : t.length) => { const out = []; for (let at = from, n = 0; n < 60; n++) { const to = E.step(t, at, dir, []); if (to === at) break; at = to; out.push(`${t.slice(0, at)}|${t.slice(at)}`); } return out; };
  assert.deepEqual(walk('a \\textbf{b} c', 1), ['a| \\textbf{b} c', 'a |\\textbf{b} c', 'a \\textbf{|b} c', 'a \\textbf{b|} c', 'a \\textbf{b}| c', 'a \\textbf{b} |c', 'a \\textbf{b} c|']);
  assert.deepEqual(walk('a \\textbf{b} c', -1), ['a \\textbf{b} |c', 'a \\textbf{b}| c', 'a \\textbf{b|} c', 'a \\textbf{|b} c', 'a |\\textbf{b} c', 'a| \\textbf{b} c', '|a \\textbf{b} c']);
  assert.equal(E.step('see \\ref{sec:a} now', 4, 1, []), 15, 'over a key whole');
  assert.equal(E.step('see \\ref{sec:a} now', 15, -1, []), 4, 'and back');
  assert.equal(E.step('a \\(x\\) b', 2, 1, []), 4, 'into a formula');
  assert.equal(E.step('a \\(x\\) b', 5, 1, []), 7, 'out of it');
  assert.equal(E.step('a $x$ b', 2, 1, []), 3);
  assert.equal(E.step('$a+\\alpha b$', 3, 1, []), 9, 'a control word in math whole');
  const l = 'one\n  two', p = 'end.\n\\begin{itemize}\n  \\item Foo\n\\end{itemize}\nNext';
  assert.equal(E.step(l, 3, 1, []), 6, 'a line break and its indent: one space');
  assert.equal(E.step(l, 6, -1, []), 3);
  assert.equal(E.step(p, 4, 1, []), 5, 'to the next line');
  assert.equal(E.step(p, 5, 1, []), p.indexOf('Foo'), 'over the list\'s markup');
  const n = 'body\\footnote{A note} on', d = '\\newcommand{\\m}{Tin}\n\\begin{document}\nOne\n\\end{document}';
  assert.equal(E.step(n, 4, 1, []), n.indexOf(' on'), 'a note is its mark');
  assert.equal(E.step(n, n.indexOf(' on'), -1, []), 4);
  assert.equal(E.step(n, n.indexOf('note}'), 1, []), n.indexOf('note}') + 1, 'in the note: its text');
  assert.equal(E.step(d, d.indexOf('One'), -1, []), d.indexOf('One'), 'the body\'s first place');
  assert.equal(E.step(d, d.indexOf('\nOne'), -1, []), d.indexOf('\nOne'), 'never into the preamble');
  assert.equal(E.step(d, d.indexOf('One') + 4, 1, []), d.indexOf('One') + 4, 'nor past the document');
});

// Intuition: four steps from `cob|alt works` are `alt` and its space, one by one; a word's end and the next one's start are
// two places. Pins Shift+Right taking the space and a letter at once, so Backspace took a character too many (hunt 2026-12-20).
test('arrows: a word\'s end and the next one\'s start are two places', () => {
  let at = 3;
  for (let i = 0; i < 4; i++) at = E.step('cobalt works', at, 1, []);
  assert.equal('cobalt works'.slice(3, at), 'alt ');
  for (let i = 0; i < 4; i++) at = E.step('cobalt works', at, -1, []);
  assert.equal(at, 3);
});

// Intuition: which move a key asks for, with the modifiers of the system: Ctrl+Home is the document's start, on a Mac
// Cmd+Up is, Cmd+Left a line's. Pins Ctrl+Home doing Home, and the page keys doing nothing (hunt 2026-12-20).
test('caret keys: the move each one asks for', () => {
  const k = (key, m = '', mac = false) => { const r = E.moveOf({ key, ctrlKey: m.includes('c'), altKey: m.includes('a'), metaKey: m.includes('m') }, mac); return r && `${r.by}${r.dir > 0 ? '+' : '-'}`; };
  for (const [key, m, want] of [['ArrowLeft', '', 'char-'], ['ArrowRight', 'c', 'word+'], ['ArrowUp', '', 'row-'], ['Home', '', 'line-'], ['End', 'c', 'doc+'], ['PageDown', '', 'view+'], ['a', '', null], ['Enter', '', null]]) assert.equal(k(key, m), want, `${m} ${key}`);
  for (const [key, m, want] of [['ArrowLeft', 'm', 'line-'], ['ArrowRight', 'a', 'word+'], ['ArrowUp', 'm', 'doc-'], ['ArrowDown', 'm', 'doc+'], ['End', '', 'line+']]) assert.equal(k(key, m, true), want, `Mac ${m} ${key}`);
});

// Intuition: a paste is one piece of text: LaTeX source goes in as it is, prose with its special characters printed (as
// typed prose is). Pins pasted `$x^2$` coming out as `\(x^{2}\)`, typed key by key (hunt 2026-12-20).
test('paste: source as it is, prose escaped, one edit', () => {
  const put = (t, at, clip, to = at) => { const e = E.pasted(t, at, to, clip); if (typeof e === 'string') return e; const why = E.checked(t, e, { source: true }); return why ?? apply(t, e); };
  for (const s of ['$x^2$', '$x^2$ and \\emph{y}', '\\(a_1\\) 50\\% \\& more', '\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}', 'a\n\nb \\textbf{c}', 'x % note\ny \\emph{z}', '\\verb|a_b|']) assert.equal(put('One two.', 3, s), `One${s} two.`, s);
  assert.equal(put('One two.', 3, ' 50% & more_than #1'), 'One 50\\% \\& more\\_than \\#1 two.');
  assert.equal(put('One two.', 3, ' costs $5 and $6'), 'One costs \\$5 and \\$6 two.', 'two prices are no formula');
  assert.equal(put('One two.', 3, 'a\n\nb'), 'Onea\n\nb two.', 'paragraphs of prose stay');
  assert.equal(put('\\section{One}', 12, ' a\n\nb'), '\\section{One a b}', 'a title holds one');
  assert.equal(put('a $x$ b', 4, '^2+\\alpha'), 'a $x^2+\\alpha$ b', 'in math as it is');
  assert.equal(put('\\begin{verbatim}\nx\n\\end{verbatim}', 18, 'a_b %'), '\\begin{verbatim}\nxa_b %\n\\end{verbatim}');
  assert.equal(put('One two.', 4, '$y$', 7), 'One $y$.', 'over a selection: one edit');
  assert.equal(put('a \\foo b', 6, 'xy'), 'a \\foo{}xy b', 'a name before it stays');
  for (const bad of ['\\emph{x', 'x $y', 'a } b \\x', 'x \\emph{y} % end']) assert.equal(typeof put('One two.', 3, bad === 'x $y' ? 'x \\(y' : bad), 'string', `${bad}: refused whole`);
});

// Intuition: select all takes the document's text: from the body's first place to its last, never the preamble or
// `\end{document}`, and a chapter file without them whole. Pins Ctrl+A on the pages doing nothing (hunt 2026-12-20).
test('select all: the body, from its first place to its last', () => {
  const all = (t) => t.slice(...E.bodyEnds(t, []));
  assert.equal(all('\\newcommand{\\m}{Tin}\n\\begin{document}\n\\section{One} two.\n\\end{document}\n'), 'One} two.');
  assert.equal(all('Chapter \\emph{three} here.\n'), 'Chapter \\emph{three} here.');
  assert.equal(all('\\begin{document}\n\\end{document}'), '', 'nothing written: nothing selected');
});

// Intuition: the page starts with its title, written before `\begin{document}`: select all starts there as Ctrl+Shift+Home
// does; a key over it replaces the body whole. Pins Ctrl+A leaving title and author out, and Delete after it refused since
// the selection starts inside `\section{` (tester d11, 2026-12-20).
test('select all: from the title on, and the body goes whole', () => {
  const t = '\\title{Ab Cd}\n\\begin{document}\n\\maketitle\n\\section{One} two.\n\\end{document}\n';
  assert.ok(t.slice(...E.bodyEnds(t, [])).startsWith('Ab Cd}\n'));
  assert.ok(!t.replace('\\maketitle\n', '').slice(...E.bodyEnds(t.replace('\\maketitle\n', ''), [])).includes('Ab'), 'a title the body never sets is not on the pages');
  const [a, b] = E.bodyAll(t);
  assert.equal(t.slice(0, a) + t.slice(b), '\\title{Ab Cd}\n\\begin{document}\n\n\\end{document}\n');
  assert.equal(E.checked(t, [a, b, ''], { all: true }), null);
  assert.equal(typeof E.checked(t, [a, b, ''], {}), 'string', 'any other selection keeps its commands');
  assert.equal(typeof E.checked(t, [a, b - 3, '}'], { all: true }), 'string', 'what goes in stays balanced');
});

// Intuition: `<`, `>` and `|` set ¡, ¿ and — in OT1 (LaTeX's default encoding) and babel-german makes `"` a shorthand
// that eats what follows, so typed and imported text writes their text commands, which every encoding has; plain TeX
// (no such commands) gets `$<$`. Pins `a<b` typeset as `a¡b` and `"about"` as `äbout` (x2 finding 5).
test('typing: < > | " by their text commands, math in plain TeX', () => {
  const PE = self.satexPdfEdit, doc = '\\documentclass{article}\n\\begin{document}\nab\n\\end{document}\n', at = doc.indexOf('ab') + 1;
  for (const [c, now] of [['<', '\\textless{}'], ['>', '\\textgreater{}'], ['|', '\\textbar{}'], ['"', '\\textquotedbl{}']]) assert.equal(PE.typed(doc, at, c)[2], now, c);
  const plain = 'ab\n\\bye\n';
  assert.equal(PE.typed(plain, 1, '<')[2], '$<$');
  assert.equal(PE.typed(plain, 1, '"')[2], '"');
});

// Intuition: a heading keeps its label, what is typed after it is a paragraph, and the preamble takes none. Pins Enter at a heading's end gluing its
// `\label` to the next word, and Enter at the end of `\title{…}` writing text before `\begin{document}`.
test('Enter at the end of a heading or title', () => table([
  ['\\section{T}\\label{a}\nx', 10, 'Enter', '\\section{T}\\label{a}\n\n|\n\nx'],
  ['\\section{T} \\label{a} \\index{t}\nx', 10, 'Enter', '\\section{T} \\label{a} \\index{t}\n\n|\n\nx'],
  // the next line's text stays its own paragraph, a list or the end needs none
  ['\\section{T}\n\\end{document}', 10, 'Enter', '\\section{T}\n\n|\n\\end{document}'],
  ['\\title{T}\n\\begin{document}\n', 8, 'Enter', /preamble/],
  // the caret behind the heading's brace, the label on the next line, a comment between
  ['\\section{T}\\label{a}\nx', 11, 'Enter', '\\section{T}\\label{a}\n\n|\n\nx'],
  ['\\section{T}% c\n\\label{a}\nx', 10, 'Enter', '\\section{T}% c\n\\label{a}\n\n|\n\nx'],
  // a label starts the next paragraph after a blank line: not the heading's
  ['\\section{T}\n\n\\label{a} x', 10, 'Enter', '\\section{T}\n\n|\n\n\\label{a} x'],
  // an item ends behind its label and behind a command around its last word
  ['\\begin{itemize}\n\\item a\\label{i}\n\\end{itemize}', 23, 'Enter', '\\begin{itemize}\n\\item a\\label{i}\n\\item |\n\\end{itemize}'],
  ['\\begin{itemize}\n\\item \\emph{a}\n\\end{itemize}', 29, 'Enter', '\\begin{itemize}\n\\item \\emph{a}\n\\item |\n\\end{itemize}'],
  // a note in an item holds its own paragraphs
  ['\\begin{itemize}\n\\item a\\footnote{b\n}\n\\end{itemize}', 34, 'Enter', '\\begin{itemize}\n\\item a\\footnote{b\n\n|\n}\n\\end{itemize}'],
  // the next item is indented as its line
  ['\\begin{itemize}\n  \\item a', 25, 'Enter', '\\begin{itemize}\n  \\item a\n  \\item |'],
]));

// Intuition: an empty item is a place of its own, a space after its command, wherever the source line ends. Pins
// `\item{}Q` written at the end of a line that holds `\item` alone.
test('typing into an empty item', () => {
  const item = (s, end = '') => `\\begin{itemize}\n\\item${s}\n\\item b\n\\end{itemize}${end}`, at = item('').indexOf('\n\\item b');
  table([['Q', ' Q|'], [' ', ' |'], ['5', ' 5|'], ['%', ' \\%|'], ['$', ' \\(|\\)']].map(([k, want]) => [item(''), at, k, item(want)]));
  // a command that sets text itself keeps its `{}`: a space there would be lost to the reader of the source, and an argument taken
  table([['\\TeX b', 4, 'Q', '\\TeX{}Q| b']]);
});

// Intuition: a letter written with its accent command is one letter to every key: Backspace and Delete take it whole, an
// arrow passes it whole, Ctrl+Backspace takes the word it is in. Pins `caf\'e` + Backspace leaving `caf\'`.
test('accent commands: one letter to every key', () => {
  for (const e of ["\\'e", "\\'{e}", '\\c c', '\\v{c}', '{\\"\\i}', '\\"{\\i}', '\\ss ', '\\o{}', '{\\ae}']) {
    const t = `caf${e}s x`, end = 3 + e.length;
    table([[t, end, 'Backspace', 'caf|s x'], [t, 3, 'Delete', 'caf|s x'], [t, end + 1, 'Ctrl+Backspace', '| x'], [t, 0, 'Ctrl+Delete', '| x'], [t, end, 'z', `caf${e}z|s x`]]);
    assert.equal(E.step(t, 3, 1, []), end, `Right over ${e}`);
    assert.equal(E.step(t, end, -1, []), 3, `Left over ${e}`);
    assert.deepEqual(E.wordAt(t, end), [0, `${E.asRead(`caf${e}`)}s`, end + 1], `the word around ${e}`);
  }
  assert.deepEqual(E.erased('a \\l', 4, true, [2, 4]), [3, 4], 'a name being typed is no letter yet');
  assert.equal(E.asRead('\\emph{\\\'a} \\\\\'b'), '\\emph{á} \\\\\'b', "an argument's braces stay, a row's end is no accent");
});

// Intuition: `\item` ends what stands before it, so each item is a block of its own rows, with its text past the label.
// Pins the text of an item just made drawn into the item above it.
test('block: an item is its own', () => {
  const t = 'Before.\n\\begin{itemize}\n  \\item one\n  \\item[two] three\n four % \\item no\n  \\item\n\\end{itemize}\nAfter', of = (w, k = 1) => { const [a, b, from] = E.block(t, t.indexOf(w) + k); return [t.slice(a, from), t.slice(from, b)]; };
  assert.deepEqual(of('Before'), ['', 'Before.']);
  assert.deepEqual(of('one'), ['  \\item ', 'one']);
  for (const w of ['three', 'four', 'two']) assert.deepEqual(of(w), ['  \\item[two] ', 'three\n four % \\item no'], w);
  assert.deepEqual(of('\n\\end', 0), ['  \\item', ''], 'an empty one');
  assert.deepEqual(of('After'), ['', 'After']);
});

// Intuition: `caf\'e` is one word to the person who typed it, its é one letter. Pins "Not typed here: comes from code
// satex cannot place" for a word written with accent commands.
test('accent commands: the word stands in the source', () => {
  for (const [line, word, spelled] of [['and caf\\\'e au lait', 'café', 'caf\\\'e'], ['Schr\\"odinger and', 'Schrödinger', 'Schr\\"odinger'],
    ['the \\\'{E}cole.', 'École', '\\\'{E}cole'], ['na{\\"\\i}ve', 'naïve', 'na{\\"\\i}ve'], ['gar\\c{c}on', 'garçon', 'gar\\c{c}on'],
    ['die Stra\\ss e.', 'Straße', 'Stra\\ss e'], ['S\\o{}ren', 'Søren', 'S\\o{}ren'], ['{\\AE}ther', 'Æther', '{\\AE}ther']]) {
    const [[a, b]] = E.spans(line, word);
    assert.equal(line.slice(a, b), spelled);
    assert.equal(E.editable(line, a, b, []), null, spelled);
    // the boundary after the last letter is the source word's end, the one before the first its start
    assert.equal(E.readOffset(spelled, [...word].length), spelled.length);
    assert.equal(E.readOffset(spelled, 0), 0);
  }
  assert.equal(E.readOffset('caf\\\'e', 3), 3, 'before the accent command, never inside it');
  assert.deepEqual(E.spans('a\\\\\'quoted\' row', 'quoted'), [[4, 10]]);
});

// Intuition: keys go only where the page shows the source: a place found in another text, none at all, or one outside what a
// page is set from is refused before a caret stands. Pins text written before `\documentclass`.
test('placed: a place is proven in the text as it stands', () => {
  const t = '\\documentclass{beamer}\n\\title{Over}\n\\begin{document}\n\\begin{frame}{Steps}\nFirst\n\\end{frame}\n% \\end{document}\n\\end{document}\nlate\n';
  const why = (at, text = t) => E.placed(t, { at, text }), of = (s) => t.indexOf(s) + s.length;
  for (const s of ['First', 'Steps', 'Over', '% \\end{document}']) assert.equal(why(of(s)), '', s);
  assert.match(why(0), /no page/, 'the start of the file');
  assert.match(why(of('\\title{Over}')), /no page/, 'between the preamble\'s commands');
  assert.match(why(of('late')), /no page/, 'after the end');
  for (const at of [undefined, null, NaN, -1, t.length + 1, 1.5]) assert.match(why(at), /not found/, String(at));
  assert.match(why(of('First'), t.replace('First', 'Fist')), /changed/, 'a map of an older text');
  assert.match(E.placed(t, { at: of('First') }), /changed/, 'no text it was found in');
  assert.equal(E.placed('a chapter', { at: 0, text: 'a chapter' }), '', 'a file without a preamble starts with text');
});
