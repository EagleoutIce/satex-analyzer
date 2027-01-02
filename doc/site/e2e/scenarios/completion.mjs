import { MARKUP, KINDS, is, after, at } from './sources.mjs';
import { LOADED, INDEXED } from './braces.mjs';

const ROWS = `(() => { const li = [...document.querySelectorAll('.cm-tooltip-autocomplete li')], h = new Set(li.map((x) => Math.round(x.getBoundingClientRect().height)));
  return li.length + ' rows, icons ' + li.filter((x) => x.querySelectorAll('.cm-math-symbol').length === 1 && !x.querySelector('.cm-completionIcon')).length + ', heights ' + h.size; })()`;

export default [
  { kind: 'user', example: 'hello.tex', name: 'complete-rows', do: [{ editor: '\\begin{document}', before: true }, { type: '\\se' }, { until: { sel: '.cm-tooltip-autocomplete li' }, ms: 15000 }, { rest: true }, { js: ROWS }],
    expect: [{ js: /^(\d+) rows, icons \1, heights 1$/ }],
    steps: 'hello.tex; type `\\se` in the editor: each row of the list has one icon cell and the rows are as high as each other (was: `ƒ` and a symbol on some rows, taller rows with argument chips)' },
  { name: 'fz-complete-fast', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\emp', 'Tab', 'Quokka'], speed: 'burst', settle: true, expect: () => null, contains: [/\\emph\{?Quokka/],
    steps: 'MARKUP; click the end of "second"; burst " \\emp", Tab, "Quokka": Tab before the list came still takes \\emph (was: the list never opened, `\\empQuokka`)' },
  { kind: 'complete', name: 'tc-src-command', keys: ['\\bibliographys', 'Tab', 'Quokka'], want: /\n\\bibliographystyle\{Quokka\}\n\\end\{document\}/,
    steps: 'thesis.tex; Enter on a new line before \\end{document} starts a run; type "\\bibliographys", Tab, "Quokka" during it: \\bibliographystyle{Quokka} (a command the text uses, with its braces) at once (was: Tab waited for the run, the keys after it lost)' },
  { kind: 'complete', name: 'tc-src-ref', keys: ['\\ref{eq:jo', 'Tab', ' Quokka'], want: /\n\\ref\{eq:join\} ?Quokka|\n\\ref\{eq:join Quokka\}/,
    steps: 'thesis.tex; a run going on; type "\\ref{eq:jo", Tab, " Quokka": the label eq:join from the last run, then the keys (was: no list until the run ended)' },
  { name: 'tc-type-command', example: 'thesis.tex', word: is('Literate'), src: /Literate/, keys: [' ', 'Pause', '\\NoCaseC', 'Tab', 'Quokka'], pauseMs: 900, speed: 'burst', settle: true, expect: () => null, contains: [/Literate \\NoCaseChange\{Quokka\}/],
    steps: 'thesis.tex, Type mode; click the end of "Literate"; a space starts a run; during it "\\NoCaseC", Tab, "Quokka": \\NoCaseChange{Quokka} (its argument typeset as is) from the kept list (was: Tab waited up to 9 s, the keys behind it)' },
  { name: 'tc-type-tab-order', example: 'thesis.tex', word: is('Literate'), src: /Literate/, keys: [' ', 'Pause', '\\NoCaseC', 'Tab', 'Quokka', '12', 'x'], pauseMs: 900, speed: 'burst', settle: true, expect: () => null, contains: [/Literate \\NoCaseChange\{Quokka12x\}/],
    steps: 'as tc-type-command with keys right behind the Tab: "Quokka", "12", "x" land in order inside the braces, none lost (the Tab waits for the server\'s list in the key queue, the keys wait behind it)' },
  { kind: 'complete', name: 'tc-src-textbf', keys: ['\\textb', 'Tab', 'Quokka'], want: /\n\\textbf\{Quokka\}\n\\end\{document\}/,
    steps: 'thesis.tex; a run going on; type "\\textb", Tab, "Quokka": \\textbf{Quokka} from the kept list, the caret in its braces (was: \\textbfQuokka, the lean list had no argument shape)' },
  { kind: 'complete', name: 'tc-src-sum-math', keys: ['\\(x - \\sum', 'Tab', '_i \\)'], want: /\n\\\(x - \\sum ?_i \\\)\)?\n/,
    steps: 'thesis.tex; a run going on; type "\\(x - \\sum", Tab, "_i \\)": \\sum taken in math (was: \\NeedsDocumentMetadata first, \\sum missing from the kept list)' },
  { kind: 'complete', name: 'tc-src-env-clean', keys: ['\\begin{itemize', '}', 'x', 'ArrowDown', 'ArrowDown', 'ArrowDown'], want: /\\begin\{itemize\}x\n\\end\{itemize\}/, clean: true, idle: true,
    steps: 'thesis.tex; a run going on; type "\\begin{itemize", "}" (its \\end follows), "x", then leave by ArrowDown: no snippet field or linked \\begin/\\end box stays drawn (was: boxes around {tikzpicture}, {document} and whole lines stayed, user 2026-11-19)' },
  { kind: 'complete', name: 'tc-src-end-brace', keys: ['\\end{tabu', 'Tab', '}'], want: /\n\\end\{tabular\}\n\\end\{document\}/,
    steps: 'thesis.tex; a run going on; type "\\end{tabu", Tab, "}": one } after tabular (was: \\end{tabular}}, user 2026-11-19)' },
  { kind: 'complete', name: 'tc-src-begin-brace', keys: ['\\begin{center', '}'], want: /\n\\begin\{center\}\n\\end\{center\}\n/,
    steps: 'thesis.tex; a run going on; type "\\begin{center", "}" (the editor closed the brace): \\begin{center} and its \\end, one } each (was: \\begin{center}} or \\end{center}})' },
  { name: 'tc-type-begin-arg', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\beg', 'Tab', 'cent', 'Tab', 'Quokka'], speed: 'human', settle: true, expect: () => null, contains: [/\\begin\{center\}\s*Quokka\s*\\end\{center\}/],
    steps: 'MARKUP, Type mode; click the end of "second"; type " \\beg", Tab (\\begin{|}: the environments open at once), "cent", Tab, "Quokka": a center environment around Quokka (was: no list in the braces, user 2026-11-19)' },
  { name: 'tc-type-textbf', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\textb', 'Tab', 'Quokka'], speed: 'burst', settle: true, expect: () => null, contains: [/a second \\textbf\{Quokka\}/],
    steps: 'MARKUP, Type mode; click the end of "second"; type " \\textb", Tab, "Quokka": \\textbf{Quokka} (was: \\textbfQuokka, its robust definition takes no argument itself)' },
  { name: 'tc-type-tab-before-list', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\textco', 'Tab', 'Q'], speed: 'burst', settle: true, noBuild: true, moves: true, expect: () => null, contains: [/a second \\textcolor\{Q\}\{\}/, /\\usepackage\{xcolor\}/],
    steps: 'MARKUP, Type mode; click the end of "second"; type " \\textco", Tab, "Q" faster than the list comes: \\textcolor of the unloaded xcolor (was: \\textcolonmonetary, the first kept name)' },
  { name: 'tc-type-textbf-run', example: 'thesis.tex', word: is('Literate'), src: /Literate/, keys: [' ', 'Pause', '\\textb', 'Tab', 'Quokka'], pauseMs: 900, speed: 'burst', settle: true, expect: () => null, contains: [/Literate \\textbf\{Quokka\}/],
    steps: 'thesis.tex, Type mode; click the end of "Literate"; a space starts a run; during it "\\textb", Tab, "Quokka": \\textbf{Quokka} from the kept list' },
  { name: 'tc-type-sum-math', source: KINDS, example: 'hello.tex', word: { word: ['n', 'n,'] }, src: /of \$n/, keys: [' - \\sum', 'Tab', ' k'], speed: 'burst', settle: true, expect: () => null, contains: [/\$n - \\sum k ?\$/],
    steps: 'KINDS, Type mode; click the math "n" in "A run of $n$ lines"; type " - \\sum", Tab, " k": $n - \\sum k$ (was: Tab took \\NeedsDocumentMetadata)' },
  // user 2026-11-19: `\\` at a row's end opened the list with `\greet` first and Enter wrote `\greet`; a `\` and one
  // non-letter are a whole name (tex.web §354), so Enter there is a new line
  { kind: 'complete', name: 'tc-src-forced-break', keys: ['a & b \\\\', 'Enter', 'c'], want: /\na & b \\\\\n\s*c\n/, keyMs: 400, idle: true,
    steps: 'thesis.tex; a run going on; type "a & b \\\\\\\\", Enter, "c": a new line after \\\\\\\\ (was: Enter took the list\'s first item, \\\\\\\\greet)' },
  { name: 'tc-type-align-loads', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\beg', 'Tab', 'alig', 'Tab', 'x'], speed: 'human', settle: true, expect: () => null, contains: [/\\usepackage\{amsmath\}/, /\\begin\{align\}\s*x\s*\\end\{align\}/],
    steps: 'MARKUP, Type mode; click the end of "second"; " \\beg", Tab, "alig", Tab, "x": an align around x and \\usepackage{amsmath} (was: no load, "Environment align undefined")' },
  { name: 'tc-type-load-keeps-caret', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\beg', 'Tab', 'alig', 'Tab', 'x'], speed: 'human', keyMs: [100, 140], settle: true, expect: () => null, contains: [/\\begin\{align\}\s*x\s*\\end\{align\}/],
    steps: 'MARKUP, Type mode at 100-140 ms a key; " \\beg", Tab, "alig", Tab, "x": x in the align after its package load is written (was: the caret dropped, x lost)' },
  { name: 'tc-type-begin-enter', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\begin', 'Enter', 'cent', 'Tab', 'Quokka'], speed: 'human', settle: true, expect: () => null, contains: [/\\begin\{center\}\s*Quokka\s*\\end\{center\}/],
    steps: 'MARKUP, Type mode; click the end of "second"; " \\begin", Enter, "cent", Tab, "Quokka": a center environment (was: Enter ended the paragraph after \\begin)' },
  { name: 'tc-type-ctrl-enter', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: ['Ctrl+Enter', 'Quokka'], speed: 'human', settle: true, expect: () => null, contains: [/a second\\\\\nQuokka/],
    steps: 'MARKUP, Type mode; click the end of "second"; Ctrl+Enter, "Quokka": `\\\\\\\\` and a new line before Quokka (was: Ctrl+Enter built the PDF, wrote nothing)' },
  { name: 'tc-type-enter-whole', source: MARKUP, example: 'hello.tex', word: is('second'), src: /a second/, keys: [' \\noindent', 'Enter', 'Quokka'], speed: 'human', settle: true, expect: () => null, contains: [/a second \\noindent\n+Quokka/],
    steps: 'MARKUP, Type mode; click the end of "second"; " \\noindent", Enter, "Quokka": a new paragraph after \\noindent (was: Enter took the item, no line)' },
  ...[...new Set([...LOADED.filter((c) => /subsectio|textb|labe|noinden/.test(c.type)), ...INDEXED])].map((c) => ({
    name: `tc-type-braces-${c.name.slice(1)}`, source: MARKUP,
    // `Q` is no file, colour or float to these and a load in the body is an error: the text is the check, not the build
    noBuild: /usepackage|caption|includegraphics|textcolor|toprule/.test(c.name),
    // a heading, a note or a page of filler is set away from where it is typed: the caret goes there as the build lands
    bolds: /textbf|section/.test(c.name),
    // (graphicx's and xcolor's loads set the paper from TeX's A4 to the class's letter: the whole page moves)
    // a footnote is set at 8pt, the clicked word at 10pt
    sizes: /footnote/.test(c.name) ? [1, 0.8] : undefined,
    moves: /section|footnote|Blinddocument|usepackage|caption|includegraphics|textcolor|toprule/.test(c.name), example: 'hello.tex', word: is('second'), src: /a second/, keys: [` ${c.type}`, 'Tab', c.args ? 'Q' : ' Q'], speed: 'human', settle: true, expect: () => null,
    contains: [new RegExp(`a second \\${c.name}${c.args ? `\\{Q\\}${'\\{\\}'.repeat(c.args - 1)}` : ' Q'}`), ...(c.load ? [new RegExp(`\\\\usepackage\\{${/\{(.*)\}/.exec(c.load)[1]}\\}`)] : [])],
    steps: `MARKUP, Type mode; click the end of "second"; " ${c.type}", Tab, "Q": ${c.args ? 'Q in the first braces' : 'the bare name, then Q'}${c.load ? ', the load in the preamble' : ''} (was: a name whose arguments no run had said yet was written bare)`,
  })),
];
