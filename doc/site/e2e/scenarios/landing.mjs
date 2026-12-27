// The landing page's live demo (kinds/landing.mjs).
export default [
  { kind: 'landing', name: 'landing-live-click', want: ['Runs took 10-12 s when warm.', 'The warm cache.'],
    steps: 'the landing page; click the live window: the playground opens with that example in its editor (was: "Typing here did not load")' },
  // each page: its path and how many flakes it gets
  ...[['landing', '', 32], ['docs', 'guide.html', 32], ['wiki', 'wiki/lints.html', 32], ['changelog', 'changelog.html', 32], ['bench', 'bench/', 32], ['search', 'search/', 32], ['database', 'db/', 32], ['playground', 'play/', 8]]
    .flatMap(([page, path, flakes]) => (page === 'landing' ? [1280, 390] : [1280]).map((width) => ({ kind: 'season', name: `winter-${page}-${width}`, width, path: `/${path}`, flakes, penguin: page !== 'playground',
      steps: `${page} at Christmas: snow falls, the still penguins cover no text, the switch is remembered, no snow under reduced motion, no snow in June` }))),
];
