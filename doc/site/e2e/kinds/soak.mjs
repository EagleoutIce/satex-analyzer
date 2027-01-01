import { slow } from '../lib.mjs';
import { rest, setText, still, pace } from '../engine.mjs';

const settled = async (p, ms) => !await still(p, 300, ms) && p.eval(`((h) => h.sent === h.shown)(satexHealth())`);
const nav = async (p, k, mods = 0) => { const code = { Home: 36, ArrowDown: 40, End: 35, Backspace: 8 }[k]; for (const type of ['rawKeyDown', 'keyUp']) await p.s('Input.dispatchKeyEvent', { type, key: k, code: k, windowsVirtualKeyCode: code, modifiers: mods }); };
/** Types `ch`: the ms until its findings show, by the page's own clock. */
async function edit(p, ch) {
  const [t0, shown] = await p.eval('[performance.now(), satexHealth().shown]');
  await p.s('Input.insertText', { text: ch });
  const t1 = await p.until(`((h) => h.shown > ${shown} && h.sent === h.shown && performance.now())(satexHealth())`);
  await settled(p);
  return t1 - t0;
}
/** What an edit costs here: the fastest of five, as on a machine of the usual speed. A page grown slow delays each of
 * them, a busy moment only some. */
async function cost(p) {
  const took = [];
  for (let i = 0; i < 5; i++) {
    const speed = slow();
    took.push(Math.round(await edit(p, 'q') / speed));
    await nav(p, 'Backspace');
    await settled(p);
  }
  return took;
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
  const fresh = await cost(p);
  for (let i = 0; i < sc.n; i++) {
    await p.s('Input.insertText', { text: 'abcdefghij'[i % 10] });
    await pace(120);
    await nav(p, 'Backspace');
    await pace(120);
    if (i % sc.every === sc.every - 1) await settled(p);
  }
  await settled(p);
  const late = await cost(p), least = (xs) => Math.min(...xs);
  res.info = { freshMs: fresh, lateMs: late, heapMB: Math.round((await p.eval('performance.memory?.usedJSHeapSize ?? 0')) / 1e6) };
  if (least(late) > least(fresh) * sc.ratio + 200) {
    res.fails.push(`after ${sc.n} edits an edit takes at least ${least(late)} ms to its findings, ${least(fresh)} ms in the fresh session (bound ${sc.ratio}x + 200 ms)`);
  }
  return res;
}
