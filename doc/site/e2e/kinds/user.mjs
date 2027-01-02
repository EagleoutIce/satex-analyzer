import { HOLD_BUILDS, rests, slow } from '../lib.mjs';
import { load, rest, setText, pace } from '../engine.mjs';

const J = JSON.stringify;
// waiting is not part of the time a step takes, as with lib's `poll`
let waited = 0;
const counted = async (wait) => { const t = performance.now(); await wait; waited += performance.now() - t; };
const atRest = (p) => counted(rest(p)), pause = (ms) => counted(pace(ms));

/** What the page's own thread worked so far, in ms of processor time: the same however many jobs the machine runs. */
async function worked(p) {
  const { metrics } = await p.s('Performance.getMetrics');
  return 1000 * metrics.find((m) => m.name === 'TaskDuration').value;
}

async function build(p) {
  const d = p.drv;
  await d.act({ press: { sel: '.side-tabs [data-panel=play-pdf]' } });
  await atRest(p);
  await d.until('built', 180000);
  await d.act({ mark: 'builds' });
  await d.act({ press: { sel: '#pdf-compile' } });
  await atRest(p);
  await d.until(['built', 'newBuild'], 180000);
  await atRest(p);
  const { status } = await d.run({ buildState: true });
  await d.act({ choose: { sel: '#pdf-views-sel', value: 'messages' } });
  await atRest(p);
  const msgs = await d.run({ read: '#play-pdf' });
  await d.act({ choose: { sel: '#pdf-views-sel', value: 'pages' } });
  await atRest(p);
  const errors = [...msgs.matchAll(/^error\s+\S+\s+(.*?)\s+[\w.-]+\.tex:(\d+)\s*$/gm)].map((m) => [+m[2], m[1]]);
  return { status, errors };
}
const findings = async (p) => (await p.drv.run({ texts: { sel: '#play-findings li:not(:has(li))' } })).map((t) => t.replace(/\s+/g, ' ').trim())
  .filter((t) => /\d+:\d+/.test(t)).map((t) => [+/(\d+):\d+(?!.*\d+:\d+)/.exec(t)[1], t.slice(0, 140)]);
/** Drags between the two ends `aim` measures, `n` moves long. The page may move until it rests, so they are measured again then. */
async function drag(p, aim, n = 10) {
  const [[x0, y0]] = await aim();
  await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x0, y: y0 });
  await atRest(p);
  const [[x, y], [x1, y1]] = await aim();
  await p.s('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
  for (let s = 1; s <= n; s++) { await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: x + (x1 - x) * s / n, y: y + (y1 - y) * s / n, buttons: 1 }); await pause(30); }
  await p.s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: x1, y: y1, button: 'left', clickCount: 1 });
}

export async function user(p, sc) {
  const res = { name: sc.name, kind: 'user', fails: [], perf: [], info: { steps: [] } };
  const fail = (m) => res.fails.push(m), d = p.drv;
  if (sc.viewport || sc.dark) {
    if (sc.viewport) await p.s('Emulation.setDeviceMetricsOverride', { deviceScaleFactor: 1, mobile: !!sc.viewport.mobile, ...sc.viewport });
    if (sc.dark) await p.s('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    await p.reload();
    await d.until({ sel: '#play-status[data-done=ready]' }, 120000);
  }
  const ex = sc.example ?? 'hello.tex';
  if (sc.pdf) await load(p, { example: ex, source: sc.source, settle: true, word: sc.word });
  else {
    await d.act({ press: { sel: `[data-example="${ex}"]` } });
    await d.until([{ health: { example: ex } }, { srcMatch: '^[^]{6}' }], 30000);
    await atRest(p);
    if (sc.source != null) await setText(p, sc.source);
    await d.until('quiet', 300000, 1200);
  }
  await p.s('Performance.enable', { timeDomain: 'threadTicks' });
  let last = null;
  const carets = [];
  const before = await d.text(), ran0 = (await d.health())?.ran?.steps ?? 0;
  for (const [i, a] of (sc.do ?? []).entries()) {
    const t0 = Date.now(), r0 = rests() + waited, w0 = await worked(p), errs0 = p.errors.length;
    try {
      if (a.text != null) await setText(p, a.text);
      else if (a.editor != null) {
        const t = await d.text(), k = t.indexOf(a.editor);
        if (k < 0) throw new Error(`no ${J(a.editor)} in the text`);
        const c = await d.target({ src: a.editor, k: a.before ? 0 : a.editor.length, fx: 1 });
        await p.mouse(c[0], c[1]);
      } else if (a.type != null) await d.type(a.type, () => a.delay ?? 50);
      else if (a.key) await p.key(a.key);
      else if (a.chord) { await d.key(a.chord, { ctrl: (a.mods ?? 2) & 2, shift: (a.mods ?? 2) & 8 }); }
      else if (a.paste != null) await p.s('Input.insertText', { text: a.paste });
      else if (a.clip != null) await p.eval(`(() => { const dt = new DataTransfer(); dt.setData('text/plain', ${J(a.clip)}); document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true })); })()`);
      else if (a.pdf) {
        const aim = async () => {
          const w = await d.word({ word: a.pdf, nth: a.nth ?? 0, ...(a.page && { page: a.page }), scroll: [120, 200] });
          if (!w) throw new Error(`no page word ${J(a.pdf)}`);
          return [a.at === 'start' ? w[0] + 0.6 : a.at === 'mid' ? (w[0] + w[2]) / 2 : w[2] - 0.6 * w[6], (w[1] + w[3]) / 2];
        };
        let [x, y] = await aim();
        // the pointer may bring something up that moves the page: measured again once it rests (a quick user does not wait)
        if (!a.soon && a.pause !== 0) {
          await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
          await atRest(p);
          [x, y] = await aim();
        }
        if (a.shift) for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1, modifiers: 8 });
        else for (let c = 1; c <= (a.clicks ?? 1); c++) await p.mouse(x, y, c);
        if (!a.soon) await atRest(p);
      } else if (a.hold) {
        // the mouse pressed on a page word and released once the page's image was replaced under it (a build landing)
        // `edit`: typed first, its build kept back until `press` and let go then; `push`: the page moves that far under the
        // resting mouse; `press`, `release`: when, `held` before the build lands, `landed`, or `swapped` with its page drawn
        const at = async () => {
          const w = await d.word({ word: a.hold, ...(a.page && { page: a.page }), scroll: [120, 200] });
          if (!w) throw new Error(`no page word ${J(a.hold)}`);
          return { x: w[2] - 0.6 * w[6], y: (w[1] + w[3]) / 2, button: 'left', clickCount: 1 };
        };
        await at();
        if (a.edit) { await p.eval(HOLD_BUILDS); await d.type(a.edit, () => 20); await p.until('self.__releaseBuilds(true, 0) > 0', 30000); }
        const to = await at();
        await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: to.x, y: to.y });
        await p.eval(`self.__held = document.elementFromPoint(${to.x}, ${to.y}); self.__gen = satexHealth().pdfGen`);
        const moment = { held: () => true, landed: () => p.until('satexHealth().pdfGen > self.__gen', 60000), swapped: () => p.until('!self.__held.isConnected', 60000) };
        const go = () => a.edit && p.eval('self.__releaseBuilds()');
        if (a.press && a.press !== 'held') await go();
        if (!await moment[a.press ?? 'held']()) throw new Error(`no build ${a.press}`);
        await p.s('Input.dispatchMouseEvent', { type: 'mousePressed', ...to, buttons: 1 });
        if (!a.press || a.press === 'held') await go();
        if (a.push) await p.eval(`document.querySelector('#play-pdf .pdf-pages').scrollTop += ${a.push}`);
        if (!await moment[a.release ?? 'held']()) throw new Error(`no build ${a.release} while the mouse was held`);
        await p.s('Input.dispatchMouseEvent', { type: 'mouseReleased', ...to, buttons: 0 });
        await atRest(p);
      } else if (a.ts) {
        await d.act({ press: { sel: '.side-tabs [data-panel=play-typeset]' } }); await atRest(p);
        await d.act({ toggle: { sel: '#ts-type', want: true } }); await atRest(p);
        const c = await d.target({ range: '#play-typeset', text: a.ts, dx: -1 });
        await p.mouse(c[0], c[1]); await atRest(p);
      } else if (a.select) {
        await drag(p, async () => {
          const w = await d.word({ word: a.select, scroll: [120, 200] });
          if (!w) throw new Error(`no page word ${J(a.select)}`);
          const y = (w[1] + w[3]) / 2;
          return [[w[0] + 0.5, y], [w[2] - 0.5, y]];
        }, 6);
        await atRest(p);
      } else if (Array.isArray(a.drag)) await d.step({ ...a, rest: false });
      else if (a.wheel) { const [x, y] = await d.target(a.wheel); await p.s('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY: a.dy }); await atRest(p); }
      else if (a.reload) { await p.reload(); await d.until([{ sel: '#play-status[data-done=ready]' }, 'pdf', 'drawn'], 120000); }
      else if (a.drag) {
        await drag(p, async () => {
          const w = await d.word({ word: a.drag, scroll: [120, 200] });
          if (!w) throw new Error(`no page word ${J(a.drag)}`);
          const x = (w[0] + w[2]) / 2, y = (w[1] + w[3]) / 2;
          return [[x, y], [x + a.dx, y + a.dy]];
        });
        await atRest(p);
      } else if (a.build) last = await build(p);
      else if (a.js) (res.info.js ??= []).push(await p.eval(a.js));
      else if (a.watch) {
        const seen = res.info.watched = [];
        for (const t1 = Date.now(); Date.now() - t1 < (a.ms ?? 2000) * slow();) {
          const v = (await d.run({ texts: a.watch }))[0] ?? null;
          if (v !== (seen.at(-1)?.[1] ?? null)) seen.push([Date.now() - t1, v]);
          await pause(16);
        }
      }
      else if (a.findings) {
        // the work the edit's check took against a check of the whole document: the clock counts the machine's other jobs too
        const ok = await d.until({ findingsCurrent: true }, 120000);
        const { ran } = await d.health(), took = ran.steps - ran0;
        Object.assign(res.info, { findingsMs: Date.now() - t0, findingsSteps: took, fullSteps: ran.full });
        // a check that read no LaTeX is over at once
        if (!(await p.eval(`satexAskNow(['\\\\documentclass'])`)).rows) fail(`step ${i + 1}: the check did not read LaTeX, its work says nothing`);
        if (!ok) fail(`step ${i + 1}: no findings of the edit within 2 minutes; the page: ${await d.state()}`);
        else if (!took || took >= ran.full) fail(`step ${i + 1}: the check of the edit took ${took} steps, want fewer than the ${ran.full} of the whole document`);
      } else if (a.settle) { if (!await d.until('quiet', 120000, 1200)) fail(`step ${i + 1}: the checks never settled`); }
      else if (a.shot) await p.shot(`${sc.name}-${a.shot}.png`);
      else if (a.row) {
        const at = await p.eval(`(() => { const e = [...document.querySelectorAll(${J(a.row.sel)})].find((x) => x.textContent.trim().startsWith(${J(a.row.starts)})); if (!e) return null; const r = e.getBoundingClientRect(); return [r.left + Math.min(30, r.width / 2), r.top + r.height / 2]; })()`);
        if (!at) throw new Error(`no ${J(a.row)}`);
        await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at[0] - 10, y: at[1] });
        await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at[0], y: at[1] });
        if (a.click) for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x: at[0], y: at[1], button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
        await atRest(p);
      }
      else if (a.right && !a.click) {
        const [x, y] = typeof a.right === 'object' ? await d.target(a.right) : await p.eval(`(() => { const v = document.querySelector('#play-editor .cm-editor').satexView, c = v.coordsAtPos(v.state.doc.toString().indexOf(${J(a.right)}) + ${a.k ?? 0}); return [c.left + 1, (c.top + c.bottom) / 2]; })()`);
        await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
        for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x, y, button: a.alt ? 'left' : 'right', clickCount: 1, modifiers: a.alt ? 1 : 0 });
        await atRest(p);
      }
      else await d.step({ ...a, rest: false });
    } catch (e) { fail(`step ${i + 1} ${J(a).slice(0, 80)}: ${String(e?.message ?? e).slice(0, 200)}`); await p.shot(`${sc.name}-step${i + 1}.png`).catch(() => {}); return res; }
    await pause(a.pause ?? 150);
    if (sc.pdf) carets.push(await p.eval('self.satexPdfCaret?.()?.at ?? null').catch(() => null));
    const ms = Math.round(Date.now() - t0 - (rests() + waited - r0));
    // the action's effect ends before the next one, unless either is about what happens meanwhile (an echo lasts only
    // until the build lands: at rest there is none to see)
    const next = sc.do[i + 1];
    if (!a.soon && !a.until && a.rest !== false && !['watch', 'findings', 'hold'].some((k) => next?.[k] != null) && next?.until?.echoed == null) {
      const why = await d.still();
      if (why) { fail(`step ${i + 1} ${J(a).slice(0, 80)}: not at rest after it: ${why}`); return res; }
    }
    const timed = !a.build && !a.settle && !a.wait && !a.quiet && !a.watch && !a.findings && a.type == null && !a.until && !a.reload && !a.hold;
    const limit = (sc.stepMs ?? 2000) * slow();
    if (timed && ms > limit) {
      const own = Math.round(await worked(p) - w0);
      if (own > limit) fail(`step ${i + 1} ${J(a).slice(0, 60)} took ${ms} ms, ${own} ms of them the page's own`);
    }
    if (p.errors.length > errs0) fail(`step ${i + 1} ${J(a).slice(0, 60)}: page error ${J(p.errors.slice(errs0)[0])}`);
  }
  const t = await d.text();
  res.info.text = t;
  res.info.carets = carets;
  for (const e of sc.expect ?? []) {
    if (e.has && !e.has.test(t)) fail(`the text lacks ${e.has}: ${J(t.slice(0, 300))}`);
    if (e.not && e.not.test(t)) fail(`the text has ${e.not}: ${J(t.match(e.not)[0])}`);
    if (e.changed && t === before) fail(`the text is unchanged after the steps (${t.length} chars, ${(t.match(/tikzpicture/g) ?? []).length} tikzpicture)`);
    if (e.echoNot) { const ts = await p.eval(`[...document.querySelectorAll('#play-pdf .pdf-echo')].flatMap((x) => [x.textContent, ...(x.__texts ?? []).map((q) => q.t)]).join(' | ')`); if (e.echoNot.test(ts)) fail(`the echo draws ${J(ts.match(e.echoNot)[0])}: ${J(ts.slice(0, 200))}`); }
    if (e.once != null && t.split(e.once).length - 1 !== 1) fail(`${J(e.once)} is in the text ${t.split(e.once).length - 1} times`);
    if (e.finding || e.noFinding || e.buildErrorsCovered) {
      await d.until('quiet', 120000, 1200);
      await d.act({ press: { sel: '.side-tabs [data-panel=play-findings]' } });
      await atRest(p);
      const fs = await findings(p);
      res.info.findings = fs.map((f) => f[1]);
      if (e.finding && !fs.some((f) => e.finding.test(f[1]))) fail(`no finding ${e.finding}: ${J(fs.map((f) => f[1]))}`);
      if (e.noFinding) for (const f of fs) if (e.noFinding.test(f[1])) fail(`a finding ${J(f[1])}`);
      if (e.buildErrorsCovered) {
        last ??= await build(p);
        res.info.build = last;
        for (const [line, msg] of last.errors) if (!fs.some((f) => f[0] === line)) fail(`the build error ${J(msg)} on line ${line} has no finding there (findings ${J(fs.map((f) => f[1].slice(0, 60)))})`);
      }
    }
    if (e.built) { last ??= await build(p); if (last.errors.length || /error/.test(last.status)) fail(`the build fails: ${J(last.status)} ${J(last.errors)}`); }
    if (e.firstSeen) { const w = res.info.watched ?? [], shown = w.filter((x) => x[1] != null); const ok = (v) => e.firstSeen instanceof RegExp ? e.firstSeen.test(v) : v === e.firstSeen; if (!shown.length || shown.some((x) => !ok(x[1]))) fail(`the first item went ${J(w)}, want ${J(e.firstSeen)} from the start`); }
    if (e.js && !e.js.test(String(res.info.js?.at(-1)))) fail(`the page answered ${J(res.info.js?.at(-1))}, want ${e.js}`);
    if (e.first) { const v = (await d.run({ texts: e.first }))[0] ?? null; if (v !== e.want) fail(`the first ${J(e.first.sel)} is ${J(v)}, want ${J(e.want)}`); }
    if (e.selected != null) { const v = (await d.run({ carets: true })).selected; if (v !== e.selected) fail(`the selection is ${J(v)}, want ${J(e.selected)}`); }
    if (e.caretSync) {
      const c = await d.run({ carets: true });
      if (c.pdf != null && c.pdf !== c.editor) fail(`the editor caret at ${c.editor}, the PDF caret at ${c.pdf}`);
    }
  }
  if (res.fails.length) await p.shot(`${sc.name}-end.png`).catch(() => {});
  if (res.fails.length && carets.length) fail(`the caret after each step: ${J(carets)}`);
  return res;
}
