// What a hand does to a plain drawing: seeded, bounded perturbations. Strokes are lists of [x, y], y down, any unit;
// the result is in the pixels of the 256 px pad.
export { rng } from '../e2e/fixtures/draw-everyday.mjs';

export const PAD = 256;

const distance = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const mix = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
const length = (s) => s.slice(1).reduce((sum, p, i) => sum + distance(s[i], p), 0);
const between = (random, low, high) => low + (high - low) * random();
/** Near 0 more often than near its bounds `±limit`. */
const spread = (random, limit) => (random() + random() - 1) * limit;

const extent = (strokes) => {
  const points = strokes.flat();
  const xs = points.map((p) => p[0]), ys = points.map((p) => p[1]);
  return { left: Math.min(...xs), top: Math.min(...ys), right: Math.max(...xs), bottom: Math.max(...ys) };
};

/** Centred on 0, the longer side of its box 1. */
export const unit = (strokes) => {
  const box = extent(strokes);
  const side = Math.max(box.right - box.left, box.bottom - box.top) || 1;
  const cx = (box.left + box.right) / 2, cy = (box.top + box.bottom) / 2;
  return strokes.map((s) => s.map(([x, y]) => [(x - cx) / side, (y - cy) / side]));
};

/** The stroke as points `step()` apart along it. */
const resample = (s, step) => {
  if (s.length < 2) return s.slice();
  const out = [s[0]];
  let left = step();
  for (let i = 1; i < s.length; i++) {
    let from = s[i - 1], d = distance(from, s[i]);
    while (d >= left) {
      from = mix(from, s[i], left / d);
      out.push(from);
      d -= left;
      left = step();
    }
    left -= d;
  }
  out.push(s.at(-1));
  return out;
};

const offLine = (p, a, b) => {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
  return distance(p, mix(a, b, t));
};
/** Ramer, Douglas and Peucker: the few straight segments within `tolerance` of the stroke. */
const straightened = (s, tolerance) => {
  if (s.length < 3) return s;
  let worst = 0, at = 0;
  for (let i = 1; i < s.length - 1; i++) {
    const d = offLine(s[i], s[0], s.at(-1));
    if (d > worst) [worst, at] = [d, i];
  }
  if (worst <= tolerance) return [s[0], s.at(-1)];
  return [...straightened(s.slice(0, at + 1), tolerance).slice(0, -1), ...straightened(s.slice(at), tolerance)];
};

/** Corners cut round. */
const rounded = (s, times) => {
  const fine = resample(s, () => 0.03);
  for (let k = 0; k < times; k++) {
    for (let i = 1; i < fine.length - 1; i++) fine[i] = mix(fine[i], mix(fine[i - 1], fine[i + 1], 0.5), 0.7);
  }
  return fine;
};

const closed = (s) => s.length > 5 && distance(s[0], s.at(-1)) < 0.08 * length(s);

/** A loop started elsewhere, then left open or run past its start. */
const looped = (s, random) => {
  const fine = resample(s, () => 0.02);
  const at = Math.floor(random() * fine.length);
  const turned = [...fine.slice(at), ...fine.slice(1, at + 1)];
  const change = between(random, -0.07, 0.1);
  const count = Math.round(Math.abs(change) * turned.length);
  return change < 0 ? turned.slice(0, turned.length - count) : [...turned, ...turned.slice(1, count + 1)];
};

/** Each end drawn a little further or stopped short, along its direction. */
const tails = (s, random) => {
  const whole = length(s);
  if (!whole) return s;
  const out = resample(s, () => 0.02);
  for (let end = 0; end < 2; end++) {
    out.reverse();
    const by = spread(random, 0.09) * Math.min(whole, 1);
    if (by < 0) {
      for (let cut = -by; out.length > 2 && cut > 0; out.pop()) cut -= distance(out.at(-1), out.at(-2));
    } else {
      const to = out.at(-1), from = out.at(-Math.min(6, out.length));
      const d = distance(from, to) || 1;
      out.push([to[0] + ((to[0] - from[0]) / d) * by, to[1] + ((to[1] - from[1]) / d) * by]);
    }
  }
  return out;
};

/** The order and direction of the strokes, strokes run together without lifting the pen or lifted midway. */
const sequenced = (strokes, random, did) => {
  let out = strokes.map((s) => s.slice());
  if (random() < 0.5 && out.length > 1) {
    did.add('reordered');
    out = out.map((s) => [random(), s]).sort((a, b) => a[0] - b[0]).map(([, s]) => s);
  }
  out = out.map((s) => (random() < 0.5 ? (did.add('reversed'), s.reverse()) : s));
  for (let i = 0; i + 1 < out.length; i++) {
    if (distance(out[i].at(-1), out[i + 1][0]) < 0.2 && random() < 0.3) {
      did.add('joined');
      out.splice(i, 2, [...out[i], ...out[i + 1]]);
    }
  }
  return out.flatMap((s) => {
    if (random() >= 0.1 || closed(s) || length(s) < 0.8) return [s];
    did.add('split');
    const fine = resample(s, () => 0.02);
    const at = Math.round(fine.length * between(random, 0.3, 0.7));
    return [fine.slice(0, at + 1), fine.slice(at)];
  });
};

/** The whole drawing squeezed, sheared and tilted. */
const tilted = (strokes, random) => {
  const squeeze = Math.exp(spread(random, 0.28)), shear = spread(random, 0.22), turn = spread(random, 0.2);
  const cos = Math.cos(turn), sin = Math.sin(turn);
  return strokes.map((s) =>
    s.map(([x, y]) => {
      const u = x * squeeze + y * shear, v = y / squeeze;
      return [u * cos - v * sin, u * sin + v * cos];
    })
  );
};

/** Three slow waves bend the whole drawing; each stroke lands a little off and its line trembles. */
const shaken = (strokes, random) => {
  const waves = [0, 1, 2].map(() => ({
    kx: between(random, -4, 4),
    ky: between(random, -4, 4),
    phase: between(random, 0, 7),
    dx: spread(random, 0.035),
    dy: spread(random, 0.035),
  }));
  const tremble = between(random, 0, 0.007);
  return strokes.map((s) => {
    const off = strokes.length > 1 ? [spread(random, 0.05), spread(random, 0.05)] : [0, 0];
    let nx = 0, ny = 0;
    return s.map(([x, y]) => {
      nx = 0.6 * nx + spread(random, tremble);
      ny = 0.6 * ny + spread(random, tremble);
      let u = x + off[0] + nx, v = y + off[1] + ny;
      for (const w of waves) {
        const t = Math.sin(w.kx * x + w.ky * y + w.phase);
        u += w.dx * t;
        v += w.dy * t;
      }
      return [u, v];
    });
  });
};

/** Somewhere on the pad at some size; `dotSize` in pad pixels for a drawing that is only a dot. */
const placed = (strokes, random, dotSize) => {
  const size = dotSize ? dotSize * between(random, 0.7, 1.4) : PAD * between(random, 0.35, 0.85);
  const at = unit(strokes);
  const box = extent(at);
  const margin = 8;
  const room = (low, high) =>
    between(random, margin - low * size, Math.max(margin - low * size, PAD - margin - high * size));
  const x = room(box.left, box.right), y = room(box.top, box.bottom);
  return at.map((s) => s.map(([u, v]) => [+(x + u * size).toFixed(1), +(y + v * size).toFixed(1)]));
};

/** One drawing of `plain` as a hand makes it, and what was done to it. A `dot` (a full stop, a centred dot) keeps
 * to a dot's size. */
export function perturb(plain, random, { dot = false } = {}) {
  let strokes = unit(plain);
  const did = new Set();
  if (dot) return { strokes: placed(strokes, random, 22), did: ['dot'] };
  strokes = sequenced(strokes, random, did);
  const manner = random();
  did.add(manner < 0.3 ? 'corners sharp' : manner < 0.6 ? 'corners round' : 'corners kept');
  strokes = strokes.map((s) => {
    if (s.length < 2 || length(s) < 0.15) return s;
    if (closed(s) && random() < 0.6) {
      did.add('loop open or overrun');
      s = looped(s, random);
    } else if (random() < 0.6) {
      did.add('tails changed');
      s = tails(s, random);
    }
    if (manner < 0.3) return straightened(s, between(random, 0.015, 0.045));
    if (manner < 0.6) return rounded(s, 2 + Math.floor(random() * 10));
    return s;
  });
  strokes = shaken(tilted(strokes, random).map((s) => resample(s, () => 0.03)), random);
  // the pen's events come unevenly: fast stretches leave few points
  return { strokes: placed(strokes, random).map((s) => resample(s, () => between(random, 2, 14))), did: [...did] };
}
