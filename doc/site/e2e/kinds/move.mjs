// Moving text on thesis.tex (refactor.ts `moveText`, `sectionMove`, `inline`), each as a person does it, built by the
// browser's pdfTeX and undone by one Ctrl+Z (the edit cores are unit-tested in tests/move.test.mjs):
//   move-pdf-drag   a word double-clicked on the pages, dragged onto another word: its source moves there
//   move-outline    a section's outline row: its menu's Move section up, then Alt+↓ on the row moves it back
//   move-inline     the editor's menu on `\input{chapter}`: Refactor ▸ Inline chapter.tex
import { sleep } from '../lib.mjs';
import { open, file, build, word, mid, undo, text, written, toastNow } from './tikz.mjs';

const J = JSON.stringify;
const view = `document.querySelector('#play-editor .cm-editor').satexView`;

/** The outline row of the section titled `title`: its centre on screen, the outline shown. */
async function row(p, title) {
  await p.eval(`(() => { const d = document.getElementById('outline-body')?.closest('details'); if (d) d.open = true; })()`);
  if (!await p.until(`[...document.querySelectorAll('#outline-body a.o-head')].some((a) => a.textContent.includes(${J(title)}))`, 60000)) throw new Error(`no outline row ${title}`);
  return p.eval(`(() => { const a = [...document.querySelectorAll('#outline-body a.o-head')].find((a) => a.textContent.includes(${J(title)})); a.scrollIntoView({ block: 'center' }); const r = a.getBoundingClientRect(); return [r.left + Math.min(40, r.width / 2), r.top + r.height / 2]; })()`);
}

export async function move(p, sc) {
  const fails = [], info = {};
  const step = async (name, fn) => {
    try { await fn(); } catch (e) { fails.push(`${name}: ${String(e.message ?? e).slice(0, 300)}`); await p.shot(`${name}-fail.png`).catch(() => {}); }
    await p.drv.act({ remove: '.pa-menu, .tikz-input' }).catch(() => {});
  };
  await open(p, 'thesis.tex');
  await file(p, 'chapter.tex');
  const first = await build(p, 300000);
  if (!first.ok) throw new Error(`no first build (${first.status.slice(0, 120)})`);

  if (sc.name === 'move-pdf-drag') await step('drag', async () => {
    const t0 = await text(p), from = mid(await word(p, 'Literate')), to = await word(p, 'come');
    if (!from || !to) throw new Error('the words are not on the page');
    await p.mouse(...from, 2);
    if (!await p.until(`document.querySelector('.pdf-sel')`, 4000)) throw new Error('the double click selected nothing');
    await sleep(500);
    await p.drv.drag({ word: 'Literate' }, { word: 'come', fx: 0.05 }, 900);
    const t1 = await written(p, t0);
    if (!t1) throw new Error(`text unchanged (toast: ${await toastNow(p)})`);
    if (!/^Literate come first\./m.test(t1) || /^Literate programming/m.test(t1)) fails.push(`text: ${J(t1.slice(0, 260))}`);
    const b = await build(p);
    if (!b.ok || /error|failed|stopped/i.test(b.status)) fails.push(`build: ${b.status.slice(0, 160)}`);
    await p.shot('move-pdf-drag-after.png');
    await undo(p);
    if (await text(p) !== t0) fails.push('one Ctrl+Z did not give the text back');
  });

  if (sc.name === 'move-outline') await step('outline', async () => {
    await file(p, 'thesis.tex');
    const t0 = await text(p), at = await row(p, 'Terms');
    for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x: at[0], y: at[1], button: 'right', clickCount: 1 });
    if (!await p.drv.until({ sel: '.pa-root' }, 4000)) throw new Error('no outline menu');
    info.rows = (await p.drv.run({ labels: { sel: '.pa-root > button' } })).join(' | ');
    await p.shot('move-outline-menu.png');
    await p.drv.menu(['Move section up']);
    const t1 = await written(p, t0);
    if (!t1) throw new Error(`text unchanged (toast: ${await toastNow(p)})`);
    if (!/\\section\{Terms\}[^]*\\input\{chapter\}/.test(t1)) fails.push(`up: ${J(t1.slice(t1.indexOf('\\clearpage'), t1.indexOf('\\printnoidx')))}`);
    const b = await build(p);
    if (!b.ok || /error|failed|stopped/i.test(b.status)) fails.push(`build: ${b.status.slice(0, 160)}`);
    // back down by the keys on its row
    const r = await row(p, 'Terms');
    await p.eval(`[...document.querySelectorAll('#outline-body a.o-head')].find((a) => a.textContent.includes('Terms')).focus()`);
    await p.s('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'ArrowDown', code: 'ArrowDown', windowsVirtualKeyCode: 40, modifiers: 1 });
    await p.s('Input.dispatchKeyEvent', { type: 'keyUp', key: 'ArrowDown', code: 'ArrowDown', windowsVirtualKeyCode: 40, modifiers: 1 });
    const t2 = await written(p, t1);
    if (t2 !== t0) fails.push(`Alt+↓ did not move it back: ${J((t2 ?? '').slice(0, 200))} at ${J(r)}`);
  });

  if (sc.name === 'move-inline') await step('inline', async () => {
    await file(p, 'thesis.tex');
    const t0 = await text(p), i = t0.indexOf('\\input{chapter}');
    await p.eval(`(() => { const v = ${view}; v.dispatch({ selection: { anchor: ${i + 3} }, scrollIntoView: true }); v.focus(); })()`);
    await sleep(300);
    const c = await p.eval(`(() => { const r = ${view}.coordsAtPos(${i + 3}); return r && [r.left + 1, (r.top + r.bottom) / 2]; })()`);
    for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x: c[0], y: c[1], button: 'right', clickCount: 1 });
    if (!await p.until(`!document.getElementById('play-ctx').hidden`, 8000)) throw new Error('no editor menu');
    for (const label of ['Refactor', 'Inline chapter.tex']) {
      const at = await p.eval(`(() => { const box = [...document.querySelectorAll('#play-ctx, #play-ctx .ctx-nested')].at(-1), li = [...box.querySelectorAll(':scope > li')].find((l) => l.firstChild?.textContent?.trim() === ${J(label)});
        if (!li) return [...box.querySelectorAll(':scope > li')].map((l) => l.firstChild?.textContent).join(' | '); const r = li.getBoundingClientRect(); return [r.left + 20, r.top + r.height / 2]; })()`);
      if (!Array.isArray(at)) throw new Error(`no ${label} in ${at}`);
      await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: at[0], y: at[1] });
      await sleep(160);
      if (label !== 'Refactor') for (const type of ['mousePressed', 'mouseReleased']) await p.s('Input.dispatchMouseEvent', { type, x: at[0], y: at[1], button: 'left', clickCount: 1 });
    }
    const t1 = await written(p, t0);
    if (!t1) throw new Error(`text unchanged (toast: ${await toastNow(p)})`);
    if (t1.includes('\\input{chapter}') || !t1.includes('\\section[Background]{Background and Motivation}')) fails.push(`text: ${J(t1.slice(i - 20, i + 120))}`);
    const b = await build(p);
    if (!b.ok || /error|failed|stopped/i.test(b.status)) fails.push(`build: ${b.status.slice(0, 160)}`);
    await undo(p);
    if (await text(p) !== t0) fails.push('one Ctrl+Z did not give the text back');
  });
  return { name: sc.name, fails, perf: [], info };
}
