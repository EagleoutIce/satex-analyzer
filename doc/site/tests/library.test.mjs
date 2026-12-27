// The Library dialog (playground.js libraryLoadRun, libTake).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from './harness.mjs';

const SRC = readFileSync(new URL('../playground.js', import.meta.url), 'utf8');
/** The functions of playground.js that start with `from`, to the first brace closed at the function's indent. */
const cut = (from) => { const a = SRC.indexOf(from); return SRC.slice(a, SRC.indexOf('\n  }\n', a) + 5); };

// Pins: the dialog stayed empty for 10 s, until names, descriptions and manuals had all arrived.
test('the library lists the names before their descriptions arrive', async () => {
  const run = new Function('namesInForce', `
    let libFor = '', libNames = [], libUses, analyzedVersion = 1;
    const state = { file: 'a.tex', files: [], texts: {} }, libInternal = { checked: false }, libSig = new Map(), libFresh = new Set();
    const minedDocs = async () => [], data = () => false, shown = [];
    const libraryShow = () => shown.push(libNames.map((r) => r.does ?? r.name));
    ${cut('async function libraryLoadRun')}${cut('function libTake')}
    return libraryLoadRun().then(() => shown);`);
  const shown = await run(async (all, lean) => [lean ? { name: '\\a' } : { name: '\\a', does: 'sets a' }]);
  assert.deepEqual(shown, [[], ['\\a'], ['sets a']]);
});
