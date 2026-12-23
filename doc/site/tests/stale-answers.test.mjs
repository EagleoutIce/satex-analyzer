// Answers that come after the page moved on. Intuition: every `await` of the server or a fetch is a gap in which the caret,
// the text, the example or a newer request can change; an answer applied unchecked flips a state back or lands on the wrong
// place. These pin the one check at each place an answer is applied (playground.js is one closure: the checks are read from
// its source, the behavior itself is covered by the e2e scenarios).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';

const src = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
/** The function or block starting at `head`, up to the next line that starts at the same indent with `}`. */
const body = (head) => {
  const at = src.indexOf(head);
  assert.ok(at >= 0, `missing: ${head}`);
  const indent = /^ */.exec(src.slice(src.lastIndexOf('\n', at) + 1))[0];
  return src.slice(at, src.indexOf(`\n${indent}}`, at));
};

test("the library try ends when a newer try started", () => {
  const b = body('async function libraryTry()');
  assert.match(b, /ticket = \+\+tryTicket/);
  assert.equal(b.split('ticket !== tryTicket').length - 1, 2, 'after the scratch kernel and after the query');
});

test("an older server probe never flips the state back", () => {
  const b = body('async function probeServer()');
  assert.ok(b.indexOf('mine !== probeSeq') > b.indexOf('fetch(COMPILE') && b.indexOf('mine !== probeSeq') < b.indexOf('serverUp = up'));
});

test("one setup poll chain, retried after a failed poll", () => {
  const b = body('function pdfWatchSetup()');
  assert.match(b, /if \(pdfWatching\) return/);
  assert.doesNotMatch(b, /catch\(\(\) => \{\}\)/, 'a swallowed failure ended the chain with the status stuck');
});

test("an answer for a caret or example that is gone is dropped", () => {
  assert.match(body('parent.addEventListener(\'satex-signature\''), /ev\.state\.selection\.main\.head !== head\) return/);
  assert.match(body('function linkAround(v)'), /ranges\?\.some\(\(\[f, t\]\) => head >= f && head <= t\)/);
  assert.match(src, /await restart\(\) \|\| state\.example !== ex\) return/);
});

test("failures that stop an update are said, and a failed load is not kept", () => {
  assert.match(src, /configKeys = null; toast\(/, 'the schema is asked again after a failed load');
  assert.match(src, /That setting was not applied/);
  assert.match(body('async function siteOpen('), /try \{ await typedTools\(p\); \} finally \{ if \(wait\) toast\.off\(note\); \}/);
});

test("a click on the page under the boot card is applied once the card is gone", () => {
  assert.match(body('function bootClose()'), /queued\?\.isConnected && !queued\.disabled\) setTimeout\(\(\) => queued\.click\(\)\)/);
  assert.match(src, /boot\.queued = /);
});
