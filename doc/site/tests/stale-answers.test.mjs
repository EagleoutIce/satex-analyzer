// Answers that come after the page moved on. Intuition: every `await` of the server or a fetch is a gap in which the caret,
// the text, the example or a newer request can change; an answer applied unchecked flips a state back or lands on the wrong
// place. These pin the one check at each place an answer is applied (playground.js is one closure: the checks are read from
// its source, the behavior itself is covered by the e2e scenarios).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { load, test } from './harness.mjs';
import { keep } from '../e2e/guard.mjs';
import { loadSite } from './site-page.mjs';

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
  assert.match(body('async function siteOpen('), /try \{ await typedTools\(spot\.now\(\)\); \} finally \{ if \(wait\) toast\.off\(note\); \}/);
});

test("a click on the page under the boot card is applied once the card is gone", () => {
  assert.match(body('function bootClose()'), /queued\?\.isConnected && !queued\.disabled\) setTimeout\(\(\) => queued\.click\(\)\)/);
  assert.match(src, /boot\.queued = /);
});

// A worker's answer ends the request whose id it carries. Intuition: matched by order or by type, one answer more or less
// (a run's note, a crash) hands every later question the answer of the one before, and a dead worker leaves them waiting.
test("a worker's answers find their requests by id, in any order", async () => {
  loadSite();
  const sent = [], calls = self.satexCalls(), ask = (what) => calls.ask((req) => sent.push(req), what);
  const [a, b, c] = [ask('run'), ask('read'), ask('run')];
  c.catch(() => {});
  assert.deepEqual(calls.owes(), ['run', 'read', 'run']);
  assert.equal(calls.take({ type: 'note', out: [] }), false, 'what carries no id answers nothing');
  calls.take({ type: 'file', req: sent[1], text: 'b' });
  calls.take({ type: 'error', req: sent[2], message: 'boom\nstack' });
  calls.take({ type: 'result', req: sent[0], text: 'a' });
  assert.deepEqual([(await a).text, (await b).text], ['a', 'b']);
  await assert.rejects(c, /^Error: boom$/);
  assert.equal(calls.take({ type: 'result', req: sent[0], text: 'late' }), false, 'a second answer has no request left');
  const d = ask('run');
  calls.fail(new Error('the worker stopped'));
  await assert.rejects(d, /the worker stopped/);
  assert.deepEqual(calls.owes(), []);
});

test("a silent worker is reported while it owes an answer, never else", async () => {
  loadSite();
  const said = [], calls = self.satexCalls((why) => { said.push(why); calls.fail(new Error(why)); }, 20);
  const a = calls.ask((req) => setTimeout(() => calls.take({ req }), 1));
  await a;
  await new Promise((ok) => setTimeout(ok, 60));
  assert.deepEqual(said, [], 'nothing is owed: silence is fine');
  await assert.rejects(calls.ask(() => {}), /said nothing/);
  assert.equal(said.length, 1);
});

// The browser's TeX, over a stand-in worker: its answer comes with the build's id, a stop ends the build under way (it hung
// until the silence limit, five minutes).
test("a stopped TeX worker ends its build", async () => {
  loadSite();
  load('./tex.js');
  const was = globalThis.Worker, posts = [];
  globalThis.Worker = class { postMessage(m) { posts.push(m); } terminate() {} };
  try {
    const built = self.satexTex.build({ worker: 'x', pdfjs: '', pdfWorker: '' }, { 'main.tex': 'x' }, 'main.tex', 'pdflatex', () => {}, [], []);
    built.catch(() => {});
    await new Promise((ok) => setTimeout(ok, 5));
    assert.ok(posts.some((m) => m.req && m.files), 'the build goes out with an id');
    self.satexTex.stop();
    await assert.rejects(Promise.race([built, new Promise((ok) => setTimeout(ok, 1000, 'still waiting'))]), /stopped/);
  } finally { globalThis.Worker = was; }
});

// What waits for a run (`whenRun`): the run of the text as it stands. Intuition: a dialog asked for right after an insert
// must not open on the run before the insert, nor give up while the insert's run is only due.
test("what waits for a run gets the run of its own text", async () => {
  const from = src.indexOf('  /** What waits for a run of the open file'), to = src.indexOf('  /** Opens a widget at a place (0-based)');
  assert.ok(from > 0 && to > from);
  const s = { synced: 1, version: 2, due: true };
  const page = new Function('s', `const uri = () => 'u', sentVersions = new Map([['u', 1]]), toast = Object.assign(() => {}, { off() {} }), act = {}, awaited = false, loadingFor = '', pdfLoadsDue = null, pendingRun = () => s.due;
    const { version, synced } = s;\n${src.slice(from, to)}\nreturn { whenRun, ranIt, runDue };`)(s);
  let ran = 0;
  page.whenRun('', () => ran++, 10);
  page.ranIt(1);
  assert.equal(ran, 0, 'the run of the text before');
  await new Promise((ok) => setTimeout(ok, 40));
  page.ranIt(2);
  assert.equal(ran, 1, 'still waiting while its run was due, and called by it');
  page.ranIt(3);
  assert.equal(ran, 1, 'once');
  page.whenRun('', () => ran++, 10);
  s.due = false;
  await new Promise((ok) => setTimeout(ok, 40));
  page.ranIt(4);
  assert.equal(ran, 1, 'no run was to come: the wait ended');
});

// A work copy has no target/e2e: the times and results are written all the same.
test("a kept file's folder is made", () => {
  const dir = mkdtempSync(join(tmpdir(), 'satex-keep-'));
  try { keep(join(dir, 'target/e2e/times.json'), '{}'); assert.equal(readFileSync(join(dir, 'target/e2e/times.json'), 'utf8'), '{}'); } finally { rmSync(dir, { recursive: true }); }
});

// One rule writes the arguments of a command taken before they were known, for the editor and the pages: a second copy
// left the pages writing `\subsection` bare after the editor was right.
test('the arguments said late are written by one function, in the editor and on the pages', async () => {
  assert.equal(src.split(/\bargumentsLate\(/).length - 1, 1, 'one place decides the change');
  assert.match(body('const commandApply = (item) =>'), /argumentsLater\(i, editorPlace\(v\)\)/);
  assert.match(body('function pdfMenuApply(item, from, now = false)'), /argumentsLater\(item, pagesPlace\)/);
  assert.match(body('function pdfMenuDraw()'), /askAhead\(/);
  const { argumentsLate, itemWriting } = self.satexViews.complete;
  const make = new Function('uri', 'insertionOf', 'argumentsLate', 'itemWriting', 'pendingRun', 'setTimeout', `const running = 0; ${body('function argumentsLater(i, place')}}; return argumentsLater;`);
  const run = async (said, typed, moved = false) => {
    let text = '\\subsection', at = text.length, asked = 0;
    const place = {
      seen: () => ({ text, at }),
      turn: (f) => f(),
      write: (l) => { text = text.slice(0, l.from) + l.insert + text.slice(l.to); at = l.caret; },
    };
    // the first answers come while a run goes on
    const later = make(() => moved && asked ? 'other' : 'file', async () => { if (!asked) { text += typed; at = text.length; } return said[Math.min(asked++, said.length - 1)]; }, argumentsLate, itemWriting, () => asked < said.length, (f) => f());
    later({ label: 'subsection' }, place);
    for (let k = 0; k < 20; k++) await null;
    return `${text.slice(0, at)}|${text.slice(at)}`;
  };
  assert.equal(await run(['subsection{$1}$0'], ''), '\\subsection{|}');
  assert.equal(await run([null, null, 'subsection{$1}$0'], 'Q'), '\\subsection{Q|}');
  assert.equal(await run([null], 'Q'), '\\subsectionQ|', 'nothing said: as written');
  assert.equal(await run(['subsection{$1}$0'], '{Q'), '\\subsection{Q|', 'the person writes them');
  assert.equal(await run(['subsection{$1}$0'], '', true), '\\subsection|', 'another file is open');
});
