// The browser tools' scratch folders below target/site-test: a profile is up to 500 MB.
import { mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { availableParallelism, loadavg } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
const drop = (dir) => { try { rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); } catch {} }; // what a dying browser still writes goes at the next start

/** How much longer than alone the page may take now: 1 on an idle machine, 2 with every core busy, at most 4. Every wait,
 * long pause and time limit of the browser tests is stretched by it. */
export const slow = () => Math.min(4, 1 + loadavg()[0] / availableParallelism());

/** A folder for this process, gone when it ends; a killed process cannot remove its own: they go here. */
export function scratchDir(root = fileURLToPath(new URL('../../target/site-test', import.meta.url))) {
  mkdirSync(root, { recursive: true });
  for (const d of readdirSync(root)) if (d.startsWith('run-') && !alive(+(/^run-(\d+)-/.exec(d)?.[1] ?? NaN))) drop(join(root, d));
  const dir = mkdtempSync(join(root, `run-${process.pid}-`));
  process.on('exit', () => drop(dir));
  return dir;
}
