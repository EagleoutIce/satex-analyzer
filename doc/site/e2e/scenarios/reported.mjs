const BLIND = '\\documentclass{article}\n\\usepackage{blindtext}\n\\begin{document}\nA line.\n\n\\end{document}\n';
const LINES = Array.from({ length: 150 }, (_, i) => `Line number ${i + 1} of the text.\n`).join('\n');
const OFFERED = `[...document.querySelectorAll('.cm-tooltip-autocomplete li .cm-completionLabel')].map((x) => x.textContent).join(' ')`;
const markedAfter = (text) => `new Promise((r) => { const t0 = performance.now(), look = () => { const dt = Math.round((performance.now() - t0) / self.satexSlow);
  if ([...document.querySelectorAll('#play-editor [class*=cm-lintRange]')].some((x) => x.textContent.includes(${JSON.stringify(text)}))) r(dt); else if (dt > 20000) r('never'); else requestAnimationFrame(look); }; look(); })`;
const PLACE = `(() => { const v = document.querySelector('#play-pdf .pdf-pages').getBoundingClientRect(), y = v.top + v.height / 2; const i = [...document.querySelectorAll('#play-pdf .pdf-pages .pdf-page')].findIndex((e) => e.getBoundingClientRect().bottom >= y);
  const r = document.querySelectorAll('#play-pdf .pdf-pages .pdf-page')[i].getBoundingClientRect(); return i + 1 + ' ' + Math.round(10 * (y - r.top) / r.height); })()`;
const LINES_OF_CELL = `(() => { const nodes = [], walk = document.createTreeWalker(document.getElementById('play-typeset'), NodeFilter.SHOW_TEXT); for (let n; (n = walk.nextNode());) nodes.push(n);
  const all = nodes.map((n) => n.data).join(''), top = (w) => { let k = all.indexOf(w); if (k < 0) return null; for (const n of nodes) { if (k < n.length) { const r = document.createRange(); r.setStart(n, k); r.setEnd(n, k + 1); return Math.round(r.getBoundingClientRect().top); } k -= n.length; } };
  return top('first') === null ? 'no preview' : Math.abs(top('first') - top('fifth')) < 4 ? 'one line' : 'wrapped'; })()`;
const UNDER_A_SECOND = /^\d{1,3}$/;
const NEW_FILE = [{ click: { sel: '#play-upload' } }, { click: { sel: '#play-upmenu [data-pick=new]' } }];
const PLAIN = '\\documentclass{article}\n\\begin{document}\n\\section{One}\nA line.\n\\end{document}\n';
const DECK = '\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\nOpening words.\n\\end{frame}\n\\begin{frame}\n\\only<1>{Early text.}\\only<2>{Late text.}\n\\end{frame}\n\\end{document}\n';

const STARS = '\\documentclass{article}\n\\newcommand\\stark[1]{\\textbf{#1}}\n{\\catcode`\\*=13 \\gdef*#1*{\\stark{#1}}}\n\\newcommand\\setze[1]{#1}\n\\begin{document}\nEin *Token*.\n\n{\\catcode`\\*=13 Ein *Token*.}\n\n\\setze{\\catcode`\\*=13 Ein *Token*.}\n\\end{document}\n';
const TYPESET = { do: { press: { sel: '.side-tabs [data-panel=play-typeset]' } } };
/** What the worker says from now on, changed by `f(e.data, sent)`: false holds it back; `sent`: the analyzer messages by `req`. */
const HEARD = (f) => ({ js: `(() => { const post = Worker.prototype.postMessage, sent = new Map();
  Worker.prototype.postMessage = function (m, ...rest) { if (m?.type === 'lsp') sent.set(m.req, m.message);
    if (m?.type === 'lsp' && !this.__heard) { const heard = this.__heard = this.onmessage; this.onmessage = (e) => (${f})(e.data, sent) === false || heard.call(this, e); } return post.call(this, m, ...rest); }; })()` });
/** The views of the file shown that say they wait. */
const WAITING = `(() => { const h = satexHealth(); return h.views.filter((v) => v[3]).map((v) => v[0]).join(' ') + (/Ein Token/.test(document.getElementById('typeset-body').textContent.replace(/\\*/g, '')) ? '' : ' no rows'); })()`;

export default [
  { kind: 'user', name: 'u-views-rest-while-others-run', example: 'thesis.tex', stepMs: 90000,
    do: [TYPESET, HEARD(`(d, sent) => { const m = d.type === 'lsp' && sent.get(d.req); return !(m?.method === 'satex/analyze' && !m.params.first && (self.__others = true)); }`),
      // the run held back never ends: no step waits for the page's rest
      { text: STARS, rest: false }, { js: `satexWait(() => self.__others, 60000).then((ok) => ok ? 'held' : 'never held')`, rest: false }, { editor: '\\setze', rest: false }, { js: `satexWait(() => !${WAITING}, 2500)`, rest: false }, { js: `satexHealth().running + ' ' + ${WAITING}`, rest: false }],
    expect: [{ js: /^1 $/ }],
    steps: 'thesis.tex replaced by a text that inputs no chapter; its files run on their own once the page is quiet: while they do, click \\setze: no view of the shown text waits (was: "Ready.", and the bar over the Typeset view ran on)' },
  { kind: 'user', name: 'u-views-rest-after-a-dropped-question', example: 'thesis.tex', stepMs: 90000,
    do: [TYPESET, HEARD(`(d, sent) => { if (d.type !== 'lsp' && d.type !== 'note') return true; d.out = d.out.filter((m) => m.method !== 'satex/typesetRows');
        const m = d.out.find((m) => m.id !== undefined); if (!self.__dropped && m && sent.get(d.req)?.method === 'satex/typeset') { self.__dropped = true; m.result = null; m.dropped = true; } return true; }`),
      { text: STARS }, { settle: true }, { js: `satexWait(() => !${WAITING}, 1500)` }, { js: `!!self.__dropped + ' ' + ${WAITING}` }],
    expect: [{ js: /^true $/ }],
    steps: 'a run whose rows are asked for, the question dropped by a stopped run: asked again, the rows show and the bar ends (was: never asked again, the bar ran for ever)' },
  { kind: 'user', name: 'u-explain-rests-after-an-edit', source: STARS,
    do: [{ do: { select: { from: '\\setze', to: '\\setze' } } }, { until: { sel: '#explain-body', text: 'setze' }, ms: 10000 }, { editor: 'Ein *Token*' }, { type: ' x' }, { settle: true }, { js: `satexWait(() => !${WAITING}, 1500)` }, { js: `${WAITING} + /setze/.test(document.getElementById('explain-body').textContent)` }],
    expect: [{ js: /^true$/ }],
    steps: 'the caret on \\setze, then text typed elsewhere: its card is of the new text once that has run (was: dimmed as of an older text until the next command)' },
  { kind: 'user', name: 'u-label-list-of-a-wrapper', source: '\\documentclass{article}\n\\newcommand\\siehe[1]{\\ref{sec:#1}}\n\\newcommand\\abschnitt[2]{\\section{#1}\\label{sec:#2}}\n\\begin{document}\n\\abschnitt{Token}{token}\n\\abschnitt{Expansion}{expansion}\nMehr in \\siehe{}\n\\end{document}\n',
    do: [{ editor: 'Mehr in \\siehe{' }, { chord: ' ' }, { until: { sel: '.cm-tooltip-autocomplete li[aria-selected]' }, ms: 30000 }, { rest: true },
      { js: `(() => { const li = [...document.querySelectorAll('.cm-tooltip-autocomplete li')], bg = (e) => getComputedStyle(e).backgroundColor; return li.slice(0, 2).map((e) => e.innerText.replace(/\\s+/g, ' ').trim()).join(', ') + ' ' + li.some((e) => e.querySelector('.cm-math-symbol')?.checkVisibility()) + ' ' + (bg(li[0]) !== bg(li[1])); })()` }],
    expect: [{ js: /^expansion §2: Expansion, token §1: Token false true$/ }],
    steps: 'the list of a reference made by a command of the user: each label with its number and title, no empty column for symbols (was: an indent of an icon\'s width)' },
  { kind: 'user', name: 'u-babel-ngerman', pdf: true, source: '\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\nHeute ist der \\today.\n\\end{document}\n', word: { word: 'Heute' },
    do: [{ js: `satexPdfWords().map((w) => w[5]).join(' ')` }],
    expect: [{ noFinding: /./ }, { built: true }, { js: /\d\. (Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember) \d{4}/ }],
    steps: 'babel with ngerman, whose files are a set fetched on demand: no finding, the build has no error and \\today is German on the page (was: unknown option on the \\usepackage line, an English date)' },
  { kind: 'user', name: 'u-new-file-name-of-another-example', source: PLAIN,
    do: [...NEW_FILE, { type: 'chapter.tex' }, { key: 'Enter' }, { js: `document.activeElement.className` }, { key: 'Escape' }, ...NEW_FILE, { type: 'mine' }, { key: 'Enter' }, { type: 'Typed.' }],
    expect: [{ js: /^tnamebox$/ }, { has: /^Typed\.$/ }],
    steps: 'hello.tex; new file "chapter.tex", a name thesis.tex has: the box stays and says why; then "mine", and typing goes into it (was: no file, no reason shown, the keys lost)' },
  { kind: 'user', name: 'u-new-file-menu-whole', source: PLAIN,
    do: [{ click: { sel: '#play-upload' } }, { js: `[...document.querySelectorAll('#play-upmenu [role=menuitem]:not([hidden])')].every((b) => { const r = b.getBoundingClientRect(); return [r.left + 2, r.right - 2].every((x) => b.contains(document.elementFromPoint(x, r.top + r.height / 2))); }) ? 'whole' : 'cut'` }],
    expect: [{ js: /^whole$/ }],
    steps: 'the + of the project tree: its menu is seen whole, over the editor (was: cut at the edge of the tree, one letter of each row left)' },
  { kind: 'user', name: 'u-upload-keeps-the-editor', source: PLAIN,
    do: [{ upload: { sel: '#play-files', file: 'doc/site/examples/macros.tex' } }, { until: { sel: '#play-files-tree [data-name="macros.tex"]' }, ms: 1000 }, { rest: true }, { js: `document.querySelector('[role=tab][aria-selected=true][data-name]').dataset.name + ' ' + !!document.querySelector('#play-files-tree [data-name="macros.tex"]')` }],
    expect: [{ js: /^hello\.tex true$/ }],
    steps: 'a file uploaded: listed in the tree, the editor stays on the document (was: it switched, the next keys went into the upload)' },
  { kind: 'user', name: 'u-card-goes-with-its-text', source: PLAIN,
    do: [{ hover: { src: '\\section', k: 3 } }, { until: { sel: '.tip-card', visible: true }, ms: 15000 }, { text: '\\documentclass{article}\n\\begin{document}\nAnother text.\n\\end{document}\n' }, { js: `satexWait(() => ![...document.querySelectorAll('.tip-card')].some((e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true })), 800)` },
      { js: `String([...document.querySelectorAll('.tip-card')].some((e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true })))` }],
    expect: [{ js: /^false$/ }],
    steps: 'the card of \\section shown, then the whole text replaced: the card goes (was: it stayed over the new text and no other hover showed)' },
  { kind: 'user', name: 'u-beamer-step-of-the-caret', pdf: true, source: DECK, word: { word: ['1', 'Opening'] },
    do: [{ editor: 'Early' }, { until: { sel: '#play-pdf .pdf-frame .pdf-step' }, ms: 60000 }, { rest: true }, { js: `self.__step = document.querySelector('#play-pdf .pdf-frame .pdf-step').textContent` },
      { text: '\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\nOne page.\n\\end{frame}\n\\end{document}\n' }, { build: true }, { js: `self.__step + ' ' + document.querySelector('.pdf-page-of').textContent` }],
    expect: [{ js: /^1\/2 \/ 1$/ }],
    steps: 'a frame of two overlay steps, the caret in the first one\'s text: that step is shown; then a deck of one page: the page field says / 1 (was: the last step always, the old page count)' },
  { kind: 'user', name: 'u-error-of-no-engine', example: 'hello.tex',
    do: [{ settle: true }, { js: `(() => { const box = document.getElementById('play-kernel'), seen = self.__engines = []; const look = () => { const e = box.selectedOptions[0].textContent; if (seen.at(-1) !== e) seen.push(e); requestAnimationFrame(look); }; look(); return seen.join(); })()` },
      { text: '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\newcommand{\\subsection}{Oops}\n\\begin{document}\n\\greet{world}\n\\end{document}\n' }, { settle: true },
      { js: `self.__engines.join(' > ')` }],
    expect: [{ js: /^pdfTeX$/ }, { finding: /already defined/ }],
    steps: 'hello.tex with an error of its own that every engine has (\\subsection defined twice): it stays on pdfTeX (was: XeTeX, LuaTeX and back, each a download and a restart, for half a minute)' },
  { kind: 'user', name: 'u-beamer-type-in-title', pdf: true, source: `\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Results}\n${Array.from({ length: 9 }, (_, i) => `Line ${i + 1} of the slide.`).join('\n')}\n\\end{frame}\n\\end{document}\n`, word: { word: 'Results' },
    do: [{ pdf: 'Results', at: 'end' }, { until: 'caret', ms: 30000 }, { type: ' today' }],
    expect: [{ has: /\\begin\{frame\}\{Results today\}\nLine 1 / }],
    steps: 'a slide of nine lines, built; click the end of its title, type " today": it goes into the title (was: "not plain text where it was read", no caret)' },
  { kind: 'user', name: 'u-blinddocument-bare', source: BLIND, do: [{ editor: 'A line.' }, { key: 'Enter' }, { type: '\\Blindd' }, { until: { sel: '.cm-tooltip-autocomplete li' }, ms: 15000 }, { pace: 200 }, { js: OFFERED }, { key: 'Enter' }, { type: ' Q' }],
    expect: [{ js: /^Blinddocument( |$)/ }, { has: /\n\\Blinddocument Q\n/ }],
    steps: 'blindtext loaded; "\\Blindd": \\Blinddocument is offered first, Enter writes it bare (was: \\blindtext offered, \\Blinddocument not, or with braces it does not read)' },
  { kind: 'user', name: 'u-no-offers-in-no-argument', source: BLIND.replace('A line.', '\\Blinddocument'), do: [{ editor: '\\Blinddocument' }, { type: '{' }, { quiet: 1500, what: 'something offered', not: { sel: '.cm-tooltip-autocomplete li' } }, { js: OFFERED }],
    expect: [{ js: /^$/ }],
    steps: 'type "{" after \\Blinddocument, which reads no argument: nothing is offered (was: colors, TikZ keys and arrow tips)' },
  { kind: 'user', name: 'u-unknown-marked-soon', example: 'thesis.tex', do: [{ editor: '\\begin{document}' }, { key: 'Enter' }, { type: '\\usepack ' }, { js: markedAfter('\\usepack') }],
    expect: [{ js: UNDER_A_SECOND }],
    steps: 'thesis.tex; "\\usepack " in the text: marked as unknown within a second of the last key (was: after more than three)' },
  { kind: 'user', name: 'u-key-bold-plain-tex', source: '% !TeX program = pdftex\nAn example here.\n\\bye\n',
    do: [{ editor: 'An', before: true }, { chord: 'ArrowRight', mods: 8 }, { chord: 'ArrowRight', mods: 8 }, { chord: 'b' }],
    expect: [{ not: /\\textbf/ }, { has: /\{\\bf An\} example here/ }],
    steps: 'a plain TeX document; select "An", Ctrl+B: {\\bf An}, what plain TeX has (was: \\textbf, undefined there)' },
  { kind: 'user', name: 'u-pdf-zoom-keeps-place', pdf: true, source: `\\documentclass{article}\n\\begin{document}\n${LINES}\n\\end{document}\n`, word: { word: ['1', 'number'] },
    do: [{ wheel: { sel: '#play-pdf .pdf-pages' }, dy: 3500 }, { js: `(${`self.__place = ${PLACE}`})` }, ...Array(4).fill({ click: { sel: '#pdf-zoom-in' } }), { js: `${PLACE} === self.__place ? 'kept' : self.__place + ' -> ' + ${PLACE}` }],
    expect: [{ js: /^kept$/ }],
    steps: 'a document of several pages, built; wheel to a later page, zoom in four times: the same part of the same page stands in the middle (was: another page, a hundred pages off in a long document)' },
  { kind: 'user', name: 'u-ts-enter-keeps-the-paragraph-above', example: 'thesis.tex',
    do: [{ do: { press: { sel: '.side-tabs [data-panel=play-typeset]' } } }, { do: { toggle: { sel: '#ts-type', want: true } } }, { settle: true }, { until: { sel: '#typeset-body p.ts .ts-text' }, ms: 60000 },
      { js: `(() => { self.__bad = null; const look = () => { const t = [...document.querySelectorAll('#typeset-body p.ts:not(.ts-typed) .ts-text')].map((e) => e.innerText.replace(/\\s+/g, ' ')).find((x) => /show code and /.test(x)); if (t && !/ a picture\\.$/.test(t.trim())) self.__bad ??= t; requestAnimationFrame(look); }; look(); return 'on'; })()` },
      { click: { range: '#typeset-body', text: 'picture.', dx: 6 } }, { key: 'Enter' }, { type: 'A new paragraph.' }, { settle: true }, { js: `String(self.__bad)` }],
    expect: [{ js: /^null$/ }, { has: /a picture\.\n\nA new paragraph\.\n/ }],
    steps: 'Typeset view: click the end of a paragraph, Enter, type "A new paragraph.": the paragraph above stays as it is in every frame (was: "show code and a new paragraph..", "picture." gone)' },
  { kind: 'user', name: 'u-lstinline-is-code', example: 'thesis.tex', do: [{ click: { sel: '#play-files-tree .file[data-name="chapter.tex"]' } }, { editor: 'The same, inline: ' },
      { js: `(() => { const line = [...document.querySelectorAll('#play-editor .cm-line')].find((l) => l.textContent.startsWith('The same, inline')), walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT), looks = new Set(); let at = 0;
        const from = line.textContent.indexOf('|') + 1, to = line.textContent.lastIndexOf('|');
        for (let n; (n = walk.nextNode());) { const a = at; at += n.length; if (at > from && a < to) { const s = getComputedStyle(n.parentElement); looks.add([s.color, s.fontStyle, s.fontWeight].join(' ')); } } return looks.size + ' ' + [...looks].some((l) => /italic/.test(l)); })()` }],
    expect: [{ js: /^1 false$/ }],
    steps: 'thesis.tex, chapter.tex: the text of \\lstinline|\\section{x} 100% & $| looks alike throughout, as code (was: a command, a comment in italics from the % on)' },
  { kind: 'user', name: 'u-tikz-edit-builds-fast', example: 'thesis.tex', do: [{ build: true }, { click: { sel: '#play-files-tree .file[data-name="chapter.tex"]' } }, { editor: '{findings' }, { type: 's' }, { settle: true }, { build: true },
      { js: `(() => { let t0 = null; addEventListener('keydown', () => { t0 = performance.now(); }, { capture: true, once: true }); self.__drawn = new Promise((r) => { const look = () => { const dt = t0 === null ? 0 : Math.round((performance.now() - t0) / self.satexSlow); if (t0 !== null && satexPdfWords().some((w) => w[5].includes('findingsss'))) r(dt); else if (dt > 60000) r('never'); else requestAnimationFrame(look); }; look(); }); return 'on'; })()` },
      { type: 's' }, { js: 'self.__drawn' }],
    expect: [{ js: /^(1?\d{1,3}|2000)$/ }],
    steps: 'thesis.tex, built; a letter in a node of the chapter\'s tikzpicture: the page shows it within 2 s (was: the check pressed Compile after the automatic build and waited for another page)' },
  { kind: 'user', name: 'u-click-behind-typed-caption', pdf: true, source: '\\documentclass{article}\n\\begin{document}\nA text.\n\\begin{table}[ht]\n  \\centering\n  \\begin{tabular}{ll}a & b\\\\ c & d\\end{tabular}\n  \\caption{Some values as you know.}\n\\end{table}\n\\end{document}\n', word: { word: 'know.' },
    do: [{ pdf: 'know.', at: 'mid' }, { key: 'End' }, { type: ' They are like this.' },
      { until: 'drawn', ms: 30000 }, { settle: true }, { pdf: 'this.', at: 'end' }, { type: 'Q' }],
    expect: [{ has: /\\caption\{Some values as you know\. They are like this\.Q\}/ }],
    steps: 'a table caption, built; click it, End, type a sentence; once built, click behind its last point and type Q: Q stands behind the point (was: everything shifted, the point not reachable)' },
  { name: 'caption-table', source: '\\documentclass{article}\n\\begin{document}\nA text.\n\\begin{table}[ht]\n  \\centering\n  \\begin{tabular}{ll}a & b\\\\ c & d\\end{tabular}\n  \\caption{Some values as you know}\n\\end{table}\n\\end{document}\n', example: 'hello.tex',
    word: { word: 'know' }, src: /know(?=\})/, keys: [' like Quokka'], marker: 'Quokka', endWord: { word: 'Quokka' }, forward: true,
    steps: 'a table caption; click its end, type " like Quokka": the echo keeps the caption one centered line, as the build sets it (was: the new words on a line of their own at the left margin)' },
  { kind: 'user', name: 'u-ts-wider-column', source: '\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{p{1.5cm}l}\nfirst second third fourth fifth & b\\\\\n\\end{tabular}\n\\end{document}\n',
    do: [{ click: { sel: '.side-tabs [data-panel=play-typeset]' } }, { editor: 'p{1' }, { type: '1' }, { settle: true },
      { js: LINES_OF_CELL }],
    expect: [{ js: /^one line$/ }],
    steps: 'a p{1.5cm} column, Typeset shown; the width made 11.5cm: the cell\'s five words stand on one line (was: no preview of the wider column)' },
  { kind: 'user', name: 'u-pdf-abstract-by-maketitle', pdf: true, source: '\\documentclass{amsart}\n\\title{A title}\n\\begin{document}\n\\begin{abstract}\nWe measure wombats here.\n\\end{abstract}\n\\maketitle\nThe text.\n\\end{document}\n', word: { word: 'wombats' },
    do: [{ pdf: 'wombats', at: 'end' }, { type: 'Q' }],
    expect: [{ has: /We measure wombatsQ here/ }],
    steps: 'amsart keeps the abstract and \\maketitle sets it; click the end of its word "wombats", type Q: written in the abstract (was: the click went to \\maketitle)' },
  ...[['item', 'First', /^\\documentclass\{beamer\} ?\n[^]*> First main point[^]*\\end\{document\}\s*$/, /^/], ['title', 'Steps', /^\\documentclass\{beamer\} ?\n(?![^]*main[^]*main)[^]*\{frame\}\{Steps main\}[^]*\\end\{document\}\s*$/, /^$/]].flatMap(([n, word, has, said]) => [false, true].map((built) => (
    { kind: 'user', name: `rep-slide-type-${n}${built ? '-building' : ''}`, example: 'slides.tex', pdf: true, word: { word }, do: [
      { editor: '\\documentclass', before: true }, ...(built ? [{ key: 'End' }, { type: ' ' }, { key: 'Home' }] : []), { pdf: word, soon: true }, { type: ' main' },
      { js: `document.getElementById('play-toast').textContent` }],
    expect: [{ has }, { js: said }],
    steps: `slides.tex, the editor's cursor at its start${built ? ', an edit still compiling' : ''}: click "${word}" on the slide and type at once (was: once before \\documentclass, by a click on a hidden step of the frame)` }))),
];
