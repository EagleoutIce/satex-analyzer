// Two mouse behaviors of the page chrome, as a person does them (browser audit, 2026-12-23). Field: none.
//  - the Insert button toggles: a second click closes its menu (the menu closed on the press, the click opened it again)
//  - a drag over text in the Typeset view with Type on selects it like Shift+click: Delete then takes the source it spans
//    (was: the browser's own selection, the key went to the body and nothing changed)
import { sleep } from '../lib.mjs';

const J = JSON.stringify;
const DOC = '\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nAlpha beta gamma delta.\n\nSecond paragraph with more words here.\n\nThird paragraph about quokkas.\n\\end{document}\n';
const view = `document.querySelector('#play-editor .cm-editor').satexView`;
const src = (p) => p.eval(`${view}.state.doc.toString()`);

async function insToggle(p) {
  const fails = [];
  await p.eval(`(() => { const v = ${view}, at = v.state.doc.toString().indexOf('Alpha') + 5; v.dispatch({ selection: { anchor: at } }); v.focus(); })()`);
  await sleep(300);
  const c = await p.eval(`(() => { const b = [...document.querySelectorAll('.ins-open')].find((x) => x.checkVisibility()); const r = b?.getBoundingClientRect(); return r && [r.left + r.width / 2, r.top + r.height / 2]; })()`);
  if (!c) return ['no visible Insert button'];
  await p.mouse(...c, 1);
  if (!await p.until(`!!document.querySelector('.pa-menu')`, 3000)) fails.push('the first click did not open the menu');
  await p.mouse(...c, 1);
  await sleep(400);
  if (await p.eval(`!!document.querySelector('.pa-menu')`)) fails.push('the second click left the menu open');
  await p.mouse(...c, 1);
  if (!await p.until(`!!document.querySelector('.pa-menu')`, 3000)) fails.push('a click after the close did not open the menu again');
  await p.key('Escape');
  return fails;
}

async function tsDragDelete(p) {
  const fails = [];
  await p.eval(`[...document.querySelectorAll('button')].find((e) => e.textContent.trim() === 'Typeset')?.click()`);
  await p.eval(`document.getElementById('ts-type').getAttribute('aria-pressed') !== 'true' && document.getElementById('ts-type').click()`);
  const at = (w, off) => p.eval(`(() => { const t = [...document.querySelectorAll('#play-typeset p.ts .ts-text')].find((e) => e.textContent.includes(${J(w)})); if (!t) return null;
    const n = document.createTreeWalker(t, NodeFilter.SHOW_TEXT).nextNode(), rg = document.createRange(), i = n.textContent.indexOf(${J(w)}) + ${off}; rg.setStart(n, i); rg.setEnd(n, i);
    const b = rg.getBoundingClientRect(); return [b.x, b.y + b.height / 2]; })()`);
  if (!await p.until(`document.getElementById('play-typeset').textContent.includes('quokkas')`, 60000)) return ['the Typeset view shows no third paragraph'];
  const a = await at('beta', 0), c = await at('quokkas', 3);
  if (!a || !c) return ['no drag ends'];
  await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a[0], y: a[1] });
  await p.s('Input.dispatchMouseEvent', { type: 'mousePressed', x: a[0], y: a[1], button: 'left', buttons: 1, clickCount: 1 });
  for (let i = 1; i <= 10; i++) await p.s('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a[0] + (c[0] - a[0]) * i / 10, y: a[1] + (c[1] - a[1]) * i / 10, button: 'left', buttons: 1 });
  await p.s('Input.dispatchMouseEvent', { type: 'mouseReleased', x: c[0], y: c[1], button: 'left', buttons: 0, clickCount: 1 });
  await sleep(500);
  await p.key('Delete');
  if (!await p.until(`!${view}.state.doc.toString().includes('gamma')`, 5000)) fails.push(`Delete after the drag changed nothing: ${J((await src(p)).slice(36, 150))}`);
  const t = await src(p);
  if (!t.includes('Alpha ') || !/kas\./.test(t) || t.includes('Second paragraph')) fails.push(`wrong span deleted: ${J(t.slice(36, 150))}`);
  return fails;
}

export async function pf1(p, sc) {
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await p.drv.act({ text: DOC });
  await sleep(1000);
  await p.until(`(() => { const h = satexHealth(); return !h.busy && !h.running && !h.queued && !h.pending; })()`, 120000);
  const results = [{ name: 'ins-toggle', fails: await insToggle(p).catch((e) => [String(e.message ?? e)]) }, { name: 'ts-drag-delete', fails: await tsDragDelete(p).catch((e) => [String(e.message ?? e)]) }];
  for (const x of results) console.log(`${x.fails.length ? 'FAIL' : 'pass'} ${x.name} ${x.fails.join(' / ').slice(0, 300)}`);
  return { name: sc.name, fails: results.flatMap((x) => x.fails.map((f) => `${x.name}: ${f}`)), perf: [], info: { actions: results.length } };
}
