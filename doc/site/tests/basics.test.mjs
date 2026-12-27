// Package loads, typeset rows, tips and the compile message. Moved from views.test.mjs; the runner is tests/run.mjs.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test, load } from './harness.mjs';

/** The site's directory: the fixtures' URLs are relative to it. */
const SITE = new URL('../', import.meta.url);
// Package loads: findings of a run that lacked a bundle are never shown. It lacked one never fetched, one still
// downloading (in the background too), or one landed only after it began; once a run saw them all, it is shown.
// Pins the cold-load bug: the first analysis showed `example-image-a` missing while mwe's bundle downloaded.
test("Package loads", async () => {
  const { unlanded, lacked } = self.satexViews.loads;
  const asked = new Map([['pdftex/mwe', 1], ['pdftex/tikz', 1], ['pdftex/amsmath', 1]]), inFlight = new Set(['pdftex/tikz']), background = new Set(), landedAt = new Map([['pdftex/amsmath', 1], ['pdftex/mwe', 2]]);
  const ids = ['pdftex/mwe', 'pdftex/tikz', 'pdftex/amsmath', 'pdftex/listings'];
  assert.deepEqual(unlanded(ids, asked, [inFlight, background]), ['pdftex/tikz', 'pdftex/listings'], 'downloading or never asked for');
  assert.deepEqual(lacked(ids, asked, [inFlight, background], landedAt, 1), ['pdftex/mwe', 'pdftex/tikz', 'pdftex/listings'], 'mwe landed after the run began');
  inFlight.delete('pdftex/tikz'); background.add('pdftex/tikz');
  assert.deepEqual(lacked(['pdftex/tikz'], asked, [inFlight, background], landedAt, 9), ['pdftex/tikz'], 'a background download counts too');
  background.delete('pdftex/tikz'); landedAt.set('pdftex/tikz', 3);
  // the check that runs once all landed sees them: it is shown, no endless rerun
  assert.deepEqual(lacked(ids.slice(0, 3), asked, [inFlight, background], landedAt, 3), []);
});
// Quick open (Ctrl+P) and project search (Ctrl+Shift+F). Fuzzy: letters in order, the base name's first; a folder
// name alone matches too. Search: smart case, hits by file and line, capped with the rest counted.
test("Project finder", async () => {
  const { fuzzy, grep } = self.satexViews.find;
  const names = ['main.tex', 'chapters/intro.tex', 'chapters/method.tex', 'style/dataprovenance.sty', 'refs.bib'];
  assert.deepEqual(fuzzy('intro', names).map((r) => r.name), ['chapters/intro.tex']);
  assert.equal(fuzzy('dps', names)[0].name, 'style/dataprovenance.sty', 'letters in order, not contiguous');
  assert.equal(fuzzy('met', names)[0].name, 'chapters/method.tex', 'a base-name start beats a folder hit');
  assert.deepEqual(fuzzy('chap', names).map((r) => r.name).sort(), ['chapters/intro.tex', 'chapters/method.tex']);
  assert.deepEqual(fuzzy('xyz', names), []);
  assert.equal(fuzzy('', names).length, names.length, 'empty query lists all');
  const texts = [['a.tex', 'Hello\nhello world\nnothing'], ['b.tex', 'HELLO']];
  assert.deepEqual(grep('hello', texts).files.map((f) => [f.file, f.hits.map((h) => h.line)]), [['a.tex', [0, 1]], ['b.tex', [0]]], 'lower case: case ignored');
  assert.deepEqual(grep('Hello', texts).files.map((f) => [f.file, f.hits.map((h) => h.line)]), [['a.tex', [0]]], 'a capital: exact case');
  const capped = grep('l', [['c.tex', 'l\nl\nl']], 2);
  assert.equal(capped.files[0].hits.length, 2); assert.equal(capped.more, 1);
  assert.equal(grep('world', texts).files[0].hits[0].col, 6);
});
// Typeset rows: final rows win. A preview (a lax run's rows, page breaks marked maybe) of a text whose final rows
// are shown, or any older rows, never replaces them. Pins "page 2 → 3 maybe" and "page 1–4" on a one-page text.
test("Typeset rows", async () => {
  const { rowsWin } = self.satexViews;
  assert.equal(rowsWin(undefined, 3, true), true, 'nothing final yet: a preview shows');
  assert.equal(rowsWin(5, 5, true), false, 'a preview of the text already final');
  assert.equal(rowsWin(5, 4, true), false);
  assert.equal(rowsWin(5, 4, false), false, 'older final rows');
  assert.equal(rowsWin(5, 5, false), true);
  assert.equal(rowsWin(5, 6, true), true, 'a newer text\'s preview');
});
// Typeset rows on the wire: a run's rows come in parts and are whole with the last one; a preview is a patch of the
// final rows it names. Pins the out-of-memory of a 737-page document (its rows as one message, and all of them again
// per paragraph preview): no message holds the document's rows, a patch of rows the page lacks says nothing.
test("Typeset rows in parts and patches", async () => {
  const { rowsOf } = self.satexViews;
  const wire = { parts: null, base: null }, u = 'file:///a.tex', row = (n) => ({ line: n });
  assert.equal(rowsOf(wire, { uri: u, version: 1, serial: 1, part: 0, more: true, rows: [row(1), row(2)] }), null, 'not whole yet');
  assert.deepEqual(rowsOf(wire, { uri: u, version: 1, serial: 1, part: 1, more: false, rows: [row(3)] }), [row(1), row(2), row(3)]);
  // the edited paragraph's rows replace the base's rows `drop`, at `at`
  const patch = (base) => ({ uri: u, version: 2, preview: true, patch: { base, at: 1, drop: [1] }, rows: [row(20), row(21)] });
  assert.deepEqual(rowsOf(wire, patch(1)), [row(1), row(20), row(21), row(3)]);
  assert.deepEqual(rowsOf(wire, patch(1)), [row(1), row(20), row(21), row(3)], 'a patch leaves its base as it was');
  assert.equal(rowsOf(wire, patch(2)), null, 'a patch of final rows the page never got');
  // a lax run's whole rows (a preview) are no base; a part out of turn drops its set
  assert.deepEqual(rowsOf(wire, { uri: u, version: 2, preview: true, part: 0, more: false, rows: [row(9)] }), [row(9)]);
  assert.deepEqual(rowsOf(wire, patch(1)), [row(1), row(20), row(21), row(3)]);
  assert.equal(rowsOf(wire, { uri: u, version: 3, serial: 2, part: 1, more: false, rows: [row(5)] }), 'lost', 'its first part never came');
  // the next run's rows begin with the base's first `keep` rows; a base this page does not hold loses the set
  assert.deepEqual(rowsOf(wire, { uri: u, version: 3, serial: 5, base: 1, keep: 2, part: 0, more: false, rows: [row(30)] }), [row(1), row(2), row(30)]);
  assert.deepEqual(rowsOf(wire, { uri: u, version: 4, serial: 6, base: 5, keep: 3, part: 0, more: false, rows: [] }), [row(1), row(2), row(30)], 'all rows stand');
  assert.equal(rowsOf(wire, { uri: u, version: 5, serial: 9, base: 7, keep: 1, part: 0, more: true, rows: [row(4)] }), null);
  assert.equal(rowsOf(wire, { uri: u, version: 5, serial: 9, base: 7, keep: 1, part: 1, more: false, rows: [row(5)] }), 'lost', 'said with the last part');
  assert.deepEqual(rowsOf(wire, patch(6)), [row(1), row(20), row(21), row(30)], 'the last whole set is still the base');
  assert.deepEqual(rowsOf(wire, { uri: u, version: 6, serial: 10, part: 0, more: false, rows: [] }), [], 'no rows is a whole set too');
  assert.deepEqual(rowsOf(wire, { uri: u, rows: [row(7)] }), [row(7)], 'a message without parts is whole');
});
// Tips (tips.json): each stays true, its evidence still stands where it says.
test("Tips (tips.json)", async () => {
  const tips = JSON.parse(readFileSync(new URL('./tips.json', SITE), 'utf8'));
  assert.ok(tips.length >= 50, 'a collection of at least 50');
  assert.equal(new Set(tips.map((t) => t[0])).size, tips.length, 'no tip twice');
  assert.ok(tips.filter((t) => t[0].includes('satex gui')).length >= 3, 'a few name the local playground');
  for (const [text, file, evidence] of tips) {
    assert.ok(readFileSync(new URL(`../../${file}`, SITE), 'utf8').includes(evidence), `${text}: no "${evidence}" in ${file}`);
    assert.ok(text.length <= 105 && !text.includes(';'), `${text}: short, no semicolon`);
    assert.ok(!/\bsatex\b(?![^`]*`)/.test(text.replace(/`[^`]*`/g, '')), `${text}: the text says SaTeX, not satex`);
  }
  // no repeat until the list is done, also across a reshuffle: a tip never follows itself
  let seed = 7;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const bag = self.satexViews.tipBag(tips.map((t) => t[0]), random), shown = Array.from({ length: tips.length * 4 }, bag);
  for (let i = 0; i < 4; i++) assert.equal(new Set(shown.slice(i * tips.length, (i + 1) * tips.length)).size, tips.length, 'one round shows each once');
  assert.ok(shown.every((t, i) => t !== shown[i - 1]));
});

// Compile in the browser: a build's message names where it looked, and where else it can run.
test("Compile in the browser", async () => {
  globalThis.location = { host: 'example.org' };
  load('./tex.js');
  const { advice, parseLog } = self.satexTex;
  const run = (over) => ({ asked: ['tex.example', 'example.org'], dead: [], failed: [], biblatex: false, ...over });
  const missing = "! LaTeX Error: File `x.sty' not found.";
  const asked = advice(missing, run(), 'pdftex');
  assert.ok(asked.includes('x.sty') && asked.includes('tex.example, this site') && asked.includes('satex-gui'), asked);
  const down = advice(missing, run({ dead: ['tex.example'], failed: ['x.sty'] }), 'pdftex');
  assert.ok(/No answer from tex\.example/.test(down) && down.includes('satex-gui'), down);
  const off = advice(missing, run({ asked: [] }), 'pdftex');
  assert.ok(/Downloads are off/.test(off) && off.includes('satex-gui'), off);
  assert.equal(advice('all fine', run(), 'pdftex'), '', 'a clean build says nothing');
  assert.ok(/pdfTeX only/.test(advice('', run(), 'luatex')));
  // a log's error lands on its project file, one from a TeX Live file on the main file
  const records = parseLog("(./sub.tex\n./sub.tex:3: Undefined control sequence.\n)\n/tmp/texlive_remote/26_x.sty:9: Oops\n", new Set(['main.tex', 'sub.tex']), 'main.tex');
  assert.deepEqual(records.map((r) => [r.path, r.line, r.severity]), [['sub.tex', 3, 'error'], ['main.tex', 9, 'error']]);
  delete globalThis.location;
});

// The playground's program table is satex's: every program a `% !TeX program` may name, resolved by one rule.
test('the engine of a named program is satex\'s, whatever folder names it', () => {
  const page = readFileSync(new URL('playground.js', SITE), 'utf8'), engines = JSON.parse(readFileSync(new URL('engines.json', SITE), 'utf8'));
  const from = page.indexOf('const ENGINES ='), to = page.indexOf('const engineOf =', from);
  const programs = Object.fromEntries(engines.flatMap((e) => e.programs.map((p) => [p, e.kernel])));
  const engineWhy = new Function('manifest', `${page.slice(from, to)} return engineWhy;`)({ programs });
  for (const [program, kernel] of Object.entries({ latex: 'pdftex', tex: 'plain', luahbtex: 'luatex', uplatex: 'euptex', ptex: 'eptex', context: 'context' }))
    assert.deepEqual(engineWhy(`% !TeX program = ${program}\n`), [kernel, 'magic comment', program]);
  assert.deepEqual(engineWhy('% !TeX program = /usr/bin/XeLaTeX.exe\n'), ['xetex', 'magic comment', 'xelatex']);
  assert.deepEqual(engineWhy('% !TeX program = tectonic\n'), ['pdftex', 'default', 'tectonic']);
});

test('the settings say which environments hold math or verbatim text', () => {
  const env = self.satexEnv, had = self.satexConfig;
  assert.deepEqual([env.math('align*'), env.display('math'), env.math('IEEEeqnarray')], [true, false, false]);
  self.satexConfig = { math_environments: ['IEEEeqnarray'], verbatim: ['code'] };
  try {
    assert.deepEqual([env.math('IEEEeqnarray*'), env.math('align'), env.verbatim('code')], [true, false, true]);
    assert.deepEqual(self.satexPdfEdit.verbatim('\\begin{code}%\\end{code}').map((v) => [v.from, v.to]), [[12, 13]]);
  } finally { self.satexConfig = had; }
});

test('each root answers with the settings of its own run', () => {
  const run = (...math) => ({ config: { math_environments: math, verbatim: [] } });
  const roots = { a: run('align', 'IEEEeqnarray'), b: run('align') };
  let root = 'a';
  self.satexRun = () => roots[root];
  const seen = () => self.satexPdfEdit.scan('\\begin{IEEEeqnarray}x', 0, 22, self.satexPdfEdit.start()).math;
  try {
    for (const [at, math] of [['a', 'IEEEeqnarray'], ['b', ''], ['a', 'IEEEeqnarray']]) {
      root = at;
      assert.equal(seen(), math, `root ${at}`);
    }
  } finally { delete self.satexRun; }
});

test('smart wrap leaves a line whose environment shows its breaks', () => {
  const text = '\\begin{alltt}\none two three four\n\\end{alltt}\n', at = text.indexOf('four');
  assert.notEqual(self.satexRefactor.wrapLine(text, at, 8), null);
  self.satexRun = () => ({ verbatim: { envs: [], lines: ['alltt'], commands: [] } });
  try {
    assert.equal(self.satexRefactor.wrapLine(text, at, 8), null);
  } finally { delete self.satexRun; }
});

// A load is written only when the run does not have the package: what a package loads in turn the run knows, no table.
// Verbatim environments and commands the run read are the editor's too.
test('the run says what is loaded and what is read verbatim', () => {
  const PA = self.satexPageActions, doc = '\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n';
  self.satexRun = () => ({ loaded: ['mathtools', 'amsmath'], verbatim: { envs: ['mine'], commands: ['Verb'] } });
  try {
    assert.deepEqual(PA.load(doc, doc, 'amsmath', false), { have: true });
    assert.ok('edit' in PA.load(doc, doc, 'xcolor', false));
    const text = '\\begin{mine}\n% \\foo{\n\\end{mine}\n\\Verb|a{b| x';
    assert.deepEqual(self.satexPdfEdit.verbatim(text).map((v) => text.slice(v.from, v.to)), ['\n% \\foo{\n', 'a{b']);
  } finally { delete self.satexRun; }
});
