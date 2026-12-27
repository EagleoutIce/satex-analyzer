// Whether the built wasm analyzes at all, in seconds and without a browser: the worker's own engine (worker.ts) under
// node, the site's wasm and kernel bundle, one small document. A 32-bit fault in src/ passes every native test and
// stops the analyzer on every document here.
//   node doc/site/e2e/smoke.mjs target/site        # exit 1 when the analyzer stops or misses the finding
import { readdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import vm from 'node:vm';
import { load, loadModule } from '../load.mjs';

// Milliseconds this thread has worked: the clock also counts the machine's other jobs, the whole process V8's compile threads.
const worked = () => { if (!process.threadCpuUsage) return performance.now(); const { user, system } = process.threadCpuUsage(); return (user + system) / 1000; };
const site = process.argv[2] ?? 'target/site', t0 = worked();
const read = (name) => readFileSync(join(site, name));
const end = (why, lines = []) => {
  console.log(`${why ? 'FAIL' : 'ok  '} wasm smoke ${((worked() - t0) / 1000).toFixed(1)} s${why ? `: ${why}` : ''}${lines.map((l) => `\n    ${String(l).slice(0, 300)}`).join('')}`);
  process.exit(why ? 1 : 0);
};
const example = (name) => readFileSync(new URL(`../examples/${name}`, import.meta.url));
const examples = readdirSync(new URL('../examples/', import.meta.url)).filter((n) => n.endsWith('.tex')).sort();
const enc = (text) => new TextEncoder().encode(text);
const tail = (run) => run.lines.map((l) => l[1]).filter((l) => l.trim()).slice(-8);
const seconds = (since) => (worked() - since) / 1000;
// the lint's JSON records, from the engine's stdout lines
const findings = (run) => { try { const rows = JSON.parse(run.lines.filter((l) => l[0] === 'out').map((l) => l[1]).join('\n')); return Array.isArray(rows) ? rows : []; } catch { return []; } };
const crashed = (run) => run.status === 'aborted' || run.status === 101;
try {
  const manifest = JSON.parse(/<script[^>]*\bid="?satex-play\b[^>]*>([^]*?)<\/script>/.exec(read('play/index.html'))[1]);
  const glue = join(site, manifest.js), kernel = manifest.kernels[0];
  globalThis.require = createRequire(import.meta.url); globalThis.__filename = glue; globalThis.__dirname = join(site, 'play');
  vm.runInThisContext(`${readFileSync(glue, 'utf8')}\nglobalThis.createSatex = createSatex;`, { filename: glue });
  const engine = loadModule('./worker.js')(globalThis.createSatex);
  await engine.init('', manifest, { wasm: new Uint8Array(read(manifest.wasm)), bundle: new Uint8Array(read(kernel.bundle)) });
  if (!engine.caches().some((c) => /\/format-/.test(c.path))) end("the site ships no kernel cache", engine.caches().map((c) => c.path));
  const lint = (file, extra = ['-vv']) => engine.run([...kernel.args, ...extra, '--format', 'json', 'lint', '-f', file]);
  const small = '\\documentclass{article}\n\\begin{document}\n\\newcommand{\\known}{fine}\\known\n\\satexsmokeundefined\n\\end{document}\n';
  const inProject = (files) => engine.project('/work', Object.fromEntries(Object.entries(files).map(([n, d]) => [n, typeof d === 'string' ? enc(d) : d])));
  const names = {}; // what `satex/names` sent for thesis.tex: of no document, by its text (`unread`), by its run
  // Each case guards one way the analyzer or the page's engine can stop unnoticed. A case returns nothing, or throws
  // the reason (with `lines`, the engine's last words). All cases run, then the exit code says whether any failed.
  const cases = [
    // The analyzer runs at all, finds the one error in a five-line document, and a panic (exit 101) or an abort
    // (a 32-bit fault that passes every native test) is the first thing to fail here.
    ['finds the error in a five-line document', async () => {
      inProject({ 'smoke.tex': small });
      const run = await lint('smoke.tex', []);
      if (crashed(run)) throw Object.assign(new Error('the analyzer stopped on a five-line document'), { lines: tail(run) });
      if (!findings(run).some((f) => f.code === 'undefined-control-sequence')) throw Object.assign(new Error(`the undefined command was not found (exit ${run.status})`), { lines: tail(run) });
    }],
    // Every example the site offers lints to an exit 0 or 1, none panics or aborts, none is slow, and none builds a
    // kernel inline: a kernel the bundle lacks takes minutes in the browser and every edit waits on it.
    // Pins the commit that made one lint step build a XeTeX kernel in the page.
    ['every example lints, bounded, with no kernel built inline', async () => {
      for (const name of examples) {
        inProject({ [name]: example(name), 'refs.bib': example('refs.bib') });
        const since = worked(), run = await lint(name);
        const built = run.lines.map((l) => l[1]).filter((l) => /building kernel cache/.test(l));
        if (built.length) throw Object.assign(new Error(`${name} builds a kernel the bundle lacks`), { lines: built });
        if (crashed(run) || ![0, 1].includes(run.status)) throw Object.assign(new Error(`${name} ended with ${run.status}`), { lines: tail(run) });
        // Slow is told by the steps, which are the same on every machine: the most is chapter.tex, whose root loads
        // TikZ, hyperref, glossaries and listings (31.6M on 2026-12-27). The clock only stops one that hangs.
        const steps = run.lines.reduce((n, l) => n + +(/build run \d+ took .*?\((\d+)/.exec(l[1])?.[1] ?? 0), 0);
        if (steps > 40e6) throw new Error(`${name} ran ${(steps / 1e6).toFixed(1)}M steps`);
        if (seconds(since) > 60) throw new Error(`${name} took ${seconds(since).toFixed(0)} s`);
      }
    }],
    // An edit then a relint, as every keystroke does: the same text again is served from the checkpoints, so it is
    // no slower, and the changed text is analyzed anew with its new finding. A relint that costs a full run stalls typing.
    ['an edit and a relint: warm is no slower, the edit shows', async () => {
      const first = 'thesis.tex', text = example(first).toString();
      inProject({ [first]: text, 'refs.bib': example('refs.bib') });
      const cold = worked(); await lint(first); const coldS = seconds(cold);
      const warm = worked(); const again = await lint(first); const warmS = seconds(warm);
      if (crashed(again)) throw Object.assign(new Error('the relint stopped'), { lines: tail(again) });
      if (warmS > coldS * 1.5 + 2) throw new Error(`the relint took ${warmS.toFixed(1)} s after ${coldS.toFixed(1)} s`);
      inProject({ [first]: text.replace('\\end{document}', '\\satexeditedundefined\n\\end{document}'), 'refs.bib': example('refs.bib') });
      const edited = await lint(first);
      if (findings(edited).length <= findings(again).length) throw Object.assign(new Error('the edit was not analyzed'), { lines: tail(edited) });
    }],
    // The documents the editor passes through while a user types: nothing at all, a preamble only, and a fatal TeX
    // error (an unclosed brace, a runaway argument, a missing \end{document}) each end with a verdict, never a stop.
    ['an empty, a preamble-only and a fatally broken document end cleanly', async () => {
      const documents = {
        empty: '',
        preamble: '\\documentclass{article}\n',
        runaway: '\\documentclass{article}\n\\begin{document}\n\\newcommand{\\a}[1]{#1}\\a{unclosed\n',
        fatal: '\\documentclass{article}\n\\begin{document}\n\\usepackage{nonexistentpackagesatex}\n\\end{document}\n\\end{document}\n}\n',
        endless: '\\def\\a{\\a}\\documentclass{article}\\begin{document}\\a\\end{document}\n',
      };
      for (const [name, text] of Object.entries(documents)) {
        inProject({ [`${name}.tex`]: text });
        const since = worked(), run = await lint(`${name}.tex`, []);
        if (crashed(run) || ![0, 1, 2].includes(run.status)) throw Object.assign(new Error(`${name} ended with ${run.status}`), { lines: tail(run) });
        // Slow is told by the steps, which are the same on every machine: the most is chapter.tex, whose root loads
        // TikZ, hyperref, glossaries and listings (31.6M on 2026-12-27). The clock only stops one that hangs.
        const steps = run.lines.reduce((n, l) => n + +(/build run \d+ took .*?\((\d+)/.exec(l[1])?.[1] ?? 0), 0);
        if (steps > 40e6) throw new Error(`${name} ran ${(steps / 1e6).toFixed(1)}M steps`);
        if (seconds(since) > 60) throw new Error(`${name} took ${seconds(since).toFixed(0)} s`);
      }
    }],
    // The Typeset panel's query: it answers a document with paragraphs of text, as rows, in time.
    ['the typeset query answers', async () => {
      inProject({ 'typeset.tex': '\\documentclass{article}\n\\begin{document}\nHello typeset smoke.\n\n\\end{document}\n' });
      const since = worked(), run = await engine.run([...kernel.args, '--format', 'json', 'query', 'typeset', '-f', 'typeset.tex']);
      const rows = findings(run); // the query's rows are JSON records too
      if (crashed(run) || run.status !== 0 || !rows.some((r) => Object.values(r).some((v) => typeof v === 'string' && v.includes('Hello typeset smoke')))) throw Object.assign(new Error(`typeset gave exit ${run.status} and ${rows.length} rows`), { lines: tail(run) });
      if (seconds(since) > 20) throw new Error(`typeset took ${seconds(since).toFixed(0)} s`);
    }],
    // The editor's own protocol, in the worker's instance that stays alive: initialize, open, hover over a command and
    // complete a prefix. A message that aborts the instance or comes back empty of replies breaks every editor feature.
    ['lsp: initialize, open, hover and completion reply', async () => {
      const send = (method, params, id) => engine.lsp(id === undefined ? { jsonrpc: '2.0', method, params } : { jsonrpc: '2.0', id, method, params });
      const uri = 'file:///work/lsp.tex', text = '\\documentclass{article}\n\\begin{document}\n\\textbf{x} \\tex\n\\end{document}\n';
      inProject({ 'lsp.tex': text });
      engine.reset([...kernel.args], '/work');
      const since = worked();
      const init = await send('initialize', { processId: null, rootUri: 'file:///work', capabilities: {} }, 1);
      if (!init.some((m) => m.id === 1 && m.result)) throw new Error('initialize did not reply');
      await send('initialized', {});
      await send('textDocument/didOpen', { textDocument: { uri, languageId: 'latex', version: 1, text } });
      const hover = await send('textDocument/hover', { textDocument: { uri }, position: { line: 2, character: 3 } }, 2);
      if (!hover.some((m) => m.id === 2)) throw new Error('hover did not reply');
      const complete = await send('textDocument/completion', { textDocument: { uri }, position: { line: 2, character: 14 } }, 3);
      const reply = complete.find((m) => m.id === 3);
      if (!reply || reply.error || !(reply.result?.items ?? reply.result ?? []).some((i) => String(i.label).replace(/^\\/, '') === 'textbf')) throw new Error(`completion of \\tex gave ${JSON.stringify(reply ?? null).slice(0, 200)}`);
      if (seconds(since) > 30) throw new Error(`the lsp messages took ${seconds(since).toFixed(0)} s`);
    }],
    // The names a run sends are what the page completes from before the server answers. One that is said to take no
    // argument is written bare, so `''` must be sure: `\subsection` came without its braces because its body ends in
    // a group. Each name is held against the slow answer, not a chosen few.
    ['lsp: no name sent is wrong about its arguments', async () => {
      let id = 1;
      const ask = async (method, params, asks) => {
        const replies = await engine.lsp(asks ? { jsonrpc: '2.0', id: ++id, method, params } : { jsonrpc: '2.0', method, params });
        for (const m of replies) if (m.method === 'satex/names') names[!m.params.file ? 'none' : m.params.unread ? 'unread' : 'ran'] = m.params.records;
        return replies.find((m) => m.id === id)?.result;
      };
      const files = ['thesis.tex', 'chapter.tex', 'refs.bib'], uri = 'file:///work/thesis.tex';
      inProject(Object.fromEntries(files.map((f) => [f, example(f)])));
      engine.reset([...kernel.args], '/work');
      await ask('initialize', { processId: null, rootUri: 'file:///work', capabilities: {} }, true);
      await ask('initialized', {});
      await ask('textDocument/didOpen', { textDocument: { uri, languageId: 'latex', version: 1, text: example('thesis.tex').toString() } });
      const slow = await ask('workspace/executeCommand', { command: 'satex/query', arguments: [{ file: '/work/thesis.tex', queries: [{ type: 'scope', all: true, lean: true }] }] }, true);
      if (!names.ran?.length || !slow?.[0]?.records?.length) throw new Error('no names were sent');
      const sent = [...names.ran, ...names.unread ?? []].filter((r) => !r.load && !r.class);
      const known = new Map(slow[0].records.map((r) => [r.name, r.args])), must = (args) => /m/.test(args ?? '');
      const wrong = sent.filter((r) => typeof r.args === 'string' && typeof known.get(r.name) === 'string' && must(r.args) !== must(known.get(r.name)));
      // each list of names says what these take, or that it does not know: then the page asks
      const takes = { usepackage: 1, documentclass: 1, section: 1, subsection: 1, caption: 1, footnote: 1, ref: 1, includegraphics: 1, newacronym: 3, maketitle: 0 };
      for (const [when, list] of Object.entries(names)) for (const r of list) {
        const want = r.class ? undefined : takes[r.name.slice(1)];
        if (want !== undefined && typeof r.args === 'string' && r.args.split('m').length - 1 !== want) wrong.push({ name: `${r.name} (${when})`, args: r.args });
      }
      if (wrong.length) throw Object.assign(new Error(`${wrong.length} of ${sent.length} names`), { lines: wrong.slice(0, 12).map((r) => `${r.name}: sent ${JSON.stringify(r.args)}, takes ${JSON.stringify(known.get(r.name))}`) });
    }],
    // What a Tab after a name but its last letter takes, by the page's own order, for every name the class and the
    // packages of thesis.tex bring: before its first run (from the text alone) and after it. A name typed whole by then,
    // or a sister of the same length or shorter, may stand first; so may one authors type most (`prior`). Pins
    // `\\subsectio` taking `\\subsectionmark`, `\\maketitl` `\\MakeTitlecase`, `\\includegraphic` nothing.
    ['lsp: a name less its last letter gives that name first', async () => {
      if (!names.none?.length || !names.unread?.length) throw new Error('no names of the class and packages came before the run');
      globalThis.self ??= globalThis;
      load('./views.js');
      const { rank, prefixed } = globalThis.satexViews.complete;
      const items = (records) => records.map((r) => ({ low: r.name.slice(1).toLowerCase(), label: r.name.slice(1), detail: r.effective ?? r.name, math: r.math, data: { prior: r.prior, load: r.load, class: r.class } }));
      const all = { 'before the run': items([...names.unread, ...names.none]), 'after the run': items(names.ran) };
      const brought = names.unread.filter((r) => r.load === false).map((r) => r.name.slice(1)).filter((n) => n.length > 3), lines = [];
      for (const [when, list] of Object.entries(all)) {
        const have = new Set(list.map((i) => i.label));
        for (const name of brought) if (have.has(name)) {
          const typed = name.slice(0, -1), low = typed.toLowerCase(), first = rank(list.filter((i) => i.low.includes(low)), typed)[0];
          if (!first || !prefixed(first, typed) || first.label.length > name.length && !first.data.prior && !/\(document\)$/.test(first.detail)) lines.push(`${when}: \\${typed} gives ${first ? `\\${first.label}` : 'nothing'}, not \\${name}`);
        }
      }
      for (const name of ['subsection', 'maketitle', 'includegraphics']) if (!brought.includes(name)) lines.push(`before the run: \\${name} is not offered`);
      if (lines.length) throw Object.assign(new Error(`${lines.length} of ${brought.length} names`), { lines: lines.slice(0, 12) });
      // the names the run takes back
      const ran = new Set(names.ran.map((r) => r.name.slice(1))), gone = brought.filter((n) => !ran.has(n));
      if (gone.length * 10 > brought.length) throw Object.assign(new Error(`${gone.length} of ${brought.length} names are not in force after the run`), { lines: [gone.slice(0, 40).join(' ')] });
    }],
  ];
  const failed = [];
  // How much slower this machine is than the one the limits were set on, by the five-line document (1.3 s there): a
  // busy or small one takes twice as long for all of it. What an example costs is bounded by its steps above.
  let pace = 1;
  for (const [name, fn] of cases) {
    const since = worked();
    try { await fn(); if (seconds(since) > 45 * pace) throw new Error(`took over ${(45 * pace).toFixed(0)} s`); console.log(`ok   ${seconds(since).toFixed(1).padStart(5)} s  ${name}`); }
    catch (e) { failed.push(name); console.log(`FAIL ${seconds(since).toFixed(1).padStart(5)} s  ${name}: ${e?.message ?? e}${(e?.lines ?? []).map((l) => `\n    ${String(l).slice(0, 300)}`).join('')}`); }
    if (fn === cases[0][1]) pace = Math.min(3, Math.max(1, seconds(since) / 1.3));
  }
  // The whole table is a fast check, not a test run: the examples and the names take half a minute each on a busy machine.
  const most = 90 * pace;
  if (!failed.length && seconds(t0) > most) { failed.push('time'); console.log(`FAIL the table took over ${most.toFixed(0)} s`); }
  end(failed.length ? `${failed.length} of ${cases.length} cases failed` : '');
} catch (e) { end(String(e?.message ?? e)); }
