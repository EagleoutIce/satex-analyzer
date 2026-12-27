// `braces`: what Tab and Enter write for a command has braces exactly where the command must take an argument, the caret
// in the first, and none where it takes none. Pins: `\usepackage` came without its braces four times, each time from
// another source of the offers, and each time a test of the one case at hand was added. So every kind of command runs
// through both keys here, once per source (`from`):
//   rest: the server's list, nothing running · run: the last run's list, while a run goes on · first: a document just
//   opened, its first run not ended · seed: the same on a later visit, from the names the browser kept
// A command that no loaded package defines comes from the installation's index: `source` a document without packages.
import { sleep, HOLD_ANALYZER } from '../lib.mjs';
import { setText } from '../engine.mjs';

const J = JSON.stringify;
/** A person's pace per key, and the time between seeing the list and taking its item. */
const KEY_MS = 60, SEE_MS = 200;
const RUNS = `(() => { const h = satexHealth(); return h.boot || h.running > 0 || h.due || h.queued; })()`;
const SHOWN = `document.querySelector('.cm-tooltip-autocomplete li[aria-selected=true] .cm-completionLabel')?.textContent ?? null`;

async function open(p, sc) {
  const example = sc.source ? 'hello.tex' : 'thesis.tex';
  await p.drv.act({ press: { sel: `[data-example="${example}"]` } });
  if (!await p.until(`satexHealth().example === ${J(example)} && satexHealth().text?.length > 10`, 30000)) throw new Error(`${example} not opened`);
  if (sc.source) await setText(p, sc.source);
}
/** The playground loaded again, the kept names of earlier visits dropped with `forget`. */
async function visit(p, sc, forget) {
  if (forget) await p.eval(`Object.keys(localStorage).filter((k) => k.startsWith('satex-complete:')).forEach((k) => localStorage.removeItem(k))`);
  await p.reload();
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await open(p, sc);
}
/** The caret on an empty line above `\end{document}`, by keys. */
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
    // the server's list kept, as a person's first `\` keeps it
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
    // the first run ended meanwhile: the document opened anew
    else if (opening && !await p.eval(RUNS)) await visit(p, sc, sc.from === 'first');
    await emptyLine(p);
    if (sc.from === 'run' && !await p.until(`satexHealth().running > 0`, 8000)) { fail(`${at}: setup: the edit started no run`); continue; }
    const before = await p.eval(`satexHealth().text`);
    await p.drv.type(c.type, () => KEY_MS);
    const t0 = Date.now(), name = c.name.slice(1);
    // Enter takes what the person sees; Tab comes at once
    if (key === 'Enter') {
      const seen = await p.until(`(${SHOWN}) === ${J(name)}`, 15000);
      res.info.ms[at] = Date.now() - t0;
      if (!seen) { fail(`${at}: the list's chosen item is ${J(await p.eval(SHOWN))}, want ${name}`); await p.shot(`${sc.name}-${name}.png`); await undo(p, before); continue; }
      if (opening && !await p.eval(RUNS)) fail(`${at}: no offer before the first run ended (${res.info.ms[at]} ms)`);
      await sleep(SEE_MS);
    }
    await p.key(key);
    // a list that came late still takes the Tab: the next letter follows what it wrote. A first run's list is many
    // seconds away, and a letter typed before it takes the Tab back: waited for as long as tab-before-list does
    await p.until(`satexHealth().text.split(${J(c.name)}).length > ${before.split(c.name).length}`, 30000);
    await sleep(SEE_MS);
    await p.drv.type(c.args ? 'Q' : ' Q', () => KEY_MS);
    // braces and a load said late are written behind what was typed meanwhile: in a first run when that ends
    const late = [c.args ? `${c.name}{Q` : null, c.load].filter(Boolean);
    if (late.length) await p.until(`${J(late)}.every((w) => satexHealth().text.includes(w))`, opening ? 60000 : 5000);
    await sleep(SEE_MS);
    // the call written on the empty line, not one the document had there before (`\\maketitle`)
    const text = await p.eval(`satexHealth().text`), end = text.lastIndexOf('\\end{document}'), last = text.lastIndexOf(c.name, end), i = text.split(c.name).length > before.split(c.name).length ? last : -1, wrote = i < 0 ? '' : text.slice(i, i + c.name.length + 24);
    const rest = wrote.slice(c.name.length), ok = c.args ? new RegExp(`^\\{Q${c.name === '\\begin' ? '' : `\\}(?:\\{[^{}]*\\}){${c.args - 1}}`}`).test(rest) : /^ Q/.test(rest);
    if (!ok) { fail(`${at}: wrote ${J(wrote || text.split('\n').slice(-5).join('\n'))}, want ${c.args ? `${c.name}{Q}${'{}'.repeat(c.args - 1)}` : `${c.name} Q`}`); await p.shot(`${sc.name}-${name}-${key}.png`); }
    if (c.load && !text.includes(c.load)) fail(`${at}: ${c.load} not written`);
    await p.key('Escape');
    await undo(p, before);
  }
  return res;
}
/** Ctrl+Z until the text is `before` again. */
async function undo(p, before) {
  for (let i = 0; i < 20 && await p.eval(`satexHealth().text`) !== before; i++) await p.drv.key('z', { ctrl: true });
  if (await p.eval(`satexHealth().text`) !== before) throw new Error('undo does not lead back');
}

// `tabWaits`: Tab before the analyzer has any list (its answers held back `held` ms) still completes when it comes.
export async function tabWaits(p, sc) {
  const res = { name: sc.name, kind: 'tabWaits', fails: [], perf: [], info: {} };
  // the document opened with the analyzer silent: no names are known yet
  await p.eval(`Object.keys(localStorage).filter((k) => k.startsWith('satex-complete:')).forEach((k) => localStorage.removeItem(k))`);
  await p.reload();
  if (!await p.drv.until({ sel: '#play-status[data-done=ready]' }, 120000)) throw new Error('the playground did not start');
  await p.eval(HOLD_ANALYZER);
  await open(p, sc);
  await emptyLine(p);
  await p.drv.type('\\usepack', () => KEY_MS);
  await p.key('Tab');
  // a name the text writes itself waits for no analyzer
  if (!await p.until(`satexHealth().text.includes('\\\\usepackage\\n')`, 5000)) res.fails.push('the name the text writes waited for the analyzer');
  await sleep(sc.held);
  await p.eval('self.__releaseAnalyzer()');
  if (!await p.until(`satexHealth().text.includes('\\\\usepackage{}')`, 30000)) {
    res.fails.push(`Tab did not complete: ${J((await p.eval('satexHealth().text')).slice(-60))}`);
  }
  return res;
}
