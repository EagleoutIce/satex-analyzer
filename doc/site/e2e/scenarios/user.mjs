import { FIGURE } from './sources.mjs';
import { readFileSync } from 'node:fs';

const REFS = String.raw`\documentclass{article}
\usepackage{hyperref}
\begin{document}
\section{Introduction}\label{sec:intro}
Some text.
\section{Methodology}\label{sec:method}
\begin{equation}\label{eq:loss} x = 1 \end{equation}
\section{Conclusion}
See \autoref{sec:intro} for motivation and \autoref{sec:method} for
the method.
\end{document}
`;
// The caret and the selection moved by keys (hunt 2026-12-20): a key goes where a click would put the caret, but never acts.
const KEYS = `\\documentclass{article}
\\newcommand{\\model}{TinyNet}
\\begin{document}
\\tableofcontents
\\section{Harbour notes}
The harbour lights flicker over cobalt works water while ferries leave the pier at dusk. Each ferry carries mail, bread and a few sleepy passengers toward the farther shore.

\\model{} answers with \\textbf{bold letters} and gentle words.

Second part costing much less.
\\newpage
${Array.from({ length: 9 }, (_, i) => `Paragraph ${i} talks about stones and rivers while the lantern burns above the quiet market, and nobody counts the hours that pass between supper and sleep in number ${i}.`).join('\n\n')}
\\end{document}
`;
const shift = (key, n = 1) => Array.from({ length: n }, () => ({ chord: key, mods: 8 })), K = { kind: 'user', pdf: true, source: KEYS, word: { word: 'cobalt' } };
// User journeys (kinds/user.mjs): bugs a person hits in the first minutes, each reduced to its few actions.
const PAPER = String.raw`\documentclass{article}
\usepackage{amsmath}
\title{A Short Note}
\author{A. Person}
\begin{document}
\maketitle
\section{Introduction}\label{sec:intro}
We study sums of integers here, which matters.
Hello, world of numbers.
\section{Method}
As shown in Section~\ref{sec:intro}, see~\cite{knuth}.
Some plain words to make bold later.
\begin{thebibliography}{9}
\bibitem{knuth} D. Knuth. The TeXbook.
\end{thebibliography}
\end{document}
`;
// the PDF bar's Insert menu, opened by a click, and one of its rows by its group and label
const INSERT = { click: { sel: '#play-pdf .ins-open' } };
const GROUP = { 'Inline math': 'Math', 'Display math': 'Math', Aligned: 'Math', Equation: 'Math', 'Aligned equations': 'Math', 'Figure with a drawing': 'Floats',
  Table: 'Floats', 'Bulleted list': 'Lists', 'Numbered list': 'Lists', 'Section heading': 'Structure', Footnote: 'Structure', Citation: 'References',
  Reference: 'References', 'TikZ picture': 'Pictures', 'Forest tree': 'Pictures' };
const row = (label) => ({ menu: [GROUP[label], label] });
const TINY = '\\documentclass{article}\n\\begin{document}\nHi there.\n\\end{document}\n';

/** A title written in the preamble, a heading, two paragraphs: the document's first and last place are in other rows than its text's. */
const ENDS = '\\documentclass{article}\n\\title{Ttone Tttwo}\n\\author{Aaone Aatwo}\n\\date{}\n\\begin{document}\n\\maketitle\n\\section{Heading words}\nAlpha beta gamma words.\n\nSecond paragraph\n\\end{document}\n';
/** The reported title page: an empty `\\textbf{}` in the author, which no page word stands for. */
const AUTHOR = '\\documentclass{article}\n\\title{Reading Words}\n\\author{A.\\textbf{} Student}\n\\date{}\n\\begin{document}\n\\maketitle\nSome words here.\n\\end{document}\n';
const PAGE = { kind: 'user', pdf: true, settle: true, word: { word: 'words' } };
/** 30 short pages, a word of its own on each (`zebra17` on page 17). */
const LONG = `\\documentclass{article}\n\\begin{document}\n${Array.from({ length: 30 }, (_, i) => `This opens part ${i + 1} of the text.\n\nHere stands zebra${i + 1} among words.\n\\newpage`).join('\n')}\n\\end{document}\n`;
export default [
  { kind: 'user', name: 'u-root-from-scratch', do: [{ editor: '' , before: true }, { chord: 'a' }, { key: 'Backspace' }, { settle: true }, { paste: TINY }, { settle: true }],
    expect: [{ noFinding: /unreachable-file/ }],
    steps: 'hello.tex; Ctrl+A, Backspace, the checks run on the empty root; paste a whole document: the root is flagged "No root document reads this file" (unreachable-file) and stays so' },
  { kind: 'user', name: 'u-sum-sub-errors', do: [{ editor: '\\greet{world}' }, { type: '\nSum: \\(\\sum_ \\)' }, { settle: true }, { build: true }],
    expect: [{ buildErrorsCovered: true }],
    steps: 'hello.tex; type a line `Sum: \\(\\sum_ \\)` after \\greet{world}; Compile: pdfTeX says Missing { inserted / Missing } inserted on that line, Findings has nothing there' },
  { kind: 'user', name: 'u-table-add-col-while-editing', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, INSERT, { wait: 300 }, row('Table'), { wait: 2500 },
      { type: 'Item' }, { key: 'Tab' }, { type: 'Cost' },
      { do: { press: { sel: 'dialog.sd-dialog[open] .sd-ins', title: 'column at the end' } } }, { do: { press: { sel: 'dialog.sd-dialog[open] footer .sd-primary' } } }, { wait: 1000 }],
    expect: [{ has: /\\begin\{tabular\}\{lll\}\n\s*Item & Cost/ }],
    steps: 'a paper, built; click after "numbers." in the PDF, Insert ▸ Table; type Item, Tab, Cost in the grid; click + (a column at the end): NotFoundError replaceChildren … moved in a blur event handler' },
  // G9 (hunt 2026-12-21): Escape is back one level, never a discard unasked
  { kind: 'user', name: 'u-table-escape-keeps-edits', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, INSERT, { wait: 300 }, row('Table'), { wait: 2500 }, { type: 'Item' }, { key: 'Tab' }, { wait: 300 },
      { key: 'Escape' }, { wait: 300 }, { js: "(window.g9 = String(!!document.querySelector('dialog.sd-dialog[open] .sd-discard')))" },
      { key: 'Escape' }, { wait: 300 }, { js: "(window.g9 += ',' + !!document.querySelector('dialog.sd-dialog[open]') + ',' + !!document.querySelector('.sd-discard'))" },
      { do: { press: { sel: 'dialog.sd-dialog[open] footer .sd-primary' } } }, { wait: 1000 }],
    expect: [{ js: /^true,true,false$/ }, { has: /\n\s*Item & / }],
    steps: 'a paper, built; Insert ▸ Table, type Item, Tab; Escape: the unsaved bar asks; Escape again: the bar goes, the dialog and its edit stay (one Escape discarded them); Apply writes Item' },
  { kind: 'user', name: 'u-paren-autoclose', do: [{ editor: '\\greet{world}' }, { type: ' \\(x\\)' }, { wait: 500 }],
    expect: [{ has: /\\greet\{world\} \\\(x\\\)\n/ }],
    steps: 'hello.tex; type ` \\(x\\)` after \\greet{world} in the editor: the editor closes the `(` of `\\(` with `)`, the text becomes `\\(x\\))` (completion Enter on `\\(\\alp` gives `\\(\\alpha)`)' },
  { kind: 'user', name: 'u-begin-end-typed', do: [{ editor: '\\greet{world}' }, { type: '\n\\begin{center}\nmid\n\\end{center}' }, { wait: 600 }],
    expect: [{ once: '\\end{center}' }, { has: /mid\n\\end\{center\}(?!\})/ }],
    steps: 'hello.tex; after \\greet{world} type \\begin{center}, Enter, mid, Enter, \\end{center} as one writes it: the editor\'s own \\end{center} stays besides the typed one, the file ends with a stray \\end{center} after \\end{document}' },
  { kind: 'user', name: 'u-pdf-dblclick-word', pdf: true, source: PAPER, word: { word: 'bold' },
    do: [{ pdf: 'bold', at: 'mid', clicks: 2 }, { wait: 400 }],
    expect: [{ selected: 'bold' }],
    steps: 'a paper, built, Type mode; double-click the word "bold" on the page: no word is selected (the caret sits inside it), so Ctrl+B or typing has nothing to act on' },
  { kind: 'user', name: 'u-tikz-drag-node-text', pdf: true, source: readFileSync(new URL('../fixtures/drawing.tex', import.meta.url), 'utf8'), word: { word: 'findings' },
    do: [{ drag: 'findings', dx: 48, dy: 36 }, { wait: 1500 }],
    expect: [{ not: /\\node\[box, hot, right=of run\] \(out\) \{findings\};/ }],
    steps: 'fixtures/drawing.tex, built, Type mode on (the default); press on the node text "findings" and drag it 48 px right, 36 down: nothing moves, no ghost, no selection, the source is unchanged' },
  { kind: 'user', name: 'u-tilde-typeset', do: [{ ts: 'world!' }, { type: ' see~\\ref{x}' }, { wait: 800 }],
    expect: [{ has: /see~\\ref\{x\}/ }],
    steps: 'hello.tex; Typeset view, Type on; click after "world!" and type ` see~\\ref{x}` as a LaTeX user writes a tie: the source gets `see\\textasciitilde{}\\ref{x}` (the command passes through, the tie is escaped)' },
  { kind: 'user', name: 'u-tilde-pdf', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, { type: ' See~\\ref{sec:intro}.' }, { wait: 1000 }],
    expect: [{ has: /numbers\. See~\\ref\{sec:intro\}\./ }],
    steps: 'a paper, built, PDF Type mode; click after "numbers." and type ` See~\\ref{sec:intro}.`: the tie must stay a tie' },
  { kind: 'user', name: 'u-pdf-undo-burst', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, { type: ' More text' }, { wait: 800 }, { chord: 'z' }, { wait: 800 }],
    expect: [{ has: /numbers\.\n\\section\{Method\}/ }, { caretSync: true }],
    steps: 'a paper, built, PDF Type mode; click after "numbers.", type " More text", Ctrl+Z once: the typed run is gone, the carets agree' },
  { kind: 'user', name: 'u-pdf-paste-specials', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, { paste: ' Costs 50% & more_than #1.' }, { wait: 1000 }],
    expect: [{ has: /numbers\. Costs 50\\% \\& more\\_than \\#1\./ }, { built: true }],
    steps: 'a paper, built, PDF Type mode; click after "numbers.", paste ` Costs 50% & more_than #1.`: each special escaped once, the document builds' },
  { kind: 'user', name: 'u-pdf-backspace-after-ref', pdf: true, source: PAPER, word: { word: 'see' },
    do: [{ pdf: 'see', at: 'start' }, { key: 'Backspace' }, { key: 'Backspace' }, { key: 'Backspace' }, { wait: 1200 }],
    expect: [{ built: true }, { caretSync: true }],
    steps: 'a paper, built, PDF Type mode; click before "see" (after `Section~\\ref{sec:intro}, `) and press Backspace three times (the space, the comma, then into the \\ref output): the source must still build, the carets agree' },
  // completion as a person types it in the editor (user 2026-11-21): `\\usepa` Enter writes the braces with the caret
  // in them, as `\\textbf` gets its own; `\\textb` lists what the document loads first (`\\textbf`), never a name only an
  // unloaded package (drm) defines
  { kind: 'user', name: 'u-usepackage-braces', source: PAPER, do: [{ text: PAPER }, { wait: 400 }, { editor: 'numbers.' }, { type: ' \\usepa' }, { wait: 1200 }, { key: 'Enter' }, { type: 'xcolor' }, { wait: 600 }],
    expect: [{ has: /numbers\. \\usepackage\{xcolor\}/ }],
    steps: 'a paper; after "numbers." type \\usepa, Enter, xcolor (as userrun j5: the text set anew, a run going): \\usepackage{xcolor} (it wrote \\usepackage without braces)' },
  { kind: 'user', name: 'u-textb-first', source: PAPER, do: [{ text: PAPER }, { wait: 400 }, { editor: 'numbers.' }, { type: ' \\textb' }, { wait: 1200 }],
    expect: [{ first: { sel: '.cm-tooltip-autocomplete li .cm-completionLabel' }, want: 'textbf' }],
    steps: 'a paper; after "numbers." type \\textb: the list starts with textbf (it started with drm\'s textb)' },
  // user 2026-11-22: a `\\` typed on the page first listed useless names, `\\textbf` only ~1200 ms later (the server's
  // answer): the first list the page shows is the one it keeps, its first item where the server puts it
  { kind: 'user', name: 'u-pdf-backslash-first', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, { type: ' \\' }, { watch: { sel: '.type-complete li code' }, ms: 2500 }],
    expect: [{ firstSeen: '\\section*[⟨options⟩]{⟨key⟩}' }],
    steps: 'a paper, built, PDF Type mode; click after "numbers.", type ` \\`: the list opens with what the paper uses most (\\section) and keeps it' },
  { kind: 'user', name: 'u-pdf-par-backslash-first', pdf: true, word: { word: 'world!' },
    do: [{ pdf: 'world!' }, { key: 'Enter' }, { type: '\\' }, { watch: { sel: '.type-complete li code' }, ms: 6000 }],
    expect: [{ firstSeen: '\\greet{⟨arg⟩}' }],
    steps: 'hello.tex, built, PDF Type mode; click after "world!", Enter (a new paragraph, a run starts), `\\`: the list opens with \\textbf first and keeps it (user screenshot 2026-11-22)' },
  // testers a3 and d11 2026-12-20: keys that did nothing or went to the wrong place on the pages
  { kind: 'user', name: 'u-pdf-backspace-group', pdf: true, settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n', word: { word: 'words' },
    do: [{ pdf: 'words' }, { type: ' \\textbf{xy}', delay: 90 }, { wait: 400 }, ...Array.from({ length: 4 }, () => ({ key: 'Backspace' }))],
    expect: [{ has: /Some plain words stand here alone\./ }],
    steps: 'click after "words", type ` \\textbf{xy}`, four Backspaces: y, x, the command, the space (every press was refused, the text stayed)' },
  { kind: 'user', name: 'u-pdf-dialog-back', pdf: true, settle: true, source: ENDS, word: { word: 'beta' },
    do: [{ pdf: 'beta' }, { click: { sel: '#cfg-open' } }, { until: { open: '#play-config' }, ms: 5000 }, { key: 'Escape' }, { wait: 300 }, { type: 'Q' }],
    expect: [{ has: /Alpha betaQ gamma/ }],
    steps: 'click after "beta", open the settings, Escape, type Q: it goes in at the caret (the focus stayed on the button, the letter was lost)' },
  { kind: 'user', name: 'u-pdf-doc-ends', pdf: true, settle: true, source: ENDS, word: { word: 'beta' },
    do: [{ pdf: 'paragraph', at: 'mid' }, { chord: 'End' }, { type: 'Q' }, { pdf: 'Tttwo', at: 'mid' }, { chord: 'Home' }, { type: 'Z' }],
    expect: [{ has: /Second paragraphQ\n/ }, { has: /\\title\{ZTtone/ }],
    steps: 'click in the last row, Ctrl+End, type Q; click in the title, Ctrl+Home, type Z: the document\'s last and first place (from its own last or first row nothing happened)' },
  { kind: 'user', name: 'u-pdf-select-all-replace', pdf: true, settle: true, source: ENDS, word: { word: 'beta' },
    do: [{ pdf: 'beta', at: 'mid' }, { chord: 'a' }, { key: 'Delete' }, { type: 'Fresh start' }],
    expect: [{ has: /\\title\{Ttone Tttwo\}[^]*\\begin\{document\}\s*Fresh start\s*\\end\{document\}/ }],
    steps: 'title, heading, two paragraphs; Ctrl+A, Delete, type: the body is replaced (Delete was refused: the selection began inside the heading\'s braces)' },
  ...[['frametitle', '\\frame{\\frametitle{Ffone Fftwo}', '}']].map(([n, open, close]) => ({
    kind: 'user', name: `u-pdf-slide-title-${n}`, pdf: true, settle: true, source: `\\documentclass{beamer}\n\\begin{document}\n${open}\nmmmone mmmtwo mmmthree\n\nfinally\n${close}\n\\end{document}\n`, word: { word: 'mmmtwo' },
    do: [{ pdf: 'Fftwo', at: 'mid' }, { chord: 'Home', mods: 0 }, { type: 'Q' }, { pdf: 'mmmtwo', at: 'mid' }, { chord: 'ArrowUp', mods: 0 }, { type: 'Z' }, { pdf: 'Fftwo', at: 'mid' }, { chord: 'ArrowDown', mods: 0 }, { type: 'K' }],
    expect: [{ has: /\{Q/ }, { has: /\{[^}]*Z[^}]*\}\nmmm/ }, { has: /\n[^\n{]*K[^\n]*\n\nfinally/ }],
    steps: 'a slide: Home in its title, Up from the first row of text, Down from the title: each on the row the page shows there (the title was taken for a running head)' })),
  // tester b8 2026-12-20: a click on a late page of a long document placed no caret. Its page is drawn as it scrolls in: the
  // image replaced between press and release took the browser's click with it, and the keys went nowhere
  { kind: 'user', name: 'u-pdf-long-late-click', pdf: true, source: LONG, settle: true, word: { word: 'zebra1' },
    do: [{ pdf: 'zebra28', page: 28 }, { type: ' quokka' }, { pdf: 'zebra14', page: 14 }, { type: ' wombat' }],
    expect: [{ has: /zebra28 quokka/ }, { has: /zebra14 wombat/ }],
    steps: 'a 30-page document, built, PDF Type mode; click a word on page 28, type, the same on page 14: each lands there' },
  { kind: 'user', name: 'u-pdf-long-click-swap', pdf: true, source: LONG, settle: true, word: { word: 'zebra1' },
    do: [{ editor: 'opens part 25' }, { type: ' dingo', delay: 20 }, { hold: 'zebra25', page: 25 }, { type: ' quokka' }],
    expect: [{ has: /zebra25 quokka/ }],
    steps: 'the same; a word typed on page 25 in the editor, the mouse held on that page while the build replaces its image, then released: the caret comes as for any click' },
  { kind: 'user', name: 'u-pdf-par-textb-first', pdf: true, word: { word: 'world!' },
    do: [{ pdf: 'world!' }, { key: 'Enter' }, { type: '\\t', delay: 120 }, { watch: { sel: '.type-complete li code' }, ms: 4000 }],
    expect: [{ firstSeen: /^\\textbf\{/ }],
    steps: 'hello.tex, built, PDF Type mode; click after "world!", Enter, `\\t` at a hand\'s pace: \\textbf first from the list\'s first draw' },
  // user 2026-11-22: the page's hover is flaky while builds land. A guard (not reproduced red here; the pages' own swap
  // on landing is typeswap's): under the resting pointer the same tint after a landing, its note open throughout
  { kind: 'user', name: 'u-pdf-hover-stays', pdf: true, source: '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\nSo \\greet{world} and more words here.\n\\end{document}\n', word: { word: 'world!' },
    do: [{ hover: { sel: '#play-pdf .pdf-orig-macro' } }, { wait: 900 },
      { js: `(() => { const el = document.querySelector('#play-pdf .pdf-orig-macro'), r = el.getBoundingClientRect(), n = self.satexTip.note.el;
        self.__hov = { x: r.left + r.width * 0.6, y: r.top + r.height / 2, flips: [], title: el.dataset.title ?? el.title };
        new MutationObserver(() => self.__hov.flips.push(n.hidden)).observe(n, { attributes: true, attributeFilter: ['hidden'] }); return !n.hidden; })()` },
      { do: { mark: 'builds' } }, { text: '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\nSo, \\greet{world} and more words here.\n\\end{document}\n' }, { until: 'newBuild', ms: 60000 }, { wait: 1500 },
      { js: `(() => { const h = self.__hov, under = document.elementFromPoint(h.x, h.y)?.closest('.pdf-orig-macro'), n = self.satexTip.note.el;
        return JSON.stringify({ under: (under?.dataset.title ?? under?.title) === h.title, open: !n.hidden, closed: h.flips.filter(Boolean).length }); })()` }],
    expect: [{ js: /^\{"under":true,"open":true,"closed":0\}$/ }],
    steps: 'a sentence with \\greet{world}, built; rest the pointer on the tint of "Hello, world!" until its note shows; the text gains a comma before the call, the build lands: under the resting pointer the same tint, its note open throughout' },
  ...['TikZ picture', 'Figure with a drawing'].map((r) => ({ kind: 'user', name: `m-lat-${r.length}`, pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, INSERT, { wait: 300 }, { js: `(() => { const b = satexHealth().text, t0 = performance.now(); self.__lat = { w: -1, p: -1 }; const id = setInterval(() => { const t = satexHealth().text; if (t !== b && self.__lat.w < 0) self.__lat.w = Math.round(performance.now() - t0); if (/usepackage\\{tikz\\}/.test(t)) { self.__lat.p = Math.round(performance.now() - t0); clearInterval(id); } }, 10); return 1; })()` }, row(r), { wait: 15000 }, { js: 'JSON.stringify(self.__lat)' }],
    expect: [{ js: /^NEVER$/ }] })),
  // every row of the PDF bar's Insert menu at a caret in prose: what it writes must build (packages loaded with it)
  ...['Inline math', 'Display math', 'Aligned', 'Figure with a drawing', 'Bulleted list', 'Numbered list', 'Equation', 'Aligned equations', 'Section heading', 'Footnote', 'Citation', 'Reference', 'TikZ picture', 'Forest tree'].map((label) => ({ entry: row(label), label })).map(({ entry, label: row }) => ({
    kind: 'user', name: `u-insert-${row.toLowerCase().replace(/\W+/g, '-')}`, pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, INSERT, { wait: 300 }, entry, { wait: 2500 }, { do: { close: 'dialog[open]' } }, { wait: 500 }],
    expect: [{ changed: true }, { built: true }],
    steps: `a paper, built, PDF Type mode; click after "numbers.", the PDF bar's Insert, ${GROUP[row]} ▸ ${row}, close what opens: it wrote, and the document builds with pdfTeX` })),
  // ui2's finding (shots/u-insert-aligned-written.png): right after Insert ▸ Aligned the echo drew "numbers. align*"
  // over the row: an environment's name is a key, never set; a block begun in the typed text is no text of the row
  { kind: 'user', name: 'u-insert-aligned-echo', pdf: true, source: PAPER, word: { word: 'numbers.' },
    do: [{ pdf: 'numbers.' }, INSERT, { wait: 300 }, row('Aligned'), { wait: 700 }, { shot: 'echo' }],
    expect: [{ changed: true }, { echoNot: /align/ }],
    steps: 'a paper, built, PDF Type mode; click after "numbers.", Insert, Math ▸ Aligned: no echo spells "align*" before the build lands' },
  // a color over a word inside \textit from the page's menu: xcolor loaded, the word wrapped, the build clean (user 2026-11-22)
  { kind: 'user', name: 'u-pdf-color-in-textit', pdf: true, source: '\\documentclass{article}\n\\begin{document}\n\\textit{In the end everything we} do has its benefits.\n\\end{document}\n', word: { word: 'everything' },
    do: [{ select: 'end' }, { click: { word: 'end' }, right: true }, { wait: 300 }, { menu: ['Color', 'olive'] }, { wait: 1500 }, { build: true }],
    expect: [{ has: /\\usepackage\{xcolor\}/ }, { has: /\\textit\{In the \\textcolor\{olive\}\{end\} everything we\}/ }, { built: true }],
    steps: 'a line in \\textit, built, PDF Type mode; drag over "end", right-click, Color ▸ olive: xcolor loaded, \\textcolor{olive}{end} inside \\textit, builds' },
  // Ctrl+M on the page: an inline formula begun at the caret, x typed in it, Right leaves it, y typed after (user 2026-11-22)
  { kind: 'user', name: 'u-pdf-ctrl-m-then-right', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words here.\n\\end{document}\n', word: { word: 'plain' },
    do: [{ pdf: 'plain', at: 'end' }, { chord: 'm' }, { wait: 600 }, { type: 'x' }, { wait: 600 }, { key: 'ArrowRight' }, { type: 'y' }, { wait: 800 }],
    expect: [{ has: /plain\\\(x\\\)y words/ }],
    steps: 'click after "plain", Ctrl+M, type x, Right, type y: plain\\(x\\)y' },
  // Ctrl+Right and Ctrl+Left step by words as an editor does: word ends and starts, across the line, over \textbf{ and a key (user 2026-11-22)
  ...[['right', [{ pdf: 'plain', at: 'end' }, ...Array(3).fill({ key: 'Ctrl+ArrowRight' })], /Next \\textbf\{boldX\} see/],
    ['left', [{ pdf: 'once', at: 'start' }, ...Array(2).fill({ key: 'Ctrl+ArrowLeft' })], /\\textbf\{Xbold\} see/]].map(([dir, keys, want]) => ({
    kind: 'user', name: `u-pdf-ctrl-${dir}-words`, pdf: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words.\nNext \\textbf{bold} see \\ref{sec:a} once more.\n\\end{document}\n', word: { word: 'plain' },
    do: [...keys, { wait: 300 }, { type: 'X' }, { wait: 800 }], expect: [{ has: want }, { caretSync: true }],
    steps: dir === 'right' ? 'click after "plain", Ctrl+Right three times (words, Next, bold), type X: \\textbf{boldX} (was: three characters on)'
      : 'click before "once", Ctrl+Left twice (over the key to see, then bold), type X: \\textbf{Xbold}' })),
  // a finding marked on the page offers its fix: on hover in its card, on right-click in the menu; one click applies it, the
  // finding goes (user 2026-11-22, Screenshot_20261122_173544: the menu had only Work on / Insert / Show in source)
  ...[['hover', [{ hover: { sel: '.pdf-finding[data-f]' } }, { until: { sel: '.tip-card button.apply', visible: true }, ms: 5000 }, { shot: 'card' }, { click: { sel: '.tip-card button.apply' } }]],
    ['menu', [{ click: { sel: '.pdf-finding[data-f]' }, right: true }, { until: { sel: '.pa-menu [role=menuitem]', starts: 'Fix:' }, ms: 5000 }, { shot: 'menu' }, { click: { sel: '.pa-menu [role=menuitem]', starts: 'Fix:' } }]]].map(([how, steps]) => ({
    kind: 'user', name: `u-pdf-finding-fix-${how}`, pdf: true, settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome people find... it weird.\n\\end{document}\n', word: { word: 'weird.' },
    do: [{ js: `(() => { const i = document.querySelector('#pdf-layer-list input[data-layer=findings]'); if (i && !i.checked) i.click(); return !!i; })()` }, { settle: true },
      { until: { sel: '.pdf-finding[data-f]' }, ms: 30000 }, ...steps, { wait: 500 }, { settle: true }, { until: { none: { sel: '.pdf-finding[data-f]' } }, ms: 30000 }],
    expect: [{ has: /find\\dots/ }, { noFinding: /ellipsis/ }],
    steps: `"find..." with the findings layer on; ${how === 'hover' ? 'hover its mark: the card offers the fix' : 'right-click its mark: the menu lists "Fix: …"'}; one click: \\dots written, the mark and the finding gone (was: no fix on the page)` })),
  // a footnote in Type mode (user 2026-11-22 18:54): Enter at its end is a paragraph inside the note (LaTeX reads its
  // argument \long), and a click below the note puts the caret at the note's end; both kept "Generally" out of the body
  ...[['enter', [{ pdf: 'chicken!!', at: 'end' }, { key: 'Enter' }], /\\footnote\{Foobar chicken!!\n\nGenerally\}/],
    ['below', [{ click: { word: 'chicken!!', dy: 14, scroll: true } }, { wait: 400 }, { type: ' ' }], /\\footnote\{Foobar chicken!! Generally\}/]].map(([how, steps, want]) => ({
    kind: 'user', name: `u-pdf-footnote-${how}`, pdf: true, settle: true, source: '\\documentclass{article}\n\\begin{document}\nThere is merit to this, you know?\\footnote{Foobar chicken!!}\n\n\\end{document}\n', word: { word: 'chicken!!' },
    do: [...steps, { type: 'Generally' }, { wait: 800 }, { build: true }], expect: [{ has: want }, { built: true }],
    steps: how === 'enter' ? 'click the end of "chicken!!" in the footnote, Enter, type Generally: a paragraph inside \\footnote{…}, the build clean (was: a body paragraph after the note)'
      : 'click the empty page below the footnote, type " Generally": the note\'s end (was: a body paragraph after \\footnote{…})' })),
  // inline math in Type mode (user 2026-11-22 20:37): Left after `^{}` goes into the empty slot; Enter at the formula's
  // end steps out past its closer, never a line break inside the formula
  { kind: 'user', name: 'u-pdf-math-slot-left', pdf: true, settle: true, source: '\\documentclass{article}\n\\begin{document}\nIn the magical mist of the future.\n\\end{document}\n', word: { word: 'future.' },
    do: [{ pdf: 'future.', at: 'end' }, { type: ' ' }, { chord: 'm' }, { wait: 600 }, { type: '\\sum_{42}^{}' }, { wait: 600 }, { key: 'ArrowLeft' }, { type: 'n' }, { wait: 800 }],
    expect: [{ has: /\\sum_\{42\}\^\{n\}/ }],
    steps: 'click after "future.", Ctrl+M, type \\sum_{42}^{}, Left once, type n: ^{n} (was: Left skipped the slot)' },
  { kind: 'user', name: 'u-pdf-math-enter-one-line', pdf: true, settle: true, source: '\\documentclass{article}\n\\begin{document}\nIn the magical mist of the future.\n\\end{document}\n', word: { word: 'future.' },
    do: [{ pdf: 'future.', at: 'end' }, { type: ' ' }, { chord: 'm' }, { wait: 600 }, { type: 'a+b' }, { key: 'ArrowLeft' }, { key: 'Enter' }, { wait: 400 }, { key: 'ArrowRight' }, { key: 'Enter' }, { type: ' y' }, { wait: 800 }],
    expect: [{ has: /future\. \\\(a\+b\\\) y/ }, { not: /\\\([^)]*\n/ }],
    steps: 'click after "future.", Ctrl+M, type a+b, Left, Enter (inside: nothing), Right, Enter (at the end: out past \\)), " y": the formula on one line (was: a line break inside it)' },
  // the PDF's reference picker (user 2026-11-22 20:40): a click on the plain word after a reference is a caret, never the
  // picker; the picker's rows say what each label is and where (the run's aux: kind, number, section, page)
  ...[['plain-word', [{ pdf: 'motivation', at: 'end' }, { wait: 500 }, { until: { none: { sel: '.ref-pick' } }, ms: 1000 }, { type: 'X' }, { wait: 600 }], [{ has: /for motivationX and/ }]],
    ['where', [{ hover: { word: 'section', scroll: true } }, { wait: 400 }, { click: { sel: '.pdf-refpick' } }, { until: { sel: '.ref-pick li', text: 'Section 1 · Introduction · p. 1' }, ms: 8000 }, { shot: 'picker' }], [{ not: /X/ }]]].map(([how, steps, expect]) => ({
    kind: 'user', name: `u-pdf-ref-${how}`, pdf: true, settle: true, source: REFS, word: { word: 'motivation' }, do: [{ build: true }, ...steps], expect,
    steps: how === 'plain-word' ? 'a paper with \\autoref; click the end of "motivation" after "See section 1 for": a caret, X typed there (was: the reference picker)'
      : 'click the printed "section" of \\autoref{sec:intro}: the picker lists sec:intro as "Section 1 · Introduction · p. 1" (was: bare keys)' })),
  { kind: 'user', name: 'u-pdf-ctrl-b-then-right', pdf: true, source: PAPER, word: { word: 'bold' },
    do: [{ select: 'bold' }, { chord: 'b' }, { wait: 800 }, { key: 'ArrowRight' }, { type: 'X' }, { wait: 800 }],
    expect: [{ has: /make \\textbf\{bold\}X later/ }],
    steps: 'a paper, built, PDF Type mode; drag over "bold", Ctrl+B, Right arrow, type X: \\textbf{bold}X (the reported Ctrl+B and Right-arrow-out-of-\\textbf bugs)' },
  ...[['thesis.tex', '\\printindex'], ['slides.tex', '\\end{document}']].map(([ex, at]) => ({
    kind: 'user', name: `u-edit-latency-${ex.replace('.tex', '')}`, example: ex,
    do: [{ editor: at, before: true }, { type: 'x' }, { findingsWithin: 2000 }],
    steps: `${ex}, its first check done; type one letter before ${at}: the findings for the edit take longer than 2 s (j10 sweep: slides 4.0 s, j13: 3-5 s, status says slides.tex:1695; thesis 1.2-12.7 s; every other example ≤ 0.4 s)` })),
  { kind: 'user', name: 'u-par-in-math-covered', source: '\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nText.\n\\begin{equation}\n  \n\\end{equation}\n\\begin{align*}\n\n\\end{align*}\n\\end{document}\n',
    do: [{ settle: true }, { build: true }],
    expect: [{ buildErrorsCovered: true }],
    steps: 'hello.tex as an empty equation and align* with a blank line inside (what Insert ▸ Equation / Aligned write); Compile: pdfTeX stops with Missing $ inserted / Paragraph ended before \\align* was complete, Findings must have them' },
  // a finding on a macro's argument (user 2026-11-25): its page mark covers the colored word, never the whole line (the
  // argument's letters are set where reading stood after it, so their sites missed the finding's range)
  { kind: 'user', name: 'u-pdf-finding-mark-word', pdf: true, settle: true, source: '\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\nDas ist {\\scriptsize einfach} \\textcolor{brown}{\\textbf{toooll}} finde ich so gut wie es ist.\n\\end{document}\n', word: { word: 'toooll' },
    do: [{ js: `(() => { const i = document.querySelector('#pdf-layer-list input[data-layer=findings]'); if (i && !i.checked) i.click(); return !!i; })()` }, { settle: true }, { wait: 1500 },
      { hover: { word: 'toooll' } }, { wait: 900 }, { shot: 'card' },
      { js: `JSON.stringify({ m: [...document.querySelectorAll('.pdf-finding')].map((e) => Math.round(e.getBoundingClientRect().width)), pills: [...document.querySelectorAll('.hover-tools button')].map((b) => b.textContent) })` }],
    expect: [{ js: /"m":\[\d{1,2}\].*"pills":\["Ignore here","Ignore in project","Explain rule"\]/ }],
    steps: 'a line with \\textcolor{brown}{\\textbf{toooll}}, the findings layer on; the low-contrast mark is one box as wide as "toooll" (was: the whole line), its card has the short pills Ignore here / Ignore rule' },
  // the echo in a font switch the build has no word of yet (user 2026-11-25): Ctrl+B then letters echo bold at once,
  // as the build sets them (was: regular until the build, then bold)
  ...[['bold', 'b', /bold|700/], ['italic', 'i', /italic/]].map(([how, key, want]) => ({
    kind: 'user', name: `u-pdf-echo-${how}-new`, pdf: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n', word: { word: 'words' },
    // (each frame's fonts kept while typing: the build may land, and the echo go, within the time one look takes)
    do: [{ pdf: 'words', at: 'end' }, { type: ' ' }, { chord: key },
      { js: `(() => { const F = self.__fonts = { on: true, seen: new Set() }, look = () => { for (const c of document.querySelectorAll('#play-pdf .pdf-echo')) for (const q of c.__texts ?? []) if (/[Qq]uok|okka/.test(q.t)) F.seen.add(q.font); if (F.on) requestAnimationFrame(look); }; look(); return 'recording'; })()` },
      { type: 'Quokka', delay: 40 }, { wait: 60 },
      { js: `(() => { const F = self.__fonts, all = [...F.seen]; F.on = false; return JSON.stringify({ drawn: all.length > 0, other: all.filter((f) => !${want}.test(f)) }); })()` }],
    expect: [{ js: /^\{"drawn":true,"other":\[\]\}$/ }, { has: new RegExp(`words \\\\text${key === 'b' ? 'bf' : 'it'}\\{Quokka\\}`) }],
    steps: `a document without ${how} text, built, PDF Type mode; click after "words", space, Ctrl+${key.toUpperCase()}, type Quokka: the echo of Quokka is ${how} before the build lands (was: regular, then ${how} once built)` })),
  // the selection menu's font picker (user 2026-11-25): the family dropdown shows each family's sample, Custom… lists
  // the fonts this engine can set with TeX's samples; in math Font ▸ lists the alphabets with the selection set in each;
  // a word in math comes back as text (\mbox without amsmath)
  { kind: 'user', name: 'u-bar-family-samples', settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n',
    do: [{ do: { select: { from: 'plain', to: 'plain' } } }, { wait: 300 }, { right: 'plain', k: 2 }, { row: { sel: '.pa-bar .pa-dd', starts: 'Roman' }, click: true }, { shot: 'family' },
      { js: `JSON.stringify([document.getElementById('play-ctx').hidden, ...[...document.querySelectorAll('.pa-drop button')].map((b) => [b.querySelector('span')?.textContent, b.querySelector('.pa-sample')?.textContent ?? null])])` }],
    expect: [{ js: /\[false,\["Roman · Computer Modern","plain"\],\["Sans serif · Computer Modern Sans","𝗉𝗅𝖺𝗂𝗇"\],\["Typewriter · Computer Modern Typewriter","𝚙𝚕𝚊𝚒𝚗"\],\["Custom…",null\]/ }],
    steps: 'select "plain" in the editor, right-click, open the family dropdown: the menu stays open beside it, and Roman, Sans serif and Typewriter each show "plain" in its face (was: a native select, names only; then the dropdown closed the menu)' },
  { kind: 'user', name: 'u-bar-family-custom', settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n',
    do: [{ do: { select: { from: 'plain', to: 'plain' } } }, { wait: 300 }, { right: 'plain', k: 2 }, { row: { sel: '.pa-bar .pa-dd', starts: 'Roman' }, click: true },
      { row: { sel: '.pa-drop button', starts: 'Custom' }, click: true }, { until: { sel: '.pa-suggest button' }, ms: 30000 }, { type: 'gara' }, { wait: 300 }, { shot: 'custom' },
      { js: `JSON.stringify([...document.querySelectorAll('.pa-suggest button')].map((b) => [b.querySelector('span')?.textContent, b.querySelector('small')?.textContent, !!b.querySelector('.pa-sample img')]))` }],
    expect: [{ js: /"EB Garamond","main font · \\\\usepackage\{ebgaramond\}",true/ }],
    steps: 'select "plain", right-click, family dropdown, Custom…, type "gara": EB Garamond is suggested with what it writes and TeX\'s sample where the dropdown shows its samples (was: a bare text box; then the sample a small icon before the name)' },
  // one look for every font row (user 2026-11-28): the menu's Font ▸ shows each family's sample as the bar's dropdown does
  { kind: 'user', name: 'u-menu-family-samples', settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n',
    do: [{ do: { select: { from: 'plain', to: 'plain' } } }, { wait: 300 }, { right: 'plain', k: 2 }, { row: { sel: '#play-ctx li', starts: 'Font' } }, { shot: 'menu-family' },
      { js: `JSON.stringify([...document.querySelectorAll('#play-ctx .pa-sample')].map((e) => e.textContent))` }],
    expect: [{ js: /\["plain","𝗉𝗅𝖺𝗂𝗇","𝚙𝚕𝚊𝚒𝚗"\]/ }],
    steps: 'select "plain", right-click, Font ▸: Roman, Sans serif and Typewriter each show "plain" in its face, as the format bar\'s Family dropdown does (was: names only)' },
  // the Explain panel follows the caret, not the mouse's way to it (user 2026-11-27): the caret on \documentclass, the
  // mouse across plain text to the Explain tab: the card stays bright
  { kind: 'user', name: 'u-explain-stays', settle: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n',
    do: [{ do: { select: { from: 'documentclass', to: 'documentclass' } } }, { wait: 900 }, { row: { sel: '#play-editor .cm-line', starts: 'Some' } },
      { row: { sel: '.side-tabs [data-panel=play-explain]', starts: '' }, click: true }, { wait: 900 }, { shot: 'explain' },
      { js: `JSON.stringify([document.getElementById('explain-body').classList.contains('off'), document.getElementById('explain-body').textContent.includes('documentclass')])` }],
    expect: [{ js: /\[false,true\]/ }],
    steps: 'put the caret on \\documentclass, move the mouse over "Some plain words" to the Explain tab: the card of \\documentclass shows, not dimmed (was: grayed as off a command)' },
  { kind: 'user', name: 'u-math-alphabets', settle: true, source: '\\documentclass{article}\n\\begin{document}\nLet $x + Ry$ hold.\n\\end{document}\n',
    do: [{ do: { select: { from: 'Ry', to: 'Ry' } } }, { wait: 300 }, { right: 'Ry', k: 1 }, { row: { sel: '#play-ctx li', starts: 'Font' } }, { shot: 'alphabets' },
      { js: `JSON.stringify([...document.querySelectorAll('#play-ctx .pa-sample')].map((e) => e.textContent))` },
      { row: { sel: '#play-ctx li', starts: 'Blackboard' }, click: true }],
    expect: [{ js: /\["Ry","𝑅𝑦","𝐑𝐲","𝖱𝗒","𝚁𝚢","ℛ𝓎","ℝ𝕪","ℜ𝔶"\]/ }, { has: /\\usepackage\{amssymb\}/ }, { has: /\$x \+ \\mathbb\{Ry\}\$/ }],
    steps: 'select "Ry" in $x + Ry$, right-click, Font ▸: the eight math alphabets, each showing Ry set in it; Blackboard bold writes \\mathbb{Ry} and loads amssymb' },
  // another math font from the selection's Font ▸ (user 2026-11-25): Custom… lists the installation's math fonts (packages
  // declaring the math symbol fonts), each with TeX's sample of big operators; choosing one loads its package
  { kind: 'user', name: 'u-math-font-custom', settle: true, source: '\\documentclass{article}\n\\begin{document}\nLet $x + Ry$ hold.\n\\end{document}\n',
    do: [{ do: { select: { from: 'Ry', to: 'Ry' } } }, { wait: 300 }, { right: 'Ry', k: 1 }, { row: { sel: '#play-ctx li', starts: 'Font' } },
      { row: { sel: '#play-ctx li', starts: 'Custom' }, click: true }, { until: { sel: '.pa-suggest button' }, ms: 60000 }, { type: 'newtx' }, { wait: 300 }, { shot: 'fonts' },
      { js: `JSON.stringify([...document.querySelectorAll('.pa-suggest button')].map((b) => [b.querySelector('span')?.textContent, b.querySelector('small')?.textContent, !!b.querySelector('.pa-sample img')]))` },
      { row: { sel: '.pa-suggest button', starts: 'newtxmath' }, click: true }],
    expect: [{ js: /\["newtxmath","\\\\usepackage\{newtxmath\}",true\]/ }, { has: /\\usepackage\{newtxmath\}/ }],
    steps: 'select "Ry" in $x + Ry$, right-click, Font ▸ Custom…, type "newtx": newtxmath is offered with its TeX sample (big operators); a click loads it (was: no math fonts)' },
  { kind: 'user', name: 'u-math-word-as-text', settle: true, source: '\\documentclass{article}\n\\begin{document}\nLet $x where y$ hold.\n\\end{document}\n',
    do: [{ do: { caret: { src: 'where', k: 2 } } }, { wait: 300 }, { right: 'where', k: 2 }, { row: { sel: '#play-ctx li', starts: 'Math' } }, { shot: 'menu' },
      { row: { sel: '#play-ctx li', starts: '“where” as text' }, click: true }],
    expect: [{ has: /\$x \\mbox\{where\} y\$/ }],
    steps: 'click into "where" in $x where y$, right-click, Math ▸ "where" as text: \\mbox{where} (no amsmath loaded; \\text with it)' },
  { kind: 'user', name: 'u-pdf-bar-compact', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nSome plain words stand here alone.\n\\end{document}\n', word: { word: 'plain' },
    do: [{ select: 'plain' }, { right: { word: 'plain' }, ms: 800 }, { shot: 'bar' },
      { js: `(() => { const t = [...document.querySelectorAll('.pa-root .pa-bar .pa-tog:not(.pa-col)')], x = t.map((b) => b.getBoundingClientRect().left); return t.map((b) => b.textContent).join('') + ' step ' + Math.max(...x.slice(1).map((v, i) => Math.round(v - x[i]))); })()` }],
    expect: [{ js: /^BIET step (1\d|2[0-4])$/ }],
    steps: 'select "plain" on the page, right-click: the bar has B I E T side by side (E: \\emph) and the dropdowns (was: B I T far apart, no E)' },
  // user 2026-12-04: playground shortcuts (`playground.shortcuts`) toggle their command around the selection
  { kind: 'user', name: 'u-key-bold', source: '\\documentclass{article}\n\\begin{document}\nAn example here.\n\\end{document}\n',
    do: [{ editor: 'An', before: true }, { chord: 'ArrowRight', mods: 8 }, { chord: 'ArrowRight', mods: 8 }, { chord: 'b' }, { wait: 300 }],
    expect: [{ has: /\\textbf\{An\} example here/ }],
    steps: 'a sentence; select "An" by Shift+Right twice, Ctrl+B: \\textbf{An}' },
  { kind: 'user', name: 'u-key-bold-off', source: '\\documentclass{article}\n\\begin{document}\n\\textbf{An example} here.\n\\end{document}\n',
    do: [{ editor: 'An ' }, ...Array(7).fill({ chord: 'ArrowRight', mods: 8 }), { chord: 'b' }, { wait: 300 }],
    expect: [{ has: /\\textbf\{An \}example here/ }],
    steps: 'a bold call; select its "example", Ctrl+B: the bold taken off the selection only (was: wrapped once more)' },
  // user 2026-12-04: a line typed in the editor after a command's output shows on the page before the build
  { kind: 'user', name: 'u-editor-echo-after-command', pdf: true, source: '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\nSo \\greet{world}\nmore words here.\n\\end{document}\n', word: { word: 'world!' },
    do: [{ editor: 'more', before: true }, { type: 'Quokka ' }, { until: { echoed: 'Quokka' }, ms: 1500 }],
    steps: 'a line ending in \\greet{world}, built; click before "more" on the next line, type "Quokka ": the word on the page at once (was: no echo, no word before it on the page)' },
  // user 2026-12-04: an image cropped on the page writes trim and clip, its width shrunk with the cut
  { kind: 'user', name: 'u-crop-image', pdf: true, source: FIGURE, word: { word: 'example' },
    do: [{ hover: { word: 'Figure', dy: -50 } }, { click: { sel: '#pdf-body .pdf-crop-btn' } }, { until: { sel: '#pdf-body .pdf-crop-on' }, ms: 3000 },
      { drag: [{ sel: '#pdf-body .pdf-crop-h[data-d="e"]' }, { sel: '#pdf-body .pdf-crop-h[data-d="e"]', dx: -60 }] }, { key: 'Enter' }, { until: { srcMatch: 'clip' }, ms: 8000 }, { build: true }],
    expect: [{ has: /trim=\{?0 0 [1-9][\d.]* 0\}?/ }, { has: /\bclip\b/ }, { has: /width=0\.[1-5]\d*\\linewidth/ }, { built: true }],
    steps: 'a figure, built; hover the image, Crop, drag its right handle left, Enter: trim=0 0 R 0, clip, a smaller width, and it builds' },
  // user 2026-12-04: the playground loaded again keeps the pages' place
  { kind: 'user', name: 'u-pdf-place-reload', pdf: true, source: `\\documentclass{article}\n\\begin{document}\n${'Words to fill the pages. '.repeat(500)}\n\\end{document}\n`, word: { word: 'Words' },
    do: [{ wheel: { word: 'Words' }, dy: 600 }, { until: { scrolled: { sel: '#pdf-body .pdf-pages', min: 200 } }, ms: 3000 }, { wait: 800 }, { reload: true }, { settle: true },
      { until: { scrolled: { sel: '#pdf-body .pdf-pages', min: 200 } }, ms: 1000 }],
    steps: 'three pages, built; wheel down, load the playground again, its first check done: the pages scrolled as they were (was: put back, then to the editor\'s cursor at the top)' },
  // user 2026-12-04: a click on a reference opens its keys with the one it names first and chosen
  { kind: 'user', name: 'u-ref-current-first', pdf: true, source: REFS, word: { word: 'method.' },
    do: [{ settle: true }, { hover: { word: 'section', nth: 1 } }, { click: { sel: '#pdf-body .pdf-refpick' } },
      { until: { sel: '.ref-pick li[role=option]:first-of-type.ref-now[aria-selected=true]' }, ms: 15000 }, { key: 'Escape' }],
    steps: 'two \\autoref, built; click the second one\'s number: sec:method first in the key list and chosen (was: the first key alphabetically chosen)' },
  // user 2026-12-04: \usepackage taken from the list writes its braces, by Enter and by Tab
  ...['Enter', 'Tab'].map((key) => ({ kind: 'user', name: `u-usepackage-${key.toLowerCase()}`, source: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n',
    do: [{ editor: '\\begin{document}', before: true }, { key: 'Enter' }, { key: 'ArrowUp' }, { type: '\\usep' }, { until: { sel: '.cm-tooltip-autocomplete li' }, ms: 15000 }, { key }, { type: 'xcolor' }],
    expect: [{ has: /\\usepackage\{xcolor\}\n\\begin\{document\}/ }],
    steps: `a preamble; type "\\usep", ${key} on the list, "xcolor": \\usepackage{xcolor} (user: the braces missing)` })),
  // user 2026-12-15: the commands of a failed build read, the next good build shows its pages
  { kind: 'user', name: 'u-pages-after-failure', source: '\\documentclass{nosuchclass}\n\\begin{document}\nText.\n\\end{document}\n',
    do: [{ do: { press: { sel: '.side-tabs [data-panel=play-pdf]' } } }, { wait: 500 }, { do: { press: { sel: '#pdf-compile' } } },
      { until: { sel: '#play-pdf .x-err' }, ms: 60000 }, { do: { choose: { sel: '#pdf-views-sel', value: 'commands' } } },
      { until: { sel: '#pdf-body > [data-view=commands]:not([hidden])' }, ms: 5000 },
      { text: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n' }, { wait: 500 }, { do: { press: { sel: '#pdf-compile' } } },
      { until: { sel: '#pdf-body > .pdf-pages:not([hidden]) .pdf-page' }, ms: 60000 }],
    steps: 'a class that does not exist; Compile: no PDF; Commands; a real class, Compile: the pages shown (was: the commands stayed)' },
  // tester 2026-12-19: a build that never ends is stopped, and no other of the same text starts in its place
  { kind: 'user', name: 'u-stop-build', source: '\\documentclass{article}\n\\begin{document}\n\\def\\a{\\a}\\a\n\\end{document}\n',
    do: [{ do: { press: { sel: '.side-tabs [data-panel=play-pdf]' } } }, { wait: 500 }, { do: { press: { sel: '#pdf-compile' } } },
      { until: { sel: '#play-pdf .pdf-stop' }, ms: 60000 }, { do: { press: { sel: '#play-pdf .pdf-stop' } } }, { wait: 2500 },
      { js: "if (document.querySelector('#pdf-status').textContent !== 'stopped') throw new Error('not stopped: ' + document.querySelector('#pdf-status').textContent)" },
      { text: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n' }, { wait: 500 }, { do: { press: { sel: '#pdf-compile' } } },
      { until: { sel: '#pdf-body > .pdf-pages:not([hidden]) .pdf-page' }, ms: 60000 }],
    steps: 'a macro that calls itself; Compile, Stop: the build ends and stays ended; a good text, Compile: its page is shown (was: Stop started the same build again)' },
  // user 2026-12-20: the document's information edited in the playground
  { kind: 'user', name: 'u-information', word: { word: 'Text.' }, source: '\\documentclass{article}\n\\title{Old}\n\\author{A. Name}\n\\begin{document}\n\\maketitle\nText.\n\\end{document}\n',
    do: [{ settle: true }, { js: "self.satexOpen({ widget: 'manager', at: 'information' })" }, { until: { sel: 'dialog[open] input[name=title]' }, ms: 20000 },
      { js: "(() => { const i = document.querySelector('dialog[open] input[name=title]'); i.value = 'New'; i.dispatchEvent(new Event('input', { bubbles: true })); i.closest('form, .tv-form, details, div').querySelector('button.tv-primary').click(); })()" },
      { wait: 1500 }],
    expect: [{ has: /\\title\{New\}/ }, { not: /\\date\{\}/ }],
    steps: 'a document with a title; the document information manager, Title page: the title changed and saved; the source gets the new title and no empty \\date' },
  // the PDF's structure tree: each element with its role and text, a click shows its place
  { kind: 'user', name: 'u-tags', pdf: true, word: { word: 'First' }, source: '\\DocumentMetadata{tagging=on,lang=en}\n\\documentclass{article}\n\\begin{document}\n\\section{First <i>part</i>}\nA paragraph of words.\n\\newpage\nOn the second page.\n\\end{document}\n',
    do: [{ do: { choose: { sel: '#pdf-views-sel', value: 'tags' } } }, { until: { sel: '#pdf-body > .pdf-tags:not([hidden]) details[data-page="2"]' }, ms: 15000 },
      { js: "(() => { const row = (role) => [...document.querySelectorAll('.pdf-tags .pdf-tag')].filter((b) => b.textContent === role).map((b) => b.parentElement.textContent).join('|'); window.tagsSeen = /First <i>part<\\/i>/.test(row('H1')) && /A paragraph of words/.test(row('P')) && !document.querySelector('.pdf-tags i') ? 'tree' : document.querySelector('.pdf-tags').textContent; document.querySelector('.pdf-tags details[data-page=\"2\"] > summary').click(); })()" },
      { until: { sel: '.pdf-tags details[data-page="2"] button.pdf-tag' }, ms: 3000 },
      { js: "[...document.querySelectorAll('.pdf-tags details[data-page=\"2\"] button.pdf-tag')].at(-1).click()" },
      { until: { sel: '#pdf-body > .pdf-pages:not([hidden]) .pdf-page[data-page="2"] > .pdf-target' }, ms: 5000 }, { wait: 300 },
      { js: "(() => { const a = document.querySelector('.pdf-target').getBoundingClientRect(), b = document.querySelector('.pdf-pages').getBoundingClientRect(); return `${window.tagsSeen}, ${a.width > 20 && a.top >= b.top && a.bottom <= b.bottom ? 'in view' : 'out of view'}`; })()" }],
    expect: [{ js: /^tree, in view$/ }],
    steps: 'a tagged document, built; Tags: a heading and a paragraph with their text; page 2 unfolded, its paragraph clicked: the pages shown, its place marked and in view' },
  { kind: 'user', name: 'u-tags-none', pdf: true, word: { word: 'Text.' }, source: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n',
    do: [{ do: { choose: { sel: '#pdf-views-sel', value: 'tags' } } }, { until: { sel: '#pdf-body > .pdf-tags:not([hidden]) code' }, ms: 15000 }, { js: "document.querySelector('.pdf-tags').textContent" }],
    expect: [{ js: /^This PDF is not tagged\. Put \\DocumentMetadata\{tagging=on\} before \\documentclass\.$/ }],
    steps: 'an untagged document, built; Tags: says so and how to turn them on' },
  // user 2026-12-15: the cursor's place in the PDF, from the menu and by Alt+click, with Follow off
  ...[['menu', [{ right: 'On the last page', k: 4 }, { click: { sel: '.ctx [role=menuitem]', starts: 'Locate in PDF' } }]], ['altclick', [{ right: 'On the last page', k: 4, alt: true }]]].map(([how, steps]) => ({
    kind: 'user', name: `u-locate-${how}`, pdf: true, word: { word: 'First' }, source: '\\documentclass{article}\n\\begin{document}\nFirst page.\n\\newpage\nSecond page.\n\\newpage\nOn the last page.\n\\end{document}\n',
    do: [{ settle: true }, { js: "document.getElementById('pdf-follow').getAttribute('aria-pressed') === 'true' && document.getElementById('pdf-follow').click()" }, { do: { choose: { sel: '#pdf-views-sel', value: 'log' } } }, ...steps,
      { until: { sel: '#pdf-body > .pdf-pages:not([hidden]) .pdf-page[data-page="3"] .pdf-mark.word' }, ms: 5000 }, { wait: 300 },
      { js: "(() => { const a = document.querySelector('.pdf-mark.word').getBoundingClientRect(), b = document.querySelector('.pdf-pages').getBoundingClientRect(); return a.top >= b.top && a.bottom <= b.bottom ? 'in view' : 'out of view'; })()" }],
    expect: [{ js: /^in view$/ }],
    steps: `three pages, built, Follow off, the logs shown; ${how} on the third page's text: the pages shown, its word marked and in view` })),
  // user 2026-12-15: the PDF left of the editor
  { kind: 'user', name: 'u-flip-panes', source: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n',
    do: [{ do: { press: { sel: '#side-flip' } } }, { wait: 300 },
      { js: "(() => { const x = (s) => document.querySelector(s).getBoundingClientRect(); const a = x('.side-pane'), d = x('#play-divider'), e = x('.play-split > .pane:first-child'); return a.right <= d.left + 1 && d.right <= e.left + 1 && a.width > 200 && e.width > 200 ? 'panels left' : [a.left, d.left, e.left].join(); })()" }],
    expect: [{ js: /^panels left$/ }],
    steps: 'Flip: the panels stand left of the editor, the divider between' },
  // the dragged divider was kept under the key of the tree's open sections: the next load threw and reset the layout
  { kind: 'user', name: 'u-divider-reload', source: '\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n',
    do: [{ do: { press: { sel: '#side-flip' } } }, { js: "document.getElementById('play-divider').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }))" }, { wait: 300 },
      { js: "(() => { const k = JSON.parse(localStorage.getItem('satex-panes')); return k.back === k.split && typeof k.open === 'object' ? 'kept apart' : JSON.stringify(k); })()" }],
    expect: [{ js: /^kept apart$/ }],
    steps: 'the divider moved by a key: its place and the open sections are stored apart' },
  // user 2026-12-15: Tab with nothing to complete moved the focus out of the editor
  { kind: 'user', name: 'u-tab-enters-a-tab', source: '\\documentclass{article}\n\\begin{document}\nOne word\nTwo words\n\\end{document}\n',
    do: [{ editor: 'word', before: true }, { key: 'Tab' }, { type: 'Quokka' },
      { js: "(() => { const V = document.querySelector('.cm-content').cmTile.view, t = V.state.doc.toString(); window.__tab = /^One \\tQuokkaword$/m.test(t) && V.hasFocus ? 'tab' : 'no tab: ' + t; V.dispatch({ selection: { anchor: t.indexOf('One'), head: t.indexOf('words') } }); })()" },
      { key: 'Tab' }, { js: "window.__tab += /^\\s+One[^]*^\\s+Two/m.test(document.querySelector('.cm-content').cmTile.view.state.doc.toString()) ? ', in' : ', not in'" },
      { chord: 'Tab', mods: 8 }, { js: "(() => { const V = document.querySelector('.cm-content').cmTile.view; return window.__tab + (/^One[^]*^Two/m.test(V.state.doc.toString()) && V.hasFocus ? ', out' : ', not out'); })()" }],
    expect: [{ js: /^tab, in, out$/ }],
    steps: 'Tab before "word", then "Quokka": a tab and the keys after it; two lines selected: Tab indents both, Shift+Tab takes it back, the focus stays' },
  // user 2026-12-15 (the typing video): text typed into a list just inserted showed at the next build only
  { kind: 'user', name: 'u-empty-item-echo', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nIt converges.\n\n\\begin{itemize}\n  \\item \n\\end{itemize}\n\nThe end.\n\\end{document}\n', word: { word: 'converges.' },
    do: [{ settle: true }, { js: "(() => { const V = document.querySelector('.cm-content').cmTile.view, at = V.state.doc.toString().indexOf('item ') + 5; V.dispatch({ selection: { anchor: at } }); V.focus(); })()" }, { wait: 300 },
      { type: 'Fast' }, { until: { echoed: 'Fast' }, ms: 1500 }],
    steps: 'an empty \\item, built; type "Fast" after it: the word on the page at once, after the bullet' },
  // user 2026-12-15 (the typing video): each key dropped the symbols' widths until the run answered, the gap after the sum flickered
  { kind: 'user', name: 'u-sum-keeps-its-gap', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nIt drops by $\\sum_{i} x$ and\n\nfalls by now.\n\\end{document}\n', word: { word: 'now.', fx: 1 },
    do: [{ click: { word: 'now.', fx: 1 } }, { type: ' $\\sum_i x' }, { wait: 2500 },
      { js: "(() => { window.__back = 0; let last = null; const look = () => { const c = document.querySelector('.pdf-caret'); if (c) { const b = c.getBoundingClientRect(); if (last && Math.abs(b.top - last.top) < 4) window.__back = Math.max(window.__back, last.left - b.left); last = b; } if (window.__back != null) requestAnimationFrame(look); }; look(); })()" },
      { type: 'x' }, { wait: 250 }, { type: 'x' }, { wait: 250 }, { type: 'x' }, { wait: 250 }, { type: 'x' }, { wait: 250 }, { js: "window.__back < 3 ? 'steady' : `the caret went back ${window.__back} px`" }],
    expect: [{ js: /^steady$/ }],
    steps: '"$\\sum_i x" typed on the page, then x four times: the caret only goes forward (was: back and forth by the gap after the sum)' },
  // user 2026-12-15: the PDF in a tab of its own, which follows the builds while the pane shows another panel
  { kind: 'user', name: 'u-pdf-own-tab', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nFirst page.\n\\newpage\nSecond page.\n\\end{document}\n',
    do: [{ settle: true }, { js: "(() => { const open = window.open; window.open = (...a) => (window.__pop = open.apply(window, a)); })()" }, { click: { sel: '#pdf-pop' } },
      { wait: 1500 }, { do: { press: { sel: '.side-tabs [data-panel=play-explain]' } } },
      { text: '\\documentclass{article}\n\\begin{document}\nFirst page.\n\\newpage\nSecond page.\n\\newpage\nThird page.\n\\end{document}\n' }, { wait: 500 }, { key: 's', ctrl: true }, { wait: 6000 },
      { js: "(() => { const p = [...window.__pop.document.querySelectorAll('.page')], said = `${p.length} pages, ${p.filter((e) => e.querySelector('img')?.naturalWidth).length} drawn`; window.__pop.close(); return said; })()" }],
    expect: [{ js: /^3 pages, [123] drawn$/ }],
    steps: 'two pages built; the PDF popped out, the pane on Explain; a third page written, Ctrl+S: the tab shows three pages' },
  { ...K, name: 'u-keys-contents-line', do: [{ pdf: 'Harbour', at: 'mid' }, { key: 'End' }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /Harbour notesQ\]/ }, { not: /leader|dotsep/ }],
    steps: 'click the contents entry "Harbour", End, type Q: after the title\'s last letter, no menu (was: the dot-leader menu or a note, the caret unmoved)' },
  { ...K, name: 'u-keys-heading-home', do: [{ pdf: 'notes', nth: 1, at: 'mid' }, { chord: 'Home', mods: 0 }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /\\section\{QHarbour notes\}/ }, { caretSync: true }],
    steps: 'click in the heading, Home, type Q: in the title (was: before `\\section`, glued to `\\tableofcontents`)' },
  { ...K, name: 'u-keys-down-macro', do: [{ pdf: 'harbour', at: 'mid' }, ...Array.from({ length: 3 }, () => ({ key: 'ArrowDown' })), { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /^[^]*\\newcommand\{\\model\}\{TinyNet\}[^]*Q/ }, { caretSync: true }],
    steps: 'click "harbour", Down three times, type Q: onto the row a macro starts, its definition untouched (was: into `\\newcommand`, stuck there)' },
  { ...K, name: 'u-keys-ctrl-end', do: [{ pdf: 'flicker', at: 'mid' }, { chord: 'End', mods: 2 }, { wait: 800 }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /in number 8\.Q/ }, { caretSync: true }], steps: 'click "flicker", Ctrl+End, type Q: at the document\'s end (was: the row\'s)' },
  { ...K, name: 'u-keys-page-down', do: [{ pdf: 'flicker', at: 'mid' }, { chord: 'PageDown', mods: 0 }, { wait: 400 }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /Q/ }, { not: /flicQker/ }, { caretSync: true }], steps: 'click "flicker", PageDown, type Q: a view further down (was: nothing moved)' },
  { ...K, name: 'u-keys-right-markup', do: [{ pdf: 'with' }, { key: 'ArrowRight' }, { key: 'ArrowRight' }, { key: 'ArrowRight' }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /\\textbf\{bQold/ }, { caretSync: true }], steps: 'click after "with", Right three times, type Q: over the space and `\\textbf{` (was: stuck before it)' },
  { ...K, name: 'u-sel-shift-right', do: [{ pdf: 'cobalt', at: 'mid' }, ...shift('ArrowRight', 4), { key: 'Backspace' }, { wait: 600 }],
    expect: [{ has: /over cobworks water/ }, { caretSync: true }], steps: 'click in cob|alt, Shift+Right four times, Backspace: `alt` and its space go (was: the next letter too)' },
  { ...K, name: 'u-sel-pending', do: [{ pdf: 'cobalt', at: 'mid' }, { type: 'k', pause: 0 }, { ...shift('ArrowRight')[0], pause: 0 }, { ...shift('ArrowRight')[0], pause: 0 }, { key: 'Backspace' }, { wait: 600 }],
    expect: [{ has: /over cobkt works water/ }, { caretSync: true }], steps: 'click in cob|alt, type k, at once Shift+Right twice and Backspace: the two go (was: Shift did nothing, Backspace took one unmarked letter)' },
  { ...K, name: 'u-sel-shift-click', do: [{ pdf: 'cobalt', at: 'mid' }, { pdf: 'ferries', shift: true }, { wait: 400 }],
    expect: [{ selected: 'alt works water while ferries' }], steps: 'click in cob|alt, Shift+click after "ferries": the text between is selected (was: the caret moved)' },
  { ...K, name: 'u-sel-all', do: [{ pdf: 'cobalt', at: 'mid' }, { chord: 'a', mods: 2 }, { wait: 400 }, { key: 'ArrowRight' }, { wait: 800 }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /in number 8\.Q/ }], steps: 'click a word, Ctrl+A, Right, type Q: all was selected, the caret goes to its end (was: nothing)' },
  { ...K, name: 'u-paste-source', do: [{ pdf: 'water' }, { clip: ' $x^2$ and \\emph{y}' }, { wait: 800 }],
    expect: [{ has: /water \$x\^2\$ and \\emph\{y\} while/ }, { built: true }], steps: 'paste LaTeX after "water": as it is (was: retyped key by key, `\\(x^{2}\\)`)' },
  { ...K, name: 'u-paste-prose', do: [{ pdf: 'water' }, { clip: ' 50% & a_b' }, { wait: 600 }, { chord: 'z' }, { wait: 800 }, { clip: ' 7%' }, { wait: 800 }],
    expect: [{ has: /water 7\\% while/ }, { built: true }], steps: 'paste prose after "water", Ctrl+Z, paste again: one undo takes a paste back, its specials are printed' },
  ...[[2, 'a middle paragraph', 'the next one'], [5, 'the last paragraph', 'the first one']].map(([n, which, was]) => ({ kind: 'user', name: `u-click-alike-paragraphs-${n}`, pdf: true, word: { word: 'sentence' },
    source: `\\documentclass[twocolumn]{article}\n\\begin{document}\n${Array.from({ length: 6 }, (_, i) => `Item${i} talks about columns and rows of text that wrap inside a narrow measure, so every line is short and the words reach the foot of the page before the sentence numbered ${i} has ended properly.`).join('\n\n')}\n\\end{document}\n`,
    do: [{ pdf: 'sentence', nth: n, at: 'mid' }, { type: 'Q' }, { wait: 600 }], expect: [{ has: new RegExp(`sentQence numbered ${n} has`) }, { caretSync: true }],
    steps: `six wrapped paragraphs alike, blank lines between; click "sentence" in ${which}, type Q: it goes there (was: into ${was}; SyncTeX names the line that ends a paragraph, the blank one or \\end{document})` })),
  { kind: 'user', name: 'u-sel-over-pages', pdf: true, stepMs: 5000, /* the drag's own pauses are 1.5 s */ word: { word: 'cedar' },
    source: '\\documentclass{article}\n\\usepackage[paperwidth=12cm,paperheight=5cm,margin=1cm,bottom=1.6cm,footskip=6mm]{geometry}\n\\begin{document}\nPlain prose runs on and on until cedar stands in the middle of the small paper, with a few words more to fill the rows of this page, one after the other, as a patient reader would like them to, and some more of them before willow closes the long sentence at last, or nearly so, for the rows go on over the end of the page and into the next one, where more oaks and elms follow, and where a birch stands alone beside the water until the evening comes and the paragraph is done.\n\\end{document}\n',
    do: [{ drag: [{ word: 'closes' }, { word: 'oaks' }] }, { wait: 500 }, { key: 'Backspace' }, { wait: 800 }],
    expect: [{ not: /sentence at last/ }, { has: /before willow clo\w*ks and elms follow,/ }, { caretSync: true }],
    steps: 'prose over a page end on small paper; drag from one page into the next, Backspace: what was marked goes (was: the folio was taken along and nothing was found to remove)' },
  { kind: 'user', name: 'u-keys-cited-row-end', pdf: true, word: { word: 'see' },
    source: '\\documentclass{article}\n\\begin{document}\nr001 r002 harbour lights, see~\\cite{knuth}.\n\n\\begin{thebibliography}{9}\n\\bibitem{knuth} Knuth wrote it.\n\\end{thebibliography}\n\\end{document}\n',
    do: [{ pdf: 'harbour', at: 'mid' }, { key: 'End' }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /\nr001 r002 harbour lights, see(Q~\\cite\{knuth\}\.|~\\cite\{knuth\}\.?Q)/ }],
    steps: 'click in a row that ends in a citation, End, type Q: at the row\'s end (was: into `r001`, whose 1 was taken for the one of `[1]`)' },
  { kind: 'user', name: 'u-keys-cell-down', pdf: true, word: { word: 'c001' },
    source: '\\documentclass{article}\n\\begin{document}\nWords before the table.\n\n\\begin{tabular}{ll}\nc001 c002 & c003 c004 \\\\\nc005 c006 & c007 c008 \\\\\n\\end{tabular}\n\\end{document}\n',
    do: [{ pdf: 'c003', at: 'mid' }, { key: 'ArrowDown' }, { type: 'Q' }, { wait: 600 }],
    expect: [{ has: /c005 c006 & c0Q07 c008/ }, { caretSync: true }],
    steps: 'click in the middle of a cell of the first row, Down, type Q: the middle of the cell below (was: its left edge, as far off as the paragraph indent)' },
  // the caret's stops (user 2026-12-24): a completion leaves the caret in the empty braces, and Left and Right on the page
  // enter them, the source caret along at each stop
  { ...PAGE, name: 'u-caret-completion-braces', source: AUTHOR.replace('\\textbf{}', ''),
    do: [{ pdf: 'A.' }, { type: '\\textb' }, { wait: 1500 }, { key: 'Enter' }, { wait: 800 }, { type: 'Q' }, { wait: 800 }],
    expect: [{ has: /\\author\{A\.\\textbf\{Q\} Student\}/ }, { caretSync: true }],
    steps: 'click after "A." in the author, type \\textb, Enter, type Q: inside the braces' },
  { ...PAGE, name: 'u-caret-completion-tab', source: AUTHOR.replace('\\textbf{}', ''),
    do: [{ pdf: 'A.' }, { type: '\\textbf' }, { key: 'Tab' }, { wait: 1500 }, { type: 'Q' }, { wait: 800 }],
    expect: [{ has: /\\author\{A\.\\textbf\{Q\} Student\}/ }, { caretSync: true }],
    steps: 'click after "A.", type \\textbf and Tab at once, type Q: inside the braces' },
  { ...PAGE, name: 'u-caret-left-into-empty', source: AUTHOR,
    do: [{ pdf: 'Student', at: 'start' }, { key: 'ArrowLeft' }, { key: 'ArrowLeft' }, { wait: 600 },
      { js: "document.querySelector('.pdf-caret').dataset.side" }, { type: 'Q' }, { wait: 800 }],
    expect: [{ js: /^\\textbf\{‸\}$/ }, { has: /A\.\\textbf\{Q\} Student/ }, { caretSync: true }],
    steps: 'click before "Student", Left twice (the space, then into \\textbf{}), the caret says \\textbf{‸}; type Q: inside (was: never reached)' },
  { ...PAGE, name: 'u-caret-right-into-empty', source: AUTHOR,
    do: [{ pdf: 'A.' }, { key: 'ArrowRight' }, { wait: 300 }, { key: 'ArrowRight' }, { key: 'ArrowLeft' }, { wait: 600 }, { type: 'Q' }, { wait: 800 }],
    expect: [{ has: /A\.\\textbf\{Q\} Student/ }, { caretSync: true }],
    steps: 'click after "A.", Right into the braces, Right out, Left back in, type Q: inside' },
  { ...PAGE, name: 'u-caret-backspace-into-empty', source: AUTHOR,
    do: [{ pdf: 'Student', at: 'start' }, { key: 'ArrowLeft' }, { key: 'Backspace' }, { wait: 600 },
      { js: "document.querySelector('.pdf-caret').dataset.side" }, { key: 'Backspace' }, { wait: 800 }],
    expect: [{ js: /^\\textbf\{‸\}$/ }, { has: /\\author\{A\. Student\}/ }, { caretSync: true }],
    steps: 'click before "Student", Left, Backspace (into \\textbf{}), Backspace: the empty command goes' },
  { ...PAGE, name: 'u-caret-end-past-empty', source: AUTHOR.replace('here.', 'here \\textbf{}'),
    do: [{ pdf: 'words', at: 'mid' }, { key: 'End' }, { wait: 600 }, { type: 'Q' }, { wait: 800 }],
    expect: [{ has: /here \\textbf\{\}Q/ }, { caretSync: true }],
    steps: 'a line ending in \\textbf{}: End goes behind it' },
  { ...PAGE, name: 'u-caret-typeset-into-empty', source: AUTHOR.replace('here.', 'here \\textbf{} now.'),
    do: [{ ts: 'here' }, { key: 'ArrowRight' }, { key: 'ArrowRight' }, { wait: 600 }, { type: 'Q' }, { wait: 800 }],
    expect: [{ has: /here \\textbf\{Q\} now/ }],
    steps: 'the Typeset view: click after "here", Right twice, type Q: inside the braces' },
];
