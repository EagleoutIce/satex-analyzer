import { slow } from '../lib.mjs';
import { rest, setText, still, pace } from '../engine.mjs';

const settled = async (p, ms) => !await still(p, 300, ms) && p.eval(`((h) => h.sent === h.shown)(satexHealth())`);
const nav = async (p, k, mods = 0) => { const code = { Home: 36, ArrowDown: 40, End: 35, Backspace: 8 }[k]; for (const type of ['rawKeyDown', 'keyUp']) await p.s('Input.dispatchKeyEvent', { type, key: k, code: k, windowsVirtualKeyCode: code, modifiers: mods }); };
async function edit(p, ch) {
  const t0 = Date.now();
  await p.s('Input.insertText', { text: ch });
  await pace(50);
  await settled(p);
  return Date.now() - t0 - 300;
}
export async function soak(p, sc) {
  const res = { name: sc.name, kind: 'soak', fails: [], perf: [], info: {} };
  await p.eval(`document.querySelector('[data-example="hello.tex"]').click()`);
  await p.until(`satexHealth().file === 'hello.tex' && satexHealth().text?.length > 10`, 20000);
  await rest(p);
  await setText(p, sc.text);
  await settled(p, 240000);
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await nav(p, 'Home', 2);
  for (let i = 1; i < sc.line; i++) await nav(p, 'ArrowDown');
  await nav(p, 'End');
  const fresh = [];
  for (let i = 0; i < 3; i++) { fresh.push(await edit(p, 'q')); await nav(p, 'Backspace'); await settled(p); }
  for (let i = 0; i < sc.n; i++) {
    await p.s('Input.insertText', { text: 'abcdefghij'[i % 10] });
    await pace(120);
    await nav(p, 'Backspace');
    await pace(120);
    if (i % sc.every === sc.every - 1) await settled(p);
  }
  await settled(p);
  const late = [];
  for (let i = 0; i < 3; i++) { late.push(await edit(p, 'q')); await nav(p, 'Backspace'); await settled(p); }
  const med = (xs) => [...xs].sort((a, b) => a - b)[1];
  res.info = { freshMs: fresh, lateMs: late, heapMB: Math.round((await p.eval('performance.memory?.usedJSHeapSize ?? 0')) / 1e6) };
  if (med(late) > med(fresh) * sc.ratio + 200 * slow()) res.fails.push(`after ${sc.n} edits an edit takes ${med(late)} ms to its findings, ${med(fresh)} ms in the fresh session (bound ${sc.ratio}x + 200 ms)`);
  return res;
}
