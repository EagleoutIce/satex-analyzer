// The Database page of a package that is analyzed while a browser shows it:
//   node database.mjs ADDRESS PACKAGE COMMAND…
// COMMAND makes the package's record. The page then shows it without a reload, where it was. scripts/test_texdb_e2e.py
// starts it.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { browser, page, sleep } from './lib.mjs';

const [address, name, ...command] = process.argv.slice(2);
const out = mkdtempSync(join(tmpdir(), 'database-'));
const chromium = await browser(out);
try {
  const open = await page(chromium.cdp, `${address}#p=${name}`, out);
  const text = () => open.eval(`document.querySelector('#tl-view').textContent`);
  const until = async (what, test) => {
    for (let i = 0; i < 120; i++) {
      if (test(await text())) return;
      await sleep(500);
      await open.eval(`document.dispatchEvent(new Event('visibilitychange'))`); // as on the way back to its tab
    }
    assert.fail(`${what}: ${(await text()).slice(0, 600)}`);
  };
  await until('the page opens', (shown) => shown.includes(name));
  assert.ok(!(await text()).includes('\\laterword'), 'nothing is known of it yet');
  await open.eval(`window.opened = 'before'`);
  assert.equal(spawnSync(command[0], command.slice(1), { stdio: 'inherit' }).status, 0);
  await until('the page follows', (shown) => shown.includes('\\laterword'));
  assert.equal(await open.eval('window.opened'), 'before', 'without a reload');
  assert.deepEqual(open.errors, []);
} finally {
  chromium.close();
  rmSync(out, { recursive: true, force: true });
}
