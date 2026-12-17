// Links (refactor.ts `links`, the `link-target` plugin): the URL of an \href or \url found at the caret or by the URL a
// PDF link names, and rewritten in place.
import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const R = self.satexRefactor;
const TEXT = 'See \\href{https://a.org/x}{the {site}} and \\url{https://b.org/#y}.\n% \\url{https://c.org}\n';

// Intuition: each call's span covers \href's text too, the URL span only the first argument; a commented call is none.
// Pins the text argument's braces ending the call early, or `% \url` read as a link.
test('links: calls and their URL spans', () => {
  const ls = R.links(TEXT);
  assert.deepEqual(ls.map((l) => TEXT.slice(...l.url)), ['https://a.org/x', 'https://b.org/#y']);
  assert.equal(TEXT.slice(ls[0].from, ls[0].to), '\\href{https://a.org/x}{the {site}}');
  assert.equal(R.linkAt(TEXT, TEXT.indexOf('site'), undefined)?.url[0], TEXT.indexOf('https://a'));
  assert.equal(R.linkAt(TEXT, null, 'https://b.org/#y')?.from, TEXT.indexOf('\\url'));
  assert.equal(R.linkAt(TEXT, 2), null);
});

// Intuition: the editor's Refactor and a PDF link's menu offer Edit link target…, and its answer rewrites the URL only,
// `#` escaped for \href. Pins a link clicked in the PDF finding no source when its call stands in another file.
test('link-target: the row and its edit', () => {
  const PA = self.satexPageActions, was = self.satexStore, PAask = PA.ask;
  self.satexStore = { get: () => null, set: () => {} };
  const wrote = [], applied = [];
  try {
    PA.ask = (x, y, v, what, done) => done('https://new.org/#z');
    const ctx = (file, text) => ({ text, all: '', x: 0, y: 0, facts: null, file, write: (e) => wrote.push(e), toast() {}, pick() {}, colAlign() {},
      files: { root: false, has: () => true, add() {} }, project: () => ({ texts: { 'main.tex': 'x', 'ch.tex': TEXT }, root: 'main.tex', dir: '' }), apply: async (p) => applied.push(p) });
    const rows = (t, c) => PA.groups(t, c).filter((g) => g.title === 'Refactor' || g.title === 'Link').flatMap((g) => g.items);
    const src = rows({ kind: 'source', at: TEXT.indexOf('the {'), sel: null }, ctx('ch.tex', TEXT));
    assert.deepEqual(src.map((r) => r.label), ['Edit link target…']);
    src[0].run();
    assert.deepEqual(wrote[0], [{ from: TEXT.indexOf('https://a'), to: TEXT.indexOf('}{the'), now: 'https://new.org/\\#z' }]);
    const pdf = rows({ kind: 'link', uri: 'https://b.org/#y' }, ctx('main.tex', 'x'));
    pdf[0].run();
    assert.deepEqual(applied[0], { edits: { 'ch.tex': [{ from: TEXT.indexOf('https://b'), to: TEXT.indexOf('}.'), now: 'https://new.org/#z' }] } });
    assert.deepEqual(rows({ kind: 'link', uri: 'https://none.org' }, ctx('main.tex', 'x')), []);
  } finally { self.satexStore = was; PA.ask = PAask; }
});
