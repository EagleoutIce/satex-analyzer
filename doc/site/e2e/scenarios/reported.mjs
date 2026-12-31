const BLIND = '\\documentclass{article}\n\\usepackage{blindtext}\n\\begin{document}\nA line.\n\n\\end{document}\n';
const LINES = Array.from({ length: 150 }, (_, i) => `Line number ${i + 1} of the text.\n`).join('\n');
const offered = (ms) => `new Promise((r) => setTimeout(() => r([...document.querySelectorAll('.cm-tooltip-autocomplete li .cm-completionLabel')].map((x) => x.textContent).join(' ')), ${ms}))`;
const markedAfter = (text) => `new Promise((r) => { const t0 = performance.now(), look = () => { const dt = Math.round(performance.now() - t0);
  if ([...document.querySelectorAll('#play-editor [class*=cm-lintRange]')].some((x) => x.textContent.includes(${JSON.stringify(text)}))) r(dt); else if (dt > 20000) r('never'); else requestAnimationFrame(look); }; look(); })`;
const PLACE = `(() => { const v = document.querySelector('#play-pdf .pdf-pages').getBoundingClientRect(), y = v.top + v.height / 2; const i = [...document.querySelectorAll('#play-pdf .pdf-pages .pdf-page')].findIndex((e) => e.getBoundingClientRect().bottom >= y);
  const r = document.querySelectorAll('#play-pdf .pdf-pages .pdf-page')[i].getBoundingClientRect(); return i + 1 + ' ' + Math.round(10 * (y - r.top) / r.height); })()`;
const LINES_OF_CELL = `(() => { const nodes = [], walk = document.createTreeWalker(document.getElementById('play-typeset'), NodeFilter.SHOW_TEXT); for (let n; (n = walk.nextNode());) nodes.push(n);
  const all = nodes.map((n) => n.data).join(''), top = (w) => { let k = all.indexOf(w); if (k < 0) return null; for (const n of nodes) { if (k < n.length) { const r = document.createRange(); r.setStart(n, k); r.setEnd(n, k + 1); return Math.round(r.getBoundingClientRect().top); } k -= n.length; } };
  return top('first') === null ? 'no preview' : Math.abs(top('first') - top('fifth')) < 4 ? 'one line' : 'wrapped'; })()`;
const UNDER_A_SECOND = /^\d{1,3}$/;
const NEW_FILE = [{ click: { sel: '#play-upload' } }, { click: { sel: '#play-upmenu [data-pick=new]' } }, { wait: 300 }];
const PLAIN = '\\documentclass{article}\n\\begin{document}\n\\section{One}\nA line.\n\\end{document}\n';
const DECK = '\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\nOpening words.\n\\end{frame}\n\\begin{frame}\n\\only<1>{Early text.}\\only<2>{Late text.}\n\\end{frame}\n\\end{document}\n';

export default [
  { kind: 'user', name: 'u-babel-ngerman', pdf: true, source: '\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\nHeute ist der \\today.\n\\end{document}\n', word: { word: 'Heute' },
    do: [{ js: `satexPdfWords().map((w) => w[5]).join(' ')` }],
    expect: [{ noFinding: /./ }, { built: true }, { js: /\d\. (Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember) \d{4}/ }],
    steps: 'babel with ngerman, whose files are a set fetched on demand: no finding, the build has no error and \\today is German on the page (was: unknown option on the \\usepackage line, an English date)' },
  { kind: 'user', name: 'u-new-file-name-of-another-example', source: PLAIN,
    do: [...NEW_FILE, { type: 'chapter.tex' }, { key: 'Enter' }, { wait: 300 }, { js: `document.activeElement.className` }, { key: 'Escape' }, ...NEW_FILE, { type: 'mine' }, { key: 'Enter' }, { wait: 500 }, { type: 'Typed.' }],
    expect: [{ js: /^tnamebox$/ }, { has: /^Typed\.$/ }],
    steps: 'hello.tex; new file "chapter.tex", a name thesis.tex has: the box stays and says why; then "mine", and typing goes into it (was: no file, no reason shown, the keys lost)' },
  { kind: 'user', name: 'u-new-file-menu-whole', source: PLAIN,
    do: [{ click: { sel: '#play-upload' } }, { wait: 300 }, { js: `[...document.querySelectorAll('#play-upmenu [role=menuitem]:not([hidden])')].every((b) => { const r = b.getBoundingClientRect(); return [r.left + 2, r.right - 2].every((x) => b.contains(document.elementFromPoint(x, r.top + r.height / 2))); }) ? 'whole' : 'cut'` }],
    expect: [{ js: /^whole$/ }],
    steps: 'the + of the project tree: its menu is seen whole, over the editor (was: cut at the edge of the tree, one letter of each row left)' },
  { kind: 'user', name: 'u-upload-keeps-the-editor', source: PLAIN,
    do: [{ upload: { sel: '#play-files', file: 'doc/site/examples/macros.tex' } }, { wait: 1000 }, { js: `document.querySelector('[role=tab][aria-selected=true][data-name]').dataset.name + ' ' + !!document.querySelector('#play-files-tree [data-name="macros.tex"]')` }],
    expect: [{ js: /^hello\.tex true$/ }],
    steps: 'a file uploaded: listed in the tree, the editor stays on the document (was: it switched, the next keys went into the upload)' },
  { kind: 'user', name: 'u-card-goes-with-its-text', source: PLAIN,
    do: [{ hover: { src: '\\section', k: 3 } }, { until: { sel: '.tip-card', visible: true }, ms: 15000 }, { text: '\\documentclass{article}\n\\begin{document}\nAnother text.\n\\end{document}\n' }, { wait: 800 },
      { js: `String([...document.querySelectorAll('.tip-card')].some((e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true })))` }],
    expect: [{ js: /^false$/ }],
    steps: 'the card of \\section shown, then the whole text replaced: the card goes (was: it stayed over the new text and no other hover showed)' },
  { kind: 'user', name: 'u-beamer-step-of-the-caret', pdf: true, source: DECK, word: { word: ['1', 'Opening'] },
    do: [{ editor: 'Early' }, { until: { sel: '#play-pdf .pdf-frame .pdf-step' }, ms: 60000 }, { wait: 1500 }, { js: `self.__step = document.querySelector('#play-pdf .pdf-frame .pdf-step').textContent` },
      { text: '\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\nOne page.\n\\end{frame}\n\\end{document}\n' }, { build: true }, { js: `self.__step + ' ' + document.querySelector('.pdf-page-of').textContent` }],
    expect: [{ js: /^1\/2 \/ 1$/ }],
    steps: 'a frame of two overlay steps, the caret in the first one\'s text: that step is shown; then a deck of one page: the page field says / 1 (was: the last step always, the old page count)' },
  { kind: 'user', name: 'u-blinddocument-bare', source: BLIND, do: [{ editor: 'A line.' }, { key: 'Enter' }, { type: '\\Blindd' }, { until: { sel: '.cm-tooltip-autocomplete li' }, ms: 15000 }, { js: offered(300) }, { key: 'Enter' }, { wait: 300 }, { type: ' Q' }],
    expect: [{ js: /^Blinddocument( |$)/ }, { has: /\n\\Blinddocument Q\n/ }],
    steps: 'blindtext loaded; "\\Blindd": \\Blinddocument is offered first, Enter writes it bare (was: \\blindtext offered, \\Blinddocument not, or with braces it does not read)' },
  { kind: 'user', name: 'u-no-offers-in-no-argument', source: BLIND.replace('A line.', '\\Blinddocument'), do: [{ editor: '\\Blinddocument' }, { type: '{' }, { js: offered(1500) }],
    expect: [{ js: /^$/ }],
    steps: 'type "{" after \\Blinddocument, which reads no argument: nothing is offered (was: colors, TikZ keys and arrow tips)' },
  { kind: 'user', name: 'u-unknown-marked-soon', example: 'thesis.tex', do: [{ editor: '\\begin{document}' }, { key: 'Enter' }, { type: '\\usepack ' }, { js: markedAfter('\\usepack') }],
    expect: [{ js: UNDER_A_SECOND }],
    steps: 'thesis.tex; "\\usepack " in the text: marked as unknown within a second of the last key (was: after more than three)' },
  { kind: 'user', name: 'u-key-bold-plain-tex', source: '% !TeX program = pdftex\nAn example here.\n\\bye\n',
    do: [{ editor: 'An', before: true }, { chord: 'ArrowRight', mods: 8 }, { chord: 'ArrowRight', mods: 8 }, { chord: 'b' }, { wait: 500 }],
    expect: [{ not: /\\textbf/ }, { has: /\{\\bf An\} example here/ }],
    steps: 'a plain TeX document; select "An", Ctrl+B: {\\bf An}, what plain TeX has (was: \\textbf, undefined there)' },
  { kind: 'user', name: 'u-pdf-zoom-keeps-place', pdf: true, source: `\\documentclass{article}\n\\begin{document}\n${LINES}\n\\end{document}\n`, word: { word: ['1', 'number'] },
    do: [{ wheel: { sel: '#play-pdf .pdf-pages' }, dy: 3500 }, { wait: 500 }, { js: `(${`self.__place = ${PLACE}`})` }, ...Array(4).fill({ click: { sel: '#pdf-zoom-in' } }), { wait: 800 }, { js: `${PLACE} === self.__place ? 'kept' : self.__place + ' -> ' + ${PLACE}` }],
    expect: [{ js: /^kept$/ }],
    steps: 'a document of several pages, built; wheel to a later page, zoom in four times: the same part of the same page stands in the middle (was: another page, a hundred pages off in a long document)' },
  { kind: 'user', name: 'u-lstinline-is-code', example: 'thesis.tex', do: [{ click: { sel: '#play-files-tree .file[data-name="chapter.tex"]' } }, { wait: 1000 }, { editor: 'The same, inline: ' }, { wait: 500 },
      { js: `(() => { const line = [...document.querySelectorAll('#play-editor .cm-line')].find((l) => l.textContent.startsWith('The same, inline')), walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT), looks = new Set(); let at = 0;
        const from = line.textContent.indexOf('|') + 1, to = line.textContent.lastIndexOf('|');
        for (let n; (n = walk.nextNode());) { const a = at; at += n.length; if (at > from && a < to) { const s = getComputedStyle(n.parentElement); looks.add([s.color, s.fontStyle, s.fontWeight].join(' ')); } } return looks.size + ' ' + [...looks].some((l) => /italic/.test(l)); })()` }],
    expect: [{ js: /^1 false$/ }],
    steps: 'thesis.tex, chapter.tex: the text of \\lstinline|\\section{x} 100% & $| looks alike throughout, as code (was: a command, a comment in italics from the % on)' },
  { kind: 'user', name: 'u-tikz-edit-builds-fast', example: 'thesis.tex', do: [{ build: true }, { click: { sel: '#play-files-tree .file[data-name="chapter.tex"]' } }, { wait: 500 }, { editor: '{findings' }, { type: 's' }, { settle: true }, { build: true },
      { js: `(() => { let t0 = null; addEventListener('keydown', () => { t0 = performance.now(); }, { capture: true, once: true }); self.__drawn = new Promise((r) => { const look = () => { const dt = t0 === null ? 0 : Math.round(performance.now() - t0); if (t0 !== null && satexPdfWords().some((w) => w[5].includes('findingsss'))) r(dt); else if (dt > 60000) r('never'); else requestAnimationFrame(look); }; look(); }); return 'on'; })()` },
      { type: 's' }, { js: 'self.__drawn' }],
    expect: [{ js: /^(1?\d{1,3}|2000)$/ }],
    steps: 'thesis.tex, built; a letter in a node of the chapter\'s tikzpicture: the page shows it within 2 s (was: the check pressed Compile after the automatic build and waited for another page)' },
  { kind: 'user', name: 'u-click-behind-typed-caption', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nA text.\n\\begin{table}[ht]\n  \\centering\n  \\begin{tabular}{ll}a & b\\\\ c & d\\end{tabular}\n  \\caption{Some values as you know.}\n\\end{table}\n\\end{document}\n', word: { word: 'know.' },
    do: [{ pdf: 'know.', at: 'mid' }, { key: 'End' }, { type: ' They are like this.' },
      { until: 'drawn', ms: 30000 }, { settle: true }, { wait: 1500 }, { pdf: 'this.', at: 'end' }, { type: 'Q' }, { wait: 500 }],
    expect: [{ has: /\\caption\{Some values as you know\. They are like this\.Q\}/ }],
    steps: 'a table caption, built; click it, End, type a sentence; once built, click behind its last point and type Q: Q stands behind the point (was: everything shifted, the point not reachable)' },
  { name: 'caption-table', source: '\\documentclass{article}\n\\begin{document}\nA text.\n\\begin{table}[ht]\n  \\centering\n  \\begin{tabular}{ll}a & b\\\\ c & d\\end{tabular}\n  \\caption{Some values as you know}\n\\end{table}\n\\end{document}\n', example: 'hello.tex',
    word: { word: 'know' }, src: /know(?=\})/, keys: [' like Quokka'], marker: 'Quokka', endWord: { word: 'Quokka' }, forward: true,
    steps: 'a table caption; click its end, type " like Quokka": the echo keeps the caption one centered line, as the build sets it (was: the new words on a line of their own at the left margin)' },
  { kind: 'user', name: 'u-ts-wider-column', source: '\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{p{1.5cm}l}\nfirst second third fourth fifth & b\\\\\n\\end{tabular}\n\\end{document}\n',
    do: [{ click: { sel: '.side-tabs [data-panel=play-typeset]' } }, { wait: 800 }, { editor: 'p{1' }, { type: '1' }, { settle: true }, { wait: 500 },
      { js: LINES_OF_CELL }],
    expect: [{ js: /^one line$/ }],
    steps: 'a p{1.5cm} column, Typeset shown; the width made 11.5cm: the cell\'s five words stand on one line (was: no preview of the wider column)' },
  { kind: 'user', name: 'u-pdf-abstract-by-maketitle', pdf: true, source: '\\documentclass{amsart}\n\\title{A title}\n\\begin{document}\n\\begin{abstract}\nWe measure wombats here.\n\\end{abstract}\n\\maketitle\nThe text.\n\\end{document}\n', word: { word: 'wombats' },
    do: [{ pdf: 'wombats', at: 'end' }, { type: 'Q' }, { wait: 500 }],
    expect: [{ has: /We measure wombatsQ here/ }],
    steps: 'amsart keeps the abstract and \\maketitle sets it; click the end of its word "wombats", type Q: written in the abstract (was: the click went to \\maketitle)' },
  ...[['item', 'First', /^\\documentclass\{beamer\} ?\n[^]*> First main point[^]*\\end\{document\}\s*$/, /^/], ['title', 'Steps', /^\\documentclass\{beamer\} ?\n(?![^]*main)[^]*\{frame\}\{Steps\}/, /^Not typed here: “Steps” is not plain text/]].flatMap(([n, word, has, said]) => [false, true].map((built) => (
    { kind: 'user', name: `rep-slide-type-${n}${built ? '-building' : ''}`, example: 'slides.tex', pdf: true, word: { word }, do: [
      { editor: '\\documentclass', before: true }, ...(built ? [{ key: 'End' }, { type: ' ' }, { key: 'Home' }] : []), { pdf: word, soon: true }, { type: ' main' }, { wait: 500 },
      { js: `document.getElementById('play-toast').textContent` }],
    expect: [{ has }, { js: said }],
    steps: `slides.tex, the editor's cursor at its start${built ? ', an edit still compiling' : ''}: click "${word}" on the slide and type at once (was: once before \\documentclass, by a click on a hidden step of the frame)` }))),
];
