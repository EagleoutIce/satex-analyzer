// The first visit (kinds/cold.mjs): a fresh browser shows the default example at once and has run it within `ms`.
export default [
  { kind: 'cold', name: 'cold-first-findings', runs: 1, steps: 0, text: 300, view: 1000, ms: 2000, still: 15000 },
  { kind: 'cold', name: 'cold-first-key', early: '%early ', text: 300, ms: 2000, still: 15000 },
  { kind: 'start', name: 'start-document', file: 'chapter.tex', edit: ['node distance=2.4', '7'], ms: 1000 },
  // every example opened, then built by the browser's pdfTeX (compile server blocked): no request leaves the site;
  // in two halves, each well within the quick tier's limit on a slow machine
  { kind: 'lostFiles', name: 'files-lost', example: 'slides.tex',
    steps: 'an example picked with its downloads blocked: said, a retry, no other file\'s findings; unblocked, the retry' },
  { kind: 'offline', name: 'examples-offline', part: [1, 2], ms: 120000,
    steps: 'each example clicked, its findings awaited, Compile pressed with no compile server: no request to another host, none "newly fetched from" one, pages from every build' },
  { kind: 'offline', name: 'examples-offline-2', part: [2, 2], ms: 120000,
    steps: 'each example clicked, its findings awaited, Compile pressed with no compile server: no request to another host, none "newly fetched from" one, pages from every build' },
];
