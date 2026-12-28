// Everyday symbols as a hand draws them (strokes in [-1, 1]², y down), each in several drawings: as written, with the
// strokes in another order and direction, wobbly, tilted, squeezed and lopsided. A drawing is right when one of the
// commands in `want` (as the list shows them, `+` or `\pm`) is a code of its row. Seeded, so every run draws the same.
const line = (a, c, n = 12) => Array.from({ length: n + 1 }, (_, i) => [a[0] + (c[0] - a[0]) * i / n, a[1] + (c[1] - a[1]) * i / n]);
const path = (...ps) => ps.slice(1).flatMap((p, i) => line(ps[i], p, 8).slice(i ? 1 : 0));
const arc = (cx, cy, rx, ry, a0, a1, n = 28) =>
  Array.from({ length: n + 1 }, (_, i) => { const t = a0 + (a1 - a0) * i / n; return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)]; });
const ring = (cx, cy, rx, ry) => arc(cx, cy, rx, ry, -Math.PI / 2, 1.5 * Math.PI, 40);
const spline = (P, n = 8) => {
  const out = [];
  for (let i = 0; i < P.length - 1; i++) {
    const p0 = P[Math.max(i - 1, 0)], p1 = P[i], p2 = P[i + 1], p3 = P[Math.min(i + 2, P.length - 1)];
    for (let k = 0; k < n; k++) {
      const t = k / n, t2 = t * t, t3 = t2 * t;
      out.push([0, 1].map((d) => 0.5 * (2 * p1[d] + (-p0[d] + p2[d]) * t + (2 * p0[d] - 5 * p1[d] + 4 * p2[d] - p3[d]) * t2 + (-p0[d] + 3 * p1[d] - 3 * p2[d] + p3[d]) * t3)));
    }
  }
  out.push(P.at(-1));
  return out;
};
/** A dot as a hand inks one: a small scribbled disk. */
const dot = (x, y) => arc(x, y, 0.06, 0.06, 0, 6 * Math.PI, 30).map(([u, v], k) => [x + (u - x) * (1 - k / 40), y + (v - y) * (1 - k / 40)]);
const PI = Math.PI;
const head = (tip, [dx, dy], s = 0.4) => path([tip[0] - dx * s - dy * s, tip[1] - dy * s + dx * s], tip, [tip[0] - dx * s + dy * s, tip[1] - dy * s - dx * s]);
const arrow = (a, b) => { const l = Math.hypot(b[0] - a[0], b[1] - a[1]); return [line(a, b), head(b, [(b[0] - a[0]) / l, (b[1] - a[1]) / l])]; };
const Arrow = (d) => [line([-1, -0.28 * d], [0.65, -0.28 * d]), line([-1, 0.28 * d], [0.65, 0.28 * d]), path([0.35, -0.65], [1, 0], [0.35, 0.65])];
const mirror = (st) => st.map((s) => s.map(([x, y]) => [-x, y]));
const hook = (r = 0.8) => spline([[r, -0.8], [-0.3, -0.8], [-0.8, -0.4], [-0.8, 0.4], [-0.3, 0.8], [r, 0.8]]);

/** `[name, want, strokes]`: the commands that set it (any one counts), and one plain drawing. */
export const SYMBOLS = [
  ['+', ['+', '\\mathplus'], [line([-0.8, 0], [0.8, 0]), line([0, -0.8], [0, 0.8])]],
  ['×', ['\\times'], [line([-0.7, -0.7], [0.7, 0.7]), line([0.7, -0.7], [-0.7, 0.7])]],
  ['−', ['-', '\\minus', '\\mathminus'], [line([-0.9, 0], [0.9, 0])]],
  ['=', ['=', '\\equal'], [line([-0.8, -0.3], [0.8, -0.3]), line([-0.8, 0.3], [0.8, 0.3])]],
  ['/', ['/', '\\slash', '\\mathslash'], [line([0.5, -1], [-0.5, 1])]],
  ['\\', ['\\backslash', '\\setminus', '\\textbackslash'], [line([-0.5, -1], [0.5, 1])]],
  ['|', ['|', '\\vert', '\\mid', '\\lvert', '\\rvert'], [line([0, -1], [0, 1])]],
  ['<', ['<', '\\less'], [path([0.7, -0.7], [-0.7, 0], [0.7, 0.7])]],
  ['>', ['>', '\\greater'], [path([-0.7, -0.7], [0.7, 0], [-0.7, 0.7])]],
  ['→', ['\\rightarrow', '\\to', '\\longrightarrow'], arrow([-1, 0], [1, 0])],
  ['←', ['\\leftarrow', '\\gets', '\\longleftarrow'], arrow([1, 0], [-1, 0])],
  ['↑', ['\\uparrow'], arrow([0, 1], [0, -1])],
  ['↓', ['\\downarrow'], arrow([0, -1], [0, 1])],
  ['⇒', ['\\Rightarrow', '\\implies', '\\Longrightarrow'], Arrow(1)],
  ['⇐', ['\\Leftarrow', '\\impliedby', '\\Longleftarrow'], mirror(Arrow(1))],
  ['↔', ['\\leftrightarrow', '\\longleftrightarrow'], [line([-1, 0], [1, 0]), head([1, 0], [1, 0]), head([-1, 0], [-1, 0])]],
  ['∑', ['\\sum'], [path([0.7, -1], [-0.7, -1], [0.15, 0], [-0.7, 1], [0.7, 1])]],
  ['∏', ['\\prod'], [line([-0.8, -0.85], [0.8, -0.85]), line([-0.5, -0.85], [-0.5, 0.9]), line([0.5, -0.85], [0.5, 0.9])]],
  ['∫', ['\\int'], [spline([[0.45, -0.8], [0.25, -1], [0.05, -0.8], [0, 0], [-0.05, 0.8], [-0.25, 1], [-0.45, 0.8]])]],
  ['√', ['\\sqrt', '\\surd'], [path([-1, 0.1], [-0.7, -0.05], [-0.35, 0.9], [0.1, -0.9], [1, -0.9])]],
  ['∞', ['\\infty'], [Array.from({ length: 49 }, (_, i) => { const t = i / 48 * 2 * PI, q = 1 + Math.sin(t) ** 2; return [Math.cos(t) / q, 1.2 * Math.sin(t) * Math.cos(t) / q]; })]],
  ['α', ['\\alpha'], [spline([[0.9, 0.7], [0.4, 0.2], [-0.2, -0.5], [-0.8, -0.1], [-0.4, 0.7], [0.2, 0.3], [0.6, -0.4], [0.85, -0.5]])]],
  ['β', ['\\beta'], [spline([[-0.5, 1], [-0.5, -0.4], [-0.2, -0.95], [0.3, -0.85], [0.35, -0.4], [-0.3, -0.1], [0.5, 0.2], [0.6, 0.7], [0.1, 1], [-0.5, 0.7]])]],
  ['γ', ['\\gamma'], [spline([[-0.8, -0.5], [-0.2, -0.3], [0.1, 0.1], [0.1, 0.9], [0.1, 0.1], [0.5, -0.3], [0.9, -0.55]])]],
  ['δ', ['\\delta'], [spline([[0.4, -0.9], [-0.3, -0.9], [0.3, -0.4], [0.6, 0.2], [0.3, 0.85], [-0.3, 0.8], [-0.5, 0.3], [-0.1, -0.2], [0.3, -0.35]])]],
  ['ε', ['\\epsilon', '\\varepsilon'], [spline([[0.6, -0.6], [0.1, -0.8], [-0.4, -0.5], [-0.1, -0.05], [-0.5, 0.4], [-0.1, 0.85], [0.6, 0.7]])]],
  ['θ', ['\\theta', '\\vartheta'], [ring(0, 0, 0.6, 0.95), line([-0.6, 0], [0.6, 0])]],
  ['λ', ['\\lambda'], [line([-0.6, -0.9], [0.7, 0.9]), line([-0.7, 0.9], [0.05, -0.1])]],
  ['μ', ['\\mu'], [line([-0.6, -0.6], [-0.6, 1]), spline([[-0.6, 0.3], [-0.5, 0.8], [0, 0.8], [0.3, 0.3], [0.35, -0.6], [0.35, 0.3], [0.45, 0.8], [0.8, 0.6]])]],
  ['π', ['\\pi'], [line([-0.8, -0.55], [0.8, -0.55]), line([-0.4, -0.55], [-0.45, 0.85]), line([0.35, -0.55], [0.35, 0.85])]],
  ['σ', ['\\sigma'], [spline([[0.8, -0.55], [0.1, -0.55], [-0.5, -0.2], [-0.45, 0.5], [0.1, 0.8], [0.6, 0.4], [0.45, -0.2], [0.1, -0.5]])]],
  ['φ', ['\\phi', '\\varphi'], [ring(0, 0, 0.55, 0.5), line([0, -1], [0, 1])]],
  ['ω', ['\\omega'], [spline([[-0.9, -0.4], [-0.8, 0.4], [-0.4, 0.7], [0, 0.1], [0.4, 0.7], [0.8, 0.4], [0.9, -0.4]])]],
  ['Δ', ['\\Delta', '\\triangle', '\\bigtriangleup', '\\vartriangle'], [path([0, -0.95], [-0.85, 0.85], [0.85, 0.85], [0, -0.95])]],
  ['Σ', ['\\Sigma', '\\sum'], [path([0.7, -0.9], [-0.7, -0.9], [0.1, 0], [-0.7, 0.9], [0.7, 0.9])]],
  ['Ω', ['\\Omega'], [path([-0.9, 0.9], [-0.4, 0.9], [-0.7, 0.3], [-0.65, -0.4], [0, -0.9], [0.65, -0.4], [0.7, 0.3], [0.4, 0.9], [0.9, 0.9])]],
  ['≤', ['\\leq', '\\le', '\\leqslant'], [path([0.8, -0.9], [-0.8, -0.35], [0.8, 0.2]), line([-0.8, 0.65], [0.8, 0.65])]],
  ['≥', ['\\geq', '\\ge', '\\geqslant'], [path([-0.8, -0.9], [0.8, -0.35], [-0.8, 0.2]), line([-0.8, 0.65], [0.8, 0.65])]],
  ['≠', ['\\neq', '\\ne'], [line([-0.8, -0.3], [0.8, -0.3]), line([-0.8, 0.3], [0.8, 0.3]), line([0.45, -0.9], [-0.45, 0.9])]],
  ['≈', ['\\approx'], [spline([[-0.9, -0.3], [-0.45, -0.6], [0, -0.3], [0.45, 0], [0.9, -0.3]]), spline([[-0.9, 0.3], [-0.45, 0], [0, 0.3], [0.45, 0.6], [0.9, 0.3]])]],
  ['≡', ['\\equiv'], [line([-0.8, -0.5], [0.8, -0.5]), line([-0.8, 0], [0.8, 0]), line([-0.8, 0.5], [0.8, 0.5])]],
  ['∼', ['\\sim', '~', '\\textasciitilde'], [spline([[-0.9, 0.15], [-0.45, -0.3], [0, 0], [0.45, 0.3], [0.9, -0.15]])]],
  ['∈', ['\\in'], [hook(), line([-0.8, 0], [0.7, 0])]],
  ['∉', ['\\notin'], [hook(), line([-0.8, 0], [0.7, 0]), line([0.4, -1], [-0.3, 1])]],
  ['⊂', ['\\subset'], [hook()]],
  ['⊃', ['\\supset'], mirror([hook()])],
  ['⊆', ['\\subseteq'], [spline([[0.8, -0.8], [-0.3, -0.8], [-0.8, -0.45], [-0.8, 0.05], [-0.3, 0.4], [0.8, 0.4]]), line([-0.8, 0.85], [0.8, 0.85])]],
  ['∪', ['\\cup'], [spline([[-0.7, -0.9], [-0.7, 0.2], [-0.3, 0.8], [0.3, 0.8], [0.7, 0.2], [0.7, -0.9]])]],
  ['∩', ['\\cap'], [spline([[-0.7, 0.9], [-0.7, -0.2], [-0.3, -0.8], [0.3, -0.8], [0.7, -0.2], [0.7, 0.9]])]],
  ['∀', ['\\forall'], [path([-0.8, -0.9], [0, 0.9], [0.8, -0.9]), line([-0.45, -0.1], [0.45, -0.1])]],
  ['∃', ['\\exists'], [path([-0.6, -0.9], [0.6, -0.9], [0.6, 0.9], [-0.6, 0.9]), line([-0.5, 0], [0.6, 0])]],
  ['∂', ['\\partial'], [spline([[0.5, -0.2], [0.1, -0.1], [-0.45, 0.2], [-0.4, 0.8], [0.1, 0.9], [0.55, 0.4], [0.45, -0.4], [0.1, -0.9], [-0.3, -0.9], [-0.5, -0.6]])]],
  ['∇', ['\\nabla'], [path([-1, -0.8], [1, -0.8], [0, 0.9], [-1, -0.8])]],
  // the list cut to its ink cannot tell a small ring from a big one, nor a dot from a disk: any of them counts
  ['°', ['\\degree', '\\textdegree', '\\circ', '\\bigcirc', '\\mdlgwhtcircle', '\\lgwhtcircle'], [ring(0, 0, 0.3, 0.3)]],
  ['±', ['\\pm'], [line([-0.8, -0.2], [0.8, -0.2]), line([0, -0.9], [0, 0.5]), line([-0.8, 0.85], [0.8, 0.85])]],
  ['∅', ['\\emptyset', '\\varnothing'], [ring(0, 0, 0.7, 0.8), line([0.85, -1], [-0.85, 1])]],
  ['∧', ['\\wedge', '\\land'], [path([-0.8, 0.85], [0, -0.85], [0.8, 0.85])]],
  ['∨', ['\\vee', '\\lor'], [path([-0.8, -0.85], [0, 0.85], [0.8, -0.85])]],
  ['¬', ['\\neg', '\\lnot'], [path([-0.9, -0.2], [0.9, -0.2], [0.9, 0.5])]],
  ['⊥', ['\\perp', '\\bot'], [line([-0.9, 0.8], [0.9, 0.8]), line([0, 0.8], [0, -0.9])]],
  ['∥', ['\\parallel', '\\|', '\\Vert'], [line([-0.3, -0.9], [-0.3, 0.9]), line([0.3, -0.9], [0.3, 0.9])]],
  ['÷', ['\\div'], [line([-0.9, 0], [0.9, 0]), dot(0, -0.6), dot(0, 0.6)]],
  ['·', ['\\cdot', '\\cdotp', '\\centerdot', '\\bullet', '\\mdlgblkcircle', '\\mdblkcircle', '\\lgblkcircle'], [dot(0, 0)]],
  ['⊕', ['\\oplus'], [ring(0, 0, 0.9, 0.9), line([-0.9, 0], [0.9, 0]), line([0, -0.9], [0, 0.9])]],
  ['⊗', ['\\otimes'], [ring(0, 0, 0.9, 0.9), line([-0.63, -0.63], [0.63, 0.63]), line([0.63, -0.63], [-0.63, 0.63])]],
  ['∗', ['*', '\\ast', '\\star'], [line([0, -0.9], [0, 0.9]), line([-0.8, -0.45], [0.8, 0.45]), line([-0.8, 0.45], [0.8, -0.45])]],
  ['ℓ', ['\\ell'], [spline([[-0.4, 0.7], [0.2, 0.1], [0.4, -0.6], [0.1, -0.95], [-0.15, -0.5], [-0.2, 0.4], [0, 0.9], [0.4, 0.75]])]],
  ['(', ['('], [arc(0.9, 0, 0.9, 1, PI * 0.72, PI * 1.28)]],
  [')', [')'], [arc(-0.9, 0, 0.9, 1, -PI * 0.28, PI * 0.28)]],
  ['[', ['[', '\\lbrack'], [path([0.4, -1], [-0.3, -1], [-0.3, 1], [0.4, 1])]],
  [']', [']', '\\rbrack'], [path([-0.4, -1], [0.3, -1], [0.3, 1], [-0.4, 1])]],
  ['{', ['\\{', '\\lbrace'], [spline([[0.4, -1], [0, -0.9], [0, -0.2], [-0.35, 0], [0, 0.2], [0, 0.9], [0.4, 1]])]],
  ['↦', ['\\mapsto'], [line([-0.9, -0.4], [-0.9, 0.4]), ...arrow([-0.9, 0], [1, 0])]],
  ['⊤', ['\\top'], [line([-0.9, -0.8], [0.9, -0.8]), line([0, -0.8], [0, 0.9])]],
];

/** The seeded random source of tests/harness.mjs (mulberry32). */
export function rng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
/** A smooth wobble: each stroke's points pushed by a few slow sine waves of amplitude `a`. */
const wobble = (st, a, r) => st.map((s) => {
  const w = [0, 1, 2].map(() => [r() * 2 * PI, 1 + r() * 2, (r() - 0.5) * 2 * a, (r() - 0.5) * 2 * a]);
  return s.map(([x, y], k) => {
    const t = k / Math.max(1, s.length - 1);
    return w.reduce(([u, v], [ph, f, ax, ay]) => [u + ax * Math.sin(ph + f * PI * t), v + ay * Math.cos(ph + f * PI * t)], [x, y]);
  });
});
const affine = (st, [a, b, c, d, e, f]) => st.map((s) => s.map(([x, y]) => [a * x + b * y + e, c * x + d * y + f]));
const rot = (deg) => { const t = deg * PI / 180; return [Math.cos(t), -Math.sin(t), Math.sin(t), Math.cos(t), 0, 0]; };
/** Each stroke's ends moved apart by up to `a` (a line drawn too long or short), its middle carried along. */
const lopsided = (st, a, r) => st.map((s) => {
  if (s.length < 2) return s;
  const d0 = [(r() - 0.5) * 2 * a, (r() - 0.5) * 2 * a], d1 = [(r() - 0.5) * 2 * a, (r() - 0.5) * 2 * a];
  return s.map(([x, y], k) => { const t = k / (s.length - 1); return [x + d0[0] * (1 - t) + d1[0] * t, y + d0[1] * (1 - t) + d1[1] * t]; });
});
/** Whether a row's codes (`+ \\mathplus \\faPlus`) hold one of the commands `want`. */
export const holds = (want) => {
  const re = new RegExp(`(^|\\s)(${want.map((w) => w.replace(/[\\^$.*+?()[\]{}|]/g, '\\$&')).join('|')})(?=\\s|$)`);
  return (codes) => re.test(codes);
};
/** The drawings of each symbol: `[symbol, variant, want, strokes]`, the user's `+` last. */
export function drawings(seed = 1222) {
  const r = rng(seed), out = [];
  for (const [name, want, st] of SYMBOLS) {
    const v = {
      plain: st,
      // the strokes in the other order, each drawn the other way
      reversed: st.slice().reverse().map((s) => s.slice().reverse()),
      wobbly: wobble(st, 0.05, r),
      tilted: wobble(affine(st, rot((r() - 0.5) * 16)), 0.03, r),
      narrow: wobble(affine(st, [0.7, 0, 0, 1, 0, 0]), 0.03, r),
      flat: wobble(affine(st, [1, 0, 0, 0.75, 0, 0]), 0.03, r),
      lopsided: lopsided(wobble(st, 0.03, r), 0.18, r),
      slanted: lopsided(affine(st, [1, -0.2, 0, 1, 0, 0]), 0.1, r),
    };
    for (const [k, s] of Object.entries(v)) out.push([name, k, want, s]);
  }
  out.push(['+', 'user', SYMBOLS[0][1], USER_PLUS]);
  return out;
}
/** A user's `+` (2026-12-22, a screenshot): the crossing above the middle, the bar drawn long and ending in an upturn;
 * it listed `\Uparrow`, harpoons and `\rfloor` first, `+` out of sight. */
export const USER_PLUS = [spline([[-0.82, -0.02], [-0.3, -0.04], [0.3, -0.01], [0.62, 0.0], [0.7, -0.04]]), line([0.04, -0.62], [0.02, 0.88])];
