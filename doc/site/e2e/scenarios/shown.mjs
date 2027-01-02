const LOREM = 'The river ran slowly past the old mill where nobody had worked for years. A narrow path followed the water down to the village, and in summer the children walked there every single day to swim near the wooden bridge.';
const RULE = '\\rule{3cm}{1cm}';
const doc = (cls, pre, body) => `\\documentclass${cls}\n${pre}\n\\begin{document}\n${body}\n\\end{document}\n`;
const MID = ' quokka', END = ' quokka zephyr';
const back = (n) => Array(n).fill('Ctrl+Backspace');
const LONG = ' walrus badger falcon marmot gazelle ocelot';
const text = (words) => LOREM.replace('nobody', words[0]).replace('wooden bridge', words[1]);

const TABLE = doc('{article}', '\\usepackage{array,tabularx}',
    'Above the table.\n\\begin{center}\n\\begin{tabular}{|l|c|r|p{3cm}|}\n\\hline\napple & mid & zed & one two three \\\\\napricot & lamp & zinc & a cell of several words that wraps twice \\\\\n\\hline\n\\end{tabular}\n\\end{center}\n\\noindent\\begin{tabularx}{9cm}{|l|X|}\n\\hline\nleft & a stretching cell of words that goes on and on \\\\\n\\hline\n\\end{tabularx}\n\nBelow the tables.');
/** At each word, two words typed whose last letters come after the build of the others (`half`, kinds/shown.mjs). */
const halfWords = (...words) => words.map((word) => ({ place: word, word, steps: [END], half: 4 }));

export default [
  // (a build after each word: TeX stretches some of these lines, and the next preview reads its spaces off them)
  { kind: 'shown', name: 'shown-stretched', source: doc('{article}', '\\title{A Study of Rivers}\\author{An Author}\\date{}',
    `\\maketitle\n\\section{The upper valley}\n${text(['someone', 'timber gate'])}`),
    places: [{ place: 'word by word', word: 'someone', steps: [MID, ...LONG.trim().split(' ').map((w) => ` ${w}`)] }] },
  { kind: 'shown', name: 'shown-text', source: doc('{article}', '\\newtheorem{claim}{Claim}\n\\title{A Study of Rivers}\\author{An Author}\\date{}',
    `\\maketitle\n\\section{The upper valley}\n${text(['someone', 'timber gate'])}\n\n{\\raggedright ${text(['anyone', 'marble arch'])}\\par}\n\n\\begin{center}\nA centred sentence about lanterns\n\\end{center}\n\\begin{itemize}\n\\item A pebble in the stream\n\\item ${text(['everyone', 'granite pier'])}\n\\end{itemize}\n\\begin{quote}\n${text(['noone', 'copper dome'])}\n\\end{quote}\n\\begin{claim}\nEvery harbour has a beacon\n\\end{claim}`),
    places: [
      { place: 'title', word: 'Rivers', steps: [END] },
      { place: 'section', word: 'valley', steps: [END] },
      { place: 'justified, middle', word: 'someone', steps: [MID, LONG] },
      { place: 'justified, end', word: 'gate.', steps: [END] },
      { place: 'ragged, middle', word: 'anyone', steps: [MID] },
      { place: 'ragged, end', word: 'arch.', steps: [END] },
      { place: 'centred line, end', word: 'lanterns', steps: [END, [LONG, LONG], back(12)] },
      { place: 'item, end', word: 'stream', steps: [END] },
      { place: 'item, middle', word: 'everyone', steps: [MID] },
      { place: 'quote, middle', word: 'noone', steps: [MID] },
      { place: 'quote, end', word: 'dome.', steps: [END] },
      { place: 'theorem, end', word: 'beacon', steps: [END] },
    ], steps: 'words typed in and after a title, section heading, justified, ragged and centred text, an item, a quote, a theorem' },
  { kind: 'shown', name: 'shown-caption', source: doc('{article}', '',
    `Above the figure.\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{Measured runs of the engine on generated documents}\n\\end{figure}\n\nBetween the figures.\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{${text(['someone', 'timber gate'])}}\n\\end{figure}\n\nA word\\footnote{A remark about lanterns.} below them.\n\n\\noindent\\begin{minipage}{6cm}\n${text(['noone', 'copper dome'])}\n\\end{minipage}`),
    places: [
      { place: 'caption short, middle', word: 'engine', steps: [MID, back(1)] },
      { place: 'caption short, end', word: 'documents', steps: [END, LONG, back(7)] },
      { place: 'caption long, middle', word: 'someone', steps: [MID] },
      { place: 'caption long, end', word: 'gate.', steps: [END] },
      { place: 'footnote, end', word: 'lanterns.', steps: [END] },
      { place: 'minipage, middle', word: 'noone', steps: [MID] },
      { place: 'minipage, end', word: 'dome.', steps: [END] },
    ], steps: 'words typed in captions of one and more lines, one turning into two and back, a footnote and a minipage' },
  { kind: 'shown', name: 'shown-caption-classes', source: doc('{scrartcl}', '\\usepackage[margin=1cm,labelfont=bf]{caption}',
    `Above the figure.\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{Measured runs of the engine on generated documents}\n\\end{figure}\n\nBelow.\n\\captionsetup{justification=raggedright,singlelinecheck=false}\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{${text(['someone', 'timber gate'])}}\n\\end{figure}`),
    places: [
      { place: 'caption with a margin, end', word: 'documents', steps: [END, LONG, back(7)] },
      { place: 'ragged caption, middle', word: 'someone', steps: [MID] },
      { place: 'ragged caption, end', word: 'gate.', steps: [END] },
    ], steps: 'captions as the caption package sets them: a margin, a bold label, ragged lines' },
  { kind: 'shown', name: 'shown-table', source: TABLE,
    places: [
      { place: 'cell l', word: 'apple', steps: [MID] },
      { place: 'cell c', word: 'lamp', steps: [MID] },
      { place: 'cell r', word: 'zinc', steps: [MID] },
      { place: 'cell p, end', word: 'three', steps: [END] },
      { place: 'cell p, middle', word: 'several', steps: [MID] },
      { place: 'cell X, middle', word: 'stretching', steps: [MID] },
    ], steps: 'a word typed into a cell of each column type' },
  { kind: 'shown', name: 'shown-table-half', source: TABLE, places: halfWords('apple', 'lamp', 'zinc', 'three', 'several', 'stretching'),
    steps: 'the last letters of a word typed into a cell of each column type as the build of its first ones lands: the whole word stays in its cell (was: the first letters beside it, or the word where the table stood before)' },
  { kind: 'shown', name: 'shown-rows-half', source: doc('{article}', '',
    `\\title{A short title}\\author{Nobody}\\maketitle\n\\section{Heading of the part}\nText above.\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{Measured runs of the engine}\n\\end{figure}\n\\begin{center}\nA centred line of text.\n\\end{center}\nA word\\footnote{A remark about lanterns.} below them.`),
    places: halfWords('short', 'Heading', 'engine', 'centred', 'lanterns.', 'above.'),
    steps: 'the same in a title, a heading, a caption, a centred line, a footnote and plain text' },
  { kind: 'shown', name: 'shown-columns', source: doc('[twocolumn]{article}', '',
    `${text(['someone', 'timber gate'])}\n\n${LOREM}\n\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{Runs of the engine}\n\\end{figure}\n\nLast words here.`),
    places: [
      { place: 'column, middle', word: 'old', steps: [MID] },
      { place: 'column, end', word: 'gate.', steps: [END] },
      { place: 'column caption, end', word: 'engine', steps: [END, LONG, back(7)] },
    ], steps: 'words typed in narrow columns and their caption' },
  // (the caption ends in a space, as a build taken while typing has it: its box holds the space, the words stand left of the middle)
  { kind: 'shown', name: 'shown-caption-space', source: doc('[twocolumn]{article}', '',
    `${LOREM}\n\n\\begin{figure}[ht]\n\\centering ${RULE}\n\\caption{Runs of the engine quokka zephyr }\n\\end{figure}\n\nLast words here.`),
    places: [{ place: 'column caption with a space, end', word: 'zephyr', steps: [LONG], atKey: true }], steps: 'a centred caption that ends in a space typed on until it wraps' },
  // (`Motiva-` / `tion`: the second row holds the broken word's tail alone, where no source word starts)
  { kind: 'shown', name: 'shown-title-tail', source: doc('{article}', '', '\\section*{Background and the Main Body for the Motivation}\nA short text.'),
    places: [{ place: 'heading over a broken word', word: 'Main', steps: [' an', ' old'], atKey: true }], steps: 'words typed into a heading whose last word is broken' },
  { kind: 'shown', name: 'shown-cell-regrown', source: doc('{article}', '\\usepackage{array}',
    '\\begin{tabular}{|l|p{3cm}|}\n\\hline\nzed & one two three \\\\\n\\hline\n\\end{tabular}'),
    places: [{ place: 'cell p, end', word: 'three', steps: [' quokka ze', 'phyr'], atKey: true }], steps: 'a word of a narrow cell typed on after a build showed half of it' },
  { kind: 'shown', name: 'shown-beamer', source: doc('{beamer}', '',
    `\\begin{frame}{The upper valley}\n${text(['someone', 'timber gate'])}\n\\begin{itemize}\n\\item A pebble in the stream\n\\end{itemize}\n\\end{frame}`),
    places: [
      { place: 'frame title', word: 'valley', steps: [END] },
      { place: 'frame text, middle', word: 'someone', steps: [MID] },
      { place: 'frame text, end', word: 'gate.', steps: [END] },
      { place: 'frame item', word: 'stream', steps: [END] },
    ], steps: 'words typed in a beamer frame: title, text, item' },
];
