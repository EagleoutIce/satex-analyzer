// Edits in the views whose place, shown text and undo must be the source's own (kinds/user.mjs): what the page shows at the
// caret is compared with the source line, right after the key and at rest.

// the source line up to the Type caret and the shown row up to the place the caret is drawn at, added to those seen so far
const AT = { js: `(() => { const t = satexHealth().text, at = self.satexPdfCaret?.()?.own, bar = document.querySelector('#typeset-body .pdf-caret')?.getBoundingClientRect();
  let near = null;
  for (const box of bar ? document.querySelectorAll('#typeset-body p.ts .ts-text') : []) {
    const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    for (let n, before = 0; (n = walk.nextNode()); before += n.length) for (let i = 0; i <= n.length; i++) {
      const r = document.createRange(); r.setStart(n, i);
      const c = r.getClientRects()[0];
      if (c && Math.abs(c.left - bar.left) < 1 && c.top < bar.bottom && c.bottom > bar.top) near = box.textContent.slice(0, before + i);
    }
  }
  (window.__seen ??= []).push([at == null ? 'no caret' : t.slice(t.lastIndexOf('\\n', at - 1) + 1, at), near?.replaceAll('\\u200b', '') ?? 'at no character']);
  return JSON.stringify(window.__seen);
})()` };
/** All of `AT`'s answers in order, exactly. */
const seen = (...all) => ({ js: new RegExp(`^${JSON.stringify(all).replace(/[\\^$.*+?()[\]{}|]/g, '\\$&')}$`) });
const TYPE = [{ do: { press: { sel: '.side-tabs [data-panel=play-typeset]' } } }, { do: { toggle: { sel: '#ts-type', want: true } } }, { settle: true }, { wait: 400 }];
const doc = (body, preamble = '') => `\\documentclass{article}\n${preamble}\\begin{document}\n${body}\n\\end{document}\n`;
const LIST = doc('Hello.\n\\begin{itemize}\n  \\item First apple\n  \\item Second banana\n\\end{itemize}');
const undo = { chord: 'z' }, redo = { chord: 'z', mods: 10 };
const base = { kind: 'user', example: 'hello.tex' };

export default [
  { ...base, name: 'pe-item-enter', source: LIST, do: [...TYPE, { ts: 'First apple' }, { key: 'Enter' }, { type: 'new' }, AT, { settle: true }, { wait: 600 }, AT],
    expect: [{ has: /\\item First apple\n {2}\\item new\n {2}\\item Second/ }, { js: /^\[(\["  \\\\item new","(• )?new"\],?){2}\]$/ }],
    steps: 'Typeset view, Enter at the end of an item, a word typed: the new item has its row and the caret is in it, at once and at rest (was: the item above showed the new item\'s text, for good)' },
  { ...base, name: 'pe-accents', source: doc("Schr\\\"odinger and caf\\'e au lait."), do: [...TYPE, { ts: 'café' }, { type: 'zy' }, AT, { key: 'Backspace' }, AT, { key: 'Backspace' }, { key: 'Backspace' }, AT, { settle: true }, { wait: 600 }, AT],
    expect: [{ has: /caf au lait/ }, seen(...[["\\'ezy", 'ézy'], ["\\'ez", 'éz'], ['', ''], ['', '']].map(([a, b]) => [`Schr\\"odinger and caf${a}`, `Schrödinger and caf${b}`]))],
    steps: 'Typeset view, a word with accent commands: letters typed and erased beside é, the third Backspace takes the accent and its letter, the row and its caret follow each key (was: refused, or the word shown doubled)' },
  { ...base, name: 'pe-undo-redo', source: doc('Hello world.'), do: [...TYPE, { ts: 'Hello' }, { type: ' big' }, { wait: 900 }, { type: ' red' }, undo, AT, undo, AT, redo, redo, AT, { settle: true }, { wait: 600 }, AT],
    expect: [{ has: /Hello big red world/ }, seen(...['Hello big', 'Hello', 'Hello big red', 'Hello big red'].map((t) => [t, t]))],
    steps: 'Typeset view, two bursts typed, both taken back and done again: each step is the editor\'s own history, and the view shows its text and caret' },
  { ...base, name: 'pe-formula-caret', source: doc('Given $\\alpha + \\sum_{i=1}^{n} i$ we go.'), do: [...TYPE, { ts: ' we' }, ...Array(4).fill({ key: 'ArrowLeft' }), { type: 'k' }, AT, { settle: true }, { wait: 600 }, AT],
    expect: [{ has: /\^\{n\} ik\$ we/ }, { js: /^\[(\["[^"]*\{n\} ik","Given [^"]*ik"\],?){2}\]$/ }],
    steps: 'Typeset view, a letter typed at the end of a formula with limits: the caret stands behind it (was: at the row\'s start)' },
  { ...base, name: 'pe-pdf-formula-caret', pdf: true, word: { word: 'lait,' }, source: doc('Two au lait, so $x_{ab}+1$ is math.'),
    do: [{ pdf: 'is', at: 'start' }, ...Array(5).fill({ key: 'ArrowLeft' }), { type: 'y' }, { wait: 6000 },
      { js: `(() => { const t = satexHealth().text, w = satexPdfWords().find((v) => v[5] === 'aby'), e = document.querySelector('#play-pdf .pdf-page img'), r = e.getBoundingClientRect(), c = document.querySelector('#play-pdf .pdf-caret').getBoundingClientRect();
        const off = Math.round(c.left - r.left - w[3] * r.width / (e.naturalWidth * 72 / satexPdfWordIndex().dpi));
        return t.slice(t.indexOf('$'), self.satexPdfCaret().own) + ' ' + (Math.abs(off) <= 2 ? 'behind y' : off + ' px off'); })()` }],
    expect: [{ has: /x_\{aby\}\+1/ }, { js: /^\$x_\{aby behind y$/ }],
    steps: 'PDF view, a letter typed at the end of a subscript, the build landed: the caret stands behind it (was: at the formula\'s end)' },
  { ...base, name: 'pe-heading-enter', source: doc('\\section{Opening Words}\\label{sec:a}\nPlain words.'), do: [...TYPE, { ts: 'Words' }, { key: 'Enter' }, { type: 'More' }, AT, { settle: true }],
    expect: [{ has: /\\section\{Opening Words\}\\label\{sec:a\}\n\nMore\n\nPlain/ }, seen(['More', 'More'])],
    steps: 'Enter at a heading\'s end: the new paragraph starts behind its label (was: the label moved to the new paragraph)' },
  { ...base, name: 'pe-title-enter', source: doc('\\maketitle\nPlain words.', '\\title{A Study of Quiet Things}\n\\author{Ada}\n'), do: [...TYPE, { ts: 'Quiet Things' }, { key: 'Enter' }, { wait: 300 }],
    expect: [{ has: /\\title\{A Study of Quiet Things\}\n\\author\{Ada\}\n\\begin/ }],
    steps: 'Enter at the end of the title: nothing is written into the preamble' },
];
