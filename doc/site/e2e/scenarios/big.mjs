export default [
  { kind: 'big', name: 'book-300-pages', timing: true, pages: 300, near: 16, key: 100, frame: 250, stall: 3000, drop: 20000 },
  { kind: 'asked', name: 'asked-during-a-run', pages: 150, answer: 1000 },
  { kind: 'offers', name: 'offers-in-every-state', example: 'thesis.tex', at: '\\section{Terms}', type: '\\usepack', first: 'usepackage', norm: 100, most: 1000 },
  // kinds/memory.mjs: 1600 to 1620 MiB at rest (2026-12-19: the analyzer's heap 500, one copy of the TeX tree and its
  // caches 310, the rest the browser, its compiled code and the page); one more copy of the tree or a second worker
  // kept is 300 and up, so 1900 fails on either. Copies per worker and run took 3200 to 3600.
  { kind: 'memory', name: 'tab-memory', rss: 1900, source: '\\documentclass{article}\n\\usepackage{forest}\n\\begin{document}\n\\section{Tree}\nA tree.\n\n\\begin{forest}\n  [Root [A] [B [B1] [B2]] [C]]\n\\end{forest}\n\\end{document}\n' },
];
