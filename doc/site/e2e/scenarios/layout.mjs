// The pages' look, measured at four widths in both schemes (kinds/layout.mjs): one page of every kind.
export default [
  { kind: 'layout', name: 'layout',
    pages: ['index.html', 'play/', 'draw/', 'search/', 'guide.html', 'changelog.html', 'bench/', 'SEMANTICS.html', 'lean/core.html',
      'wiki/lints.html', 'wiki/types.html', 'wiki/how-satex-works.html', 'wiki/formal-semantics.html', 'wiki/domains.html', 'wiki/tlver.html'],
    rows: [['header.top', ':scope > :not(nav)', true], ['header.top > nav', ':scope > a'], ['.side-tabs', ':scope > button'], ['.filebar .actions', ':scope > select, :scope > button']],
    steps: 'each page at 360, 768, 1280 and 1920 px, light and dark: no sideways scroll, no overlapping text, the header on one line, one centre per row, every image drawn' },
];
