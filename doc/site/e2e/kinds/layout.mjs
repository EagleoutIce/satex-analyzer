// The look of the pages, measured: at each width and in both colour schemes nothing overflows the page, no two text
// boxes overlap, the items of a row share their centre and every image drew. Scenario fields: `pages` (paths from the
// site's root), `rows` ([row selector, item selector,
// one line at every width], measured on every page that has the row).
import { ctx } from '../engine.mjs';

const SIZES = [[360, 740], [768, 1000], [1280, 860], [1920, 1000]];
/** How far the centres of two items on one line may lie apart, in px. */
const OFF = 1.5;

/** In the page: the faults of what stands there now. */
function measure(rows, off) {
  const out = [], W = document.documentElement.clientWidth;
  const name = (e) => e.tagName.toLowerCase() + (e.id ? `#${e.id}` : '') + [...e.classList].map((c) => `.${c}`).join('');
  const shown = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const scroll = document.documentElement.scrollWidth - W;
  if (scroll > 1) {
    const wide = [...document.querySelectorAll('body *')].find((e) => {
      if (e.getBoundingClientRect().right <= W + 1 || !shown(e)) return false;
      for (let a = e.parentElement; a && a !== document.body; a = a.parentElement) if (getComputedStyle(a).overflowX !== 'visible') return false;
      return true;
    });
    out.push(`the page scrolls ${scroll}px sideways${wide ? `: ${name(wide)} "${wide.textContent.trim().slice(0, 40)}"` : ''}`);
  }
  // text boxes, cut by the ancestors that clip or scroll them
  const boxes = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), range = document.createRange();
  for (let n; (n = walk.nextNode());) {
    const e = n.parentElement;
    // a drawing and a formula place their own glyphs; what hides from assistive technology is decoration
    if (!n.data.trim() || !shown(e) || e.closest('svg, math, [aria-hidden=true], script, style')) continue;
    range.selectNodeContents(n);
    for (const q of range.getClientRects()) {
      let { left: l, top: t, right: r, bottom: b } = q;
      for (let a = e; a && a !== document.body; a = a.parentElement) {
        const s = getComputedStyle(a);
        if (s.overflowX === 'visible' && s.overflowY === 'visible') continue;
        const c = a.getBoundingClientRect();
        l = Math.max(l, c.left); t = Math.max(t, c.top); r = Math.min(r, c.right); b = Math.min(b, c.bottom);
      }
      if (r - l > 1 && b - t > 1) boxes.push({ l, t, r, b, e, s: n.data.trim().slice(0, 30) });
    }
  }
  boxes.sort((a, b) => a.t - b.t);
  // a menu, dialog or card and what sticks to an edge (a header, a list's footer) lie over the page on purpose
  const layer = (e) => {
    for (let a = e; a && a !== document.body; a = a.parentElement) if (a.matches('dialog, header, [popover], [role=tooltip], [role=menu], [role=listbox]') || getComputedStyle(a).position === 'sticky') return a;
  };
  for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length && boxes[j].t < boxes[i].b; j++) {
    const a = boxes[i], b = boxes[j], w = Math.min(a.r, b.r) - Math.max(a.l, b.l), h = Math.min(a.b, b.b) - b.t;
    if (a.e !== b.e && w > 2 && h > .3 * Math.min(a.b - a.t, b.b - b.t) && layer(a.e) === layer(b.e)) out.push(`"${a.s}" (${name(a.e)}) overlaps "${b.s}" (${name(b.e)})`);
  }
  for (const [row, items, single] of rows) for (const at of document.querySelectorAll(row)) {
    const set = [...at.querySelectorAll(items)].filter((e) => shown(e) && getComputedStyle(e).position !== 'absolute').map((e) => [e, e.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
    for (const [i, [a, p]] of set.entries()) for (const [b, q] of set.slice(i + 1)) {
      // the same line: they share more than half of the lower one (a wrapped row has several)
      if (Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top) < .5 * Math.min(p.height, q.height)) {
        if (single) out.push(`${row} wraps: ${name(b)} stands on another line than ${name(a)}`);
        continue;
      }
      const d = (q.top + q.bottom - p.top - p.bottom) / 2;
      if (Math.abs(d) > off) out.push(`in ${row}, ${name(b)} sits ${d.toFixed(1)}px off the centre of ${name(a)}`);
    }
  }
  for (const i of document.images) if (i.complete && !i.naturalWidth && shown(i)) out.push(`image not drawn: ${i.getAttribute('src')}`);
  return [...new Set(out)];
}

export async function layout(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} };
  const scheme = (value) => p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
  for (const path of sc.pages) for (const [width, height] of SIZES) {
    await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await scheme('light');
    // loaded afresh at each width: the page's scripts lay some things out once
    await p.s('Page.navigate', { url: 'about:blank' });
    const url = new URL(path, new URL('/', ctx.url)).href;
    await p.s('Page.navigate', { url });
    if (!await p.until(`location.href.startsWith(${JSON.stringify(url)}) && document.readyState === 'complete' && document.fonts.status === 'loaded'`, 60000)) {
      res.fails.push(`${path} at ${width}: did not load`);
      continue;
    }
    // the schemes share one geometry unless a rule asks for the scheme: each is measured, the page loaded once
    for (const look of ['light', 'dark']) {
      await scheme(look);
      const faults = await p.eval(`new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok((${measure})(${JSON.stringify(sc.rows)}, ${OFF})))))`);
      if (!faults.length) continue;
      res.fails.push(`${path} at ${width} ${look}: ${faults.slice(0, 4).join('; ')}${faults.length > 4 ? ` and ${faults.length - 4} more` : ''}`);
      res.shot ??= await p.shot(`${sc.name}-${path.replaceAll('/', '_')}-${width}-${look}.png`);
    }
  }
  return res;
}
