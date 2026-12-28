// Why a drawing ranks as it does: the score of draw.ts split into its terms, over the kernel's symbols only.
// node doc/site/draw-bench/terms.mjs [--variants N] [--site DIR] [--draw FILE]
// The terms come from the page's own `apart` with all weights but one at zero, the priors from the match message
// the page sends its worker, the hand templates from what `satexDraw` returns.
import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { drawings, split, symbols } from './drawings.mjs';
import { serve } from './serve.mjs';

const SITE_SOURCES = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const { values: options } = parseArgs({
  options: {
    site: { type: 'string', default: resolve(SITE_SOURCES, '../../target/site') },
    draw: { type: 'string', default: join(SITE_SOURCES, 'draw.ts') },
    variants: { type: 'string', default: '2' },
  },
});

/** Keeps what the page tells its matcher, the matcher's own source, and what `satexDraw` returns. */
function capture() {
  let satexDraw;
  Object.defineProperty(window, 'satexDraw', {
    get: () => satexDraw,
    set: (make) => {
      satexDraw = Object.assign((options) => (window.drawn = make(options)), make);
    },
  });
  window.sent = {};
  const post = Worker.prototype.postMessage;
  Worker.prototype.postMessage = function (message, ...rest) {
    window.sent[message.type] = message;
    return post.call(this, message, ...rest);
  };
  const Plain = Blob;
  window.Blob = class extends Plain {
    constructor(parts, options) {
      super(parts, options);
      if (options?.type === 'text/javascript') window.sent.code = parts[0];
    }
  };
}

/** In the page: an engine of its own, and each candidate character's features. */
async function prepare([table, chars]) {
  await window.bench.load();
  const source = window.sent.code.slice(0, window.sent.code.indexOf('\nonmessage'));
  const engine = new Function(`${source}; return e;`)();
  const { fonts, rows } = window.sent.init;
  const candidates = [];
  for (const ch of chars) {
    const all = rows.map((r, i) => [r, i]).filter(([r]) => r[1] === ch && r[2] < 0);
    if (!all.length) continue;
    const [[font]] = all[0];
    const family = `terms-${font}`;
    document.fonts.add(await new FontFace(family, `url(${fonts[font].url})`).load());
    const features = engine.sample(family, ch);
    if (features) candidates.push({ ch, features, rows: all.map(([, i]) => i) });
  }
  window.terms = { engine, candidates };
  return candidates.map((c) => c.ch);
}

const TERMS = ['orient', 'outline', 'far', 'holes'];
const ZERO = { orient: 0, outline: 0, far: 0, holes: 0 };
const AS_SHIPPED = { orient: 45, outline: 1, far: 1.5, holes: 3 };

/** In the page: for the drawing last made, every term of every candidate, as drawn, turned twice and by hand, and what the
 * page asked to add. */
function measure([names, zero, shipped]) {
  const { engine, candidates } = window.terms;
  const { f, turned, want, add } = window.sent.match;
  const place = new Map([...want].map((row, k) => [row, k]));
  const hands = new Map(window.drawn.hands());
  const variants = [f, ...turned];
  const forms = candidates.map((c) => [c.features, ...(hands.get(c.ch.normalize('NFKC')) ?? [])]);
  const out = forms.map((all) => all.map(() => variants.map(() => [])));
  for (const name of names) {
    engine.on({ type: 'tune', draw: { ...zero, [name]: shipped[name] } });
    forms.forEach((all, k) => all.forEach((g, h) => variants.forEach((v, j) => out[k][h][j].push(engine.apart(v, g)))));
  }
  engine.on({ type: 'tune', draw: shipped });
  const adds = candidates.map((c) => {
    const found = c.rows.map((r) => place.get(r)).filter((k) => k !== undefined);
    return found.length ? Math.min(...found.map((k) => add[k])) : null;
  });
  const whole = candidates.map((c) => variants.map((v) => engine.apart(v, c.features)));
  return { terms: out, adds, whole };
}

const TURNED = 2;
const weights = (change = {}) => ({ orient: 1, outline: 1, far: 1, holes: 1, ...change });
/** The distance of one form and variant under weights `w`. */
const distance = (values, w) => TERMS.reduce((sum, name, t) => sum + w[name] * values[t], 0);
const score = (m, k, w, { hands = true, turned = true, priors = true }) => {
  if (m.adds[k] === null) return Infinity;
  const d = Math.min(
    ...m.terms[k].slice(0, hands ? undefined : 1).flatMap((form) =>
      form.slice(0, turned ? undefined : 1).map((values, j) => distance(values, w) + (j ? TURNED : 0))
    ),
  );
  return priors ? d + m.adds[k] : d;
};
const placeOf = (m, w, how) => {
  const scores = m.adds.map((_, k) => score(m, k, w, how));
  const wanted = Math.min(...m.accept.map((k) => scores[k]));
  // a tie counts against: a term that says nothing places nothing
  return 1 + scores.filter((s, k) => s <= wanted && !m.accept.includes(k)).length;
};
const share = (list, test) => (100 * list.filter(test).length / list.length).toFixed(1).padStart(6);
function table(title, data, w, how) {
  const cells = ['tune', 'held'].flatMap((set) => {
    const places = data.filter((m) => m.set === set).map((m) => placeOf(m, w, how));
    return [1, 3, 10].map((top) => share(places, (p) => p <= top));
  });
  console.log(title.padEnd(34), cells.slice(0, 3).join(' '), ' |', cells.slice(3).join(' '));
}

const server = await serve({ site: options.site, draw: options.draw });
try {
  const page = await server.open(1, capture);
  const rows = JSON.parse(readFileSync(join(options.site, server.table.symbols), 'utf8')).rows;
  const all = symbols(rows);
  await server.trace(page, all);
  const tested = all.filter((s) => s.forms.length && !s.forms.some((f) => f.mark));
  // one drawing first, so the page has sent its matcher everything
  await page.evaluate((s) => window.bench.draw(s), [[[40, 40], [200, 200]]]);
  const chars = await page.evaluate(prepare, [server.table, tested.map((s) => s.ch)]);
  const list = drawings(tested.filter((s) => chars.includes(s.ch)), {
    sets: ['tune', 'held', 'owner'],
    variants: +options.variants,
    owner: 0,
  });
  const accepted = new Map();
  const data = [];
  for (const drawing of list) {
    if (!accepted.has(drawing.ch)) {
      const same = await page.evaluate(
        (ch) => window.bench.accepted(ch, window.terms.candidates.map((c) => c.ch)),
        drawing.ch,
      );
      accepted.set(drawing.ch, same);
    }
    await page.evaluate((s) => window.bench.draw(s), drawing.strokes);
    const m = await page.evaluate(measure, [TERMS, ZERO, AS_SHIPPED]);
    data.push({ ...m, set: drawing.set, ch: drawing.ch, accept: accepted.get(drawing.ch) });
    if (data.length % 200 === 0) console.error(`${data.length}/${list.length}`);
  }

  // the terms must add up to the page's score
  const off = data.flatMap((m) =>
    m.whole.flatMap((v, k) => v.map((d, j) => Math.abs(d - distance(m.terms[k][0][j], weights()))))
  );
  console.log(
    `terms against apart(): largest difference ${
      off.reduce((a, b) => Math.max(a, b), 0).toFixed(4)
    } over ${off.length} distances`,
  );

  const owner = data.find((m) => m.set === 'owner-exact');
  const ranked = owner.adds.map((_, k) => [score(owner, k, weights(), {}), k]).sort((a, b) => a[0] - b[0]);
  console.log(`\nthe owner's alpha against the rows ahead of it (its nearest form and turn)`);
  console.log(['row', 'score', 'add', 'form', 'turned', ...TERMS].map((t) => t.padStart(9)).join(''));
  const end = ranked.findIndex(([, k]) => owner.accept.includes(k));
  for (const [total, k] of ranked.slice(0, Math.max(end + 1, 8))) {
    const all = owner.terms[k].flatMap((form, h) =>
      form.map((values, j) => [distance(values, weights()) + (j ? TURNED : 0), h, j, values])
    );
    const [, h, j, values] = all.reduce((a, b) => (b[0] < a[0] ? b : a));
    const cells = [chars[k].normalize('NFKC'), total, owner.adds[k], h ? 'hand' : 'glyph', j ? 'yes' : 'no', ...values];
    console.log(cells.map((c) => (typeof c === 'number' ? c.toFixed(1) : c).padStart(9)).join(''));
  }
  data.splice(data.indexOf(owner), 1);

  console.log(`\nshare of drawings placed (kernel symbols only as candidates)`);
  console.log(
    ' '.repeat(34),
    '  top1   top3  top10  |  top1   top3  top10\n',
    ' '.repeat(33),
    '        tune          |        held',
  );
  table('as shipped', data, weights(), {});
  for (const name of TERMS) table(`without ${name}`, data, weights({ [name]: 0 }), {});
  for (const name of TERMS) {
    table(`only ${name}`, data, weights(Object.fromEntries(TERMS.map((n) => [n, +(n === name)]))), {
      hands: false,
      priors: false,
    });
  }
  table('without hand templates', data, weights(), { hands: false });
  table('without turned', data, weights(), { turned: false });
  table('without priors', data, weights(), { priors: false });

  // the best these terms can do together: each weight in turn, as long as top 3 and top 10 of `tune` gain
  const tune = data.filter((m) => m.set === 'tune');
  const merit = (w, how) =>
    tune.reduce((sum, m) => {
      const p = placeOf(m, w, how);
      return sum + (p <= 1) + (p <= 3) + (p <= 10);
    }, 0);
  let best = weights(), how = {}, value = merit(best, how);
  for (let pass = 0, gained = true; gained && pass < 4; pass++) {
    gained = false;
    const trials = [
      ...TERMS.flatMap((name) => [0, 0.25, 0.5, 2, 4].map((x) => [{ ...best, [name]: x }, how])),
      ...['hands', 'turned', 'priors'].map((name) => [best, { ...how, [name]: !(how[name] ?? true) }]),
    ];
    for (const [w, h] of trials) {
      const found = merit(w, h);
      if (found > value) [best, how, value, gained] = [w, h, found, true];
    }
  }
  console.log(`\nweights fitted on tune: ${JSON.stringify(best)} ${JSON.stringify(how)}`);
  table('fitted weights', data, best, how);
} finally {
  await server.close();
}
