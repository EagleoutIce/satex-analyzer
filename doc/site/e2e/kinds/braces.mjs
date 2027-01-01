import { HOLD_ANALYZER } from '../lib.mjs';
import { pace, quietFor, rest as atRest, setText } from '../engine.mjs';

const J = JSON.stringify;
const KEY_MS = 60, SEE_MS = 200;
const RUNS = `(() => { const h = satexHealth(); return h.boot || h.running > 0 || h.due || h.queued; })()`;
const SHOWN = `document.querySelector('.cm-tooltip-autocomplete li[aria-selected=true] .cm-completionLabel')?.textContent ?? null`;

async function open(p, sc) {
  const example = sc.source ? 'hello.tex' : 'thesis.tex';
  await p.drv.act({ press: { sel: `[data-example="${example}"]` } });
  if (!await p.until(`satexHealth().example === ${J(example)} && satexHealth().text?.length > 10`, 30000)) throw new Error(`${example} not opened`);
  if (sc.source) await setText(p, sc.source);
}
async function visit(p, sc, forget) {
  if (forget) await p.eval(`Object.keys(localStorage).filter((k) => k.startsWith('satex-complete:')).forEach((k) => localStorage.removeItem(k))`);
  await p.reload();
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await open(p, sc);
}
async function emptyLine(p) {
  await p.drv.act({ focus: '#play-editor .cm-content' });
  await p.drv.key('End', { ctrl: true });
  const up = await p.eval(`(() => { const t = satexHealth().text; return t.slice(t.lastIndexOf('\\\\end{document}')).split('\\n').length - 1; })()`);
  for (let i = 0; i < up; i++) await p.key('ArrowUp');
  await p.key('Home');
  await p.key('Enter');
  await p.key('ArrowUp');
}

export async function braces(p, sc) {
  const res = { name: sc.name, kind: 'braces', fails: [], perf: [], info: { ms: {} } }, fail = (m) => res.fails.push(m);
  const opening = sc.from === 'first' || sc.from === 'seed';
  if (sc.from === 'first') await visit(p, sc, true); else await open(p, sc);
  if (sc.from !== 'first') {
    if (!await p.drv.until('quiet', 300000, 1200)) throw new Error('the first run never ended');
    await emptyLine(p);
    await p.drv.type('\\', () => KEY_MS);
    if (!await p.until(SHOWN, 30000)) fail('setup: no list after `\\`');
    await p.key('Escape');
    await p.key('Backspace');
  }
  if (sc.from === 'seed') await visit(p, sc, false);
  for (const key of ['Tab', 'Enter']) for (const c of sc.commands) {
    const at = `${c.type} ${key}`;
    if (sc.from === 'rest') await p.drv.until('quiet', 120000, 600);
    else if (opening && !await p.eval(RUNS)) await visit(p, sc, sc.from === 'first');
    await emptyLine(p);
    if (sc.from === 'run' && !await p.until(`satexHealth().running > 0`, 8000)) { fail(`${at}: setup: the edit started no run`); continue; }
    const before = await p.eval(`satexHealth().text`);
    await p.drv.type(c.type, () => KEY_MS);
    const t0 = Date.now(), name = c.name.slice(1);
    if (key === 'Enter') {
      const seen = await p.until(`(${SHOWN}) === ${J(name)}`, 15000);
      res.info.ms[at] = Date.now() - t0;
      if (!seen) { fail(`${at}: the list's chosen item is ${J(await p.eval(SHOWN))}, want ${name}`); await p.shot(`${sc.name}-${name}.png`); await undo(p, before); continue; }
      if (opening && !await p.eval(RUNS)) fail(`${at}: no offer before the first run ended (${res.info.ms[at]} ms)`);
      await pace(SEE_MS);
    }
    await p.key(key);
    // A letter typed before the first run's list arrives cancels the Tab, so wait for the list.
    await p.until(`satexHealth().text.split(${J(c.name)}).length > ${before.split(c.name).length}`, 30000);
    await pace(SEE_MS);
    await p.drv.type(c.args ? 'Q' : ' Q', () => KEY_MS);
    const late = [c.args ? `${c.name}{Q` : null, c.load].filter(Boolean);
    if (late.length) await p.until(`${J(late)}.every((w) => satexHealth().text.includes(w))`, opening ? 60000 : 5000);
    await atRest(p);
    const text = await p.eval(`satexHealth().text`), end = text.lastIndexOf('\\end{document}'), last = text.lastIndexOf(c.name, end), i = text.split(c.name).length > before.split(c.name).length ? last : -1, wrote = i < 0 ? '' : text.slice(i, i + c.name.length + 24);
    const rest = wrote.slice(c.name.length), ok = c.args ? new RegExp(`^\\{Q${c.name === '\\begin' ? '' : `\\}(?:\\{[^{}]*\\}){${c.args - 1}}`}`).test(rest) : /^ Q/.test(rest);
    if (!ok) { fail(`${at}: wrote ${J(wrote || text.split('\n').slice(-5).join('\n'))}, want ${c.args ? `${c.name}{Q}${'{}'.repeat(c.args - 1)}` : `${c.name} Q`}`); await p.shot(`${sc.name}-${name}-${key}.png`); }
    if (c.load && !text.includes(c.load)) fail(`${at}: ${c.load} not written`);
    await p.key('Escape');
    await undo(p, before);
  }
  return res;
}
async function undo(p, before) {
  for (let i = 0; i < 20 && await p.eval(`satexHealth().text`) !== before; i++) await p.drv.key('z', { ctrl: true });
  if (await p.eval(`satexHealth().text`) !== before) throw new Error('undo does not lead back');
}

export async function tabWaits(p, sc) {
  const res = { name: sc.name, kind: 'tabWaits', fails: [], perf: [], info: {} };
  await p.eval(`Object.keys(localStorage).filter((k) => k.startsWith('satex-complete:')).forEach((k) => localStorage.removeItem(k))`);
  await p.reload();
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await p.eval(HOLD_ANALYZER);
  await open(p, sc);
  await emptyLine(p);
  if (sc.listed) await p.eval(`(() => { const race = Promise.race; Promise.race = function (l) { self.__asked = true; return race.call(this, l); }; })()`);
  await p.drv.type('\\', () => KEY_MS);
  // the list is asked for a moment after the `\\`, and answered once the name stands there
  if (sc.listed) await p.until(`!!self.__asked`, 5000);
  await p.drv.type('usepack', () => sc.listed ? 10 : KEY_MS);
  if (sc.listed) {
    const first = `document.querySelector('#play-editor .cm-tooltip-autocomplete li .cm-completionLabel')?.textContent`;
    if (!await p.until(`!!${first}`, 10000)) throw new Error('no list of the names in the text');
    const offered = await p.eval(first);
    if (offered !== 'usepackage') res.fails.push(`the list offers ${J(offered)} first`);
    await pace(100); // the editor takes no key for a list in its first 75 ms
  }
  await p.key('Tab');
  if (!await p.until(`satexHealth().text.includes('\\\\usepackage\\n')`, 5000)) res.fails.push('the name the text writes waited for the analyzer');
  await quietFor(p, sc.held, 'braces written though the analyzer answers nothing', { src: '\\usepackage{}' });
  await p.eval('self.__releaseAnalyzer()');
  if (!await p.until(`satexHealth().text.includes('\\\\usepackage{}')`, 30000)) {
    res.fails.push(`Tab did not complete: ${J((await p.eval('satexHealth().text')).slice(-60))}`);
  }
  return res;
}
