// The TeX Live page (texlive.ts) on data scripts/tlpdb_site.py makes, and that script's own tests.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from './harness.mjs';

const T = self.satexTexlive;
const SCRIPTS = fileURLToPath(new URL('../../../scripts', import.meta.url));
const python = (code, ...args) => execFileSync('python3', ['-c', `import sys; sys.path.insert(0, ${JSON.stringify(SCRIPTS)}); ${code}`, ...args], { env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });

/** The data of the script tests' two releases: `name => parsed JSON`. */
function data() {
  const dir = mkdtempSync(join(tmpdir(), 'tl-'));
  try {
    python('import test_tlpdb_site as t, tlpdb_site as s; t.lists(sys.argv[1]); s.write(sys.argv[1], sys.argv[1] + "/out")', dir);
    return (name) => JSON.parse(readFileSync(join(dir, 'out', name), 'utf8'));
  } finally { process.on('exit', () => rmSync(dir, { recursive: true, force: true })); }
}

test('texlive: the lists script', () => {
  execFileSync('python3', ['-m', 'unittest', 'discover', '-s', SCRIPTS, '-p', 'test_tlpdb_site.py'], { stdio: 'pipe', env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } });
});

test('texlive: search, filters and changes', () => {
  const d = T.decode(data()('index.json'));
  const got = (f, text) => T.search(d, f, text).map((p) => p.name);
  assert.deepEqual(got({ q: 'newname' }), ['newname']);
  assert.deepEqual(got({ q: 'both.sty' }), ['newname', 'oldname'], 'a file finds its package, what the newest release has first');
  assert.deepEqual(got({ q: 'two lines' }), [], 'long descriptions only once loaded');
  assert.deepEqual(got({ q: 'two lines' }, { kept: 'Long text of two lines.' }), ['kept']);
  assert.deepEqual(got({ new: '2020' }), ['newname', 'odd']);
  assert.deepEqual(got({ gone: '2020' }), ['gone', 'oldname']);
  assert.deepEqual(got({ topic: 'maths', license: 'lppl', q: 'cha' }), ['changed']);
  assert.deepEqual(T.changed(d, 1, 'updated').map((p) => p.name), ['changed']);
  assert.deepEqual(T.changed(d, 1, 'removed').map((p) => p.name), ['gone', 'oldname']);
  assert.equal(T.shard('kept', 32), Number(python('import tlpdb_site as s; print(s.shard("kept"))')));
});

test('texlive: the page escapes what the lists say', async () => {
  const json = data();
  const el = () => ({ textContent: '', innerHTML: '', value: '', hidden: false, clientWidth: 900, addEventListener() {}, insertAdjacentHTML(_, h) { this.innerHTML += h; }, querySelectorAll: () => [], focus() {} });
  const nodes = {};
  const root = { querySelector: (q) => (nodes[q] ??= el()), addEventListener() {} };
  const location = { hash: '', pathname: '/texlive/', search: '' };
  const saved = { fetch: globalThis.fetch, location: globalThis.location, document: globalThis.document };
  let pop;
  Object.assign(globalThis, { location, addEventListener: (t, f) => { if (t === 'popstate') pop = f; }, document: { title: '' }, history: { pushState() {}, replaceState() {} },
    fetch: async (url) => ({ ok: true, json: async () => json(url.replace('data/', '')) }) });
  try {
    await T.page({ root, base: 'data/' });
    const view = () => nodes['#tl-view'].innerHTML;
    assert.match(view(), /Packages.*Largest topics.*Releases/s);
    for (const [hash, want] of [['#p=odd', '&lt;script&gt;'], ['#p=changed', '+new.sty −old.sty'], ['#y=2020', 'newname'], ['#q=odd', '&lt;script&gt;'], ['#p=%3Cimg%3E', '&lt;img&gt;'], ['#y=%3Cimg%3E', 'No release']]) {
      location.hash = hash;
      pop();
      await new Promise((ok) => setTimeout(ok, 20));
      assert.ok(view().includes(want), `${hash}: ${view().slice(0, 300)}`);
      assert.ok(!/<script|<img|javascript:/i.test(view()), hash);
    }
    location.hash = '#p=changed';
    pop();
    await new Promise((ok) => setTimeout(ok, 20));
    assert.match(view(), /href="https:\/\/texdoc\.org\/serve\/changed\.pdf\/0"/);
    assert.match(view(), /href="https:\/\/ctan\.org\/tex-archive\/macros\/latex\/contrib\/x"/);
  } finally { Object.assign(globalThis, saved); }
});
