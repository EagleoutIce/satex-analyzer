// The Draw dialog's pad (kinds/draw.mjs): taps, strokes, undo and redo, at phone width and in the dark theme.
// `|` is the caret
const OWN = '\\documentclass{article}\n\\newcommand{\\al}{\\alpha}\n\\begin{document}\nText |\n\\end{document}\n';
export default [
  { kind: 'draw', name: 'draw-dot', check: 'dot',
    steps: 'hello.tex; open Draw a symbol, tap the pad once: a dot is inked (was: nothing drawn, so `\\cdot` and the dots of `÷` could not be drawn)' },
  { kind: 'draw', name: 'draw-undo', check: 'undo',
    steps: 'hello.tex; Draw a symbol, two strokes; Ctrl+Z leaves the first, Ctrl+Shift+Z brings the second back; Clear, then the undo button brings both back; the editor text never changes' },
  { kind: 'draw', name: 'draw-phone-dark', check: 'fit', size: [360, 740], theme: 'dark',
    steps: 'phone width 360 px, dark theme; Draw a symbol, one stroke: no sideways scroll, the tools and the pad inside the dialog, the ink light on the dark pad' },
  { kind: 'draw', name: 'draw-formula', check: 'formula',
    steps: 'hello.tex; Draw a symbol, the ∑ formula bar; Fraction, type a, Tab, type b, Superscript, type 2: the bar reads \\frac{a}{b^{2}} and draws it without empty boxes; Insert: \\(\\frac{a}{b^2}\\) at the cursor, nothing else changed, the dialog closes' },
  { kind: 'draw', name: 'draw-formula-phone', check: 'formula', size: [360, 740], theme: 'dark',
    steps: 'as draw-formula at phone width in the dark theme: the bar fits the dialog, no sideways scroll' },
  { kind: 'freehand', name: 'figure-freehand', check: 'figure',
    steps: 'a picture of two styled boxes; Edit drawing, D; a box, a circle, a triangle, an arrow from box to box (line, then its head), a bow; Ctrl+Z takes the bow back; the arrow as a Line and an Arrow again; Escape leaves the tool, not the dialog; Apply: the statements in the picture\'s own style, the rest untouched' },
  { kind: 'freehand', name: 'figure-freehand-dark', check: 'figure', theme: 'dark', size: [390, 800],
    steps: 'as figure-freehand at phone width, dark, with a finger' },
  { kind: 'draw', name: 'draw-formula-ink', check: 'ink', text: OWN,
    steps: 'a document with its own \\al for α; Draw a symbol, F; x² + 1/2 drawn and read, another reading and back, Ctrl+Z, put in; + √α after it, as \\sqrt{\\al}; Escape leaves the formula, its ink stays; Insert: one inline formula in the text' },
  { kind: 'draw', name: 'draw-formula-ink-dark', check: 'ink', text: OWN, theme: 'dark', size: [390, 800],
    steps: 'as draw-formula-ink at phone width, dark' },
  { kind: 'draw', name: 'draw-figure', check: 'figure', text: OWN,
    steps: 'a document with the caret in its text; Draw a symbol, Figure: the dialog closes, a tikzpicture stands at the caret and the figure editor opens with the pen on (D)' },
  { kind: 'draw', name: 'draw-figure-phone', check: 'figure', text: OWN, size: [360, 740],
    steps: 'as draw-figure at phone width: the Figure button fits the dialog, no sideways scroll' },
  { kind: 'draw', name: 'draw-rank', check: 'rank', top: 3,
    steps: 'hello.tex; Draw a symbol, draw α (in one stroke and in two), β, ∑, ∫, →, ∞, ∈, ⊂ plainly, one after another: each one\'s command is among the first three rows (was: α came after \faAndroid and \propto, β beyond 19)' },
];
