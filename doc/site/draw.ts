// Draw a symbol, get the commands that set it: the matcher of the playground's Draw dialog and of the
// standalone page draw/index.html. `satexDraw({ root, base, symbols, inForce, pick, label })` wires the
// pad, the filters and the list found under `root`; `symbols` is build.py's symbols.json, under the site's root `base`, `inForce` the
// names in force as [name, package] pairs, `pick(name, package, use)` what a result's button does; with
// `usepackage`, a second button also hands it the `\\usepackage{…}` line (`use`) a name not loaded needs.
// Without a `document` (the page alone) nothing is "not loaded".
export {};
type Canvas = HTMLCanvasElement;
/** The outline features of a drawing or glyph: outline points, their distance map, log aspect, dots, centre-line cells, their distances,
 * their spread, the outline hash and the holes (count, centre x, y, solidity). */
type Feat = [Uint16Array, Uint8Array, number, number, Uint16Array, Uint8Array, Float32Array, number, number[]];
/** A symbol of the table (build.py `symbols`): its character, name, class, package and bitmap when no font sets it. */
interface Sym {
  ch: string; code: number; name: string; cls: string; about?: string; pkg: string; i: number; cat?: string; bm: number; bitmap?: Bitmap; font: number; text: string;
  url?: string; keys?: { key: string; stem: string; plain: boolean };
}
interface SymFont { family: string; url?: string; ready: null; bitmaps?: boolean; face?: Promise<FontFace> }
interface SymTable { weight?: Record<string, number>; bitmaps: Bitmap[]; blanks: number; categories: string[]; fonts: SymFont[]; rows: Sym[]; error?: string; setters?: Map<string, number> }
/** A ranked row: the symbol, its place in the table, the row it follows and its score. */
interface Ranked { s: Sym; i: number; head: number; score: number }
/** The latest search: what the filters left, how it scored, and the matcher's answer. */
interface Current {
  id: number; table: SymTable; wanted: Sym[]; ranked: Map<Sym, number>; source: Map<string, string>; force: Set<string>; words: string[]; f: Feat | null;
  byCh?: Map<string, Sym[]>; shown?: boolean;
  /** What the matcher adds to a symbol's distance, and the distance from the drawing to each letter written by hand. */
  cost?: (s: Sym) => [number, number]; hands?: Map<string, number>;
}
interface Answer { id: number; idx: Int32Array; score: Float32Array; head: Int32Array; pending: boolean }
/** A listed row for grouping look-alikes. */
interface LookRow { i: number; key: string; stem: string; plain: boolean; l: Feat | null | undefined; order: number }
/** A match request, its share of the rows as typed arrays. */
interface Req { id: number; want: Int32Array; mul: Float32Array; add: Float32Array; f: Feat; flips?: Feat[]; fresh?: boolean }
/** What the page gives the matcher. */
interface DrawOptions {
  root: HTMLElement; base: string; symbols: string; inForce?: () => Promise<string[][]>; pick?: (name: string, pkg: string | null, use?: string) => void;
  label?: string; usepackage?: boolean; document?: boolean;
  /** Writes a formula of the formula bar (clean LaTeX) with the `\\usepackage` lines its symbols need; without it the bar copies. */
  formula?: (latex: string, uses: string[]) => void;
  /** What the document calls its symbols: `own`, its macros that only stand for one, by that symbol's command; `used`, the commands in its text. */
  names?: () => { own: Map<string, string>; used: Set<string> };
}
declare global {
  interface Bitmap { w: number; h: number; bits: Uint8Array }
  interface Window {
    satexDraw: {
      (o: DrawOptions): Rec;
      bitmaps(url: string): Promise<Bitmap[]>;
      searchWords(term: string): string[];
      nameRank(s: { name: string; text: string }, words: string[]): number | null;
    };
  }
}
/** The bitmaps of glyphs.bin.gz: per symbol its width, height and 1 bit per pixel. */
const readBitmaps = async (url: string): Promise<Bitmap[]> => {
  const unzipped = (await fetch(url)).body!.pipeThrough(new DecompressionStream('gzip'));
  const bytes = new Uint8Array(await new Response(unzipped).arrayBuffer()), bitmaps: Bitmap[] = [];
  const end = (at: number) => at + 2 + Math.ceil(bytes[at]! * bytes[at + 1]! / 8);
  for (let at = 0; at < bytes.length; at = end(at)) {
    bitmaps.push({ w: bytes[at]!, h: bytes[at + 1]!, bits: bytes.subarray(at + 2, end(at)) });
  }
  return bitmaps;
};
/** Whether `a` and `b` are at most one edit apart. */
const near = (a: string, b: string) => {
  if (Math.abs(a.length - b.length) > 1) return false;
  let i = 0, j = 0, edits = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      i++;
      j++;
      continue;
    }
    if (++edits > 1) return false;
    if (a.length > b.length) i++;
    else if (b.length > a.length) j++;
    else {
      i++;
      j++;
    }
  }
  return edits + (a.length - i) + (b.length - j) <= 1;
};
/** The words of a search term, lower case: split at `-` and `_`, punctuation around a word's letters dropped (`up!!`);
 * punctuation alone is searched as written (`<=`, `\{`). */
const searchWords = (term: string) => term.replace(/^\\/, '').split(/[\-_]+/)
  .map((w) => w.replace(/^[^\p{L}\p{N}@]+|[^\p{L}\p{N}]+$/gu, '') || w).filter(Boolean);
/** How well the search words name a symbol, lower better, or null: the name itself first, then a word the name or
 * description starts with, then one inside a word, then one a letter off (a typo). */
const nameRank = (s: { name: string; text: string }, words: string[]): number | null => {
  if (words.length === 1 && s.name.replace(/^\\/, '').toLowerCase() === words[0]) return -2;
  let rank = 0;
  for (const w of words) {
    if (s.text.startsWith(w)) continue;
    if (s.text.includes(` ${w}`)) rank += 1;
    else if (s.text.includes(w)) rank += 2;
    else if (w.length >= 4 && s.text.split(' ').some((t) => near(t, w))) rank += 3;
    else return null;
  }
  return rank;
};
self.satexDraw = Object.assign((
  {
    root,
    base,
    symbols,
    inForce = async () => [],
    pick = () => {},
    label = 'Insert',
    usepackage = false,
    document: doc = true,
    formula,
    names = () => ({ own: new Map(), used: new Set() }),
  }: DrawOptions,
) => {
  const esc = self.satexEsc;
  const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? '' : /(s|x|ch|sh)$/.test(w) ? 'es' : 's'}`;
  // The candidates (build.py `symbols`) are unicode-math's table and the icon packages' commands, each
  // drawn in the font that sets it. The drawing and each glyph are cut to their ink, scaled into one
  // square with their aspect kept, and reduced to their outline: a filled icon and a drawn outline
  // compare alike. Two outlines are as far apart as the mean distance of each one's points to the
  // other (chamfer distance), plus how much their aspects and their numbers of dots differ. Strokes
  // drawn apart are no dots: a `⇒` drawn in three strokes is one shape, `÷` has two dots.
  const FLASH_MS = 1200; // how long "copied" or a check mark stays
  const PAD_SIDE = 256; // the pad's canvas in draw.html
  const DRAW = {
    side: 32,
    glyph: 96,
    pen: 9,
    bitmap: 0.6,
    outline: 1,
    stroke: 1.5,
    // an outline or a centre line, whichever fits better: a loop drawn as one stroke or filled alike (bench: sum of ranks 394 -> 321)
    either: 1,
    // cells a point of one outline may lie from the other before it counts on its own (bench: draw-everyday top 1 up)
    slack: 1,
    grid: 8,
    bins: 4,
    orient: 30,
    // no cap on candidates or time: more packages may only add matches, never crowd one out
    shortlist: 1e9,
    refine: 1e9,
    off: ['emoji', 'twemojis'],
    trusted: 0.2,
    workers: 4,
    // the symbol list's size, as a factor of its base size (the address's `zoom`)
    zoom: 1.2,
    least: 12,
    on: ['worldflags'],
    pixel: 1.5,
    typed: 0.35,
    alias: 0.03,
    known: 0.2,
    // a command of LaTeX itself (`\\alpha`, `\\sum`) is what one draws most: its score's factor
    everyday: 0.7,
    plain: 0.1,
    call: 0.2,
    shown: 14,
    foreign: 1.12,
    variant: 0.4,
    icon: 0.1,
    aspect: 0.6,
    dots: 0.4,
    dot: 4,
    speck: 12, kinds: 3, within: 90, solid: 0.6,
    flip: 20,
    hole: 3,
    big: 24,
    close: [0, 3],
    holes: 12,
    where: 15,
    fonts: 4,
    few: 6,
    same: 12,
    akin: 50,
    batch: 300,
    again: 120,
    more: 30,
    pad: [96, 16],
  };
  type Tune = typeof DRAW;
  // Letters a hand writes unlike any font prints them: strokes through points of a 20 × 20 square, two
  // characters `a`..`t` a point (x, then y). A drawing matches its letter by the glyph or by one of these.
  const HANDS: Record<string, string[]> = {
    α: ['tbohjngpcnajcdgbjeojtr', 'qbohkogqcncigehdljoote', 'ncgbbgaldqhqlnpbpbonts'],
    β: ['btbjcedbiamcmghimkonlqgrcp', 'dtcibecahaldkghioloqjscq'],
    γ: ['acebhgjlkqjtgtgpjlnetb', 'abjltb jljt'],
    δ: ['pckaecheklmpjthtdrdmhimi', 'obhafdlinnkshtcqcldgjg'],
    ζ: ['eaoaieelcpipnpoqlt'],
    θ: ['jaeccjergtkrpjnejc ckpj'],
    κ: ['dabt qccjgkqt'],
    μ: ['caaoat cjdnhoknma mamnpnsl'],
    ξ: ['pbfafehhnifjcncqkpoqlt'],
    π: ['dasb gbft nboqrt'],
    ρ: ['btdhgbmaqelkfmdk'],
    τ: ['adfbtb kbjmlsqr', 'abtb kbkt'],
    ι: ['gagkhqlton'],
    φ: ['ebagcmjprmsfoakdit'],
    ψ: ['acdckkiolnrhsa kajt'],
    ω: ['dbagbohojiolqmtgpa'],
    ℓ: ['bnklpdmaheisor'],
    '∂': ['ebkaqgqnkthsbnejkiqm'],
    '∏': ['aata cbct qbqt'],
    '√': ['ajdihtmata'],
    1: ['fgkakt', 'fgkakt ftpt'],
  };
  const $ = <T extends HTMLElement = HTMLElement>(id: string) => root.querySelector<T>(`#${id}`)!;
  const pad = $<HTMLCanvasElement>('draw-pad'), pen = pad.getContext('2d', { willReadFrequently: true })!;
  let drawTable: Promise<SymTable> | null = null, drawn = false;
  // the filters and the packages chosen apart from the default, kept in the address (`?kind=symbol&pkgs=-twemojis+emoji`)
  // so a link or a reload brings them back, and in this browser for the next visit
  const query = new URLSearchParams(location.search);
  const drawFilter: Record<string, any> = {
    from: 'all',
    kind: query.get('kind') ?? '',
    mode: query.get('mode') ?? '',
    shape: query.get('shape') ?? '',
    zoom: Number(query.get('zoom')) || DRAW.zoom,
    pad: Number(query.get('drawpad')) || 0,
  };
  const zoomApply = () => root.style.setProperty('--draw-zoom', String(Math.min(3, Math.max(0.5, drawFilter.zoom))));
  zoomApply();
  // the popup's pad: a width in px (`?drawpad=240`, so Copy link keeps it), centred in its box, resized by the grip
  const grip = root.querySelector<HTMLElement>('#draw-size');
  if (grip) {
    const box = pad.closest('.draw-box')!, [lo, step] = DRAW.pad, stacked = () => getComputedStyle(box).flexDirection === 'column';
    const room = () => { const s = getComputedStyle(box); return box.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight); };
    const hi = () => Math.max(lo, Math.floor(stacked() ? room() : room() * 0.6));
    const sync = () => {
      const w = Math.round(pad.getBoundingClientRect().width) || drawFilter.pad;
      grip.setAttribute('aria-valuemin', String(lo)); grip.setAttribute('aria-valuemax', String(hi())); grip.setAttribute('aria-valuenow', String(w));
    };
    const keep = () => {
      const q = new URLSearchParams(location.search);
      if (drawFilter.pad) q.set('drawpad', String(drawFilter.pad)); else q.delete('drawpad');
      history.replaceState(null, '', `${location.pathname}${q.size ? `?${q}` : ''}${location.hash}`);
    };
    const set = (w: number) => {
      drawFilter.pad = w ? Math.round(Math.min(hi(), Math.max(lo, w))) : 0;
      if (drawFilter.pad) root.style.setProperty('--draw-w', `${drawFilter.pad}px`); else root.style.removeProperty('--draw-w');
      sync(); keep();
    };
    if (drawFilter.pad) root.style.setProperty('--draw-w', `${Math.max(lo, drawFilter.pad)}px`);
    grip.onfocus = sync;
    grip.ondblclick = () => set(0);
    grip.onpointerdown = (e) => {
      e.preventDefault(); grip.setPointerCapture(e.pointerId);
      const w0 = pad.getBoundingClientRect().width, x0 = e.clientX, y0 = e.clientY, k = stacked() ? 2 : 1;
      grip.onpointermove = (m) => { const dx = (m.clientX - x0) * k, dy = m.clientY - y0; set(w0 + (Math.abs(dx) >= Math.abs(dy) ? dx : dy)); };
      grip.onpointerup = grip.onpointercancel = () => { grip.onpointermove = grip.onpointerup = grip.onpointercancel = null; };
    };
    grip.onkeydown = (e) => {
      const w = pad.getBoundingClientRect().width, n = step * (e.shiftKey ? 3 : 1);
      const to = ({ ArrowRight: w + n, ArrowUp: w + n, ArrowLeft: w - n, ArrowDown: w - n, Home: lo, End: hi() } as Record<string, number>)[e.key];
      if (to == null && e.key !== 'Enter') return;
      e.preventDefault(); set(e.key === 'Enter' ? 0 : to!);
    };
  }
  let chosen: Record<string, boolean> = {};
  try {
    chosen = JSON.parse(localStorage.getItem('satex-draw-pkgs') ?? '{}');
  } catch {}
  for (const m of (query.get('pkgs') ?? '').matchAll(/([+-])([^+-]+)/g)) chosen[m[2]!] = m[1] === '+';
  // a package only pictures stand for starts off too (its fonts set nothing to match crisply), unless DRAW.on names it or it is relied on (DRAW.trusted)
  const pictured = new Set<string>();
  const used = (p: string) => chosen[p] ?? (DRAW.on.includes(p) || !(DRAW.off.includes(p) || pictured.has(p)));
  const remember = () => {
    const q = new URLSearchParams(location.search);
    for (const k of ['kind', 'mode', 'shape']) {
      if (drawFilter[k]) q.set(k, drawFilter[k]);
      else q.delete(k);
    }
    if (drawFilter.zoom !== DRAW.zoom) q.set('zoom', String(drawFilter.zoom));
    else q.delete('zoom');
    const pkgs = Object.entries(chosen).map(([p, on]) => `${on ? '+' : '-'}${p}`).join('');
    if (pkgs) q.set('pkgs', pkgs);
    else q.delete('pkgs');
    if (root.classList.contains('draw-solo')) {
      history.replaceState(null, '', `${location.pathname}${q.size ? `?${q}` : ''}${location.hash}`);
    }
    try {
      localStorage.setItem('satex-draw-pkgs', JSON.stringify(chosen));
    } catch {}
  };
  const choose = (ps: string[], on: boolean) => {
    for (const p of ps) chosen[p] = on;
    remember();
  };
  /** The matcher as a function of its surroundings, so one source runs in a Web Worker (this text, in a Blob)
   * or, where that cannot, on the page: `mk(w, h)` makes a canvas, `post(message, transfer)` answers,
   * `fontSet` takes the loaded fonts, `pause()` yields between batches, `now()` is the clock.
   * Messages in: `init` (the fonts, rows and bitmaps), `match` (a drawing's features and the rows to rank),
   * `tune` (new settings). Messages out: `ranked`, best first, again after each batch of glyphs measured. */
  const engine = (DRAW: Tune, mk: (w: number, h: number) => Canvas, post: (m: Rec, transfer?: Transferable[]) => void, fontSet: FontFaceSet, pause: () => Promise<void>, now: () => number) => {
    const scratch: { small?: Canvas; whole?: Canvas; glyph?: Canvas } = {};
    /** The ink of `canvas` as [outline points, distance map, aspect, dots], or null without ink. */
    function features(canvas: Canvas): Feat | null {
      const { width: w, height: h } = canvas,
        data = canvas.getContext('2d', { willReadFrequently: true })!.getImageData(0, 0, w, h).data;
      let x0 = w, y0 = h, x1 = -1, y1 = -1;
      for (let y = 0; y < h; y++) {
        for (let x = 0; x < w; x++) {
          if (data[(y * w + x) * 4 + 3] > 40) {
            x0 = Math.min(x0, x);
            x1 = Math.max(x1, x);
            y0 = Math.min(y0, y);
            y1 = Math.max(y1, y);
          }
        }
      }
      if (x1 < 0) return null;
      const n = DRAW.side,
        small = (scratch.small ??= mk(n, n)),
        c = small.getContext('2d', { willReadFrequently: true })!;
      c.clearRect(0, 0, n, n);
      const bw = x1 - x0 + 1, bh = y1 - y0 + 1, k = (n - 4) / Math.max(bw, bh);
      c.drawImage(canvas, x0, y0, bw, bh, (n - bw * k) / 2, (n - bh * k) / 2, bw * k, bh * k);
      const px = c.getImageData(0, 0, n, n).data, ink = new Uint8Array(n * n);
      for (let i = 0; i < n * n; i++) ink[i] = px[i * 4 + 3] > 64 ? 1 : 0;
      const on = (x: number, y: number) => x >= 0 && y >= 0 && x < n && y < n && ink[y * n + x];
      const points: number[] = [];
      for (let y = 0; y < n; y++) {
        for (let x = 0; x < n; x++) {
          if (on(x, y) && !(on(x - 1, y) && on(x + 1, y) && on(x, y - 1) && on(x, y + 1))) {
            points.push(y * n + x);
          }
        }
      }
      // dots by their size on the whole canvas, not after the cut: a glyph of two dots (`¨`) keeps them
      const whole = (scratch.whole ??= mk(n, n)), wc = whole.getContext('2d', { willReadFrequently: true })!;
      wc.clearRect(0, 0, n, n);
      wc.drawImage(canvas, 0, 0, w, h, 0, 0, n, n);
      const wp = wc.getImageData(0, 0, n, n).data, wink = new Uint8Array(n * n);
      for (let i = 0; i < n * n; i++) wink[i] = wp[i * 4 + 3] > 40 ? 1 : 0;
      if (!points.length) return null;
      const thinned = thin(ink, n), bones = thinned.length ? thinned : Uint16Array.from(points);
      // the outline's hash: shapes of the same picture share it
      let hash = 2166136261;
      for (const p of points) hash = Math.imul(hash ^ p, 16777619);
      return [
        Uint16Array.from(points),
        distances(points, n),
        Math.log(bw / bh),
        dots(wink, n),
        bones,
        distances(bones, n),
        spread(bones, n),
        hash >>> 0,
        [...DRAW.close.map((r) => holes(px, n, r)).reduce((a, b) => (b[0]! > a[0]! ? b : a)), solidity(ink, bw * k * bh * k)],
      ];
    }
    /** How much of its box the ink fills, 0 to 1: a drawn outline little, a filled shape most. */
    function solidity(ink: Uint8Array, area: number) {
      let on = 0;
      for (const v of ink) on += v;
      return on / Math.max(1, area);
    }
    /** The background the outside does not reach (a loop's inside, `o`, the bowl of `p`): its pieces of at least DRAW.hole cells
     * as [count, centre x, centre y], a piece under DRAW.big cells counting as its share of one (an eye of a skull less than a bowl), the centre in shares of the square. Faint ink counts, so a thin drawn loop stays closed,
     * and the ink grows by `r` cells first, so a loop drawn with a gap closes too (of DRAW.close's growths, the one with the most holes counts). */
    function holes(px: Uint8ClampedArray, n: number, r: number): number[] {
      const at = new Uint8Array(n * n), stack: number[] = [];
      for (let i = 0; i < n * n; i++) {
        if (px[i * 4 + 3] > 16) {
          const x = i % n, y = (i - x) / n;
          for (let v = Math.max(0, y - r); v <= Math.min(n - 1, y + r); v++) {
            for (let u = Math.max(0, x - r); u <= Math.min(n - 1, x + r); u++) at[v * n + u] = 2;
          }
        }
      }
      const fill = (s: number) => {
        let c = 0, sx = 0, sy = 0;
        stack.push(s);
        at[s] = 1;
        while (stack.length) {
          const i = stack.pop()!, x = i % n, y = (i - x) / n;
          c++;
          sx += x;
          sy += y;
          for (
            const j of [
              x > 0 ? i - 1 : -1,
              x < n - 1 ? i + 1 : -1,
              y > 0 ? i - n : -1,
              y < n - 1 ? i + n : -1,
            ]
          ) {
            if (j >= 0 && !at[j]) {
              at[j] = 1;
              stack.push(j);
            }
          }
        }
        return [c, sx, sy];
      };
      for (let i = 0; i < n; i++) {
        for (const s of [i, (n - 1) * n + i, i * n, i * n + n - 1]) if (!at[s]) fill(s);
      }
      let count = 0, area = 0, sx = 0, sy = 0;
      for (let i = 0; i < n * n; i++) {
        if (!at[i]) {
          const [c, x, y] = fill(i);
          if (c >= DRAW.hole) {
            count += Math.min(1, c / DRAW.big);
            area += c;
            sx += x;
            sy += y;
          }
        }
      }
      return area ? [count, sx / area / n, sy / area / n] : [0, 0.5, 0.5];
    }
    /** The centre lines of `ink` (Zhang-Suen thinning) as cell indices: a thick stroke and a thin one have the same. */
    function thin(ink: Uint8Array, n: number) {
      const a = Uint8Array.from(ink), drop: number[] = [];
      for (let again = true; again;) {
        again = false;
        for (let pass = 0; pass < 2; pass++) {
          drop.length = 0;
          for (let y = 1; y < n - 1; y++) {
            for (let x = 1; x < n - 1; x++) {
              const i = y * n + x;
              if (!a[i]) continue;
              const q0 = a[i - n],
                q1 = a[i - n + 1],
                q2 = a[i + 1],
                q3 = a[i + n + 1],
                q4 = a[i + n],
                q5 = a[i + n - 1],
                q6 = a[i - 1],
                q7 = a[i - n - 1];
              const b = q0 + q1 + q2 + q3 + q4 + q5 + q6 + q7;
              const cross = +(!q0 && !!q1) + +(!q1 && !!q2) + +(!q2 && !!q3) + +(!q3 && !!q4) + +(!q4 && !!q5) +
                +(!q5 && !!q6) + +(!q6 && !!q7) + +(!q7 && !!q0);
              if (b < 2 || b > 6 || cross !== 1) continue;
              if (
                pass ? q0 * q2 * q6 === 0 && q0 * q4 * q6 === 0 : q0 * q2 * q4 === 0 && q2 * q4 * q6 === 0
              ) drop.push(i);
            }
          }
          for (const i of drop) a[i] = 0;
          if (drop.length) again = true;
        }
      }
      const out: number[] = [];
      for (let i = 0; i < n * n; i++) if (a[i]) out.push(i);
      return Uint16Array.from(out);
    }
    /** Where the centre lines lie and which way they run, coarsely: their cells spread bilinearly over a DRAW.grid square grid,
     * each into the DRAW.bins directions of a line (from its neighbours), as shares of the whole. */
    function spread(bones: Uint16Array, n: number) {
      const g = DRAW.grid,
        t = DRAW.bins,
        d = new Float32Array(g * g * t),
        k = (g - 1) / (n - 1),
        has = new Uint8Array(n * n);
      for (const p of bones) has[p] = 1;
      for (const p of bones) {
        const px = p % n, py = (p - px) / n;
        let xx = 0, xy = 0, yy = 0;
        for (let dy = -1; dy <= 1; dy++) {
          for (let dx = -1; dx <= 1; dx++) {
            if ((dx || dy) && px + dx >= 0 && px + dx < n && has[(py + dy) * n + px + dx]) {
              xx += dx * dx;
              xy += dx * dy;
              yy += dy * dy;
            }
          }
        }
        const turn = (((0.5 * Math.atan2(2 * xy, xx - yy)) % Math.PI) + Math.PI) % Math.PI / Math.PI * t,
          b0 = Math.floor(turn),
          fb = turn - b0,
          b = [b0 % t, (b0 + 1) % t];
        const x = px * k,
          y = py * k,
          x0 = Math.min(Math.floor(x), g - 2),
          y0 = Math.min(Math.floor(y), g - 2),
          fx = x - x0,
          fy = y - y0;
        for (
          const [cell, w] of [[y0 * g + x0, (1 - fx) * (1 - fy)], [y0 * g + x0 + 1, fx * (1 - fy)], [
            (y0 + 1) * g + x0,
            (1 - fx) * fy,
          ], [(y0 + 1) * g + x0 + 1, fx * fy]]
        ) {
          d[cell * t + b[0]] += w * (1 - fb);
          d[cell * t + b[1]] += w * fb;
        }
      }
      // blurred by [1 2 1] / 4 along each side of the grid: a line drawn a cell off still meets its glyph's
      for (const step of [t, g * t]) {
        const c = d.slice();
        for (let i = 0; i < d.length; i++) {
          const at = Math.floor(i / step) % g;
          d[i] = (2 * c[i]! + c[at ? i - step : i]! + c[at < g - 1 ? i + step : i]!) / 4;
        }
      }
      for (let i = 0; i < d.length; i++) d[i] /= bones.length;
      return d;
    }
    /** Each cell's distance to the nearest point, by two chamfer passes (3 along, 4 across). */
    function distances(points: Iterable<number>, n: number) {
      const d = new Uint8Array(n * n).fill(255);
      for (const p of points) d[p] = 0;
      const relax = (i: number, j: number, cost: number) => {
        if (d[j] + cost < d[i]) d[i] = d[j] + cost;
      };
      for (let y = 0; y < n; y++) {
        for (let x = 0; x < n; x++) {
          const i = y * n + x;
          if (x > 0) relax(i, i - 1, 3);
          if (y > 0) {
            relax(i, i - n, 3);
            if (x > 0) relax(i, i - n - 1, 4);
            if (x < n - 1) relax(i, i - n + 1, 4);
          }
        }
      }
      for (let y = n - 1; y >= 0; y--) {
        for (let x = n - 1; x >= 0; x--) {
          const i = y * n + x;
          if (x < n - 1) relax(i, i + 1, 3);
          if (y < n - 1) {
            relax(i, i + n, 3);
            if (x < n - 1) relax(i, i + n + 1, 4);
            if (x > 0) relax(i, i + n - 1, 4);
          }
        }
      }
      return d;
    }
    /** The ink's pieces no wider or taller than `DRAW.dot` cells of the whole canvas: an `x` with two dots has two. */
    function dots(ink: Uint8Array, n: number) {
      const seen = new Uint8Array(n * n);
      let count = 0;
      for (let s = 0; s < n * n; s++) {
        if (!ink[s] || seen[s]) continue;
        const stack = [s], box = [n, n, 0, 0] as [number, number, number, number];
        seen[s] = 1;
        while (stack.length) {
          const i = stack.pop()!, x = i % n, y = (i - x) / n;
          box[0] = Math.min(box[0], x);
          box[1] = Math.min(box[1], y);
          box[2] = Math.max(box[2], x);
          box[3] = Math.max(box[3], y);
          for (let dy = -1; dy <= 1; dy++) {
            for (let dx = -1; dx <= 1; dx++) {
              const u = x + dx, v = y + dy, j = v * n + u;
              if (u >= 0 && v >= 0 && u < n && v < n && ink[j] && !seen[j]) {
                seen[j] = 1;
                stack.push(j);
              }
            }
          }
        }
        if (box[2] - box[0] < DRAW.dot && box[3] - box[1] < DRAW.dot) count++;
      }
      return count;
    }
    /** How far apart two centre-line spreads are: half the sum of their differences, 0 to 1. */
    function shape(a: Float32Array, b: Float32Array) {
      let share = 0;
      for (let i = 0; i < a.length; i++) share += Math.abs(a[i]! - b[i]!);
      return share / 2;
    }
    /** A cheap bound on `apart`, to pick the shapes worth measuring in full: how far the spreads and the aspects are. */
    function roughly(a: Feat, b: Feat) {
      return shape(a[6], b[6]) + DRAW.aspect * Math.abs(a[2] - b[2]) + loops(a[8], b[8]) / DRAW.orient;
    }
    /** How far `points` lie from the shape whose distance field is `field`: their mean, and the farthest one. */
    function gaps(points: ArrayLike<number> & Iterable<number>, field: ArrayLike<number>) {
      let sum = 0, far = 0;
      for (const p of points) {
        sum += field[p]!;
        far = Math.max(far, field[p]!);
      }
      return [sum / points.length, far] as const;
    }
    /** How far apart two shapes' features are: 0 for the same outline. */
    function apart([pa, da, aa, ka, sa, ea, ha, , oa]: Feat, [pb, db, ab, kb, sb, eb, hb, , ob]: Feat) {
      const [there, thereFar] = gaps(pa, db), [back, backFar] = gaps(pb, da);
      const edge = DRAW.outline * (there + back) / 3, bone = DRAW.stroke * (gaps(sa, eb)[0] + gaps(sb, ea)[0]) / 3;
      // the farthest point is a part one shape lacks (an arrow's head on a bar), which a mean hardly shows
      return (DRAW.either ? Math.min(edge, bone) : edge + bone) + Math.max(0, thereFar - DRAW.slack, backFar - DRAW.slack) / 3 + DRAW.aspect * Math.abs(aa - ab) +
        DRAW.dots * Math.min(3, Math.abs(ka - kb)) + DRAW.orient * shape(ha, hb) + loops(oa, ob);
    }
    /** How far apart two shapes' holes are: their numbers (relatively: 0 or 1 hole differ more than 3 or 4) and where they sit when both have some. */
    function loops(a: number[], b: number[]) {
      // a filled shape (a flag, a black square) shows no hole its drawn outline would: its holes say nothing
      if (a[3] > DRAW.solid || b[3] > DRAW.solid) return 0;
      return DRAW.holes * Math.abs(a[0] - b[0]) / Math.max(1, a[0], b[0]) +
        (a[0] && b[0] ? DRAW.where * Math.hypot(a[1] - b[1], a[2] - b[2]) : 0);
    }
    /** A bitmap symbol as a canvas: its pixels in the alpha channel, at its own size. */
    function bitmapCanvas({ w, h, bits }: Bitmap) {
      const c = mk(w, h), g = c.getContext('2d', { willReadFrequently: true })!, img = g.createImageData(w, h);
      for (let i = 0; i < w * h; i++) img.data[i * 4 + 3] = (bits[i >> 3]! >> (7 - (i & 7))) & 1 ? 255 : 0;
      g.putImageData(img, 0, 0);
      return c;
    }
    let fonts: { family: string; url: string | null }[] = [],
      rows: [number, string, number][] = [],
      bitmaps: Bitmap[] = [],
      feats: (Feat | null | undefined)[] = [],
      req: Req | null = null,
      deadline = 0,
      busy = false,
      sent = 0,
      spent = 0,
      part = [0, 1];
    const faces: Promise<unknown>[] = [];
    const face = (
      i: number,
    ) => (faces[i] ??= fonts[i]!.url == null
      ? Promise.resolve()
      : new FontFace(fonts[i]!.family, `url(${fonts[i]!.url})`).load().then((f) => {
        fontSet.add(f);
      }));
    /** A glyph drawn and measured: `ch` in the font `family`, or the bitmap `b` set as big as a font's glyph is, its longer side at DRAW.bitmap of the canvas. */
    function sample(family: string, ch: string, b?: Bitmap) {
      const g = (scratch.glyph ??= mk(DRAW.glyph, DRAW.glyph)),
        c = g.getContext('2d', { willReadFrequently: true })!;
      c.clearRect(0, 0, g.width, g.height);
      if (b) {
        const k = DRAW.glyph * DRAW.bitmap / Math.max(b.w, b.h);
        c.drawImage(bitmapCanvas(b), (g.width - b.w * k) / 2, (g.height - b.h * k) / 2, b.w * k, b.h * k);
      } else {Object.assign(c, {
          font: `${DRAW.glyph * 0.7}px "${family}"`,
          textAlign: 'center',
          textBaseline: 'middle',
        }).fillText(ch, g.width / 2, g.height / 2);}
      return features(g);
    }
    /** The glyphs of `list` (row numbers, all of one font) measured. */
    function measure(i: number, list: number[]) {
      for (const j of list) feats[j] = sample(fonts[i]!.family, rows[j]![1], bitmaps[rows[j]![2]]);
    }
    /** The wanted rows measured so far, ranked: `score` is the distance times the row's `mul` plus its `add`; a picture seen twice points at its first. */
    function rank(done: boolean) {
      const t = (sent = now());
      const { id, want, mul, add } = req!;
      let pool: number[] = [];
      for (let k = 0; k < want.length; k++) if (feats[want[k]]) pool.push(k);
      if (pool.length > DRAW.shortlist) {
        const bounds = pool.map((k): [number, number] => [k, closest(feats[want[k]!]!, roughly, DRAW.flip / DRAW.orient)]);
        pool = bounds.sort((a, b) => a[1] - b[1]).slice(0, DRAW.shortlist).map((a) => a[0]);
      }
      const best = pool.map((k): [number, number] => [want[k]!, closest(feats[want[k]!]!, apart, DRAW.flip) * mul[k]! + add[k]!]);
      best.sort((a, b) => a[1] - b[1]);
      const first = new Map(), head = new Int32Array(best.length);
      best.forEach(([i], k) => {
        head[k] = first.get(feats[i]![7]) ?? first.set(feats[i]![7], i).get(feats[i]![7])!;
      });
      const idx = Int32Array.from(best, (b) => b[0]), score = Float32Array.from(best, (b) => b[1]);
      post({
        type: 'ranked',
        id,
        idx,
        score,
        head,
        pending: !done && now() < deadline && want.some((i: number) => feats[i] === undefined),
      }, [idx.buffer, score.buffer, head.buffer]);
      spent = now() - t;
    }
    /** How far glyph `g` is from the drawing by `measure`: as drawn, or mirrored at `penalty` more
     * (an orientation misremembered: `\` for `/`, `⊃` for `⊂`). */
    function closest(g: Feat, measure: (a: Feat, b: Feat) => number, penalty: number) {
      let best = measure(req!.f, g);
      for (const f of req!.flips ?? []) best = Math.min(best, measure(f, g) + penalty);
      return best;
    }
    /** Measures what the request wants, a batch at a time, until all is or DRAW.refine has passed; every DRAW.again ms (or four times what a ranking took) it ranks again. */
    async function pump() {
      if (busy) return;
      busy = true;
      try {
        while (req && now() < deadline) {
          const todo = (req.want as Int32Array).filter((i) => feats[i] === undefined);
          if (!todo.length) break;
          const i = rows[todo[0]!]![0], batch = Array.from(todo.filter((j) => rows[j]![0] === i)).slice(0, DRAW.batch);
          try {
            await face(i);
            measure(i, batch);
          } catch {
            for (const j of batch) feats[j] = null;
          }
          if (now() - sent >= Math.max(DRAW.again, 4 * spent)) rank(false);
          await pause();
        }
      } finally {
        busy = false;
      }
      if (req) rank(true);
    }
    const on = (m: Rec) => {
      if (m.type === 'init') {
        ({ fonts, rows, bitmaps } = m), (part = m.part ?? [0, 1]), (feats = new Array(rows.length));
      } else if (m.type === 'tune') Object.assign(DRAW, m.draw);
      else if (m.type === 'stop') req = null;
      else if (m.type === 'match') {
        if (m.fresh || !req) deadline = now() + DRAW.refine;
        // this matcher's share of the rows: every n-th, so each font's glyphs are spread over the matchers
        const mine: number[] = [];
        m.want.forEach((j: number, k: number) => {
          if (j % part[1] === part[0]) mine.push(k);
        });
        req = {
          ...(m as Req),
          want: Int32Array.from(mine, (k) => m.want[k]),
          mul: Float32Array.from(mine, (k) => m.mul[k]),
          add: Float32Array.from(mine, (k) => m.add[k]),
        };
        for (const i of new Set<number>(m.want.filter((j: number) => feats[j] === undefined).map((j: number) => rows[j]![0]))) {
          face(i).catch(() => {});
        }
        rank(false);
        pump();
      }
    };
    return { on, features, apart, bitmapCanvas, sample };
  };
  /** `h` for a key while the pad shows, with whether a text field has it. On the document: after a click beside the fields
   * the keys go to no element of the dialog. */
  const onKey = (h: (e: KeyboardEvent, field: boolean) => void) =>
    document.addEventListener('keydown', (e) => {
      const modal = document.querySelector('dialog[open]:modal');
      if (e.defaultPrevented || !pad.getClientRects().length || modal && !modal.contains(pad)) return;
      h(e, !!(e.target as HTMLElement).matches?.('input:not([type=range]):not([type=checkbox]), textarea, [contenteditable]:not([contenteditable=false])'));
    });
  /** Stroke `st` drawn with the context's pen. */
  const inkStroke = (c: CanvasRenderingContext2D, st: Pt[]) => {
    c.beginPath();
    if (st.length === 1) {
      c.arc(st[0]![0]!, st[0]![1]!, DRAW.pen / 2, 0, 2 * Math.PI);
      c.fillStyle = c.strokeStyle;
      c.fill();
      return;
    }
    st.forEach((p, k) => (k ? c.lineTo(p[0]!, p[1]!) : c.moveTo(p[0]!, p[1]!)));
    c.stroke();
  };
  /** The pad's repaint, the formula mode's answer to a change of its ink, and the pad emptied, where they are set up. */
  let paintPad = () => {}, inkRead: ((ink: Pt[][]) => void) | null = null, inkClear = () => {};
  const mkDoc = (w: number, h: number) => Object.assign(document.createElement('canvas'), { width: w, height: h });
  const idle = () =>
    new Promise<void>((
      done,
    ) => ('requestIdleCallback' in self
      ? requestIdleCallback(() => done(), { timeout: 30 })
      : setTimeout(done, 0))
    );
  const local = engine(DRAW, mkDoc, (m) => arrive(m), document.fonts, idle, () => performance.now());
  const { features, apart, bitmapCanvas, sample } = local;
  // the matching runs in a worker; without one (no OffscreenCanvas, no fonts in workers) the same engine runs here, between frames
  // several workers share the glyphs, each its every n-th row; their rankings merge as they come
  const last: Record<string, Rec> = {};
  let workers: Worker[] = [];
  const send = (m: Rec) => {
    if (m.type === 'stop') delete last.match;
    else if (m.type !== 'tune') last[m.type] = m;
    if (workers.length) {
      workers.forEach((w, k) => w.postMessage(m.type === 'init' ? { ...m, part: [k, workers.length] } : m));
    } else local.on(m);
  };
  try {
    if (typeof OffscreenCanvas !== 'undefined' && self.Worker) {
      const code = `const e = (${engine})(${
        JSON.stringify(DRAW)
      }, (w, h) => new OffscreenCanvas(w, h), (m, t) => postMessage(m, t), self.fonts, () => new Promise((r) => setTimeout(r)), () => performance.now());\nonmessage = (v) => e.on(v.data);\npostMessage({ type: 'hello', ok: !!self.fonts && typeof FontFace === 'function' });`;
      const url = URL.createObjectURL(new Blob([code], { type: 'text/javascript' }));
      const n = Math.max(1, Math.min(DRAW.workers, (navigator.hardwareConcurrency ?? 2) - 1));
      const fail = () => {
        if (!workers.length) return;
        workers.forEach((w) => w.terminate());
        workers = [];
        for (const m of Object.values(last)) local.on(m);
      };
      workers = Array.from({ length: n }, (_, k) => {
        const w = new Worker(url);
        w.onmessage = (e) => (e.data.type === 'hello' ? e.data.ok || fail() : arrive({ ...e.data, part: k }));
        w.onerror = fail;
        return w;
      });
    }
  } catch {
    workers = [];
  }
  /** The symbol table; each font's glyphs are measured once a candidate in it is wanted. */
  async function symbolsLoad(): Promise<SymTable> {
    drawTable ??= fetch(`${base}${symbols}`).then((r) => r.json()).then(
      async ({ fonts, rows, glyphs, weight, categories = [], kinds = {} }: { fonts: string[]; rows: [number, string, string, string, number, string, number | null][]; glyphs: string; weight: Record<string, number>; categories?: string[]; kinds?: Record<string, number> }) => {
        // symbols no font sets are the last "font"
        const bitmaps = await self.satexDraw.bitmaps(`${base}${glyphs}`);
        const kept = rows.filter((r) => r[6] == null || !blank(bitmaps[r[6]]!));
        return {
          weight,
          bitmaps,
          blanks: rows.length - kept.length,
          categories,
          fonts: [...fonts.map((url, i): SymFont => ({ family: `satex-sym-${i}`, url, ready: null })), {
            bitmaps: true,
            ready: null,
          } as SymFont],
          rows: kept.map(([code, name, cls, about, font, pkg, bitmap], i): Sym => ({
            ch: bitmap == null ? String.fromCodePoint(code) : `#${bitmap}`,
            code,
            name,
            cls,
            about,
            pkg,
            i,
            cat: categories[kinds[name]!],
            bm: bitmap ?? -1,
            bitmap: bitmap == null ? undefined : bitmaps[bitmap],
            font: bitmap == null ? font : fonts.length,
            // the name, its camel-case words (`faSkullCrossbones`: fa skull crossbones) and what it is
            text: `${name.replace(/^\\/, '')} ${
              name.replace(/^\\/, '').replace(/([a-z])([A-Z])/g, '$1 $2')
            } ${about ?? ''}`.toLowerCase().replace(/[-_{}]/g, ' '),
          })),
        };
      },
    ).then((t) => {
      const fonted = new Set(t.rows.filter((s) => !s.bitmap).map((s) => s.pkg));
      for (const s of t.rows) {
        if (!fonted.has(s.pkg) && (t.weight?.[s.pkg] ?? 0) < DRAW.trusted) pictured.add(s.pkg);
      }
      totals(t, t.rows.length, false);
      categoriesShow(t);
      send({
        type: 'init',
        fonts: t.fonts.map((f) => ({
          family: f.family,
          url: f.bitmaps ? null : new URL(`${base}${f.url}`, location.href).href,
        })),
        rows: t.rows.map((s) => [s.font, s.ch, s.bm]),
        bitmaps: t.bitmaps,
      });
      return t;
    }).catch((e) => ({ fonts: [], rows: [], error: String(e?.message ?? e) }) as unknown as SymTable);
    return drawTable;
  }
  /** A font's face, loaded once: rows drawn in it show their glyphs as soon as it is in. */
  function faceReady(table: SymTable, i: number) {
    const font = table.fonts[i]!;
    if (font.bitmaps) return Promise.resolve();
    font.face ??= new FontFace(font.family, `url(${base}${font.url})`).load().then((face) => {
      document.fonts.add(face);
      return face;
    });
    return font.face;
  }
  /** A row's glyph: its character in its font, or its bitmap as the mask of a box in the text colour. */
  const glyph = (s: Sym, table: SymTable) => {
    if (!s.bitmap) {
      return `<span class="draw-glyph" style="font-family: '${table.fonts[s.font]!.family}'">${
        esc(s.ch)
      }</span>`;
    }
    s.url ??= bitmapCanvas(s.bitmap).toDataURL();
    return `<span class="draw-glyph draw-bmp" style="--bmp: url(${s.url})" role="img" aria-label="${
      esc(s.name)
    }"></span>`;
  };
  /** Plain symbols over the styled copies of alphabets (math alphanumerics) and over icons. */
  // a math alphabet's variant (`\mbfsansalpha`) ranks after the letter itself (`\alpha`, set from the same block)
  // a math alphabet's letters (`\mbfsansf`, `\Bbbf`), named apart from the letter they restyle
  const ALPHABET = /^\\(?:m(?:up|it|bf|sans|tt|scr|frak|bb)+|Bbb)(?=[A-Za-z])/;
  // a letter or digit one can type ranks after the symbols: no one draws an `L` to find it
  const prior = (
    s: Sym,
  ) => (/^[A-Za-z0-9]$/.test(s.ch)
    ? DRAW.typed
    : ALPHABET.test(s.name)
    ? DRAW.variant
    : s.cls === 'icon'
    ? DRAW.icon
    : s.bitmap
    ? DRAW.plain + (s.name.includes('{') ? DRAW.call : 0)
    : 0);
  /** Whether `s` is LaTeX's own: a command of it (`\\alpha`, `\\{`) or a character typed as itself (`+`, `<`), not a letter or digit. */
  const everyday = (s: Sym) => s.pkg === 'kernel' && /^(\\[a-z]+|\\[^a-z]|[^a-z0-9\\])$/i.test(s.name);
  /** Whether `s` needs nothing more loaded: a name in force, or a character typed as itself. */
  const ready = (s: Sym, force: Set<string>) => force.has(s.name) || !s.name.startsWith('\\');
  const drawKind = (s: Sym) => (s.cls === 'alpha' ? 'letter' : 'symbol');
  /** Whether `s` is of the kind the filter asks: a letter, a symbol, or one of the symbol list's categories. */
  const kindMatches = (s: Sym, kind: string) => {
    if (!kind) return true;
    if (kind.startsWith('cat:')) return s.cat === kind.slice(4);
    return drawKind(s) === kind;
  };
  /** How many pixels of a bitmap are set. */
  const inked = (b: Bitmap) => b.bits.reduce((n, byte) => n + POPCOUNT[byte]!, 0);
  const POPCOUNT = Uint8Array.from({ length: 256 }, (_, k) => k.toString(2).replaceAll('0', '').length);
  /** A bitmap that missed its symbol when cut from the list's page: a speck, or a sliver thinner than its length. */
  const blank = (b: Bitmap) => {
    const ink = inked(b);
    return ink < DRAW.speck || (Math.min(b.w, b.h) <= 2 && ink < Math.max(b.w, b.h));
  };
  /** The symbol list's categories as further kinds in the kind filter, by name; none of fewer than DRAW.kinds symbols. */
  function categoriesShow(table: SymTable) {
    const count = new Map<string, number>();
    for (const s of table.rows) if (s.cat) count.set(s.cat, (count.get(s.cat) ?? 0) + 1);
    const select = root.querySelector<HTMLElement>('#draw-filters')?.querySelector<HTMLSelectElement>('select[data-f="kind"]');
    if (!select || !count.size) return;
    const kept = [...count].filter(([, n]) => n >= DRAW.kinds);
    const options = kept.sort((a, b) => a[0].localeCompare(b[0], 'en')).map(([c, n]) =>
      `<option value="cat:${esc(c)}">${esc(c)} (${n})</option>`
    );
    select.insertAdjacentHTML(
      'beforeend',
      `<optgroup label="symbol list category">${options.join('')}</optgroup>`,
    );
    select.value = drawFilter.kind;
  }
  const drawMode = (s: Sym) => (s.cls === 'icon' || s.cls === 'text' || s.cls === 'other' ? 'text' : 'math');
  /** The `@` filters of the search, as the settings dialog's: name -> [what it lets through, test of a symbol by its value]. */
  const SEARCH_FILTERS: Record<string, [string, (s: Sym, v: string) => boolean]> = {
    math: ['math mode', (s) => drawMode(s) === 'math'],
    text: ['text mode', (s) => drawMode(s) === 'text'],
    symbol: ['symbols', (s) => drawKind(s) === 'symbol'],
    letter: ['letters', (s) => drawKind(s) === 'letter'],
    pixel: ['pictures, no font', (s) => !!s.bitmap],
    font: ['set by a font', (s) => !s.bitmap],
    pkg: ['one package, as in @pkg:amssymb', (s, v) => packageNamed(s.pkg, [v])],
    cat: ['a symbol list category, as in @cat:arrows', (s, v) => !!s.cat && s.cat.toLowerCase().includes(v)],
  };
  /** The search text as plain words and the tests of its `@name` or `@name:value` filters; an unknown filter stays a word. */
  function searchParse(text: string) {
    const tests: ((s: Sym) => boolean)[] = [], words: string[] = [];
    for (const w of text.trim().toLowerCase().split(/\s+/).filter(Boolean)) {
      const [, name = '', value = ''] = w.match(/^@([a-z]+)(?::(.*))?$/) ?? [];
      const f = SEARCH_FILTERS[name];
      if (f && (value || !['pkg', 'cat'].includes(name))) tests.push((s) => f[1](s, value));
      else words.push(...searchWords(w));
    }
    return { words, tests };
  }
  /** The filters the last word of the search (one that starts with `@`) completes to, with what each does. */
  function searchHints(text: string): string[][] {
    const typing = text.match(/(?:^|\s)(@\S*)$/)?.[1]?.toLowerCase();
    if (typing == null) return [];
    return Object.entries(SEARCH_FILTERS).map(([n, [about]]) => [`@${n}${['pkg', 'cat'].includes(n) ? ':' : ''}`, about])
      .filter(([f]) => f.startsWith(typing) && f !== typing);
  }
  const searchShow = () => {
    const hints = searchHints($<HTMLInputElement>('draw-search').value);
    $('draw-hints').hidden = !hints.length;
    $('draw-hints').innerHTML = hints.map(([f, about]) => `<button type="button" class="lib-kind" data-filter="${esc(f)}" title="${esc(about)}">${esc(f)}</button>`).join('');
  };
  /** Whether every word of the search names the package: inside its name, or (from four letters) spread over it. */
  const packageNamed = (pkg: string, words: string[]) => {
    const p = pkg.toLowerCase().replace(/\.cls$/, ''),
      spread = (w: string) => {
        let i = 0;
        for (const c of p) if (c === w[i]) i++;
        return i === w.length;
      };
    return words.every((w) => p.includes(w) || (w.length > 3 && spread(w)));
  };
  /** The packages' list: each with its count of symbols, a box to leave it out; all or none at once. */
  function packagesShow(table: SymTable) {
    const counts = new Map<string, number>();
    for (const s of table.rows) counts.set(s.pkg, (counts.get(s.pkg) ?? 0) + 1);
    const list = [...counts].sort((a, b) => a[0].localeCompare(b[0], 'en', { sensitivity: 'base' }));
    $('draw-pkgs').textContent = 'packages';
    $('draw-pkgs').title = `${list.filter(([p]) => used(p)).length} of ${list.length} package${list.length === 1 ? '' : 's'} searched`;
    $('draw-pkg-list').innerHTML =
      `<div class="draw-pkg-all"><button type="button" class="ghost small" data-all="1">all</button><button type="button" class="ghost small" data-all="0">none</button></div>` +
      list.map(([p, n]) =>
        `<label><input type="checkbox" data-pkg="${esc(p)}"${used(p) ? ' checked' : ''}> ${esc(p)} <b>${
          n.toLocaleString('en')
        }</b> <a class="draw-ctan" href="${esc(ctan(p))}" target="_blank" rel="noopener" title="${
          esc(p)
        } on CTAN" aria-label="${esc(p)} on CTAN">↗</a></label>`
      ).join('');
  }
  // the table's size, matches and recognition time, beside the pad's buttons
  let meta = ['', ''], took = '';
  const total = $('draw-total');
  const metaShow = () => {
    total.textContent = [...meta, took].filter(Boolean).join(' · ');
  };
  /** The table's size, and how many symbols the filters leave. */
  function totals(table: SymTable, shown: number, searched: boolean) {
    packagesShow(table);
    const pkgs = new Set(table.rows.map((s) => s.pkg)), on = [...pkgs].filter(used).length;
    const short = (n: number) => (n >= 1e4 ? `${Math.round(n / 1e3)}k` : n.toLocaleString('en'));
    const of = shown < table.rows.length
      ? `${short(shown)} of ${short(table.rows.length)}`
      : short(table.rows.length);
    meta = [
      `${of} symbols · ${on < pkgs.size ? `${on} of ${pkgs.size}` : pkgs.size} package${pkgs.size === 1 ? '' : 's'}`,
      searched ? `${short(shown)} ${shown === 1 ? 'match' : 'matches'}` : '',
    ];
    metaShow();
  }
  let matching = 0, started = 0, limit = DRAW.shown, current: Current | null = null, result: Answer | null = null;
  /** The candidates for the drawing and the search: what the filters and the words leave is sent to the matcher,
   * which answers best first now and again as more glyphs are measured. */
  async function drawMatch(fresh = true) {
    // in a formula, the list is for the symbol chosen in it
    const from = formulaSign?.() ?? pad, mine = fresh ? ++matching : matching, list = $('draw-list'), f = features(from);
    const flips = f ? [mirrored(from, -1, 1), mirrored(from, 1, -1)] : [];
    // the list shown is another drawing's until its match renders (the first one waits for the symbols to load)
    if (f && fresh) list.classList.add('refining');
    const { words, tests } = searchParse($<HTMLInputElement>('draw-search').value);
    if (fresh) {
      started = performance.now();
      limit = DRAW.more;
    }
    // every package's symbols show at once: the document's names, which wait for its run, follow
    const asked = inForce(), table = await symbolsLoad();
    let names: string[][] | null = drawFilter.from === 'all' ? await Promise.race([asked, Promise.resolve(null)]) : await asked;
    if (names === null) {
      names = [];
      asked.then(() => { mine === matching && drawMatch(false); });
    }
    if (mine !== matching) return;
    if (!table.rows.length) {
      list.innerHTML = `<li class="muted">The symbols did not load${
        table.error ? `: ${esc(table.error)}` : ''
      }. Reload the page to try again.</li>`;
      return;
    }
    // "this document": the names in force in its run, nothing a package it does not load defines
    const source = new Map(names as [string, string][]), force = new Set(source.keys());
    const ranked = new Map<Sym, number>();
    const wanted = table.rows.filter((s) => {
      if (drawFilter.from !== 'all' && !force.has(s.name)) return false;
      if (!used(s.pkg)) return false;
      if (!kindMatches(s, drawFilter.kind) || (drawFilter.mode && drawMode(s) !== drawFilter.mode)) {
        return false;
      }
      if (drawFilter.shape && (drawFilter.shape === 'pixel') !== !!s.bitmap) return false;
      if (!tests.every((t) => t(s))) return false;
      // within a rank the more relied-on package first; browsing puts plain characters and pictures last
      const known = table.weight?.[s.pkg] ?? 0,
        plain = (s.code > 32 && s.code < 128 ? 1 : 0) + (s.bitmap ? 0.6 : 0);
      const hit = words.length ? nameRank(s, words) ?? (packageNamed(s.pkg, words) ? 3 : null) : null;
      const r = words.length ? (hit == null ? null : hit - known / 2) : f ? 0 : 1 - known + plain;
      if (r == null) return false;
      ranked.set(s, r);
      return true;
    });
    totals(table, wanted.length, words.length > 0);
    current = { id: mine, table, wanted, ranked, source, force, words, f };
    result = null;
    if (!f) {
      // no drawing: the matchers drop what they still measure for the last one
      send({ type: 'stop' });
      render();
      return;
    }
    // the more a package is relied on (build.py `established`), the lower its symbols score
    // the more packages and names set a glyph, the more it is used: a little lower for each, up to five
    const setters =
      (table.setters ??= table.rows.reduce((m, x) => m.set(x.ch, (m.get(x.ch) ?? 0) + 1), new Map<string, number>()));
    const trust = (s: Sym) =>
      (1 - DRAW.known * (table.weight?.[s.pkg] ?? 0)) *
      (everyday(s) ? DRAW.everyday : 1) *
      (1 - DRAW.alias * Math.min(5, (setters.get(s.ch) ?? 1) - 1));
    // a picture scores half again worse: a font's glyph of the shape wins
    const cost = (s: Sym): [number, number] => [
      (ready(s, force) ? 1 : DRAW.foreign) * (s.bitmap ? DRAW.pixel : 1) * trust(s),
      (ranked.get(s)! * 0.05 + prior(s)) * trust(s),
    ];
    current.cost = cost;
    current.hands = new Map(handsMeasured().map(([ch, hands]) => [ch, Math.min(...hands.map((h) => apart(f, h)))]));
    // the established packages' symbols are measured first, so they show at once
    const first = wanted.map((s, k): [Sym, number, number] => [s, -(table.weight?.[s.pkg] ?? 0), k]).sort((a, b) =>
      a[1] - b[1] || a[2] - b[2]
    ).map((a) => a[0]);
    send({
      type: 'match',
      id: mine,
      fresh,
      f,
      flips,
      want: Int32Array.from(first, (s) => s.i),
      mul: Float32Array.from(first, (s) => cost(s)[0]),
      add: Float32Array.from(first, (s) => cost(s)[1]),
    });
  }
  /** The features of `canvas` mirrored: `sx` -1 left to right, `sy` -1 top to bottom. */
  function mirrored(canvas: Canvas, sx: number, sy: number) {
    const m = mkDoc(canvas.width, canvas.height), g = m.getContext('2d', { willReadFrequently: true })!;
    g.setTransform(sx, 0, 0, sy, sx < 0 ? canvas.width : 0, sy < 0 ? canvas.height : 0);
    g.drawImage(canvas, 0, 0);
    return features(m);
  }
  /** HANDS drawn and measured, once. */
  let measuredHands: [string, Feat[]][] | null = null;
  const handsMeasured = () =>
    measuredHands ??= Object.entries(HANDS).map(([ch, forms]): [string, Feat[]] => [ch, forms.map((form) => {
      const c = mkDoc(DRAW.glyph, DRAW.glyph), g = c.getContext('2d', { willReadFrequently: true })!;
      const at = (k: number, text: string) => 10 + (text.charCodeAt(k) - 97) * (DRAW.glyph - 20) / 19;
      Object.assign(g, { lineWidth: 5, lineCap: 'round', lineJoin: 'round' }).beginPath();
      for (const stroke of form.split(' ')) {
        // through the points' midpoints, each point the bend between two
        g.moveTo(at(0, stroke), at(1, stroke));
        for (let k = 2; k + 3 < stroke.length; k += 2) {
          const x = at(k, stroke), y = at(k + 1, stroke);
          g.quadraticCurveTo(x, y, (x + at(k + 2, stroke)) / 2, (y + at(k + 3, stroke)) / 2);
        }
        g.lineTo(at(stroke.length - 2, stroke), at(stroke.length - 1, stroke));
      }
      g.stroke();
      return features(c)!;
    })]);
  /** Row `i`'s score, or that of its letter written by hand where the drawing is nearer to it. */
  const byHand = (i: number, score: number) => {
    const { table, hands, cost } = current!, s = table.rows[i]!;
    const d = everyday(s) ? hands?.get(s.ch) ?? hands?.get(s.ch.normalize('NFKC')) : undefined;
    if (d === undefined) return score;
    const [mul, add] = cost!(s);
    return Math.min(score, d * mul + add);
  };
  /** The matcher's answer for the latest request: shown unless it is older. */
  const shares = new Map<string | number, any>();
  function arrive(m: Rec) {
    if (m.type !== 'ranked' || m.id !== current?.id) return;
    if (shares.get('id') !== m.id) {
      shares.clear();
      shares.set('id', m.id);
    }
    shares.set(m.part ?? 0, m);
    // the workers' shares as one ranking, best first
    const all = [...shares.values()].filter((x) => typeof x === 'object');
    const order = all.flatMap((x) => Array.from<number, number[]>(x.idx, (i, k) => [i, byHand(i, x.score[k]), x.head[k]])).sort((a, b) =>
      a[1] - b[1]
    );
    // the first row of a picture leads it, also where the hand moved a later one up
    const lead = new Map<number, number>();
    for (const o of order) o[2] = lead.get(o[2]!) ?? lead.set(o[2]!, o[0]!).get(o[2]!)!;
    result = {
      id: m.id,
      idx: Int32Array.from(order, (o) => o[0]),
      score: Float32Array.from(order, (o) => o[1]),
      head: Int32Array.from(order, (o) => o[2]),
      pending: all.length < Math.max(1, workers.length) || all.some((x) => x.pending),
    };
    render();
  }
  /** The list ends at the window's bottom (or the widget's, if it ends sooner) and scrolls inside: "show more" stays in view. */
  const fit = () => {
    const list = $('draw-list'),
      top = list.getBoundingClientRect().top,
      bottom = Math.min(innerHeight, root.getBoundingClientRect().bottom);
    list.style.maxHeight = `${Math.max(DRAW.least * 8, bottom - top - 8)}px`;
  };
  addEventListener('resize', fit);
  // a letter's own forms: its name, upright and italic (`\lambda`, `\muplambda`); any other prefix
  // (`\mbf`, `\Bbb`, `\text`, `\var`) makes a style or a variant
  const plainStyle = (name: string) => name.replace(/^\\(?:mup|mit)?/, '') === kin(name, false);
  /** How far apart two listed rows look, or null while either is not measured. */
  const lookDistance = (a: LookRow, b: LookRow) => (a.l && b.l ? apart(a.l, b.l) : null);
  /** Whether `row` joins the row `lead` leads: a glyph that looks the same, a letter's own forms,
   * or a name of the same stem (case and doubling aside) that looks near; both measured. */
  const belongs = (lead: LookRow, row: LookRow) => {
    const d = lookDistance(lead, row);
    if (d !== null && d < DRAW.same) return true;
    if (lead.stem === row.stem && lead.plain && row.plain) return true;
    if (d === null || (lead.stem !== row.stem && lead.key !== row.key)) return false;
    return d < DRAW.akin;
  };
  /** A package's CTAN page: the kernel's is latex-base, a TikZ library's that of pgf. */
  const ctan = (p: string) =>
    `https://ctan.org/pkg/${
      p === 'kernel' ? 'latex-base' : p.replace(/^tikzlibrary.*/, 'pgf').replace(/\.(cls|sty|code\.tex)$/, '')
    }`;
  const useLine = (pkg: string) => `\\usepackage{${pkg.replace(/\.cls$/, '')}}`;
  const pkgLink = (p: string) => `<a href="${esc(ctan(p))}" target="_blank" rel="noopener">${esc(p)}</a>`;
  /** A name's stem: no alphabet, `var`, side or size prefix, case, doubling or plural (`\upuparrows`, `\Uparrow`: uparrow). */
  const kin = (name: string, fold = true) =>
    name.replace(ALPHABET, '\\').replace(/^\\/, '').replace(/^(?:var|big|small|text|math)+(?=[a-z])/i, '')
      .replace(/\{.*$/, '').replace(/^./, (c) => (fold ? c.toLowerCase() : c)).replace(/^(.{2,}?)\1/, '$1')
      .replace(/(?<=..)s$/, '');
  // each listed glyph measured here as well, once its font is in, to find the rows that look alike
  const looks = new Map<number, Feat | null | undefined>();
  let soon = 0;
  const look = (s: Sym, table: SymTable) => {
    if (!looks.has(s.i)) {
      looks.set(s.i, null);
      faceReady(table, s.font).then(() => {
        looks.set(s.i, sample(table.fonts[s.font]!.family, s.ch, s.bitmap));
        soon ||= requestAnimationFrame(() => {
          soon = 0;
          if (current) render();
        });
      }).catch(() => {});
    }
    return looks.get(s.i);
  };
  /** The ranking as rows, best first. */
  function rankedRows(table: SymTable): Ranked[] {
    return Array.from(result!.idx, (i, k) => ({ s: table.rows[i]!, i, head: result!.head[k]!, score: result!.score[k]! }));
  }
  /** The rows of the groups worth showing: the first DRAW.least groups, then those whose lead scores within DRAW.within.
   * The bound is absolute, so a symbol shows by how near it is, never by what else the packages chosen bring;
   * a group's members show with it, however far each one alone. */
  function nearEnough(best: Ranked[]) {
    const leads = new Map<number, boolean>();
    for (const b of best) if (b.head === b.i) leads.set(b.i, leads.size < DRAW.least || b.score <= DRAW.within);
    return best.filter((b) => leads.get(b.head));
  }
  /** A symbol's name keys, worked out once: its stem with and without case (`kin`), and whether it is a letter's own form. */
  const nameKeys = (s: Sym) => (s.keys ??= { key: kin(s.name), stem: kin(s.name, false), plain: plainStyle(s.name) });
  /** Rows of one picture follow its first, and so do its look-alikes (`belongs`); the first 3 × limit are measured for it.
   * A row is only held against the leads it could join: the measured ones, and those of its stem. */
  function joinLookAlikes(best: Ranked[], table: SymTable) {
    const measuredLeads: LookRow[] = [], byStem = new Map<string, LookRow[]>();
    let measured = 0, order = 0;
    return best.map((b) => {
      if (b.head !== b.i) return b;
      const l = measured++ < 3 * limit ? look(b.s, table) : null;
      const row: LookRow = { i: b.i, ...nameKeys(b.s), l, order: order++ };
      const stemLeads = byStem.get(row.stem) ?? [];
      const candidates = l ? [...measuredLeads, ...stemLeads] : stemLeads;
      const lead = candidates.filter((a) => belongs(a, row)).sort((a, c) => a.order - c.order)[0];
      if (lead) {
        // a group holding a letter's own form takes its other forms too
        if (row.plain && lead.stem === row.stem) lead.plain = true;
        return { ...b, head: lead.i };
      }
      if (l) measuredLeads.push(row);
      byStem.set(row.stem, [...stemLeads, row]);
      return b;
    });
  }
  /** A row's names, each with the symbols that set it: the row's own name first, then the name in force,
   * then the most relied-on package's, then the shortest. Its own name is one of its glyph, or one whose
   * stem keeps the case (`\beta` for `\mupbeta`, never `\uparrow` for `⇑`). */
  function namesOf(s: Sym, twins: Sym[], wanted: Sym[], table: SymTable, force: Set<string>) {
    const chs = new Set([s, ...twins].map((x) => x.ch));
    const own = (x: Sym) => x.ch === s.ch || nameKeys(x).stem === nameKeys(s).stem;
    const weight = (x: Sym) => table.weight?.[x.pkg] ?? 0;
    current!.byCh ??= Map.groupBy(wanted, (x) => x.ch);
    const all = [...chs].flatMap((ch) => current!.byCh!.get(ch) ?? []);
    all.sort((a, b) =>
      +own(b) - +own(a) || +force.has(b.name) - +force.has(a.name) || weight(b) - weight(a) ||
      a.name.length - b.name.length
    );
    return [...Map.groupBy(all, (x) => x.name).values()];
  }
  /** The HTML of the list's rows, for one rendering. */
  function rowView(table: SymTable, source: Map<string, string>, force: Set<string>) {
    const icon = (ICON as Record<string, string>)[label] ?? ICON.Insert;
    const from = (x: Sym) => source.get(x.name) ?? x.pkg;
    const missing = (x: Sym) => doc && !ready(x, force);
    const off = (x: Sym) => (missing(x) ? ' draw-off' : '');
    const loaded = (pkg: string) => [...source.values()].includes(pkg) || pkg === 'kernel';
    const button = (cls: string, attrs: string, title: string, body: string) =>
      `<button type="button" class="pill ${cls}"${attrs} title="${esc(title)}" aria-label="${
        esc(title)
      }">${body}</button>`;
    const chip = (x: Sym) => {
      if (force.has(x.name)) {
        return `<code class="cs-ref" data-cs="${esc(x.name)}" tabindex="0">${esc(x.name)}</code>`;
      }
      return `<code class="draw-name${off(x)}" data-sym="${x.i}" tabindex="0">${esc(x.name)}</code>`;
    };
    // a name's packages: the first three, then how many more
    const pkgs = (xs: Sym[]) => {
      const p = [...new Set(xs.map(from))];
      const more = p.length > 3 ? ` +${p.length - 3}` : '';
      return p.slice(0, 3).map((x) => pkgLink(x)).join(', ') + more;
    };
    const put = (x: Sym, title = `${label} ${x.name}`, body = icon, extra = '') =>
      button('draw-put', ` data-name="${esc(x.name)}" data-pkg="${esc(from(x))}"${extra}`, title, body);
    const like = (x: Sym) =>
      button('draw-like', ` data-like="${x.i}"`, `Symbols that look like ${x.name}`, ICON.like);
    // the packages that draw the name visibly apart, each glyph labelled with its package
    const fonts = (xs: Sym[]) => {
      const shown = [look(xs[0], table)];
      const apartFromShown = (x: Sym) => {
        const l = look(x, table);
        if (!l || !shown[0] || shown.some((m) => m && apart(m, l) < DRAW.same)) return false;
        shown.push(l);
        return true;
      };
      const labelled = (x: Sym) =>
        glyph(x, table).replace(
          'class="draw-glyph',
          `title="${esc(`${x.name} in ${from(x)}`)}" class="draw-glyph`,
        );
      return `<span class="draw-fonts">${
        xs.slice(1).filter(apartFromShown).slice(0, DRAW.fonts).map(labelled).join('')
      }</span>`;
    };
    const category = (xs: Sym[]) => {
      const cat = xs.find((x) => x.cat)?.cat;
      if (!cat) return '';
      const title = `its table in the Comprehensive LaTeX Symbol List: show only ${cat}`;
      return `<button type="button" class="draw-cat" data-cat="${esc(cat)}" title="${esc(title)}">${esc(cat)}</button>`;
    };
    // a row's buttons; where the list is narrow, behind one toggle (style.css) that shows them
    const actions = (buttons: string) => {
      const toggle = '<button type="button" class="pill draw-acts-toggle" aria-expanded="false" ' +
        'title="Actions" aria-label="Actions">⋯</button>';
      return `<span class="draw-acts">${toggle}${buttons}</span>`;
    };
    const variant = (xs: Sym[], hidden: boolean) => {
      const x = xs[0];
      const note = missing(x) ? ', not loaded' : '';
      const where = `<span class="lib-pkg${off(x)}">${pkgs(xs)}${note}</span>`;
      const what = `<span class="draw-what">${chip(x)}${where}${fonts(xs)}</span>`;
      const acts = actions(like(x) + put(x));
      return `<li${hidden ? ' hidden' : ''}>${glyph(x, table)}${what}${acts}</li>`;
    };
    // the row's other names of its glyph: behind a pill, the first DRAW.few at once
    const aliasList = (aliases: Sym[][]) => {
      const rest = aliases.length - DRAW.few;
      const restButton = `<button type="button" class="ghost small" data-rest="1">show ${rest} more</button>`;
      const more = rest > 0 ? `<li class="draw-more-rest">${restButton}</li>` : '';
      const items = aliases.map((xs, k) => variant(xs, k >= DRAW.few)).join('');
      return `<ul class="draw-more" hidden>${items}${more}</ul>`;
    };
    const aliasPill = (aliases: Sym[][]) => {
      const title = aliases.map((xs) => `${xs[0].name} (${[...new Set(xs.map(from))].join(', ')})`).join(
        '\n',
      );
      const text = `+${plural(aliases.length, 'alias')}`;
      return `<button type="button" class="draw-more-pill" aria-expanded="false" title="${
        esc(title)
      }">${text}</button>`;
    };
    // its look-alikes: their glyphs in a strip under it, each opening its name, packages and buttons
    const alikeStrip = (alike: Sym[][], s: Sym) => {
      // the closest first, DRAW.few at once and the rest behind a "…"
      const l0 = look(s, table), gap = (xs: Sym[]) => (l0 && look(xs[0]!, table) ? apart(l0, look(xs[0]!, table)!) : Infinity);
      alike = alike.map((xs): [Sym[], number] => [xs, gap(xs)]).sort((a, b) => a[1] - b[1]).map(([xs]) => xs);
      const tip = (xs: Sym[]) => `${xs[0].name} (${[...new Set(xs.map(from))].join(', ')})`;
      const button = (xs: Sym[], k: number) => {
        const name = `<span class="draw-alike-name">${esc(xs[0].name)}</span>`;
        const attrs = `data-alike="${k}" aria-pressed="false" title="${esc(`${tip(xs)}: copy`)}"`;
        const hidden = k >= DRAW.few ? ' hidden' : '';
        return `<button type="button" class="draw-alike-glyph" ${attrs}${hidden}>${glyph(xs[0], table)}${name}</button>`;
      };
      const rest = alike.length - DRAW.few;
      const more = rest > 0
        ? `<button type="button" class="draw-alike-glyph draw-alike-rest" data-alike-rest="1" title="${rest} more" aria-label="${rest} more">…</button>`
        : '';
      const info = alike.map((xs, k) => variant(xs, true).replace('<li', `<li data-k="${k}"`)).join('');
      return { strip: `<span class="draw-alike">${alike.map(button).join('')}${more}</span>`, info: `<ul class="draw-more draw-alike-info">${info}</ul>` };
    };
    // under the name, one line for both: the name's glyphs in other packages, then its look-alikes
    const under = (fontGlyphs: string, strip: string) => {
      if (!fontGlyphs.includes('draw-glyph') && !strip) return '';
      return `<div class="draw-under">${fontGlyphs}${strip}</div>`;
    };
    const row = (s: Sym, [[main, ...same], ...others]: [Sym[], ...Sym[][]]) => {
      const mine = [main, ...same];
      const aliases = others.filter((xs) => xs[0].ch === s.ch);
      const alike = others.filter((xs) => xs[0].ch !== s.ch);
      const pkg = from(main);
      const use = useLine(pkg);
      const pxTitle = 'a picture from the symbol list: no font sets it';
      const px = s.bitmap ? `<span class="draw-px" title="${pxTitle}">px</span>` : '';
      const where = missing(main) ? `not loaded: ${use}` : mine.map(from).join(', ');
      const pkgSpan = `<span class="lib-pkg${off(main)}" title="${esc(where)}">${pkgs(mine)}</span>`;
      const pill = aliases.length ? aliasPill(aliases) : '';
      const what = `<span class="draw-what">${chip(main)}${px}${pkgSpan}${category(mine)}${pill}</span>`;
      const needsUse = usepackage && !force.has(main.name) && !loaded(pkg);
      const withUse = needsUse
        ? put(main, `${label} ${main.name} with ${use}`, ICON.package, ` data-use="${esc(use)}"`)
        : '';
      const acts = actions(like(main) + put(main) + withUse);
      const { strip = '', info = '' } = alike.length ? alikeStrip(alike, s) : {};
      const below = under(fonts(mine), strip) + (aliases.length ? aliasList(aliases) : '') + info;
      return `<li class="draw-row" tabindex="-1">${glyph(s, table)}${what}${acts}${below}</li>`;
    };
    return { row };
  }
  /** The list: one row per picture, best first, from the latest ranking. */
  function render() {
    const { id: mine, table, wanted, ranked, source, force, words, f } = current!;
    const list = $('draw-list');
    let best: Ranked[];
    if (f) {
      // nothing measured yet: the list stays as it was
      if (!result || (!result.idx.length && result.pending)) return;
      best = rankedRows(table);
    } else {
      best = wanted.map((s) => ({ s, i: s.i, head: s.i, score: ranked.get(s)! + s.name.length / 100 }));
      best.sort((a, b) => a.score - b.score);
    }
    best = joinLookAlikes(best, table);
    if (f) best = nearEnough(best);
    const twins = new Map<number, Sym[]>();
    for (const { s, i, head } of best) if (head !== i) twins.set(head, [...(twins.get(head) ?? []), s]);
    const view = rowView(table, source, force);
    const seen = new Set<string>(), shownFonts = new Set<number>();
    const rows: string[] = [];
    let glyphs = 0;
    for (const { s, i, head } of best) {
      if (head !== i || seen.has(s.ch)) continue;
      seen.add(s.ch);
      if (glyphs++ >= limit) continue;
      const names = namesOf(s, twins.get(i) ?? [], wanted, table, force);
      for (const x of names.flat()) shownFonts.add(x.font);
      rows.push(view.row(s, names as [Sym[], ...Sym[][]]));
    }
    if (glyphs > limit) {
      rows.push(
        `<li class="draw-row-more"><button type="button" class="ghost small" data-more="1">show ${
          Math.min(DRAW.more, glyphs - limit)
        } more${words.length ? ` of ${glyphs.toLocaleString('en')}` : ''}</button></li>`,
      );
    }
    // the glyphs shown appear once their fonts are in, measured or not
    for (const i of shownFonts) faceReady(table, i).catch(() => {});
    list.dataset.strokes = String(mine);
    list.dataset.count = String(best.length);
    list.innerHTML = rows.join('') ||
      `<li class="muted">${
        drawFilter.from === 'loaded'
          ? 'No symbol of this document matches: try every package.'
          : 'Nothing found.'
      }</li>`;
    // how long the drawing took to rank: first results, then the full ranking once every font is measured
    const ms = Math.round(performance.now() - started), pending = f && result!.pending;
    if (!current!.shown) {
      current!.shown = true;
      list.dataset.first = String(ms);
    }
    if (!pending) list.dataset.full = String(ms);
    fit();
    list.classList.toggle('refining', !!pending);
    total.classList.toggle('refining', !!pending);
    took = f ? self.satexCards.duration(ms) : '';
    metaShow();
  }
  const ICON = {
    Insert:
      '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2.5v8M4.5 7l3.5 3.5L11.5 7M3 13.5h10"/></svg>',
    Copy:
      '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V3.5a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/></svg>',
    like:
      '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="6.8" cy="6.8" r="4.6"/><path d="M10.3 10.3l3.4 3.4M4.4 7.6c.8-1.3 1.6-1.3 2.4-.6s1.6.7 2.4-.6"/></svg>',
    package:
      '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 5l5.5-2.5L13.5 5v6L8 13.5 2.5 11z"/><path d="M2.5 5L8 7.5 13.5 5M8 7.5v6"/></svg>',
  };
  /** A name not in force: its card from the table, with the package that defines it. */
  $('draw-list').addEventListener('mouseover', async (e) => {
    const el = (e.target as HTMLElement).closest('[data-sym]');
    if (!el) return;
    const s = (await symbolsLoad()).rows[+el.dataset.sym];
    const does = [s.about, s.bitmap ? '' : `U+${s.code.toString(16).toUpperCase().padStart(4, '0')}`].filter(
      Boolean,
    ).join(' · ');
    if (self.satexTip && self.satexCards) {
      self.satexTip.card.show(
        el,
        self.satexCards.explain({
          name: s.name,
          tag: s.cls === 'icon' ? 'icon' : s.cls === 'text' || s.cls === 'other' ? s.cls : `math ${s.cls}`,
          does,
          package: s.pkg,
        }),
      );
    } else el.title = `${s.name}: ${does}, ${s.pkg}`;
  });
  $('draw-list').addEventListener('mouseout', (e) => {
    if ((e.target as HTMLElement).closest('[data-sym]')) self.satexTip?.card.hide(150);
  });
  // a glyph under the mouse, large in a card of its own, centred on it
  const zoom = Object.assign(document.createElement('div'), { className: 'draw-zoom', hidden: true });
  root.append(zoom);
  $('draw-list').addEventListener('mouseover', (e) => {
    const g = (e.target as HTMLElement).closest('.draw-glyph');
    if (!g) return;
    const b = g.getBoundingClientRect();
    zoom.replaceChildren(g.cloneNode(true));
    Object.assign(zoom.style, { left: `${b.left + b.width / 2}px`, top: `${b.top + b.height / 2}px` });
    zoom.hidden = false;
  });
  $('draw-list').addEventListener('mouseout', (e) => {
    if ((e.target as HTMLElement).closest('.draw-glyph')) zoom.hidden = true;
  });
  $('draw-list').addEventListener('scroll', () => {
    zoom.hidden = true;
  }, { passive: true });
  {
    // the strokes are kept: a change of theme draws them again in its ink
    // or a symbol's glyph, set large on the pad by its "similar" button: the drawing that finds its look-alikes
    type Stamp = { ch: string; bitmap?: Bitmap; family: string } | null;
    let ink: Pt[][] = [], stamp: Stamp = null;
    const paint = () => {
      pen.clearRect(0, 0, pad.width, pad.height);
      const w = pad.width, color = getComputedStyle(pad).color;
      if (stamp?.bitmap) {
        const m = bitmapCanvas(stamp.bitmap),
          t = mkDoc(m.width, m.height),
          g = t.getContext('2d')!,
          k = w * 0.6 / Math.max(m.width, m.height);
        g.drawImage(m, 0, 0);
        Object.assign(g, { globalCompositeOperation: 'source-in', fillStyle: color }).fillRect(
          0,
          0,
          m.width,
          m.height,
        );
        pen.drawImage(t, (w - m.width * k) / 2, (w - m.height * k) / 2, m.width * k, m.height * k);
      } else if (stamp) {
        Object.assign(pen, {
          font: `${w * 0.55}px "${stamp.family}"`,
          textAlign: 'center',
          textBaseline: 'middle',
          fillStyle: color,
        }).fillText(stamp.ch, w / 2, w / 2);
      }
      Object.assign(pen, {
        lineWidth: DRAW.pen,
        lineCap: 'round',
        lineJoin: 'round',
        strokeStyle: getComputedStyle(pad).color,
      });
      // a tap is a stroke of one point, inked as a dot of the pen's width (`\cdot`, the dots of `÷`): a zero-length
      // segment's round cap is drawn by some canvas backends only (none on an accelerated canvas)
      for (const st of ink) inkStroke(pen, st);
    };
    paintPad = paint;
    // undo and redo: every stroke, clear and stamp is a step (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y on the pad's dialog)
    const { step, undo, redo } = self.satexStrokes.steps(() => ({ ink: [...ink], stamp }), (st) => {
      ({ ink, stamp } = st);
      paint();
      drawn = ink.length > 0 || !!stamp;
      drawMatch();
      inkRead?.(ink);
    });
    const clear = inkClear = () => {
      if (ink.length || stamp) step();
      ink = [];
      stamp = null;
      paint();
      drawn = false;
      drawMatch();
      inkRead?.(ink);
    };
    new MutationObserver(paint).observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme'],
    });
    matchMedia('(prefers-color-scheme: dark)').addEventListener?.('change', paint);
    self.satexStrokes.pen(pad, {
      at: (e) => {
        const b = pad.getBoundingClientRect();
        return [(e.clientX - b.left) * pad.width / b.width, (e.clientY - b.top) * pad.height / b.height];
      },
      start: (st) => {
        drawn = true;
        step();
        ink.push(st);
        paint();
      },
      move: paint,
      end: () => { if (drawn) drawMatch(); inkRead?.(ink); },
    });
    $('draw-clear').onclick = clear;
    $('draw-clear').insertAdjacentHTML('afterend', '<button type="button" class="pill" id="draw-undo" title="Undo the last stroke (Ctrl+Z)" aria-label="Undo the last stroke"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5.5 3.5L2.5 6.5l3 3"/><path d="M2.5 6.5h7a3.5 3.5 0 0 1 0 7H7"/></svg></button>');
    $('draw-undo').onclick = undo;
    // the keys outside a text field: the search box keeps its own undo
    onKey((e, field) => {
      const k = e.key.toLowerCase();
      if (!(e.ctrlKey || e.metaKey) || e.altKey || (k !== 'z' && k !== 'y')) return;
      if (field) return;
      e.preventDefault();
      if (k === 'y' || e.shiftKey) redo(); else undo();
    });
    $('draw-search').closest('.draw-top')!.insertAdjacentHTML('afterend', '<div id="draw-hints" class="lib-kinds draw-filters" role="group" aria-label="search filters" hidden></div>');
    $('draw-search').addEventListener('input', () => {
      searchShow();
      drawMatch();
    });
    // the results by key: ↓ from the search into the list, ↑ and ↓ over its rows, Enter takes a row (the first one
    // from the search)
    const take = (row: Element | null) => row?.querySelector<HTMLElement>(':scope > .draw-acts .draw-put')?.click();
    const firstRow = () => $('draw-list').querySelector<HTMLElement>(':scope > .draw-row');
    $('draw-search').addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        firstRow()?.focus();
      }
      if (e.key === 'Enter') take(firstRow());
    });
    $('draw-list').addEventListener('keydown', (e) => {
      const row = e.target as HTMLElement;
      if (!row.matches('.draw-row')) return;
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const next = e.key === 'ArrowDown' ? row.nextElementSibling : row.previousElementSibling;
        (next?.matches('.draw-row') ? next as HTMLElement : e.key === 'ArrowUp' ? $('draw-search') : row).focus();
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        take(row);
      }
    });
    $('draw-hints').addEventListener('click', (e) => {
      const f = (e.target as HTMLElement).closest('[data-filter]')?.dataset.filter, input = $('draw-search');
      if (!f) return;
      input.value = `${input.value.replace(/@\S*$/, '')}${f}${f.endsWith(':') ? '' : ' '}`;
      input.focus();
      searchShow();
      drawMatch();
    });
    // day or night: kept in the address (an embedding frame, a reload) and in the browser
    const theme = $('draw-theme'), html = document.documentElement;
    if (theme) {
      const dark = () => (html.dataset.theme
        ? html.dataset.theme === 'dark'
        : matchMedia('(prefers-color-scheme: dark)').matches);
      // the icon is the mode a press switches to: a sun at night, a moon by day
      const sun =
          '<circle cx="8" cy="8" r="2.8"/><path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M3.4 12.6l1.1-1.1M11.5 4.5l1.1-1.1"/>',
        moon = '<path d="M13 9.5A5.5 5.5 0 0 1 6.5 3a5.5 5.5 0 1 0 6.5 6.5z"/>';
      const mark = () => {
        theme.setAttribute('aria-pressed', String(dark()));
        theme.querySelector('svg')!.innerHTML = dark() ? sun : moon;
      };
      mark();
      theme.onclick = () => {
        const t = dark() ? 'light' : 'dark';
        html.dataset.theme = t;
        try {
          const u = new URL(location.href);
          u.searchParams.set('theme', t);
          history.replaceState(null, '', u);
        } catch {
        }
        try {
          localStorage.setItem('satex-theme', t);
        } catch {
        }
        mark();
      };
    }
    // how it matches and its credits: the site's card where the page has one, else a popover of the browser's
    $('draw-help').onclick = (e) => {
      const html = `<div class="draw-about">${$('draw-about').innerHTML}</div>`;
      if (self.satexTip) {
        self.satexTip.card.show((e.currentTarget as HTMLElement), html);
        self.satexTip.card.el.dataset.pin = '1';
        return;
      }
      let pop = root.querySelector('.draw-pop');
      if (!pop) {
        pop = Object.assign(document.createElement('div'), {
          className: 'draw-pop tip tip-card',
          popover: 'auto',
        });
        root.append(pop);
      }
      pop.innerHTML = html;
      pop.togglePopover();
    };
    // the filters as dropdowns in the bar beside the search: kind, mode, glyph source, then the packages
    const FILTERS: [string, string, string[][]][] = [['kind', 'any kind', [['symbol', 'symbols'], ['letter', 'letters']]], [
      'mode',
      'any mode',
      [['math', 'math'], ['text', 'text']],
    ], ['shape', 'any source', [['font', 'fonts'], ['pixel', 'pictures']]]];
    $('draw-filters').innerHTML = FILTERS.map(([f, all, options]) =>
      `<select class="dropdown" data-f="${f}" aria-label="${all}"><option value="">${all}</option>` +
      options.map(([v, label]) => `<option value="${v}">${label}</option>`).join('') + '</select>'
    ).join('');
    for (const sel of $('draw-filters').querySelectorAll('select[data-f]')) {
      sel.value = drawFilter[sel.dataset.f] ?? '';
    }
    root.querySelector('.draw-top')?.append($('draw-filters'));
    // the package filter: a button with a list under it
    $('draw-filters').insertAdjacentHTML(
      'beforeend',
      '<span class="draw-pkg-wrap"><button type="button" class="lib-kind" id="draw-pkgs" aria-expanded="false" aria-controls="draw-pkg-list">packages</button><div id="draw-pkg-list" class="draw-pkg-list" hidden></div></span>',
    );
    const packagesOpen = (open: boolean) => {
      $('draw-pkg-list').hidden = !open;
      $('draw-pkgs').setAttribute('aria-expanded', String(open));
    };
    $('draw-pkgs').addEventListener('click', () => packagesOpen($('draw-pkg-list').hidden));
    document.addEventListener('click', (e) => {
      if (!(e.target as HTMLElement).closest('.draw-pkg-wrap')) packagesOpen(false);
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && !$('draw-pkg-list').hidden) {
        packagesOpen(false);
        $('draw-pkgs').focus();
      }
    });
    $('draw-pkg-list').addEventListener('change', (e) => {
      const p = (e.target as HTMLElement).dataset.pkg;
      if (p == null) return;
      choose([p], (e.target as HTMLElement).checked);
      drawMatch();
    });
    $('draw-pkg-list').addEventListener('click', async (e) => {
      const b = (e.target as HTMLElement).closest('[data-all]');
      if (!b) return;
      const table = await symbolsLoad();
      choose([...new Set(table.rows.map((s) => s.pkg))], b.dataset.all === '1');
      drawMatch();
      packagesShow(table);
    });
    $('draw-filters').addEventListener('change', (e) => {
      const f = (e.target as HTMLElement).dataset?.f;
      if (!f) return;
      drawFilter[f] = (e.target as HTMLElement).value;
      remember();
      drawMatch();
    });
    /** A moment's "copied" on what was pressed. */
    const flash = (el: Element) => {
      el.classList.add('copied');
      setTimeout(() => el.classList.remove('copied'), FLASH_MS);
    };
    /** Only the symbols of `kind`: the kind filter set to it, as if chosen there. */
    const kindChoose = (kind: string) => {
      drawFilter.kind = kind;
      $('draw-filters').querySelector<HTMLSelectElement>('select[data-f="kind"]')!.value = kind;
      remember();
      drawMatch();
    };
    $('draw-list').addEventListener('click', async (e) => {
      if ((e.target as HTMLElement).closest('[data-more]')) {
        limit += DRAW.more;
        if (current) render();
        return;
      }
      const rest = (e.target as HTMLElement).closest('[data-rest]');
      if (rest) {
        for (const li of rest.closest('ul')!.querySelectorAll<HTMLElement>('li[hidden]')) li.hidden = false;
        rest.parentElement!.remove();
        return;
      }
      const g = (e.target as HTMLElement).closest('li > .draw-glyph');
      if (g) {
        g.parentElement!.querySelector<HTMLElement>(':scope > .draw-acts .draw-put')?.click();
        flash(g);
        return;
      }
      const alike = (e.target as HTMLElement).closest('[data-like]');
      if (alike) {
        const table = await symbolsLoad(), s = table.rows[+alike.dataset.like];
        await faceReady(table, s.font).catch(() => {});
        step();
        ink = [];
        stamp = { ch: s.ch, bitmap: s.bitmap, family: table.fonts[s.font].family };
        paint();
        drawn = true;
        $('draw-list').scrollTop = 0;
        pad.scrollIntoView?.({ block: 'nearest' });
        drawMatch();
        return;
      }
      const more = (e.target as HTMLElement).closest('.draw-more-pill');
      if (more) {
        const open = more.getAttribute('aria-expanded') !== 'true';
        more.setAttribute('aria-expanded', String(open));
        more.closest('li')!.querySelector<HTMLElement>('.draw-more')!.hidden = !open;
        return;
      }
      const toggle = (e.target as HTMLElement).closest('.draw-acts-toggle');
      if (toggle) {
        const open = toggle.getAttribute('aria-expanded') !== 'true';
        toggle.setAttribute('aria-expanded', String(open));
        toggle.parentElement!.classList.toggle('open', open);
        return;
      }
      const restAlike = (e.target as HTMLElement).closest('[data-alike-rest]');
      if (restAlike) {
        for (const b of restAlike.parentElement!.querySelectorAll<HTMLElement>('.draw-alike-glyph[hidden]')) b.hidden = false;
        restAlike.remove();
        return;
      }
      const shown = (e.target as HTMLElement).closest('[data-alike]');
      if (shown) {
        const info = shown.closest('li')!.querySelector<HTMLElement>(`.draw-alike-info > li[data-k="${shown.dataset.alike}"]`)!;
        shown.setAttribute('aria-pressed', 'true');
        info.hidden = false;
        info.querySelector(':scope > .draw-acts .draw-put')?.click();
        flash(shown);
        return;
      }
      const cat = (e.target as HTMLElement).closest('[data-cat]');
      if (cat) {
        kindChoose(`cat:${cat.dataset.cat}`);
        return;
      }
      const b = (e.target as HTMLElement).closest('.draw-put');
      if (!b) return;
      // the formula bar open: the symbol goes into the formula
      if (!formulaPut?.(b.dataset.name!, b.dataset.use ?? null)) pick(b.dataset.name, b.dataset.pkg, b.dataset.use ?? null);
      // a moment's ✓ on the button that did it
      b.classList.add('done');
      setTimeout(() => b.classList.remove('done'), FLASH_MS);
    });
  }
  // the formula bar (mathlayout.ts `satexMath.formula`): templates with slots, Tab to the next, a drawn symbol put in
  // at the caret, the formula drawn as TeX sets it; Insert writes its clean LaTeX
  let formulaPut: ((name: string, use: string | null) => boolean) | null = null;
  // ---- a formula drawn: each symbol of the ink (strokes.ts `formula`) matched on its own against the symbols a formula
  // is made of, with the matcher's measure
  interface Reading { s: Sym; name: string; cost: number }
  /** What a symbol of a formula may be: characters one types, and the math commands of LaTeX and amssymb. */
  const inFormula = (s: Sym) => s.pkg === 'kernel' && /^(?:[A-Za-z0-9()[\]|=+<>/.,:;!-]|\\[{}])$/.test(s.name) ||
    !s.bitmap && (s.pkg === 'kernel' || s.pkg === 'amssymb') && /^\\[A-Za-z]+$/.test(s.name) && /^(?:alpha|bin|rel|ord|op)$/.test(s.cls);
  // told apart from their twins by size or use, not by shape: less likely than those
  const TWINS = /^(?:[CIKOPSUVWXZcloquvwzJj|;:!.,/[\]]|\\(?:mid|vert|chi|circ|ast|prime|smallsetminus|setminus|backslash|diagdown|diagup|surd|coprod|triangle.*|big.*|short.*|thick.*|var.*|bullet|centerdot|upsilon|nu|iota|kappa|omicron|rho|dot.*|less.*|gtr.*|l?r?times|[lr]?vert))$/;
  let formulaGlyphs: Promise<[Sym, Feat][]> | null = null, glyphTable: SymTable | null = null;
  const glyphsMeasured = () => formulaGlyphs ??= (async () => {
    const table = glyphTable = await symbolsLoad(), out: [Sym, Feat][] = [], seen = new Set<string>();
    for (const s of table.rows.filter(inFormula)) {
      if (seen.has(s.name)) continue;
      seen.add(s.name);
      await faceReady(table, s.font).catch(() => {});
      // a letter in math is set in italics: its sign there, else its own
      for (const ch of [s.ch, ...(/^[A-Za-z]$/.test(s.ch) ? [s.ch === 'h' ? 'ℎ' : String.fromCodePoint((s.ch < 'a' ? 0x1d434 - 65 : 0x1d44e - 97) + s.ch.charCodeAt(0))] : [])]) {
        const g = sample(table.fonts[s.font]!.family, ch, s.bitmap);
        if (g) out.push([s, g]);
      }
      if (out.length % 60 === 0) await idle();
    }
    return out;
  })();
  /** The strokes as the pad would show them alone. */
  const signCanvas = ({ strokes, box: [x0, y0, x1, y1] }: Sign): Canvas => {
    const c = mkDoc(PAD_SIDE, PAD_SIDE), g = c.getContext('2d', { willReadFrequently: true })!, size = Math.max(x1 - x0, y1 - y0), k = size > 12 ? 170 / size : 1;
    Object.assign(g, { lineWidth: DRAW.pen, lineCap: 'round', lineJoin: 'round' });
    for (const st of strokes) inkStroke(g, st.map(([x, y]): Pt => [PAD_SIDE / 2 + k * (x - (x0 + x1) / 2), PAD_SIDE / 2 + k * (y - (y0 + y1) / 2)]));
    return c;
  };
  /** The symbols the strokes may be, the likeliest first, one reading a name. */
  async function readings(sign: Sign): Promise<Reading[]> {
    const f = features(signCanvas(sign));
    if (!f) return [];
    const best = new Map<string, Reading>(), hands = new Map(handsMeasured().map(([ch, forms]) => [ch, Math.min(...forms.map((h) => apart(f, h)))])), { own, used } = names();
    for (const [s, g] of await glyphsMeasured()) {
      const d = Math.min(apart(f, g), hands.get(s.ch) ?? hands.get(s.ch.normalize('NFKC')) ?? Infinity), cost = (d + (TWINS.test(s.name) ? 4 : 0)) * (used.has(s.name) || own.has(s.name) ? 0.8 : s.pkg === 'kernel' ? 1 : 1.6);
      if (cost < (best.get(s.name)?.cost ?? Infinity)) best.set(s.name, { s, name: own.get(s.name) ?? s.name, cost });
    }
    return [...best.values()].sort((a, b) => a.cost - b.cost).slice(0, 8);
  }
  let formulaSign: (() => Canvas | null) | null = null;
  const F = self.satexMath?.formula, tools = root.querySelector('.draw-tools'), box = root.querySelector('.draw-box');
  if (F && tools && box) {
    const KINDS: [string, string][] = [['frac', 'Fraction'], ['sup', 'Superscript'], ['sub', 'Subscript'], ['sqrt', 'Root'], ['sum', 'Sum with limits'], ['int', 'Integral with limits'], ['paren', 'Parentheses'], ['matrix', 'Matrix 2×2']];
    tools.insertAdjacentHTML('beforeend', '<button type="button" class="pill" id="draw-formula" aria-pressed="false" title="Build an equation: drawn or from templates (F)" aria-label="Build an equation">∑</button>');
    box.insertAdjacentHTML('beforebegin', `<div class="draw-formula" id="draw-f" hidden role="group" aria-label="formula">
      <div class="draw-f-view" id="draw-f-view" aria-live="polite"></div>
      <div class="draw-f-row"><input id="draw-f-src" class="draw-f-src" spellcheck="false" autocomplete="off" aria-label="the formula's LaTeX; Tab goes to the next empty slot" placeholder="draw a formula, or pick a template">
        <button type="button" class="pill primary" id="draw-f-insert">${formula ? 'Insert' : 'Copy'}</button></div>
      <div class="draw-f-kinds">${KINDS.map(([k, t]) => `<button type="button" class="pill" data-t="${k}" title="${t}" aria-label="${t}">${F.svg(`${k === 'sup' || k === 'sub' ? '{}' : ''}${F.TEMPLATES[k]!.replace('#', '')}`)}</button>`).join('')}</div></div>`);
    // the readings stand beside the pad (below it on a phone): above it they would move it under the pen
    $('draw-list').insertAdjacentHTML('beforebegin', '<div class="draw-f-ink" id="draw-f-ink" role="group" aria-label="the drawn formula" hidden></div>');
    const bar = $('draw-f'), src = $<HTMLInputElement>('draw-f-src'), uses = new Set<string>();
    const now = () => ({ src: src.value, at: src.selectionStart ?? src.value.length, to: src.selectionEnd ?? src.value.length });
    const show = (f = now()) => {
      if (src.value !== f.src) src.value = f.src;
      src.setSelectionRange(f.at, f.to);
      $('draw-f-view').innerHTML = F.svg(f.src);
      $('draw-f-view').hidden = !f.src;
    };
    const set = (f: { src: string; at: number; to: number }) => { show(f); src.focus(); };
    // the ink as read: each symbol with its readings, kept by its strokes while others are added
    interface Part { sign: Sign; list: Reading[]; pick: number; other?: { name: string; use: string | null } }
    const inkRow = $('draw-f-ink'), known = new Map<string, Part>(), ids = new Map<Pt[], number>(), idOf = (st: Pt[]) => ids.get(st) ?? ids.set(st, ids.size).get(st)!;
    let parts: Part[] = [], tree: Ink | null = null, chosen = -1, round = 0, strokesNow: Pt[][] = [];
    const nameOf = (p?: Part) => p?.other?.name ?? p?.list[p.pick]?.name ?? '';
    const partOf = (s: Sign) => known.get(s.strokes.map(idOf).sort((a, b) => a - b).join());
    const inkTex = (name = nameOf) => F.clean(self.satexStrokes.tex(tree, (s) => name(partOf(s))));
    const symbolHtml = (r: Reading) => (r.s.name[0] === '\\' && glyphTable ? glyph(r.s, glyphTable) : F.svg(r.s.name));
    /** Whether a symbol's second reading is about as near as its first. */
    const unsure = (p: Part) => !p.other && p.pick === 0 && p.list.length > 1 && p.list[1]!.cost < p.list[0]!.cost * 1.15 + 1;
    const inkShow = () => {
      inkRow.hidden = !parts.length;
      if (!parts.length) return inkRow.replaceChildren();
      const p = parts[chosen];
      inkRow.innerHTML = `<div class="draw-f-row"><span class="draw-f-read">${F.svg(inkTex((p) => p?.other?.name ?? p?.list[p.pick]?.s.name ?? ''))}</span><code>${esc(inkTex())}</code><button type="button" class="pill primary" id="draw-f-take" title="Add the drawn formula at the caret (Enter)">Add</button></div>
        <div class="draw-f-kinds" role="group" aria-label="symbols drawn">${parts.map((x, i) => `<button type="button" class="pill${unsure(x) ? ' unsure' : ''}" data-part="${i}" aria-pressed="${i === chosen}" title="${esc(nameOf(x))}${unsure(x) ? ': not sure' : ''}">${x.other ? `<code>${esc(x.other.name)}</code>` : x.list[x.pick] ? symbolHtml(x.list[x.pick]!) : '?'}</button>`).join('')}</div>
        ${p ? `<div class="draw-f-kinds draw-f-alts" role="group" aria-label="other readings"><span class="muted">or</span>${p.list.map((r, i) => i === p.pick && !p.other ? '' : `<button type="button" class="pill" data-read="${i}" title="${esc(r.name)}" aria-label="${esc(r.name)}">${symbolHtml(r)}</button>`).join('')}</div>` : ''}`;
    };
    const inkLook = async (ink: Pt[][]) => {
      strokesNow = ink;
      const mine = ++round;
      if (bar.hidden) return;
      const t = self.satexStrokes.formula(ink), signs = self.satexStrokes.signs(t);
      for (const sign of signs) if (!partOf(sign)) {
        const list = await readings(sign);
        if (mine !== round) return;
        known.set(sign.strokes.map(idOf).sort((a, b) => a - b).join(), { sign, list, pick: 0 });
      }
      tree = t;
      const was = parts[chosen];
      parts = signs.map((s) => partOf(s)!);
      // the symbol chosen, else the first unsure one, else the last drawn
      chosen = was && parts.includes(was) ? parts.indexOf(was) : parts.findIndex(unsure);
      if (chosen < 0) chosen = parts.length - 1;
      inkShow();
      drawMatch();
    };
    inkRead = inkLook;
    formulaSign = () => (bar.hidden || parts.length < 2 || !parts[chosen] ? null : signCanvas(parts[chosen]!.sign));
    /** The drawn formula put in at the caret; its ink goes. */
    const inkTake = () => {
      const latex = inkTex();
      if (!latex) return;
      for (const p of parts) {
        const pkg = p.list[p.pick]?.s.pkg;
        if (p.other?.use) uses.add(p.other.use);
        else if (pkg && pkg !== 'kernel') uses.add(useLine(pkg));
      }
      const f = F.put(now(), latex);
      known.clear();
      [parts, chosen, tree] = [[], -1, null];
      inkClear();
      set(f);
    };
    inkRow.addEventListener('click', (e) => {
      const b = (e.target as HTMLElement).closest<HTMLElement>('button'), p = parts[chosen];
      if (!b) return;
      if (b.id === 'draw-f-take') return inkTake();
      if (b.dataset.part) { chosen = +b.dataset.part; drawMatch(); }
      else if (b.dataset.read && p) { p.pick = +b.dataset.read; p.other = undefined; }
      inkShow();
      inkRow.querySelector<HTMLElement>(`[data-part="${chosen}"]`)?.focus();
    });
    // a pad as wide as a formula while one is written
    const formulaMode = (open: boolean) => {
      bar.hidden = !open;
      $('draw-formula').setAttribute('aria-pressed', String(open));
      root.classList.toggle('draw-wide', open);
      pad.width = open ? 2 * PAD_SIDE : PAD_SIDE;
      paintPad();
      if (open) { glyphsMeasured(); set(now()); inkLook(strokesNow); } else { [parts, chosen, tree] = [[], -1, null]; inkShow(); drawMatch(); }
    };
    $('draw-formula').onclick = () => formulaMode(bar.hidden);
    onKey((e, field) => {
      if (e.key === 'Escape' && !bar.hidden) { e.preventDefault(); e.stopPropagation(); formulaMode(false); }
      else if (!field && !(e.target as HTMLElement).matches?.('select') && !e.ctrlKey && !e.metaKey && !e.altKey && (e.key === 'f' || e.key === 'F')) { e.preventDefault(); formulaMode(bar.hidden); }
    });
    formulaPut = (name, use) => {
      if (bar.hidden) return false;
      // a row of the list for the symbol chosen in the ink
      if (parts[chosen]) { parts[chosen]!.other = { name, use }; inkShow(); return true; }
      if (use) uses.add(use);
      set(F.put(now(), name));
      return true;
    };
    bar.addEventListener('click', (e) => {
      const k = (e.target as HTMLElement).closest<HTMLElement>('[data-t]')?.dataset.t;
      if (k) set(F.wrap(now(), k));
    });
    src.addEventListener('input', () => show());
    // Tab: the next empty slot, out of a group; at the end it leaves the field as Tab does
    src.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && parts.length) { e.preventDefault(); return inkTake(); }
      // the ink is undone first, as on the pad
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'z' && strokesNow.length) { e.preventDefault(); return $('draw-undo').click(); }
      if (e.key !== 'Tab' || e.shiftKey) return;
      const f = now(), g = F.next(f);
      if (g.at === f.at && f.at === f.to) return;
      e.preventDefault();
      set(g);
    });
    $('draw-f-insert').onclick = async () => {
      inkTake();
      const latex = F.clean(src.value);
      if (!latex) return;
      if (formula) {
        formula(latex, [...uses]);
        set({ src: '', at: 0, to: 0 });
        uses.clear();
      } else {
        await navigator.clipboard?.writeText(latex).catch(() => {});
        $('draw-f-insert').classList.add('done');
        setTimeout(() => $('draw-f-insert').classList.remove('done'), FLASH_MS);
      }
    };
  }
  symbolsLoad();
  const tune = (cfg: Partial<Tune>) => {
    Object.assign(DRAW, cfg);
    send({ type: 'tune', draw: cfg });
  };
  // the list is never empty: once loaded, it shows the symbols to browse
  return {
    load: () =>
      symbolsLoad().then((t) => {
        drawMatch();
        return t;
      }),
    match: drawMatch,
    filter: drawFilter,
    tune,
  };
}, { bitmaps: readBitmaps, searchWords, nameRank });
