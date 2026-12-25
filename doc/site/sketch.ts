// A picture as the run drew it, as SVG: the Typeset view, the cards, the PDF's echo of a picture being typed and the
// drawing editor's backdrop, on the site and in VS Code.
export {};
type Rec = Record<string, any>;
interface Sketches {
  /** The picture fit to the view, or at the scale `fixed` (px per pt) with the drawn area's origin in `data-x`, `data-y`. */
  svg(pic: Rec, fixed?: number): string;
  bounds(box: number[], exts: number[][], margin: number): number[];
}
declare global {
  interface Window { satexSketch: Sketches }
  var satexSketch: Sketches;
}
(() => {
  const esc = self.satexEsc;
  /** The box `[x, y, w, h]` grown to hold every extent `[x0, y0, x1, y1]` with `margin` around the extents. */
  const sketchBounds = (box: number[], exts: number[][], margin: number) => {
    let [x0, y0] = box, x1 = box[0]! + box[2]!, y1 = box[1]! + box[3]!;
    for (const e of exts) if (e.every(Number.isFinite)) { x0 = Math.min(x0!, e[0]! - margin); y0 = Math.min(y0!, e[1]! - margin); x1 = Math.max(x1, e[2]! + margin); y1 = Math.max(y1, e[3]! + margin); }
    return [x0!, y0!, x1 - x0!, y1 - y0!];
  };
  /** A picture as the run drew it (`satex typeset` records it in `sketches`): the paths pgf's driver wrote, in pt, and the node texts where the run set them. */
  const PICTURE_SCALE = 1.4, PICTURE_MAX = 560, PICTURE_PAD = 6;
  /** The font of its texts (style.css `.ts-sketch text`, `.pdf-sketch text`), nearest to the one TeX sets. */
  const PICTURE_FONT = "'Latin Modern Roman', 'CMU Serif', Georgia, serif";
  let pen: any;
  /** How wide `text` is in that font at 1pt; without a canvas (node) an upper bound. */
  const widthOf = (text: string) => {
    pen ??= typeof OffscreenCanvas === 'undefined' ? null : new OffscreenCanvas(1, 1).getContext('2d');
    if (!pen) return 0.6 * text.length;
    pen.font = `100px ${PICTURE_FONT}`;
    return pen.measureText(text).width / 100;
  };
  /** The clip paths drawn so far: each has its own `id` on the page. */
  let sketchClips = 0;
  /** `fixed`: pt to px at that scale, no padding, the drawn area's origin (pt) in `data-x`, `data-y` (the PDF's sketch over
   * a page, pdfSketchDraw), else fit to the view. */
  function sketchSvg(pic: Rec, fixed?: number) {
    // the run's colours, black as the theme's text colour
    const ink = (c?: string) => !c || c === '#000000' ? 'currentColor' : esc(c);
    const nums = (d: string) => (d.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number);
    const boxOf = (d: string) => { const v = nums(d), xs = v.filter((_: number, i: number) => i % 2 === 0), ys = v.filter((_: number, i: number) => i % 2 === 1); return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]; };
    const closed = pic.paths.filter((p: Rec) => /Z/.test(p.d)), frames = closed.map((p: Rec) => boxOf(p.d));
    // a shape both drawn and filled around a text (a node's `fill=…`) is tinted; one around none (an arrow tip, `-Kite`) is solid
    const holds = (b: number[]) => pic.texts.some((t: Rec) => { const [tx, ty] = t.base ? [t.x + 3, t.y - 3] : [t.x, t.y]; return b[0] <= tx && tx <= b[2] && b[1] <= ty && ty <= b[3]; });
    // what a path is clipped to, each once: a clip inside another is clipped by it
    const clips = new Map<string, string>();
    const clipped = (list: Rec[] = []) => list.reduce((outer: string, c) => {
      const body = `${outer}><path d="${esc(c.d)}"${c.evenodd ? ' clip-rule="evenodd"' : ''}/></clipPath>`;
      if (!clips.has(body)) clips.set(body, `ts-clip-${sketchClips++}`);
      return ` clip-path="url(#${clips.get(body)})"`;
    }, '');
    const looks = (p: Rec) => (p.evenodd ? ' fill-rule="evenodd"' : '') + (p.dash ? ` stroke-dasharray="${esc(p.dash.join(' '))}" style="stroke-linecap:butt"` : '') +
      (p.strokeOpacity != null ? ` stroke-opacity="${+p.strokeOpacity}"` : '') + (p.fillOpacity != null ? ` fill-opacity="${+p.fillOpacity}"` : '') + clipped(p.clips);
    const paths = pic.paths.map((p: Rec) => `<path d="${esc(p.d)}"${p.fill && p.stroke && /Z/.test(p.d) && holds(boxOf(p.d)) ? ' class="ts-shape"' : ''} fill="${p.fill ? ink(p.fillColor) : 'none'}" stroke="${p.stroke ? ink(p.strokeColor) : 'none'}" stroke-width="${Math.max(p.width, 0.6)}"${looks(p)}/>`).join('');
    // each text centred in the closed path around its point (its node's frame), shrunk to fit it; a space between
    // texts keeps each its own word for a click. A text the run put by its box (`base`) stands where it was put, its baseline's left end
    const framed = pic.texts.map((t: Rec) => t.base ? undefined : frames.filter((b: number[]) => b[0] <= t.x && t.x <= b[2] && b[1] <= t.y && t.y <= b[3]).sort((a: number[], b: number[]) => (a[2] - a[0]) * (a[3] - a[1]) - (b[2] - b[0]) * (b[3] - b[1]))[0]);
    // one size for the whole picture (its texts were set in one font): the median of the sizes each framed text fits
    // at, so one odd frame does not shrink them all; a text wider is squeezed
    // a text turned a quarter stands along the frame's height: its room is the frame turned back
    const roomIn = (f: number[], t: Rec) => { const [fw, fh] = [f[2]! - f[0]!, f[3]! - f[1]!]; return t.matrix && Math.abs(t.matrix[1]) > Math.abs(t.matrix[0]) ? [fh, fw] : [fw, fh]; };
    // a text turned, scaled or mirrored with its node (`a b c d` of PDF's `cm`, y up) about the point it is put at
    const posed = (t: Rec, x: number, y: number) => {
      if (!t.matrix) return '';
      const [a, b, c, d] = t.matrix.map(Number);
      return ` transform="matrix(${[a, -b, -c, d, x - a * x + c * y, y + b * x - d * y].map((v) => +v.toFixed(4)).join(' ')})"`;
    };
    // the closed paths' points, and the width a text put by its box has in the smallest one around its start, seen from the
    // text's own frame: the frame's far side less the space before the text
    const rings = closed.map((p: Rec) => { const v = nums(p.d); return v.flatMap((x: number, i: number) => i % 2 ? [] : [[x, v[i + 1]]]); });
    const inside = (t: Rec) => {
      const [a, b, c, d] = (t.matrix ?? [1, 0, 0, 1]).map(Number), det = a * d - b * c;
      if (!det) return Infinity;
      const boxes = rings.map((ring: number[][]) => boxOf(ring.map(([x, y]) => { const dx = x! - t.x, dy = t.y - y!; return `${((d * dx - c * dy) / det).toFixed(3)} ${((a * dy - b * dx) / det).toFixed(3)}`; }).join(' ')));
      const around = boxes.filter((r: number[]) => r[0] <= 0 && r[2] > 0 && r[1] <= 3 && r[3] >= 3).sort((p: number[], q: number[]) => (p[2] - p[0]) * (p[3] - p[1]) - (q[2] - q[0]) * (q[3] - q[1]))[0];
      return around ? around[2] + around[0] : Infinity;
    };
    const fits = pic.texts.map((t: Rec, k: number) => { const f = framed[k]; if (!f) return 9; const [fw, fh] = roomIn(f, t); return Math.min(fh - 3, (fw - 4) / Math.max(0.5, widthOf(String(t.text)))); }).sort((a: number, b: number) => a - b);
    const size = Math.max(4, Math.min(9, fits[(fits.length - 1) >> 1] ?? 9));
    // the ends of the open paths (edges): an unframed text stays between those on its row, never drawn through an edge
    const ends = pic.paths.filter((p: Rec) => !/Z/.test(p.d)).flatMap((p: Rec) => { const v = nums(p.d); return v.length >= 4 ? [[v[0], v[1]], [v.at(-2), v.at(-1)]] : []; });
    const gap = (t: Rec) => Math.min(Infinity, ...ends.filter(([ex, ey]: number[]) => Math.abs(ey! - t.y) <= size / 2 && Math.abs(ex! - t.x) >= size).map(([ex]: number[]) => 2 * (Math.abs(ex! - t.x) - 1)));
    const texts = pic.texts.map((t: Rec, k: number) => {
      if (t.base) {
        // from its left end up to its frame's far side or the first edge end on its row
        const edge = t.matrix ? Infinity : Math.min(Infinity, ...ends.filter(([ex, ey]: number[]) => ey! <= t.y + 3 && ey! >= t.y - 10 && ex! - t.x >= 10).map(([ex]: number[]) => ex! - t.x - 1));
        const wide = widthOf(String(t.text)) * 10, frame = inside(t), room = Math.min(edge, frame > wide / 3 ? frame : Infinity);
        const fit = wide > room ? ` textLength="${room.toFixed(2)}" lengthAdjust="spacingAndGlyphs"` : '';
        return `<text class="ts-base" data-k="${k}" x="${t.x}" y="${t.y}" font-size="10"${posed(t, t.x, t.y)}${fit} fill="${ink(t.color)}">${esc(t.text)}</text>`;
      }
      const f = framed[k], x = f ? (f[0] + f[2]) / 2 : t.x, y = f ? (f[1] + f[3]) / 2 : t.y, avail = f ? roomIn(f, t)[0]! - 4 : gap(t);
      const fit = widthOf(String(t.text)) * size > avail ? ` textLength="${avail.toFixed(2)}" lengthAdjust="spacingAndGlyphs"` : '';
      return `<text data-k="${k}" x="${x}" y="${y}" font-size="${size}" text-anchor="middle" dominant-baseline="central"${posed(t, x, y)}${fit}>${esc(t.text)}</text>`;
    }).join(' ');
    // the drawn area: the run's box, every frame and every text's extent (a text centred at x=0 reaches left of 0), with a
    // margin, so the sketch never clips what it draws (`Henlo` showed as `nlo`)
    const ext = pic.texts.map((t: Rec, k: number) => {
      const n = Math.max(1, String(t.text).length), f = framed[k];
      if (t.base) {
        // its corners, posed as it is
        const [a, b, c, d] = (t.matrix ?? [1, 0, 0, 1]).map(Number), w = Math.min(n * 6, inside(t));
        const at = [[0, -3], [w, -3], [0, 10], [w, 10]].map(([px, py]) => [t.x + a * px! + c * py!, t.y - b * px! - d * py!]);
        return [Math.min(...at.map((p) => p[0]!)), Math.min(...at.map((p) => p[1]!)), Math.max(...at.map((p) => p[0]!)), Math.max(...at.map((p) => p[1]!))];
      }
      if (f) return f;
      const hw = n * size * 0.3;
      return [t.x - hw, t.y - size / 2, t.x + hw, t.y + size / 2];
    });
    const [x, y, w, h] = sketchBounds(pic.box ?? boxOf(pic.paths.map((p: Rec) => p.d).join(' ') || `${pic.texts[0].x} ${pic.texts[0].y}`), [...frames, ...ext], 2);
    const pad = fixed ? 0 : PICTURE_PAD, scale = fixed ?? Math.min(PICTURE_SCALE, (PICTURE_MAX - 2 * PICTURE_PAD) / Math.max(w, 1));
    const width = fixed ? (w * scale).toFixed(2) : (w * scale + 2 * pad).toFixed(0), height = fixed ? (h * scale).toFixed(2) : (h * scale + 2 * pad).toFixed(0);
    const defs = clips.size ? `<defs>${[...clips].map(([body, id]) => `<clipPath id="${id}"${body}`).join('')}</defs>` : '';
    const label = pic.approximate ? 'TikZ picture as the run drew it, approximate where it did not know a number' : 'TikZ picture as the run drew it';
    return `<svg class="ts-sketch${pic.approximate ? ' approximate' : ''}" role="img" aria-label="${label}" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}"${fixed ? ` data-x="${x}" data-y="${y}" data-w="${w}" data-h="${h}"` : ''}>` +
      `<g transform="translate(${pad} ${pad}) scale(${scale}) translate(${-x} ${-y})">${defs}${paths}${texts}</g></svg>`;
  }
  self.satexSketch = { svg: sketchSvg, bounds: sketchBounds };
})();
