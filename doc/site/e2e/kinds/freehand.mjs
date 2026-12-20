// Drawing by hand in the figure editor (views.ts `drawing`, strokes.ts): strokes on the canvas as a hand makes them, the
// statements they become. Scenario fields: `check`, `theme`, `size` (a phone's is drawn with a finger).
import { sleep } from '../lib.mjs';
import { setText } from '../engine.mjs';
import { open } from './tikz.mjs';

const J = JSON.stringify;
const DOC = `\\documentclass{article}
\\usepackage{tikz}
\\begin{document}
\\begin{tikzpicture}[box/.style={draw, rounded corners, minimum width=2cm, minimum height=1cm}]
  \\node[box] (s1) at (0,0) {One};
  \\node[box] (s2) at (5,0) {Two};
\\end{tikzpicture}
\\end{document}
`;
const CANVAS = 'dialog[open] .tv-canvas';
/** Strokes through `pts` (cm, y up), a little shaky, by mouse or finger. */
async function stroke(p, pts, finger) {
  const at = [];
  pts.slice(1).forEach((b, i) => { const a = pts[i], n = Math.max(4, Math.round(Math.hypot(b[0] - a[0], b[1] - a[1]) * 6)); for (let k = i ? 1 : 0; k <= n; k++) at.push([a[0] + (b[0] - a[0]) * k / n + 0.015 * Math.sin(k * 7 + i), a[1] + (b[1] - a[1]) * k / n + 0.015 * Math.cos(k * 5)]); });
  const xy = await p.eval(`(() => { const s = document.querySelector('${CANVAS}'), m = s.getScreenCTM(); return ${J(at)}.map(([x, y]) => [m.a * x + m.e, m.d * -y + m.f]); })()`);
  const send = (type, [x, y]) => finger ? p.s('Input.dispatchTouchEvent', { type: { mousePressed: 'touchStart', mouseMoved: 'touchMove', mouseReleased: 'touchEnd' }[type], touchPoints: type === 'mouseReleased' ? [] : [{ x, y }] })
    : p.s('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  await send('mousePressed', xy[0]);
  for (const q of xy.slice(1)) await send('mouseMoved', q);
  await send('mouseReleased', xy.at(-1));
  await sleep(100);
}
const arc = (cx, cy, r, from, to) => Array.from({ length: 25 }, (_, i) => { const t = from + (to - from) * i / 24; return [cx + r * Math.cos(t), cy + r * Math.sin(t)]; });

export async function freehand(p, sc) {
  const r = { name: sc.name, fails: [], perf: [], info: {} }, fail = (m) => r.fails.push(m), finger = !!sc.size;
  const [width, height] = sc.size ?? [1400, 900];
  await p.s('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: finger });
  if (finger) await p.s('Emulation.setTouchEmulationEnabled', { enabled: true });
  await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: sc.theme ?? 'light' }] });
  await open(p, 'hello.tex');
  await setText(p, DOC);
  if (!await p.until(`(() => { const h = satexHealth(); return h.text.includes('(s2)') && !h.busy && !h.running && !h.pending; })()`, 60000)) throw new Error(`no run of the text ended: ${J(await p.eval(`(({ busy, running, pending, text }) => ({ busy, running, pending, text: text.length }))(satexHealth())`))}`);
  await p.eval(`satexWidget('tikz', 4, 3)`);
  if (!await p.until(`document.querySelector('${CANVAS}')?.getBoundingClientRect().width > 50`, 60000)) throw new Error('the figure editor did not open');
  const chips = () => p.eval(`[...document.querySelectorAll('dialog[open] .tv-readings .tv-chip')].map((b) => (b.ariaPressed === 'true' ? '*' : '') + b.textContent)`);
  const tool = () => p.eval(`document.querySelector('${CANVAS}').dataset.tool`);
  const drawn = async (want, ...strokes) => {
    for (const s of strokes) await stroke(p, s, finger);
    const c = await chips();
    (r.info.chips ??= []).push(c);
    if (!c.includes(`*${want}`)) fail(`${want}: read as ${J(c)}`);
    if (want !== 'Circle' && c.length < 2) fail(`${want}: no other reading offered`);
  };
  await p.eval(`document.querySelector('${CANVAS}').focus()`);
  await p.key('d');
  if (await tool() !== 'draw') fail('D does not take the pen');
  await drawn('Rectangle', [[-1, 1.5], [1.1, 1.6], [1, 2.5], [-1, 2.4], [-0.95, 1.6]]);
  await drawn('Arrow', [[1.1, 0.05], [3.9, 0.1]], [[3.4, 0.4], [3.95, 0.05], [3.4, -0.3]]);
  r.shot = await p.shot(`${sc.name}-arrow.png`);
  await drawn('Circle', arc(2.5, 2, 0.5, 1, 7.4));
  await p.shot(`${sc.name}-circle.png`);
  await drawn('Polygon', [[4, 1.5], [6, 1.5], [5, 2.5], [4.05, 1.6]]);
  await drawn('Curve', arc(2.5, -0.2, 1.5, Math.PI * 1.15, Math.PI * 1.85).map(([x, y]) => [x, y + 0.9]));
  await p.s('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'z', code: 'KeyZ', windowsVirtualKeyCode: 90, modifiers: 2 });
  await p.s('Input.dispatchKeyEvent', { type: 'keyUp', key: 'z', code: 'KeyZ', windowsVirtualKeyCode: 90, modifiers: 2 });
  await drawn('Arrow', [[0, 1.4], [0.05, 0.6]], [[-0.25, 0.85], [0, 0.55], [0.25, 0.85]]);
  for (const name of ['Line', 'Arrow']) {
    await p.eval(`[...document.querySelectorAll('dialog[open] .tv-readings .tv-chip')].find((b) => b.textContent === '${name}')?.click()`);
    if (!(await chips()).includes(`*${name}`)) fail(`the chip ${name} does not take: ${J(await chips())}`);
  }
  await p.eval(`document.querySelector('${CANVAS}').focus()`);
  await p.key('Escape');
  if (await tool() !== 'select') fail('Escape does not leave the tool');
  if (!await p.eval(`!!document.querySelector('${CANVAS}')`)) throw new Error('Escape closed the dialog');
  const over = await p.eval(`document.documentElement.scrollWidth > innerWidth || (() => { const d = document.querySelector('dialog[open]').getBoundingClientRect(); return [...document.querySelectorAll('dialog[open] .tv-tools button')].some((b) => b.getBoundingClientRect().right > d.right + 0.5); })()`);
  if (over) fail('the tool bar leaves the dialog');
  await p.shot(`${sc.name}-all.png`);
  await p.eval(`[...document.querySelectorAll('dialog[open] .tv-primary')].find((b) => b.textContent === 'Apply').click()`);
  if (!await p.until(`satexHealth().text.includes('(s3)')`, 60000)) throw new Error(`not written: ${J(await p.eval(`document.querySelector('dialog[open] .tv-foot')?.textContent ?? ''`))}`);
  const text = await p.eval('satexHealth().text'), want = DOC.replace('{Two};\n', `{Two};
  \\node[box] (s3) at (0,2) {};
  \\draw[->] (s1) -- (s2);
  \\node[draw, circle, minimum size=1cm] (s4) at (2.5,2) {};
  \\draw (4,1.5) -- (6,1.5) -- (5,2.5) -- cycle;
  \\draw[->] (s3) -- (s1);
`);
  r.info.text = text;
  if (text !== want) fail(`the text: want\n${want}\ngot\n${text}`);
  return r;
}
