// A book (kinds/big.mjs): a generated document of about `pages` pages typed in, built, scrolled; a build dropped.
// `near`: the pages that may hold layers or images at once (those around the view). Bounds in ms: `key` and `frame`
// count in the perf tier, a frame over `stall` fails anywhere; `drop`: the small build after a dropped big one.
export default [
  { kind: 'big', name: 'book-300-pages', pages: 300, near: 16, key: 100, frame: 250, stall: 3000, drop: 20000 },
  // kinds/big.mjs `asked`: a click's question `into` ms into a run of the whole book, answered within `answer` ms
  { kind: 'asked', name: 'asked-during-a-run', pages: 150, into: 1500, answer: 1000 },
  // kinds/big.mjs `offers`: the list after a `\` in every state of the page (user 2026-12-24: "if autocomplete needs more than a second it is trash")
  { kind: 'offers', name: 'offers-in-every-state', example: 'thesis.tex', at: '\\section{Terms}', type: '\\usepack', first: 'usepackage', norm: 100, most: 1000 },
  // kinds/memory.mjs: 1600 to 1620 MiB at rest (2026-12-19: the analyzer's heap 500, one copy of the TeX tree and its
  // caches 310, the rest the browser, its compiled code and the page); one more copy of the tree or a second worker
  // kept is 300 and up, so 1900 fails on either. Copies per worker and run took 3200 to 3600.
  { kind: 'memory', name: 'tab-memory', rss: 1900, source: '\\documentclass{article}\n\\usepackage{forest}\n\\begin{document}\n\\section{Tree}\nA tree.\n\n\\begin{forest}\n  [Root [A] [B [B1] [B2]] [C]]\n\\end{forest}\n\\end{document}\n' },
];
