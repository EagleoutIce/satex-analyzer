import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test, load } from './harness.mjs';
import { loadSite } from './site-page.mjs';

const SITE = new URL('../', import.meta.url);
test("crop to content", async () => {
  const { contentBox, trimTo } = self.satexDialogs.image;
  const raster = (w, hh, bg, ink) => { const d = new Uint8ClampedArray(w * hh * 4); for (let i = 0; i < w * hh; i++) d.set(bg, i * 4); for (const [x, y] of ink) d.set([0, 0, 0, 255], (y * w + x) * 4); return d; };
  const white = [255, 255, 255, 255], clear = [0, 0, 0, 0];
  assert.deepEqual(contentBox(raster(10, 8, white, [[2, 3], [6, 5]]), 10, 8), [2, 3, 7, 6], 'white margins');
  assert.deepEqual(contentBox(raster(10, 8, clear, [[0, 0], [5, 5]]), 10, 8), [0, 0, 6, 6], 'transparent background, ink in a corner');
  assert.equal(contentBox(raster(4, 4, white, []), 4, 4), null, 'blank: nothing to crop to');
  assert.deepEqual(contentBox(raster(10, 8, [250, 250, 250, 255], [[4, 4]]), 10, 8), [4, 4, 5, 5], 'near-white background within tolerance');
  assert.deepEqual(trimTo([2, 3, 7, 6], 10, 8, [100, 80]), [20, 20, 30, 30]);
  assert.deepEqual(trimTo([2, 3, 7, 6], 10, 8, [100, 80], 25), [0, 0, 5, 5]);
  assert.deepEqual(trimTo([2, 3, 7, 6], 10, 8, [100, 80], -5), [25, 25, 35, 35], 'negative padding cuts into the content');
});

test("image size fields name a plain length without unit", async () => {
  const { sizeIssue } = self.satexDialogs.image;
  for (const ok of ['', '5cm', '12PT', '0.5\\linewidth', '\\textwidth-2cm', '\\dimexpr 3cm+1pt\\relax', '1,5in']) assert.equal(sizeIssue(ok), '', ok);
  for (const bad of ['5', 'banana', '3 cm cm']) assert.match(sizeIssue(bad), /length/, bad);
  assert.match(sizeIssue('999999cm'), /too large/);
});

test("image fields that break the document stop Apply", async () => {
  const { imageIssues, sizeIssue } = self.satexDialogs.image;
  for (const bad of ['\\linewidth}', '{5cm', '\\linewidth]', '5cm%', '5cm#', '5cmä', '{}']) assert.ok(sizeIssue(bad), bad);
  for (const ok of ['!', '{5cm}', '0.5 \\linewidth']) assert.equal(sizeIssue(ok), '', ok);
  const img = { file: 'a', natural: [320, 240], trim: null, width: null, height: null, scale: null, alt: null };
  const found = (edit, was) => imageIssues({ ...img, ...edit }, was && { ...img, ...was }).map(([k, , stops]) => [k, stops]);
  assert.deepEqual(found({}), []);
  for (const edit of [{ scale: 0 }, { scale: 1e9 }, { scale: 60 }, { width: 'abc' }, { height: '0cm' }, { trim: [200, 0, 200, 0] }, { trim: [0, 120, 0, 120] }, { trim: [-1e6, 0, 0, 0] }, { alt: 'a } b' }, { alt: '50% more' }])
    assert.deepEqual(found(edit), [[Object.keys(edit)[0], true]], JSON.stringify(edit));
  for (const edit of [{ scale: -1 }, { width: '-3cm' }, { height: '-\\textheight' }]) assert.deepEqual(found(edit), [[Object.keys(edit)[0], false]], JSON.stringify(edit));
  for (const edit of [{ scale: 50 }, { trim: [-10, 0, -10, 0] }, { trim: [319, 0, 0, 0] }, { alt: '50\\% more, a [b' }]) assert.deepEqual(found(edit), [], JSON.stringify(edit));
  assert.deepEqual(found({ scale: 0, width: '3cm' }, { scale: 0 }), [['scale', false]], 'written so before');
});

test("dragging the crop frame and its handles", async () => {
  const { dragged } = self.satexDialogs.image, size = [320, 240];
  assert.deepEqual(dragged('move', [10, 45, 60, 0], 22, 9, size), [32, 36, 38, 9]);
  assert.deepEqual(dragged('move', [0, 0, 0, 0], -60, -45, size), [0, 0, 0, 0], 'the whole figure has no room to move');
  assert.deepEqual(dragged('se', [28.35, 0, 0, 0], -60, -45, size), [28.35, 45, 60, 0], 'the left edge keeps its 1cm');
  assert.deepEqual(dragged('w', [0, 0, 20, 0], 1000, 0, size), [299, 0, 20, 0], 'something stays');
});

test("a tint keeps its colour", async () => {
  const { DECODE } = self.satexDialogs.image;
  for (let v = 0; v < 256; v++) assert.equal(Math.round(DECODE.of(DECODE.tint(6, [v / 255, 0, 1], 1))[1][0] * 255), v);
});

test("tint", async () => {
  const { colorModel, DECODE } = self.satexDialogs.image;
  const png = (type) => { const b = new Uint8Array(33); b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]); b[25] = type; return b; };
  assert.deepEqual([0, 2, 3, 4, 6, 5].map((t) => colorModel(png(t))), ['gray', 'rgb', 'indexed', 'gray', 'rgb', null]);
  // SOI, an APP0 of 4 bytes, then SOF0 whose 10th byte counts the components
  const jpeg = (n) => Uint8Array.from([0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, n, 1, 0x11, 0]);
  assert.deepEqual([1, 3, 4].map((n) => colorModel(jpeg(n))), ['gray', 'rgb', 'cmyk']);
  assert.equal(colorModel(Uint8Array.from([0x25, 0x50, 0x44, 0x46])), null, 'a PDF has no raster channels');
  assert.equal(colorModel(new Uint8Array(0)), null);
  assert.deepEqual(DECODE.invert(6), [1, 0, 1, 0, 1, 0]);
  assert.deepEqual(DECODE.tint(6, [1, 0, 0.5], 1), [0, 1, 0, 0, 0, 0.5], 'full strength: white becomes the colour');
  assert.deepEqual(DECODE.tint(6, [1, 0, 0.5], 0), [0, 1, 0, 1, 0, 1], 'no strength: as in the file');
  assert.deepEqual(DECODE.tint(2, [1, 1, 1], 1), [0, 1], 'gray: the luminance of white');
  assert.deepEqual(DECODE.of(null), ['none']);
  assert.deepEqual(DECODE.of([1, 0]), ['invert']);
  assert.deepEqual(DECODE.of([0, 1, 0, 0, 0, 0.5]), ['tint', [1, 0, 0.5]]);
  assert.deepEqual(DECODE.of([0.2, 1, 0, 1, 0, 1]), ['custom']);
});

test("dev mode", async () => {
  const { traceCsv, stateHtml } = self.satexViews.dev;
  const state = { paths: { live: 2, forks: 1, peak: 2, apart: 'why-apart main.tex:3' }, choices: [{ by: '\\ifx', at: 'main.tex:3:1', arm: 0, arms: 2, joined: false }],
    mode: ['vertical'], conditionals: [{ at: 'main.tex:3:1', limit: 'Else', many: false }], groups: [], input: [{ file: 'main.tex:3:9' }, { tokens: 4, expanding: '\\x' }],
    bindings: [{ name: '\\x', meaning: 'macro:->a', certain: false, global: false, may: ['macro:->a', 'undefined'], maybe_undefined: true, value: null },
      { name: '\\count@', meaning: '\\count255', certain: true, global: false, value: { type: 'number', interval: [0, 9] } }],
    paired: { names: [], arms: 0 }, catcodes: { '{': 1, '@': 12 } };
  const records = [{ index: 0, name: '\\x', detail: 'a, "b"' }, { index: 1, name: '\\y', state }];
  const csv = traceCsv(records).trim().split('\n');
  assert.equal(csv[0], 'index,name,detail,state');
  assert.equal(csv[1], '0,\\x,"a, ""b""",');
  assert.deepEqual(JSON.parse(csv[2].split(',\\y,,')[1].slice(1, -1).replace(/""/g, '"')), state, 'the state cell reads back');
  const html = stateHtml(state);
  for (const part of ['2 live', 'arm 1 of 2', 'maybe undefined', '[0, 9]', 'number', 'why-apart', 'tokens of \\x', '<sub>12</sub>']) assert.ok(html.includes(part), part);
  assert.ok(html.includes('file <a class="place" href="#" data-path="main.tex" data-line="3"'), html);
  assert.ok(stateHtml({ ...state, groups: [{ kind: 'Simple', at: 'latex.ltx:15355:3' }] }).includes('data-path="latex.ltx" data-line="15355"'));
  assert.ok(stateHtml(null).includes('without dev mode'));
});

test("The typeset view's notation (site.js, loaded on a page with nothing on it", async () => {
  loadSite();
  const { notation, typesetView, withKeys, keyTitle } = self.satexCards;
  const N = (s) => `${s}`, M = (m) => N(`\u0003${m}`);
  const booktabs = notation(`${N('―')}A${M('cell')}1${M('row')}${M('cell')}${M('leaders')}${M('fill 0.0pt plus 1.0fill')}${M('row')}B${M('cell')}2${M('row')}${N('―')}${M('end')}`.replace(/^/, M('begin')));
  assert.match(booktabs, /<span class="ts-tr ts-ruled ts-rule-after"><\/span><\/span>$/);
  assert.match(booktabs, /<span class="ts-td"><\/span><span class="ts-td ts-rule" title="a rule over this column"><i class="ts-fill/);
  assert.equal(booktabs.match(/class="ts-td"/g).length, 5);
  {
    const F = M('fill 0.0pt plus 1.0fil');
    const ruled = notation(`${M('begin')}${N('―')}${N('│')}${F}a${F}${N('│')}${M('cell')}${F}b${N('│')}x${F}${N('│')}${M('row')}${N('│')}c${M('cell')}dd${N('│')}${M('row')}${N('―')}${M('end')}`);
    assert.equal(ruled.match(/ts-edge-l/g).length, 2, 'each row\'s leading |');
    assert.equal(ruled.match(/ts-edge-r/g).length, 3, 'a cell\'s trailing |, glue after it aside');
    assert.equal(ruled.match(/class="ts-vrule ts-cvr"/g).length, 1, 'the | inside `b|x` stays inline');
    assert.equal(notation(`${M('begin')}a${N('│')} ${N('│')}${M('cell')}b${M('end')}`).match(/ts-edge-r/g).length, 2, '`||`: both rules at the edge');
    const par = notation(`${M('begin')}a${M('cell')}${N('│')}${M('par 85.36')}${F}some words${M('parend')}${F}${N('│')}${M('row')}${M('par 85.36')}b${M('end')}`);
    assert.match(par, /<span class="ts-par" style="width: 85\.36pt">(?:<i [^>]*><\/i>)?some words<\/span>/);
    assert.match(par, /ts-edge-l[^]*ts-edge-r/);
    assert.equal(par.match(/<span/g).length, par.match(/<\/span>/g).length, 'balanced');
    assert.ok(!/<p [^>]*data-line="0"/.test(typesetView([{ kind: 'paragraph', line: 0, col: 0, detail: '', marked: '' }, { kind: 'paragraph', line: 3, detail: 'x', marked: 'x' }])), 'no row 0');
  }
  const sum = notation(`${N('\u0006L')}∑${N('\u0006')}${M('under')}i=1${M('scriptend')}${M('over')}N${M('scriptend')}x${M('sub')}i${M('scriptend')}`);
  assert.equal(sum, '<span class="ts-limits"><span class="ts-op">∑</span><span class="ts-under">i=1</span><span class="ts-over">N</span></span>x<span class="ts-sub">i</span>');
  // rule 18: a subscript and superscript in text style stack in one column
  assert.equal(notation(`∑${M('sub')}i${M('scriptend')}${M('sup')}n${M('scriptend')}`), '∑<span class="ts-scripts"><span class="ts-sub">i</span><span class="ts-sup">n</span></span>');
  assert.equal(notation(`x${M('sup')}2${M('scriptend')}y${M('sub')}i${M('scriptend')}`).includes('ts-scripts'), false, 'apart: not stacked');
  assert.match(notation(`a${M('eqno')}(1)`), /^a<span class="ts-eqno"[^>]*>\(1\)<\/span>$/);
  assert.match(notation(`b${M('leqno')}(2)`), /<span class="ts-leqno"/);
  assert.equal(notation(`${N('\u0001choice\u00017')}${N('{')}Heads${N('|')}${N('}')}.`), '<span class="ts-choice" data-on="7"><span class="ts-arm ts-arm-true">Heads</span><span class="ts-arm ts-arm-false"></span></span>.');
  assert.ok(!notation(`${M('begin')}a${M('limits')}${M('cell')}b${M('end')}`).includes('ts-limits'));
  const keyed = notation(withKeys('ab', [{ kind: 'key', key: 'tex', role: 'def', at: 0 }, { kind: 'key-use', key: 'tex', role: 'use', at: 1 }, { kind: 'label', key: 'fig:a', role: 'def', at: 2 }]));
  assert.deepEqual([...keyed.matchAll(/class="ts-key ([^"]*)" title="([^"]*)"/g)].map((m) => [m[1], m[2]]),
    [['ts-key-key ts-key-def', 'defines tex (key)'], ['ts-key-key-use ts-key-use', 'refers to tex (key-use)'], ['ts-key-label ts-key-def', 'defines fig:a (label)']]);
  assert.equal(keyTitle({ kind: 'entry', key: 'source', role: 'use' }), 'refers to source (entry)');
  assert.equal(keyTitle({ kind: 'choice', key: '7' }), 'choice 7', 'no role: no claim about the key');
  const filled = notation(`${M('fill 0.0pt plus 1.0fill')}Right`);
  assert.match(filled, /^<i class="ts-fill ts-fill-l" title="infinite glue in the line: 0.0pt plus 1.0fill" data-glue="0.0pt plus 1.0fill"><\/i>Right$/);
  assert.match(notation(`A${M('hskip 2.0pt plus 3.0pt')}B`), /^A<i class="ts-glue ts-glue-hskip" title="glue in the line: 2.0pt plus 3.0pt"[^>]*><\/i>B$/);
  assert.match(notation(`A${M('vskip 6.0pt plus 2.0pt')}B`), /<i class="ts-glue ts-glue-vskip" [^>]*style="--glue: 6pt"/);
  assert.match(notation(`A${M('vskip 0.0pt plus 1.0fil')}B`), /<i class="ts-glue ts-glue-vskip ts-inf" [^>]*style="--glue: 0pt"/);
  assert.match(notation(`${M('fill 0.0pt plus 1.0fil')}${M('parskip 0.0pt plus 1.0pt')}Mid${M('fill 0.0pt plus 1.0fil')}`), /^<span class="ts-fillrow">/);
  assert.match(notation(`${M('begin')}a${M('hskip 0.0pt plus 1.0pt')}${M('fill 0.0pt plus 1.0fil')}${M('end')}`), /ts-fill-r/);
  assert.equal(notation(`${M('begin')}a${M('mystery')}${M('cell')}b${M('end')}`).match(/<span/g).length, notation(`${M('begin')}a${M('cell')}b${M('end')}`).match(/<span/g).length);
  const quote = { env: 'quote', line: 2, end: 9 }, center = { env: 'center', line: 4, end: 6 };
  const rows = [
    { kind: 'paragraph', line: 1, detail: 'Before.' },
    { kind: 'paragraph', line: 3, detail: 'Outer.', envs: [quote], depth: 1 },
    { kind: 'paragraph', line: 5, detail: 'Inner.', envs: [quote, center], depth: 2 },
    { kind: 'paragraph', line: 10, detail: 'After.' },
  ];
  const marks = [...typesetView(rows).matchAll(/ts-env-(begin|end)[^]*?\\(?:begin|end)\{(\w+)\}|<p [^]*?<span class="ts-text">(\w+)/g)].map((m) => m[3] ?? `${m[1]} ${m[2]}`);
  assert.deepEqual(marks, ['Before', 'begin quote', 'Outer', 'begin center', 'Inner', 'end center', 'end quote', 'After']);
  const choice = (on) => `\uE000\u0001choice\u0001${on}\uE001\uE000{\uE001`, arm = '\uE000|\uE001', shut = '\uE000}\uE001';
  const meant = typesetView([{ kind: 'paragraph', line: 3, detail: 'is a', marked: `is ${choice(8)}${arm}not ${shut}a`, causes: [{ on: '8', test: '', parted: '`\\tleapy`', line: 3, mark: '{|not }', arms: ['', 'not '] }] }]);
  assert.ok(!meant.includes('ts-switch'), 'no chip');
  assert.match(meant, /<span class="ts-choice" data-on="8" title="`\\tleapy` is empty or “not ” here \(line 3\): SaTeX keeps both"><span class="ts-arm ts-arm-true"><\/span><span class="ts-arm ts-arm-false">not<\/span><\/span> a/);
  const may = typesetView([{ kind: 'paragraph', line: 3, detail: 'x', marked: `${choice(7)}x${arm}${shut}`, causes: [{ on: '7', test: '\\ifdraft', line: 3, mark: '{x|}' }] }]);
  assert.match(may, /title="the text when \\ifdraft is true, or when it is false/);
  const ref = typesetView([{ kind: 'paragraph', line: 3, detail: 'x', marked: 'x', causes: [{ on: '9', test: '', parted: '\\r@fig', line: 3, mark: '{|}' }] }]);
  assert.match(ref, /<span class="ts-switch ts-ref ts-switch-reference" data-on="9"/);
  const doc = ['\\documentclass{article}', '\\begin{document}', 'x', '\\begin{figure}[ht]', 'y\\label{f}', '\\end{figure}', '\\end{document}'];
  const fig = { env: 'figure', line: 4, end: 6 };
  const view = typesetView([{ kind: 'paragraph', line: 3, detail: 'x' }, { kind: 'paragraph', line: 5, detail: 'y', envs: [fig], depth: 1, outer: { env: 'figure', line: 4, labels: ['f'] } }], { lineOf: (n) => doc[n - 1] });
  assert.deepEqual([...view.matchAll(/\\(begin|end)\{(\w+)\}/g)].map((m) => m[0]), ['\\begin{document}', '\\begin{figure}', '\\end{figure}', '\\end{document}']);
  assert.match(view, /\\begin\{figure\}<\/span><code class="ts-block-place"[^>]*>\[ht\]<\/code><code class="ts-block-label"[^>]*>f<\/code>/);
});

test("a frame's card: nested covered label box and the title first", async () => {
  const { typesetView } = self.satexCards, M = (m) => `\uE000\u0003${m}\uE001`;
  const item = (line, hide) => ({ kind: 'paragraph', line: 13, detail: 'x item', marked: `${M('fill 0.0pt plus 1.0fil minus 1.0fil')}${M('box 0.00')}${hide ? M('hide') : ''}x${M('boxend')} item`, outer: { env: 'frame', line: 5, labels: [] }, origins: [{ at: 0, source: 'document', line: 7, col: 1 }] });
  const title = { kind: 'paragraph', line: 13, detail: 'Steps', marked: 'Steps', outer: { env: 'frame', line: 5, labels: [] }, origins: [{ at: 0, source: 'document', line: 5, col: 15 }] };
  const page = (n) => [{ ...item(0, n > 1), placed: 0 }, { ...title, placed: 5 }];
  const view = typesetView([...page(1), { kind: 'page', line: 13, detail: 'page 1' }, ...page(2), { kind: 'page', line: 13, detail: 'page 2' }]);
  assert.match(view, /<span class="ts-card-title">Steps<\/span>/);
  assert.ok(!/<p [^>]*data-plain="Steps"/.test(view), 'the title is the header only');
  assert.match(view, /<span class="ts-boxto"[^>]*><span class="ts-hidden"[^>]*>x<\/span><\/span><span class="ts-hidden"[^>]*> item<\/span>/);
});

test("the color band", async () => {
  const { colorBand } = self.satexViews;
  const c = (name, rgb, group) => ({ name, rgb, group });
  const band = colorBand([c('gray', [0.5, 0.5, 0.5], 'xcolor'), c('blue', [0, 0, 1], 'xcolor'), c('red', [1, 0, 0], 'xcolor'), c('darkred', [0.5, 0, 0], 'xcolor'),
    c('Sky', [0.4, 0.7, 1], 'dvipsnam'), c('brand', [0, 0.5, 0.5], 'document'), c('white', [1, 1, 1], 'xcolor')]);
  assert.deepEqual(band.map((g) => g.name), ['document', 'xcolor', 'dvipsnam']);
  assert.deepEqual(band[1].colors.map((d) => d.name), ['darkred', 'red', 'blue', 'gray', 'white'], 'a hue family dark to light, greys last');
});

test("a length field's text, coloured as the editor colours it", async () => {
  const { texTokens } = self.satexDialogs;
  assert.equal(texTokens('0.8\\linewidth'), '<span class="tok-num">0.8</span><span class="tok-cmd cs-tip" data-cs="\\linewidth">\\linewidth</span>');
  assert.equal(texTokens('5cm'), '<span class="tok-num">5</span>cm');
  assert.equal(texTokens('<\\a'), '&lt;<span class="tok-cmd cs-tip" data-cs="\\a">\\a</span>', 'text escaped');
});

test("the widgets' shared undo", async () => {
  let state = { a: 1 };
  const hist = self.satexDialogs.history(() => state, (s) => { state = s; });
  state = { a: 2 }; hist.settle();
  hist.hold(true); state = { a: 3 }; hist.settle(); state = { a: 4 }; hist.hold(false);
  assert.ok(hist.undo()); assert.deepEqual(state, { a: 2 }, 'the held gesture is one step');
  assert.ok(hist.redo()); assert.deepEqual(state, { a: 4 });
  hist.reset(); assert.deepEqual(state, { a: 1 });
  assert.ok(hist.undo()); assert.deepEqual(state, { a: 4 }, 'reset undoes');
  state = { a: 5 }; hist.settle();
  assert.equal(hist.redo(), false, 'a new change drops the redo steps');
});

test('history.rebase: the first draw is the opening state', async () => {
  let state = { a: 1 };
  const hist = self.satexDialogs.history(() => state, (s) => { state = s; });
  state = { a: 1, tw: 5 };
  assert.ok(hist.dirty, 'filled in after the baseline: dirty before the rebase');
  hist.rebase();
  assert.equal(hist.dirty, false, 'the first draw is the baseline');
  assert.equal(hist.undo(), false, 'no undo step for it');
  state = { a: 2, tw: 5 }; hist.settle();
  hist.rebase();
  assert.ok(hist.dirty && hist.changed, 'after an edit a rebase keeps the edit');
  hist.reset(); assert.deepEqual(state, { a: 1, tw: 5 }, 'reset goes back to the first draw');
});

test("The editor's TeX tokenizer (site.js `siteTex`)", async () => {
  document.documentElement.style ??= {};
  const cm = await import('../codemirror.js');
  self.siteCM = () => Promise.resolve(cm);
  const p = (await self.siteTex()).language.streamParser;
  const toks = (line) => {
    const st = p.startState(2), s = new cm.language.StringStream(line, 2, 2), out = [];
    while (!s.eol()) { const t = p.token(s, st); if (t) out.push(`${s.current()}:${t}`); s.start = s.pos; }
    return out;
  };
  assert.deepEqual(toks('1pt - 0.05pt + .5em'), ['1pt:number', '0.05pt:number', '.5em:number']);
  assert.deepEqual(toks('\\vskip -3.5pt plus 2fill minus 1truecm'), ['\\vskip:tag', '-3.5pt:number', '2fill:number', '1truecm:number']);
  assert.deepEqual(toks('{ \\dim_eval:n { \\l_tmpa_dim + 0.05pt } }').filter((t) => !t.endsWith(':bracket')), ['\\dim_eval:n:tag', '\\l_tmpa_dim:tag', '0.05pt:number']);
  assert.ok(toks('\\ExplSyntaxOn \\foo_x:').includes('\\foo_x::tag'));
  assert.deepEqual(toks('$\\alpha_i: x$').slice(0, 2), ['$:keyword', '\\alpha:tag']);
});

test('inline verbatim holds no comment and no math', async () => {
  loadSite();
  const cm = await import('../codemirror.js');
  self.siteCM = () => Promise.resolve(cm);
  const p = (await self.siteTex()).language.streamParser;
  const toks = (line) => {
    const st = p.startState(2), s = new cm.language.StringStream(line, 2, 2), out = [];
    while (!s.eol()) { const t = p.token(s, st); if (t) out.push(`${s.current()}:${t}`); s.start = s.pos; }
    return out;
  };
  const after = [' \\dots', '% end'].join(''), tail = ['\\dots:tag', '% end:comment'];
  for (const [src, body, open, close] of [['\\lstinline|\\section{x} 100% & $|', '\\section{x} 100% & $', '|', '|'], ['\\verb*+a%b$+', 'a%b$', '+', '+'],
    ['\\verb|%|', '%', '|', '|'], ['\\lstinline{50% $x}', '50% $x', '{', '}'], ['\\mintinline{tex}{100% $}', '100% $', '{', '}'], ['\\mintinline{tex}|a%|', 'a%', '|', '|']]) {
    const got = toks(src + after), name = /^\\[a-z]+\*?/.exec(src)[0], v = self.satexPdfEdit.verbatim(src)[0];
    assert.equal(got[0], `${name}:tag`);
    assert.deepEqual(got.slice(-5), [`${open}:bracket`, `${body}:string`, `${close}:bracket`, ...tail], src);
    assert.equal(src.slice(v.from, v.to), body, `pdfedit.ts reads ${src} alike`);
  }
  assert.ok(toks('\\lstinline[language=C]|a%|').includes('a%:string'), 'after options');
  assert.ok(toks('\\verb|a% b').at(-1) === '% b:comment');
  assert.ok(toks('\\verbose|a% b|').at(-1) === '% b|:comment');
  assert.deepEqual(toks('% \\verb|x|'), ['% \\verb|x|:comment']);
  assert.deepEqual(toks('\\\\verb|a% b|').at(-1), '% b|:comment', '`\\\\` then text');
  assert.deepEqual(self.satexPdfEdit.verbatim('\\\\verb|a|'), []);
  assert.equal(self.satexCards.tex('\\verb|<% $| % c'), '<span class="tok-cmd">\\verb</span><span class="tok-br">|</span><span class="tok-str">&lt;% $</span><span class="tok-br">|</span> <span class="tok-com">% c</span>');
  const html = execFileSync('python3', ['-c', 'import sys; sys.argv = ["build.py"]; import build; print(build.tex_html(r"\\lstinline|\\section{x} 100% & $| % c", 0), end="")'], { cwd: new URL('..', import.meta.url), env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }).toString();
  assert.match(html, /<span class="tok-str">\\section\{x\} 100% &amp; \$<\/span><span class="tok-br">\|<\/span> <span class="tok-com">% c<\/span>$/);
});

test('a listing and the film after it stand in one row, another film alone', () => {
  const page = '<pre class="tex">a</pre><p>text</p><pre class="tex">b</pre>\n<p><!-- generated -->\n<svg class="film">1</svg>\n</p><figure class="snip"><pre class="tex">c</pre></figure>\n<p><svg class="film"><g><svg>2</svg></g></svg></p><p><svg class="film">3</svg></p>';
  const code = 'import sys; sys.argv = ["build.py"]; import build; print(build.films_beside(sys.stdin.read()), end="")';
  const html = execFileSync('python3', ['-c', code], { input: page, cwd: new URL('..', import.meta.url), env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }).toString();
  assert.equal(html, '<pre class="tex">a</pre><p>text</p><div class="with-film"><pre class="tex">b</pre><svg class="film">1</svg></div><div class="with-film"><figure class="snip"><pre class="tex">c</pre></figure><svg class="film"><g><svg>2</svg></g></svg></div><p><svg class="film">3</svg></p>');
});

test('the title of a group in the docs opens its first page, and pages keep their own names', () => {
  const code = 'import sys, json; sys.argv = ["build.py"]; import build as b; t = b.pages(); print(json.dumps([b.sidebar(t), b.page_names(t)]))';
  const [sidebar, names] = JSON.parse(execFileSync('python3', ['-c', code], { cwd: new URL('..', import.meta.url), env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }));
  const groups = [...sidebar.matchAll(/^\*\*(.+)\*\*\n- \[[^\]]*\](\([^)]+\))/gm)];
  assert.ok(groups.length > 1);
  for (const [, title, first] of groups) assert.ok(title.endsWith(`]${first}`), title);
  assert.equal(names['wiki/how-satex-works.html'], 'How SaTeX works');
  assert.equal(names['guide.html'], 'Docs');
});

test('the tokenizer reads names by the run\'s letters', async () => {
  const cm = await import('../codemirror.js');
  self.siteCM = () => Promise.resolve(cm);
  const at = (line) => (line >= 3 ? '_:' : '') + (line >= 5 ? '@' : '');
  const p = (await self.siteTex()).withLetters((line) => at(line)).streamParser, st = p.startState(2);
  const toks = (line) => {
    const s = new cm.language.StringStream(line, 2, 2), out = [];
    while (!s.eol()) { const t = p.token(s, st); if (t) out.push(`${s.current()}:${t}`); s.start = s.pos; }
    return out;
  };
  assert.deepEqual(toks('\\make@x \\l_tmpa_tl'), ['\\make:tag', '\\l:tag'], 'line 1: `@` and `_` end the names');
  assert.ok(toks('\\begin{center}').includes('center:atom'), 'line 2: stex keeps its `\\begin` argument');
  assert.ok(toks('\\l_tmpa_tl \\c__fp_x:n').includes('\\c__fp_x:n:tag'), 'line 3: expl3 names whole');
  p.blankLine(st, 2);
  assert.deepEqual(toks('\\make@x \\@'), ['\\make@x:tag', '\\@:tag'], 'line 5: `@` a letter');
});

test('the tokenizer counts lines as the editor parses them', async () => {
  const cm = await import('../codemirror.js');
  self.siteCM = () => Promise.resolve(cm);
  const tex = await self.siteTex(), at = (line) => (line >= 5 ? '_:' : '');
  const doc = '\\documentclass{article}\n\\begin{document}\n\\l_tmpa_tl\n\n\\ExplSyntaxOn\n\\c__x \\tl_set:Nn\n';
  const st = cm.state.EditorState.create({ doc, extensions: [tex.withLetters((line) => at(line))] });
  const tree = cm.language.ensureSyntaxTree(st, doc.length, 1e9), out = [];
  cm.highlight.highlightTree(tree, tex.highlighter, (from, to, cls) => { if (cls.includes('tok-cmd')) out.push(doc.slice(from, to)); });
  assert.ok(out.includes('\\l') && out.includes('\\c__x') && out.includes('\\tl_set:Nn'), JSON.stringify(out));
});

test("numbers in coordinates and specs are whole tokens", async () => {
  const cm = await import('../codemirror.js');
  self.siteCM = () => Promise.resolve(cm);
  const p = (await self.siteTex()).language.streamParser;
  const nums = (line) => {
    const st = p.startState(2), s = new cm.language.StringStream(line, 2, 2), out = [];
    while (!s.eol()) { const t = p.token(s, st); if (t === 'number') out.push(s.current()); s.start = s.pos; }
    return out;
  };
  assert.deepEqual(nums('\\draw (2.75,0.0) -- (5.2,-1.5) -- (.5,1e3);'), ['2.75', '0.0', '5.2', '-1.5', '.5', '1e3']);
  assert.deepEqual(nums('\\node at (2.6,-0.6) {x};'), ['2.6', '-0.6']);
  assert.deepEqual(nums('\\definecolor{accent}{HTML}{0B3D91}'), [], 'a hex spec is a word');
  assert.deepEqual(nums('\\definecolor{soft}{rgb}{0.1,0.2,0.3}'), ['0.1', '0.2', '0.3']);
  assert.deepEqual(nums('version v2.0 and 2.6.3'), [], 'inside a word or a version');
  assert.deepEqual(nums('\\count3 by 400, $x^2$ and 1em'), ['3', '400', '2', '1em']);
});

test("the PDF follow rows hug the line's words", () => {
  const { followRows } = self.satexViews;
  const words = [[1, 72, 90, 100, 100, 'Hello,'], [1, 103, 90, 130, 100, 'world!'], [1, 300, 700, 305, 710, '1'], [1, 72, 110, 90, 120, 'Next']];
  const rows = [{ page: 1, l: 72, t: 90, r: 540, d: 100 }, { page: 1, l: 300, t: 700, r: 540, d: 710 }];
  const spelled = (w) => 'Hello, world!'.includes(w);
  assert.deepEqual(followRows(rows, words, spelled), [{ page: 1, l: 72, t: 90, r: 130, d: 100 }]);
  assert.deepEqual(followRows(rows, words, () => false).map((r) => [r.l, r.r]), [[72, 130], [300, 305]]);
  assert.deepEqual(followRows([{ page: 1, l: 0, t: 400, r: 10, d: 410 }], words, spelled), []);
  const pic = [[1, 72, 90, 100, 100, 'See'], [1, 103, 90, 130, 100, 'files.'], [1, 140, 88, 160, 100, 'TEX']];
  assert.deepEqual(followRows([{ page: 1, l: 72, t: 90, r: 160, d: 100 }, { page: 1, l: 100, t: 89, r: 130, d: 100 }], pic, (w) => 'See files.'.includes(w)), [{ page: 1, l: 72, t: 90, r: 130, d: 100 }]);
  const nodes = [[1, 375, 120, 392, 132, 'TEX'], [1, 394, 120, 410, 132, 'file'], [1, 440, 120, 480, 132, 'findings']];
  assert.deepEqual(followRows([{ page: 1, l: 375, t: 118, r: 480, d: 133 }], nodes, (w) => w === 'findings'), [{ page: 1, l: 440, t: 120, r: 480, d: 132 }]);
});

test("array's column injections", async () => {
  const T = self.satexDialogs.table;
  assert.equal(T.injected('>{\\bfseries}'), '\\bfseries');
  assert.equal(T.injected('>{$}>{\\mathbf{x}}'), '$\\mathbf{x}');
  assert.equal(T.injected(''), '');
});

test("the console's hover (cli.js)", async () => {
  load('./cli.js');
  const { at, card } = self.satexCli;
  const fix = { id: 'fix', long: 'fix', takes_value: false, help: 'Apply the safe fixes' };
  const format = { id: 'format', long: 'format', takes_value: true, possible_values: ['text', 'json'], defaults: ['text'], help: 'Output format' };
  const tree = { queries: ['labels'], command: { name: 'satex', args: [format], subcommands: [
    { name: 'lint', about: 'Lints the document', args: [fix, format], subcommands: [] },
    { name: 'query', about: 'Asks the run', args: [format], subcommands: [] },
    { name: 'cache', about: 'The caches', args: [], subcommands: [{ name: 'build', about: 'Builds the caches', args: [], subcommands: [] }] },
    { name: 'build', about: 'Builds the document', args: [], subcommands: [] },
    { name: 'fix', about: 'own', args: [], subcommands: [], local: true }] } };
  const line = '$ satex lint --fix --format json';
  const on = (word, off = 1) => at(tree, line, line.indexOf(word) + off);
  assert.equal(on('lint').kind, 'command');
  assert.match(card(on('lint')), /satex lint.*Lints the document/);
  assert.equal(on('--fix').arg, fix);
  assert.match(card(on('--fix')), /--fix.*flag.*Apply the safe fixes/);
  assert.deepEqual([on('json').kind, on('json').arg], ['value', format]);
  assert.match(card(on('--format')), /one of <code>text<\/code> <code>json<\/code> · default <code>text<\/code>/);
  assert.equal(at(tree, 'satex query labels', 13).kind, 'query');
  assert.equal(at(tree, 'satex lint --nope', 12), null);
  assert.match(card(at(tree, 'satex cache build', 13)), /<b>satex cache build<\/b>.*Builds the caches/);
  assert.doesNotMatch(card(at(tree, 'satex fix', 7)), /<a /);
});

test('sketchSvg: the view holds every text, the run\'s box smaller', async () => {
  const { svg: sketchSvg, bounds: sketchBounds } = self.satexSketch;
  assert.deepEqual(sketchBounds([0, 0, 10, 10], [[-5, 2, 3, 4], [8, -1, 20, 5]], 1), [-6, -2, 27, 12]);
  assert.deepEqual(sketchBounds([0, 0, 10, 10], [[2, 2, 3, 3]], 1), [0, 0, 10, 10], 'inside: the box stays');
  const pic = { box: [0, -4, 80, 8], paths: [], texts: [{ x: 0, y: 0, text: 'Henlo' }, { x: 80, y: 0, text: 'Walter' }] };
  const svg = sketchSvg(pic), [, tx] = /translate\((-?[\d.]+) /.exec(svg.slice(svg.indexOf('scale(')));
  const vb = +/width="(\d+)"/.exec(svg)[1], sc = +/scale\(([\d.]+)\)/.exec(svg)[1], pad = +/translate\(([\d.]+) /.exec(svg)[1];
  const at = (x) => pad + (x + +tx) * sc;
  // each text's estimated half width (.3 em per character at the sketch's size) stays inside the view
  const size = +/font-size="([\d.]+)"/.exec(svg)[1];
  assert.ok(at(0 - 5 * size * 0.3) >= 0, `Henlo's left end inside: ${svg}`);
  assert.ok(at(80 + 6 * size * 0.3) <= vb, `Walter's right end inside: ${svg}`);
});

test('sketchSvg: a fixed scale for the PDF', async () => {
  const { svg: sketchSvg } = self.satexSketch;
  const pic = { box: [-13, -7, 103, 28], approximate: true, paths: [{ d: 'M -13 7 L 13 7 L 13 -7 L -13 -7 Z', stroke: true, width: 0.4 }], texts: [{ base: true, x: -10, y: 3.5, text: 'data' }] };
  const svg = sketchSvg(pic, 1), num = (a) => +new RegExp(`${a}="(-?[\\d.]+)"`).exec(svg)[1];
  assert.match(svg, /class="ts-sketch approximate"/, 'approximate where the run did not know a number');
  assert.match(svg, /translate\(0 0\) scale\(1\)/, 'no padding, pt as they are');
  assert.ok(num('data-x') <= -13 && num('data-y') <= -7, 'the origin holds the run\'s box');
  assert.equal(num('width'), +num('data-w').toFixed(2), 'as wide as the drawn area');
});
test('sketchSvg: a turned node\'s text turns with its frame', async () => {
  const { svg: sketchSvg } = self.satexSketch;
  const frame = 'M 0 -20 L 12 -20 L 12 20 L 0 20 Z', pic = (turn) => ({ box: [-5, -25, 30, 50], paths: [{ d: frame, stroke: true, width: 0.4 }], texts: [{ text: 'TeX file', x: 6, y: 0, ...(turn ? { matrix: [0, 1, -1, 0] } : {}) }] });
  const turned = sketchSvg(pic(90)), flat = sketchSvg(pic(0));
  assert.match(turned, /<text data-k="0"[^>]*transform="matrix\(0 -1 1 0 6 6\)"/, turned);
  assert.ok(!/textLength/.test(turned), 'along the 40pt height the text fits unsqueezed');
  const based = sketchSvg({ box: [0, -4, 40, 8], paths: [], texts: [{ base: true, text: 'TeX file', x: 6, y: -2, matrix: [0, 1, -1, 0] }] });
  assert.match(based, /<text class="ts-base"[^>]*transform="matrix\(0 -1 1 0 8 4\)"/, based);
  assert.ok(/textLength/.test(flat) && !/transform="matrix/.test(flat.replace(/<g transform[^>]*>/, '')), 'upright, it is squeezed into the 12pt width');
});
test('the Typeset view turns and scales posed text', () => {
  const { notation, withKeys } = self.satexCards, html = (marks) => notation(withKeys('a up Big', [], [], marks));
  const out = html([{ at: 2, mark: 'pose 0 1 -1 0 2' }, { at: 4, mark: 'poseend' }, { at: 5, mark: 'pose 2 0 0 2 3' }, { at: 8, mark: 'poseend' }]);
  assert.match(out, /a <span class="ts-pose" style="transform: matrix\(0, -1, 1, 0, 0, 0\); margin: -0.16em -0.84em 0em 1em">up<\/span> <span class="ts-pose" style="font-size: 2em">Big<\/span>/, out);
  assert.ok(!/ts-pose/.test(html([{ at: 4, mark: 'poseend' }])));
});
test('sketchSvg: a text stays inside its turned frame', () => {
  const svg = (t) => self.satexSketch.svg({ box: [0, -50, 100, 60], paths: [{ d, stroke: true, width: 0.4 }], texts: [t] });
  const d = 'M 10 0 L 10 -60 L -10 -60 L -10 0 Z', t = { base: true, x: 3, y: -5, matrix: [0, 1, -1, 0], text: 'Turned label' };
  assert.equal(+/textLength="([\d.]+)"/.exec(svg(t))[1], 50, svg(t));
  assert.ok(!/textLength/.test(svg({ ...t, text: 'Turn' })), 'a short one as it is');
});
test('sketchSvg: clips, dashes and opacity', () => {
  const clip = [{ d: 'M 0 0 L 9 9 Z', evenodd: false }], inner = [...clip, { d: 'M 1 1 L 5 5 Z', evenodd: true }], p = { d: 'M 0 0 L 9 0', stroke: true, width: 1 };
  const pic = { box: [0, 0, 9, 9], texts: [], paths: [{ ...p, clips: clip }, { ...p, clips: clip, dash: [3, 2], strokeOpacity: 0.5 }, { ...p, clips: inner }] };
  const one = self.satexSketch.svg(pic), two = self.satexSketch.svg(pic), ids = (svg) => [...svg.matchAll(/<clipPath id="([^"]+)"/g)].map((m) => m[1]);
  assert.equal(ids(one).length, 2, one);
  assert.ok(new RegExp(`<clipPath id="${ids(one)[1]}" clip-path="url\\(#${ids(one)[0]}\\)"><path [^>]*clip-rule="evenodd"`).test(one), one);
  assert.ok(!ids(two).some((i) => ids(one).includes(i)), 'ids of their own');
  assert.match(one, /stroke-dasharray="3 2"[^>]*stroke-opacity="0\.5"/);
});
test('sketchSvg: an unframed node text stays clear of the edge beside it', async () => {
  const { svg: sketchSvg } = self.satexSketch;
  const svg = sketchSvg({ box: [-20, -6, 110, 12], paths: [{ d: 'M 18.5 0 L 58 0', fill: false, stroke: true, width: 0.4 }],
    texts: [{ text: 'TEX file', x: 0, y: 0 }, { text: 'findings', x: 80, y: 0 }] });
  const [, len] = /<text data-k="0"[^>]*textLength="([\d.]+)"/.exec(svg) ?? [];
  assert.ok(len && +len / 2 <= 18.5, `squeezed to end before the edge (half width ${len / 2})`);
  const base = sketchSvg({ box: [0, -8, 110, 12], paths: [{ d: 'M 40 -3 L 70 -3', fill: false, stroke: true, width: 0.4 }], texts: [{ base: true, text: 'TEX file', x: 0, y: 0 }] });
  const [, bl] = /<text class="ts-base"[^>]*textLength="([\d.]+)"/.exec(base) ?? [];
  assert.ok(bl && +bl <= 40, `base text squeezed before the edge (${bl})`);
  assert.doesNotMatch(sketchSvg({ box: [0, 0, 40, 10], paths: [{ d: 'M 0 30 L 40 30', fill: false, stroke: true, width: 0.4 }], texts: [{ text: 'TEX file', x: 20, y: 0 }] }), /textLength/);
});

test('sketchSvg: an arrow tip is solid, a node frame tinted, rectangles and circles', async () => {
  const { svg: sketchSvg } = self.satexSketch;
  const kite = { box: [-12.64, -3.53, 89.25, 7], paths: [
    { d: 'M 16.11 -0.00 L 67.35 -0.00', fill: false, stroke: true, width: 0.4 },
    { d: 'M 72.18 -0.00 L 68.56 -1.21 L 67.35 -0.00 L 68.56 1.21 Z', fill: true, stroke: true, width: 0.4 }],
  texts: [{ base: true, text: 'Henlo', x: -12.64, y: 3.47 }, { base: true, text: 'Walter', x: 76.61, y: 3.47 }] };
  const svg = sketchSvg(kite), tags = [...svg.matchAll(/<path [^>]*>/g)].map((m) => m[0]);
  assert.doesNotMatch(tags[1], /ts-shape/, 'the tip is solid');
  assert.equal((svg.match(/<text class="ts-base"/g) ?? []).length, 2, 'texts put by their box start at their point (style.css: no centring)');
  assert.match(tags[1], /fill="currentColor"/);
  const [a, b] = /M ([\d.-]+) [\d.-]+ L ([\d.-]+)/.exec(tags[0]).slice(1).map(Number);
  assert.ok(a > -12.64 + 25 && b < 76.61, 'the line starts past Henlo and ends before Walter');
  const rect = { d: 'M -10 -5 L 10 -5 L 10 5 L -10 5 Z', fill: true, stroke: true, width: 0.4 };
  const circle = { d: 'M 50 -8 C 54.4 -8 58 -4.4 58 0 C 58 4.4 54.4 8 50 8 C 45.6 8 42 4.4 42 0 C 42 -4.4 45.6 -8 50 -8 Z', fill: true, stroke: true, width: 0.4 };
  const nodes = sketchSvg({ box: [-10, -8, 68, 16], paths: [rect, circle, { d: 'M 10 0 L 42 0', fill: false, stroke: true, width: 0.4 }], texts: [{ text: 'A', x: 0, y: 0 }, { text: 'B', x: 50, y: 0 }] });
  assert.equal((nodes.match(/class="ts-shape"/g) ?? []).length, 2, 'both frames tinted');
});

test('landing claims: each effect finds its word', () => {
  loadSite();
  const html = readFileSync(new URL('../home.html', import.meta.url), 'utf8');
  const claims = new Map([...html.matchAll(/data-effect="(\w+)">([^]*?)(?=<span data-knows|<\/span><\/p>)/g)].map((m) => [m[1], m[2].replace(/Tik(?=Z|$)/g, 'Ti<i class="tk">k</i>')]));  // site.ts `tikz` runs first
  let checked = 0;
  for (const [name, wraps] of Object.entries(self.satexClaimWraps)) {
    assert.ok(claims.has(name), `no claim with effect ${name}`);
    for (const [re] of wraps) {
      assert.match(claims.get(name), re, `claim ${name} has no match for ${re}`);
      checked++;
    }
  }
  assert.ok(checked >= 6, `only ${checked} effect patterns read`);
});

test("usage with defaults", () => {
  const names = (t) => [...self.satexCards.usage(t).html.matchAll(/arg-(\w+)"[^>]*>&#x27E8;(\w+)/g)].map((m) => `${m[1]} ${m[2]}`).join(', ');
  assert.equal(names('\\y[0]{2}{3}'), 'opt arg1, mand arg2, mand arg3');
  assert.equal(names('\\x[foo]{2}'), 'opt arg1, mand arg2');
  assert.equal(names('\\newcommand*?⟨cs⟩[0][2]{3}'), 'slot cs, opt arg1, opt arg2, mand arg3');
  assert.equal(names('\\newtheorem{1}[2]{3}'), 'mand arg1, opt arg2, mand arg3');
  assert.equal(names('\\greet{⟨text⟩}'), 'mand text', 'a named argument has its bracket\'s kind');
  assert.equal(names('\\t⟨arg1⟩{2}{3}'), 'slot arg1, mand arg2, mand arg3', 'text up to a brace');
  assert.equal(names('\\a[b]'), '', 'text in brackets alone is no argument');
});

test('escaped text and code of any fence hold no markup', () => {
  const { inline, markdown } = self.satexCards;
  const link = '[x](command:satex.applyEdit?%5B%5D)';
  assert.match(markdown(link), /cmd-edit/);
  assert.doesNotMatch(inline(link), /cmd-edit/, 'a finding\'s message quotes the document');
  assert.equal(inline(String.raw`\[x\](command:satex.applyEdit?%5B%5D) \<img> \foo`, true), '[x](command:satex.applyEdit?%5B%5D) &lt;img&gt; \\foo');
  for (const code of ['`` a`' + link + ' ``', '```` `` ' + link + ' ````']) assert.doesNotMatch(inline(code, true), /cmd-edit/);
  assert.doesNotMatch(markdown('````tex\n```\n' + link + '\n````\n'), /cmd-edit/);
  assert.match(markdown('```tex\n\\foo\n```\n\nafter'), /<pre><code>\\foo\n<\/code><\/pre><p>after<\/p>/);
});

test("glue before a row's first vertical glue belongs to the line above", async () => {
  const { notation } = self.satexCards, M = (m) => `\uE000\u0003${m}\uE001`;
  const row = (...marks) => notation(marks.map(M).join('') + 'item');
  assert.ok(!/ts-fill|ts-leaders|ts-boxto/.test(row('fill 0.0pt plus 1.0fil', 'leaders', 'box 307.29', 'boxend', 'vskip 3.0pt')), 'the line above is left out');
  assert.match(row('fill 0.0pt plus 1.0fil', 'vskip 3.0pt', 'fill 0.0pt plus 1.0fil'), /^<i class="ts-glue ts-glue-vskip[^]*<i class="ts-fill ts-fill-l"/, 'glue after it stays');
  assert.match(row('box 5.0', 'vskip 3.0pt'), /ts-boxto/, 'an unclosed box is kept');
  assert.match(row('fill 0.0pt plus 1.0fil'), /ts-fill/, 'no vertical glue: nothing is the line above');
});

test('list selection: the last request wins, a throwing leave check keeps the list usable', async () => {
  const { selection } = self.satexViews;
  const waits = [], go = selection(() => new Promise((r) => waits.push(r)));
  const a = go(), b = go();
  waits[1](true); waits[0](true);
  assert.deepEqual([await a, await b], [false, true], 'the older request is dropped even though its check ended last');
  const no = selection(() => false);
  assert.equal(await no(), false, 'a refusal keeps the selection');
  const bad = selection(() => { throw new Error('x'); }), err = console.error; console.error = () => {};
  try { assert.equal(await bad(), false); } finally { console.error = err; }
  assert.equal(await selection()(), true, 'no check: always');
});

test('a failed lazy load is retried, a successful one kept', async () => {
  const { retried } = self.satexCards;
  let calls = 0, up = false;
  const load = retried(() => { calls++; return up ? Promise.resolve({ a: 1 }) : Promise.reject(new Error('net')); }, {});
  assert.deepEqual(await load(), {}, 'a failure answers the empty value');
  up = true;
  assert.deepEqual(await load(), { a: 1 }, 'the next call tries again');
  await load();
  assert.equal(calls, 2, 'the loaded value is kept');
});

test('Christmas season boundaries', () => {
  const on = (y, m, d, h = 12) => self.siteChristmas(new Date(y, m - 1, d, h));
  assert.equal(on(2026, 11, 30, 23), false);
  assert.equal(on(2026, 12, 1, 0), true);
  assert.equal(on(2026, 12, 31, 23), true);
  assert.equal(on(2027, 1, 1, 0), true);
  assert.equal(on(2027, 1, 6, 23), true);
  assert.equal(on(2027, 1, 7, 0), false);
  assert.equal(on(2027, 6, 15), false);
});

test('no site script imports another', () => {
  const site = SITE;
  const own = readdirSync(site).filter((n) => /\.(js|ts)$/.test(n) && !n.endsWith('.d.ts'));
  assert.deepEqual(own.filter((n) => /^import (?!type )[^\n]*['"]\.\//m.test(readFileSync(new URL(n, site), 'utf8'))), []);
});

test('no text of a document becomes an attribute', () => {
  const { inline, markdown } = self.satexCards;
  const args = encodeURIComponent(JSON.stringify([{ position: `' onfocus=x autofocus "` }])).replace(/'/g, '%27');
  const link = `[t](command:satex.openDialog?${args})`, tags = (html) => html.match(/<[^>]*>/g) ?? [];
  const names = (tag) => [...tag.matchAll(/([\w-]+)="[^"]*"/g)].map((m) => m[1]);
  assert.match(markdown(link), /class="sd-open"/, 'satex\'s own link still opens');
  assert.equal(inline(link), `[t](command:satex.openDialog?${args})`, 'a message\'s is text');
  const texts = [link, `[a](https://x/'onfocus=x*(b)) c)*`, '![`a` "](data:image/svg+xml;x`\'"`)', '[a](https://x/`b"c`)', '**[a](https://x/**b)', '<b onclick=x>', `\\' "`];
  for (const text of texts) for (const html of [inline(text), inline(text, true), markdown(text)]) for (const tag of tags(html)) {
    assert.equal(tag.replace(/ [\w-]+="[^"]*"/g, ''), tag.match(/^<\/?\w+/)[0] + '>', `${text}: ${tag}`);
    assert.ok(names(tag).every((n) => !n.startsWith('on')), tag);
  }
  assert.equal(self.satexEsc(`<a b='c' d="e">&`), '&lt;a b=&#39;c&#39; d=&quot;e&quot;&gt;&amp;');
});

test('every script escapes by the one function', async () => {
  const { readdirSync, readFileSync } = await import('node:fs');
  const site = new URL('../', import.meta.url);
  const copies = readdirSync(site).filter((f) => /\.(ts|js)$/.test(f) && f !== 'escape.ts' && /'&lt;'/.test(readFileSync(new URL(f, site), 'utf8')));
  assert.deepEqual(copies, []);
});

const python = (script) => execFileSync('python3', ['-c', `import sys; sys.argv = ["build.py"]; from build import *; ${script}`], { cwd: SITE, env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' } }).toString().trim();

test('build: a home folder stops the site', () => {
  const found = (text) => python(`print(bool(HOME_FOLDER.search(${JSON.stringify(text)})))`) === 'True';
  for (const text of ['"/home/ada/work/a.tex"', 'at /Users/ada/a', 'C:\\\\Users\\\\ada\\\\a', 'file:///home/ada/a']) assert.ok(found(text), text);
  for (const text of ['/home/web_user/project_dir', 'https://www.guitex.org/home/en/forum', 'mkdir("/home")']) assert.ok(!found(text), text);
  assert.equal(python(`import pathlib, tempfile
out = pathlib.Path(tempfile.mkdtemp())
(out / "a.html").write_text("/home/ada/a")
try: check_published(out)
except sem.Missing as e: print(e)`), 'a.html names /home/ada/');
});

test('build: every path of a record is the playground\'s', () => {
  const record = '[{"path": "/w/x/p.tex", "chain": [{"path": "/d/tex/latex.ltx"}]}]';
  assert.equal(python(`import json, pathlib; print(json.dumps(playground_paths(json.loads('${record}'), pathlib.Path("/d"))))`),
    '[{"path": "p.tex", "chain": [{"path": "/texmf.bundle/tex/latex.ltx"}]}]');
});

test('build: page names and search text', () => {
  assert.equal(python('n = page_names(pages()); print(n["wiki/formal-semantics.html"], "/", n["wiki/lsp.html"], "/", n["guide.html"])'),
    'The Lean model / In your editor / Docs');
  assert.equal(python('print(search_sections("a.html", "A", "<table><tr><td>a bug</td></tr><tr><td>a name</td></tr></table>")[0][3])'),
    'a bug ; a name ;');
});

const fakeTab = (list, selected) => {
  const tab = { selected, tabIndex: 0, offsetParent: list, getAttribute: (a) => a === 'aria-selected' ? String(tab.selected) : `panel-${list.tabs.indexOf(tab)}`,
    setAttribute: (a, v) => { if (a === 'aria-selected') tab.selected = v === 'true'; }, closest: () => tab, focus: () => { list.focused = tab; },
    click: () => { for (const t of list.tabs) t.selected = t === tab; } };
  return tab;
};

test('tablist: one tab stop, arrows, Home and End', () => {
  loadSite();
  globalThis.MutationObserver ??= class { observe() {} };
  const list = { tabs: [], querySelectorAll: () => list.tabs, addEventListener: (_, f) => { list.key = f; } };
  list.tabs.push(fakeTab(list, false), fakeTab(list, true), fakeTab(list, false));
  self.satexTablist(list);
  assert.deepEqual(list.tabs.map((t) => t.tabIndex), [-1, 0, -1]);
  const press = (key, from) => list.key({ key, target: list.tabs[from], preventDefault() {} });
  for (const [key, from, to] of [['ArrowRight', 1, 2], ['ArrowRight', 2, 0], ['ArrowLeft', 0, 2], ['Home', 2, 0], ['End', 0, 2]]) {
    press(key, from);
    assert.equal(list.tabs.indexOf(list.focused), to, `${key} on ${from}`);
    assert.ok(list.tabs[to].selected, key);
  }
});

test('tabs: the chosen panel alone shows, none without a choice', () => {
  loadSite();
  const list = { tabs: [] }, panels = [{}, {}];
  list.tabs.push(fakeTab(list, true), fakeTab(list, false));
  const was = globalThis.document;
  globalThis.document = { ...was, getElementById: (id) => panels[id.split('-')[1]] };
  try {
    self.satexShowTab(list.tabs, list.tabs[1]);
    assert.deepEqual([panels.map((p) => p.hidden), list.tabs.map((t) => t.selected)], [[true, false], [false, true]]);
    self.satexShowTab(list.tabs, undefined);
    assert.deepEqual([panels.map((p) => p.hidden), list.tabs.map((t) => t.selected)], [[true, true], [false, false]]);
  } finally { globalThis.document = was; }
});

test('sideways: the sides that hold more', () => {
  loadSite();
  const sides = (left) => self.satexMoreSides(left, 700, 300);
  assert.deepEqual([sides(0), sides(200), sides(400), self.satexMoreSides(0, 300, 300)], ['right', 'left right', 'left', '']);
});

test('build: a commit link stays with the word before it', () => {
  const entry = '<li>later passes\n<a href="u/commit/e4e5b51">e</a></li><li><a href="u/commit/0000000">0</a></li>';
  assert.equal(python(`print(bind_commit_links(${JSON.stringify(entry)}).replace(chr(160), "~"))`),
    '<li>later passes~<a href="u/commit/e4e5b51">e</a></li><li><a href="u/commit/0000000">0</a></li>');
});

test('a finding offers fix, both ignores and its rule', () => {
  const d = { code: 'x', fixes: [{ title: 'delete it', safety: 'unsafe' }, { title: 'cite it', safety: 'safe' }],
    ignores: [{ title: 'Ignore x here', edit: {} }, { title: 'Ignore rule x in this project', command: {} }] };
  const labels = (editable) => self.satexCards.findingActions(d, editable).map((a) => a.label);
  assert.deepEqual(labels(true), ['Fix (unsafe)', 'Other fix (safe)', 'Ignore here', 'Ignore in project', 'Explain rule']);
  assert.deepEqual(labels(false), ['Explain rule']);
});

test('every finding takes the ignores of its rule and line', () => {
  const at = (line, rule) => ({ code: rule, range: { start: { line } } });
  const here = { title: 'here', diagnostics: [at(1, 'x')] }, project = { title: 'project', command: {}, diagnostics: [at(1, 'x')] };
  const titles = (d) => self.satexCards.ignoresOf([project, here], d).map((a) => a.title);
  assert.deepEqual(titles(at(1, 'x')), ['here', 'project']);
  assert.deepEqual(titles(at(7, 'x')), ['project']);
  assert.deepEqual(titles(at(1, 'y')), []);
});

test('record-demo: a home folder or another version leaves the recording', () => {
  const root = new URL('../../', SITE), gif = () => readFileSync(new URL('doc/demo.gif', root));
  const bin = mkdtempSync(join(tmpdir(), 'demo-'));
  writeFileSync(join(bin, 'vhs'), '#!/bin/sh\nmkdir -p doc && printf "%s\\n" "$SCREEN" > doc/demo.txt\n', { mode: 0o755 });
  const before = gif();
  for (const [screen, said] of [['/home/ada/satex.yaml', /names a home folder/], ['satex 0.1.0 (x)', /does not show satex/]]) {
    const run = spawnSync('sh', ['scripts/record-demo.sh', '/bin/true'], { cwd: root, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, SATEX_DEMO: join(bin, 'demo'), SCREEN: screen } });
    assert.notEqual(run.status, 0, screen);
    assert.match(run.stderr.toString(), said);
  }
  assert.deepEqual(gif(), before);
});
