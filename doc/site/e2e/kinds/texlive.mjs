// The TeX Live page (texlive.ts). Scenario fields: `size` ([w, h]), `theme`. A site built without the package lists has
// no page: the scenario only says so.
import { sleep } from '../lib.mjs';
import { ctx } from '../engine.mjs';

const J = JSON.stringify;
export async function texlive(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m);
  if (sc.size || sc.theme) {
    const [width, height] = sc.size ?? [1400, 900];
    await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
    await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme ?? 'light' }] });
  }
  const url = new URL('/texlive/', ctx.url).href;
  if ((await fetch(url)).status === 404) { res.info.skip = 'site built without TeX Live package lists'; return res; }
  await p.s('Page.navigate', { url });
  const until = async (what, expr) => { if (!await p.until(expr, 30000)) { fail(`no ${what}`); return false; } return true; };
  const wide = `document.documentElement.scrollWidth <= innerWidth`;
  const fits = async (what) => { if (!await p.eval(wide)) fail(`${what}: scrolls sideways, ${await p.eval('document.documentElement.scrollWidth')} px`); };
  if (!await until('overview', `document.querySelector('.tl-releases tbody tr')`)) return res;
  await fits('overview');
  res.shot = await p.shot(`${sc.name}-overview.png`);
  const type = async (text) => { await p.eval(`document.getElementById('tl-search').focus()`); await p.s('Input.insertText', { text }); };
  await type('tikz-cd');
  if (!await until('result', `document.querySelector('.tl-results li b')?.textContent === 'tikz-cd'`)) return res;
  await fits('results');
  await p.eval(`document.querySelector('.tl-results a').click()`);
  if (!await until('package', `document.querySelector('#tl-view h2')?.textContent === 'tikz-cd' && document.querySelector('.tl-strip')`)) return res;
  await fits('package');
  await p.shot(`${sc.name}-package.png`);
  await p.eval(`history.back()`);
  if (!await until('results after back', `document.querySelector('.tl-results li b')?.textContent === 'tikz-cd' && document.getElementById('tl-search').value === 'tikz-cd'`)) return res;
  await p.eval(`location.hash = ''`);
  await p.eval(`document.getElementById('tl-search').value = ''`);
  if (!await until('overview again', `document.querySelector('.tl-releases')`)) return res;
  await p.eval(`document.querySelector('.tl-releases tbody tr:last-child th a').click()`);
  const year = await p.eval(`location.hash.slice(3)`);
  if (!await until('release page', `document.querySelector('#tl-view h2')?.textContent === ${J(`TeX Live ${year}`)}`)) return res;
  await sleep(100);
  await p.eval(`history.back()`);
  if (!await until('overview after back', `document.querySelector('.tl-releases')`)) return res;
  // a bar opens its list
  await p.eval(`document.querySelector('.tl-three a').dispatchEvent(new MouseEvent('click', { bubbles: true }))`);
  await until('list of a bar', `document.querySelector('.tl-list[open] .tl-names a')`);
  await fits('release list');
  await p.shot(`${sc.name}-release.png`);
  return res;
}
