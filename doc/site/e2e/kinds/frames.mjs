export const PROBE = `(() => { if (self.__frame) return;
  const rect = (r) => [r.left, r.top, r.right, r.bottom];
  const page = (e) => { const img = e.querySelector(':scope > img'); let op = img ? 1 : 0;
    for (let x = img; x && x !== document.body; x = x.parentElement) op *= +getComputedStyle(x).opacity;
    return { n: +e.dataset.page, drawn: !!img && img.complete && img.naturalWidth > 0 && !/^data:image\\/svg/.test(img.currentSrc || img.src), op, imgs: e.querySelectorAll(':scope > img.pdf-drawn').length }; };
  const echoes = () => { const texts = [], papers = [];
    for (const e of document.querySelectorAll('#play-pdf .pdf-echo:not(.pdf-push, .pdf-erased, .pdf-sketch, .pdf-sketch-paper)')) {
      if (!e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const r = e.getBoundingClientRect(); papers.push(rect(r));
      if (e.tagName === 'CANVAS') { const k = r.width / Math.max(1, e.width); for (const q of e.__texts ?? []) { const px = +(/([\\d.]+)px/.exec(q.font)?.[1] ?? 10) * Math.abs(q.sy || 1), x = r.left + q.x * k, y = r.top + q.y * k; if (q.t.trim()) texts.push([q.t, [x, y - px * k * 0.7, x + q.n * k, y + px * k * 0.2]]); } }
      else for (const i of e.querySelectorAll(':scope > i')) if (i.textContent.trim() && getComputedStyle(i.firstElementChild ?? i).visibility !== 'hidden') texts.push([i.textContent, rect(i.getBoundingClientRect())]);
    }
    return { texts, papers }; };
  const size = (a) => (a[2] - a[0]) * (a[3] - a[1]), shared = (a, b) => Math.max(0, Math.min(a[2], b[2]) - Math.max(a[0], b[0])) * Math.max(0, Math.min(a[3], b[3]) - Math.max(a[1], b[1]));
  // boxes of neighbouring glyphs touch: over each other once a third of the smaller one is covered
  const on = (a, b) => shared(a, b) > Math.min(size(a), size(b)) / 3;
  const overlaps = () => { const { texts, papers } = echoes(), out = [];
    if (!texts.length) return out;
    const words = [];
    for (const n of document.querySelectorAll('#play-pdf .pdf-page')) { const img = n.querySelector(':scope > img'), b = img?.__build; if (!b?.wordList) continue; const r = img.getBoundingClientRect(); if (r.bottom < 0 || r.top > innerHeight) continue; const k = r.width / (img.naturalWidth * 72 / (b.dpi ?? 72)); for (const w of b.wordList) if (w[0] === +n.dataset.page) words.push([w[5], [r.left + w[1] * k, r.top + w[2] * k, r.left + w[3] * k, r.top + w[4] * k]]); }
    // (a push's paper covers what it moves down: those words no longer show where the image has them)
    const under = [...papers, ...[...document.querySelectorAll('#play-pdf .pdf-echo.pdf-push')].map((e) => rect(e.getBoundingClientRect()))];
    const bare = words.filter(([, w]) => !under.some((p) => w[0] >= p[0] - 2 && w[2] <= p[2] + 2 && (w[1] + w[3]) / 2 >= p[1] - 1 && (w[1] + w[3]) / 2 <= p[3] + 1));
    texts.forEach(([t, a], i) => { for (const [u, b] of [...texts.slice(i + 1), ...bare]) if (size(a) > 4 && on(a, b)) out.push([t, u]); });
    return out; };
  self.__frame = { page, echoes, overlaps };
})()`;

/** How much slower than usual the machine draws the recorded frames: the runner says it, a recording given is judged as it is. */
export const machine = { slow: () => 1 };
/** How long the eye rests on one spot while reading: a small fault gone sooner is not noticed. */
const GLANCE_MS = 250;

/** The frames with a small fault that stays for a glance (`glance` ms, longer where the machine draws slower), or to the
 * recording's end. Blinking counts as staying. */
export function noticed(frames, broken, glance = GLANCE_MS * machine.slow()) {
  const spells = [];
  frames.forEach((f, i) => {
    if (!broken(f)) return;
    const end = frames[i + 1]?.t ?? f.t, last = spells.at(-1);
    if (last && f.t - last.end < glance) {
      last.end = end;
      last.frames.push(f);
    } else {
      spells.push({ start: f.t, end, frames: [f] });
    }
  });
  const left = (s) => s.frames.at(-1) === frames.at(-1);
  return spells.filter((s) => s.end - s.start >= glance || left(s)).flatMap((s) => s.frames);
}

export function judgeFrames(frames) {
  const fails = [];
  const hit = (what, broken, pick = (list, bad) => list.filter(bad)) => {
    const list = pick(frames, (f) => broken(f).length > 0);
    if (list.length) fails.push(`${what} in ${list.length} of ${frames.length} frames (first at ${Math.round(list[0].t - frames[0].t)} ms: ${JSON.stringify(broken(list[0])).slice(0, 220)})`);
  };
  hit('a page in view not drawn', (f) => f.pages.filter((p) => !p.drawn).map((p) => p.n));
  hit('a page in view dimmed', (f) => f.pages.filter((p) => p.drawn && p.op < 0.99).map((p) => [p.n, p.op]));
  hit('two builds drawn on one page', (f) => f.pages.filter((p) => p.imgs > 1).map((p) => p.n));
  hit('typed text over other text', (f) => f.over ?? [], noticed);
  return fails;
}
