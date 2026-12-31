// The data checks of the browser scenarios (e2e/data.mjs) on a site of today's form and on one whose data is gone.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { gzipSync } from 'node:zlib';
import { test } from './harness.mjs';
import { missing } from '../e2e/data.mjs';
import { SCENARIOS, TIERS } from '../e2e/scenarios/index.mjs';

const site = (rows, categories, docs, packages) => ({
  'play/index.html': `{"symbols": "play/symbols-1.json", "files": [${docs.map((d) => `["/doc/${d}.satex-docs", 1]`)}]}`,
  'play/symbols-1.json': JSON.stringify({ rows, categories }),
  'db/now.json': '{"data": "data/a.json"}',
  'db/data/a.json': '{"one": {"index.json": "b"}}',
  'db/data/b.bin': gzipSync(JSON.stringify({ packages })),
});
async function ask(files) {
  const s = createServer((q, r) => { const f = files[q.url.slice(1).split('?')[0]]; r.writeHead(f ? 200 : 404).end(f); });
  await new Promise((ok) => s.listen(0, '127.0.0.1', ok));
  try { return await missing(['symbols', 'manuals:xcolor', 'database'], `http://127.0.0.1:${s.address().port}/`); } finally { s.close(); }
}

test('a site with its data lacks none', async () => assert.deepEqual(await ask(site([[1]], ['Arrows'], ['xcolor'], ['tikz'])), []));
test('data that is gone is named', async () => {
  const [symbols, manuals, database] = await ask(site([[1]], [], ['tocbasic'], []));
  assert.match(symbols, /^0 symbol categories and 1 symbols in play\/symbols-1\.json/);
  assert.match(manuals, /^1 manual files .* none of xcolor/);
  assert.match(database, /^0 packages in the database/);
});
test('a file that is gone is named', async () => assert.match((await ask({}))[2], /^database cannot be read: db\/now\.json: HTTP 404/));
test('every scenario but a measure of speed blocks a deployment', () => {
  const left = SCENARIOS.filter((sc) => TIERS.nightly.includes(sc.name));
  assert.ok(left.length);
  assert.deepEqual(left.filter((sc) => !sc.timing).map((sc) => sc.name), []);
  assert.deepEqual([...TIERS.gate, ...TIERS.nightly].sort(), SCENARIOS.map((sc) => sc.name).sort());
});
