import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { still } from '../quiet.mjs';

export const PROBE = `self.satexStill = ${still};\n` + readFileSync(new URL('probe.js', import.meta.url), 'utf8');
/** The one limit of every wait for rest (a fresh profile's first run builds the kernel cache: minutes). */
export const REST_MS = 240000;
/** The input's own rhythm: a gap between keys or mouse events, a press held, a hover dwell. No wait for the page: at most this. */
export const PACE_MAX = 200;
export const pace = (ms) => { if (!(ms <= PACE_MAX)) throw new Error(`pace(${ms}): at most ${PACE_MAX} ms, wait for rest, an event or a condition`); return new Promise((r) => setTimeout(r, ms)); };
const ease = (t) => t < .5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2;

/** Opens an example as a person does: its row, once listed, with the file tree opened first where the screen is too narrow to show it. */
export async function pickExample(d, name) {
  const row = `[data-example="${name}"]`;
  if (!await d.until({ sel: row }, 30000)) throw new Error(`no example ${name} listed`);
  const folded = await d.cond({ hidden: '#play-tree' });
  if (folded) await d.act({ press: { sel: '#play-treetoggle' } });
  await d.act({ press: { sel: row } });
  if (folded) await d.act({ press: { sel: '#play-treetoggle' } });
}

// `rests`: a step without a condition of its own ends when the page is at rest again (the e2e suite; a recording keeps its own times)
export function driver(send, { scale = () => 1, deadline = () => Infinity, rests = false, linger = pace } = {}) {
  let at = [1, 1];
  const d = {
    async run(cmd) {
      const r = await send('Runtime.evaluate', { expression: `satexTest.run(${JSON.stringify(cmd)})`, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(`${JSON.stringify(cmd).slice(0, 120)}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
      return r.result?.value;
    },
    point: (t) => d.run({ point: t }),
    act: (a) => d.run({ act: a }),
    cond: (c) => d.run({ cond: c }),
    async until(c, ms = 60000, hold = 0) {
      const left = Math.max(0, Math.min(ms * scale(), deadline() - Date.now()));
      return d.run({ until: c, ms: left, hold }).catch(() => false);
    },
    /** Waits until the page is at rest (for `hold` ms): '' or what it still has coming. */
    async still(ms = REST_MS, hold = 0) {
      const left = Math.max(0, Math.min(ms * scale(), deadline() - Date.now()));
      return d.run({ rest: { ms: left, hold } });
    },
    async rest(ms = REST_MS, hold = 0) {
      const why = await d.still(ms, hold);
      if (why) throw Object.assign(new Error(`not at rest after ${ms / 1000} s: ${why}`), { wait: true });
    },
    /** Time itself is tested: fails when `what` (the condition `not`) happens within `ms`. */
    async quietFor(ms, what, not) {
      if (!not) throw new Error(`quiet for ${ms} ms without a condition (${what}): that is a sleep`);
      let held;
      if (typeof not === 'string' && !/^\w+$/.test(not)) {
        const r = await send('Runtime.evaluate', { expression: `satexPoll(() => (${not}), ${ms}).then(Boolean)`, awaitPromise: true, returnByValue: true });
        if (r.exceptionDetails) throw new Error(`quietFor(${what}): ${r.exceptionDetails.exception?.description}`);
        held = r.result.value;
      } else {
        await d.cond(not);
        held = await d.run({ until: not, ms });
      }
      if (held) throw new Error(`${what} within ${ms} ms; the page: ${await d.state()}`);
    },
    /** An event during a build: 'buildStarted', 'buildLanded' (both since `{ mark: 'builds' }`), 'echo'. */
    async event(name, ms = REST_MS) {
      if (!await d.until(name, ms)) throw Object.assign(new Error(`no ${name} within ${ms / 1000} s; the page: ${await d.state()}`), { wait: true });
    },
    health: () => d.run({ health: true }),
    text: () => d.run({ text: true }),
    word: async (t) => { const w = await d.run({ words: t }); return w && [...w.box, w.page, w.text, w.k]; },
    state: () => d.run({ state: true }).catch((e) => e.message.slice(0, 80)),
    mouse: async (type, [x, y], extra = {}) => { at = [x, y]; return send('Input.dispatchMouseEvent', { type, x, y, button: 'none', ...extra }); },
    async glide(to, ms, extra = {}) {
      const a = at, n = Math.max(1, Math.round(ms / 30));
      for (let i = 1; i <= n; i++) { const e = ease(i / n); await d.mouse('mouseMoved', [a[0] + (to[0] - a[0]) * e, a[1] + (to[1] - a[1]) * e], extra); await linger(ms / n); }
    },
    async target(t) { const p = await d.point(t); if (!p) throw new Error(`nothing at ${JSON.stringify(t)}; the page: ${await d.state()}`); return p; },
    async click(t, { right = false, double = false, glide, after, hoverOnly = false } = {}) {
      let p = await d.target(t);
      // A click outside the window hits nothing and reads as a dead page.
      const [W, H] = await d.run({ size: true });
      const off = () => p[0] < 0 || p[1] < 0 || p[0] >= W || p[1] >= H;
      if (off() && (t.word != null || t.match != null)) p = await d.target({ ...t, scroll: true });
      if (off()) throw new Error(`${JSON.stringify(t).slice(0, 120)} stands at ${p.map(Math.round)}, outside the window`);
      if (glide) await d.glide(p, glide); else { await d.mouse('mouseMoved', [p[0] - 4, p[1]]); await d.mouse('mouseMoved', p); }
      if (!hoverOnly) {
        const button = right ? 'right' : 'left';
        for (const n of double ? [1, 2] : [1]) for (const type of ['mousePressed', 'mouseReleased']) await d.mouse(type, p, { button, buttons: type === 'mousePressed' ? (right ? 2 : 1) : 0, clickCount: n });
      }
      if (after) await linger(after);
    },
    async drag(from, to, ms = 900) {
      const a = await d.target(from), b = await d.target(to), n = Math.max(8, Math.round(ms / 30));
      await d.glide(a, Math.min(500, Math.hypot(a[0] - at[0], a[1] - at[1]) * 2));
      await d.mouse('mousePressed', a, { button: 'left', buttons: 1, clickCount: 1 });
      for (let i = 1; i <= n; i++) { const e = ease(i / n); await d.mouse('mouseMoved', [a[0] + (b[0] - a[0]) * e, a[1] + (b[1] - a[1]) * e], { button: 'left', buttons: 1 }); await linger(ms / n); }
      await d.mouse('mouseReleased', b, { button: 'left', buttons: 0, clickCount: 1 });
    },
    async type(text, gap = () => 70 + Math.random() * 60) {
      const KEYS = { '\t': ['Tab', 9], '\n': ['Enter', 13] };
      for (const c of text) {
        // a sign (`$`, `\`, `_`, `}`) has no key code of its own here: its code as a letter would be Home, F12…
        const [key, code] = KEYS[c] ?? (c === '.' ? ['.', 190] : [c, /[a-z\d ]/i.test(c) ? c.toUpperCase().charCodeAt(0) : 0]);
        const name = KEYS[c] ? key : /\d/.test(c) ? `Digit${c}` : c === '.' ? 'Period' : /[a-z]/i.test(c) ? `Key${c.toUpperCase()}` : c === ' ' ? 'Space' : '';
        const base = { key, code: name, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code };
        await send('Input.dispatchKeyEvent', { type: 'keyDown', ...base, ...(KEYS[c] ? (c === '\n' ? { text: '\r' } : {}) : { text: c }) });
        await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
        await pace(gap());
      }
    },
    async key(k, { shift = false, ctrl = false } = {}) {
      const CODES = { Backspace: 8, Tab: 9, Enter: 13, Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Delete: 46, F10: 121, Home: 36, End: 35, PageUp: 33, PageDown: 34 };
      // sent as a letter it would press nothing, and the test would pass
      if (k.length > 1 && !CODES[k]) throw new Error(`no key code for ${k}: add it to CODES`);
      // as a browser names it: Shift+z is `Z` (sent as `z`, an editor's keymap reads Ctrl+z, undo, for redo)
      if (shift && k.length === 1) k = k.toUpperCase();
      const vk = CODES[k] ?? k.toUpperCase().charCodeAt(0), code = CODES[k] ? k : `Key${k.toUpperCase()}`, modifiers = (shift ? 8 : 0) | (ctrl ? 2 : 0);
      await send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: k, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers });
      await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers });
    },
    async upload(sel, file) {
      const { root } = await send('DOM.getDocument', { depth: 0 });
      const { nodeId } = await send('DOM.querySelector', { nodeId: root.nodeId, selector: sel });
      await send('DOM.setFileInputFiles', { nodeId, files: [resolve(file)] });
    },
    async menu(path, pause = 140) {
      for (let i = 0; i < path.length; i++) {
        const row = { sel: ':scope > button', within: '.pa-menu', exact: path[i], left: 40 }, at = await d.point(row);
        if (!at) throw new Error(`no ${JSON.stringify(path[i])} in ${JSON.stringify(await d.run({ labels: { sel: ':scope > button', within: '.pa-menu' } }))}`);
        await d.mouse('mouseMoved', at);
        await linger(pause);
        if (i === path.length - 1) for (const type of ['mousePressed', 'mouseReleased']) await d.mouse(type, at, { button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
      }
    },
    async step(s, ctx = {}) {
      if (s.open) {
        const w = s.open === true ? Object.fromEntries(['widget', 'at', 'k'].map((k, i) => [k, ctx.open[i]])) : s.open;
        s = { do: { open: w }, until: 'dialog', ...s, open: undefined };
      }
      if (s.drag) await d.drag(...s.drag, s.over);
      else if (s.type != null) await d.type(s.type);
      else if (s.key) await d.key(s.key, s);
      else if (s.upload) await d.upload(s.upload.sel, resolve(ctx.dir ?? '.', s.upload.file));
      else if (s.menu) await d.menu(s.menu);
      else if (s.click || s.hover) {
        await d.click(s.click ?? s.hover, { ...s, hoverOnly: !s.click });
        for (let k = 0; s.retry && k < 4 && !await d.until(s.retry, 3000); k++) await d.click(s.click, { ...s, glide: 0 });
      } else if (s.do) {
        let ok = !s.until;
        for (const end = Math.min(Date.now() + (s.ms ?? 120000) * scale(), deadline()); !ok && Date.now() < end || !ok && !s.until;) {
          await d.act(s.do).catch((e) => process.env.DEBUG && console.log('action failed', e.message.slice(0, 300)));
          ok = !s.until || await d.until(s.until, 8000);
        }
        // an action without a condition must find its target: a press on nothing is a failed step, never a silent one
        if (!s.until && await d.act(s.do) === false) throw new Error(`nothing to act on: ${JSON.stringify(s.do).slice(0, 160)}; the page: ${await d.state()}`);
        if (!ok) throw Object.assign(new Error(`never held: ${JSON.stringify(s.until).slice(0, 160)}; the page: ${await d.state()}`), { wait: true });
      } else if (s.until && !await d.until(s.until, s.ms ?? 120000)) throw Object.assign(new Error(`never held: ${JSON.stringify(s.until).slice(0, 160)}; the page: ${await d.state()}`), { wait: true });
      if (s.pace) await pace(s.pace);
      // (a recording's own timing, `linger`: the suite's refuses a long one)
      if (s.wait) await linger(s.wait);
      else if (s.quiet) await d.quietFor(s.quiet, s.what ?? JSON.stringify(s.not), s.not);
      else if (rests && !s.until && s.rest !== false) await d.rest(s.ms);
    },
  };
  return d;
}
