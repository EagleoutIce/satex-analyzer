// The landing page's live demo (kinds/landing.mjs).
export default [
  { kind: 'landing', name: 'landing-live-click', want: ['Runs took 10-12 s when warm.', 'The warm cache.'],
    steps: 'the landing page; click the live window: the playground opens with that example in its editor (was: "Typing here did not load")' },
  ...[1280, 390].map((width) => ({ kind: 'season', name: `winter-landing-${width}`, width,
    steps: 'the landing page at Christmas: snow and penguins cover no text, stand still under reduced motion, are absent in June' })),
];
