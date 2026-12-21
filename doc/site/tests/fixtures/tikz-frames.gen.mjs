// Writes tikz-frames.json: seeded pictures with one node `n` under picture, scope, path and node keys (scale, xscale,
// rotate, shift, cm, slants, units, a style), each with the centre pdflatex puts it at (canvas cm, from
// `\pgfgetlastxy` after `\path (n.center)`). Run from a scratch directory: node <this file> <out.json>; needs pdflatex.
import { writeFileSync, readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
let seed = 1221;
const R = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648, pick = (l) => l[Math.floor(R() * l.length)];
const TF = ['scale=2', 'xscale=-1', 'yscale=0.5', 'rotate=30', 'shift={(1,0.5)}', 'xshift=1cm', 'yshift=-5mm', 'x=2cm', 'y=1.5cm', 'cm={1,0.2,0,1,(0.5,0)}', 'xslant=0.5', 'rotate around={45:(1,0)}', 'shift={(30:1)}', 'red', 'myscope', 'yshift=3'];
const keys = (n) => Array.from({ length: n }, () => pick(TF)).join(', ');
const AT = ['at (1,0.5)', 'at (10mm,-5mm)', '', 'at (-0.5,2)'], NO = ['', 'xshift=1cm', 'transform shape, xshift=5mm', 'yshift=-2mm', 'rotate=20'];
const STYLE = '\\tikzset{myscope/.style={scale=1.5, rotate=-10}}', cases = [];
for (let k = 0; k < 160; k++) {
  const pic = keys(Math.floor(R() * 2)), scopes = Array.from({ length: Math.floor(R() * 3) }, () => keys(1 + Math.floor(R() * 2)));
  const path = R() < 0.3 ? keys(1) : null, at = pick(AT), no = pick(NO);
  const node = path ? `\\draw[${path}] (0,0) node[${no}] (n) ${at} {};` : `\\node[${no}] (n) ${at} {};`;
  cases.push(`\\begin{tikzpicture}[${pic}]\n${scopes.reduceRight((inner, o) => `\\begin{scope}[${o}]\n${inner}\n\\end{scope}`, node)}\n\\end{tikzpicture}`);
}
const probe = (c, k) => c.replace('\\end{tikzpicture}', `\\path (n.center); \\pgfgetlastxy{\\xx}{\\yy}\\typeout{RES ${k}: \\xx, \\yy}\n\\end{tikzpicture}`);
writeFileSync('frames.tex', `\\documentclass{article}\n\\usepackage{tikz}\n${STYLE}\n\\begin{document}\n${cases.map(probe).join('\n')}\n\\end{document}\n`);
try { execFileSync('pdflatex', ['-interaction=nonstopmode', 'frames.tex'], { stdio: 'ignore' }); } catch {}
const res = new Map([...readFileSync('frames.log', 'utf8').matchAll(/RES (\d+): ([-\d.]+)pt, ([-\d.]+)pt/g)].map((m) => [+m[1], [+m[2], +m[3]].map((v) => +(v / 72.27 * 2.54).toFixed(4))]));
writeFileSync(process.argv[2], `{"style": ${JSON.stringify(STYLE)}, "cases": [\n${cases.map((c, k) => JSON.stringify([c, res.get(k)])).join(',\n')}\n]}\n`);
