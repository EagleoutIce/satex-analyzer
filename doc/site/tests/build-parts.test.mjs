import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { test } from './harness.mjs';

const SRC = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
const cut = (from) => {
  const a = SRC.indexOf(from), b = SRC.indexOf('\n  }\n', a);
  assert.ok(a >= 0 && b > a, `playground.js has no \`${from}\` closed at the function's indent`);
  return SRC.slice(a, b + 4);
};

function rig() {
  const posted = [], self = { postMessage: (m) => posted.push(structuredClone(m)) };
  let files = {};
  const fetch = async (url, o) => o?.method ? Response.json({ base: '', synctex: 's', words: 'w' }) : new Response(files[url.split('/').pop()]);
  new Function('self', 'fetch', `(${cut('function compileWorkerMain() {')})()`)(self, fetch);
  const page = new Function(`let pdf = null; const pdfParts = new Map(), pdfBody = { querySelector: () => null }, pdfSettle = () => {};
    let told = 0;
    const pdfWordsTold = () => { told++; };
    ${cut('let pdfSheets = ')}
    return (m, shown) => { if (m.part) pdfPart(m); else if (!m.parts) pdf = m; else { pdf = { ...m }; if (shown) pdfParts.set(m.parts, { built: pdf }); } return { pdf, told }; };`)();
  return async (synctex, words, shown = true) => {
    posted.length = 0;
    files = { s: gzipSync(synctex), w: words };
    await self.onmessage({ data: { url: 'http://x', request: {}, timeout: 10000 } });
    let pdf, told = 0;
    for (const m of posted) ({ pdf, told } = page(m, shown));
    assert.equal(pdf.error, undefined);
    return { boxes: pdf.boxes, words: pdf.wordList, told, whole: posted.filter((m) => m.part === 'done').length, sent: posted.flatMap((m) => m.pages ?? []).length };
  };
}
const book = (n, m, edit = () => [1, 'w'], dir = 'a') => {
  let s = `SyncTeX Version:1\nInput:1:/tmp/${dir}/./main.tex\nInput:2:/usr/x.sty\nUnit:1\nContent:\n`, w = '', at = 100;
  for (let p = 1; p <= n; p++) {
    const [line, word] = edit(p);
    s += `!${at += 7 + String(word).length}\n{${p}\n` + Array.from({ length: m }, (_, i) => `x1,${line}:${i * 65781},${p * 65781}\nh2,9:1,1:1,1,1\n`).join('') + `}${p}\n`;
    w += `<page width="1">\n` + Array.from({ length: m }, (_, i) => `<word xMin="${i}" yMin="1" xMax="2" yMax="3">${word}&amp;</word>\n`).join('') + '</page>\n';
  }
  return [`${s}!${at}\nPostamble:\nCount:${at}\n`, w];
};

test('build parts: only the changed pages come, the lists stay whole', async () => {
  const build = rig(), n = 30, m = 400;
  const steps = [
    ['first', book(n, m), true, 2 * n],
    ['nothing changed', book(n, m), true, 0],
    ['one page, every later offset moved', book(n, m, (p) => p === 3 ? [1, 'longer'] : [1, 'w']), true, 1],
    ['a build the pane did not show', book(n, m, (p) => p === 5 ? [7, 'w'] : [1, 'w']), false, 2],
    ['after it', book(n, m, (p) => p > 28 ? [2, 'v'] : [1, 'w']), true, null],
    ['fewer pages', book(n - 4, m), true, null],
    ['more pages', book(n + 3, m), true, null],
    ['a short document between', book(1, 3), true, 0],
    ['the book again', book(n, m, (p) => [p, p]), true, null],
    ['another folder', book(n, m, (p) => [p, p], 'b'), true, 0],
  ];
  for (const [what, [s, w], shown, sent] of steps) {
    const got = await build(s, w, shown);
    if (sent !== null) assert.equal(got.sent, sent, `${what}: pages sent`);
    if (!shown) continue;
    const fresh = await rig()(s, w);
    assert.ok(fresh.boxes.length > 0 && fresh.words.length > 0, what);
    assert.equal(fresh.told, fresh.whole, `${what}: a click that waits for the words is told once they are there`);
    assert.deepEqual(got.boxes, fresh.boxes, `${what}: records`);
    assert.deepEqual(got.words, fresh.words, `${what}: words`);
  }
});
