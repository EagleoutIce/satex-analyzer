// What draw-bench.mjs runs inside the page. `install` is sent as source, so it uses nothing from outside itself.
export function install({ base, symbols, sans }) {
  const canvas = (side) => Object.assign(document.createElement('canvas'), { width: side, height: side });

  // ---- drawing on the pad and reading the list, through the page's own events
  const pad = () => document.getElementById('draw-pad');
  const list = () => document.getElementById('draw-list');
  const frame = () => new Promise((done) => requestAnimationFrame(() => done()));
  const settled = async (before) => {
    const done = () =>
      list().dataset.strokes !== before && list().dataset.full !== undefined &&
      !list().classList.contains('refining');
    await new Promise((resolve) => {
      if (done()) return resolve();
      const watch = new MutationObserver(() => done() && (watch.disconnect(), resolve()));
      watch.observe(list(), { attributes: true, childList: true });
    });
    // glyphs measured for the look-alike grouping render the list again, a frame later
    let changed = true;
    const watch = new MutationObserver(() => {
      changed = true;
    });
    watch.observe(list(), { childList: true });
    while (changed) {
      changed = false;
      await frame();
      await frame();
    }
    watch.disconnect();
  };
  const point = (type, [x, y]) => {
    const box = pad().getBoundingClientRect();
    pad().dispatchEvent(
      new PointerEvent(type, {
        pointerId: 1,
        button: 0,
        bubbles: true,
        clientX: box.left + (x * box.width) / pad().width,
        clientY: box.top + (y * box.height) / pad().height,
      }),
    );
  };
  const rows = () =>
    [...list().querySelectorAll(':scope > li.draw-row')].map((li) => {
      const glyph = (g) => {
        const family = g.style.fontFamily.match(/satex-sym-(\d+)/);
        // a picture's pixels are the mask the list shows it through
        return family
          ? { font: +family[1], ch: g.textContent }
          : { bitmap: g.style.getPropertyValue('--bmp').replace(/^url\((["']?)(.*)\1\)$/, '$2') };
      };
      return {
        name: li.querySelector('.draw-what code').textContent,
        head: glyph(li.querySelector(':scope > .draw-glyph')),
        alike: [...li.querySelectorAll('.draw-alike .draw-glyph')].map(glyph),
      };
    });
  const clear = () => {
    document.getElementById('draw-clear').click();
    delete list().dataset.full;
  };
  const draw = async (strokes) => {
    clear();
    const before = list().dataset.strokes;
    for (const stroke of strokes) {
      point('pointerdown', stroke[0]);
      for (const p of stroke.slice(1)) point('pointermove', p);
      point('pointerup', stroke.at(-1));
    }
    await settled(before);
    return { ms: +list().dataset.full, rows: rows() };
  };

  // ---- which glyphs a person cannot tell apart, alone and at no particular size
  const MASK = 48, NEAR = 2, ASPECT = 1.25, THINNEST = 8;
  const loaded = new Map();
  let table = null;
  const load = async () => {
    table ??= await (await fetch(base + symbols)).json();
  };
  const face = (family, url) => {
    if (!loaded.has(family)) {
      loaded.set(family, new FontFace(family, `url(${url})`).load().then((f) => document.fonts.add(f)));
    }
    return loaded.get(family);
  };
  /** The ink of a glyph, `side` pixels square, as alpha. */
  const painted = async (glyph, side) => {
    const c = canvas(side), g = c.getContext('2d', { willReadFrequently: true });
    if (glyph.bitmap !== undefined) {
      const image = new Image();
      image.src = glyph.bitmap;
      await image.decode();
      const k = (side * 0.6) / Math.max(image.width, image.height);
      g.drawImage(
        image,
        (side - image.width * k) / 2,
        (side - image.height * k) / 2,
        image.width * k,
        image.height * k,
      );
    } else {
      const family = glyph.family ?? `same-${glyph.font}`;
      if (!glyph.family) await face(family, base + table.fonts[glyph.font]);
      Object.assign(g, { font: `${side * 0.55}px "${family}"`, textAlign: 'center', textBaseline: 'middle' });
      g.fillText(glyph.ch, side / 2, side / 2);
    }
    return c;
  };
  const masks = new Map();
  const mask = async (glyph) => {
    const key = JSON.stringify(glyph);
    if (masks.has(key)) return masks.get(key);
    const source = await painted(glyph, 192);
    const data = source.getContext('2d').getImageData(0, 0, 192, 192).data;
    let x0 = 192, y0 = 192, x1 = -1, y1 = -1;
    for (let i = 0; i < 192 * 192; i++) {
      if (data[i * 4 + 3] <= 96) continue;
      const x = i % 192, y = (i - x) / 192;
      [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
    }
    let out = null;
    if (x1 >= 0) {
      const w = x1 - x0 + 1, h = y1 - y0 + 1, k = (MASK - 2 * NEAR) / Math.max(w, h);
      const c = canvas(MASK), g = c.getContext('2d', { willReadFrequently: true });
      g.drawImage(source, x0, y0, w, h, (MASK - w * k) / 2, (MASK - h * k) / 2, w * k, h * k);
      const alpha = g.getImageData(0, 0, MASK, MASK).data;
      const ink = new Uint8Array(MASK * MASK), reach = new Uint8Array(MASK * MASK);
      for (let i = 0; i < MASK * MASK; i++) ink[i] = alpha[i * 4 + 3] > 96 ? 1 : 0;
      for (let i = 0; i < MASK * MASK; i++) {
        if (!ink[i]) continue;
        const x = i % MASK, y = (i - x) / MASK;
        for (let v = Math.max(0, y - NEAR); v <= Math.min(MASK - 1, y + NEAR); v++) {
          reach.fill(1, v * MASK + Math.max(0, x - NEAR), v * MASK + Math.min(MASK - 1, x + NEAR) + 1);
        }
      }
      out = { ink, reach, aspect: Math.min(THINNEST, Math.max(1 / THINNEST, w / h)) };
    }
    masks.set(key, out);
    return out;
  };
  /** The same picture: aspects within ASPECT and each one's ink within NEAR of the other's, in a MASK square. */
  const alike = async (a, b) => {
    const m = await mask(a), n = await mask(b);
    if (!m || !n || Math.max(m.aspect / n.aspect, n.aspect / m.aspect) > ASPECT) return false;
    return m.ink.every((v, i) => (!v || n.reach[i]) && (!n.ink[i] || m.reach[i]));
  };
  const inSans = async (ch) => {
    const code = ch.codePointAt(0);
    if (!sans.ranges.some(([low, high = low]) => code >= low && code <= high)) return null;
    await face('same-sans', sans.url);
    return { family: 'same-sans', ch };
  };
  /** What a person cannot tell apart: one character up to Unicode's compatibility forms (𝛼, α), one picture in the
   * page's fonts, or one picture without serifs (`c` and `C`, `∧` and `⋀`). */
  const same = async (a, b) => {
    if (a.ch !== undefined && b.ch !== undefined && a.ch.normalize('NFKC') === b.ch.normalize('NFKC')) return true;
    if (await alike(a, b)) return true;
    if (a.ch === undefined || b.ch === undefined) return false;
    const m = await inSans(a.ch.normalize('NFKC')), n = await inSans(b.ch.normalize('NFKC'));
    return m !== null && n !== null && alike(m, n);
  };
  /** The glyph of `c` as LaTeX's own, or the first package's. */
  const glyphOf = (c) => {
    const all = table.rows.filter((r) => r[0] === c.codePointAt(0) && r[6] == null);
    return { font: (all.find((r) => r[5] === 'kernel') ?? all[0])[4], ch: c };
  };
  /** The place of the first row that shows `ch`, from 1: as its own glyph, and counting its look-alikes too. */
  const place = async (ch, found) => {
    await load();
    const want = glyphOf(ch);
    let own = 0, within = 0;
    for (let k = 0; k < found.length && !own; k++) {
      if (await same(want, found[k].head)) own = k + 1;
      for (const g of [found[k].head, ...found[k].alike]) {
        if (!within && (await same(want, g))) within = k + 1;
      }
    }
    return { own: own || null, within: within || own || null };
  };

  /** Which of `chars` count as `ch`. */
  const accepted = async (ch, chars) => {
    await load();
    const out = [];
    for (let k = 0; k < chars.length; k++) if (await same(glyphOf(ch), glyphOf(chars[k]))) out.push(k);
    return out;
  };

  // ---- a glyph's centre lines, as the pen that would write it
  const EM = 200, SIDE = 400, SERIF = 0.075, MARK = 0.35;
  const neighbours = [[0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1]];
  const thinned = (ink) => {
    const a = Uint8Array.from(ink);
    for (let again = true; again;) {
      again = false;
      for (let pass = 0; pass < 2; pass++) {
        const drop = [];
        for (let i = SIDE + 1; i < SIDE * (SIDE - 1) - 1; i++) {
          if (!a[i]) continue;
          const q = neighbours.map(([dx, dy]) => a[i + dy * SIDE + dx]);
          const count = q.reduce((s, v) => s + v, 0);
          const turns = q.reduce((s, v, k) => s + (!v && q[(k + 1) % 8] ? 1 : 0), 0);
          const [n, , e, , s, , w] = q;
          const open = pass ? !(n && e && w) && !(n && s && w) : !(n && e && s) && !(e && s && w);
          if (count >= 2 && count <= 6 && turns === 1 && open) drop.push(i);
        }
        for (const i of drop) a[i] = 0;
        again ||= drop.length > 0;
      }
    }
    return a;
  };
  const gap = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  /** Without the serifs and thinning's whiskers: every end nearer than `limit` cells to a fork, a hand leaves out. */
  const pruned = (skeleton, limit) => {
    const around = (i) => neighbours.map(([dx, dy]) => i + dy * SIDE + dx).filter((j) => skeleton[j]);
    const ends = [];
    skeleton.forEach((v, i) => v && around(i).length === 1 && ends.push(i));
    const spurs = ends.map((end) => {
      const spur = [end];
      for (let i = end; spur.length <= limit;) {
        const next = around(i).filter((j) => !spur.includes(j));
        const fork = next.find((j) => around(j).length > 2);
        if (fork !== undefined) return spur;
        if (next.length === 0) return [];
        i = next[0];
        spur.push(i);
      }
      return [];
    });
    for (const spur of spurs) for (const i of spur) skeleton[i] = 0;
    return skeleton;
  };
  /** The skeleton's cells walked from its ends, straight on through every crossing. */
  const walked = (skeleton) => {
    const left = new Set();
    skeleton.forEach((v, i) => v && left.add(i));
    const at = (i) => [i % SIDE, Math.floor(i / SIDE)];
    const around = (i) => neighbours.map(([dx, dy]) => i + dy * SIDE + dx).filter((j) => skeleton[j]);
    const ends = () => [...left].find((i) => around(i).length === 1) ?? left.values().next().value;
    const paths = [];
    while (left.size) {
      let i = ends();
      const path = [at(i)];
      left.delete(i);
      for (;;) {
        const from = path[Math.max(0, path.length - 9)], here = path.at(-1);
        const ahead = (j) => {
          const [x, y] = at(j), d = gap(from, here) || 1;
          return ((here[0] - from[0]) * (x - here[0]) + (here[1] - from[1]) * (y - here[1])) / d /
            (gap(here, [x, y]) || 1);
        };
        let next = around(i).filter((j) => left.has(j)).sort((a, b) => ahead(b) - ahead(a))[0];
        // over the cells of a crossing already walked: the free cell a few steps on that goes straightest
        if (next === undefined) {
          next = [...left].filter((j) =>
            gap(at(j), here) <= 4 && ahead(j) > 0.5
          ).sort((a, b) => ahead(b) - ahead(a))[0];
        }
        if (next === undefined) break;
        i = next;
        left.delete(i);
        path.push(at(i));
      }
      paths.push(path);
    }
    return paths;
  };
  /** The outline of one piece of ink (Moore's neighbour tracing). */
  const contour = (piece) => {
    const start = Math.min(...piece), set = new Set(piece), path = [];
    let i = start, from = 6;
    do {
      path.push([i % SIDE, Math.floor(i / SIDE)]);
      for (let k = 1; k <= 8; k++) {
        const d = (from + k) % 8, j = i + neighbours[d][1] * SIDE + neighbours[d][0];
        if (set.has(j)) {
          i = j;
          from = (d + 4) % 8;
          break;
        }
      }
    } while (i !== start && path.length < 4 * piece.length);
    path.push(path[0]);
    return path;
  };
  const pieces = (ink) => {
    const seen = new Uint8Array(ink.length), out = [];
    ink.forEach((v, s) => {
      if (!v || seen[s]) return;
      const piece = [s];
      seen[s] = 1;
      for (let k = 0; k < piece.length; k++) {
        for (const [dx, dy] of neighbours) {
          const j = piece[k] + dy * SIDE + dx;
          if (ink[j] && !seen[j]) {
            seen[j] = 1;
            piece.push(j);
          }
        }
      }
      out.push(piece);
    });
    return out;
  };
  /** A filled disk as a hand inks it: a tightening spiral. */
  const scribble = ([x, y], r) =>
    Array.from({ length: 40 }, (_, k) => {
      const t = (k / 39) * 5 * Math.PI, q = r * (1 - k / 50);
      return [x + q * Math.cos(t), y + q * Math.sin(t)];
    });
  /** The strokes of `ch` in the font at `url`, or null when it leaves no ink. A round piece no wider than a few
   * pen widths is a dot; a broad filled piece is drawn round its outline; any other along its centre lines. */
  const strokes = async (ch, family, url) => {
    await face(family, url);
    const c = canvas(SIDE), g = c.getContext('2d', { willReadFrequently: true });
    Object.assign(g, { font: `${EM}px "${family}"`, textAlign: 'center', textBaseline: 'middle' });
    g.fillText(ch, SIDE / 2, SIDE / 2);
    const data = g.getImageData(0, 0, SIDE, SIDE).data;
    const ink = new Uint8Array(SIDE * SIDE);
    for (let i = 0; i < ink.length; i++) ink[i] = data[i * 4 + 3] > 128 ? 1 : 0;
    const out = [];
    let dots = 0, parts = 0;
    const inked = [...ink.keys()].filter((i) => ink[i]);
    const span = (values) => values.reduce((a, b) => Math.max(a, b)) - values.reduce((a, b) => Math.min(a, b));
    const extent = inked.length
      ? Math.max(span(inked.map((i) => i % SIDE)), span(inked.map((i) => Math.floor(i / SIDE))))
      : 0;
    for (const piece of pieces(ink)) {
      if (piece.length < 30) continue;
      parts++;
      const xs = piece.map((i) => i % SIDE), ys = piece.map((i) => Math.floor(i / SIDE));
      const w = Math.max(...xs) - Math.min(...xs) + 1, h = Math.max(...ys) - Math.min(...ys) + 1;
      const centre = [(Math.max(...xs) + Math.min(...xs)) / 2, (Math.max(...ys) + Math.min(...ys)) / 2];
      const fill = piece.length / (w * h);
      if (fill > 0.6 && Math.max(w, h) < 0.22 * EM && Math.min(w, h) > 0.6 * Math.max(w, h)) {
        dots++;
        out.push(scribble(centre, Math.max(w, h) / 2.5));
        continue;
      }
      const one = new Uint8Array(SIDE * SIDE);
      for (const i of piece) one[i] = 1;
      const bones = pruned(thinned(one), SERIF * EM);
      const length = bones.reduce((s, v) => s + v, 0);
      // area over centre-line length: the pen's width; a piece much broader than a font's stroke is a filled shape
      if (piece.length / Math.max(1, length) > 0.17 * EM) {
        out.push(contour(piece));
        continue;
      }
      const width = piece.length / Math.max(1, length);
      const paths = walked(bones);
      const long = paths.filter((p) => p.length > 0.6 * width);
      out.push(...(long.length ? long : paths.sort((a, b) => b.length - a.length).slice(0, 1)));
    }
    const dot = dots === 1 && parts === 1;
    // a mark (`,`, `'`, `-`) is told from a larger glyph only by its size and place in a line, which a drawing has not
    return out.length ? { strokes: out, dot, mark: !dot && extent < MARK * EM } : null;
  };

  /** A sheet of drawings, one row per label. */
  const sheet = (lines) => {
    const cell = 96, label = 90;
    const columns = Math.max(...lines.map((l) => l.drawings.length));
    const c = Object.assign(document.createElement('canvas'), {
      width: label + columns * cell,
      height: lines.length * cell,
    });
    const g = c.getContext('2d');
    Object.assign(g, { fillStyle: '#fff' });
    g.fillRect(0, 0, c.width, c.height);
    lines.forEach((line, row) => {
      Object.assign(g, { fillStyle: '#000', font: '18px sans-serif' });
      g.fillText(line.label, 4, row * cell + cell / 2);
      line.drawings.forEach((drawing, column) => {
        g.save();
        g.translate(label + column * cell, row * cell);
        g.scale(cell / 256, cell / 256);
        g.strokeStyle = '#999';
        g.lineWidth = 2;
        g.strokeRect(0, 0, 256, 256);
        Object.assign(g, { strokeStyle: '#000', lineWidth: 9, lineCap: 'round', lineJoin: 'round' });
        for (const stroke of drawing) {
          g.beginPath();
          stroke.forEach(([x, y], k) => (k ? g.lineTo(x, y) : g.moveTo(x, y)));
          g.stroke();
        }
        g.restore();
      });
    });
    return c.toDataURL().split(',')[1];
  };
  window.bench = { load, draw, clear, place, accepted, strokes, sheet, rows, settled };
}
