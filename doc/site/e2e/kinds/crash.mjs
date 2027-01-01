import { pace, quietFor, still } from '../engine.mjs';

const J = JSON.stringify;
const rest = async (p, ms) => !await still(p, 400, ms) && p.drv.health();
const type = async (p, t, gap = 0) => { for (const ch of t) { await p.s('Input.insertText', { text: ch }); if (gap) await pace(gap); } };
const focusEnd = async (p) => {
  await p.eval(`document.querySelector('.cm-content').focus()`);
  for (const type of ['rawKeyDown', 'keyUp']) await p.s('Input.dispatchKeyEvent', { type, key: 'End', code: 'End', windowsVirtualKeyCode: 35, modifiers: 2 });
};

export async function crash(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  await p.s('Page.navigate', { url: (await p.eval('location.href')).replace(/[?#].*$/, '') + '?debug#thesis.tex' });
  await p.until(`location.search.includes('debug') && document.readyState === 'complete'`, 60000).catch(() => null);
  if (!await p.until(`!!self.satexHealth && !satexHealth().boot && satexHealth().file === 'thesis.tex'`, 120000)) throw new Error('the playground did not start');
  if (!await rest(p, 240000)) throw new Error('the first run never ended');
  const recoveries0 = (await p.eval('satexHealth().recoveries')) ?? 0;
  const crashes0 = await p.eval('self.satexCrashes?.().length ?? 0');
  const t0 = Date.now();
  let want = null;
  if (sc.how === 'midrun') {
    await focusEnd(p); await type(p, ' midrun'); await p.until('satexHealth().running > 0', 10000);
    await p.eval(`self.satexKill('crash')`);
    await type(p, ' during', 60);
    want = ' midrun during';
  } else if (sc.how === 'panic' || sc.how === 'oom') {
    if (!await p.eval('!!self.satexChaos')) throw new Error('no satexChaos hook (?debug)');
    await focusEnd(p); await type(p, ` ${sc.how}`);
    await p.eval(`self.satexChaos(${J(sc.how)})`);
    await pace(50); await type(p, ' x');
    want = ` ${sc.how} x`;
  } else if (sc.how === 'hang') {
    // a worker in an endless loop, asked something: the watchdog starts another
    await p.eval(`self.satexKill('hang')`);
    await focusEnd(p);
    await type(p, ' hung');
    if (!await p.until(`satexHealth().recoveries > ${recoveries0}`, 120000)) res.fails.push('the worker that hangs is never replaced');
    want = ' hung';
  } else if (sc.how === 'backoff') {
    for (let i = 0; i < 3; i++) {
      await p.eval(`self.satexKill('crash')`);
      if (i < 2) { await p.until(`!satexHealth().recovering`, 30000); await quietFor(p, 1500, 'the restarted worker stops again during the backoff', { not: { health: { recovering: false } } }); }
    }
    const buttons = await p.until(`(() => { const b = [...document.querySelectorAll('#play-status button')].map((b) => b.textContent); return b.length && b; })()`, 20000);
    res.info.buttons = buttons;
    if (!buttons?.some((b) => /restart/i.test(b))) res.fails.push(`no Restart after three crashes: ${J(buttons)} (status ${J(await p.eval(`document.getElementById('play-status')?.textContent?.slice(0, 120)`))})`);
    if (!await p.eval(`!!document.getElementById('play-report')`)) res.fails.push('no Report button after three crashes');
    await p.eval(`(document.getElementById('play-restart') ?? document.getElementById('play-retry'))?.click()`);
  }
  const h = await rest(p, 180000);
  res.info.recoverMs = Date.now() - t0;
  if (!h) { res.fails.push(`never back at rest (status ${J(await p.eval(`document.getElementById('play-status')?.textContent?.slice(0, 120)`))})`); return res; }
  res.info.recoveries = h.recoveries - recoveries0;
  res.info.crashes = (await p.eval('self.satexCrashes?.().length ?? 0')) - crashes0;
  if (!res.info.recoveries && !res.info.crashes) res.fails.push('no crash logged and no restart counted: the crash never happened');
  if (want && !(h.text ?? '').includes(want)) res.fails.push(`text lost: want ${J(want)} in the editor, got ${J((h.text ?? '').slice(-60))}`);
  if (!(h.text ?? '').includes('\\documentclass')) res.fails.push('the open file is gone after the restart');
  return res;
}
