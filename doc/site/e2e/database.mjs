import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { browser, page } from './lib.mjs';

const [address, name, ...command] = process.argv.slice(2);
const out = mkdtempSync(join(tmpdir(), 'database-'));
const chromium = await browser(out);
try {
  const open = await page(chromium.cdp, `${address}#p=${name}`, out);
  const text = () => open.eval(`document.querySelector('#tl-view').textContent`);
  // the page follows the file when it becomes visible again: each try asks it so, until it shows the text
  const until = async (what, shows) => {
    const ok = await open.until(`(document.dispatchEvent(new Event('visibilitychange')), document.querySelector('#tl-view').textContent.includes(${JSON.stringify(shows)}))`, 120000);
    if (!ok) assert.fail(`${what}: ${(await text()).slice(0, 600)}`);
  };
  await until('the page opens', name);
  assert.ok(!(await text()).includes('\\laterword'), 'nothing is known of it yet');
  await open.eval(`window.opened = 'before'`);
  assert.equal(spawnSync(command[0], command.slice(1), { stdio: 'inherit' }).status, 0);
  await until('the page follows', '\\laterword');
  assert.equal(await open.eval('window.opened'), 'before', 'without a reload');
  // a command's options: the first ones, the others behind one click with a filter, and asked for by the search
  const see = async (what, expr) => assert.ok(await open.until(expr, 30000), `${what}: ${(await text()).slice(0, 600)}`);
  const rows = `[...document.querySelectorAll('.tl-taken li.tl-key:not(.tl-key-head)')].filter((li) => li.checkVisibility()).map((li) => li.querySelector('.tl-kn').textContent)`;
  for (const [width, theme] of [[1200, 'light'], [390, 'dark']]) {
    await open.s('Emulation.setDeviceMetricsOverride', { width, height: 800, deviceScaleFactor: 1, mobile: width < 500 });
    await open.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
    await open.eval(`location.hash = 'p=keyed&c=%5Ckeyedbox'`);
    await see('the first options', `${rows}.length === 6`);
    await open.click('.tl-taken summary');
    await see('all of them', `${rows}.length === 22`);
    await open.eval(`document.querySelector('.tl-find-key').focus()`);
    await open.s('Input.insertText', { text: 'shad' });
    await see('the filtered ones', `${rows}.join() === 'shade'`);
    assert.ok(await open.eval('document.documentElement.scrollWidth <= innerWidth'), `${width} px: scrolls sideways`);
    await open.eval(`location.hash = 'q=' + encodeURIComponent('\\keyedbox[wid')`);
    await see('the search for an option', `document.querySelector('.tl-which h3')?.textContent.startsWith('Options of') && [...document.querySelectorAll('.tl-which .tl-kn')].map((e) => e.textContent).join() === 'width'`);
    await open.shot(`options-${width}.png`);
  }
  assert.deepEqual(open.errors, []);
} finally {
  chromium.close();
  rmSync(out, { recursive: true, force: true });
}
