// The season and the penguins (site.ts) on each page: in December falling snow and penguins that cover no text and
// never move, a remembered switch, no snow under reduced motion, nothing seasonal in June. The date is pinned, so it holds all year.
// Scenario fields: `width`, `path` (the page), `flakes`, `penguin` (false on the playground).
import { sleep } from '../lib.mjs';
import { ctx } from '../engine.mjs';

/** The page's `new Date()` gives `day` (the season is decided by it). */
const pinned = (day) => `{ const D = Date; self.Date = class extends D { constructor(...a) { super(...(a.length ? a : [${day}])); } }; }`;
// each decoration and the penguin against each line of text on the page
const COVERED = `(() => {
  const parts = [...document.querySelectorAll('.guest, .pingu')].map((e) => [e.className === 'guest' ? 'guest' : 'penguin', e.getBoundingClientRect()]);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), range = document.createRange(), hits = [];
  for (let n; (n = walk.nextNode());) {
    if (!n.data.trim() || n.parentElement.closest('.b-sr') || !n.parentElement.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) for (const [name, p] of parts)
      if (r.width && r.left < p.right && p.left < r.right && r.top < p.bottom && p.top < r.bottom) hits.push(name + ' covers ' + n.data.trim().slice(0, 40));
  }
  return { hidden: parts.filter(([, r]) => !r.width || !r.height).length, hits };
})()`;
const MOVING = `document.getAnimations().filter((a) => a.effect.target?.closest('.snow, .guest, .pingu') && a.playState === 'running').length`;
const SHOWN = `[...document.querySelectorAll('.snow, .guest, .pg-santa, .pg-present')].filter((e) => getComputedStyle(e).display !== 'none').length`;

export async function season(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m);
  const open = async (day, motion) => {
    const { identifier } = await p.s('Page.addScriptToEvaluateOnNewDocument', { source: pinned(day) });
    await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }, { name: 'prefers-reduced-motion', value: motion }] });
    await p.s('Page.navigate', { url: new URL(`${sc.path}?${motion}${encodeURIComponent(day)}${Math.random()}`, ctx.url).href });
    await sleep(1000);
    await p.until(`document.readyState === 'complete'`, 30000);
    await p.s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  };
  const winterDay = `2026, 11, 24`;
  await p.s('Emulation.setDeviceMetricsOverride', { width: sc.width, height: 800, deviceScaleFactor: 1, mobile: sc.width < 600 });
  await open(winterDay, 'no-preference');
  await p.eval(`localStorage.removeItem('satex-season')`);
  await open(winterDay, 'no-preference');
  if (sc.penguin !== false) await p.until(`!!document.querySelector('.pingu')`, 10000);
  await p.until(`[...document.querySelectorAll('.guest')].every((i) => i.complete && i.naturalWidth)`, 10000);
  const flakes = await p.eval(`document.querySelectorAll('.snow i').length`);
  if (flakes !== sc.flakes) fail(`${flakes} flakes, not ${sc.flakes}`);
  const winter = await p.eval(COVERED);
  if (winter.hidden) fail(`${winter.hidden} decorations have no size`);
  for (const h of winter.hits) fail(h);
  if (!await p.eval(MOVING)) fail('no snow falls');
  if (await p.eval(`document.getAnimations().some((a) => a.effect.target?.closest('.guest, .pingu'))`)) fail('a penguin moves');
  res.shot = await p.shot(`${sc.name}.png`);

  await p.eval(`document.querySelector('.season-btn').click()`);
  if (await p.eval(SHOWN)) fail('decorations show with the switch off');
  await open(winterDay, 'no-preference');
  if (await p.eval(SHOWN)) fail('the switch is not remembered');
  await p.eval(`document.querySelector('.season-btn').click()`);
  if (!await p.eval(SHOWN)) fail('the switch does not bring the snow back');
  await p.eval(`localStorage.removeItem('satex-season')`);

  await open(winterDay, 'reduce');
  if (await p.eval(MOVING)) fail('something moves under reduced motion');

  await open(`2027, 5, 15`, 'no-preference');
  const summer = await p.eval(`document.querySelectorAll('.snow, .guest, .season-btn, .pg-santa').length`);
  if (summer) fail(`${summer} decorations in June`);
  if (sc.penguin !== false) {
    if (!await p.until(`!!document.querySelector('.pingu')`, 10000)) fail('no penguin in June');
  }
  return res;
}
