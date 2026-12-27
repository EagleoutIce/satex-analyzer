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

// Intuition: asking what a command writes loads its package in the analyzer, so only a package the text loads is asked
// about before the person takes the command. Pins a plain article's preamble analyzing biblatex for seconds while `\use`
// was typed (testers, 2026-12-24).
test('ask ahead: never for a package the text lacks', async () => {
  const asked = [];
  const make = new Function('unknown', 'insertions', 'insertionKey', 'insertionOf', 'setTimeout', 'clearTimeout', `const running = 0, version = 0, REFINE_MS = 0; let aheadTimer = 0; ${body('function askAhead(i)')}}; return askAhead;`);
  const askAhead = make(() => true, new Map(), (i) => i.label, (i) => asked.push(i.label), (f) => f(), () => {});
  for (const i of [{ label: 'own' }, { label: 'brought', data: { package: 'p', load: false } }, { label: 'lacked', data: { package: 'q', load: true } }, { label: 'served', additionalTextEdits: [{}] }]) askAhead(i);
  assert.deepEqual(asked, ['own', 'brought']);
});

// Intuition: after `\end{` the environment still open there comes first, from the text alone (a run may hold the server).
// Pins a list opening with `list`, `math`, `array` inside an `enumerate` (testers, 2026-12-24).
test('\\end{: the open environment first', () => {
  const make = new Function('keptFor', 'uri', `${body('function endItems(text, at')}}; return endItems;`);
  const endItems = make(() => [{ label: 'list' }, { label: 'enumerate' }], () => 'f');
  const text = '\\begin{document}\n\\begin{enumerate}\n\\item one\n\\end{';
  assert.deepEqual(endItems(text, text.length).map((i) => i.label), ['enumerate', 'document', 'list']);
  // as the list shows them: a kept item's prior (a common name's) ranks below the text's own
  const common = make(() => [{ label: 'align', data: { prior: '19999990047' } }], () => 'f');
  assert.deepEqual(self.satexViews.complete.rank(common(text, text.length), '').map((i) => i.label), ['enumerate', 'document', 'align']);
});

// One rule writes the arguments of a command taken before they were known, for the editor and the pages: a second copy
// left the pages writing `\subsection` bare after the editor was right.
test('the arguments said late are written by one function, in the editor and on the pages', async () => {
  assert.equal(src.split(/\bargumentsLate\(/).length - 1, 1, 'one place decides the change');
  assert.match(body('const commandApply = (item) =>'), /argumentsLater\(i, editorPlace\(v\)\)/);
  assert.match(body('function pdfMenuApply(item, from, now = false)'), /argumentsLater\(item, pagesPlace\)/);
  assert.match(body('function pdfMenuDraw()'), /askAhead\(/);
  const { argumentsLate, itemWriting } = self.satexViews.complete;
  const make = new Function('uri', 'insertionOf', 'argumentsLate', 'itemWriting', 'listDue', 'setTimeout', 'loadLater', `${body('function argumentsLater(i, place')}}; return argumentsLater;`);
  const run = async (said, typed, moved = false) => {
    let text = '\\subsection', at = text.length, asked = 0;
    const place = {
      seen: () => ({ text, at }),
      turn: (f) => f(),
      write: (l) => { text = text.slice(0, l.from) + l.insert + text.slice(l.to); at = l.caret; },
    };
    // the first answers come while one is still due
    const later = make(() => moved && asked ? 'other' : 'file', async () => { if (!asked) { text += typed; at = text.length; } return said[Math.min(asked++, said.length - 1)]; }, argumentsLate, itemWriting, () => asked < said.length, (f) => f(), () => {});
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

// The names a `\` offers before a document's first run are those its class and packages bring (`unread`); a run's replace
// them. A name that needs a load is offered, never taken for one in force. Pins `\subsectio` Tab giving `\subsectionmark`
// and `\includegraphic` Tab nothing until the first run ended (2026-12-24).
test('names the text loads are offered before a run, and are no names in force', () => {
  const page = new Function(`const insertions = new Map(), path = (f) => f, state = { root: 'main.tex' };
    ${src.slice(src.indexOf('  const nameItems ='), src.indexOf('  /** What commands offered without their arguments known'))}
    ${/ {2}const ranNames = .*\n/.exec(src)[0]}${/ {2}const knownNames = .*\n/.exec(src)[0]}${/ {2}const namesOf = .*\n/.exec(src)[0]}
    return { namesSent, ranNames, knownNames, namesOf };`)();
  const labels = (items) => items?.map((i) => i.label);
  page.namesSent({ file: null, records: [{ name: '\\subsectionmark' }] });
  assert.equal(page.knownNames(), undefined);
  assert.deepEqual(labels(page.namesOf()), ['subsectionmark']);
  const load = { name: '\\textcolor', package: 'xcolor', load: true, args: 'omm', prior: '19999990040' };
  page.namesSent({ file: 'main.tex', unread: true, records: [{ name: '\\subsection', package: 'article', load: false, args: 'som' }, load] });
  assert.equal(page.ranNames(), undefined, 'no run ended');
  assert.deepEqual(labels(page.namesOf()), ['subsection', 'textcolor', 'subsectionmark']);
  assert.equal(self.satexViews.complete.rank(page.namesOf(), 'subsectio')[0].label, 'subsection');
  assert.deepEqual(page.namesOf()[1].data, { prior: '19999990040', package: 'xcolor', load: true });
  page.namesSent({ file: 'main.tex', records: [{ name: '\\section', package: 'article.cls' }, load] });
  assert.deepEqual([labels(page.ranNames()), labels(page.namesOf())], [['section'], ['section', 'textcolor']]);
  assert.equal(page.ranNames()[0].data, undefined);
  page.namesSent({ file: 'main.tex', records: [{ name: '\\chapterless' }, { name: '\\chapter', class: 'book', args: 'som' }] });
  assert.deepEqual([labels(page.ranNames()), labels(self.satexViews.complete.rank(page.namesOf(), 'chapte'))], [['chapterless'], ['chapterless', 'chapter']], "another class's own comes last");
  assert.equal(page.namesOf()[1].detail, '(book class)');
  page.namesSent({ file: 'main.tex', records: [{ name: '\\section', package: 'article.cls' }, load] });
  page.namesSent({ file: 'main.tex', unread: true, records: [] });
  assert.deepEqual(labels(page.namesOf()), ['section', 'textcolor'], 'late, after a run');
});

// A name is not written without the load it needs, though the server had no time for it at first, and the arguments that
// come late find their place under the load. Pins `\includegraphics` bare and without graphicx (2026-12-24).
test('a name taken from the kept names brings its load', async () => {
  const make = (answers, seen) => {
    const s = { text: 'top\n\\textcolor', asked: [], at: 14 };
    const later = new Function('s', 'answers', `const uri = () => 'u', running = 0, pendingRun = () => false, setTimeout = (f) => f(), editor = { text: () => s.text };
      const lsp = async (m, p) => { s.asked.push(p.data); return answers.shift() ?? null; }, pdfLoads = (r) => { for (const e of r.additionalTextEdits ?? []) { s.text = e.newText + s.text; s.at += e.newText.length; } };
      const insertionOf = async () => s.snip, argumentsLate = self.satexViews.complete.argumentsLate, itemWriting = (i) => i;
      ${body('function argumentsLater(i, place')}}
      ${body('function loadLater(i, place')}}
      return { argumentsLater, loadLater };`)(s, answers);
    const place = { seen: () => seen ? { text: s.text, at: s.at } : null, turn: (f) => f(), write: (l) => { s.text = s.text.slice(0, l.from) + l.insert + s.text.slice(l.to); } };
    return { s, later, place };
  };
  const wait = async () => { for (let k = 0; k < 40; k++) await null; };
  const item = { label: 'textcolor', data: { load: true, package: 'xcolor' } }, load = { additionalTextEdits: [{ newText: 'LOAD\n' }] };
  for (const seen of [true, false]) {
    const { s, later, place } = make([null, null, load], seen);
    s.snip = 'textcolor{$1}{$2}$0';
    later.argumentsLater(item, place);
    await wait();
    assert.equal(s.text, `LOAD\ntop\n\\textcolor${seen ? '{}{}' : ''}`);
    assert.equal(s.asked.at(-1).load, true);
  }
  const { s, later, place } = make([load], true);
  later.loadLater({ label: 'section', data: { load: false, package: 'article' } }, place);
  later.loadLater({ ...item, additionalTextEdits: [{}] }, place);
  await wait();
  assert.equal(s.asked.length, 0, 'loaded by the text, or written with the item');
});

// A Tab pressed before the list shows takes the best item that starts with the letters typed, in their case, else none:
// the list stays open. Pins `\maketitl` Tab giving `\MakeTitlecase` (2026-12-24).
test('a Tab at once takes no item that does not start with what was typed', async () => {
  const { rank, prefixed, nameBefore, scattered } = self.satexViews.complete;
  // `due`: how often the list is asked before an answer can bring one
  const press = async (kept, listed, delay = 0, due = 0) => {
    const s = { taken: null, status: null, at: 0, indented: 0, tries: 0, due };
    const ac = {
      completionStatus: () => s.status, startCompletion: () => { if (s.due > 0) s.due--; else s.status = listed.length || !due ? 'active' : null; }, closeCompletion: () => { s.status = null; }, currentCompletions: () => listed,
      selectedCompletionIndex: () => s.at, setSelectedCompletion: (k) => k, acceptCompletion: () => s.tries++ >= delay && !!(s.taken = listed[s.at].label) && (s.status = null, true),
    };
    const text = '\\maketitl', doc = { lineAt: () => ({ text, from: 0, number: 1 }), toString: () => text };
    const v = { hasFocus: true, state: { doc, selection: { main: { head: text.length, empty: true } }, sliceDoc: () => '' }, contentDOM: { addEventListener() {} }, dispatch: (t) => { if (t.effects != null) s.at = t.effects; } };
    let ticks = 0;
    const run = new Function('ac', 'rank', 'prefixed', 'nameBefore', 'scattered', 'kept', 's', 'setTimeout', `const lettersAt = () => '', letterTables = new Map(), state = {}, knownNames = () => kept, typeableItems = (x) => x, keptFor = () => kept,
      takeShown = () => false, listDue = () => s.due > 0, asked = new Map(), SAY_WAITING_MS = 1, COMPLETE_WAITING = '', clearTimeout = () => {}, inMath = () => false, MATH_LOOKBACK = 9, endItems = null, placeAt = null, itemApply = null, commandApply = (i) => () => { s.taken = i.label; }, toast = Object.assign(() => {}, { off() {} });
      ${body('const tabCompletes = (v, indent) =>')}}; return tabCompletes;`)(ac, rank, prefixed, nameBefore, scattered, kept, s, (f) => ++ticks < 50 ? (queueMicrotask(f), 1) : 0);
    run(v, () => { s.indented++; });
    for (let k = 0; k < 60; k++) await null;
    return s;
  };
  const items = (...ls) => ls.map((label) => ({ label }));
  assert.equal((await press(items('MakeTitlecase', 'maketitle'), [])).taken, 'maketitle');
  const none = await press(items('MakeTitlecase'), items('MakeTitlecase'));
  assert.deepEqual([none.taken, none.status, none.indented], [null, 'active', 0], 'the list stays open');
  assert.equal((await press(items('MakeTitlecase'), items('MakeTitlecase', 'maketitle'), 2)).taken, 'maketitle', 'also where the list refuses at first');
  const late = await press([], items('maketitle'), 0, 20);
  assert.deepEqual([late.taken, late.indented], ['maketitle', 0], 'however late the list comes');
  const never = await press([], [], 0, 20);
  assert.deepEqual([never.due, never.indented], [0, 1], 'the tab only once no answer is due');
});

// CodeMirror shows a list on while its source is asked again, and takes nothing from it: every name offered has to be
// taken there by the page, whatever named it (the server, the last run, the kept list, the bundle's loads, `\end{` from
// the text, a .bib file's strings): they differ only in how their item writes. Pins `\textb`, `\newcomman` and
// `\textcolo` Enter typing a line end under the name offered (2026-12-24).
test('a name shown is taken while its list is asked again, whatever named it', () => {
  const s = { ready: true, status: 'active', items: [], doc: null, head: 0, shown: true, out: null, closed: 0 };
  const ac = {
    selectedCompletion: () => s.ready ? s.items[0] : null, selectedCompletionIndex: () => s.ready ? 0 : null,
    currentCompletions: () => s.ready ? s.items : [], completionStatus: () => s.status, closeCompletion: () => { s.closed++; },
  };
  const { nameBefore } = self.satexViews.complete;
  const { holdShown, takeShown } = new Function('ac', 'nameBefore', `let ready = null, askedFrom = 1;
    const state = {}, letterTables = new Map(), lettersAt = () => '', askAhead = () => {};
    ${body('const holdShown = (u) =>')}};
    ${body('const nameStart = (edited, head) =>')}};
    ${body('const takeShown = (v, k = ready?.at) =>')}};
    return { holdShown, takeShown };`)(ac, nameBefore);
  const v = {
    get state() { return { doc: s.doc, selection: { main: { head: s.head, empty: true } }, sliceDoc: (a, b) => s.doc.text.slice(a, b) }; },
    dom: { querySelector: () => s.shown ? {} : null },
    dispatch: (t) => { s.out = t.changes; },
  };
  const update = () => holdShown({ state: v.state, docChanged: false });
  /** `item` shown after `text`, then its list asked again. */
  const offer = (item, text) => {
    Object.assign(s, { ready: true, status: 'active', items: [item], doc: { text }, head: text.length, shown: true, out: null });
    update();
    Object.assign(s, { ready: false, status: 'pending' });
    update();
  };
  const wrote = (_, c, from, to) => { s.out = { from, to, insert: c.label }; };
  // a command's item (a function), a load's or a key's text, a name alone
  for (const [item, insert] of [[{ label: 'textbf', apply: wrote }, 'textbf'], [{ label: 'textbf', apply: 'textbf{}' }, 'textbf{}'], [{ label: 'textbf' }, 'textbf']]) {
    offer(item, '\\textb');
    assert.ok(takeShown(v));
    assert.deepEqual(s.out, { from: 1, to: 6, insert });
  }
  const item = { label: 'textbf', apply: wrote };
  offer(item, '\\text');
  Object.assign(s, { doc: { text: '\\textb' }, head: 6 });
  assert.ok(takeShown(v), 'typed on along the name');
  offer(item, '\\text');
  Object.assign(s, { doc: { text: '\\textsc' }, head: 7 });
  assert.ok(!takeShown(v), 'typed away from it');
  offer(item, '\\textb');
  s.shown = false;
  assert.ok(!takeShown(v), 'no list on screen');
  offer(item, '\\textb');
  s.ready = true;
  assert.ok(!takeShown(v), 'a ready list takes its own');
  offer(item, '\\textb');
  s.status = null;
  update();
  s.status = 'pending';
  assert.ok(!takeShown(v), 'a list closed since');
  // the start kept may be another list's (the one the source answered last), here inside the word, nothing typed
  // since: a command still replaces its whole name, another item is refused. Pins `\\noinden` Tab: `\\noindnoindent`
  const stale = (item) => {
    const text = '\\noinden';
    Object.assign(s, { ready: false, status: 'pending', doc: { text, lineAt: () => ({ text, from: 0, number: 1 }) }, head: 8, shown: true, out: null });
    const take = new Function('ac', 'nameBefore', 's', `let ready = { items: [s.item], at: 0, from: 6, doc: s.doc, head: 8 };
      const state = {}, letterTables = new Map(), lettersAt = () => '';
      ${body('const nameStart = (edited, head) =>')}};
      ${body('const takeShown = (v, k = ready?.at) =>')}};
      return takeShown;`)(ac, nameBefore, Object.assign(s, { item }));
    return take(v) && s.out;
  };
  assert.deepEqual(stale({ label: 'noindent', apply: wrote, item: {} }), { from: 1, to: 8, insert: 'noindent' });
  assert.equal(stale({ label: 'noindent', apply: wrote }), false);
  // one completion source, and every way of taking goes through it
  assert.equal(src.split('ac.autocompletion({ override: [(c)').length, 2);
  assert.match(src, /symbolEnter\(v\) \|\| takeShown\(v\)/);
  assert.match(body('const tabCompletes = (v, indent) =>'), /if \(takeShown\(v\)\) return true/);
  assert.match(body('const clickShown = (e, v) =>'), /takeShown\(v,/);
});

// A Tab on a fresh page waited for the first run, half a minute and more, though the text writes the name itself.
test('before anything said the names, a Tab completes those the texts write', () => {
  const names = new Function('state', `${body('function writtenNames(text)')}}; return writtenNames;`)({ file: 'a.tex', texts: { 'a.tex': 'old \\gone', 'b.tex': '\\section{B} \\section{C} % \\hidden\n' } });
  assert.deepEqual(names('\\usepackage{x} a\\\\nl \\% \\item \n').map((i) => i.label), ['section', 'usepackage', 'item']);
});
