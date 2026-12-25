// The pages in motion under an edit (kinds/motion.mjs): keys before the caret stands, a landing, a picture's node, a
// page typed on before its first draw, a list item or a table row the build lacks.
const doc = (body, pre = '') => `\\documentclass{article}\n${pre}\\begin{document}\n${body}\\end{document}\n`;
const line = (i) => `Paragraph ${i} carries plain words over a few rows, so that a page holds several of them and the pages below are out of sight.\n\n`;
const many = (n) => Array.from({ length: n }, (_, i) => line(i + 1)).join('');
const LIST = '\\section{Lists}\n\\begin{itemize}\n\\item alpha item\n\\item bravo item\n\\end{itemize}\n';
export default [
  { kind: 'motion', name: 'motion-keys-before-caret', example: 'thesis.tex', unread: true, word: { word: 'Student' }, keys: [' Jr of the lab'], has: 'Student Jr of the lab', still: true,
    steps: 'the thesis just built and not yet read by the analysis: a click after "Student" and keys with spaces at once: the keys wait for the caret and reach the source, the pages never scroll (was: they went to the page, space scrolled it away, the text was lost)' },
  { kind: 'motion', name: 'motion-landing-one-image', source: doc(LIST + many(12)), word: { word: 'bravo' }, keys: [], edit: ['Paragraph 1 carries', 'Paragraph 1, grown by so many words that every row under it moves down the page by one, carries'],
    steps: 'the page holds the caret, the editor grows a paragraph, the build lands with every row below moved: at no frame two builds are drawn on one page (was: the old page faded over the new one, its whole text doubled)' },
  { kind: 'motion', name: 'motion-item-pdf', source: doc(LIST + many(3)), word: { word: 'item' }, keys: ['Enter', 'next'], row: ['next', 'alpha'], has: 'alpha item\n\\\\item next',
    steps: 'Enter and "next" after the first item in the page: the word shows at once on a row of its own, over nothing (was: unseen or over "alpha", the next item pulled up)' },
  { kind: 'motion', name: 'motion-item-editor', source: doc(LIST + many(3)), at: 'bravo item', keys: ['Enter', '\\item charlie'], row: ['charlie', 'bravo'], has: 'bravo item\n\\\\item charlie',
    steps: 'an item typed in the editor: until the build lands it stands below the item before it (was: on its row, the text after the list pulled along)' },
  { kind: 'motion', name: 'motion-item-table-row', source: doc('A table.\n\n\\begin{table}[h]\n\\centering\n\\begin{tabular}{lrr}\nName & Lines & Cost \\\\\nalpha & 800 & 1.6 \\\\\nbravo & 320 & 6.7 \\\\\n\\end{tabular}\n\\caption{Measured runs of the tool}\n\\end{table}\n\n' + many(2)), at: '6.7 \\\\', keys: ['Enter', 'memo & 12 & 2.5 \\\\'], never: '&', has: 'memo & 12 & 2\\.5',
    steps: 'a row typed into a table in the editor: until the build lands the preview never shows its source (was: "memo & 12 & 2.5" over the last row)' },
  { kind: 'motion', name: 'motion-tikz-node-keeps-row', source: doc('A picture:\n\n\\begin{tikzpicture}\n\\node[draw] (a) {start};\n\\node[draw] (b) at (3,0) {stop};\n\\draw[->] (a) -- (b);\n\\end{tikzpicture}\n', '\\usepackage{tikz}\n'), word: { word: 'start' }, keys: ['ed'], keeps: 'stop', has: '\\{started\\}',
    steps: 'typing into a TikZ node: the other node and the connector are never covered (was: the two nodes read as one row, "stop" moved and the line between was erased)' },
  { kind: 'motion', name: 'motion-type-before-first-draw', source: doc(many(90)), scrollTo: 3, word: { word: 'Paragraph', page: 3 }, keys: [' quokka zebu wombat emu koala dingo'], drawnMs: 700,
    steps: 'page 3 scrolled to and typed on at once, without a pause: it is drawn as fast as a page not typed on (was: held blank by the typing)' },
];
