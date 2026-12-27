// The landing page's Christmas decorations (site.ts): snow and two penguins standing in drifts. They cover no text,
// stand still under reduced motion and are absent outside the season. The date is pinned, so it holds all year.
// Scenario fields: `width`.
import { sleep } from '../lib.mjs';
import { ctx } from '../engine.mjs';

/** The page's `new Date()` gives `day` (the season is decided by it). */
const pinned = (day) => `{ const D = Date; self.Date = class extends D { constructor(...a) { super(...(a.length ? a : [${day}])); } }; }`;
// each drift part (penguin, snow ridge) against each line of text on the page
const COVERED = `(() => {
  const parts = [...document.querySelectorAll('.drift img, .drift path')].map((e) => [e.closest('.drift').classList[1], e.getBoundingClientRect()]);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), range = document.createRange(), hits = [];
  for (let n; (n = walk.nextNode());) {
    if (!n.data.trim() || !n.parentElement.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) for (const [name, p] of parts)
      if (r.width && r.left < p.right && p.left < r.right && r.top < p.bottom && p.top < r.bottom) hits.push(name + ' covers ' + n.data.trim().slice(0, 40));
  }
  return { parts: parts.filter(([, r]) => r.width > 0 && r.height > 0).length, hits };
})()`;
const MOVING = `document.getAnimations().filter((a) => a.effect.target?.closest('.snow, .drift') && a.playState === 'running').length`;

export async function season(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m);
  const open = async (day, motion) => {
    const { identifier } = await p.s('Page.addScriptToEvaluateOnNewDocument', { source: pinned(day) });
    await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }, { name: 'prefers-reduced-motion', value: motion }] });
    await p.s('Page.navigate', { url: new URL(`/?${motion}${encodeURIComponent(day)}`, ctx.url).href });
    await sleep(1000);
    await p.until(`document.readyState === 'complete'`, 30000);
    await p.s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  };
  await p.s('Emulation.setDeviceMetricsOverride', { width: sc.width, height: 800, deviceScaleFactor: 1, mobile: sc.width < 600 });
  await open(`2026, 11, 24`, 'no-preference');
  await p.until(`[...document.querySelectorAll('.drift img')].every((i) => i.complete && i.naturalWidth)`, 10000);
  const winter = await p.eval(COVERED);
  if (winter.parts !== 4) fail(`${winter.parts} of the 2 penguins and 2 drifts show`);
  for (const h of winter.hits) fail(h);
  if (!await p.eval(MOVING)) fail('no snow falls');
  res.shot = await p.shot(`${sc.name}.png`);
  await open(`2026, 11, 24`, 'reduce');
  if (await p.eval(MOVING)) fail('snow moves under reduced motion');
  await open(`2027, 5, 15`, 'no-preference');
  const summer = await p.eval(`document.querySelectorAll('.snow, .drift').length + performance.getEntriesByType('resource').filter((e) => /penguin/.test(e.name)).length`);
  if (summer) fail(`${summer} decorations or their files in June`);
  return res;
}
