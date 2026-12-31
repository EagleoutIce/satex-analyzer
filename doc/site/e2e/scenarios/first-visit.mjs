// The gate of a first visit: the site deploys only when a newcomer's journeys work (run.mjs --area first-visit).
const AT = [[1280, 'light'], [1280, 'dark'], [390, 'light'], [390, 'dark']];
const each = (kind, stem, at, steps) => at.map(([width, theme]) => ({ kind, name: `first-${stem}-${width}-${theme}`, width, theme, steps }));

export default [
  ...each('firstLanding', 'landing', AT, 'the landing page, empty cache: it opens; its Playground, Database and Docs links work; the live example opens analyzed'),
  ...each('firstPlay', 'play', AT, 'the playground, empty cache: text, findings, typeset text, a key; a second example; a wrong command and its undo; completion; hover; a quick fix; the PDF; an upload; a reload; then all again warm'),
  ...each('firstDb', 'db', AT, 'the database: search by command and name, a package page, its history, Back, a filter on and off, a shared link, a search without results'),
  ...each('firstPdf', 'pdf', [[1280, 'light']], 'the playground, empty cache: the PDF tab, the pages drawn, and the page goes on living'),
  ...each('firstDbDraw', 'db-draw', [[1280, 'light']], 'search \\draw: tikz or pgf, which define it, come first'),
];
