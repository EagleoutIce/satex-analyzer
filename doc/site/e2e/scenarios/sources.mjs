import { readFileSync } from 'node:fs';

export const filler = Array.from({ length: 46 }, (_, i) => `Filler line ${i} says w${i}a w${i}b w${i}c w${i}d w${i}e w${i}f.${i % 9 === 8 ? '\n' : ''}`).join('\n');
export const PAGEBREAK = `\\documentclass{article}\n\\begin{document}\n${filler}\n\\end{document}\n`;
export const MARKUP = `\\documentclass{article}\n\\begin{document}\n\\section{Plain Heading}\nPlain words with \\textbf{bold words} and \\emph{slanted words} here.\\footnote{A footnote text goes here.}\n\nMore plain text follows in a second paragraph.\n\\end{document}\n`;
export const BANG = `\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\greet{loool Das ist doch witzig oder?}\n$x_{42}+ 2 - 41$Generally I'd say this is nice wouldn't you!\nFoo bar baz ban chicken asmana \\greet{Walter}\n\\end{document}\n`;

export const FM = readFileSync(new URL('../../tests/fixtures/feature-model.tex', import.meta.url), 'utf8');

export const FIGURE = readFileSync(new URL('../fixtures/figure.tex', import.meta.url), 'utf8');

export const is = (s) => ({ word: s });
export const big = (s) => ({ word: s, minH: 12 });
export const lastOn1 = { match: '^w\\d+[a-f]\\.?$', page: 1, nth: -1 };
export const after = (s) => (text, w) => { const i = text.indexOf(s ?? w.replace(/[.,]$/, '')); return i < 0 ? -1 : i + (s ?? w.replace(/[.,]$/, '')).length; };

export const MAYBE = `\\documentclass{article}\n\\begin{document}\nToday \\ifnum\\pdfuniformdeviate 1440<720 good morning\\else good afternoon\\fi{} to you.\n\\end{document}\n`;
export const KINDS = `\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\section{Plain Heading}\nText above the float ends here.\n\\begin{figure}[h]\n\\centering\n\\tikz \\node[draw] {Nodetext};\n\\caption{Captioned words here}\n\\end{figure}\nWords with a note.\\footnote{Footnoted words here.}\n\\begin{itemize}\n\\item First item words\n\\item Second item words\n\\end{itemize}\n\\begin{tabular}{ll}\ncellword & other \\\\\n\\end{tabular}\n\nA run of $n$ lines.\n\\end{document}\n`;
// the start of the match's group (a group before the match's end too: `\$(n)\$`)
export const at = (re) => (t) => { const m = re.exec(t); return m ? m.index + m[0].lastIndexOf(m[1]) : -1; };
export const TITLES = Object.fromEntries(['article', 'report', 'book', 'scrartcl', 'scrreprt', 'amsart', 'beamer', 'custom', 'breaks', 'titlepage'].map((c) => [c, readFileSync(new URL(`../fixtures/titles/${c}.tex`, import.meta.url), 'utf8')]));
export const DEMO = "\\documentclass{article}\n\\usepackage[paperwidth=9cm,paperheight=6cm,margin=6mm]{geometry}\n\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta}\n\\definecolor{accent}{HTML}{0B3D91}\n\\tikzset{>=Stealth, thick,\n  box/.style={draw=accent, fill=accent!8,\n  rounded corners=3pt, minimum width=10mm}}\n\\newcommand{\\model}{TinyNet}\n\\begin{document}\n\\section{Results}\nWith \\model, the loss falls fast.\n\n\\begin{tikzpicture}[draw=accent]\n  \\node[box] (d) at (0,0) {data};\n  \\node[box] (m) at (2.6,-0.6) {\\model};\n  \\node[box] (l) at (5.2,0) {loss};\n  \\draw[->] (d) -- node[above] {train} (m);\n  \\draw[->] (m) -- (l);\n\\end{tikzpicture}\n\\end{document}\n";
