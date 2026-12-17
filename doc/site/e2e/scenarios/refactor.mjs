// The refactor plugins on thesis.tex (kinds/refactor.mjs): wrap and unwrap a figure from the PDF, a display into an
// align and a word into a \newcommand from the editor's menu, each built and undone.
export default [
  { kind: 'refactor', name: 'refactor-thesis' },
  // a word dragged on the pages; a section moved from its outline row (menu, Alt+↓); an \input inlined from the editor
  { kind: 'move', name: 'move-pdf-drag' },
  { kind: 'move', name: 'move-outline' },
  { kind: 'move', name: 'move-inline' },
];
