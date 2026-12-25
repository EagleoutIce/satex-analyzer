import { FM, FIGURE, at } from './sources.mjs';

export default [
  // a double click on an image, a table or a drawing opens its widget as the editor's lens does (ui-34): the PDF view
  // by the box SyncTeX records on the site's last line, the Typeset view by the row of the site's lines
  ...[['pdf', 'PDF'], ['ts', 'Typeset']].flatMap(([view, V]) => [
    // in the PDF a point of the picture off its nodes' text, on the first arrow: a double click on a node's text types
    // into it (tikz-thesis), the drawing widget opens elsewhere in the picture
    { kind: 'dbl', view, name: `dbl-${view}-tikz`, file: 'chapter.tex', at: /\\end\{tikzpicture\}/, want: /view .*drawing/i, ...(view === 'pdf' ? { fx: 0.31, fy: 0.25 } : {}),
      steps: `thesis.tex, ${V} view; double-click the pipeline drawing of chapter.tex off its node texts: chapter.tex opens with its drawing widget` },
    { kind: 'dbl', view, name: `dbl-${view}-table`, file: 'chapter.tex', at: /\\end\{tabular\}/, want: /dialog/i,
      steps: `thesis.tex, ${V} view; double-click the measured-runs table of chapter.tex: chapter.tex opens with its table widget` },
    { kind: 'dbl', view, name: `dbl-${view}-image`, source: FIGURE, example: 'hello.tex', file: 'hello.tex', at: /\\includegraphics/, note: true, want: /dialog/i,
      steps: `a figure as hello.tex, ${V} view; double-click the image: its image dialog opens` },
    { kind: 'dbl', view, name: `dbl-${view}-forest`, source: FM, example: 'hello.tex', file: 'hello.tex', at: /\\end\{forest\}/, want: /view .*tree/i,
      steps: `the forest example as hello.tex, ${V} view; double-click the tree: its tree widget opens` },
    { kind: 'dbl', view, name: `dbl-${view}-text`, text: 'Literate',
      steps: `thesis.tex, ${V} view; double-click the word "Literate": no widget opens (text keeps its clicks)` },
  ]),
  // the Page layout widget opens only on a double click outside the text (user 2026-11-19): a single click in the left
  // margin or the header band of page 1 opens nothing, a double click opens it on the margins or the header tab
  { kind: 'dbl', view: 'pdf', name: 'dbl-pdf-margin', page: [0.05, 0.3], single: true, want: /view .*page layout/i,
    steps: 'thesis.tex, PDF view; click the left margin of page 1: nothing opens; double-click it: the Page layout widget opens' },
  { kind: 'dbl', view: 'pdf', name: 'dbl-pdf-head', page: [0.5, 0.04], single: true, want: /view .*page layout/i,
    steps: 'thesis.tex, PDF view; click the header band of page 1: nothing opens; double-click it: the Page layout widget opens' },
];
