import { sleep } from '../lib.mjs';
import { ctx } from '../engine.mjs';

const OUT = `(() => {
  // a closed fold has no layout of its own
  for (const fold of document.querySelectorAll('details')) fold.open = true;
  const seen = new Map();
  const box = (el) => {
    for (let e = el; e && e !== document.body; e = e.parentElement) {
      const s = getComputedStyle(e);
      if (s.visibility === 'hidden' || s.opacity === '0') return null;
      if (s.overflowX !== 'visible' || s.position === 'fixed' || s.position === 'absolute' || e instanceof SVGElement) return null;
      if (e.matches('figure, main, .toc, nav, aside')) return e;
    }
    return null;
  };
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = texts.nextNode());) {
    if (!n.data.trim()) continue;
    const at = box(n.parentElement);
    if (!at) continue;
    const r = document.createRange(); r.selectNodeContents(n);
    const edge = at.getBoundingClientRect().right;
    for (const q of r.getClientRects()) {
      const px = Math.round(q.right - edge);
      if (q.width > 1 && px > 1 && px > (seen.get(at)?.[2] ?? 0)) seen.set(at, [at.tagName.toLowerCase() + (at.className ? '.' + at.className : ''), n.data.trim().slice(0, 40), px]);
    }
  }
  return [...seen.values()].sort((a, b) => b[2] - a[2]).slice(0, 4);
})()`;

export async function pages(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const go = async (url) => {
    await p.s('Page.navigate', { url });
    return p.until(`location.href.split('#')[0] === ${JSON.stringify(url)} && document.readyState === 'complete'`, 20000);
  };
  const links = `[...document.querySelectorAll('a[href]')].map((a) => a.href.split('#')[0]).filter((h) => h.startsWith(location.origin) && /(\\.html|\\/)$/.test(h) && !/\\/(play|assets)\\//.test(h))`;
  const todo = new Set();
  for (const from of ['/', '/guide.html']) {
    const url = new URL(from, ctx.url).href;
    if (!await go(url)) { res.fails.push(`${from} does not load`); continue; }
    todo.add(url);
    for (const l of await p.eval(links)) todo.add(l);
  }
  if (todo.size < 10) res.fails.push(`only ${todo.size} pages found`);
  for (const url of todo) {
    if (!await go(url)) { res.fails.push(`${new URL(url).pathname} does not load`); continue; }
    for (const [width, height] of sc.sizes) {
      await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
      await sleep(60);
      for (const [where, text, px] of await p.eval(OUT)) res.fails.push(`${new URL(url).pathname} at ${width} px: "${text}" sticks ${px} px out of ${where}`);
    }
  }
  const play = new URL('/play/', ctx.url).href;
  for (const width of [1866, 1480]) {
    await p.s('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
    if (!await go(play)) { res.fails.push('/play/ does not load'); break; }
    const off = await p.eval(`(() => { const r = document.querySelector('.play-split').getBoundingClientRect(); return Math.round(Math.max(r.left, innerWidth - r.right)); })()`);
    if (off > 1) res.fails.push(`/play/ at ${width} px: ${off} px beside the playground stay empty`);
  }
  res.info.pages = todo.size;
  return res;
}
