// The caret's stops on the pages (pdfedit.ts `step`, `slots`, `sideTag`): whole documents walked by the arrow keys.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from './harness.mjs';

/** `doc` with `‸` marks taken out: the text, and where each mark stood. */
const marked = (doc) => {
  const at = [];
  let text = '';
  doc.split('‸').forEach((part, i) => { if (i) at.push(text.length); text += part; });
  return [text, at];
};
/** The stops Left (-1) or Right (1) goes through from `from` to where it stays. */
const walk = (text, from, dir) => {
  const E = self.satexPdfEdit, out = [from];
  for (let n = 0; n <= text.length; n++) {
    const to = E.step(text, out.at(-1), dir, []);
    if (to === out.at(-1)) return out;
    assert.ok((to - out.at(-1)) * dir > 0, `a key goes its way at ${show(text, out.at(-1))}`);
    out.push(to);
  }
  assert.fail('the walk never ends');
};
const show = (text, p) => JSON.stringify(`${text.slice(Math.max(0, p - 12), p)}‸${text.slice(p, p + 12)}`);
/** Right then Left, and Left then Right, come back from every stop of the walk. */
const returns = (text, stops) => {
  const E = self.satexPdfEdit;
  for (const p of stops.slice(1)) assert.equal(E.step(text, E.step(text, p, -1, []), 1, []), p, `Left, Right at ${show(text, p)}`);
  for (const p of stops.slice(0, -1)) assert.equal(E.step(text, E.step(text, p, 1, []), -1, []), p, `Right, Left at ${show(text, p)}`);
};

// Every place a person can type at, each marked: around and inside braces, in empty arguments, formulas, cells and items,
// in title, author, heading and caption, nested.
const DOC = String.raw`\documentclass{article}
\title{‸Ab‸ \textbf{‸}‸ cd‸}
\author{‸A.‸\textbf{‸}‸ Student‸}
\date{‸}
\begin{document}
\maketitle
\section{‸}
\section{‸One‸ \emph{‸two‸}‸}‸
x‸ ‸\textbf{‸}‸ y ‸\textbf{‸\emph{‸}‸}‸ z‸ \(‸\)‸ w‸ $‸ $‸ v‸
\[‸\]
$‸\frac{‸}{‸}‸ a_{‸}^{‸}$‸ u‸ \TeX{‸}‸ t‸
\textbf{‸bold‸}‸ ‸\textit{‸}‸ s‸ \mbox{‸}{‸}‸
\begin{itemize}
  \item‸
  \item ‸b‸ \textbf{‸}
  \item‸
\end{itemize}
\begin{tabular}{ll}
  \hline
  ‸& ‸b‸ \\
  ‸c‸ & ‸\\
  \textbf{‸}‸ & ‸d‸
\end{tabular}
\caption{‸}‸
end‸ \emph{‸deep‸ \textbf{‸}‸}‸ fin‸.
\end{document}
`;

// Intuition: one rule for every command: a stop is beside seen text or in an empty place, so the arrows reach each, in
// order, and a key back undoes a key forth. Pins `\author{A.\textbf{} Student}` whose braces Left and Right never
// entered after a completion (user 2026-12-24).
test('arrows: every place of a document is reached, both ways', () => {
  const [text, want] = marked(DOC), right = walk(text, want[0], 1), left = walk(text, want.at(-1), -1);
  for (const [dir, got] of [['Right', right], ['Left', left]]) for (const p of want) assert.ok(got.includes(p), `${dir} passes ${show(text, p)}`);
  assert.deepEqual([...left].reverse().filter((p) => p >= want[0]), right.filter((p) => p <= want.at(-1)), 'Left is Right backwards');
  returns(text, right);
});

// Intuition: the reported case key by key: from behind the empty `\textbf{}` Left enters it, and on out before it.
test('arrows: into an empty argument and out, both ways', () => {
  const E = self.satexPdfEdit, [text, [before, inside, after]] = marked('\\title{T}\n\\author{A.‸\\textbf{‸}‸ Student}\n\\begin{document}\n\\maketitle\n\\end{document}\n');
  assert.equal(E.step(text, after + 1, -1, []), after);
  assert.equal(E.step(text, after, -1, []), inside);
  assert.equal(E.step(text, inside, -1, []), before);
  assert.equal(E.step(text, before, 1, []), inside);
  assert.equal(E.step(text, inside, 1, []), after);
  assert.deepEqual([before, inside, after].map((p) => E.sideTag(text, p)), ['‸\\textbf{}', '\\textbf{‸}', '\\textbf{}‸']);
});

// Intuition: a note is its mark from outside; inside it the arrows walk its text, empty arguments too.
test('arrows: in a footnote, its empty arguments', () => {
  const [text, at] = marked('\\begin{document}\nk‸ \\footnote{‸see‸ \\emph{‸}‸}‸ m\n\\end{document}\n');
  const [mark, a, b, inner, c, after] = at;
  assert.equal(self.satexPdfEdit.step(text, mark, 1, []), mark + 1);
  assert.equal(self.satexPdfEdit.step(text, mark + 1, 1, []), after, 'over the note whole');
  const got = walk(text, a, 1);
  for (const p of [a, b, inner, c]) assert.ok(got.includes(p), show(text, p));
  returns(text, got.filter((p) => p < after));
});

// Intuition: stops that the page draws at one point carry different tags, so one sees which side of a brace one is on.
test('arrows: the side of a brace is told apart', () => {
  const E = self.satexPdfEdit, [text, stops] = marked('\\begin{document}\nx ‸\\textbf{‸\\emph{‸b‸}‸}‸ $‸ $ y\n\\end{document}\n');
  const tags = stops.map((p) => E.sideTag(text, p));
  assert.equal(new Set(tags).size, tags.length, tags.join(' '));
  assert.ok(tags.every((t) => t.includes('‸')), tags.join(' '));
  assert.equal(E.sideTag('a b', 2), '', 'plain text needs none');
  assert.equal(E.sideTag('50\\{ a', 4), '', 'an escaped brace is text');
});

// Intuition: Backspace and Delete stop in an empty place beside them before they take it.
test('Backspace and Delete stop in an empty place, then take it', () => {
  const E = self.satexPdfEdit;
  for (const doc of ['a \\textbf{‸}‸ b', 'a \\(‸\\)‸ b', 'a \\frac{}{‸}‸ b']) {
    const [text, [inside, behind]] = marked(doc);
    assert.deepEqual(E.erased(text, behind, true), [inside, inside], doc);
  }
  const [text, [before, inside]] = marked('a ‸\\textbf{‸} b');
  assert.deepEqual(E.erased(text, before, false), [inside, inside]);
  const [a, b] = E.erased(text, inside, true);
  assert.equal(text.slice(0, a) + text.slice(b), 'a  b', 'in it: the call goes whole');
});

// Intuition: End goes behind an empty argument that ends the line, Home before one that begins it.
test('Home and End go past empty arguments at the line\'s ends', () => {
  const E = self.satexPdfEdit, [text, [start, first, last, end]] = marked('‸\\textbf{} ‸word‸ \\textbf{}‸\n');
  assert.equal(E.lineSlot(text, last, 1, []), end);
  assert.equal(E.lineSlot(text, first, -1, []), start);
  assert.equal(E.lineSlot(text, first, 1, []), first, 'a word stands behind: stay');
});

// Intuition: the same two laws over every example document of the site.
test('arrows: the examples walk the same both ways', () => {
  const dir = new URL('../examples/', import.meta.url), E = self.satexPdfEdit;
  for (const f of readdirSync(dir).filter((f) => f.endsWith('.tex'))) {
    const text = readFileSync(new URL(f, dir), 'utf8'), [lo] = E.bodyEnds(text, []), stops = walk(text, E.step(text, lo, 1, []), 1);
    assert.deepEqual(walk(text, stops.at(-1), -1).reverse().filter((p) => p >= stops[0]), stops, f);
  }
});
