import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { availableParallelism, homedir, loadavg } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
const drop = (dir) => { try { rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); } catch {} }; // what a dying browser still writes goes at the next start

// What `spin` takes on the machine the limits of the tests were found on.
const SPIN_MS = 2.2;
function spin() {
  const t0 = performance.now();
  let x = 1;
  for (let i = 0; i < 3e6; i++) x = Math.imul(x ^ i, 16777619);
  // (the result is used, or the loop is left out)
  return performance.now() - t0 + (x === 0 ? 1 : 0);
}
/** How much longer than on that machine anything takes now, at least 1: a limit in ms is multiplied by it. The load of
 * the last minute and the speed at this moment: an idle machine can be slow too. */
export function slow() {
  const load = Math.min(4, 1 + loadavg()[0] / availableParallelism());
  const speed = [spin(), spin(), spin()].sort((a, b) => a - b)[1] / SPIN_MS;
  return load * Math.max(1, speed);
}

export function chromium() {
  if (process.env.CHROME) return process.env.CHROME;
  const root = join(homedir(), '.cache/ms-playwright');
  const dirs = existsSync(root) ? readdirSync(root).filter((d) => /^chromium-\d+$/.test(d)).sort().reverse() : [];
  return dirs.map((d) => ['chrome-linux64/chrome', 'chrome-linux/chrome'].map((c) => join(root, d, c)).find(existsSync)).find(Boolean);
}

export function scratchDir(root = fileURLToPath(new URL('../../target/site-test', import.meta.url))) {
  mkdirSync(root, { recursive: true });
  for (const d of readdirSync(root)) if (d.startsWith('run-') && !alive(+(/^run-(\d+)-/.exec(d)?.[1] ?? NaN))) drop(join(root, d));
  const dir = mkdtempSync(join(root, `run-${process.pid}-`));
  process.on('exit', () => drop(dir));
  return dir;
}
