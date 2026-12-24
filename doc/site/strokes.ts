// Pen strokes, shared by the symbol pad (draw.ts) and the figure editor (views.ts): the pen on an element, undo, and the
// shape a drawing looks like. Pure but for `pen`: points are `[x, y]` in any unit, either way up.
export {};
declare global {
  type Pt = [number, number];
  /** What strokes look like. `pts`: the corners of a line, polyline or polygon, the points a smooth curve or loop runs
   * through, a curve's ends and control points (`[a, c1, c2, b]`), a rectangle's or ellipse's opposite corners. */
  interface Shape { kind: 'line' | 'polyline' | 'curve' | 'smooth' | 'rectangle' | 'ellipse' | 'polygon' | 'loop'; pts: Pt[]; tips: [boolean, boolean]; err: number }
  type Box = [number, number, number, number];
  interface Sign { k: 'sign'; strokes: Pt[][]; box: Box }
  type Ink = Sign | { box: Box } & ({ k: 'row'; items: Ink[] } | { k: 'frac'; over: Ink; under: Ink } | { k: 'root'; body: Ink | null } | { k: 'script'; base: Ink; sup?: Ink; sub?: Ink });
  interface PenOn { at: (e: PointerEvent) => Pt; on?: () => boolean; start?: (st: Pt[]) => void; move?: (st: Pt[]) => void; end: (st: Pt[]) => void }
  interface Strokes {
    pen(el: Element, o: PenOn): void;
    steps<T>(get: () => T, set: (state: T) => void): { step(): void; undo(): void; redo(): void };
    box(pts: Pt[]): Box;
    simplify(pts: Pt[], tol: number): Pt[];
    /** The shapes the strokes may be together, best first; empty when they are no one shape. */
    shapes(strokes: Pt[][]): Shape[];
    /** A drawn formula (y down): its symbols and how they stand to each other. */
    formula(strokes: Pt[][]): Ink | null;
    signs(ink: Ink | null): Sign[];
    /** The formula as TeX, each symbol as `name` reads it. */
    tex(ink: Ink | null, name: (s: Sign) => string): string;
  }
  interface Window { satexStrokes: Strokes }
  var satexStrokes: Strokes;
}
(() => {
  /** One pen at a time: a second finger or another button draws nothing; a stroke the browser takes away ends as drawn so
   * far. Heard before the element's children, so a stroke may start on one. */
  function pen(el: Element, { at, on, start, move, end }: PenOn) {
    let st: Pt[] | null = null, id = -1;
    const heard = (type: string, f: (e: PointerEvent) => void) => el.addEventListener(type, (e) => {
      if (type === 'pointerdown' ? on && !on() : !st) return;
      e.stopPropagation();
      f(e as PointerEvent);
    }, true);
    heard('pointerdown', (e) => {
      if (st || e.button !== 0) return;
      try { el.setPointerCapture(e.pointerId); } catch { /* a synthetic pointer */ }
      id = e.pointerId;
      st = [at(e)];
      start?.(st);
    });
    heard('pointermove', (e) => { if (e.pointerId === id) { st!.push(at(e)); move?.(st!); } });
    const lift = (e: PointerEvent) => { if (e.pointerId === id) { const s = st!; st = null; end(s); } };
    heard('pointerup', lift);
    heard('pointercancel', lift);
  }
  /** Undo and redo over states nobody changes in place: `step()` before each change. */
  function steps<T>(get: () => T, set: (state: T) => void) {
    const back: T[] = [], ahead: T[] = [];
    const go = (from: T[], to: T[]) => { if (from.length) { to.push(get()); set(from.pop()!); } };
    return { step: () => { back.push(get()); ahead.length = 0; }, undo: () => go(back, ahead), redo: () => go(ahead, back) };
  }

  const gap = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  const box = (pts: Pt[]): Box => [Math.min(...pts.map((p) => p[0])), Math.min(...pts.map((p) => p[1])), Math.max(...pts.map((p) => p[0])), Math.max(...pts.map((p) => p[1]))];
  const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / (v.length || 1);
  /** How far `p` is from the segment `a`..`b`. */
  const off = (p: Pt, a: Pt, b: Pt) => {
    const dx = b[0] - a[0], dy = b[1] - a[1], t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
    return gap(p, [a[0] + t * dx, a[1] + t * dy]);
  };
  const toLine = (p: Pt, line: Pt[]) => Math.min(...line.slice(1).map((b, i) => off(p, line[i]!, b)));
  /** The points that keep the line within `tol` (Ramer, Douglas and Peucker). */
  function simplify(pts: Pt[], tol: number): Pt[] {
    if (pts.length < 3) return pts;
    const a = pts[0]!, b = pts.at(-1)!;
    let far = 0, k = 0;
    pts.forEach((p, i) => { const d = off(p, a, b); if (d > far) [far, k] = [d, i]; });
    return far <= tol ? [a, b] : [...simplify(pts.slice(0, k + 1), tol).slice(0, -1), ...simplify(pts.slice(k), tol)];
  }
  /** `n` points evenly along the stroke: a hand slows down in corners. */
  function even(st: Pt[], n = 96): Pt[] {
    const at = [0];
    for (let i = 1; i < st.length; i++) at.push(at[i - 1]! + gap(st[i - 1]!, st[i]!));
    const len = at.at(-1)!;
    let k = 1;
    return Array.from({ length: n }, (_, i) => {
      const d = (len * i) / (n - 1);
      while (k < st.length - 1 && at[k]! < d) k++;
      const t = (d - at[k - 1]!) / (at[k]! - at[k - 1]! || 1), a = st[k - 1]!, b = st[k]!;
      return [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
    });
  }
  /** The turn at `b` between the ways from `a` and to `c`, 0 (straight on) to π (back). */
  const turn = (a: Pt, b: Pt, c: Pt) => { const d = Math.abs(Math.atan2(c[1] - b[1], c[0] - b[0]) - Math.atan2(b[1] - a[1], b[0] - a[0])); return Math.min(d, 2 * Math.PI - d); };
  /** How sharp the `corners` of `pts` are: the share of each one's turn made within a few points of it (a bow's is small). */
  const sharpness = (pts: Pt[], corners: Pt[], closed: boolean) => {
    const n = pts.length - +closed, p = (i: number) => pts[closed ? (i + n) % n : Math.max(0, Math.min(n - 1, i))]!, all = corners.length;
    return mean(corners.flatMap((c, j) => {
      if (!closed && (j === 0 || j === all - 1)) return [];
      const i = pts.reduce((m, q, l) => (gap(q, c) < gap(pts[m]!, c) ? l : m), 0);
      return [Math.min(1, turn(p(i - 4), p(i), p(i + 4)) / (turn(corners[(j + all - 1) % all]!, c, corners[(j + 1) % all]!) || 1))];
    }));
  };
  const LEVEL = Math.tan((8 * Math.PI) / 180);
  /** A line's points with the nearly level and upright segments made so. */
  function straight(pts: Pt[], closed = false): Pt[] {
    const out = pts.map((p): Pt => [...p]), n = out.length;
    for (const i of [0, 1]) {
      // the runs of points at one height (or one x) share their mean
      const same = (j: number) => { const a = pts[j]!, b = pts[(j + 1) % n]!; return Math.abs(a[i]! - b[i]!) <= LEVEL * Math.abs(a[1 - i]! - b[1 - i]!); };
      const from = closed ? Math.max(0, out.findIndex((_, j) => !same((j + n - 1) % n))) : 0;
      for (let j = 0; j < n;) {
        const run = [(from + j) % n];
        while (j + run.length < n && same(run.at(-1)!)) run.push((from + j + run.length) % n);
        const m = mean(run.map((l) => pts[l]![i]!));
        for (const l of run) out[l]![i] = m;
        j += run.length;
      }
    }
    return out;
  }
  /** The cubic from end to end nearest to evenly spaced `pts` (least squares over its two control points). */
  function cubic(pts: Pt[]): { pts: Pt[]; err: number } {
    const n = pts.length - 1, a = pts[0]!, b = pts[n]!, at = (c1: Pt, c2: Pt, t: number) => [0, 1].map((i) => (1 - t) ** 3 * a[i]! + 3 * (1 - t) ** 2 * t * c1[i]! + 3 * (1 - t) * t * t * c2[i]! + t ** 3 * b[i]!) as Pt;
    let aa = 0, ab = 0, bb = 0;
    const ra = [0, 0], rb = [0, 0];
    pts.forEach((p, k) => {
      const t = k / n, u = 3 * (1 - t) ** 2 * t, v = 3 * (1 - t) * t * t;
      aa += u * u; ab += u * v; bb += v * v;
      for (const i of [0, 1]) { const r = p[i]! - (1 - t) ** 3 * a[i]! - t ** 3 * b[i]!; ra[i]! += u * r; rb[i]! += v * r; }
    });
    const det = aa * bb - ab * ab || 1, c1 = ra.map((r, i) => (r * bb - rb[i]! * ab) / det) as Pt, c2 = rb.map((r, i) => (r * aa - ra[i]! * ab) / det) as Pt;
    const curve = Array.from({ length: 33 }, (_, k) => at(c1, c2, k / 32));
    return { pts: [a, c1, c2, b], err: mean(pts.map((p) => toLine(p, curve))) };
  }

  /** The readings of one way from `st[0]` to its end. */
  function path(st: Pt[]): Shape[] {
    const pts = even(st), [x0, y0, x1, y1] = box(pts), size = Math.hypot(x1 - x0, y1 - y0), a = pts[0]!, b = pts.at(-1)!;
    const out: Shape[] = [], add = (kind: Shape['kind'], p: Pt[], err: number) => out.push({ kind, pts: p, tips: [false, false], err });
    if (gap(a, b) < 0.25 * size) {
      const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2, rx = (x1 - x0) / 2 || 1e-9, ry = (y1 - y0) / 2 || 1e-9, edge: Pt[] = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
      // a box's sides run level and upright, however badly they meet; a slanted side makes another shape
      const slant = mean(pts.slice(6).map((p, i) => { const dx = Math.abs(p[0] - pts[i]![0]), dy = Math.abs(p[1] - pts[i]![1]); return Math.min(dx, dy) > 0.3 * Math.max(dx, dy) ? 1 : 0; }));
      add('rectangle', [[x0, y0], [x1, y1]], mean(pts.map((p) => toLine(p, edge))) / size * (slant < 0.3 ? 0.6 : 1) + 0.3 * Math.max(0, slant - 0.3));
      add('ellipse', [[x0, y0], [x1, y1]], mean(pts.map((p) => { const r = Math.hypot((p[0] - cx) / rx, (p[1] - cy) / ry); return Math.abs(1 - 1 / (r || 1e-9)) * gap(p, [cx, cy]); })) / size);
      // the corners from the point farthest from the middle, a corner of any polygon: where the pen went down need not be one
      const far = pts.reduce((m, p, i) => (gap(p, [cx, cy]) > gap(pts[m]!, [cx, cy]) ? i : m), 0), ring = [...pts.slice(far), ...pts.slice(0, far + 1)];
      const opposite = ring.reduce((m, p, i) => (gap(p, ring[0]!) > gap(ring[m]!, ring[0]!) ? i : m), 0);
      const corners = [...simplify(ring.slice(0, opposite + 1), 0.07 * size), ...simplify(ring.slice(opposite), 0.07 * size).slice(1, -1)];
      // written from the corner the pen began at
      const begin = corners.reduce((m, p, i) => (gap(p, a) < gap(corners[m]!, a) ? i : m), 0);
      corners.unshift(...corners.splice(begin));
      if (corners.length > 2 && corners.length < 9) add('polygon', straight(corners, true), mean(ring.map((p) => toLine(p, [...corners, corners[0]!]))) / size + 0.01 + 0.1 * (1 - sharpness(ring, corners, true)));
      add('loop', Array.from({ length: 8 }, (_, i) => pts[i * 12]!), 0.05);
    } else {
      const chord = mean(pts.map((p) => off(p, a, b))) / size, corners = simplify(pts, 0.06 * size), c = cubic(pts);
      add('line', straight([a, b]), chord);
      if (corners.length > 2) add('polyline', straight(corners), mean(pts.map((p) => toLine(p, corners))) / size + 0.002 * (corners.length - 2) + 0.1 * (1 - sharpness(pts, corners, false)));
      add('curve', c.pts, c.err / size + 0.015);
      add('smooth', simplify(pts, 0.03 * size), 0.035);
    }
    return out.sort((p, q) => p.err - q.err);
  }
  /** Whether `marks` (points) are an arrow head at the end `tip` of a way from `from` of length `len`: near it, reaching it,
   * its barbs swept back. */
  function head(marks: Pt[][], tip: Pt, from: Pt, len: number, most = 0.6): boolean {
    const d = gap(tip, from) || 1, back = [(from[0] - tip[0]) / d, (from[1] - tip[1]) / d] as const;
    return marks.every((m) => {
      const ends = simplify(m, 0.05 * len), near = Math.min(...m.map((p) => gap(p, tip)));
      const along = ends.map((p) => (p[0] - tip[0]) * back[0] + (p[1] - tip[1]) * back[1]), apart = ends.map((p) => Math.abs((p[0] - tip[0]) * back[1] - (p[1] - tip[1]) * back[0]));
      return m.every((p) => gap(p, tip) < most * len) && near < 0.15 * len && Math.max(...along) > Math.max(0.04 * len, 0.3 * Math.max(...apart)) && Math.max(...apart) > 0.03 * len && Math.max(...along) > -2 * Math.min(...along);
    });
  }
  /** The stroke cut where its end hooks back into an arrow head: `[way, head]`, else null. */
  function hook(st: Pt[]): [Pt[], Pt[]] | null {
    const pts = even(st), [x0, y0, x1, y1] = box(pts), c = simplify(pts, 0.035 * Math.hypot(x1 - x0, y1 - y0));
    for (let k = 1; k < c.length - 1; k++) {
      const i = pts.indexOf(c[k]!), len = (i * pathLength(pts)) / (pts.length - 1), mark = pts.slice(i);
      if (turn(c[k - 1]!, c[k]!, c[k + 1]!) > 1.7 && head([mark], c[k]!, pts[Math.max(0, i - 24)]!, len, 0.45)) return [pts.slice(0, i + 1), mark];
    }
    return null;
  }
  const pathLength = (st: Pt[]) => st.slice(1).reduce((s, p, i) => s + gap(st[i]!, p), 0);
  const tipped = (list: Shape[], which: 0 | 1) => list.map((s): Shape => ({ ...s, tips: which ? [s.tips[0], true] : [true, s.tips[1]] }));

  function shapes(strokes: Pt[][]): Shape[] {
    const all = strokes.filter((s) => s.length > 1 && pathLength(s) > 0);
    if (!all.length || all.length < strokes.length) return [];
    const [first, ...rest] = all as [Pt[], ...Pt[][]];
    if (!rest.length) {
      const whole = path(first), closed = (list: Shape[]) => ['rectangle', 'ellipse', 'polygon', 'loop'].includes(list[0]!.kind);
      // a closed way has no head: its hook is a corner
      if (closed(whole) && whole[0]!.err < 0.035) return whole;
      const end = hook(first), begin = !end && hook([...first].reverse());
      if (!end && !begin) return whole;
      const plain = path(end ? end[0] : [...(begin as [Pt[], Pt[]])[0]].reverse());
      return closed(plain) ? whole : [...tipped(plain, end ? 1 : 0), ...plain];
    }
    // a way and the marks of its head, at either end
    const longest = all.reduce((m, s) => (pathLength(s) > pathLength(m) ? s : m)), marks = all.filter((s) => s !== longest), way = even(longest), len = pathLength(way);
    const heads = [0, 1].map((w) => marks.filter((m) => head([m], way[w ? 95 : 0]!, way[w ? 71 : 24]!, len)));
    if (heads[0]!.length + heads[1]!.length === marks.length) {
      const plain = path(longest);
      let out = plain;
      for (const w of [0, 1] as const) if (heads[w]!.length) out = tipped(out, w);
      return [...out, ...plain];
    }
    // strokes that go on from each other's ends around a closed shape
    const [x0, y0, x1, y1] = box(all.flat()), near = 0.2 * Math.hypot(x1 - x0, y1 - y0), left = [...rest];
    let chain = first;
    while (left.length) {
      const tail = chain.at(-1)!, i = left.findIndex((s) => Math.min(gap(s[0]!, tail), gap(s.at(-1)!, tail)) < near);
      if (i < 0) return [];
      const [s] = left.splice(i, 1) as [Pt[]];
      chain = [...chain, ...(gap(s[0]!, tail) <= gap(s.at(-1)!, tail) ? s : [...s].reverse())];
    }
    return gap(chain[0]!, chain.at(-1)!) < near ? path(chain) : [];
  }
  // ---- a drawn formula: its strokes grouped into symbols, the layout from where they stand (y down, as on a screen)
  const boxOf = (all: Pt[][]) => box(all.flat()), wide = (b: Box) => b[2] - b[0], tall = (b: Box) => b[3] - b[1], midX = (b: Box) => (b[0] + b[2]) / 2, midY = (b: Box) => (b[1] + b[3]) / 2;
  const around = (ns: Ink[]): Box => [Math.min(...ns.map((n) => n.box[0])), Math.min(...ns.map((n) => n.box[1])), Math.max(...ns.map((n) => n.box[2])), Math.max(...ns.map((n) => n.box[3]))];
  const sign = (strokes: Pt[][]): Ink => ({ k: 'sign', strokes, box: boxOf(strokes) });
  const flat = (n: Ink) => n.k === 'sign' && wide(n.box) > 0 && tall(n.box) < 0.25 * wide(n.box);
  /** A root's sign in one stroke: down into a valley at the left, up, then along the top to the right. */
  const rootLike = (st: Pt[]): boolean => {
    const [x0, y0, x1, y1] = box(st), [w, h] = [x1 - x0, y1 - y0], s = st[0]![0] < st.at(-1)![0] ? st : [...st].reverse();
    const low = s.reduce((m, p) => (p[1] > m[1] ? p : m)), top = s.slice(s.indexOf(low)).filter((p) => p[1] < y0 + 0.3 * h);
    return h > 0 && w > 0.6 * h && low[0] < x0 + 0.55 * w && s.at(-1)![0] > x1 - 0.15 * w && s[0]![1] > y0 + 0.2 * h && top.length > 1 && Math.max(...top.map((p) => p[0])) - Math.min(...top.map((p) => p[0])) > 0.35 * w;
  };
  const apart = (a: Pt[][], b: Pt[][]) => { const p = a.flatMap((s) => even(s, 24)), q = b.flatMap((s) => even(s, 24)); return Math.min(...p.map((x) => Math.min(...q.map((y) => gap(x, y))))); };
  /** A stroke set too small to be a symbol of its own where the usual one is `unit`. */
  const speck = (n: Ink, unit: number) => Math.max(wide(n.box), tall(n.box)) < 0.22 * unit;
  /** The strokes that make one symbol together: touching, or a dot or bar over or under its like-wide rest (`i`, `=`, `≤`). */
  function signs(all: Ink[], unit: number): Ink[] {
    const list = [...all], dot = (n: Ink) => speck(n, unit);
    const joins = (a: Ink, b: Ink) => {
      if (a.k !== 'sign' || b.k !== 'sign') return false;
      const near = Math.max(a.box[1], b.box[1]) - Math.min(a.box[3], b.box[3]), across = Math.min(a.box[2], b.box[2]) - Math.max(a.box[0], b.box[0]), [w, v] = [wide(a.box), wide(b.box)];
      if (dot(a) || dot(b)) return across > -0.2 * unit && near > 0 && near < 0.6 * unit && Math.abs(midX(a.box) - midX(b.box)) < Math.max(0.25 * unit, 0.2 * Math.max(w, v));
      if ((flat(a) || flat(b)) && across > 0.6 * Math.min(w, v) && near > 0 && near < 0.45 * unit && Math.min(w, v) > 0.5 * Math.max(w, v)) return true;
      return apart(a.strokes, b.strokes) < 0.07 * unit;
    };
    for (let i = 0; i < list.length; i++) for (let j = i + 1; j < list.length; j++) if (joins(list[i]!, list[j]!)) {
      list[i] = sign([...(list[i] as Sign).strokes, ...(list[j] as Sign).strokes]);
      list.splice(j, 1);
      [i, j] = [-1, list.length];
    }
    return list;
  }
  /** Items in reading order, each raised or lowered one a script of the last on the line. */
  function row(all: Ink[], unit: number): Ink {
    const items = [...all].sort((a, b) => a.box[0] - b.box[0]), scripts = new Map<Ink, [Ink[], Ink[]]>(), of = (n: Ink) => scripts.get(n) ?? scripts.set(n, [[], []]).get(n)!, line: Ink[] = [];
    const bare = (n: Ink) => n.k === 'sign' && (flat(n) || speck(n, unit));
    // limits: over or under a tall sign, about its middle
    const tallest = items.filter((n) => n.k === 'sign' && !bare(n)).sort((a, b) => tall(b.box) - tall(a.box))[0], limits = new Set<Ink>();
    if (tallest) for (const side of [0, 1] as const) {
      const [x0, y0, x1, y1] = tallest.box, near = items.filter((n) => { const d = side ? n.box[1] - y1 : y0 - n.box[3]; return n !== tallest && tall(n.box) < 0.7 * (y1 - y0) && d > -0.05 * unit && d < Math.max(0.5 * unit, 0.4 * (y1 - y0)); });
      const found = near.filter((n) => Math.abs(midX(n.box) - (x0 + x1) / 2) < 0.6 * Math.max(x1 - x0, 0.4 * unit));
      // and what stands beside it on that side (`i=1` is wider than its sum)
      for (const n of found) for (const m of near) if (!found.includes(m) && Math.max(m.box[0] - n.box[2], n.box[0] - m.box[2]) < 0.5 * unit) found.push(m);
      for (const n of found) { limits.add(n); of(tallest)[side].push(n); }
    }
    for (const n of items) {
      if (limits.has(n)) continue;
      const base = line.at(-1);
      if (base && !bare(base)) {
        const b = base.box, h = Math.max(tall(b), 0.5 * unit), small = speck(n, unit);
        if (n.box[3] < b[1] + 0.6 * h && midY(n.box) < b[1] + (flat(n) ? 0.05 : 0.3) * h) { of(base)[0].push(n); continue; }
        if (!small && n.box[1] > b[1] + 0.4 * h && midY(n.box) > b[3] - 0.2 * h && n.box[3] > b[3] + 0.1 * h) { of(base)[1].push(n); continue; }
      }
      line.push(n);
    }
    const out = line.map((n): Ink => {
      const s = scripts.get(n);
      if (!s) return n;
      const [sup, sub] = s.map((l) => (l.length ? row(l, unit) : undefined));
      return { k: 'script', base: n, sup, sub, box: around([n, ...s.flat()]) };
    });
    return out.length === 1 ? out[0]! : { k: 'row', items: out, box: around(out) };
  }
  function lay(all: Ink[], unit: number): Ink {
    let items = [...all];
    // roots, the inner first: what stands under the sign
    const roots = items.filter((n): n is Sign => n.k === 'sign' && n.strokes.length === 1 && rootLike(n.strokes[0]!)).sort((a, b) => wide(a.box) - wide(b.box));
    for (const r of roots) {
      const body = items.filter((n) => n !== r && midX(n.box) > r.box[0] && midX(n.box) < r.box[2] && midY(n.box) > r.box[1] && midY(n.box) < r.box[3] + 0.1 * unit);
      items = [...items.filter((n) => n !== r && !body.includes(n)), { k: 'root', body: body.length ? lay(body, unit) : null, box: around([r, ...body]) }];
    }
    // fractions, the widest bar first: what stands over and under it
    const bars = items.filter((n) => flat(n) && wide(n.box) > 0.3 * unit).sort((a, b) => wide(b.box) - wide(a.box));
    for (const bar of bars) {
      if (!items.includes(bar)) continue;
      const [x0, , x1] = bar.box, y = midY(bar.box), tol = 0.08 * wide(bar.box), by = items.filter((n) => n !== bar && midX(n.box) > x0 - tol && midX(n.box) < x1 + tol);
      const over = by.filter((n) => n.box[3] < y + 0.1 * unit), under = by.filter((n) => n.box[1] > y - 0.1 * unit);
      // `÷`, `≡` and the like are signs with a bar in them, as is one that another stroke crosses
      const part = (l: Ink[]) => l.length === 1 && l[0]!.k === 'sign' && (speck(l[0]!, unit) || flat(l[0]!));
      if (!over.length || !under.length || over.length + under.length < by.length || (part(over) && part(under))) continue;
      items = [...items.filter((n) => n !== bar && !by.includes(n)), { k: 'frac', over: lay(over, unit), under: lay(under, unit), box: around([bar, ...by]) }];
    }
    return row(signs(items, unit), unit);
  }
  function formula(strokes: Pt[][]): Ink | null {
    let all = strokes.filter((s) => s.length);
    if (!all.length) return null;
    // a root's tick and the bar drawn on from its top: one stroke
    for (const bar of all) for (const tick of all) if (bar !== tick && all.includes(bar) && all.includes(tick)) {
      const way = bar[0]![0] < bar.at(-1)![0] ? bar : [...bar].reverse(), [x0, y0, x1, y1] = box(tick), joined = [...tick, ...way];
      if (tick.length > 2 && flat(sign([bar])) && gap(tick.at(-1)!, way[0]!) < 0.25 * Math.hypot(x1 - x0, y1 - y0) && rootLike(joined) && !rootLike(tick)) all = all.filter((s) => s !== bar && s !== tick).concat([joined]);
    }
    // the usual size of a symbol: roots and bars are as wide as what they hold
    const extent = (s: Pt[]) => { const b = box(s); return Math.max(wide(b), tall(b)); };
    const sizes = all.filter((s) => !rootLike(s) && !flat(sign([s]))).map(extent).sort((a, b) => a - b), big = sizes.filter((v) => v > 0.3 * sizes.at(-1)!);
    const unit = big[big.length >> 1] ?? Math.max(...all.map(extent)) ?? 1;
    return lay(all.map((s) => sign([s])), unit || 1);
  }
  /** The symbols of a formula in reading order. */
  const signsOf = (n: Ink | null | undefined): Sign[] => !n ? [] : n.k === 'sign' ? [n] : n.k === 'row' ? n.items.flatMap(signsOf) : n.k === 'frac' ? [n.over, n.under].flatMap(signsOf) : n.k === 'root' ? signsOf(n.body) : [n.base, n.sub, n.sup].flatMap(signsOf);
  const FUNCTIONS = /(?<![\\A-Za-z])(arcsin|arccos|arctan|sin|cos|tan|log|exp|lim|max|min|det)(?=([A-Za-z])?)/g;
  /** The formula as TeX, each symbol as `name` reads it. */
  function tex(n: Ink | null | undefined, name: (s: Sign) => string): string {
    if (!n) return '';
    if (n.k === 'sign') return name(n);
    if (n.k === 'frac') return `\\frac{${tex(n.over, name)}}{${tex(n.under, name)}}`;
    if (n.k === 'root') return `\\sqrt{${tex(n.body, name)}}`;
    if (n.k === 'script') return `${tex(n.base, name)}${n.sub ? `_{${tex(n.sub, name)}}` : ''}${n.sup ? `^{${tex(n.sup, name)}}` : ''}`;
    // a command's name ends at a blank before a letter
    return n.items.map((x) => tex(x, name)).reduce((a, b) => a + (/\\[A-Za-z]+$/.test(a) && /^[A-Za-z]/.test(b) ? ' ' : '') + b, '').replace(FUNCTIONS, (_, f, after) => `\\${f}${after ? ' ' : ''}`);
  }
  self.satexStrokes = { pen, steps, box, simplify, shapes, formula, signs: signsOf, tex };
})();
