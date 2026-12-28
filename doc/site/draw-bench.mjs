// How well the /draw recogniser (draw.ts) finds what a hand drew, over thousands of drawings.
// Run from anywhere: node doc/site/draw-bench.mjs [options]; `--help` lists them. It serves a built site
// (target/site) with draw.ts transpiled afresh, and drives the page's own pad and list: no formula is copied here.
// Needs esbuild, kpsewhich, fc-query, playwright-core (PW=dir of its node_modules) and Chromium (CHROME=path).
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { category, drawings, split, symbols } from './draw-bench/drawings.mjs';
import { serve } from './draw-bench/serve.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '../..');
const { values: options } = parseArgs({
  options: {
    site: { type: 'string', default: join(ROOT, 'target/site') },
    draw: { type: 'string', default: join(HERE, 'draw.ts') },
    sets: { type: 'string', default: 'tune,held,owner' },
    variants: { type: 'string', default: '2' },
    owner: { type: 'string', default: '100' },
    only: { type: 'string' },
    seed: { type: 'string', default: '' },
    jobs: { type: 'string', default: String(Math.max(1, Math.min(4, availableParallelism() - 1))) },
    out: { type: 'string', default: join(ROOT, 'target/scratch/draw-bench.json') },
    sheet: { type: 'string' },
    prove: { type: 'string', default: '0' },
    check: { type: 'boolean' },
    help: { type: 'boolean' },
  },
});
if (options.help) {
  console.log(`--site DIR    built site (${options.site})
--draw FILE   the recogniser's source (doc/site/draw.ts)
--sets LIST   tune,held,owner
--variants N  how often each symbol is drawn in each set, each time a little differently (2: a sample of a minute
              or two, 25: the whole measure)
--owner N     perturbations of the owner's alpha (100)
--only CHARS  just these symbols
--seed TEXT   other perturbations of the same plain forms
--jobs N      pages drawing at once, each with one matcher worker (${options.jobs})
--out FILE    every drawing's result, as JSON
--sheet DIR   write contact sheets of the drawings instead of ranking them
--prove N     check N drawings against real mouse input on the page as served, then stop
--check       the test: the owner's alpha is found, and a new drawing shows its list from the top`);
  process.exit(0);
}

const server = await serve({ site: options.site, draw: options.draw });
const { open, table } = server;

const rows = JSON.parse(readFileSync(join(options.site, table.symbols), 'utf8')).rows;
let all = symbols(rows).filter((s) => !options.only || options.only.includes(s.ch.normalize('NFKC')));

const share = (list, test) => (list.length ? `${(100 * list.filter(test).length / list.length).toFixed(1)}` : '-');
const within = (limit, key = 'own') => (r) => r[key] !== null && r[key] <= limit;
const counted = (list) =>
  [...list.reduce((m, x) => m.set(x, (m.get(x) ?? 0) + 1), new Map())]
    .sort((a, b) => b[1] - a[1]);

function report(results) {
  console.log('\nset          category      drawings  top1   top3   top10  row3  (percent; row3: look-alikes count)');
  for (const set of [...new Set(results.map((r) => r.set))]) {
    const of = results.filter((r) => r.set === set);
    for (const name of ['all', ...new Set(of.map((r) => r.category).sort())]) {
      const list = name === 'all' ? of : of.filter((r) => r.category === name);
      const cells = [
        share(list, within(1)),
        share(list, within(3)),
        share(list, within(10)),
        share(list, within(3, 'within')),
      ];
      console.log(
        `${set.padEnd(13)}${name.padEnd(12)}${String(list.length).padStart(9)}`,
        cells.map((c) => c.padStart(6)).join(' '),
      );
    }
  }
  const plain = results.filter((r) => !r.set.startsWith('owner'));
  console.log('\nwhat the hand did (both sets; a drawing has several)  drawings  top1   top3   top10');
  for (const did of [...new Set(plain.flatMap((r) => r.did))].sort()) {
    const list = plain.filter((r) => r.did.includes(did));
    const cells = [1, 3, 10].map((top) => share(list, within(top)).padStart(6));
    console.log(`  ${did.padEnd(50)}${String(list.length).padStart(9)}`, cells.join(' '));
  }
  const bySymbol = [...Map.groupBy(plain, (r) => r.ch)]
    .map((
      [ch, list],
    ) => [ch, share(list, within(3)), counted(list.filter((r) => !within(3)(r)).map((r) => r.top[0]))])
    .sort((a, b) => a[1] - b[1]);
  console.log('\nworst symbols (top3 percent, then what was first instead):');
  for (const [ch, top3, instead] of bySymbol.slice(0, 40)) {
    console.log(
      `  ${ch.normalize('NFKC')}  ${top3.padStart(5)}  ${
        instead.slice(0, 4).map(([n, c]) => `${n} ${c}`).join(', ')
      }`,
    );
  }
  console.log('\nshown first most often though wrong:');
  console.log(`  ${
    counted(results.filter((r) => r.own !== 1).map((r) => r.top[0])).slice(0, 25)
      .map(([n, c]) => `${n} ${c}`).join(', ')
  }`);
  const owner = results.filter((r) => r.set.startsWith('owner'));
  if (owner.length) {
    console.log(`\nowner's alpha as drawn: place ${owner[0].own}, list ${owner[0].top.join(' ')}`);
    console.log(`instead of alpha, first on the variations: ${
      counted(
        owner.filter((r) => r.own !== 1)
          .map((r) => r.top[0]),
      ).slice(0, 8).map(([n, c]) => `${n} ${c}`).join(', ')
    }`);
  }
  const times = results.map((r) => r.ms).sort((a, b) => a - b);
  console.log(
    `\ntime a match, ms (one worker, ${options.jobs} pages at once): median ${times[times.length >> 1]}, ` +
      `90th percentile ${times[Math.floor(times.length * 0.9)]}`,
  );
}

/** Draws `list` on `jobs` pages; a result per drawing, in the order given. */
async function rank(pages, list) {
  const results = new Array(list.length);
  let next = 0, done = 0;
  const started = Date.now();
  await Promise.all(pages.map(async (page) => {
    while (next < list.length) {
      const k = next++;
      const { strokes, cls, ...drawing } = list[k];
      const { ms, rows: found } = await page.evaluate((s) => window.bench.draw(s), strokes);
      const place = await page.evaluate(([ch, f]) => window.bench.place(ch, f), [drawing.ch, found]);
      results[k] = {
        ...drawing,
        category: category(drawing.ch, cls),
        ...place,
        ms,
        top: found.slice(0, 5).map((r) => r.name),
      };
      if (++done % 500 === 0) console.error(`${done}/${list.length}, ${Math.round((Date.now() - started) / 1000)} s`);
    }
  }));
  console.error(`${list.length} drawings in ${Math.round((Date.now() - started) / 1000)} s`);
  return results;
}

const CHECK = { variations: 40, top: 3, found: 0.8, scrolled: 480 };

/** Fails unless the owner's stroke and most of its variations have alpha among the first rows, and a list the reader
 * scrolled shows the next drawing's rows from the top. */
async function check(page) {
  const list = drawings([], { sets: ['owner'], owner: CHECK.variations });
  const [exact, ...variations] = await rank([page], list);
  const found = variations.filter(within(CHECK.top)).length;
  await page.evaluate((top) => {
    document.querySelector('#draw-list [data-more]')?.click();
    document.getElementById('draw-list').scrollTop = top;
  }, CHECK.scrolled);
  await page.evaluate((s) => window.bench.draw(s), list[0].strokes);
  const scrolled = await page.evaluate(() => document.getElementById('draw-list').scrollTop);
  console.log(
    `owner's alpha: place ${exact.own} as drawn (at most ${CHECK.top} wanted), ` +
      `${found} of ${variations.length} variations in the first ${CHECK.top} (${
        CHECK.found * variations.length
      } wanted), ` +
      `a new drawing's list starts ${Math.round(scrolled)} px down (0 wanted)`,
  );
  const good = within(CHECK.top)(exact) && found >= CHECK.found * variations.length && scrolled === 0;
  process.exitCode = good ? 0 : 1;
}

/** The same drawings by the harness's events on one worker and by the mouse on the page as served. */
async function prove(harness, list) {
  const served = await open();
  let same = 0;
  for (const { strokes, ch } of list) {
    const a = await harness.evaluate((s) => window.bench.draw(s), strokes);
    await served.evaluate(() => window.bench.clear());
    const before = await served.evaluate(() => document.getElementById('draw-list').dataset.strokes);
    const box = await served.locator('#draw-pad').boundingBox();
    const at = ([x, y]) => [box.x + (x * box.width) / 256, box.y + (y * box.height) / 256];
    for (const stroke of strokes) {
      await served.mouse.move(...at(stroke[0]));
      await served.mouse.down();
      for (const p of stroke.slice(1)) await served.mouse.move(...at(p));
      await served.mouse.up();
    }
    await served.evaluate((b) => window.bench.settled(b), before);
    const b = await served.evaluate(() => window.bench.rows());
    const names = (found) => found.slice(0, 10).map((r) => r.name).join(' ');
    if (names(a.rows) === names(b)) same++;
    else console.log(`differs (${ch}):\n  harness ${names(a.rows)}\n  mouse   ${names(b)}`);
  }
  console.log(`${same} of ${list.length} drawings list the same first ten rows by mouse as by the harness`);
  process.exitCode = same === list.length ? 0 : 1;
}

async function measure(first) {
  const traced = await server.trace(first, all);
  const marks = traced.filter((s) => s.forms.some((f) => f.mark));
  if (marks.length) console.error(`left out, no size to tell them by: ${marks.map((s) => s.ch).join(' ')}`);
  all = traced.filter((s) => s.forms.length && !marks.includes(s));
  const forms = all.map((s) => split(s, s.forms));
  console.error(
    `${all.length} symbols, ${forms.reduce((n, f) => n + f.tune.length, 0)} tune and ` +
      `${forms.reduce((n, f) => n + f.held.length, 0)} held-out plain forms`,
  );
  let list = drawings(all, { sets: options.sets.split(','), variants: +options.variants, owner: +options.owner, seed: options.seed });
  if (options.sheet) {
    mkdirSync(options.sheet, { recursive: true });
    const lines = [...Map.groupBy(list, (d) => `${d.set} ${d.ch}`)].map(([, group]) => ({
      label: `${group[0].ch.normalize('NFKC')} ${group[0].set}`,
      drawings: group.slice(0, 12).map((d) => d.strokes),
    }));
    for (let k = 0; k * 14 < lines.length; k++) {
      const png = await first.evaluate((l) => window.bench.sheet(l), lines.slice(k * 14, (k + 1) * 14));
      writeFileSync(join(options.sheet, `sheet-${String(k).padStart(2, '0')}.png`), Buffer.from(png, 'base64'));
    }
    console.log(`${lines.length} lines of drawings in ${options.sheet}`);
  } else if (+options.prove) {
    const step = Math.max(1, Math.floor(list.length / +options.prove));
    await prove(first, list.filter((_, k) => k % step === 0).slice(0, +options.prove));
  } else {
    const pages = [first];
    while (pages.length < +options.jobs) pages.push(await open(1));
    const results = await rank(pages, list);
    mkdirSync(dirname(options.out), { recursive: true });
    writeFileSync(options.out, JSON.stringify(results));
    report(results);
  }
}

try {
  const first = await open(1);
  if (options.check) {
    await check(first);
  } else {
    await measure(first);
  }
} finally {
  await server.close();
}
