// The Draw dialog (draw.ts) driven as a person draws: strokes and taps on the pad, its keys and buttons, per view
// size and theme. Scenario fields: `check` (what is drawn and asserted), `size` ([w, h], default the suite's), `theme`.
import { readFileSync } from 'node:fs';
import { sleep } from '../lib.mjs';
import { setText } from '../engine.mjs';
import { open } from './tikz.mjs';
import { drawings, holds } from '../fixtures/draw-everyday.mjs';

const J = JSON.stringify;
/** The pad's inked pixels. */
/** Ink counts alike: a stroke drawn piece by piece and drawn again whole differ by a few edge pixels. */
const near = (a, b) => Math.abs(a - b) <= 0.02 * Math.max(a, b);
const INK = `(() => { const c = document.getElementById('draw-pad'), d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 3; i < d.length; i += 4) if (d[i] > 40) n++; return n; })()`;

/** A stroke through `pts` (shares of the pad's box), as a mouse draws it; one point is a tap. */
async function stroke(p, pts) {
  const b = await p.eval(`(() => { const b = document.getElementById('draw-pad').getBoundingClientRect(); return [b.left, b.top, b.width, b.height]; })()`);
  const at = pts.map(([x, y]) => [b[0] + x * b[2], b[1] + y * b[3]]);
  await p.s('Input.dispatchMouseEvent', { type: 'mousePressed', x: at[0][0], y: at[0][1], button: 'left', buttons: 1, clickCount: 1 });
  for (const [x, y] of at.slice(1)) await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'left', buttons: 1 });
  await p.s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: at.at(-1)[0], y: at.at(-1)[1], button: 'left', buttons: 0, clickCount: 1 });
  await sleep(120);
}
/** Ctrl (+Shift) with a letter key. */
async function chord(p, k, shift = false) {
  const m = 2 | (shift ? 8 : 0), key = shift ? k.toUpperCase() : k;
  await p.s('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, code: `Key${k.toUpperCase()}`, windowsVirtualKeyCode: k.toUpperCase().charCodeAt(0), modifiers: m });
  await p.s('Input.dispatchKeyEvent', { type: 'keyUp', key, code: `Key${k.toUpperCase()}`, windowsVirtualKeyCode: k.toUpperCase().charCodeAt(0), modifiers: m });
  await sleep(120);
}

export async function draw(p, sc) {
  const r = { name: sc.name, fails: [], perf: [], info: {} }, fail = (m) => r.fails.push(m);
  // the document is opened at the suite's size: a phone's width hides the examples list the press needs
  if (sc.text) { await open(p, 'hello.tex'); await setText(p, sc.text.replace('|', '')); await p.key('ArrowLeft'); for (let k = sc.text.split('|')[1].length; k > 1; k--) await p.key('ArrowLeft'); }
  if (sc.size || sc.theme) {
    const [width, height] = sc.size ?? [1400, 900];
    await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: width < 500 });
    await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme ?? 'light' }] });
  }
  await p.eval(`document.getElementById('draw-open').click()`);
  if (!await p.until(`document.getElementById('play-draw').open && document.getElementById('draw-pad').getBoundingClientRect().width > 50`, 10000)) throw new Error('the Draw dialog did not open');
  const text0 = await p.eval('satexHealth().text');
  if (sc.check === 'dot') {
    await stroke(p, [[0.5, 0.5]]);
    const n = await p.eval(INK);
    if (!(n > 20)) fail(`a tap inks no dot (${n} px)`);
  } else if (sc.check === 'undo') {
    await stroke(p, [[0.2, 0.2], [0.8, 0.2]]);
    const a = await p.eval(INK);
    await stroke(p, [[0.2, 0.7], [0.8, 0.7]]);
    const ab = await p.eval(INK);
    await chord(p, 'z');
    if (!near(await p.eval(INK), a)) fail(`Ctrl+Z: want the first stroke alone (${a} px), got ${await p.eval(INK)}`);
    await chord(p, 'z', true);
    if (!near(await p.eval(INK), ab)) fail(`Ctrl+Shift+Z: want both strokes (${ab} px), got ${await p.eval(INK)}`);
    await p.click('#draw-clear');
    await sleep(120);
    if (await p.eval(INK) !== 0) fail('clear left ink');
    await p.click('#draw-undo');
    await sleep(120);
    if (!near(await p.eval(INK), ab)) fail(`the undo button after clear: want both strokes back, got ${await p.eval(INK)} px`);
    if (!await p.eval(`document.getElementById('play-draw').open`)) fail('the dialog closed');
  } else if (sc.check === 'fit') {
    await stroke(p, [[0.1, 0.5], [0.9, 0.5]]);
    const fit = await p.eval(`(() => { const d = document.getElementById('play-draw').getBoundingClientRect(), pad = document.getElementById('draw-pad'), cs = getComputedStyle(pad), lum = (c) => { const [r, g, b] = c.match(/[\\d.]+/g).map(Number); return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255; };
      const out = [...document.querySelectorAll('#play-draw .draw-tools button, #draw-pad')].filter((e) => { const b = e.getBoundingClientRect(); return b.left < d.left - 0.5 || b.right > d.right + 0.5; }).map((e) => e.id);
      return { over: document.documentElement.scrollWidth > innerWidth, out, contrast: Math.abs(lum(cs.color) - lum(cs.backgroundColor)) }; })()`);
    r.info.fit = fit;
    if (fit.over) fail('the page scrolls sideways');
    if (fit.out.length) fail(`outside the dialog: ${fit.out.join(', ')}`);
    if (fit.contrast < 0.5) fail(`the ink hardly shows on the pad (contrast ${fit.contrast.toFixed(2)})`);
  } else if (sc.check === 'rank' || sc.check === 'everyday') {
    // rank: each symbol drawn plainly (fixtures/draw-strokes.json, strokes in [-1, 1]) is among the first `sc.top` rows;
    // everyday: drawings of fixtures/draw-everyday.mjs, all of `sc.only`'s symbols or else one of each in turn (its first
    // drawing plain, the next reversed, …), right first at least `sc.top1` of the time and among the first five `sc.top5`
    const shapes = sc.check === 'rank'
      ? Object.entries(JSON.parse(readFileSync(new URL('../fixtures/draw-strokes.json', import.meta.url), 'utf8'))).map(([name, { re, strokes }]) => [name, (t) => new RegExp(re).test(t), strokes])
      : drawings().filter(([sym], i) => sc.only ? sc.only.includes(sym) : i % 8 === Math.floor(i / 8) % 8).map(([sym, v, want, strokes]) => [`${sym} ${v}`, holds(want), strokes]);
    const ranks = [];
    for (const [name, has, strokes] of shapes) {
      await p.click('#draw-clear');
      for (const st of strokes) await stroke(p, st.map(([x, y]) => [0.5 + 0.4 * x, 0.5 + 0.4 * y]));
      await sleep(sc.check === 'rank' ? 400 : 150);
      if (!await p.until(`!document.querySelector('#draw-list.refining') && document.querySelectorAll('#draw-list .draw-glyph').length > 0`, 240000)) { fail(`${name}: no list`); continue; }
      await sleep(sc.check === 'rank' ? 400 : 150);
      const rows = await p.eval(`[...document.querySelectorAll('#draw-list > li.draw-row')].map((li) => [...li.querySelectorAll('code')].map((c) => c.textContent).join(' '))`), k = rows.findIndex(has);
      (r.info.ranks ??= {})[name] = k < 0 ? null : k + 1;
      ranks.push(k);
      if (sc.check === 'rank' && (k < 0 || k >= sc.top)) fail(`${name}: want a place in the first ${sc.top}, got ${k < 0 ? `none of ${rows.length}` : k + 1} (top: ${rows.slice(0, 3).join(' | ').slice(0, 120)})`);
    }
    if (sc.check === 'everyday') {
      const share = (n) => ranks.filter((k) => k >= 0 && k < n).length / ranks.length;
      Object.assign(r.info, { top1: share(1), top5: share(5) });
      const missed = Object.entries(r.info.ranks).filter(([, k]) => k !== 1).map(([n, k]) => `${n} (${k ?? '-'})`).join(', ').slice(0, 300);
      if (share(1) < sc.top1) fail(`first ${(100 * share(1)).toFixed(1)} % of ${ranks.length}, want ${100 * sc.top1} %; not first: ${missed}`);
      if (share(5) < sc.top5) fail(`among the first five ${(100 * share(5)).toFixed(1)} %, want ${100 * sc.top5} %`);
    }
  } else if (sc.check === 'ink') {
    // formulas drawn as a whole, each symbol read: in pixels of the wide pad (512 x 256), put in and inserted as one
    await p.click('#draw-search');
    await p.eval(`document.activeElement.blur()`);
    await p.key('f');
    if (!await p.until(`!document.getElementById('draw-f').hidden && document.getElementById('draw-pad').width === 512`, 5000)) throw new Error('F opens no formula pad');
    const px = (...pts) => stroke(p, pts.map(([x, y]) => [x / 512, y / 256]));
    const circle = (cx, cy, rx, ry, from, to, n = 16) => Array.from({ length: n + 1 }, (_, i) => { const t = from + (to - from) * i / n; return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)]; });
    const read = async (want, name) => {
      const src = () => p.eval(`document.querySelector('#draw-f-ink code')?.textContent ?? ''`);
      if (!await p.until(`document.querySelector('#draw-f-ink code')?.textContent === ${J(want)}`, 20000)) fail(`${name}: want ${want}, read ${await src()}`);
      (r.info.parts ??= {})[name] = await p.eval(`[...document.querySelectorAll('#draw-f-ink [data-part]')].map((b) => b.title)`);
      await p.shot(`${sc.name}-${name}.png`);
      const fit = await p.eval(`(() => { const d = document.getElementById('play-draw').getBoundingClientRect(), list = document.getElementById('draw-list').getBoundingClientRect(); return { out: [...document.querySelectorAll('#draw-f button, #draw-f input, #draw-pad')].filter((e) => { const b = e.getBoundingClientRect(); return b.width && (b.left < d.left - 0.5 || b.right > d.right + 0.5); }).map((e) => e.id || e.title), over: document.documentElement.scrollWidth > innerWidth, pad: document.getElementById('draw-pad').getBoundingClientRect().width, list: list.height }; })()`);
      (r.info.fit ??= {})[name] = fit;
      if (fit.out.length || fit.over) fail(`${name}: does not fit: ${J(fit)}`);
    };
    // the pad stays where it is while the readings appear, or the next stroke misses it
    const top = () => p.eval(`document.getElementById('draw-pad').getBoundingClientRect().top`), top0 = await top();
    // x^2 + 1/2
    await px([40, 100], [58, 125], [80, 155]);
    await px([82, 100], [60, 128], [38, 156]);
    await px([100, 72], [106, 62], [116, 60], [123, 68], [120, 80], [108, 94], [98, 104], [112, 103], [128, 104]);
    await px([165, 128], [190, 129], [215, 128]);
    await px([190, 102], [191, 128], [190, 154]);
    await px([275, 128], [320, 127], [365, 128]);
    await px([308, 70], [321, 56], [321, 85], [322, 112]);
    await px([300, 160], [308, 146], [322, 144], [332, 154], [326, 170], [312, 186], [299, 200], [318, 199], [338, 200]);
    if (Math.abs(await top() - top0) > 1) fail(`the pad moved by ${await top() - top0} px while drawing`);
    await read('x^2+\\frac{1}{2}', 'sum');
    // another reading, then the first one again; Ctrl+Z takes the last stroke back, not the field's text
    await p.eval(`document.querySelector('#draw-f-ink [data-part="0"]').click()`);
    const was = await p.eval(`document.querySelector('#draw-f-ink code').textContent`);
    await p.eval(`document.querySelector('#draw-f-ink [data-read]').click()`);
    if (await p.eval(`document.querySelector('#draw-f-ink code').textContent`) === was) fail('another reading does not take');
    await p.eval(`document.querySelector('#draw-f-ink [data-read="0"]').click()`);
    if (await p.eval(`document.querySelector('#draw-f-ink code').textContent`) !== was) fail('the first reading does not come back');
    await chord(p, 'z');
    // the fraction loses its denominator
    if (!await p.until(`!document.querySelector('#draw-f-ink code').textContent.includes('2}')`, 5000)) fail(`Ctrl+Z does not take the last symbol back: ${await p.eval(`document.querySelector('#draw-f-ink code').textContent`)}`);
    await chord(p, 'z', true);
    if (!await p.until(`document.querySelector('#draw-f-ink code').textContent === ${J(was)}`, 5000)) fail('Ctrl+Shift+Z does not bring it back');
    await p.click('#draw-f-take');
    if (!await p.until(`document.getElementById('draw-f-src').value === 'x^2+\\\\frac{1}{2}' && document.getElementById('draw-f-ink').hidden`, 5000)) fail(`not put in: ${await p.eval(`document.getElementById('draw-f-src').value`)}`);
    if (await p.eval(INK)) fail('the ink stays after it was put in');
    // + sqrt(alpha), by the document's own name for it, inserted straight from the ink
    await px([30, 128], [55, 129], [80, 128]);
    await px([55, 102], [56, 128], [55, 154]);
    await px([120, 140], [135, 130], [158, 200], [190, 60], [270, 59], [360, 60]);
    await px([300, 98], [285, 125], [268, 150], [248, 152], [238, 136], [244, 114], [260, 106], [276, 120], [290, 146], [304, 152]);
    await read('+\\sqrt{\\al}', 'root');
    r.shot = await p.shot(`${sc.name}.png`);
    await p.key('Escape');
    if (!await p.eval(`document.getElementById('play-draw').open && document.getElementById('draw-f').hidden`)) fail('Escape closes more than the formula');
    if (await p.eval(INK) === 0) fail('Escape drops the ink');
    await p.key('f');
    await p.until(`!!document.querySelector('#draw-f-ink code')`, 5000);
    const t0 = Date.now();
    await p.click('#draw-f-insert');
    const want = 'x^2+\\frac{1}{2}+\\sqrt{\\al}';
    if (!await p.until(`satexHealth().text.includes(${J(want)})`, 15000)) fail(`not inserted: ${J((await p.eval('satexHealth().text')).slice(0, 400))}`);
    r.info.insertMs = Date.now() - t0;
    r.info.text = await p.eval('satexHealth().text');
    if (!/^Text .*al\}.*\n\\end\{document\}/m.test(r.info.text)) fail(`not at the caret: ${J(r.info.text)}`);
    return r;
  } else if (sc.check === 'formula') {
    // the formula bar: a fraction's slots filled by typing and Tab, a superscript, then Insert
    await p.click('#draw-formula');
    await p.click('[data-t=frac]');
    await p.s('Input.insertText', { text: 'a' });
    await p.key('Tab');
    await p.s('Input.insertText', { text: 'b' });
    await p.click('[data-t=sup]');
    await p.s('Input.insertText', { text: '2' });
    const bar = await p.eval(`(() => { const i = document.getElementById('draw-f-src'), d = document.getElementById('play-draw').getBoundingClientRect(), f = document.getElementById('draw-f').getBoundingClientRect();
      return { src: i.value, boxes: (document.getElementById('draw-f-view').innerHTML.match(/□/g) ?? []).length, inside: f.left >= d.left && f.right <= d.right, over: document.documentElement.scrollWidth > innerWidth }; })()`);
    r.info.bar = bar;
    if (bar.src !== '\\frac{a}{b^{2}}') fail(`the formula's LaTeX: want \\frac{a}{b^{2}}, got ${J(bar.src)}`);
    if (bar.boxes) fail(`${bar.boxes} empty slots drawn in a full formula`);
    if (!bar.inside || bar.over) fail('the formula bar does not fit the dialog');
    r.shot = await p.shot(`${sc.name}-bar.png`);
    await p.click('#draw-f-insert');
    if (!await p.until(`satexHealth().text.includes('\\\\frac{a}{b^2}')`, 15000)) fail(`not inserted: ${J((await p.eval('satexHealth().text')).slice(0, 300))}`);
    const t1 = await p.eval('satexHealth().text'), m = /(\\\(|\$)\\frac\{a\}\{b\^2\}(\\\)|\$)/.exec(t1);
    if (!m) fail('the formula is not inline math');
    else if (t1.slice(0, m.index) + t1.slice(m.index + m[0].length) !== text0) fail('more than the formula changed');
    if (await p.eval(`document.getElementById('play-draw').open`)) fail('the dialog stayed open');
    return r;
  }
  if (sc.check === 'figure') {
    // the symbol pad's Figure button: a new picture at the caret, the figure editor open with the pen
    r.shot = await p.shot(`${sc.name}-pad.png`);
    await p.click('#draw-figure');
    if (!await p.until(`document.querySelector('dialog[open] .tv-canvas')?.dataset.tool === 'draw'`, 60000)) { fail('Figure does not open the figure editor with the pen'); return r; }
    if (await p.eval(`document.getElementById('play-draw').open`)) fail('the symbol dialog stayed open');
    if (!(await p.eval('satexHealth().text')).includes('\\begin{tikzpicture}')) fail('no picture at the caret');
    if (await p.eval(`document.documentElement.scrollWidth > innerWidth`)) fail('the page scrolls sideways');
    r.shot = await p.shot(`${sc.name}-editor.png`);
    return r;
  }
  // nothing drawn reaches the document: the editor's text stays as it was
  if (await p.eval('satexHealth().text') !== text0) fail('the editor text changed');
  r.shot = await p.shot(`${sc.name}.png`);
  return r;
}
