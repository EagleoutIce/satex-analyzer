// The editor's gutter and the widgets' shared close (kinds/editor.mjs).
import { FIGURE } from './sources.mjs';

export default [
  // the user's 10:21 report: after the gutter merge the ▲ marker showed nothing on hover and its click seemed dead
  { kind: 'gutter', name: 'gutter-marker', example: 'hello.tex', card: /already-defined/,
    steps: 'hello.tex; hover the finding marker of line 3: a card with the finding and its fix; click it: the Findings panel opens on it' },
  { kind: 'gutter', name: 'gutter-marker-dark', example: 'hello.tex', dark: true, card: /already-defined/,
    steps: 'as gutter-marker, dark' },
  // the user's 09:59 report: Page layout asked "Your changes are not written yet" on close though the footer said no changes
  ...[['page', 'hello.tex', '\\documentclass', 1], ['image', 'hello.tex', '\\includegraphics', 2, FIGURE], ['float', 'hello.tex', '\\begin{figure}', 2, FIGURE],
    ['color', 'colors.tex', '\\definecolor', 14], ['tikz', 'chapter.tex', '\\begin{tikzpicture}', 3], ['forest', 'proofs.tex', '\\begin{forest}', 3]].map(([widget, example, at, k, text]) => (
    { kind: 'close', name: `close-untouched-${widget}`, example, widget, at, k, text, steps: `${text ? 'a figure as hello.tex' : example}; open the ${widget} widget, close it untouched: no discard question` })),
  // the user's 2026-12-16 report: a picture of a macro's drawing (`\\pingu`) opened as an empty canvas
  { kind: 'close', name: 'drawing-of-a-macro', example: 'hello.tex', widget: 'tikz', at: '\\begin{tikzpicture}', k: 3, shows: '#play-view .tv-canvas .ts-sketch path[fill="#ff0000"]',
    text: '\\documentclass{article}\n\\usepackage{tikz}\n\\newcommand\\bird{\\fill[red] (0,0) circle (1);}\n\\begin{document}\n\\begin{tikzpicture}\n\\bird\n\\node[draw] (a) at (3,0) {A};\n\\end{tikzpicture}\n\\end{document}\n',
    steps: 'a picture of a macro that draws a disc and a node; open the drawing editor: the disc the run drew stands behind the node; close untouched: no question' },
  { kind: 'close', name: 'close-edited-x', example: 'hello.tex', widget: 'page', at: '\\documentclass', k: 1, edit: ['top', '3cm'], how: 'close',
    steps: 'hello.tex; Page layout, top margin 3cm, X: the question; X again: closed, nothing written' },
  { kind: 'close', name: 'close-edited-esc', example: 'hello.tex', widget: 'page', at: '\\documentclass', k: 1, edit: ['top', '3cm'], how: 'escape',
    steps: 'hello.tex; Page layout, top margin 3cm, Esc: the question; Esc again: closed, nothing written' },
  // auto-compile is on by default (user 2026-12-15) once a first build is there; paused while the PDF is hidden
  // completion and command colors by the catcodes at the caret (user 2026-11-21: `\(\sum_` listed `\c__socket_…`)
  // user 2026-11-24: "Let's look at an example \\sum" in a paragraph gave pdfTeX's `Missing $ inserted`
  { kind: 'editorkeys', name: 'wrap-selection-and-line-start', steps: 'a long line and a short one; select a word, press $: wrapped; the caret from the long line\'s end to the short line: scrolled back' },
  { kind: 'busylist', name: 'complete-while-busy' },
  { kind: 'overtaken', name: 'panels-while-typing', steps: 'type, open the caches dialog or the library, type on: each lists \\greet' },
  { kind: 'mathwrap', name: 'complete-math-in-text', text: "\\documentclass{article}\n\\begin{document}\nLet's look at an example \n\n\\(x + \\)\n\\end{document}\n", want: "example \\(\\sum_i\\)",
    steps: 'a paragraph; type `\\sum` after "example ", Tab, `_i`: `\\(\\sum_i\\)`; in `\\(x + \\)` `\\sum` Tab `_k` stays `\\sum_k`; the PDF builds' },
  { kind: 'catcomplete', name: 'catcode-complete', steps: 'a body line and an \\ExplSyntaxOn block; type `\\(\\sum` then `_` in the body, `\\c__` in expl3: no list after `_`, only typeable names' },
  { kind: 'auto', name: 'auto-after-compile', steps: 'hello.tex, PDF tab; Compile once; type a line in the editor: its build lands without a second press' },
  { kind: 'auto', name: 'auto-paused-hidden', hidden: true, steps: 'hello.tex; Compile once; Typeset tab; type a line: no build for 4 s; PDF tab: the build lands' },
  // user 2026-11-19: "Environment align undefined (hello.tex:16)" stayed on the PDF while line 16 was a tabular and Findings said 0
  { kind: 'dated', name: 'pdf-banner-dated', text: '\\documentclass{article}\n\\begin{document}\nIn the\n\\begin{align}\nx\n\\end{align}\n\\end{document}\n',
    fixed: '\\documentclass{article}\n\\begin{document}\nIn the\n\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}\n\\end{document}\n',
    steps: 'hello.tex, auto compile off; a build of an undefined align fails; the text becomes a tabular: the banner and bar say "of an older text"; Compile: no banner' },
  // sweep 2026-11-19: Ctrl+Z at the Type caret did nothing, a key after an undo in the editor was refused
  { kind: 'typeundo', name: 'type-undo-redo', word: 'world', steps: 'hello.tex, Typeset; click "world", K; Ctrl+Z: gone; Ctrl+Shift+Z: back; Ctrl+Z, J: J types' },
  // sweep 2026-12-15: findings arriving while a file name was typed redrew the tree and committed half the name
  { kind: 'namebox', name: 'name-box-survives-findings', steps: 'hello.tex; New file…, type half a name before the first findings arrive: the box keeps it, Enter adds the whole name' },
  // sweep 2026-12-18: every redraw of the tree dropped the keyboard focus to the page
  { kind: 'tslist', name: 'typeset-lists-and-contents', steps: 'a contents list and nested lists in Typeset, no PDF built: the levels step to the right, a click on the contents line opens its heading' },
  { kind: 'treefocus', name: 'tree-focus-survives-findings', steps: 'hello.tex; focus its row in the file tree before the first findings arrive: the row keeps the focus' },
  // sweep 2026-12-15: the menu's Delete removed a file at once, the row's button asked first
  { kind: 'deletemenu', name: 'delete-menu-asks', steps: 'thesis.tex; context menu of chapter.tex, Delete: the file stays, its row asks "delete?"; click it: gone' },
  // sweep 2026-11-19: a click on a line number left the focus on the scroller, the next keys went nowhere
  { kind: 'gutterkey', name: 'gutter-click-keys', line: 3, steps: 'hello.tex; click line number 3, press W: W starts line 3' },
  // sweep 2026-11-19: a fix of chapter.tex from thesis.tex left the caret at the top, the note did not say where
  { kind: 'fixfile', name: 'fix-other-file', example: 'thesis.tex', finding: 'sec:cost', file: 'chapter.tex', line: '\\subsection{Cost}',
    steps: 'thesis.tex; Findings, Fix of "label sec:cost is never referenced": chapter.tex shown at the edit, the note names it' },
  // sweep 2026-11-19: `%` typed before \newcommand{\section}, then erased: the finding stayed gone until the next edit
  { kind: 'heldback', name: 'finding-after-pause', line: 3, key: '%',
    steps: 'hello.tex; type % at the start of line 3 (its finding goes), Backspace; once typing pauses the finding is back' },
  // sweep 2026-12-15: two settings changed in one frame, the first was lost
  { kind: 'cfgrace', name: 'settings-two-changes',
    steps: 'Settings > Playground; change font_size and flip lenses at once: both are kept' },
  // sweep 2026-12-15: the status bar kept a console command's result after another example opened
  { kind: 'stalestatus', name: 'status-after-example-switch',
    steps: 'macros.tex (runs explain, status "explain · exit 0"), then spacing.tex: the bar no longer names that command' },
  // user 2026-12-21: `satex lint --help` in the console printed "Usage: this.program lint"
  { kind: 'helpname', name: 'console-help-name', args: 'lint --help', steps: 'hello.tex; run `lint --help` in the console: its usage line says "satex lint"' },
  // user 2026-11-24: the finding card under a resting pointer flickered as runs came and went (each rewrote it)
  { kind: 'hoversteady', name: 'hover-finding-steady', line: 3, word: 'section',
    steps: 'hello.tex; rest the pointer on \\section of line 3 (already-defined) while three runs come and go: the card never hides or redraws its text; it offers Ignore here and Ignore in project' },
  // user 2026-11-19: "\toprule: not reached by the analysis" stayed on the card while booktabs was loaded and the status said Ready
  { kind: 'hoverlate', name: 'hover-after-load', text: '\\documentclass{article}\n\\begin{document}\nIn the\n\n\\begin{tabular}{llr}\n  \n  a & b & c \\\\\n\\end{tabular}\n\\end{document}\n',
    line: 6, keys: ['\\', 't', 'o', 'p', 'r', 'u', 'l'], word: '\\toprule', want: /booktabs\.sty:\d+/,
    steps: 'hello.tex; "\\toprul" Tab in a tabular (writes \\usepackage{booktabs}); the pointer on \\toprule during the run; once quiet the card is booktabs\' macro card (was: the busy note or "not reached" stayed)' },
];
