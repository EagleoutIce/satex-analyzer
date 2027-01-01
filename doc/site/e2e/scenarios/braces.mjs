export const LOADED = [
  { type: '\\usepack', name: '\\usepackage', args: 1 },
  { type: '\\textb', name: '\\textbf', args: 1 },
  { type: '\\subsectio', name: '\\subsection', args: 1 },
  { type: '\\includegraphic', name: '\\includegraphics', args: 1 },
  { type: '\\sectio', name: '\\section', args: 1 },
  { type: '\\captio', name: '\\caption', args: 1 },
  { type: '\\footnot', name: '\\footnote', args: 1 },
  { type: '\\re', name: '\\ref', args: 1 },
  { type: '\\newacrony', name: '\\newacronym', args: 3 },
  { type: '\\newcomman', name: '\\newcommand', args: 2 },
  { type: '\\labe', name: '\\label', args: 1 },
  { type: '\\begi', name: '\\begin', args: 1 },
  { type: '\\noinden', name: '\\noindent', args: 0 },
  { type: '\\maketitl', name: '\\maketitle', args: 0 },
];
export const INDEXED = [
  ...LOADED.filter((c) => /usepack|sectio|captio|footnot/.test(c.type)),
  { type: '\\includegraphic', name: '\\includegraphics', args: 1, load: '\\usepackage{graphicx}' },
  { type: '\\textcolo', name: '\\textcolor', args: 2, load: '{xcolor}' },
  { type: '\\toprul', name: '\\toprule', args: 0, load: '\\usepackage{booktabs}' },
  { type: '\\Blinddocumen', name: '\\Blinddocument', args: 0, load: '\\usepackage{blindtext}' },
];
const how = 'each command typed but its last letter, Tab at once or Enter on the shown item, "Q": in the first braces where the command must take an argument, after the bare name where it takes none';
export default [
  { kind: 'braces', name: 'braces-at-rest', from: 'rest', commands: LOADED, steps: `thesis.tex, nothing running; ${how}` },
  { kind: 'braces', name: 'braces-in-a-run', from: 'run', commands: LOADED, steps: `thesis.tex, a run going on; ${how}` },
  { kind: 'tabWaits', name: 'tab-before-list', held: 7000,
    steps: '\\usepack and Tab while the analyzer answers nothing for 7 s: the name at once, its braces once it does' },
  { kind: 'tabWaits', name: 'tab-list-of-the-text', held: 1000, listed: true,
    steps: '\\usepack typed while the list asked for at its \\ still comes, then Tab: \\usepackage (was: the list had \\usepack itself first, and Tab changed nothing)' },
  { kind: 'braces', name: 'braces-first-run', from: 'first', commands: LOADED, steps: `thesis.tex just opened, no run ended yet; ${how}` },
  { kind: 'braces', name: 'braces-next-visit', from: 'seed', commands: LOADED, steps: `thesis.tex opened again, no run ended yet; ${how}` },
  { kind: 'braces', name: 'braces-not-loaded', from: 'rest', commands: INDEXED, source: '\\documentclass{article}\n\\begin{document}\nA line.\n\n\\end{document}\n',
    steps: `a document without packages; ${how}, the package's load in the preamble` },
];
