// Clicks and keys in the Typeset view of leapyear.tex (kinds/user.mjs): its last rows set an undecided arm (`[not]`,
// the clock unknown) and an unknown value (⟨?⟩). Every click places the caret in the source or explains, never throws
// (a page error fails each step), and typed text deletes again, before and after the run lands.

// a failure's toast (if shown) and the source line up to the Type caret (`|` after it)
const WHERE = `(() => { const c = self.satexPdfCaret?.(), t = satexHealth().text, at = c?.own, s = document.getElementById('play-toast');
  const line = (k) => t.slice(t.lastIndexOf('\\n', k - 1) + 1, k) + '|';
  return (s?.classList.contains('on') && /fail|Not typed|Waiting|no source place/.test(s.textContent) ? 'toast:' + s.textContent + ' ' : '') + (at != null ? 'caret:' + line(at) : 'no caret');
})()`;
// the editor's line number at its cursor
const EDITOR = `satexTest.run({ carets: true }).then((c) => 'editor line ' + satexHealth().text.slice(0, c.editor).split('\\n').length)`;
// the maybe layer on: undecided arms drawn in their row
const MAYBE = { js: `(() => { const b = document.querySelector('#typeset-layers [data-layer=maybe]'); if (b && !b.checked) b.click(); return 1; })()` };
const TS = { do: { press: { sel: '.side-tabs [data-panel=play-typeset]' } } }, TYPE = { do: { toggle: { sel: '#ts-type', want: true } } };
// the row of the undecided `\tleapy`, by its choice
const ROW36 = '#typeset-body p.ts:has(.ts-choice) .ts-text';
const base = { kind: 'user', example: 'leapyear.tex' };

export default [
  // Tab in the editor indents, so the panels were out of reach by keys: F6 goes to the selected panel tab and back
  { kind: 'user', example: 'hello.tex', name: 'key-panes', do: [{ js: `document.querySelector('.cm-content').focus(), 1` }, { key: 'F6' }, { js: `window.__k = [document.activeElement.getAttribute('role')], 1` }, { key: 'ArrowRight' }, { js: `__k.push(document.activeElement.getAttribute('aria-selected')), 1` }, { key: 'F6' }, { js: `__k.join() + ',' + document.activeElement.classList.contains('cm-content')` }],
    expect: [{ js: /^tab,true,true$/ }],
    steps: 'hello.tex; F6 from the editor lands on the panel tab row, an arrow key moves along the tabs, F6 returns to the editor (was: the panels could not be reached by keys)' },
  // a heading's label chip (`sec:intro`) sits in the row's DOM: its text never joins the clicked word ("Introsec")
  { kind: 'user', example: 'rerun.tex', name: 'ts-heading-label', do: [TS, { wait: 400 }, { click: { range: '#typeset-body .ts-bf', text: 'Intro', dx: -4 } }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\\section\{Intr?o?\|/ }],
    steps: 'rerun.tex; Typeset view, click in `Intro` of the heading `1 Intro \\label{sec:intro}`: the caret goes into `\\section{Intro}` (was: "Introsec has no source place in the run")' },
  // text a user macro sets again (`\twice{ab}` -> abab): each copy is written at the call's argument
  { kind: 'user', example: 'macros.tex', name: 'ts-macro-repeat', do: [TS, { wait: 400 }, { click: { range: '#typeset-body p.ts .ts-text', text: 'abab', dx: -4 } }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\\twice\{a?b?\|/ }],
    steps: 'macros.tex; Typeset view, click in `abab` set by `\\twice{ab}`: the caret goes into the call\'s argument (was: "comes from code satex cannot place in your files")' },
  { ...base, name: 'ts-arm-click', do: [TS, TYPE, MAYBE, { wait: 400 }, { click: { range: '#typeset-body .ts-choice', text: 'not', dx: -4 } }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\s*\\def\\tleapy\{no?\|$/ }],
    steps: 'leapyear.tex; Typeset view, Type on, maybe layer on; click in the undecided arm `not` of line 36: the caret goes into `\\def\\tleapy{not }` (was: "can\'t access property undefined", the row read without its characters)' },
  { ...base, name: 'ts-arm-start', do: [TS, TYPE, MAYBE, { wait: 400 }, { click: { range: '#typeset-body .ts-choice', text: 'n', dx: -6 } }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\s*\\def\\tleapy\{\|$/ }],
    steps: 'click before the arm `not`: the caret at the start of the definition\'s `not` (was: before the `\\ckleapyear` call, the space before the arm counted outside the output)' },
  { ...base, name: 'ts-arm-double', do: [TS, TYPE, MAYBE, { wait: 400 }, { click: { range: '#typeset-body .ts-choice', text: 'not', dx: -4 }, double: true }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\s*\\def\\tleapy\{no?\|$/ }],
    steps: 'a double click on the arm: no page error, the caret in the definition' },
  { ...base, name: 'ts-macro-word', do: [TS, TYPE, MAYBE, { wait: 400 }, { click: { range: ROW36, text: 'year', dx: -4 } }, { wait: 400 }, { js: WHERE }],
    expect: [{ js: /^caret:\s*The ye?a?\|$/ }],
    steps: 'click in `year` of line 36, text of the `\\ckleapyear` body: the caret in the body (was: the same throw)' },
  { ...base, name: 'ts-unknown-click', do: [TS, TYPE, MAYBE, { wait: 400 }, { click: { sel: '#typeset-body .ts-note[title]' } }, { wait: 400 }, { js: EDITOR }],
    expect: [{ js: /^editor line 36$/ }],
    steps: 'click on the unknown value (⟨?⟩, or typed as ⟨1970 to 9999⟩ where the run knows its range, whose note had no title and so no click): its note explains it, the editor goes to its row\'s source line (36)' },
  { ...base, name: 'ts-type-delete', do: [{ ts: '1996' }, { type: '99' }, { key: 'Backspace' }, { key: 'Backspace' }, { wait: 300 }, { js: WHERE }],
    expect: [{ has: /\\ckleapyear\{1996\}/ }, { not: /19969/ }, { js: /^caret:\\ckleapyear\{1996\|$/ }],
    steps: 'click after 1996 of line 30, type 99, Backspace twice: the source is as before' },
  { ...base, name: 'ts-type-click-delete', do: [{ ts: '1996' }, { type: '99' }, { click: { range: '#play-typeset', text: '199699', dx: -1 } }, { key: 'Backspace' }, { key: 'Backspace' }, { wait: 300 }, { js: WHERE }],
    expect: [{ has: /\\ckleapyear\{1996\}/ }, { not: /19969/ }, { js: /^caret:\\ckleapyear\{1996\|$/ }],
    steps: 'type 99 into 1996, click at once after the typed digits (shown pending, the run not landed), Backspace twice: the digits go (was: "has no source place in the run", the caret gone)' },
  { ...base, name: 'ts-click-shifted', stepMs: 2000, do: [TS, TYPE, { wait: 400 }, { editor: '\\def', before: true }, { do: { insert: { at: '\\def', k: 0, text: '%\n%\n%\n' } }, pause: 0 }, { click: { range: '#play-typeset', text: '1996', dx: -1 } }, { type: '7' }, { wait: 300 }, { js: WHERE }],
    expect: [{ has: /\\ckleapyear\{19967\}/ }, { js: /^caret:\\ckleapyear\{19967\|$/ }],
    steps: 'three lines added at the top, then at once a click after 1996 and a key: the rows\' lines are moved by the edit, the caret is placed without waiting for the run (was: "Waiting for the analysis to read this text…")' },
  { ...base, name: 'pdf-click-shifted', pdf: true, stepMs: 2000, do: [{ editor: '\\def', before: true }, { do: { insert: { at: '\\def', k: 0, text: '%\n%\n%\n' } }, pause: 0 }, { click: { word: '1996', fx: 0.95 } }, { type: '7' }, { wait: 300 }, { js: WHERE }],
    expect: [{ has: /\\ckleapyear\{19967\}/ }, { js: /^caret:\\ckleapyear\{19967\|$/ }],
    steps: 'PDF view built, three lines added at the top, then at once a click after 1996 on the page and a key: SyncTeX\'s line is moved by the edit, the caret placed at once (was: "Waiting for the analysis to read this text…" until a run and build that never came)' },
  { ...base, name: 'ts-after-pdf-select', pdf: true, do: [{ select: '1990' }, { ts: '1996' }, { type: '9' }, { key: 'Backspace' }, { wait: 300 }, { js: WHERE }],
    expect: [{ has: /\\ckleapyear\{1990\}/ }, { has: /\\ckleapyear\{1996\}/ }, { js: /^caret:\\ckleapyear\{1996\|$/ }],
    steps: 'a word selected in the PDF, then a click and keys in the Typeset view: the keys go to the caret (was: they erased the PDF selection\'s 1990, or "the selection is not found")' },
  // user 2026-12-15 (chapter.tex): keys beside \sqcup in an align were refused ("q is not plain text where it was read"):
  // a display's rows are set at its end, so the char's place is read from the run, and that place in math was refused
  { kind: 'user', example: 'hello.tex', source: '\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nJoining keeps both:\n\\begin{align}\n  m(p \\sqcup q) &= m(p) \\cup m(q)\\\\\n  |m(p \\sqcup q)| &\\le |m(p)| + |m(q)| .\n\\end{align}\n\\end{document}\n', name: 'ts-math-sqcup', do: [TS, TYPE, { wait: 6000 }, { ts: 'q' }, { type: 'x' }, { wait: 300 }, { js: `(${WHERE}) + ' || ' + document.getElementById('play-toast').textContent` }],
    expect: [{ has: /\\sqcup qx\)/ }, { js: /^caret:  m\(p \\sqcup qx\| \|\| $/ }],
    steps: 'an align with m(p ⊔ q); Typeset view, click after the first q, type x: x lands after q (was: "q is not plain text where it was read")' },
  // a rebuild keeps the pages where the viewer scrolled them: the typed line moved 66 px in the build, and the pages
  // followed it though the caret was out of sight (user 2026-12-15, thesis glossary)
  { kind: 'user', name: 'pdf-scroll-kept-on-rebuild', pdf: true, example: 'thesis.tex', word: { word: 'Glossary' }, stepMs: 120000,
    do: [{ pdf: 'Glossary', at: 'end' }, { wait: 300 }, { wheel: { word: 'Glossary' }, dy: -700 }, { wait: 600 },
      { js: `(() => { const l = document.querySelector('#play-pdf .pdf-pages'); window.__s0 = l.scrollTop; return 'at ' + l.scrollTop; })()` },
      { type: 'zz' }, { wait: 25000 }, { js: `(() => { const l = document.querySelector('#play-pdf .pdf-pages'); return 'moved ' + Math.round(l.scrollTop - window.__s0); })()` }],
    expect: [{ js: /^moved -?[0-3]$/ }],
    steps: 'thesis.tex built, a click at the end of "Glossary", the page list scrolled up, two letters typed, the rebuild landed: the list is where it was (was: jumped)' },
];
