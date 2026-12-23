// The season's decorations (season.ts).
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { test } from './harness.mjs';

const local = new URL('../../../editors/vscode/node_modules/.bin/esbuild', import.meta.url).pathname;
// Christmas runs from December 1 to January 6 over the turn of the year, by the visitor's local date: one day off at
// either end would show the penguins in November or drop them before Epiphany.
test("Christmas season boundaries", async () => {
  const code = execFileSync(process.env.ESBUILD || (existsSync(local) ? local : 'esbuild'), [new URL('../season.ts', import.meta.url).pathname, '--format=esm', '--log-level=error']);
  const { isChristmas } = await import(`data:text/javascript;base64,${code.toString('base64')}`);
  const on = (y, m, d, h = 12) => isChristmas(new Date(y, m - 1, d, h));
  assert.equal(on(2026, 11, 30, 23), false);
  assert.equal(on(2026, 12, 1, 0), true);
  assert.equal(on(2026, 12, 31, 23), true);
  assert.equal(on(2027, 1, 1, 0), true);
  assert.equal(on(2027, 1, 6, 23), true);
  assert.equal(on(2027, 1, 7, 0), false);
  assert.equal(on(2027, 6, 15), false);
});
