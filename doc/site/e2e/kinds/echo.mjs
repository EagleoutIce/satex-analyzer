import { DOCS, run } from '../fuzz/fuzz.mjs';
import { slow, page, HOLD_BUILDS } from '../lib.mjs';
import { ctx, setText, rest, quietFor, pace } from '../engine.mjs';

const J = JSON.stringify;
const HEAD = '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\greet{world}\n\nWhat do you thing\n\nabout\n';
const T0 = HEAD + '\\end{document}\n';
const TITLE_DOC = '\\documentclass{article}\n\\newcommand{\\DocName}{Document}\n\\title{A Sample \\DocName{} for sa\\TeX}\n\\author{An Author}\n\\date{}\n\\begin{document}\n\\maketitle\nSome body text.\n\\end{document}\n';
const CHIPS = `[...document.querySelectorAll('#play-pdf .pdf-col')].filter((e) => getComputedStyle(e).visibility !== 'hidden').map((e) => { const r = e.getBoundingClientRect(); return [r.left, r.right]; }).sort((a, b) => a[0] - b[0])`;
const TABLE_DOC = '\\documentclass{article}\n\\begin{document}\nBefore the table.\n\\begin{center}\n\\begin{tabular}{|l|c|r|}\n\\hline\napple & mid & zed \\\\\napricot & m & zz \\\\\n\\hline\nap & middle & zzz \\\\\n\\hline\n\\end{tabular}\n\\end{center}\nAfter it.\n\\end{document}\n';
const SPAN_DOC = TABLE_DOC.replace('\\hline\napple', '\\hline\n\\multicolumn{2}{|c|}{Heading} & top \\\\\n\\hline\napple');
const PAR_DOC = (c) => `\\documentclass{article}\n\\usepackage{array,tabularx}\n\\begin{document}\nBefore the table.\n\n${c === 'X' ? '\\begin{tabularx}{6cm}{|l|X|r|}' : `\\begin{tabular}{|l|${c}{2cm}|r|}`}\n\\hline\nleft & one two & right \\\\\n\\hline\nbelow & cell & here \\\\\n\\hline\n\\end{${c === 'X' ? 'tabularx' : 'tabular'}}\n\nAfter it.\n\\end{document}\n`;
let fails = [], log = () => {}, first = null;
const fresh = async () => {
  if (first) { const p = first; first = null; return p; }
  const p = await page(ctx.cdp, ctx.url, ctx.out);
  ctx.opened?.(p);
  if (!await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000)) throw new Error('the playground did not start');
  return p;
};

async function open(text, panel) {
  const p = await fresh();
  await p.eval('self.__e2eMixed = true');
  await p.eval(`document.querySelector('[data-example="hello.tex"]').click()`);
  await p.until(`satexHealth().file === 'hello.tex' && satexHealth().text?.length > 10`, 20000);
  await rest(p);
  await setText(p, text);
  await p.eval(`document.querySelector('.side-tabs [data-panel=${panel}]').click()`);
  return p;
}
const compiled = (p, word = 'about') => p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return satexPdfWords().some((w) => w[5] === ${J(word)}) && i?.naturalWidth > 100 && i.__build && !document.querySelector('#play-pdf.pdf-running'); })()`, 60000);
const wordBox = (p, word, nth = 0) => p.eval(`(() => { const ws = satexPdfWords(), w = ws.filter((x) => x[5] === ${J(word)})[${nth}]; if (!w) return null; const img = document.querySelector('#play-pdf .pdf-page[data-page="' + w[0] + '"] img'), r = img.getBoundingClientRect(), k = r.width / (img.naturalWidth * 72 / ws.dpi); return [r.left + w[1] * k, r.top + w[2] * k, r.left + w[3] * k, r.top + w[4] * k]; })()`);
const echoes = (p) => p.eval(`[...document.querySelectorAll('#play-pdf .pdf-echo:not(.pdf-push)')].flatMap((e) => (e.__texts ?? []).map((q) => ({ t: q.t, font: q.font, sy: q.sy, y: Math.round(q.y), mixed: (e.__mixed ?? []).includes(q.t) })))`);
// two frames: what a key or a scroll changed is laid out
const drawn = (p) => p.eval('new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)))');
// while builds are held the page never rests: the analyzer has answered all it was asked
const asked = async (p) => { await p.until('(() => { const h = satexHealth(); return !h.running && !h.due && !h.queued; })()', 30000); await drawn(p); };
// what a key does is read once it is drawn, however slow the machine is
async function key(p, k, ms = 60) { await p.key(k); await pace(ms); await drawn(p); }
async function type(p, s, ms = 60) {
  for (const ch of s) {
    await p.key(ch === '\n' ? 'Enter' : ch);
    await pace(ms);
  }
  await drawn(p);
}
function checkEcho(name, ts, typed) {
  const words = new Set(typed.split(/\s+/).filter(Boolean));
  const allowed = (t) => !t.trim() || [...words].some((w) => w.includes(t.trim())) ;
  const bad = ts.filter((q) => !allowed(q.t));
  if (bad.length) fails.push(`${name}: echo text not typed: ${J(bad.map((q) => q.t))}`);
  const byRow = Map.groupBy(ts, (q) => q.y), mixed = [];
  for (const [, qs] of byRow) {
    const sy = new Set(qs.filter((q) => /\p{L}/u.test(q.t)).map((q) => q.sy));
    if (sy.size > 1) mixed.push([qs.map((q) => q.t).join('·'), [...sy]]);
  }
  const lack = ts.filter((q) => q.mixed).map((q) => q.t);
  if (lack.length) fails.push(`${name}: words drawn in a page face lacking a glyph (two fonts in a word): ${J(lack)}`);
  if (mixed.length) fails.push(`${name}: fonts mixed in a row: ${J(mixed)}`);
  return { draws: ts.length, text: ts.map((q) => q.t).join('·') };
}

async function newPara(name, ms) {
  const p = await open(T0, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p)) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'about');
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await key(p, 'Enter', ms);
  const ts = [];
  for (const ch of 'such a thing this is ') { await key(p, ch, ms); ts.push(...await echoes(p)); }
  log(name + ' echo', J(checkEcho(name, ts, 'such a thing this is')));
  log('fonts', J([...new Set(ts.map((q) => q.font))]));
  { const a = await wordBox(p, 'about'); await p.shot(name + '-echo.png', { x: a[0] - 10, y: a[1] - 50, width: 260, height: 90 }, 4); }
  const pre = await p.eval(`(() => { const c = document.querySelector('#play-pdf .pdf-caret'); const r = c?.getBoundingClientRect(); return r && [r.left, r.top, r.height]; })()`);
  await p.until(`satexPdfWords().some((w) => w[5] === 'is') && !document.querySelector('#play-pdf .pdf-echo') && !document.querySelector('#play-pdf.pdf-running')`, 20000);
  await rest(p);
  const post = await p.eval(`(() => { const c = document.querySelector('#play-pdf .pdf-caret'); const r = c?.getBoundingClientRect(); return r && [r.left, r.top, r.height]; })()`);
  log('caret preview', J(pre), 'landed', J(post));
  if (pre && post && (Math.abs(pre[0] - post[0]) > 3 || Math.abs(pre[1] - post[1]) > 3 || Math.abs(pre[2] - post[2]) > 2)) fails.push(`${name}: caret jumps on landing ${J(pre)} -> ${J(post)}`);
  { const a = await wordBox(p, 'about'); await p.shot(name + '-landed.png', { x: a[0] - 10, y: a[1] - 50, width: 260, height: 90 }, 4); }
  log('landed row', J(await p.eval(`(() => { const ws = satexPdfWords(); return ws.filter((w) => ['such', 'about', 'What', 'is'].includes(w[5])).map((w) => [w[5], Math.round(w[1] * 10) / 10, Math.round(w[4] * 10) / 10]); })()`)));
  await p.close();
}

const tsState = (p) => p.eval(`(() => { const rows = [...document.querySelectorAll('#play-typeset p.ts')].filter((r) => r.checkVisibility()), c = document.querySelector('#play-typeset .pdf-caret'), cr = c?.getBoundingClientRect();
  const at = cr ? rows.findIndex((r) => { const b = r.getBoundingClientRect(); return cr.top + cr.height / 2 >= b.top && cr.top + cr.height / 2 <= b.bottom; }) : -1;
  return { rows: rows.map((r) => r.querySelector('.ts-text')?.textContent.replace(/\\u200b/g, '') ?? ''), caretRow: at, caretX: cr ? Math.round(cr.left) : null }; })()`);
const tsWordEnd = (p, word, nth = 0) => p.eval(`(() => { let n = 0; for (const r of document.querySelectorAll('#play-typeset p.ts .ts-text')) { const w = document.createTreeWalker(r, NodeFilter.SHOW_TEXT); for (let t = w.nextNode(); t; t = w.nextNode()) { let i = -1; while ((i = t.data.indexOf(${J(word)}, i + 1)) >= 0) { if (n++ === ${nth}) { const g = document.createRange(); g.setStart(t, i + ${word.length} - 1); g.setEnd(t, i + ${word.length}); const b = g.getBoundingClientRect(); return [b.right - 1, b.top + b.height / 2]; } } } } return null; })()`);
async function tsOpen(text) {
  const p = await open(text, 'play-typeset');
  await p.until(`[...document.querySelectorAll('#play-typeset p.ts .ts-text')].some((t) => t.textContent.includes('about')) && !satexStill()`, 60000);
  await rest(p);
  if (await p.eval(`document.getElementById('ts-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('ts-type').click()`);
  await rest(p);
  return p;
}
const tsShot = (p, file) => p.eval(`(() => { const r = document.getElementById('play-typeset').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: 320 }; })()`).then((c) => p.shot(file, c));
function tsCheck(name, st, keep, typed) {
  for (const k of keep) if (st.rows.filter((r) => r.trim() === k).length !== 1) fails.push(`${name}: row ${J(k)} not kept as is: ${J(st.rows)}`);
  if (typed != null) {
    const hit = st.rows.map((r, i) => [r, i]).filter(([r]) => r.includes(typed));
    if (hit.length !== 1) fails.push(`${name}: ${J(typed)} in ${hit.length} rows: ${J(st.rows)}`);
    else if (st.caretRow !== hit[0][1]) fails.push(`${name}: caret on row ${st.caretRow}, typed text on row ${hit[0][1]}: ${J(st.rows)}`);
  }
}
const DEMO = "\\documentclass{article}\n\\usepackage[paperwidth=9cm,paperheight=6cm,margin=6mm]{geometry}\n\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta}\n\\definecolor{accent}{HTML}{0B3D91}\n\\tikzset{>=Stealth, thick,\n  box/.style={draw=accent, fill=accent!8,\n  rounded corners=3pt, minimum width=10mm}}\n\\newcommand{\\model}{TinyNet}\n\\begin{document}\n\\section{Results}\nWith \\model, the loss falls fast.\n\n\\begin{tikzpicture}[draw=accent]\n  \\node[box] (d) at (0,0) {data};\n  \\node[box] (m) at (2.6,-0.6) {\\model};\n  \\node[box] (l) at (5.2,0) {loss};\n  \\draw[->] (d) -- node[above] {train} (m);\n  \\draw[->] (m) -- (l);\n\\end{tikzpicture}\n\\end{document}\n";
const TS1 = HEAD + '\nsuch a thing this is\n\\end{document}\n';
const KEEP = ['Hello, world!', 'What do you thing', 'about', 'such a thing this is'];

// px a row may reach over the picture unseen: layout rounds its two edges apart (a real cut here is 2 px and more)
const UNSEEN = 1;

/** `slow`: each key's build lands before the next key. */
async function paraPicture(name, slow) {
  const p = await open(DEMO, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'data')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'fast.');
  if (!w) { fails.push(`${name}: no "fast." on the page: ${J(await p.eval('satexPdfWords().map((x) => x[5]).join(" ")'))}`); return p.close(); }
  if (process.env.DBG) log('w', J(w));
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const sample = () => p.eval(`(() => { const ws = satexPdfWords(), img = document.querySelector('#play-pdf .pdf-page img'), r = img.getBoundingClientRect(), k = r.width / (img.naturalWidth * 72 / ws.dpi);
    const d = ws.find((x) => x[5] === 'data'), f = ws.find((x) => x[5] === 'fast.' || x[5] === 'step.');
    const built = img.__build?.text === satexHealth().text;
    // how far down a row's paper hides the page (a share of its height): its last pixel row mostly opaque
    const paper = (cv) => { const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; for (let y = cv.height - 1; y >= 0; y--) { let n = 0; for (let x = 0; x < cv.width; x++) n += d[(y * cv.width + x) * 4 + 3] === 255; if (n > cv.width / 2) return (y + 1) / cv.height; } return 0; };
    const rows = [...document.querySelectorAll('#play-pdf .pdf-echo:not(.pdf-push)')].filter((e) => (e.__texts ?? []).some((q) => /\\S/.test(q.t))).filter((e) => f && e.getBoundingClientRect().top > r.top + f[4] * k + 1);
    return { blen: img.__build?.text?.length, built, push: !!document.querySelector('#play-pdf .pdf-push'), dataTop: d ? r.top + (d[2] - 3) * k : null, rows: rows.map((e) => { const b = e.getBoundingClientRect(); return [Math.round(b.top), Math.round(b.top + paper(e) * b.height)]; }) }; })()`);
  const bad = [], builds = new Set();
  const check = async (label) => {
    const s = await sample();
    builds.add(s.blen);
    if (!s.built && s.dataTop != null && s.rows.some(([t, b]) => b > s.dataTop + UNSEEN) && !s.push) {
      bad.push([label, s, await p.eval('[ document.querySelectorAll(".pdf-push").length, [...document.querySelectorAll("#play-pdf .pdf-echo")].map((e) => e.className + " " + e.tagName)]'), await p.eval(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'), b = i.__build?.text ?? '', t = satexHealth().text, a = b.indexOf('per step') >= 0 ? b.slice(b.indexOf('fast.'), b.indexOf('\\begin{tikz')) : b.slice(b.indexOf('fast.'), b.indexOf('\\begin{tikz')); return a; })()`)]);
      if (bad.length === 1) { const a = await wordBox(p, 'With'); if (a) await p.shot(name + '-bad.png', { x: a[0] - 20, y: a[1] - 30, width: 360, height: 220 }, 2); }
    }
  };
  if (process.env.DBG) log('clicked');
  for (const ch of ' It drops by $x_42$ per step.') { await key(p, ch, 100); await check(ch); }
  for (const k of ['Enter', ...'It converges.']) { await key(p, k, 100); await check(k); if (slow) { await rest(p); await check(`${k}, built`); } }
  for (let i = 0; i < 30; i++) { await pace(100); await check('rest'); }
  { const a = await wordBox(p, 'With'); if (a) await p.shot(name + '.png', { x: a[0] - 20, y: a[1] - 30, width: 360, height: 220 }, 2); }
  log(name, 'builds seen', builds.size, bad.length ? J(bad.slice(0, 3)) : 'no overlap', J((await p.eval('satexHealth().text')).split('\n').slice(11, 14)));
  if (bad.length) fails.push(`${name}: a typed row over the unpushed picture ${bad.length}x: ${J(bad[0])}`);
  await p.close();
}

async function tableRows(name, word, keys, doc = TABLE_DOC, skip = [], row = false) {
  const p = await open(doc, 'play-pdf');
  // The example's own first build may still land after the text was set. Its pages are another document's.
  const build = async () => { await p.eval(`(self.__e2eG = document.querySelector('#play-pdf .pdf-page img')?.__build ?? null, document.getElementById('pdf-compile').click())`); return p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build && i.__build !== self.__e2eG && i.__build.text === satexHealth().text && i.naturalWidth > 100 && !document.querySelector('#play-pdf.pdf-running'); })()`, 90000); };
  if (!await build()) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  let base = null;
  const table = (ws) => { if (row) { const o = base ??= ws.find((w) => w[5] === word); return ws.filter((w) => o && w[0] === o[0] && Math.abs(w[4] - o[4]) < 1); } const a = ws.find((w) => w[5] === 'table.'), b = ws.find((w) => w[5] === 'After'); return ws.filter((w) => a && b && w[0] === a[0] && w[4] > a[4] + 2 && w[4] < b[4] - 2); };
  const before = table(await p.eval(`satexPdfWords()`));
  const w = await wordBox(p, word);
  if (!w || before.length < (row ? 3 : 6)) { fails.push(`${name}: table words ${J(before.map((v) => v[5]))}`); return p.close(); }
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  // the echo lays a table out by its columns, which the analyzer answers: up once its chips stand under the pointer
  if (!row && !await p.until(`(${CHIPS}).length > 0`, 60000)) { fails.push(`${name}: setup: no column chips at the table clicked`); return p.close(); }
  await rest(p);
  // fast keys: the echo is read before a build of them lands (Type mode builds whatever the automatic compile says)
  await type(p, keys, 20);
  const moved = await p.eval(`satexPdfBlock(1).moved ?? []`), pushed = await p.eval(`satexPdfBlock(1).pushed`), chips0 = await p.eval(CHIPS), x0 = await p.eval(`document.querySelector('#play-pdf .pdf-caret')?.getBoundingClientRect().left ?? null`);
  const early = await p.eval(`!document.querySelector('#play-pdf .pdf-page img').__build?.text?.includes(${J(keys)})`);
  await p.shot(name + '-echo.png', { x: w[0] - 160, y: w[1] - 40, width: 420, height: 110 }, 3);
  if (!early) fails.push(`${name}: a build of the keys landed before the echo was read`);
  if (!await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 30000) && !await build()) { fails.push(name + ': the typed text was never built'); return p.close(); }
  await rest(p);
  await p.shot(name + '-landed.png', { x: w[0] - 160, y: w[1] - 40, width: 420, height: 110 }, 3);
  const after = table(await p.eval(`satexPdfWords()`)), chips1 = await p.eval(CHIPS), x1 = await p.eval(`document.querySelector('#play-pdf .pdf-caret')?.getBoundingClientRect().left ?? null`);
  const same = (a, b) => a.every((v, i) => v === b[i]), off = [];
  for (const v of before) {
    if (v[5] === word || skip.includes(v[5])) continue;
    const m = moved.find((m) => same(m.from, v)), want = v[1] + (m?.dx ?? 0), wantY = v[4] + (m ? m.dy : pushed && v[4] > pushed.top ? pushed.dy : 0);
    const got = after.filter((u) => u[5] === v[5]).sort((a, b) => Math.hypot(a[1] - want, a[4] - wantY) - Math.hypot(b[1] - want, b[4] - wantY))[0];
    if (!got) { off.push(`${v[5]} gone`); continue; }
    if (Math.abs(got[1] - want) > 2.5 || Math.abs(got[4] - wantY) > 2.5) off.push(`${v[5]} echoed at ${want.toFixed(1)},${wantY.toFixed(1)}, built at ${got[1].toFixed(1)},${got[4].toFixed(1)} bp`);
  }
  log(name, J({ words: before.length, moved: moved.length, off, caret: [x0, x1] }));
  if (off.length) fails.push(`${name}: the table's other words jump when the build lands: ${off.join('; ')}`);
  const chipOff = chips0.length !== chips1.length ? [`${chips0.length} chips, then ${chips1.length}`] : chips0.flatMap((c, i) => c.some((v, j) => Math.abs(v - chips1[i][j]) > 4) ? [`${c.map(Math.round)} -> ${chips1[i].map(Math.round)}`] : []);
  if (chipOff.length) fails.push(`${name}: the column chips jump when the build lands: ${chipOff.join('; ')}`);
  if (x0 == null || x1 == null || Math.abs(x1 - x0) > 4) fails.push(`${name}: the caret moved ${x0?.toFixed(1)} -> ${x1?.toFixed(1)} px when the build landed`);
  await p.close();
}

async function namingQuiet(name) {
  const p = await open(T0, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p)) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'about');
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await type(p, ' $\\su', 80);
  const seen = [];
  for (let t = 0; t < 20; t++) { seen.push(await p.eval(`(document.getElementById('play-status')?.textContent ?? '') + ' | ' + (document.getElementById('pdf-status')?.textContent ?? '')`)); await pace(50); }
  log('built', J(await p.eval(`(() => { const t = document.querySelector('#play-pdf .pdf-page img')?.__build?.text ?? ''; const i = t.indexOf('about'); return t.slice(i, i + 20); })()`)));
  await type(p, 'm x$', 80);
  const bad = seen.filter((t) => /\b\d+ errors?\b/.test(t));
  log(name, J({ samples: seen.length, bad: bad.slice(0, 2) }));
  if (bad.length) fails.push(`${name}: an error shown while \\su was typed (${bad.length} of ${seen.length} samples): ${J(bad[0])}`);
  await p.close();
}

async function namingPick(name) {
  const p = await open(T0, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p)) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'about');
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await type(p, ' $\\su', 80);
  const t0 = Date.now(), hasSum = `[...document.querySelectorAll('.type-complete li code')].some((e) => e.textContent.startsWith('\\\\sum'))`;
  const listed = await p.until(hasSum, 4000), listMs = Date.now() - t0;
  if (!listed) { fails.push(`${name}: no \\sum in the list after 4 s`); return p.close(); }
  await p.eval(`[...document.querySelectorAll('.type-complete li')].find((li) => li.querySelector('code')?.textContent.startsWith('\\\\sum')).dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))`);
  const t1 = Date.now(), built = await p.until(`/\\\\sum/.test(document.querySelector('#play-pdf .pdf-page img')?.__build?.text ?? '')`, 5000), buildMs = Date.now() - t1;
  log(name, J({ listMs, buildMs, built: !!built }));
  if (listMs > 600 * slow()) fails.push(`${name}: the list with \\sum took ${listMs} ms`);
  if (!built || buildMs > 1300 * slow()) fails.push(`${name}: the build of the picked \\sum took ${built ? buildMs + ' ms' : 'over 5 s'}`);
  await p.close();
}

async function landBlink(name) {
  const p = await open(T0, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p)) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'about');
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await p.eval(`(() => { const L = self.__blink = []; let on = true; self.__blinkStop = () => on = false;
    const tick = () => { const pg = document.querySelector('#play-pdf .pdf-page'), img = pg?.querySelector(':scope > img');
      const built = img?.__build?.text === satexHealth().text, echo = !!pg?.querySelector('.pdf-echo:not(.pdf-push)');
      L.push([performance.now(), !!img?.complete && img.naturalWidth > 0, built || echo]); if (on) requestAnimationFrame(tick); };
    requestAnimationFrame(tick); })()`);
  await type(p, ' and more words typed here', 110);
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text; })()`, 15000);
  await quietFor(p, 400, 'a blink after the landing', `self.__blink.some((f) => !f[1] || !f[2])`);
  const L = await p.eval(`(self.__blinkStop(), self.__blink)`), bad = L.filter((f) => !f[1] || !f[2]);
  const builds = await p.eval(`performance.getEntriesByName('pdf-echo').length`);
  log(name, J({ frames: L.length, bad: bad.length, builds }));
  if (bad.length) fails.push(`${name}: ${bad.length} of ${L.length} frames showed the page without the typed text or without its image`);
  await p.close();
}

async function sumKept(name) {
  const doc = '\\documentclass{article}\n\\newcommand{\\model}{TinyNet}\n\\begin{document}\nWith \\model, it drops by $\\sum_i x_{42}$ per step.\n\\end{document}\n';
  const p = await open(doc, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'step.')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const ws = await p.eval(`satexPdfWords()`), w = await wordBox(p, 'TinyNet,');
  const sum = ws.find((x) => /∑|P/.test(x[5]) && x[1] > 100), sub = sum && ws.find((x) => x[5] === 'i' && Math.abs(x[1] - sum[3]) < 4);
  if (!w || !sum || !sub) { fails.push(`${name}: words ${J(ws.map((x) => x[5]))}`); return p.close(); }
  await p.mouse(w[0] + (w[2] - w[0]) * 0.8, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await type(p, 'XY', 60);
  const moved = await p.eval(`satexPdfBlock(1).moved ?? []`), band = await p.eval(`(() => { const e = document.querySelector('#play-pdf .pdf-page .pdf-echo:not(.pdf-push)'), img = e && e.parentElement.querySelector(':scope > img'); if (!e) return null; const h = img.naturalHeight * 72 / satexPdfWords().dpi; return [parseFloat(e.style.top) / 100 * h, (parseFloat(e.style.top) + parseFloat(e.style.height)) / 100 * h]; })()`);
  const has = (v) => moved.some((m) => m.from[1] === v[1] && m.from[5] === v[5]);
  log(name, J({ band, sum: [sum[2], sum[4]], sub: [sub[2], sub[4]], movedSum: has(sum), movedSub: has(sub) }));
  if (!band) fails.push(`${name}: no echo`);
  else if (band[0] > sum[2] + 0.5 || band[1] < Math.max(sum[4], sub[4]) - 0.5) fails.push(`${name}: the echo's band ${J(band.map((x) => +x.toFixed(1)))} cuts the ∑ ${J([sum[2], sum[4]].map((x) => +x.toFixed(1)))} or its i`);
  if (!has(sum) || !has(sub)) fails.push(`${name}: the ∑ (${has(sum)}) and its i (${has(sub)}) not moved as the page's pixels`);
  await p.close();
}

async function firstFrame(name) {
  const doc = '\\documentclass{article}\n\\newcommand{\\model}{TinyNet}\n\\begin{document}\nWith \\model, it drops by $\\sum_i x_{42}$ per step.\n\\end{document}\n';
  const p = await open(doc, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'step.')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'TinyNet,');
  if (!w) { fails.push(name + ': no TinyNet'); return p.close(); }
  await p.mouse(w[0] + (w[2] - w[0]) * 0.8, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await p.eval(`(() => { const L = self.__ff = []; let on = true; self.__ffStop = () => on = false;
    const inked = (cv) => { if (!cv?.width || !cv.height) return false; const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; for (let i = 3; i < d.length; i += 4) if (d[i] > 0) return true; return false; };
    const tick = () => { for (const e of document.querySelectorAll('#play-pdf .pdf-echo:not(.pdf-echo-kept)')) if (e.querySelector('i > span[style*=hidden]')) L.push(inked(e.querySelector(':scope > canvas.pdf-echo-px'))); if (on) requestAnimationFrame(tick); };
    requestAnimationFrame(tick); })()`);
  await type(p, 'X', 60);
  await quietFor(p, 400, 'an echo row without its pixels', `self.__ff.some((x) => !x)`);
  const L = await p.eval(`(self.__ffStop(), self.__ff)`), bad = L.filter((x) => !x).length;
  log(name, J({ frames: L.length, bad }));
  if (!L.length) fails.push(`${name}: no echo row moved words`);
  else if (bad) fails.push(`${name}: ${bad} of ${L.length} frames showed an echo row without its moved words' pixels`);
  await p.close();
}

async function listClear(name) {
  const doc = "\\documentclass{article}\n\\usepackage[paperwidth=9cm,paperheight=7.4cm,margin=6mm,includefoot]{geometry}\n\\usepackage{tikz}\n\\definecolor{accent}{HTML}{0B3D91}\n\\tikzset{thick, box/.style={draw=accent, fill=accent!8,\n  rounded corners=3pt, minimum width=10mm}}\n\\newcommand{\\model}{TinyNet}\n\\begin{document}\n\\section{Results}\nWith \\model, the loss falls fast.\n\n\\begin{tikzpicture}[draw=accent]\n  \\node[box] (d) at (0,0) {data};\n  \\node[box] (m) at (2.6,-0.6) {\\model};\n  \\node[box] (l) at (5.2,0) {loss};\n  \\draw[->] (d) -- node[above] {train} (m);\n  \\draw[->] (m) -- (l);\n\\end{tikzpicture}\n\\begin{center}\n\\begin{tabular}{lr}\nRun & Steps\\\\ \\hline\nsmall & 120\\\\\nbase & 95\n\\end{tabular}\n\\end{center}\n\\end{document}\n";
  const p = await open(doc, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'train')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'fast.');
  if (!w) { fails.push(name + ': no word'); return p.close(); }
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await type(p, ' It drops by $\\su', 60);
  if (!await p.until(`document.querySelector('.type-complete li')`, 12000)) { await p.shot(name + '-nolist.png'); fails.push(name + ': no list ' + J(await p.eval(`satexHealth().text.slice(-260)`))); return p.close(); }
  await rest(p);
  const hit = await p.eval(`(() => { const L = document.querySelector('.type-complete').getBoundingClientRect(), ws = satexPdfWords();
    return ws.filter((v) => { const img = document.querySelector('#play-pdf .pdf-page[data-page="' + v[0] + '"] img'), r = img.getBoundingClientRect(), k = r.width / (img.naturalWidth * 72 / ws.dpi);
      const a = r.left + v[1] * k, b = r.top + v[2] * k, c = r.left + v[3] * k, d = r.top + v[4] * k; return Math.min(c, L.right) - Math.max(a, L.left) > 1 && Math.min(d, L.bottom) - Math.max(b, L.top) > 1; }).map((v) => v[5]); })()`);
  await p.shot(name + '.png', await p.eval(`(() => { const r = document.getElementById('play-pdf').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: Math.min(r.height, 500) }; })()`));
  log(name, J({ hit }));
  if (hit.length) fails.push(`${name}: the completion list covers page words ${J(hit)}`);
  await p.close();
}

export const CASES = {

  'pdf-para-picture': () => paraPicture('pdf-para-picture', false),
  'pdf-para-picture-slow': () => paraPicture('pdf-para-picture-slow', true),

  async 'ts-show'() {
    const p = await tsOpen(TS1);
    await p.eval(`document.querySelector('#typeset-show-menu > summary').click()`);
    await rest(p);
    await p.shot('ts-show-menu.png', await p.eval(`(() => { const r = document.getElementById('play-typeset').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: 420 }; })()`));
    const cls = () => p.eval(`[...document.getElementById('typeset-body').classList].filter((c) => c.startsWith('ts-show-')).join(' ')`);
    const c0 = await cls();
    await p.eval(`document.getElementById('typeset-show-parskip').click()`);
    const c1 = await cls();
    log('ts-show', J(c0), '->', J(c1));
    if (!c0.includes('ts-show-parskip') || c1.includes('ts-show-parskip')) fails.push(`ts-show: parskip switch ${J(c0)} -> ${J(c1)}`);
    const h = await p.eval(`(() => { const a = document.querySelector('#typeset-show-menu > summary').getBoundingClientRect(), b = document.querySelector('#typeset-layers-menu > summary').getBoundingClientRect(); return [Math.round(a.height), Math.round(b.height), Math.round(a.top - b.top)]; })()`);
    if (h[0] !== h[1] || h[2] !== 0) fails.push(`ts-show: the pill is not like the layers pill ${J(h)}`);
    await p.close();
  },

  async 'ts-arrows'() {
    const p = await tsOpen(TS1);
    const at = await tsWordEnd(p, 'thing', 0);
    await p.mouse(at[0] + 0.5, at[1]);
    await p.until(`satexPdfCaret()`, 3000);
    await type(p, 's or', 80);
    let st = await tsState(p);
    for (const k of ['ArrowRight', 'ArrowRight', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowRight']) {
      await key(p, k, 120);
      const now = await tsState(p);
      if (J(now.rows) !== J(st.rows)) { fails.push(`ts-arrows: ${k} changed the rows ${J(st.rows)} -> ${J(now.rows)}`); break; }
    }
    log('ts-arrows', J(st.rows));
    await type(p, 'X', 80);
    st = await tsState(p);
    const text = await p.eval('satexHealth().text');
    log('ts-arrows typed', J(st.rows), J(text.split('\n')[5]));
    const line = text.split('\n')[5];
    if (st.rows.filter((r) => r.includes('do you')).length !== 1 || !st.rows.some((r) => r.trim() === line.trim())) fails.push(`ts-arrows: after typing X the row is not the source line ${J(line)}: ${J(st.rows)}`);
    await p.close();
    const q = await tsOpen(TS1), at2 = await tsWordEnd(q, 'is', 1);
    await q.mouse(at2[0] + 0.5, at2[1]);
    await q.until(`satexPdfCaret()`, 3000);
    await key(q, 'Enter', 80);
    await type(q, 'I am not sure', 70);
    st = await tsState(q);
    for (const k of ['ArrowLeft', 'ArrowLeft', 'ArrowRight', 'ArrowRight', 'ArrowRight']) {
      await key(q, k, 120);
      const now = await tsState(q);
      if (J(now.rows) !== J(st.rows)) { fails.push(`ts-arrows new row: ${k} changed the rows ${J(st.rows)} -> ${J(now.rows)}`); break; }
    }
    await q.close();
  },
  async 'pdf-arrows'() {
    const p = await open(T0, 'play-pdf');
    await p.eval(`document.getElementById('pdf-compile').click()`);
    if (!await compiled(p)) { fails.push('pdf-arrows: no build'); return p.close(); }
    await rest(p);
    if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
    await rest(p);
    const w = await wordBox(p, 'What');
    await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
    await p.until(`satexPdfCaret()`, 3000);
    await type(p, ' now', 40);
    const shown = async () => (await p.eval(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text; })()`)) ? 'BUILT' : (await echoes(p)).map((q) => q.t).join('·');
    const before = await shown();
    if (!before || before === 'BUILT') fails.push('pdf-arrows: no echo after typing (a build landed: type faster)');
    for (const k of ['ArrowRight', 'ArrowRight', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowLeft', 'ArrowRight']) {
      await key(p, k, 40);
      const now = await shown();
      if (now !== before && now !== 'BUILT') { fails.push(`pdf-arrows: ${k} changed the echo ${J(before)} -> ${J(now)}`); break; }
    }
    log('pdf-arrows', J(before));
    await p.close();
  },

  async 'pdf-after-macro'() {
    const p = await open(T0, 'play-pdf');
    await p.eval(`document.getElementById('pdf-compile').click()`);
    if (!await compiled(p)) { fails.push('pdf-after-macro: no build'); return p.close(); }
    await rest(p);
    if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
    await rest(p);
    const w = await wordBox(p, 'world!');
    await p.mouse(w[2] + 0.5, (w[1] + w[3]) / 2);
    await p.until(`satexPdfCaret()`, 3000);
    await rest(p);
    await type(p, ' What', 60);
    { const a = await wordBox(p, 'about'); await p.shot('pdf-after-macro.png', { x: a[0] - 4, y: a[1] - 30, width: 130, height: 26 }, 8); }
    const text = await p.eval('satexHealth().text');
    log('pdf-after-macro', J(text.split('\n')[3]));
    if (!text.includes('\\greet{world} What\n')) fails.push(`pdf-after-macro: source line ${J(text.split('\n')[3])}`);
    await p.close();
  },
  async 'ts-after-macro'() {
    const p = await tsOpen(TS1);
    const at = await tsWordEnd(p, 'world!', 0);
    await p.mouse(at[0] - 0.5, at[1]);
    await p.until(`satexPdfCaret()`, 3000);
    await type(p, ' What', 80);
    const text = await p.eval('satexHealth().text'), st = await tsState(p);
    if (!/^Hello, world!( What)?$/.test(st.rows[0])) fails.push(`ts-after-macro: the row shows ${J(st.rows[0])}`);
    log('ts-after-macro', J(text.split('\n')[3]), J(st));
    if (!text.includes('\\greet{world} What\n')) fails.push(`ts-after-macro: source line ${J(text.split('\n')[3])}`);
    await tsShot(p, 'ts-after-macro.png');
    await p.close();
    const q = await tsOpen(TS1), at2 = await tsWordEnd(q, 'world', 0);
    await q.mouse(at2[0] - 0.5, at2[1]);
    await q.until(`satexPdfCaret()`, 3000);
    await type(q, 's', 80);
    const t2 = await q.eval('satexHealth().text');
    if (!t2.includes('\\greet{worlds}\n')) fails.push(`ts-after-macro: a click in the argument wrote ${J(t2.split('\n')[3])}`);
    await q.close();
  },

  async 'ts-new-para'() {
    const p = await tsOpen(TS1);
    const at = await tsWordEnd(p, 'is', 1);
    if (!at) { fails.push('ts-new-para: no "is" in the view'); return p.close(); }
    await p.mouse(at[0] + 0.5, at[1]);
    await p.until(`satexPdfCaret()`, 3000);
    await key(p, 'Enter', 80);
    let st = await tsState(p);
    log('ts after Enter', J(st));
    tsCheck('ts-new-para Enter', st, KEEP, null);
    if (st.caretRow !== st.rows.length - 1 || st.rows.length !== KEEP.length + 1) fails.push(`ts-new-para: Enter shows no new row with the caret: ${J(st)}`);
    await type(p, 'I do not', 70);
    await p.until(`[...document.querySelectorAll('#play-typeset p.ts')].some((r) => r.checkVisibility() && r.textContent.includes('I do not'))`, 500);
    st = await tsState(p);
    log('ts typed', J(st));
    tsCheck('ts-new-para typed', st, KEEP, 'I do not');
    await tsShot(p, 'ts-new-para-typed.png');
    await p.until(`!satexStill() && [...document.querySelectorAll('#play-typeset p.ts:not(.ts-typed) .ts-text')].some((t) => t.textContent.includes('I do not'))`, 30000);
    await rest(p);
    st = await tsState(p);
    log('ts landed', J(st));
    tsCheck('ts-new-para landed', st, KEEP, 'I do not');
    await key(p, 'Enter', 80);
    st = await tsState(p);
    log('ts Enter again', J(st));
    tsCheck('ts-new-para Enter2', st, [...KEEP, 'I do not'], null);
    if (st.caretRow !== st.rows.length - 1 || st.rows.length !== KEEP.length + 2) fails.push(`ts-new-para: second Enter shows no new row with the caret: ${J(st)}`);
    await tsShot(p, 'ts-new-para-enter2.png');
    const text = await p.eval('satexHealth().text');
    if (!/such a thing this is\n\nI do not\n\n/.test(text)) fails.push(`ts-new-para: source ${J(text.slice(HEAD.length))}`);
    await p.close();
  },
  async 'ts-mid'() {
    const p = await tsOpen(TS1);
    const at = await tsWordEnd(p, 'thing', 0);
    await p.mouse(at[0] + 0.5, at[1]);
    await p.until(`satexPdfCaret()`, 3000);
    await type(p, 's', 80);
    const st = await tsState(p);
    log('ts-mid', J(st));
    tsCheck('ts-mid', st, KEEP.filter((k) => !k.startsWith('What')), 'What do you things');
    await p.close();
  },
  'pdf-new-para': () => newPara('pdf-new-para', 25),
  'pdf-new-para-slow': () => newPara('pdf-new-para-slow', 160),
 'pdf-two-paras': () => twoParas('pdf-two-paras'),
 'pdf-cut': () => cutOnPage('pdf-cut'),
 'pdf-split': () => paragraphSplit('pdf-split'),
  'pdf-dated': () => datedPages('pdf-dated'),
  'pdf-undo-breaks': () => undoBreaks('pdf-undo-breaks'),
  'pdf-older-build': () => olderBuildKeeps('pdf-older-build'),
  'pdf-hyphen-tail': () => hyphenTail('pdf-hyphen-tail'),
  'pdf-land-mid-word': () => replayed('pdf-land-mid-word', LAND_MID_WORD),
  'math-close-word-replace': () => mathCloseAndWordReplace('math-close-word-replace'),
 'pdf-math-caret': () => mathCaret('pdf-math-caret', false),
  'pdf-math-caret-slow': () => mathCaret('pdf-math-caret-slow', true),
  'pdf-macro-comma': () => macroComma('pdf-macro-comma', ['x', 'y']),
  'pdf-macro-comma-space': () => macroComma('pdf-macro-comma-space', [' ', 'x']),
  'pdf-macro-edges': () => macroEdges('pdf-macro-edges'),
  'pdf-updown-columns': () => upDownColumns('pdf-updown-columns'),
  'pdf-tt-echo': () => ttEcho('pdf-tt-echo'),
  'pdf-math-caret-below': () => mathCaret('pdf-math-caret-below', false, true),
  'pdf-naming-quiet': () => namingQuiet('pdf-naming-quiet'),
  'pdf-naming-pick': () => namingPick('pdf-naming-pick'),
  'pdf-land-blink': () => landBlink('pdf-land-blink'),
  'pdf-sum-kept': () => sumKept('pdf-sum-kept'),
  'pdf-first-frame': () => firstFrame('pdf-first-frame'),
  'pdf-list-clear': () => listClear('pdf-list-clear'),
  'pdf-table-rows-l': () => tableRows('pdf-table-rows-l', 'apple', 'sauce'),
  'pdf-title-centered': () => tableRows('pdf-title-centered', 'Sample', 'qqq', TITLE_DOC, [], true),
  'pdf-table-rows-c': () => tableRows('pdf-table-rows-c', 'm', 'agnificent'),
  'pdf-table-par-p': () => tableRows('pdf-table-par-p', 'two', ' more words to wrap', PAR_DOC('p'), ['one', 'more', 'words', 'to', 'wrap']),
  'pdf-table-par-m': () => tableRows('pdf-table-par-m', 'two', ' more words to wrap', PAR_DOC('m'), ['one', 'more', 'words', 'to', 'wrap']),
  'pdf-table-par-x': () => tableRows('pdf-table-par-x', 'two', ' more words to wrap', PAR_DOC('X'), ['one', 'more', 'words', 'to', 'wrap']),
  'pdf-table-span-under': () => tableRows('pdf-table-span-under', 'apple', 'sauce', SPAN_DOC),
  'pdf-table-span-typed': () => tableRows('pdf-table-span-typed', 'Heading', 'sverylong', SPAN_DOC),
  'pdf-math-caret-below-slow': () => mathCaret('pdf-math-caret-below-slow', true, true),
  async 'pdf-editor-para'() {
    const p = await open(T0, 'play-pdf');
    await p.eval(`document.getElementById('pdf-compile').click()`);
    if (!await compiled(p)) { fails.push('pdf-editor-para: no build'); return p.close(); }
    await rest(p);
    if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
    await rest(p);
    const w = await wordBox(p, 'about');
    await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
    await p.until(`satexPdfCaret()`, 3000);
    await key(p, 'Enter', 30);
    await type(p, 'such a thing', 25);
    await rest(p);
    await p.eval(`document.querySelector('.cm-content').focus()`);
    await type(p, ' this is ', 25);
    const ts = await echoes(p);
    log('pdf-editor-para echo', J(checkEcho('pdf-editor-para', ts, 'such a thing this is')), 'text', J((await p.eval('satexHealth().text')).slice(HEAD.length - 6)));
    await p.shot('pdf-editor-para.png', await p.eval(`(() => { const r = document.querySelector('#play-pdf .pdf-page').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: Math.min(r.height, 400) }; })()`));
    await p.close();
  },
};

const caretState = (p) => p.eval(`(() => {
  const c = document.querySelector('#play-pdf .pdf-caret'), pc = satexPdfCaret(), h = satexHealth();
  if (!c || !pc) return null;
  const pg = c.closest('.pdf-page'), img = pg?.querySelector('img');
  if (!img) return null;
  const r = img.getBoundingClientRect(), cr = c.getBoundingClientRect(), ws = satexPdfWords(), k = r.height / (img.naturalHeight * 72 / ws.dpi);
  const line = h.text.slice(0, pc.at).split('\\n').length, built = img.__build?.text === h.text, y = (cr.top + cr.height / 2 - r.top) / k;
  const rows = satexPdfBoxes().filter((b) => b.line === line && b.page === +pg.dataset.page).map((b) => b.y);
  return { line, built, pending: c.classList.contains('pdf-caret-stale'), onRow: rows.some((b) => y > b - 9 && y < b + 2), y: Math.round(y), rows: [...new Set(rows.map(Math.round))], editor: h.cursor?.[1] ?? null, at: pc.at, ghost: pc.ghost, own: pc.own };
})()`);
function caretCheck(name, st, what) {
  if (!st) return;
  if (st.editor != null && st.editor !== st.at) fails.push(`${name}: ${what}: editor cursor ${st.editor}, PDF caret ${st.at}`);
  if (st.built && !st.pending && st.rows.length && !st.onRow) fails.push(`${name}: ${what}: caret on y ${st.y} bp, line ${st.line} is set on ${J(st.rows)}`);
}
/** `slow`: each key's build lands before the next key. */
async function mathCaret(name, slow, below = false) {
  const press = async (p, k) => { await key(p, k); if (slow) await rest(p); };
  const T = '\\documentclass{article}\n\\begin{document}\nHello, world! This is an amazing concept\n\nWhat do you say?\n\nI think it is nice to consider a \\textbf{world}\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'world')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'world', 1) ?? await wordBox(p, 'world');
  if (below) await p.mouse(w[0] + 2, w[3] + 3 * (w[3] - w[1])); else await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  // The editor's cursor follows only once the keys rest (150 ms, pdfCaretDraw).
  const sample = async (what) => { await pace(200); const st = await caretState(p); log(what, J(st)); caretCheck(name, st, what); };
  if (!below) await press(p, 'Enter');
  for (const k of ['\\', '(', '\\', 's', 'u', 'm']) { await press(p, k); await sample(`key ${k}`); }
  await press(p, 'Escape');
  await press(p, ' ');
  await sample('space');
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 20000);
  await rest(p);
  await sample('landed');
  log('text', J((await p.eval('satexHealth().text')).slice(-60)));
  await p.shot(name + '.png', await p.eval(`(() => { const r = document.querySelector('#play-pdf .pdf-page').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: Math.min(r.height, 300) }; })()`));
  for (const k of ['a', 'n', 'd']) { await press(p, k); await sample(`after ${k}`); }
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 20000);
  await rest(p);
  await sample('landed 2');
  await p.close();
}

async function macroComma(name, keys) {
  const T = '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\greet{world} This is an amazing concept\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'amazing')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'Hello,');
  if (!w) { fails.push(`${name}: no "Hello," on the page: ${J(await p.eval('satexPdfWords().map((x) => x[5]).join(" ")'))}`); return p.close(); }
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const row = async (what) => {
    const txt = await p.eval(`[...document.querySelectorAll('#play-pdf .pdf-echo:not(.pdf-push)')].map((e) => e.textContent).join('|')`);
    const st = await caretState(p);
    log(what, J(txt), J(st));
    if ((txt.match(/,/g) ?? []).length > 1) fails.push(`${name}: ${what}: the comma drawn twice: ${J(txt)}`);
    caretCheck(name, st, what);
  };
  await row('clicked');
  for (const k of keys) { await key(p, k, 60); await row(`key ${k}`); await p.shot(`${name}-${keys.indexOf(k)}.png`, { x: w[0] - 10, y: w[1] - 15, width: 260, height: 50 }, 4); }
  log('text', J((await p.eval('satexHealth().text')).split('\n')[1]));
  await p.shot(name + '.png', { x: w[0] - 10, y: w[1] - 15, width: 260, height: 50 }, 4);
  await p.close();
}

async function macroEdges(name) {
  const T = '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\greet{world}\n\nThis is an example text.\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'example')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const call = T.indexOf('\\greet{world}'), after = call + '\\greet{world}'.length;
  const caretX = () => p.eval(`(() => { const c = document.querySelector('#play-pdf .pdf-caret'); if (!c) return null; const r = c.getBoundingClientRect(); return r.left + r.width / 2; })()`);
  const at = () => p.eval(`satexPdfCaret()?.at ?? null`);
  const hello = await wordBox(p, 'Hello,'), world = await wordBox(p, 'world!');
  if (!hello || !world) { fails.push(`${name}: no "Hello, world!" on the page: ${J(await p.eval('satexPdfWords().map((x) => x[5]).join(" ")'))}`); return p.close(); }
  const mid = (w) => (w[1] + w[3]) / 2;
  await p.mouse(world[2] - 0.5, mid(world));
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const end = async (what) => {
    const a = await at(), x = await caretX();
    log(what, a, x, J(world));
    if (a !== after) fails.push(`${name}: ${what}: caret at ${a}, want ${after} (after the call)`);
    if (x == null || Math.abs(x - world[2]) > 2) fails.push(`${name}: ${what}: caret drawn at x ${x?.toFixed(1)}, want after "!" at ${world[2].toFixed(1)}`);
  };
  await end('clicked end');
  await key(p, 'ArrowLeft', 200); await key(p, 'ArrowRight', 200);
  await end('left, right');
  await key(p, 'Z', 200); await key(p, 'Backspace', 200);
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 20000);
  await rest(p);
  await end('landed');
  await p.shot(name + '-end.png', { x: hello[0] - 20, y: hello[1] - 15, width: 240, height: 50 }, 4);
  await key(p, 'Escape', 200);
  await p.mouse(hello[0] + 0.3, mid(hello));
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const a0 = await at(), x0 = await caretX();
  log('clicked start', a0, x0);
  if (a0 !== call) fails.push(`${name}: start: caret at ${a0} ${J(T.slice(a0 - 12, a0))}|, want ${call} (before the call)`);
  if (x0 == null || Math.abs(x0 - hello[0]) > 2) fails.push(`${name}: start: caret drawn at x ${x0?.toFixed(1)}, want before "H" at ${hello[0].toFixed(1)}`);
  // placed by its offset once a build lands: before "H" still (was: before "world!", the first word the source spells)
  await key(p, 'Z', 200); await key(p, 'Backspace', 200);
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 20000);
  await rest(p);
  const x1 = await caretX();
  log('start landed', await at(), x1);
  if (x1 == null || Math.abs(x1 - hello[0]) > 2) fails.push(`${name}: start landed: caret drawn at x ${x1?.toFixed(1)}, want before "H" at ${hello[0].toFixed(1)}`);
  await key(p, 'Escape', 200);
  await p.mouse(hello[0] + (hello[2] - hello[0]) * 0.45, mid(hello));
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const a1 = await at(), d0 = T.indexOf('{Hello') + 1;
  log('clicked inside', a1);
  if (!(a1 > d0 && a1 < d0 + 6)) fails.push(`${name}: inside: caret at ${a1}, want in the definition's "Hello" ${d0}..${d0 + 6}`);
  await key(p, 'Escape', 200);
  await p.mouse(hello[0] + 0.3, mid(hello));
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  await key(p, 'X', 200);
  const t = await p.eval('satexHealth().text');
  log('typed', J(t.split('\n').slice(1, 4)));
  if (!t.includes('{Hello, #1!}') || !t.includes('X\\greet{world}')) fails.push(`${name}: X typed before the output: ${J(t.split('\n').slice(1, 4))}, want X\\greet{world} and the definition kept`);
  await p.close();
}

async function upDownColumns(name) {
  const body = Array.from({ length: 40 }, (_, i) => `Line ${i} has words q${i}a q${i}b q${i}c q${i}d.`).join('\n');
  const T = `\\documentclass[twocolumn]{article}\n\\usepackage[paperwidth=12cm,paperheight=9cm,margin=8mm]{geometry}\n\\pagestyle{empty}\n\\begin{document}\n${body}\n\\end{document}\n`;
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'q2a')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const caret = () => p.eval(`(() => { const c = document.querySelector('#play-pdf .pdf-caret'), i = document.querySelector('#play-pdf .pdf-page img'); if (!c || !i) return null; const r = c.getBoundingClientRect(), q = i.getBoundingClientRect(); return { x: r.left - q.left, y: r.top - q.top, w: q.width, at: satexPdfCaret()?.at }; })()`);
  const start = await wordBox(p, 'q2b');
  if (!start) { fails.push(`${name}: no q2b on the page`); return p.close(); }
  const img = await p.eval(`(() => { const q = document.querySelector('#play-pdf .pdf-page img').getBoundingClientRect(); return [q.left, q.top]; })()`);
  await p.mouse(start[0] + (start[2] - start[0]) * 0.5, (start[1] + start[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  const c0 = await caret(), seen = [c0];
  log('start', J(c0));
  let k = 0, c = c0;
  for (; k < 40; k++) {
    await key(p, 'ArrowDown', 200);
    const n = await caret();
    if (!n) { fails.push(`${name}: down ${k}: no caret`); break; }
    seen.push(n);
    if (n.x > c0.w / 2) { c = n; break; }
    if (n.y <= c.y + 2) { fails.push(`${name}: down ${k}: caret did not move down (y ${c.y.toFixed(1)} -> ${n.y.toFixed(1)})`); break; }
    if (n.y - c.y > 3 * (start[3] - start[1])) fails.push(`${name}: down ${k}: skipped lines (y ${c.y.toFixed(1)} -> ${n.y.toFixed(1)})`);
    if (Math.abs(n.x - c0.x) > 12) fails.push(`${name}: down ${k}: x drifted ${c0.x.toFixed(1)} -> ${n.x.toFixed(1)}`);
    c = n;
  }
  log('down', k, J(seen.map((q) => [Math.round(q.x), Math.round(q.y)])));
  const bottom = seen.at(-2);
  if (!(c.x > c0.w / 2)) fails.push(`${name}: Down never reached the right column (last ${J(c)})`);
  else {
    if (c.y > c0.y) fails.push(`${name}: the right column's caret at y ${c.y.toFixed(1)}, want its top line (start was ${c0.y.toFixed(1)})`);
    const [l0, l1] = await p.eval(`(() => { const ws = satexPdfWords().filter((w) => w[0] === 1), i = document.querySelector('#play-pdf .pdf-page img'), k = i.getBoundingClientRect().width / (i.naturalWidth * 72 / satexPdfWords().dpi), mid = Math.max(...ws.map((w) => w[3])) / 2 + Math.min(...ws.map((w) => w[1])) / 2; return [Math.min(...ws.map((w) => w[1])) * k, Math.min(...ws.filter((w) => w[1] > mid).map((w) => w[1])) * k]; })()`);
    if (Math.abs(c.x - l1 - (c0.x - l0)) > 12) fails.push(`${name}: the right column's caret at x ${c.x.toFixed(1)}, want about ${(c0.x - l0 + l1).toFixed(1)} (the same x in the column)`);
    await key(p, 'ArrowUp', 200);
    const u = await caret();
    log('up', J(u));
    if (!u || u.x > c0.w / 2 || Math.abs(u.y - bottom.y) > 2) fails.push(`${name}: Up from the right column's top: ${J(u)}, want the left column's last line ${J(bottom)}`);
  }
  await p.shot(name + '.png', { x: img[0], y: img[1], width: c0.w, height: 340 }, 2);
  await p.close();
}

async function ttEcho(name) {
  const T = '\\documentclass{article}\n\\begin{document}\nPlain words and \\texttt{code words here} end.\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'end.')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const w = await wordBox(p, 'here');
  await p.mouse(w[2] - 0.5, (w[1] + w[3]) / 2);
  await p.until(`satexPdfCaret()`, 3000);
  await rest(p);
  for (const k of 'qzqz') await key(p, k, 80);
  await p.drv.until({ echoed: 'qzqz' }, 3000);
  const x0 = await p.eval(`document.querySelector('#play-pdf .pdf-caret')?.getBoundingClientRect().left ?? null`), es = await echoes(p);
  log('echo', J(es.map((q) => [q.t, q.font])));
  const typed = es.filter((q) => /[qz]/.test(q.t));
  if (!typed.length) fails.push(`${name}: no echo of the typed letters: ${J(es)}`);
  for (const q of typed) if (!/g_|Mono|monospace/.test(q.font)) fails.push(`${name}: ${J(q.t)} drawn in ${J(q.font)}, want the teletype face or a monospace`);
  await p.until(`(() => { const i = document.querySelector('#play-pdf .pdf-page img'); return i?.__build?.text === satexHealth().text && !document.querySelector('#play-pdf.pdf-running'); })()`, 20000);
  await rest(p);
  const x1 = await p.eval(`document.querySelector('#play-pdf .pdf-caret')?.getBoundingClientRect().left ?? null`);
  log('caret', x0, x1);
  if (x0 == null || x1 == null || Math.abs(x1 - x0) > 3) fails.push(`${name}: the caret moved ${x0?.toFixed(1)} -> ${x1?.toFixed(1)} when the build landed`);
  await p.shot(name + '.png', { x: w[0] - 200, y: w[1] - 15, width: 420, height: 50 }, 3);
  await p.close();
}

async function twoParas(name) {
  const T = '\\documentclass{article}\n\\begin{document}\nThe quick brown fox jumps over the lazy dog while the sun sets slowly behind the distant hills.\n\nA second paragraph begins here and talks about cats, which are quite different from dogs in many ways.\n\nFinally a third paragraph closes the short article with a few calm words.\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'closes')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  await p.eval(HOLD_BUILDS);
  const at = async (w) => {
    const b = await wordBox(p, w), want = (await p.eval('satexHealth().text')).indexOf(w, 40) + w.length;
    await p.mouse(b[2] - 0.5, (b[1] + b[3]) / 2);
    if (!await p.until(`satexPdfCaret()?.own === ${want}`, 3000)) fails.push(`${name}: a click after ${w}: caret at ${await p.eval('satexPdfCaret()?.own')}, want ${want}`);
  };
  await at('article');
  await type(p, ' cc', 25);
  await at('brown');
  await type(p, ' aa', 25);
  await p.drv.until({ echoed: 'aa' }, 3000);
  await asked(p);
  const ts = (await echoes(p)).map((q) => q.t.trim());
  log('echo', J(ts));
  for (const w of ['second', 'talks', 'Finally', 'closes']) if (ts.some((t) => t.includes(w))) fails.push(`${name}: ${w} is echoed as typed text`);
  const shown = await p.eval('satexPdfShown().map((w) => w[5])');
  for (const w of ['aa', 'cc']) if (!shown.includes(w)) fails.push(`${name}: ${w} is not shown: ${J(shown)}`);
  await p.shot(name + '.png', await p.eval(`(() => { const r = document.querySelector('#play-pdf .pdf-page').getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: Math.min(r.height, 400) }; })()`));
  await at('closes');
  await p.close();
}

async function paragraphSplit(name) {
  const p = await open(DOCS.lines, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'survey')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed') === 'true' || document.getElementById('pdf-type').click()`);
  await rest(p);
  const b = await wordBox(p, 'goes');
  await p.mouse(b[2] - 0.5, (b[1] + b[3]) / 2);
  await p.until('satexPdfCaret()', 3000);
  for (let i = 0; i < 3; i++) await key(p, 'Backspace', 200);
  await key(p, 'Enter', 120);
  const hidden = await p.eval(`(() => {
    const rows = [...document.querySelectorAll('canvas.pdf-echo:not(.pdf-push)')].map((e) => e.getBoundingClientRect());
    const over = (a, b) => Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > a.height / 2
      && Math.min(a.right, b.right) - Math.max(a.left, b.left) > 20;
    return rows.filter((a, i) => rows.slice(i + 1).some((b) => over(a, b))).length + '/' + rows.length;
  })()`);
  log('rows', hidden);
  if (!/^0\/[1-9]/.test(hidden)) fails.push(`${name}: typed rows painted on each other: ${hidden}`);
  await p.close();
}

async function mathCloseAndWordReplace(name) {
  const p = await open('\\documentclass{article}\n\\begin{document}\nOne two three.\n\n\\end{document}\n', 'play-typeset');
  const text = () => p.eval('satexHealth().text');
  await p.eval(`document.getElementById('ts-type').getAttribute('aria-pressed') === 'true' || document.getElementById('ts-type').click()`);
  await p.until(`[...document.querySelectorAll('#play-typeset .ts-text')].some((e) => e.textContent.includes('three'))`, 30000);
  const [x, y] = await p.eval(`(() => {
    const box = [...document.querySelectorAll('#play-typeset .ts-text')].find((e) => e.textContent.includes('three'));
    const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walk.nextNode()) && !node.data.includes('two'));
    const range = document.createRange();
    range.setStart(node, node.data.indexOf('two'));
    range.setEnd(node, node.data.indexOf('two') + 3);
    const r = range.getBoundingClientRect();
    return [r.left + r.width / 2, r.top + r.height / 2];
  })()`);
  await p.mouse(x, y);
  await p.mouse(x, y, 2);
  await rest(p);
  await type(p, 'six', 60);
  await rest(p);
  if (!(await text()).includes('One six three.')) fails.push(`${name}: the word was not replaced: ${J(await text())}`);
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await p.key('Ctrl+End');
  await p.key('ArrowUp');
  await p.key('ArrowUp');
  await type(p, '\\[x', 60);
  if (!(await text()).includes('\\[x\\]')) fails.push(`${name}: \\[ did not close with \\]: ${J(await text())}`);
  await p.close();
}

async function hyphenTail(name) {
  const p = await open(DOCS.lines, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'survey')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed') === 'true' || document.getElementById('pdf-type').click()`);
  await rest(p);
  await p.eval(HOLD_BUILDS);
  const top = async () => {
    await p.eval(`document.querySelector('#play-pdf .pdf-page img').scrollIntoView({ block: 'start' })`);
    await drawn(p);
  };
  await top();
  const several = await wordBox(p, 'several');
  await p.mouse(several[2] - 0.6, (several[1] + several[3]) / 2);
  await asked(p);
  await top();
  const margin = await wordBox(p, 'margin');
  await p.mouse(margin[0] - 6, (margin[1] + margin[3]) / 2);
  await p.until('satexPdfCaret()', 3000);
  await asked(p);
  const landed = () => p.until(`!document.querySelector('#play-pdf.pdf-running, #play-pdf .pdf-echo') && !satexHealth().due`, 40000);
  const caret = () => p.eval(`(() => { const r = document.querySelector('#play-pdf .pdf-caret').getBoundingClientRect(); return [r.left, r.top]; })()`);
  await type(p, ' internationalisation', 35);
  await p.eval('self.__releaseBuilds()');
  await landed();
  await rest(p);
  await p.eval(HOLD_BUILDS);
  await type(p, ' well-established of', 40);
  await p.drv.until({ echoed: 'of' }, 3000);
  await asked(p);
  const typed = await caret();

  await p.eval('self.__releaseBuilds()');
  await landed();
  await rest(p);
  const set = await caret();
  const moved = Math.hypot(set[0] - typed[0], set[1] - typed[1]), places = [typed, set].map((at) => J(at.map(Math.round)));
  if (moved > 3) fails.push(`${name}: the caret moved ${places.join(' -> ')} as the build landed`);
  await p.close();
}

async function olderBuildKeeps(name) {
  const p = await open(DOCS.lines, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'survey')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed') === 'true' || document.getElementById('pdf-type').click()`);
  await rest(p);
  const typeAfter = async (word, text) => {
    await p.eval(`document.querySelector('#play-pdf .pdf-page img').scrollIntoView({ block: 'start' })`);
    await drawn(p);
    const box = await wordBox(p, word);
    await p.mouse(box[2] - 0.5, (box[1] + box[3]) / 2);
    await p.until('satexPdfCaret()', 3000);
    await type(p, text, 40);
    await asked(p);
  };
  await p.eval(HOLD_BUILDS);
  await typeAfter('margin', ' owl');
  await p.until('self.__releaseBuilds(true, 0) > 0', 30000);
  await typeAfter('Short.', ' zebra');
  await typeAfter('survey', ' otter');
  if (await p.eval('satexPdfWords().some((w) => w[5] === "owl")')) fails.push(`${name}: the build was not held`);
  await p.eval('self.__was = satexPdfWords(); self.__releaseBuilds(true, 1)');
  await p.until('satexPdfWords() !== self.__was', 40000);
  await asked(p);
  const shown = await p.eval(`satexPdfShown().map((w) => w[5])`);
  for (const word of ['zebra', 'otter']) if (!shown.includes(word)) fails.push(`${name}: ${word} is gone: ${J(shown)}`);
  await p.close();
}

const LAND_MID_WORD = ['hold', 'c:word:0.111', 'c:word:0.252', 'k: ', 'w:internationalisation', 'land', 'p', 'hold',
  'k: ', 'w:well-established', 'k: ', 'w:of', 'wait'];
async function replayed(name, steps) {
  const p = await page(ctx.cdp, ctx.url, ctx.out);
  await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000);
  const { fails: found } = await run(p, { doc: 'lines', view: 'pdf', steps });
  for (const f of found) fails.push(`${name}: step ${f.step} ${steps[f.step]} [${f.cls}] ${f.msg}`);
  await p.close();
}

async function undoBreaks(name) {
  const p = await open(DOCS.lines, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'survey')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  const text = () => p.eval('satexHealth().text');
  const shown = () => p.eval(`satexPdfShown().filter((w) => w[0] === 1)
    .sort((a, b) => Math.round(a[4] / 6) - Math.round(b[4] / 6) || a[1] - b[1]).map((w) => w[5]).join(' ')`);
  const undo = () => p.key('Ctrl+z');
  const paste = (sel, body) => p.eval(`(() => { const data = new DataTransfer(); data.setData('text/plain', ${J(body)});
    document.querySelector(${J(sel)}).dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })); })()`);
  const original = await text(), words = await shown();
  const say = async (step, ok) => {
    log(name, J([step, ok, await p.eval('satexPdfCaret()?.at ?? null')]));
    if (!ok) fails.push(`${name}: ${step}: ${J((await text()).slice(60, 260))} shown ${J((await shown()).slice(0, 160))}`);
  };
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await p.key('Ctrl+Home');
  for (let i = 0; i < 2; i++) await p.key('ArrowDown');
  await p.key('End');
  await paste('.cm-content', ' one\ntwo\n\nthree');
  await rest(p);
  await say('editor paste', (await text()).includes('helps. one\ntwo\n\nthree'));
  await undo();
  await rest(p);
  await say('editor undo of a paste', await text() === original);
  await p.key('Enter');
  await rest(p);
  await undo();
  await rest(p);
  await say('editor undo of Enter', await text() === original);
  await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed') === 'true' || document.getElementById('pdf-type').click()`);
  await rest(p);
  await p.eval(HOLD_BUILDS);
  await p.eval(`document.querySelector('#play-pdf .pdf-page img').scrollIntoView({ block: 'start' })`);
  await drawn(p);
  const box = await wordBox(p, 'goes');
  const click = async () => { await p.mouse(box[2] - 0.5, (box[1] + box[3]) / 2); await p.until('satexPdfCaret()', 3000); await asked(p); };
  for (const [step, act] of [['Enter', () => p.key('Enter')], ['paste', () => paste('.pdf-type-in', ' one\ntwo\n\nthree')],
    ['two Backspaces and Enter', async () => { await p.key('Backspace'); await p.key('Backspace'); await p.key('Enter'); }]]) {
    await click();
    await act();
    await asked(p);
    await say(`page ${step}`, await text() !== original);
    for (let i = 0; i < 4 && await text() !== original; i++) { await undo(); await asked(p); }
    await asked(p);
    await say(`page undo of ${step}`, await text() === original && await shown() === words);
  }
  await p.eval('self.__releaseBuilds()');
  await p.close();
}

async function datedPages(name) {
  const p = await page(ctx.cdp, ctx.url, ctx.out);
  await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000);
  const tab = async (file) => {
    await p.eval(`document.querySelector('#play-tabs [data-name=${J(file)}]').click()`);
    if (!await p.until(`satexHealth().file === ${J(file)}`, 10000)) fails.push(`${name}: ${file} did not open`);
    await rest(p);
  };
  await p.eval(`document.querySelector('[data-example="thesis.tex"]').click()`);
  await p.until(`satexHealth().example === 'thesis.tex' && satexHealth().text?.length > 10`, 20000);
  const autoCompile = (on) => p.eval(`document.querySelector('#pdf-auto-list input${on ? ':not([value="0"])' : '[value="0"]'}').click()`);
  await p.click('[aria-controls="play-pdf"]');
  await autoCompile(false);
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await p.until(`satexPdfWords().length > 20`, 120000)) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  const marked = () => p.eval(`[document.getElementById('play-pdf').classList.contains('pdf-dated'), !!document.querySelector('.pdf-dated-note')]`);
  await tab('chapter.tex');
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await p.key('Ctrl+End');
  await type(p, ' More.', 30);
  await rest(p);
  const here = await marked();
  await tab('thesis.tex');
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await p.key('Ctrl+End');
  await type(p, 'x', 30);
  await p.key('Backspace');
  await rest(p);
  const there = await marked();
  for (const [where, [cls, note]] of [['chapter.tex', here], ['thesis.tex', there]]) {
    if (!cls || !note) fails.push(`${name}: with ${where} open the pages are not marked: class ${cls}, note ${note}`);
  }
  await autoCompile(true);
  await tab('chapter.tex');
  await p.eval(`document.querySelector('.cm-content').focus()`);
  await p.key('Ctrl+End');
  await type(p, ' Otter.', 30);
  if (!await p.until(`satexPdfWords().some((w) => w[5] === 'Otter.') && !document.querySelector('.pdf-dated')`, 60000)) {
    fails.push(`${name}: auto compile did not build the edit: ${J(await marked())}`);
  }
  await p.close();
}

async function cutOnPage(name) {
  const T = '\\documentclass{article}\n\\begin{document}\nThe quick brown fox jumps over the lazy dog.\n\\end{document}\n';
  const p = await open(T, 'play-pdf');
  await p.eval(`document.getElementById('pdf-compile').click()`);
  if (!await compiled(p, 'jumps')) { fails.push(name + ': no build'); return p.close(); }
  await rest(p);
  if (await p.eval(`document.getElementById('pdf-type').getAttribute('aria-pressed')`) !== 'true') await p.eval(`document.getElementById('pdf-type').click()`);
  await rest(p);
  const b = await wordBox(p, 'brown'), end = T.indexOf('brown') + 5;
  await p.mouse(b[2] - 0.5, (b[1] + b[3]) / 2);
  if (!await p.until(`satexPdfCaret()?.own === ${end}`, 3000)) fails.push(`${name}: the caret is not after brown`);
  await p.eval(`addEventListener('cut', (e) => { self.__cut = e.clipboardData.getData('text/plain'); })`);
  const press = async (key, vk, modifiers, commands = []) => {
    const k = { key, code: key.length === 1 ? 'Key' + key.toUpperCase() : key, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers };
    await p.s('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...k, commands }); await p.s('Input.dispatchKeyEvent', { type: 'keyUp', ...k });
  };
  for (let i = 0; i < 5; i++) await press('ArrowLeft', 37, 8);
  await rest(p);
  await press('x', 88, 2, ['cut']);
  const want = T.replace('brown', '');
  if (!await p.until(`satexHealth().text === ${J(want)}`, 3000)) fails.push(`${name}: after Ctrl+X: ${J((await p.eval('satexHealth().text')).slice(40, 100))}`);
  const cut = await p.eval('self.__cut');
  if (cut !== 'brown') fails.push(`${name}: the clipboard holds ${J(cut)}`);
  await press('z', 90, 2, ['undo']);
  if (!await p.until(`satexHealth().text === ${J(T)}`, 3000)) fails.push(`${name}: one undo does not bring the words back`);
  await p.close();
}

export async function echo(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: { log: [] } };
  fails = res.fails; first = p; log = (...a) => res.info.log.push(a.join(' ').slice(0, 300));
  if (!CASES[sc.case]) throw new Error(`no echo case ${sc.case}`);
  await CASES[sc.case]();
  return res;
}
