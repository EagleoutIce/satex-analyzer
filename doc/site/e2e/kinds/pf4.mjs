// The playground's chrome on a phone and under the mouse (browser audit, 2026-12-23). Field: none. One page, six checks:
//  - a dialog fits the visible viewport after a rotation (landscape 740x360): the Draw pad and its results stay reachable
//  - Editor -> Typeset -> Editor tab round trip: the editor has the focus again and takes the next key
//  - the PDF bar at 360 px: its state reads whole and every control stays inside the bar
//  - a toast stands above the status bar and tabs
//  - a drag over the Typeset view selects text, never the margin's source line numbers
//  - a click on plain chrome returns the focus to the editor, as a closed dialog does
import { sleep } from '../lib.mjs';

const DOC = '\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nAlpha beta gamma delta.\n\nSecond paragraph with more words here.\n\\end{document}\n';
const view = `document.querySelector('#play-editor .cm-editor').satexView`;
const src = (p) => p.eval(`${view}.state.doc.toString()`);
const size = async (p, width, height, mobile = true) => {
  await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile });
  await sleep(500);
};
const tab = (p, panel) => p.click(`.side-tabs [data-panel=${panel}]`);

/** Draw open on a portrait phone, then rotated: the dialog inside the viewport, the pad whole in it, the results one scroll away. */
async function drawRotated(p) {
  const fails = [];
  await size(p, 360, 740);
  await p.eval(`document.getElementById('draw-open').click()`);
  if (!await p.until(`document.getElementById('play-draw').open && document.getElementById('draw-pad').getBoundingClientRect().width > 50`, 10000)) return ['the Draw dialog did not open'];
  await size(p, 740, 360);
  const m = await p.eval(`(() => { const d = document.getElementById('play-draw'), r = (e) => { const b = e.getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom]; };
    const dr = r(d), pad = r(document.getElementById('draw-pad'));
    d.scrollTop = d.scrollHeight;
    return { vp: [innerWidth, innerHeight], dr, pad, list: r(document.getElementById('draw-list')), after: r(d), scrolls: d.scrollHeight > d.clientHeight }; })()`);
  if (m.dr[0] < 0 || m.dr[1] < 0 || m.dr[2] > m.vp[0] || m.dr[3] > m.vp[1]) fails.push(`the dialog [${m.dr.map(Math.round)}] leaves the viewport ${m.vp}`);
  if (m.pad[3] > m.dr[3] || m.pad[1] < m.dr[1] || m.pad[3] - m.pad[1] < 100) fails.push(`the pad [${m.pad.map(Math.round)}] is not whole inside the dialog [${m.dr.map(Math.round)}]`);
  if (m.list[1] > m.after[3] && !m.scrolls) fails.push('the results are out of reach: the dialog does not scroll');
  await p.key('Escape');
  await size(p, 1400, 900, false);
  return fails;
}

/** The editor holds the caret, the Typeset tab, then Editor again: the focus is in the editor and a key lands in the source. */
async function tabRoundTrip(p) {
  const fails = [];
  await size(p, 360, 740);
  await tab(p, 'play-typeset').catch(() => {});
  await p.click('#phone-editor');
  await sleep(300);
  await p.eval(`(() => { const v = ${view}, at = v.state.doc.toString().indexOf('Alpha') + 5; v.dispatch({ selection: { anchor: at } }); v.focus(); })()`);
  await tab(p, 'play-typeset');
  await sleep(500);
  await p.click('#phone-editor');
  await sleep(500);
  const on = await p.eval(`document.activeElement?.classList.contains('cm-content')`);
  if (!on) fails.push(`back on the Editor tab the focus is on ${await p.eval(`document.activeElement?.tagName + '.' + document.activeElement?.className`)}, not the editor`);
  await p.key('Z');
  if (!(await src(p)).includes('AlphaZ')) fails.push('the key after the round trip did not reach the source');
  await p.key('Backspace');
  const ring = await p.eval(`getComputedStyle(document.getElementById('phone-editor')).outlineStyle`);
  if (ring !== 'none' && await p.eval(`document.activeElement === document.getElementById('phone-editor')`)) fails.push('the Editor tab keeps the focus');
  return fails;
}

/** The PDF tab at 360 px once the build has ended: the state is whole (no ellipsis) and no control sticks out of the bar. */
async function pdfBar(p) {
  const fails = [];
  await size(p, 360, 740);
  await tab(p, 'play-pdf');
  if (!await p.until(`!/setting up|compiling|building/i.test(document.getElementById('pdf-status')?.textContent ?? 'x') && (document.getElementById('pdf-status')?.textContent ?? '').trim() !== ''`, 180000)) return ['the PDF state never settled'];
  await sleep(500);
  const m = await p.eval(`(() => { const bar = document.querySelector('#play-pdf .pdf-bar'), st = document.getElementById('pdf-status'), b = bar.getBoundingClientRect();
    const out = [...bar.querySelectorAll('button, select, input, summary')].filter((e) => e.checkVisibility() && e.getClientRects().length).map((e) => [e.id || e.textContent.trim().slice(0, 10), e.getBoundingClientRect()]).filter(([, r]) => r.right > b.right + 1 || r.left < b.left - 1).map(([n]) => n);
    return { cut: st.scrollWidth > st.clientWidth + 1, text: st.textContent.trim().slice(0, 60), out, wide: bar.scrollWidth > bar.clientWidth + 1 }; })()`);
  if (m.cut) fails.push(`the state is cut: "${m.text}"`);
  if (m.out.length) fails.push(`controls outside the bar: ${m.out.join(', ')}`);
  if (m.wide) fails.push('the bar scrolls sideways');
  await tab(p, 'play-typeset');
  await p.click('#phone-editor');
  return fails;
}

/** A note shown on a phone: its box ends above the status bar. */
async function toastAbove(p) {
  await size(p, 360, 740);
  await p.eval(`satexToast('adds \\\\usepackage{tikz}')`);
  await sleep(500);
  const m = await p.eval(`(() => ({ toast: document.getElementById('play-toast').getBoundingClientRect().bottom, bar: document.querySelector('.statusbar').getBoundingClientRect().top }))()`);
  await sleep(3000);
  return m.toast > m.bar + 0.5 ? [`the toast ends at ${Math.round(m.toast)}, over the status bar from ${Math.round(m.bar)}`] : [];
}

/** A mouse drag over two paragraphs of the Typeset view: the selected text holds no margin line number between them. */
async function tsSelection(p) {
  await size(p, 1400, 900, false);
  await p.eval(`[...document.querySelectorAll('button')].find((e) => e.textContent.trim() === 'Typeset')?.click()`);
  if (!await p.until(`document.getElementById('play-typeset').textContent.includes('Second paragraph')`, 60000)) return ['the Typeset view shows no text'];
  const at = (w, off) => p.eval(`(() => { const t = [...document.querySelectorAll('#play-typeset p.ts .ts-text')].find((e) => e.textContent.includes(${JSON.stringify(w)})); if (!t) return null;
    const n = document.createTreeWalker(t, NodeFilter.SHOW_TEXT).nextNode(), rg = document.createRange(), i = n.textContent.indexOf(${JSON.stringify(w)}) + ${off}; rg.setStart(n, i); rg.setEnd(n, i);
    const b = rg.getBoundingClientRect(); return [b.x, b.y + b.height / 2]; })()`);
  await p.eval(`document.getElementById('ts-type').getAttribute('aria-pressed') === 'true' && document.getElementById('ts-type').click()`);
  const a = await at('beta', 0), c = await at('more words', 4);
  if (!a || !c) return ['no drag ends'];
  await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a[0], y: a[1] });
  await p.s('Input.dispatchMouseEvent', { type: 'mousePressed', x: a[0], y: a[1], button: 'left', buttons: 1, clickCount: 1 });
  for (let i = 1; i <= 10; i++) await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a[0] + (c[0] - a[0]) * i / 10, y: a[1] + (c[1] - a[1]) * i / 10, button: 'left', buttons: 1 });
  await p.s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: c[0], y: c[1], button: 'left', buttons: 0, clickCount: 1 });
  await sleep(300);
  // `Selection.toString` keeps `user-select: none` text, a copy leaves it out: the numbers in the range must carry that style
  const m = await p.eval(`(() => { const s = getSelection(), rg = s.rangeCount ? s.getRangeAt(0) : null; if (!rg) return null; const w = document.createTreeWalker(document.getElementById('play-typeset'), NodeFilter.SHOW_TEXT), bare = [];
    let sel = '', n; while ((n = w.nextNode())) if (rg.intersectsNode(n)) { sel += n.textContent; if (/^\\s*\\d+\\s*$/.test(n.textContent) && getComputedStyle(n.parentElement).userSelect !== 'none') bare.push(n.textContent.trim()); }
    return { sel: s.toString(), bare }; })()`);
  if (!m || !m.sel.includes('gamma') || !m.sel.includes('Second')) return [`the drag selected ${JSON.stringify(m?.sel.slice(0, 80))}`];
  return m.bare.length ? [`line numbers in the selection can be copied: ${m.bare.join(', ')}`] : [];
}

/** The editor focused, then a press on the header's empty corner: the editor has the focus again. */
async function chromeClick(p) {
  await size(p, 1400, 900, false);
  await p.eval(`${view}.focus()`);
  await p.mouse(3, 3, 1);
  await sleep(300);
  const at = await p.eval(`document.activeElement?.tagName + '.' + document.activeElement?.className`);
  return await p.eval(`document.activeElement?.classList.contains('cm-content')`) ? [] : [`after a press on plain chrome the focus is on ${at}`];
}

export async function pf4(p, sc) {
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await p.drv.act({ text: DOC });
  await sleep(1000);
  await p.until(`(() => { const h = satexHealth(); return !h.busy && !h.running && !h.queued && !h.pending; })()`, 120000);
  const checks = { 'draw-rotated': drawRotated, 'tab-round-trip': tabRoundTrip, 'pdf-bar-360': pdfBar, 'toast-above-bar': toastAbove, 'ts-selection': tsSelection, 'chrome-click': chromeClick };
  const results = [];
  for (const [name, f] of Object.entries(checks)) results.push({ name, fails: await f(p).catch((e) => [String(e.message ?? e)]) });
  for (const x of results) console.log(`${x.fails.length ? 'FAIL' : 'pass'} ${x.name} ${x.fails.join(' / ').slice(0, 300)}`);
  return { name: sc.name, fails: results.flatMap((x) => x.fails.map((f) => `${x.name}: ${f}`)), perf: [], info: { actions: results.length } };
}
