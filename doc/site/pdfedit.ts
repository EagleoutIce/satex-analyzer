// Editing in the PDF: what a column-width handle and a caret on the pages map to in the source.
// Pure: SyncTeX records and the server's tables in, places and new values out (playground.js draws and writes).
export {};
/** A SyncTeX record as playground.js parses it, in bp from the page's top left. */
type Box = { page: number; file: string; line: number; kind: string; x: number; y: number; w: number; h: number; d: number };
/** A table of `satex/dialogApply` kind `columns` (crates/editor/src/lsp/dialogs.rs). */
type Table = { env: string; lines: [number, number]; width: unknown; cols: { align: string; width: string; node: SnapNode | null; spec?: SnapNode }[] };
/** A column found on a page: its index, where its cells' boxes stand, how wide they are, in bp. */
type Placed = { k: number; page: number; x: number; w: number; t: number; d: number; n: number };
/** A width as written that a drag may rewrite: a length (`3cm`) or a share of a width (`.3\linewidth`). */
/** A box on a page, in bp: left, top, right, bottom. */
/** A word on a page as the words file lists it: page, left, top, right, baseline, text, in bp. */
type Word = [number, number, number, number, number, string];
/** A verbatim body: `from..to` of the text, a block (`verbatim`, `lstlisting`, `minted`) or inline (`\verb|…|`), its closer. */
type Verb = { from: number; to: number; block: boolean; close: string };
/** A source word: its offsets `s..e` in the text and what the page shows of it. */
type Tok = { s: number; e: number; t: string };
type Flat = { page: number; l: number; t: number; r: number; d: number };
/** A column spec rewritten (`respec`): all of it, its `>{…}` groups and its letter with the width; `array`: the
 * package it needs. */
/** An edit of a text: `from..to` becomes `now`. */
type Edit = { from: number; to: number; now: string };
/** A table's own column padding (`padding`) or one gap's space (`gap`): as written, and the edits setting it. */
type Spacing = { now: string | null; edits(v: string | null): Edit[] };
type Respec = { body: string; pre: string; letter: string; array: boolean };
/** The table controls shown: table `t`, its column `col`, row `row`, column line `cgap`, row line `rgap` (null: none). */
type TabOn = { t: number; col: number | null; row: number | null; cgap: number | null; rgap: number | null };
/** A row or column inserted before `at`, deleted at `at`, or moved from `at` to `to` (pdfedit.ts tableOp). */
type TableOp = { what: 'row' | 'col'; act: 'insert' | 'delete' | 'move'; at: number; to?: number };
type Form = { kind: 'len'; num: number; unit: string } | { kind: 'share'; num: number; name: string; lead: boolean };
/** A piece of a paragraph for the echo's line breaking: its width `n` and the space before it `gap` (bp); `par` starts
 * a new paragraph (Enter), `brk` a new row of the same one (`\\\\`). Anything else it carries (its text, the page word it is) rides along. */
/** The space a display `h` over and `d` under its baseline (ems) takes beyond a line's skip, as TeX sets it in a LaTeX
 * class: \\abovedisplayskip and \\belowdisplayskip of an em, a box too tall for the skip of 1.2 em kept 0.1 em clear
 * of the line before (0.2 deep) or after (0.7 high). Where the line before ends 2 em or more left of it (`pad`), the
 * short skips: none above, 0.6 em below. */
export function displaySpace(h: number, d: number, em: number) {
  const over = Math.max(0, h - 0.9) * em, under = Math.max(0, d - 0.4) * em;
  return { disp: em + over, dshort: over, below: em + under, bshort: 0.6 * em + under, pad: 2 * em };
}
/** `disp`: display math, centered on a row of its own, that much more space above it (bp), `below` after it; `dshort`
 * and `bshort` instead where the row before ends `pad` left of it (displaySpace). */
/** `pen`: a break after it costs that penalty (a formula's relation or binary operator); `mg`: its gap is a formula's
 * own space, no break (TeX breaks math only at penalties). `held`: its gap stays at the end (an \hbox drops no last space). */
type Piece = { gap: number; n: number; par?: boolean; brk?: boolean; disp?: number; dshort?: number; below?: number; bshort?: number; pad?: number; st?: number; sh?: number; hy?: boolean; hw?: number; pen?: number; mg?: boolean; tie?: boolean; held?: boolean };
/** The lines a paragraph may take: its right edge, its left margin, the indent and gap of a new paragraph, the rows the
 * page set after the first (each its left edge and its own words, gaps set), whether a row may take words up (`pull`). */
type Line<P> = { right: number; left: number; indent: number; skip: number; parskip: number; rows: { x: number; pieces: P[] }[]; pull?: boolean; shrink?: number; justify?: boolean; fit?: boolean; breaks?: { breaks: number[]; ratios: number[] } | null; skips?: Skips | null; passes?: Passes | null; first?: number };
/** A glue: its width, stretch and its order, shrink and its order (tex.web §150), in bp. */
type Glue5 = [number, number, number, number, number];
/** The glue at a paragraph's lines' ends: \leftskip, \rightskip, \parfillskip. */
type Skips = { left: Glue5; right: Glue5; fill: Glue5 };
/** The passes TeX breaks a paragraph in: \pretolerance, \tolerance, \emergencystretch (bp). */
type Passes = { pretolerance: number; tolerance: number; emergency: number };
/** Rows laid out: each its left edge, its pieces placed (`x`), the page row it takes (`from`: -2 the first, -1 a new
 * one) and a new row's baseline shift from the row before (`dy`); `freed` the page rows whose words all went up. */
/** A piece of prose as typed (pdfedit.ts `prose`). */
type Prose = { t: string; gap: boolean; par: boolean; ctx: string; brk?: boolean; dim?: boolean; tie?: boolean; box?: unknown };
/** What a control word sets in the echo: a glyph's text, or a box the run set (`box`, its letters `t`). */
type Spelled = string | { t: string; box: unknown } | undefined;
/** What a key command's call sets in the echo (pdfedit.ts `refSet`): its text, `sure` false for a guess. */
type RefSet = { t: string; sure: boolean };
/** A typeset row as `satex/typeset` sends it, the parts `refFacts` reads. */
type RefRow = { path?: string; marked?: string; detail?: string; keys?: { at: number; key: string; kind: string; role?: string }[]; sites?: { at: number; line: number; col: number; path?: string }[]; origins?: { at: number; line?: number; source?: string }[] };
type RefFacts = { calls: Map<string, string>; shapes: Map<string, { g: number[]; pre: string; post: string } | false>; kinds: Map<string, string>; defs: Set<string>; labels: Map<string, string[]>; bib: Map<string, string[]>; undef: string };
type Flow<P> = { rows: { x: number; from: number; dy: number; par: boolean; out: (P & { x: number })[] }[]; freed: number[] };
declare global {
  interface Window {
    satexPdfEdit: {
      place(boxes: Box[], file: string, table: Table, tables: Table[]): Placed[];
      extent(boxes: Box[], file: string, table: Table): Box | null;
      textBlock(boxes: Box[]): { l: number; r: number; t: number; d: number } | null;
      failNote(now: Rec[], before: Rec[] | null): string | null;
      form(text: string): Form | null;
      resized(text: string, was: number, now: number, fine: boolean): string | null;
      stepped(text: string, dir: number, fine: boolean): string | null;
      room(boxes: Box[], file: string, table: Table): number | null;
      plain(text: string): boolean;
      treeNodes(text: string, at: number): [number, number][];
      editable(text: string, from: number, to: number, keys: [number, number][]): string | null;
      spans(line: string, word: string): [number, number][];
      sender<V>(send: (v: V) => Promise<boolean>): { put(v: V): void; flush(): Promise<void> };
      typed(text: string, at: number, c: string, inline?: string, smart?: boolean, fresh?: [number, number] | null): [number, number, string, number];
      erased(text: string, at: number, back: boolean, fresh?: [number, number] | null): [number, number];
      cluster(text: string, at: number, back: boolean): number;
      charStep(text: string, at: number, back: boolean): number;
      readOffset(src: string, k: number): number;
      checked(text: string, edit: [number, number, string, number?], o?: object): string | null;
      naming(text: string, at: number, fresh?: [number, number] | null): boolean;
      past(text: string, at: number, body: string, fresh: [number, number] | null | undefined): number;
      entries(texts: Record<string, string>, root: string, kind: string): [string, number, number, number][];
      shortTitle(text: string, head: number, k: number): [number, number, string, number] | null;
      bothTitles(text: string, head: number): [number, number, string] | null;
      renamed(text: string, name: string, value: string, lang?: string): [number, number, string, number] | null;
      leaders(text: string, kind: string, what: string, tocloft: boolean, chapters?: boolean): [number, number, string] | null;
      grow(f: [number, number] | null | undefined, a: number, b: number, n: number): [number, number] | null;
      key(text: string, at: number, k: string, o?: object): [number, number, string, number] | string;
      broken(text: string, at: number, shift: boolean): [number, number, string, number] | string;
      readTo(text: string, at: number): { math: string; groups: [number, string][] };
      scan(text: string, from: number, to: number, st: object, out?: { s: number; e: number; t: string }[]): { math: string; groups: [number, string][] };
      start(): object;
      mathAt(text: string, at: number, kind: string, inline?: string): [number, number, string, number];
      envSpans(text: string, at: number): [number, number][];
      listPar(text: string, at: number): [number, number] | null;
      breaksRow(text: string): boolean;
      callAround(text: string, at: number): { name: string; from: number; open: number; close: number } | null;
      styleAt(text: string, at: number): { it: boolean | null; bf: boolean | null; tt: boolean | null; size: number | null };
      leave(text: string, at: number, step: number): number | null;
      wordStep(text: string, at: number, step: number, why: (from: number, to: number) => string | null): number;
      step(text: string, at: number, dir: number, keys: [number, number][]): number;
      stops(text: string, a: number, b: number, at: number, keys: [number, number][]): number[];
      slots(text: string, a: number, b: number, keys: [number, number][]): { from: number; p: number; to: number; pair: boolean }[];
      lineSlot(text: string, at: number, dir: number, keys: [number, number][]): number;
      sideTag(text: string, at: number): string;
      bodyEnds(text: string, keys: [number, number][]): [number, number];
      moveOf(e: { key: string; ctrlKey?: boolean; altKey?: boolean; metaKey?: boolean }, mac?: boolean): { by: string; dir: number } | null;
      pasted(text: string, from: number, to: number, clip: string): [number, number, string, number];
      toggle(text: string, at: number, cmd: string): [number, number, string, number];
      escaped(c: string, has?: () => (cs: string) => boolean): string;
      displayEnd(text: string, at: number): boolean;
      displayAt(text: string, at: number): { s: number; e: number; b: number; be: number } | null;
      onRow(v: Word, r: Word): boolean;
      run(line: Word[], w: Word, back?: boolean): Word[];
      boundaries(text: string, l: number, r: number, width: (s: string) => number): number[];
      boundaryAt(xs: number[], x: number): number;
      inkSnap(x: number, ink: number[], reach: number): number;
      locate(texts: string[], row: string, a: number, b: number): [number, number, number][] | null;
      verbatim(text: string): Verb[];
      cells(text: string, at: number): { rows: [number, number][][]; r: number; c: number } | null;
      cellStep(text: string, at: number, dir: number): number | null;
      rowAfter(text: string, at: number): [number, number, string, number] | null;
      tableOp(T: any, s: any, op: TableOp): boolean;
      tabMove(on: TabOn | null, at: TabOn | null): TabOn | null;
      tabReach(b: { x: number; y: number; w: number; h: number; d: number }, x: number, y: number): boolean;
      verbatimAt(text: string, at: number): Verb | null;
      columns(boxes: Box[], file: string, table: Table, tables: Table[], words?: Word[]): (Placed & { approx?: boolean; measured?: boolean })[];
      measure(words: Word[], box: Box, n: number, aligns?: string): ([number, number] | null)[];
      tableShift(words: Word[], box: Box, cols: Placed[], aligns: string, at: Word, nw: number, centered?: boolean): { k: number; a: number; delta: number; s: number; g: number; kl: number; x: (v: number) => number; left: number; own: Word[]; col: Word[]; dx: Map<Word, number>; rows: [number, number][] } | null;
      snapWidth(text: string | null, was: number, now: number, line: number, fine: boolean, conv?: { unit: string; dec: number }): string | null;
      widthBp(text: string, line: number): number | null;
      respec(align: string, width: string | null, spec?: string, h?: string): Respec | null;
      halign(spec: string): string;
      padding(text: string, begin: number, env: string): (Spacing & { name: string }) | null;
      gap(text: string, prev: number, next: number): Spacing | null;
      HALIGN: Record<string, string>;
      wordAt(text: string, at: number): [number, string, number] | null;
      asRead(src: string): string;
      argAt(text: string, name: string, line: number): number | null;
      afterCall(text: string, at: number): number | null;
      callStart(text: string, end: number): number | null;
      apart<B extends Flat>(boxes: B[]): B[];
      relaid(row: [number, number, string][], k: number, now: string, width: (s: string) => number): [number, number, string][];
      reflow<P extends Piece>(pieces: P[], x0: number, line: Line<P>): Flow<P>;
      prose(raw: string, refs?: (cmd: string, arg: string) => RefSet, outer?: string[], sym?: (name: string) => Spelled): Prose[];
      refFacts(rows: RefRow[], textOf: (path: string) => string | null, aux: string[]): RefFacts;
      refSet(f: RefFacts, cmd: string, arg: string, labelled: (key: string) => boolean): RefSet;
      auxLabels(aux: string[]): { labels: Map<string, string[]>; bib: Map<string, string[]> };
      hunks(was: string, now: string, max?: number): [number, number, string][] | null;
      fit(pieces: Piece[], first: number, width: number, tolerance?: number, skips?: Skips, emergency?: number, cuts?: boolean): { breaks: number[]; ratios: number[] } | null;
      lines(pieces: Piece[], first: number, width: number, skips?: Skips, passes?: Passes): { breaks: number[]; ratios: number[] } | null;
      glue(before: string, space: number): { gap: number; st: number; sh: number };
      rowGlue(ws: [number, number, string][], space: number): { gap: number; st: number; sh: number }[];
      centered(box: [number, number], row: [number, number], growth: number): number;
      centeredAt(text: string, at: number): boolean;
      tokens(text: string, from: number, to: number): Tok[];
      unset(text: string, from: number, to: number): string;
      aligned(toks: string[], words: string[]): number[];
      glyphsAt(text: string, from: number, to: number, glyphs: string[]): ([number, number, boolean] | null)[];
      changed(was: string, now: string, by?: number): [number, number];
      offsetAt(text: string, p: { line: number; character: number }): number;
      units(text: string, math: (i: number) => boolean, cut?: (i: number) => boolean): (string[] & { index: number })[];
      paragraph(text: string, at: number): [number, number];
      placed(text: string, r: { at: number; text: string }): string;
      block(text: string, at: number): [number, number, number];
      nearest(words: Word[], x: number, y: number): number;
      bands(words: Word[]): Flat[];
      joined(words: Word[]): string;
    };
  }
}
(() => {
  const BP = 72 / 72.27;
  /** The columns of `table` with a width on the pages: the boxes SyncTeX records for its cells (a `p` cell is a
   * vbox as wide as the column), grouped by place and width. A column written as a length takes the group as
   * wide; one computed (`X`, `\dimexpr`) or rewritten since the build the fullest group between its neighbours. Only boxes
   * inside the table's own, none inside a nested table's. */
  function place(boxes: Box[], file: string, table: Table, tables: Table[]): Placed[] {
    const [b, e] = table.lines, inner = tables.filter((o) => o !== table && o.lines[0] >= b && o.lines[1] <= e);
    // a column's cells stand inside the table's box
    const box = extent(boxes, file, table);
    if (!box) return [];
    const within = (r: Box, o: Box) => r.y - r.h >= o.y - o.h - 1 && r.y + r.d <= o.y + o.d + 1 && r.x >= o.x - 1 && r.x + r.w <= o.x + o.w + 1;
    // a nested table's own cells: strictly narrower than its box, inside it (its box may share a line with the outer row)
    const nested = inner.map((o) => extent(boxes, file, o)).filter((o): o is Box => !!o);
    const groups = new Map<string, Placed>();
    for (const r of boxes) {
      if (r.kind !== '[' || r.file !== file || r.line < b || r.line > e || r.w <= 0 || r.w >= box.w - 1 || !within(r, box)) continue;
      if (inner.some((o) => r.line > o.lines[0] && r.line < o.lines[1]) || nested.some((o) => r.w < o.w - 0.5 && within(r, o))) continue;
      const key = `${r.page}|${Math.round(r.x * 2)}|${Math.round(r.w * 2)}`, g = groups.get(key);
      if (g) { g.n++; g.t = Math.min(g.t, r.y - r.h); g.d = Math.max(g.d, r.y + r.d); } else groups.set(key, { k: -1, page: r.page, x: r.x, w: r.w, t: r.y - r.h, d: r.y + r.d, n: 1 });
    }
    const all = [...groups.values()], best = (gs: Placed[]) => gs.sort((p, q) => q.n - p.n || p.x - q.x)[0];
    const found: (Placed | undefined)[] = table.cols.map(() => undefined);
    const pt = (c: Table['cols'][number]) => { const f = form(c.width); return f?.kind === 'len' ? self.satexLayers.length(`${f.num}${f.unit}`)?.pt : undefined; };
    // the lengths first, in order, then the computed ones between them
    let after = -Infinity;
    table.cols.forEach((c, k) => {
      const want = pt(c);
      if (want == null) return;
      const g = best(all.filter((g) => g.x > after - 0.5 && Math.abs(g.w - want * BP) < 0.6));
      if (g) { found[k] = { ...g, k }; after = g.x + g.w; }
    });
    table.cols.forEach((c, k) => {
      if (found[k] || !(c.align === 'X' || c.width)) return;
      const lo = found.slice(0, k).reduce((m, g) => g ? g.x + g.w : m, -Infinity), hi = found.slice(k + 1).find(Boolean)?.x ?? Infinity;
      const g = best(all.filter((g) => g.x > lo - 0.5 && g.x + g.w < hi + 0.5 && !found.some((f) => f && f.x === g.x && f.w === g.w)));
      if (g) found[k] = { ...g, k };
    });
    return found.filter((g): g is Placed => !!g);
  }
  /** Every column of `table` on the pages: placed ones as `place` finds them, the others (`l`, `c`, `r`, whose cells
   * SyncTeX records no box for) approximate, `approx`: the room between their placed neighbours (else the table's
   * edges) shared evenly. A lie where cells differ in width, good enough to point at and to retype a column's letter. */
  function columns(boxes: Box[], file: string, table: Table, tables: Table[], words: Word[] = []): (Placed & { approx?: boolean; measured?: boolean })[] {
    const box = extent(boxes, file, table);
    if (!box) return [];
    const got = new Map(place(boxes, file, table, tables).map((g) => [g.k, g]));
    const ink = measure(words, box, table.cols.length, table.cols.map((c) => c.align[0] ?? 'l').join(''));
    const out: (Placed & { approx?: boolean; measured?: boolean })[] = [];
    for (let k = 0; k < table.cols.length;) {
      if (got.has(k)) { out.push(got.get(k)!); k++; continue; }
      const m = ink[k];
      if (m) { out.push({ k, page: box.page, x: m[0], w: m[1] - m[0], t: box.y - box.h, d: box.y + box.d, n: 0, measured: true }); k++; continue; }
      let e = k;
      while (e < table.cols.length && !got.has(e) && !ink[e]) e++;
      const lo = got.get(k - 1), hi = got.get(e), l = lo ? lo.x + lo.w : box.x, r = hi ? hi.x : box.x + box.w, w = (r - l) / (e - k);
      for (let j = k; j < e; j++) out.push({ k: j, page: box.page, x: l + (j - k) * w, w, t: box.y - box.h, d: box.y + box.d, n: 0, approx: true });
      k = e;
    }
    return out;
  }
  /** Each column's ink on the page, left and right in bp, from the words inside `box`. TeX sets every row with the
   * columns' final widths, each the widest of its cells (tex.web § 801), so a row whose words fall into exactly `n` runs
   * (apart by more than a word space) shows where each column's cells stand: its anchor, the left edge of an `l` cell,
   * the right of an `r`, the middle of a `c` (`aligns`, one letter per column). Every row then counts: a run at a
   * column's anchor that crosses no other column's anchor nor ink is a cell of it (a short row, an empty cell), one that does
   * is a span (`\multicolumn`) and tells nothing. Null where no row tells. */
  function measure(words: Word[], box: Box, n: number, aligns = ''): ([number, number] | null)[] {
    const out: ([number, number] | null)[] = Array.from({ length: n }, () => null), rows = new Map<number, Word[]>();
    const inside = words.filter((w) => w[0] === box.page && w[1] >= box.x - 1 && w[3] <= box.x + box.w + 1 && w[4] >= box.y - box.h - 1 && w[4] <= box.y + box.d + 1);
    for (const w of inside) { const key = [...rows.keys()].find((y) => Math.abs(y - w[4]) < 2) ?? w[4]; rows.set(key, [...(rows.get(key) ?? []), w]); }
    // a word space is some 3.3bp, the gap between two cells at least 2\tabcolsep less what the cells' alignment leaves
    const GAP = 7, NEAR = 1;
    const split = (row: Word[]) => {
      const runs: [number, number][] = [];
      for (const w of [...row].sort((a, b) => a[1] - b[1])) { const last = runs.at(-1); if (last && w[1] - last[1] <= GAP) last[1] = Math.max(last[1], w[3]); else runs.push([w[1], w[3]]); }
      return runs;
    };
    const all = [...rows.values()].map(split), full = all.filter((r) => r.length === n);
    const at = (k: number, [l, r]: [number, number]) => aligns[k] === 'r' ? r : aligns[k] === 'c' ? (l + r) / 2 : l;
    const add = (k: number, [l, r]: [number, number]) => { const o = out[k]; out[k] = o ? [Math.min(o[0], l), Math.max(o[1], r)] : [l, r]; };
    for (const r of full) r.forEach((run, k) => add(k, run));
    const ink = out.slice();
    // the anchors where the full rows agree; a column whose full rows disagree keeps their ink only
    const anchor = out.map((_, k) => { const xs = full.map((r) => at(k, r[k])); return xs.length && Math.max(...xs) - Math.min(...xs) <= NEAR ? xs[0] : null; });
    for (const r of all) {
      if (r.length === n) continue;
      for (const run of r) {
        const k = anchor.findIndex((a, k) => a != null && Math.abs(at(k, run) - a) <= NEAR);
        const apart = (j: number) => j === k || ((anchor[j] == null || anchor[j]! < run[0] - NEAR || anchor[j]! > run[1] + NEAR) && (!ink[j] || ink[j]![1] < run[0] || ink[j]![0] > run[1]));
        if (k >= 0 && out.every((_, j) => apart(j))) add(k, run);
      }
    }
    return out;
  }
  /** A table laid out again with one cell's ink `nw` bp wide: the cell of word `at` in an `l`, `c` or `r` column (`aligns`,
   * a letter a column) of the table in `box`, its columns' places `cols` (columns). TeX sets a column as wide as its
   * widest cell (tex.web § 801), so the column grows or shrinks by `delta`, the columns after it move by that, the
   * column's other cells by its alignment's share (`a`: 0, ½, 1), a `centered` table by half of it back (`s`).
   * A span (`\multicolumn`: a cell's words over two columns or more) counts for no column; one wider than its columns
   * widens the last (§ 801), so a typed span is column `k`'s cell by what it needs past the columns before. A span keeps
   * its place in its columns (left, centre or right, as the page sets it): its share of what they grow by.
   * The cut `g` right of the column (in its padding, before a rule) is where the rules stretch; `x(v)` moves an edge.
   * `left`: the edited cell's new left edge, `own` its words, `col` the words drawn again (the column's other cells and
   * every span), `dx` every other word's move, `rows` the rows' bands. Null for another column type (`p`, `X`: their
   * width is not their cells') or a word outside the table. */
  function tableShift(words: Word[], box: Box, cols: Placed[], aligns: string, at: Word, nw: number, centered = false) {
    const inside = words.filter((w) => w[0] === box.page && w[1] >= box.x - 1 && w[3] <= box.x + box.w + 1 && w[4] >= box.y - box.h - 1 && w[4] <= box.y + box.d + 1);
    at = inside.find((w) => w[1] === at[1] && w[4] === at[4] && w[5] === at[5]) ?? at;
    if (!inside.includes(at) || /X/.test(aligns) || !cols.length) return null;
    const rows: Word[][] = [];
    for (const w of [...inside].sort((p, q) => p[4] - q[4])) { const r = rows.find((r) => Math.abs(r[0]![4] - w[4]) < 2); if (r) r.push(w); else rows.push([w]); }
    // a row's runs of words (a cell's), apart by more than a word space (measure's GAP); a run over two columns is a span
    const span = new Map<Word, { i: number; j: number; l: number; r: number; run: Word[] }>();
    for (const r of rows) {
      const runs: Word[][] = [];
      for (const w of [...r].sort((p, q) => p[1] - q[1])) { const last = runs.at(-1); if (last && w[1] - last.at(-1)![3] <= 7) last.push(w); else runs.push([w]); }
      for (const run of runs) {
        const l = run[0]![1], rr = Math.max(...run.map((w) => w[3])), hit = cols.filter((c) => rr > c.x + 1 && l < c.x + c.w - 1).map((c) => c.k);
        if (hit.length > 1) for (const w of run) span.set(w, { i: Math.min(...hit), j: Math.max(...hit), l, r: rr, run });
      }
    }
    const colOf = (w: Word) => { const m = (w[1] + w[3]) / 2; return [...cols].sort((p, q) => Math.max(p.x - m, m - p.x - p.w) - Math.max(q.x - m, m - q.x - q.w))[0]?.k ?? -1; };
    const sp = span.get(at), k = sp ? sp.j : colOf(at), a = ({ l: 0, c: 0.5, r: 1 } as Record<string, number>)[aligns[k] ?? ''];
    if (a == null) return null;
    const of = new Map(inside.map((w) => [w, span.has(w) ? -1 : colOf(w)])), mine = rows.find((r) => r.includes(at))!;
    const own = sp ? sp.run : mine.filter((w) => of.get(w) === k);
    const ink = rows.map((r) => r.filter((w) => of.get(w) === k && !own.includes(w))).filter((c) => c.length), place = cols.find((c) => c.k === k)!;
    const width = (c: Word[]) => Math.max(...c.map((w) => w[3])) - Math.min(...c.map((w) => w[1]));
    const all = [...ink.flat(), ...(sp ? [] : own)], L = all.length ? Math.min(...all.map((w) => w[1])) : place.x, R = all.length ? Math.max(...all.map((w) => w[3])) : place.x + place.w;
    // a span needs from column k what it is wider than the columns before it (from the span's first column's left)
    const before = sp ? L - (cols.find((c) => c.k === sp.i)?.x ?? L) : 0, need = (n: number) => sp ? n - before : n;
    const cells = Math.max(0, ...ink.map(width)), oldW = Math.max(R - L, need(sp ? sp.r - sp.l : 0)), newW = Math.max(cells, need(nw)), delta = newW - oldW;
    const s = centered ? -delta / 2 : 0;
    const next = Math.min(box.x + box.w, ...inside.filter((w) => of.get(w)! > k).map((w) => w[1])), prev = Math.max(box.x, ...inside.filter((w) => of.get(w)! < k && of.get(w)! >= 0).map((w) => w[3]));
    const g = R + Math.min(1, Math.max(0, (next - R) / 4)), kl = L - Math.min(1, Math.max(0, (L - prev) / 4)), x = (v: number) => v + s + (v > (kl + g) / 2 ? delta : 0);
    // a span's share: where it stands in its columns' room (its first's left to its last's right), of what that grows by
    const lo = (q: { i: number; l: number }) => cols.find((c) => c.k === q.i)?.x ?? q.l;
    const side = (l: number, r: number, a0: number, b0: number) => l - a0 < 1 ? 0 : b0 - r < 1 ? 1 : 0.5;
    const share = (q: { i: number; j: number; l: number; r: number }) => {
      if (q.j < k || q.i > k) return q.i > k ? delta : 0;
      const c = cols.find((c) => c.k === q.j), hi = q.j === k ? L + oldW : c ? c.x + c.w : q.r;
      return side(q.l, q.r, lo(q), hi) * delta;
    };
    const dx = new Map<Word, number>();
    for (const w of inside) if (!own.includes(w)) { const j = of.get(w)!, q = span.get(w); dx.set(w, s + (q ? share(q) : j < k ? 0 : j > k ? delta : a * delta)); }
    const bands = rows.map((r) => [Math.min(...r.map((w) => w[2])), Math.max(...r.map((w) => w[4]))] as [number, number]);
    const left = sp ? lo(sp) + s + side(sp.l, sp.r, lo(sp), lo(sp) + before + oldW) * (before + newW - nw) : L + s + a * (newW - nw);
    return { k, a, delta, s, g, kl, x, left, own, col: inside.filter((w) => !own.includes(w) && (of.get(w) === k || span.has(w))), dx, rows: bands };
  }
  /** A paragraph column's horizontal alignment and the declaration array's `>{…}` puts before each of its cells
   * (`\arraybackslash` gives `\\` back its row end): `j` justified, a plain `p`. One table, read and written. */
  const HALIGN: Record<string, string> = { j: '', l: '\\raggedright', c: '\\centering', r: '\\raggedleft' };
  const DECL = /\\(raggedright|centering|raggedleft|arraybackslash)(?![A-Za-z@])\s*/g;
  /** The `>{…}` groups a column's spec as written starts with (crates/editor/src/lsp/tabular.rs `spec_at`). */
  function preOf(spec: string): string {
    let i = 0;
    for (;;) {
      const m = /^\s*>\s*\{/.exec(spec.slice(i));
      if (!m) return spec.slice(0, i);
      let d = 1, j = i + m[0].length;
      for (; j < spec.length && d; j++) d += spec[j] === '{' ? 1 : spec[j] === '}' ? -1 : 0;
      if (d) return spec.slice(0, i);
      i = j;
    }
  }
  /** The horizontal alignment a column's `>{…}` sets: the last declaration wins, as in TeX; `j` without one. */
  function halign(spec: string): string {
    const last = [...preOf(spec).matchAll(DECL)].map((m) => m[1]).filter((n) => n !== 'arraybackslash').at(-1);
    return Object.keys(HALIGN).find((k) => HALIGN[k] === `\\${last}`) ?? 'j';
  }
  /** A column's spec rewritten: letter `align`, `width` (null: natural, an `l`, `c` or `r` as wide as its cells),
   * `spec` the column's spec as written (its other `>{…}` stay), `h` the paragraph's horizontal alignment (HALIGN;
   * default: what `l`, `c`, `r` become, else the spec's own). `array`: whether the text needs that package. Null for
   * a letter that takes no width (`X`, `S`) given one, or a paragraph none. The PDF's column layer and the table
   * widget both write through it. */
  function respec(align: string, width: string | null, spec = '', h?: string): Respec | null {
    const lcr = 'lcr'.includes(align) && !!align, rest = preOf(spec).replace(DECL, '').replace(/>\s*\{\s*\}\s*/g, '');
    if (lcr && width == null) return { body: rest + align, pre: rest, letter: align, array: rest.includes('>') };
    const letter = 'pmb'.includes(align) && align && width != null ? `${align}{${width}}` : lcr ? `p{${width}}` : align === 'X' && width == null ? 'X' : null;
    if (letter == null) return null;
    const decl = HALIGN[h ?? (lcr ? { l: 'j', c: 'c', r: 'r' }[align]! : halign(spec))] ?? '';
    const pre = (decl ? `>{${decl}\\arraybackslash}` : '') + rest;
    return { body: pre + letter, pre, letter, array: !!pre || align === 'm' || align === 'b' };
  }
  /** A table's own column padding, `\setlength` of `\tabcolsep` (`\arraycolsep` for `array`) right before its
   * `\begin` at `begin`: what it is (null: none, the document's), and the edits that set it to `v` (null: drop it).
   * The setting stays local: inside the environment the table sits in, else in a `{…}` group written around the
   * table, as a declaration inside a group is undone at its end (tex.web § 282). Null where neither exists. */
  function padding(text: string, begin: number, env: string) {
    const name = env === 'array' ? 'arraycolsep' : 'tabcolsep', head = text.slice(0, begin);
    const indent = /[ \t]*$/.exec(head)![0], set = (v: string, open: string) => `${open}\\setlength{\\${name}}{${v}}${open && '%'}\n${indent}`;
    const m = new RegExp(String.raw`(\{?)\\setlength\s*\{?\\${name}\}?\s*\{([^{}]*)\}[ \t]*%?[ \t]*\n?[ \t]*$`).exec(head);
    // the environment the table sits in, `document` none of its own
    const open: string[] = [];
    for (const x of head.matchAll(/\\(begin|end)\s*\{([^{}]*)\}/g)) if (x[1] === 'begin') open.push(x[2]); else open.pop();
    const grouped = open.length > 0 && open.at(-1) !== 'document';
    // past the table's own `\end`, nested ones of the same name skipped
    const re = new RegExp(String.raw`\\(begin|end)\s*\{${env.replace('*', '\\*')}\}`, 'g');
    re.lastIndex = begin;
    let close = -1;
    for (let d = 0, x; close < 0 && (x = re.exec(text));) if (!(d += x[1] === 'begin' ? 1 : -1)) close = x.index + x[0].length;
    // no `\end` (typed half-way) and no environment around: the group's `}` has no place, the setting would leak
    if (close < 0 && !grouped) return null;
    const wrapped = !!m?.[1] && text[close] === '}', brace = close >= 0 && (m ? wrapped : !grouped);
    return {
      name, now: m ? m[2].trim() : null,
      edits(v: string | null): Edit[] {
        if (v == null && !m) return [];
        const from = m ? m.index + (m[1] && !wrapped ? 1 : 0) : begin, own = v == null ? '' : set(v, brace ? '{' : '');
        const tail: Edit[] = !brace ? [] : v == null ? [{ from: close, to: close + 1, now: '' }] : m ? [] : [{ from: close, to: close, now: '}' }];
        return [{ from, to: begin, now: own }, ...tail];
      },
    };
  }
  /** The space of one gap between columns, written `@{\hspace{v}}` right before the next column's spec at `next`,
   * `prev` the end of the column before's (its letter and width): `@{…}` takes the place of the two paddings there
   * (array's `@`). What it is (null: the paddings), the edits that set it (null: drop it). Null where the gap holds
   * more than that one `@{\hspace}` and the column's `<{…}` (a rule, `!{…}`, another `@{…}`): its width is not one length. */
  function gap(text: string, prev: number, next: number) {
    const between = text.slice(prev, next);
    let i = 0, hs: [number, number, string] | null = null;
    while (i < between.length) {
      const rest = between.slice(i), ws = /^\s+/.exec(rest)?.[0].length, h = /^@\s*\{\s*\\hspace\*?\s*\{([^{}]*)\}\s*\}/.exec(rest);
      if (ws) { i += ws; continue; }
      if (h && !hs) { hs = [prev + i, prev + i + h[0].length, h[1].trim()]; i += h[0].length; continue; }
      if (!/^<\s*\{/.test(rest)) return null;
      let d = 0, j = rest.indexOf('{');
      for (; j < rest.length; j++) if (!(d += rest[j] === '{' ? 1 : rest[j] === '}' ? -1 : 0)) break;
      if (d) return null;
      i += j + 1;
    }
    return {
      now: hs?.[2] ?? null,
      edits(v: string | null): Edit[] {
        const put = v == null ? '' : `@{\\hspace{${v}}}`;
        return hs ? [{ from: hs[0], to: hs[1], now: put }] : v == null ? [] : [{ from: next, to: next, now: put }];
      },
    };
  }
  /** The width in bp a width as written stands for, `line` the bp of `\linewidth`; null for a form not read. */
  function widthBp(text: string, line: number): number | null {
    const f = form(text);
    if (!f) return null;
    if (f.kind === 'share') return f.num * line;
    const len = self.satexLayers.length(`${f.num}${f.unit}`);
    return len ? len.pt * BP : null;
  }
  /** The width a drag to `now` bp writes, `text` the width as written (null: a column with none yet, `was` bp wide on
   * the page) and `line` the bp of `\linewidth`. A share stays a share; near a twentieth of the line it becomes one
   * (`.25\linewidth`); else 0.5 mm steps (Shift: 0.1 mm) in cm, or mm where written so; another unit keeps its own. */
  function snapWidth(text: string | null, was: number, now: number, line: number, fine: boolean, conv?: { unit: string; dec: number }): string | null {
    const f = text ? form(text) : null;
    if (text && !f || now <= 0) return null;
    if (f?.kind === 'share') return resized(text!, was, now, fine);
    const MM = 72 / 25.4;
    if (!fine && line > 0) {
      const share = Math.round(now / line * 20) / 20;
      if (share > 0 && share <= 1 && Math.abs(share * line - now) <= 0.5 * MM) return share === 1 ? '\\linewidth' : `${String(+share.toFixed(2)).replace(/^0\./, '.')}\\linewidth`;
    }
    if (f && !/^(cm|mm)$/i.test(f.unit)) return resized(text!, was, now, fine);
    // a column given its first width: the document's unit and decimals (`conventions.lengths` where it shows none)
    if (!f && conv?.unit && conv.unit !== 'cm') { const per = ({ mm: MM, pt: 72 / 72.27, in: 72, bp: 1 } as Record<string, number>)[conv.unit]; if (per) { const st = 10 ** -Math.max(conv.dec, fine ? 1 : 0); return `${+(Math.max(st, Math.round(now / per / st) * st)).toFixed(Math.max(conv.dec, fine ? 1 : 0))}${conv.unit}`; } }
    const mm = Math.max(fine ? 0.1 : 0.5, Math.round(now / MM / (fine ? 0.1 : 0.5)) * (fine ? 0.1 : 0.5));
    return f?.unit.toLowerCase() === 'mm' ? `${+mm.toFixed(1)}mm` : `${+(mm / 10).toFixed(fine ? 2 : 3)}cm`;
  }
  /** What to say at a table after a widget wrote it and the build came back with an error (`now`: its records, `before`:
   * the build's before the change, null when none was shown): the change broke it, or the error predates it (the same
   * message there). null without an error. */
  function failNote(now: Rec[], before: Rec[] | null) {
    const e = now.find((r) => r.severity === 'error');
    if (!e) return null;
    const what = `${String(e.message).replace(/\.$/, '')}${e.line ? ` at line ${e.line}` : ''}`;
    const old = before?.some((r) => r.severity === 'error' && r.message === e.message);
    return old ? `The build failed before this change too: ${what}` : `The build after this change failed: ${what}`;
  }
  /** The box of the whole table: the widest SyncTeX records on its `\end` line. */
  const extents = new WeakMap<Box[], Map<string, Box | null>>();
  const extent = (boxes: Box[], file: string, table: Table) => {
    // once a build and table: the pointer asks for every table at every move
    const memo = extents.get(boxes) ?? extents.set(boxes, new Map()).get(boxes)!, key = `${file}:${table.lines[1]}`;
    if (!memo.has(key)) memo.set(key, boxes.filter((r) => r.file === file && r.line === table.lines[1] && '[('.includes(r.kind) && r.w > 0 && r.h + r.d > 0).sort((p, q) => q.w - p.w)[0] ?? null);
    return memo.get(key)!;
  };
  /** The text area of a page from its SyncTeX records `boxes`. `\@outputpage` ships a box as wide as the text that holds
   * the header's and the body's: these say it exactly, also where every line is an item's or a quote's. A page built
   * otherwise: the most common left edge and width of its lines, from the first to the last. */
  function textBlock(boxes: Box[]): { l: number; r: number; t: number; d: number } | null {
    const near = (a: number, b: number) => Math.abs(a - b) < 0.5, set = boxes.filter((b) => b.kind === '[');
    for (let i = 0; i + 2 < set.length; i++) {
      const page = set[i]!, head = set[i + 1]!, top = page.y - page.h;
      if (!(head.w > 0) || head.h > page.h / 4 || !near(head.x, page.x) || head.w > page.w + 0.5 || head.y - head.h < top - 0.5) continue;
      const body = set.slice(i + 2).find((b) => near(b.x, page.x) && b.h > page.h / 2 && b.y - b.h >= head.y - 0.5 && b.y <= page.y + page.d + 0.5);
      if (body) return { l: page.x, r: page.x + head.w, t: body.y - body.h, d: body.y };
    }
    const mode = (xs: number[]) => { const n = new Map<number, number>(); for (const x of xs) n.set(x, (n.get(x) ?? 0) + 1); return [...n].sort((a, b) => b[1] - a[1])[0]?.[0]; };
    const lines = boxes.filter((b) => b.kind === '(' && b.w > 0), l = mode(lines.map((b) => Math.round(b.x)));
    const w = mode(lines.filter((b) => Math.round(b.x) === l).map((b) => Math.round(b.w)));
    return l === undefined || !w ? null : { l, r: l + w, t: Math.min(...lines.map((b) => b.y - b.h)), d: Math.max(...lines.map((b) => b.y + b.d)) };
  }
  /** A width a drag may rewrite: `3.26cm`, `0.3\linewidth`, `\linewidth`; null for anything else (`\dimexpr`…). */
  function form(text: string): Form | null {
    const len = /^\s*(\d*\.?\d+)\s*(pt|pc|in|bp|cm|mm|dd|cc|em|ex)\s*$/i.exec(text ?? '');
    if (len) return { kind: 'len', num: +len[1], unit: len[2] };
    const share = /^\s*(\d*\.?\d+)?\s*\\(linewidth|textwidth|columnwidth|hsize)\s*$/.exec(text ?? '');
    return share ? { kind: 'share', num: share[1] ? +share[1] : 1, name: share[2], lead: !share[1] || !share[1].startsWith('.') } : null;
  }
  /** The steps a drag snaps to, per unit (`fine`: Shift held). */
  const STEP: Record<string, [number, number]> = { cm: [0.1, 0.01], mm: [1, 0.1], in: [0.05, 0.01], pt: [1, 0.1], bp: [1, 0.1], pc: [0.5, 0.1], dd: [1, 0.1], cc: [0.1, 0.01], em: [0.5, 0.1], ex: [0.5, 0.1], share: [0.01, 0.001] };
  /** The width `text` (`was` bp wide on the page) rewritten as `now` bp in its own form and unit, snapped; null when it has no form to keep. */
  function resized(text: string, was: number, now: number, fine: boolean): string | null {
    const f = form(text);
    if (!f || was <= 0 || now <= 0) return null;
    const [coarse, small] = STEP[f.kind === 'len' ? f.unit.toLowerCase() : 'share'], step = fine ? small : coarse;
    // what one of its units is on this page: measured, so `em` and `\linewidth` need no font or register
    const v = Math.max(step, Math.round(f.num * now / was / step) * step), digits = Math.max(0, -Math.floor(Math.log10(step) + 1e-9));
    const num = String(+v.toFixed(digits));
    return f.kind === 'len' ? `${num}${f.unit}` : `${f.lead || num.startsWith('1') ? num : num.replace(/^0\./, '.')}\\${f.name}`;
  }
  /** The width `text` one snap step wider (`dir` 1) or narrower (-1), never below one step: a key on a handle. */
  function stepped(text: string, dir: number, fine: boolean): string | null {
    const f = form(text);
    if (!f) return null;
    const step = STEP[f.kind === 'len' ? f.unit.toLowerCase() : 'share'][fine ? 1 : 0];
    return resized(text, f.num, Math.max(f.num + dir * step, step), fine);
  }
  /** The width a table may take, in bp: the line its box sits on (a minipage's, a list item's), else null. */
  function room(boxes: Box[], file: string, table: Table): number | null {
    const t = extent(boxes, file, table);
    const line = t && boxes.filter((r) => r.kind === '(' && r.page === t.page && r.w > t.w + 0.5 && r.x <= t.x + 0.5 && r.x + r.w >= t.x + t.w - 0.5
      && r.y - r.h <= t.y - t.h + 0.5 && r.y + r.d >= t.y + t.d - 0.5).sort((p, q) => p.w - q.w)[0];
    return line ? line.w : null;
  }
  /** Whether typed text is plain: no character TeX reads as markup. */
  const plain = (text: string) => !/[\\{}$&#^_~%\r\n]/.test(text);
  /** The settings of the current root's run; a name in their lists stands for its starred form too. */
  const settings = () => self.satexRun?.()?.config ?? self.satexConfig;
  const listed = (list: string[] | undefined, env: string) =>
    !!list && (list.includes(env) || list.includes(env.replace(/\*$/, '')));
  const mathEnv = (env: string) => listed(settings().math_environments, env);
  self.satexEnv = {
    math: mathEnv,
    display: (env) => env !== 'math' && mathEnv(env),
    verbatim: (env) => listed(settings().verbatim, env) || listed(self.satexRun?.()?.verbatim?.envs, env),
    lines: (env) => listed(self.satexRun?.()?.verbatim?.lines, env),
  };
  /** The verbatim bodies of `text`, in order: environments (`\begin{lstlisting}[…]`, `\begin{minted}{lang}`) and inline
   * (site.ts `satexVerb`). Comments are skipped. Once per text. */
  let verbs: { of: string; run: SatexRun | undefined; spans: Verb[] } = { of: '', run: undefined, spans: [] };
  function verbatim(text: string): Verb[] {
    const run = self.satexRun?.();
    if (verbs.of === text && verbs.run === run) return verbs.spans;
    const learned = run?.verbatim, own = (learned?.commands ?? []).map((c) => c.replace(/[^A-Za-z@]/g, '')).filter(Boolean);
    // such a command's `|…|`, after its options: a `{…}` may be an argument TeX reads
    const called = own.length ? `|\\\\(?:${own.join('|')})(?![A-Za-z@*])\\*?(?:\\s*\\[[^\\]\\n]*\\])?([^\\sA-Za-z0-9{}[\\]\\\\%])[^\\n]*?\\6` : '';
    const spans: Verb[] = [], re = new RegExp(`${self.satexVerb.rule.source}|\\\\begin\\s*\\{([^}]*)\\}${called}|\\\\[^A-Za-z]|%`, 'g');
    re.lastIndex = 0;
    for (let m: RegExpExecArray | null; (m = re.exec(text));) {
      if (m[0] === '%') { const nl = text.indexOf('\n', m.index); re.lastIndex = nl < 0 ? text.length : nl; continue; }
      if (m[1]) { const { from, to, close } = self.satexVerb.body(m); spans.push({ from: m.index + from, to: m.index + to, block: false, close }); continue; }
      if (m[6]) { spans.push({ from: m.index + m[0].lastIndexOf(m[6], m[0].length - 2) + 1, to: re.lastIndex - 1, block: false, close: m[6] }); continue; }
      const env = m[5];
      if (!env || !self.satexEnv.verbatim(env)) continue;
      // its options and minted's language
      const args = /^(\s*\[[^\]\n]*\])?(\s*\{[^}\n]*\})?/.exec(text.slice(re.lastIndex))!;
      const from = re.lastIndex + (env.startsWith('minted') ? args[0].length : (args[1]?.length ?? 0));
      const end = text.indexOf(`\\end{${env}}`, from), to = end < 0 ? text.length : end;
      spans.push({ from, to, block: true, close: `\\end{${env}}` });
      re.lastIndex = to;
    }
    verbs = { of: text, run, spans };
    return spans;
  }
  /** The verbatim body `at` stands in (its ends included), null outside one. */
  const verbatimAt = (text: string, at: number) => verbatim(text).find((v) => v.from <= at && at <= v.to) ?? null;
  /** What follows a row's `\\`: its star and its `[…]` space, each after optional spaces, as `\@ifstar` and
   * `\@ifnextchar` skip them (latex.ltx `\@tabularcr`). */
  const ROWEND = /^(\s*\*)?(\s*\[[^\]]*\])?/;
  const GRAPHEMES = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
  /** The table `at` stands in: its rows of cells, each cell's text `[from, to]` without the spaces and rules around
   * it, and the row and cell of `at`. Cells part at `&`, rows at `\\`, both at the body's own level (a `{…}`
   * holds its own). Null outside a tabular, array, tabularx, longtable or tabulary body. */
  function cells(text: string, at: number) {
    const re = /\\begin\s*\{(tabular\*?|tabularx|tabulary|longtable|array)\}/g;
    let body: [number, number] | null = null;
    for (let m: RegExpExecArray | null; (m = re.exec(text)) && m.index < at;) {
      // the width (tabular*, tabularx) and the column spec: braced groups after the name, an optional position between
      let i = re.lastIndex;
      const group = () => { let d = 0, j = i; for (; j < text.length; j++) { if (text[j] === '{') d++; else if (text[j] === '}' && --d === 0) return j + 1; else if (d === 0 && !/\s/.test(text[j]!)) return i; } return i; };
      if (/\*|x|y/.test(m[1]!.slice(-1)) && m[1] !== 'array') i = group();
      const pos = /^\s*\[[^\]]*\]/.exec(text.slice(i)); if (pos) i += pos[0].length;
      i = group();
      // the matching `\end`: a nested table of the same name holds its own
      const ends = new RegExp(String.raw`\\(begin|end)\s*\{${m[1]!.replace('*', '\\*')}\}`, 'g');
      ends.lastIndex = i;
      let end = -1;
      for (let d = 1, x; end < 0 && (x = ends.exec(text));) if (!(d += x[1] === 'begin' ? 1 : -1)) end = x.index;
      if (end >= at && i <= at) body = [i, end];
    }
    if (!body) return null;
    const rows: [number, number][][] = [[]], raw: [number, number, number, number][] = [];
    const RULE = /^(\s|\\(hline|toprule|midrule|bottomrule|cline\s*\{[^}]*\}|cmidrule\s*(\([^)]*\))?\s*\{[^}]*\}|addlinespace|endhead|endfirsthead|endfoot|endlastfoot)(?![A-Za-z])|%[^\n]*\n)+/;
    let from = body[0], depth = 0;
    const put = (to: number) => {
      const lead = RULE.exec(text.slice(from, to))?.[0].length ?? 0, a = Math.min(to, from + lead), b = a + text.slice(a, to).trimEnd().length;
      raw.push([from, to, rows.length - 1, rows.at(-1)!.length]);
      rows.at(-1)!.push([a, b]);
    };
    for (let i = body[0]; i < body[1]; i++) {
      const c = text[i];
      if (c === '%') { while (i < body[1] && text[i] !== '\n') i++; continue; }
      if (c === '\\') {
        // a nested environment holds its own `&` and `\\`, as a group does
        const env = /^\\(begin|end)\s*\{/.exec(text.slice(i, i + 8));
        if (env) depth += env[1] === 'begin' ? 1 : -1;
        if (depth === 0 && text[i + 1] === '\\') { put(i); rows.push([]); i++; i += ROWEND.exec(text.slice(i + 1))![0].length; from = i + 1; } else i++;
        continue;
      }
      if (c === '{') depth++; else if (c === '}') depth--;
      else if (c === '&' && depth === 0) { put(i); from = i + 1; }
    }
    put(body[1]);
    // a last row of rules alone is no row
    const last = rows.at(-1)!;
    if (rows.length > 1 && last.length === 1 && last[0]![0] === last[0]![1]) { rows.pop(); raw.pop(); }
    const hit = raw.find(([a, b]) => a <= at && at <= b) ?? raw.at(-1)!, [, , r, c] = hit;
    return { rows, r, c };
  }
  /** Tab (`dir` 1) and Shift+Tab (-1) in a table: the end of the next or previous cell's text, row over row; null past either end. */
  function cellStep(text: string, at: number, dir: number): number | null {
    const t = cells(text, at);
    if (!t) return null;
    const flat = t.rows.flat(), k = flat.indexOf(t.rows[t.r]![t.c]!) + dir;
    return flat[k] ? flat[k]![1] : null;
  }
  /** Enter in a table: a new row after the caret's, as many cells as it has, the caret in its first. */
  function rowAfter(text: string, at: number): [number, number, string, number] | null {
    const t = cells(text, at);
    if (!t) return null;
    const row = t.rows[t.r]!, end = row.at(-1)![1], amp = ' &'.repeat(row.length - 1);
    // the row's own `\\`, if it has one: the new row goes on the line after it
    const sep = /^\s*\\\\/.exec(text.slice(end)), at2 = sep && end + sep[0].length + ROWEND.exec(text.slice(end + sep[0].length))![0].length;
    if (at2) return [at2, at2, `\n${amp} \\\\`, 1];
    return [end, end, ` \\\\\n${amp}`, 4];
  }
  /** Rows `a` and `a + 1` swapped (their cells already): a rule goes with the row above it (`row \\\\ \\hline`), as its
   * row end (`\\\\[2pt]`) does; the rules over the first row and under the last stay at the table's edges, as do those
   * at a longtable's section end (`\\hline \\endhead`). */
  function rulesSwap(T: any, s: any, a: number) {
    const A = s.rows[a], B = s.rows[a + 1], C = s.rows[a + 2];
    const part = (r: any, own: boolean) => r.before.filter((x: string) => T.isOwn(x) === own);
    if (C && ![B, C].some((r) => T.between(r).some(T.isMark))) [B.before, C.before] = [[...part(C, false), ...part(B, true)], [...part(B, false), ...part(C, true)]];
    if (A.end && B.end) [A.end, B.end] = [B.end, A.end];
    return true;
  }
  /** Columns `a` and `a + 1` swapped (their cells and specs already): an inner rule (`|`, `@{…}`) goes with the column
   * left of it, the table's outer edges stay. */
  function sepsSwap(s: any, a: number) {
    if (a + 2 < s.cols.length) [s.seps[a + 1], s.seps[a + 2]] = [s.seps[a + 2], s.seps[a + 1]];
    return true;
  }
  /** Whether page point (x, y) is within the reach of the table whose extent is `b`: its label row above, the gutter
   * left of it (the rows' controls, 62 pt) and the band under it (the columns', 30 pt). The pointer in reach keeps the
   * controls drawn: the hover that draws them and the one that shows them use this one test. */
  function tabReach(b: { x: number; y: number; w: number; h: number; d: number }, x: number, y: number): boolean {
    return x >= b.x - 62 && x <= b.x + b.w + 10 && y >= b.y - b.h - 14 && y <= b.y + b.d + 30;
  }
  /** The controls to show while the pointer moves at `at` and `on` shows: the table's own stay whatever the pointer is
   * at now, as it may be on its way to one (a × stands off the cells: diagonal paths leave the row and column they
   * started in); another table's start with none, until the pointer rests (the caller shows `at` then). */
  function tabMove(on: TabOn | null, at: TabOn | null): TabOn | null {
    return at && (on?.t === at.t ? on : { t: at.t, col: null, row: null, cgap: null, rgap: null });
  }
  /** One structural edit of a table on the dialog's model `T` (dialogs.ts `table`), state `s` changed in place: a row or
   * column inserted before `at`, the one at `at` deleted, or moved to `to` one step at a time. A new column takes its
   * neighbour's kind (`X` beside `X`). False, `s` untouched, when refused: the last row or column, a move across a
   * `\multicolumn` or `\multirow`. Pure: the server's table printer writes `s` back as one edit. */
  function tableOp(T: any, s: any, op: TableOp): boolean {
    const row = op.what === 'row', n = row ? s.rows.length : s.cols.length;
    if (!Number.isInteger(op.at) || op.at < 0 || op.at > n || (op.act !== 'insert' && op.at === n)) return false;
    if (op.act === 'insert') {
      if (row) T.insertRow(s, op.at);
      else {
        const like = s.cols[op.at > 0 ? op.at - 1 : 0];
        T.insertCol(s, op.at);
        if (like) Object.assign(s.cols[op.at], { align: like.align, arg: like.arg });
      }
      return true;
    }
    if (op.act === 'delete') {
      if (row) return T.deleteRows(s, op.at, op.at);
      return T.deleteCols(s, op.at, op.at);
    }
    const to = op.to ?? -1, d = Math.sign(to - op.at);
    if (to < 0 || to >= n || !d) return false;
    const was = JSON.stringify(s), back = () => { Object.assign(s, JSON.parse(was)); return false; };
    for (let k = op.at; k !== to; k += d) if (row ? !T.moveRow(s, k, d) || !rulesSwap(T, s, Math.min(k, k + d)) : !T.moveCol(s, k, d) || !sepsSwap(s, Math.min(k, k + d))) return back();
    return true;
  }
  /** A structural token of the source: `{`, `}`, a command's option `[` and `]`, `$`, `$$`, `&`, `#`, `_`, `^`, `par` (a blank line), `%` (a comment),
   * `verb` (a verbatim body), `\begin{env}`/`\end{env}` with its name, or a control sequence as written (`\emph`, `\%`). */
  type Mark = { s: number; e: number; t: string };
  /** Where a scan stands: the open math (its opener or environment, '' outside), the open groups (the `{`'s offset
   * and the command before it), the command whose `[…]` option is open, the command just read, the last token. */
  type Scan = { math: string; groups: [number, string][]; opt: string | null; optAt: number; cmd: string; last: Mark | null };
  const start = (): Scan => ({ math: '', groups: [], opt: null, optAt: 0, cmd: '', last: null });
  const copy = (s: Scan): Scan => ({ ...s, groups: [...s.groups] });
  /** Reads `text` from `from` to `to` the way TeX tokenizes it, from state `st` (changed in place, returned); the
   * tokens go to `out`. A token begun before `to` is read whole. */
  function scan(text: string, from: number, to: number, st: Scan, out?: Mark[]): Scan {
    const skip = verbatim(text);
    const put = (s: number, e: number, t: string) => { st.last = { s, e, t }; out?.push(st.last); };
    let k = 0;
    for (let i = from; i < to; i++) {
      while (skip[k] && skip[k]!.to < i) k++;
      const v = skip[k];
      if (v && v.from <= i) { put(v.from, v.to, 'verb'); i = v.to - 1; k++; st.cmd = ''; continue; }
      const c = text[i]!;
      if (c === '%') { const nl = text.indexOf('\n', i), e = nl < 0 ? text.length : nl; put(i, e, '%'); i = e - 1; continue; }
      if (c === '\\') {
        const m = /^\\(?:([A-Za-z@]+)|([\s\S]))?/.exec(text.slice(i, i + 64))!;
        let e = i + m[0].length, t = m[0];
        if (m[1] === 'begin' || m[1] === 'end') {
          const env = /^\s*\{([^{}\n]*)\}/.exec(text.slice(e, e + 80));
          if (env) {
            e += env[0].length;
            t = `\\${m[1]}{${env[1]}}`;
            const opens = m[1] === 'begin';
            if (mathEnv(env[1]!) && (opens ? !st.math : st.math === env[1])) st.math = opens ? env[1]! : '';
          }
        } else if ((m[2] === '(' || m[2] === '[') && !st.math) st.math = t;
        else if ((m[2] === ')' || m[2] === ']') && st.math === `\\${m[2] === ')' ? '(' : '['}`) st.math = '';
        put(i, e, t);
        // a forest's `[` opens its tree, no option: the node text is text
        st.cmd = t === '\\begin{forest}' ? '' : m[1] ?? '';
        i = e - 1;
        continue;
      }
      if (c === '$') {
        // `$$` opens display math where no math is open, closes it in display math; inline math ends at one `$`
        const two = text[i + 1] === '$' && (st.math === '$$' || !st.math), t = two ? '$$' : '$';
        if (!st.math) st.math = t; else if (st.math === t) st.math = '';
        put(i, i + t.length, t); i += t.length - 1; st.cmd = '';
        continue;
      }
      if (c === '\n') { const p = /^\n[ \t]*\n(?:[ \t]*\n)*/.exec(text.slice(i, i + 256)); if (p) { put(i, i + p[0].length, 'par'); i += p[0].length - 1; st.cmd = ''; } continue; }
      if (/\s/.test(c) || c === '*' && st.cmd) continue;
      if (c === '{') { put(i, i + 1, c); st.groups.push([i, st.cmd]); }
      else if (c === '}') { put(i, i + 1, c); st.groups.pop(); }
      else if (/[&#_^]/.test(c)) put(i, i + 1, c);
      else if (c === '[' && st.cmd && st.opt == null) { put(i, i + 1, c); st.opt = st.cmd; st.optAt = st.groups.length; st.cmd = ''; continue; }
      else if (c === ']' && st.opt != null && st.groups.length === st.optAt) { put(i, i + 1, c); st.cmd = st.opt; st.opt = null; continue; }
      st.cmd = '';
    }
    return st;
  }
  /** `scan` from the text's start to `at`. A key asks it many times, each near the caret: where the reading stood is kept
   * every few thousand characters, and what stands before an edit stays. */
  const HEAD_STEP = 4096, LOOK_AHEAD = 512; // the latter past what any token looks at after its end
  let heads: { of: string; skip: Verb[]; at: [number, Scan][] } = { of: '', skip: [], at: [] };
  function readTo(text: string, at: number): Scan {
    if (heads.of !== text) {
      const { of, skip: was } = heads, skip = verbatim(text);
      // up to the first verbatim body that is not the same: one closed or opened later changes what it begins at
      const k = skip.findIndex((v, i) => v.from !== was[i]?.from || v.to !== was[i]?.to), d = k < 0 ? skip.length : k;
      const same = Math.min(skip[d]?.from ?? Infinity, was[d]?.from ?? Infinity);
      let read = 0;
      const n = heads.at.findIndex(([i]) => { const from = read; read = i + LOOK_AHEAD; return i > same || of.slice(from, read) !== text.slice(from, read); });
      heads = { of: text, skip, at: n < 0 ? heads.at : heads.at.slice(0, n) };
    }
    let [i, st] = heads.at.findLast(([p]) => p <= at) ?? [0, start()];
    while (i + HEAD_STEP < at) {
      st = scan(text, i, i + HEAD_STEP, copy(st));
      i = Math.max(i + HEAD_STEP, st.last?.e ?? 0);
      if (i <= at) heads.at.push([i, st]);
    }
    // a token over the end of the last step ends past `at`: read whole, as `scan` does
    return i < at ? scan(text, i, at, copy(st)) : copy(st);
  }
  /** Commands whose argument may hold paragraphs (LaTeX reads it `\long`: \@footnotetext, \@xmpar): Enter there
   * starts a paragraph inside the argument. */
  const LONG = /^(footnote|footnotetext|marginpar)$/;
  /** Groups whose text is a name, not output: keys, files, packages, environments' arguments. */
  const KEYS = /^(label|ref|eqref|pageref|autoref|[cC]ref|nameref|cite\w*|nocite|input|include|includegraphics|usepackage|documentclass|bibliography(style)?|url)$/;
  /** Why `text`'s characters `from..to` may not be edited as plain text, null when they may. The file is read up to
   * them: math (`$`, `$$`, `\(`, `\[`, a math environment), a command's name or option, an environment's name, a
   * comment, a key (`keys`: the run's label, reference and citation spans; else a `\label`, `\ref`, `\cite`… argument).
   * `read`: the scan up to `from`, where the caller has it. */
  function editable(text: string, from: number, to: number, keys: [number, number][], read?: Scan): string | null {
    if (from < 0 || to > text.length || from > to) return 'it is outside the text';
    // verbatim: every character is text; an inline body holds one line and not its closer
    const v = verbatimAt(text, from);
    if (v && to <= v.to) return v.block || !/[\n]/.test(text.slice(from, to)) && !text.slice(from, to).includes(v.close) ? null : 'it ends the verbatim text';
    // (an accented letter written with its command is a letter)
    if (!plain(composed(text.slice(from, to))[0])) return 'the text there holds markup';
    if (keys.some(([a, b]) => a < to && from < b || a === from && b === to)) return 'it is a key (a label, a reference, a citation)';
    const st = read ?? readTo(text, from), l = st.last;
    if (l && l.s < from && (l.t === '%' ? l.e >= from : l.e > from)) return l.t === '%' ? 'it is a comment' : /^\\(begin|end)\{/.test(l.t) ? "it is an environment's name" : "it is a command's name";
    if (st.math) return 'it is math';
    const g = st.groups.at(-1)?.[1] ?? '';
    if (/^(begin|end)$/.test(g)) return "it is an environment's argument";
    if (KEYS.test(g)) return 'it is a key (a label, a reference, a citation)';
    if (st.opt != null && (KEYS.test(st.opt) || /^(begin|end)$/.test(st.opt))) return "it is a command's option";
    return null;
  }
  /** What a `{` at `at` follows, with only spaces between: a command, a `]`, `}`, `_` or `^` (it is an argument),
   * as `[offset, what]`; null where it opens a plain group. */
  function argOf(text: string, at: number): [number, string] | null {
    const m = /(?:\\[A-Za-z@]+\*?|\\[^A-Za-z@]|[\]}_^])[ \t]*(?:\n[ \t]*)?$/.exec(text.slice(Math.max(0, at - 64), at));
    return m ? [at - m[0].length, m[0].trimEnd()] : null;
  }
  /** Whether the tokens `ms`, in order, open and close as many groups, formulas and environments as they close. */
  function balanced(ms: Mark[]): boolean {
    let br = 0, dl = 0, dd = 0, p = 0, q = 0, o = 0;
    const env: string[] = [];
    for (const m of ms) {
      const t = m.t;
      if (t === '{') br++; else if (t === '}' && --br < 0) return false;
      else if (t === '[') o++; else if (t === ']' && --o < 0) return false;
      else if (t === '$') dl ^= 1; else if (t === '$$') dd ^= 1;
      else if (t === '\\(') p++; else if (t === '\\)' && --p < 0) return false;
      else if (t === '\\[') q++; else if (t === '\\]' && --q < 0) return false;
      else if (t.startsWith('\\begin{')) env.push(t.slice(7));
      else if (t.startsWith('\\end{') && env.pop() !== t.slice(5)) return false;
    }
    return !br && !dl && !dd && !p && !q && !o && !env.length;
  }
  /** What a caret edit may know: the text typed since the caret was put (`fresh`, `[from, to)`: commands typed there
   * may still change), the run's key spans, whether it adds a table row (`row`), is a snippet (`free`) or pasted LaTeX (`source`), the command
   * a format toggle takes off with its braces (`drop`: `\\textbf` of Ctrl+B on bold text), whether it replaces the whole
   * body (`all`: what stands in it goes, commands too). */
  type Opts = { fresh?: [number, number] | null; keys?: [number, number][]; row?: boolean; free?: boolean; source?: boolean; inline?: string; smart?: boolean; drop?: string; all?: boolean };
  /** Why edit `[from, to, body]` of `text` would change its structure, null when it keeps it. Kept: every brace,
   * command name, environment, math delimiter, comment and verbatim body around it, each argument with its command;
   * what it removes or adds is balanced, removes only escapes and text, adds no comment, no table cell outside a row
   * edit, no script outside math, no paragraph inside an argument. Commands typed since the caret was put (`o.fresh`)
   * may change. The one gate of every caret edit: the drawn text and the written one pass it alike. */
  function checked(text: string, edit: [number, number, string, number?], o: Opts = {}): string | null {
    const [a, b, body] = edit, n = body.length, d = n - (b - a), f = o.fresh ?? null;
    if (a === b && !n) return null;
    if (a < 0 || b > text.length || a > b) return 'it is outside the text';
    const now = text.slice(0, a) + body + text.slice(b);
    const v = verbatimAt(text, a);
    if (v) {
      const ok = b <= v.to && verbatim(now).length === verbatim(text).length && verbatimAt(now, a)?.to === v.to + d && (v.block || !/\n/.test(body));
      return ok ? null : 'it ends the verbatim text';
    }
    if (!o.all && o.keys?.some(([p, q]) => p < b && a < q || p < a && a < q)) return 'it is a key (a label, a reference, a citation)';
    // the lines around the edit, blank lines beside it too (a blank line, a comment's end may join it)
    let p0 = a, q0 = b;
    while (p0 > 0 && /\s/.test(text[p0 - 1]!)) p0--;
    while (q0 < text.length && /\s/.test(text[q0]!)) q0++;
    const L = text.lastIndexOf('\n', p0 - 1) + 1, nl = text.indexOf('\n', q0), R = nl < 0 ? text.length : nl;
    const head = readTo(text, L), ctx = scan(text, L, a, copy(head)), l = ctx.last;
    if (l && l.t === '%' && l.s < a && l.e >= a) return 'it is a comment';
    const g = ctx.groups.at(-1)?.[1] ?? '', gAt = ctx.groups.at(-1)?.[0] ?? -1;
    // a name being typed (its group's `{` typed since the caret was put) takes a name's characters: an environment's
    // letters (Enter completes the pair, broken), a key's (`\\ref{sec:a}`, `\\cite{a,b}`)
    const fresh = !!f && f[0] <= gAt && gAt < f[1];
    const naming = fresh && (g === 'begin' ? /^[A-Za-z*@]*$/.test(body) : KEYS.test(g) && /^[^{}\\%#\n]*$/.test(body));
    if (!naming && (KEYS.test(g) || /^(begin|end)$/.test(g))) return g === 'begin' || g === 'end' ? "it is an environment's argument" : 'it is a key (a label, a reference, a citation)';
    if (ctx.opt != null && (KEYS.test(ctx.opt) || /^(begin|end)$/.test(ctx.opt))) return "it is a command's option";
    const m1: Mark[] = [], m2: Mark[] = [];
    scan(text, L, R, copy(head), m1);
    scan(now, L, R + d, copy(head), m2);
    // a token of the text before the edit, where it stands after it; -1 where the edit cuts it
    const moved = (m: Mark) => m.e <= a ? m.s : m.s >= b ? m.s + d : -1, id = (s: number, m: Mark) => `${s}:${m.e - m.s}:${m.t}`;
    const was = new Set(m1.map((m) => id(moved(m), m))), is = new Set(m2.map((m) => id(m.s, m)));
    const gone = m1.filter((m) => moved(m) < 0 || !is.has(id(moved(m), m))), added = m2.filter((m) => !was.has(id(m.s, m)));
    const fr = (p: number) => !!f && f[0] <= p && p < f[1];
    // each character of a token removed (added) is one the edit removes (adds) or one typed since the caret was put
    const ownWas = (m: Mark) => { for (let p = m.s; p < m.e; p++) if (!(a <= p && p < b) && !fr(p)) return false; return true; };
    const ownNow = (m: Mark) => { for (let p = m.s; p < m.e; p++) if (!(a <= p && p < a + n) && !fr(p < a ? p : p - d)) return false; return true; };
    const freshWas = (m: Mark) => !!f && f[0] <= m.s && m.e <= f[1];
    // typed or not, what goes is balanced: a `\)` typed before goes only with its `\(`
    // an environment being typed (its `\\begin{…` all typed since the caret was put) counts once Enter writes its pair
    const typing = (m: Mark, own: (m: Mark) => boolean) => m.t.startsWith('\\begin{') && own(m);
    if (!balanced(gone) && !balanced(gone.filter((m) => !typing(m, freshWas)))) return 'it would unbalance the braces or the math around it';
    if (!balanced(added) && !balanced(added.filter((m) => !typing(m, ownNow)))) return 'it would unbalance the braces or the math';
    // a call whose arguments are all empty holds nothing: its command may go with it
    const dropped = body === '' ? /^\\(?!(?:begin|end)(?![A-Za-z@]))[A-Za-z@]+(?=\*?(?:\[[^[\]{}]*\])?(?:\{\})+$)/.exec(text.slice(a, b))?.[0] : undefined;
    // (a character written as a command goes whole, as the character it shows)
    const written = (s: number) => { for (let i = s; i >= Math.max(a, s - WRITTEN_MAX); i--) { const e = writtenEnd(text, i); if (e > s && e <= b) return true; } return false; };
    for (const m of gone) {
      if (m.t === 'par' || freshWas(m)) continue;
      if (o.all && ownWas(m)) continue;
      if (!ownWas(m)) return m.t[0] === '\\' ? `it would change the command ${m.t}` : 'it would change the markup around it';
      // a formula's delimiters go only in pairs (balanced above): a whole formula may go
      if (m.t[0] === '\\' && m.t !== o.drop && m.t !== dropped && !written(m.s) && !/^\\[()[\]]$/.test(m.t)) return `it would delete the command ${m.t}`;
      if (/^(%|verb|&|#)$/.test(m.t)) return 'it would delete markup';
      // an argument's braces go only with their command
      const arg = m.t === '{' ? argOf(text, m.s) : null;
      if (arg && !(a <= arg[0] && arg[0] < b) && !fr(arg[0])) return `it would delete an argument of ${arg[1]}`;
    }
    for (const m of added) {
      // a blank line joined to the line break beside it (Enter at a line's end) is a new one, its spaces no markup
      const short = ctx.groups.findLast(([, n]) => !LONG.test(n));
      if (m.t === 'par' && !o.free && (short || ctx.math)) return ctx.math ? 'a paragraph cannot end in math' : `a paragraph cannot end inside ${short![1] ? `\\${short![1]}{…}` : 'a group'}: Shift+Enter breaks the line`;
      if (m.t === 'par') continue;
      if (!ownNow(m)) return m.t[0] === '\\' ? `it would change a command's name (${m.t})` : 'it would change the markup around it';
      if (m.t === '%' && !(o.source && m.e < a + n)) return 'it would start a comment';
      if (m.t === 'verb' && !o.source) return 'it would start verbatim text';
      if ((m.t === '&' || m.t === '\\\\' && cells(now, m.s)) && !o.row && !o.free && !o.source) return 'it would add a table cell or row: Tab and Enter do';
      if (m.t === '#' && !o.free && !o.source) return 'a # is a macro parameter';
      if ((m.t === '_' || m.t === '^') && !ctx.math && !o.free && !o.source) return 'a script belongs in math';
      if (ctx.math && /^(\\[([]|\$\$?)$/.test(m.t)) return 'math cannot open inside math';
    }
    // a brace kept stays an argument of what it followed; one added after a command already there is its `{}` end
    for (const m of m2) {
      if (m.t !== '{') continue;
      const p = m.s < a ? m.s : m.s >= a + n ? m.s - d : -1, now1 = argOf(now, m.s);
      if (p >= 0 && was.has(id(m.s, m))) {
        const then = argOf(text, p);
        if ((then?.[1] ?? '') !== (now1?.[1] ?? '')) return then ? `it would part ${then[1]} from its argument` : 'it would make a group an argument';
      } else if (now1 && /^\\[A-Za-z@]/.test(now1[1]) && !(a <= now1[0] && now1[0] < a + n) && !fr(now1[0] < a ? now1[0] : now1[0] - d) && now[m.s + 1] !== '}') {
        return `it would give ${now1[1]} an argument`;
      }
    }
    return null;
  }
  /** The fresh span after edit `[from, to)` → `n` characters: grown by an edit in or at it, else the edit's own. */
  function grow(f: [number, number] | null | undefined, a: number, b: number, n: number): [number, number] | null {
    if (f && a >= f[0] && b <= f[1]) return [f[0], f[1] + n - (b - a)];
    if (n) return [a, a + n];
    return f && b <= f[0] ? [f[0] - (b - a), f[1] - (b - a)] : f && a >= f[1] ? f : null;
  }
  /** A letter written with its accent command (`\\'e`, `\\"{o}`, `{\\c c}`, `\\'{\\i}`) and the combining mark each sets. */
  const ACCENT = /\\(?:(["'`^~=.])\s*|([uvHcdbkr])(?:\s+|(?=\{)))(?:\{\\?([A-Za-z])\}|\\?([A-Za-z]))/y;
  const MARKS: Record<string, string> = { '\'': '\u0301', '`': '\u0300', '^': '\u0302', '"': '\u0308', '~': '\u0303', '=': '\u0304', '.': '\u0307', u: '\u0306', v: '\u030C', H: '\u030B', c: '\u0327', d: '\u0323', b: '\u0331', k: '\u0328', r: '\u030A' };
  /** The letters LaTeX has a command of its own for (`\\ss `, `\\o{}`), with the space or `{}` that ends the name. */
  const LETTER = /\\([A-Za-z]+)(?:\{\}|[ \t]+|(?![A-Za-z@]))/y;
  const LETTERS = new Map(Object.entries({ ss: 'ß', o: 'ø', O: 'Ø', l: 'ł', L: 'Ł', ae: 'æ', AE: 'Æ', oe: 'œ', OE: 'Œ', aa: 'å', AA: 'Å', i: 'ı', j: 'ȷ', dh: 'ð', DH: 'Ð', th: 'þ', TH: 'Þ', dj: 'đ', DJ: 'Đ', ng: 'ŋ', NG: 'Ŋ' }));
  /** The letter written as a command (accented or its own) at `i` of `line` and where it ends; null where none starts there.
   * (`{\\'e}` is the letter too, an argument's braces are not.) */
  function accentAt(line: string, i: number): [string, number] | null {
    const b = line[i] === '{' ? 1 : 0;
    // `\\\\'` is a row's end before a quote
    if (line[i + b] !== '\\' || lone(line, i + b) || b && argOf(line, i)) return null;
    ACCENT.lastIndex = i + b;
    const m = ACCENT.exec(line);
    if (!m) {
      LETTER.lastIndex = i + b;
      const own = LETTERS.get(LETTER.exec(line)?.[1] ?? '');
      return !own || b && line[LETTER.lastIndex] !== '}' ? null : [own, LETTER.lastIndex + b];
    }
    if (b && line[ACCENT.lastIndex] !== '}') return null;
    const c = ((m[3] ?? m[4])! + MARKS[m[1] ?? m[2]!]!).normalize('NFC');
    return c.length === 1 ? [c, ACCENT.lastIndex + b] : null;
  }
  /** `line` as it is read, each accented letter one character, and each character's offset in `line` (one past the end too). */
  function composed(line: string): [string, number[]] {
    let out = '';
    const at: number[] = [];
    for (let i = 0; i < line.length;) {
      const a = line[i] === '\\' || line[i] === '{' ? accentAt(line, i) : null;
      at.push(i);
      out += a ? a[0] : line[i];
      i = a ? a[1] : i + 1;
    }
    at.push(line.length);
    return [out, at];
  }
  /** Where `word` (a word of the page, edge punctuation left out, ligatures `ﬁ` as letters) stands whole in a source line, each occurrence; none after a backslash. */
  function spans(line: string, word: string): [number, number][] {
    const bare = word.normalize('NFKC').replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');
    if (!bare) return [];
    const [read, at] = composed(line);
    const re = new RegExp(`(?<![\\p{L}\\p{N}\\\\])${bare.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\p{L}\\p{N}])`, 'gu');
    return [...read.matchAll(re)].map((m) => [at[m.index]!, at[m.index + bare.length]!]);
  }
  /** `src` as read: its accented letters one character each. */
  const asRead = (src: string) => composed(src)[0];
  /** The offset in the source word `src` of its `k`th character as read (`caf\\'e`: the 4th is before `\\'`). */
  const readOffset = (src: string, k: number) => { const [, at] = composed(src); return at[Math.min(Math.max(k, 0), at.length - 1)]!; };
  /** A character typed (or pasted) into prose, written as what a person typing there means. The rule, by what each
   * special character does in a paragraph:
   * - `~` is a tie (`See~\\ref{…}`), what a LaTeX author types it for: kept. A printed tilde is `\\textasciitilde`.
   * - `\\` starts a command and `$` opens math (`typed` handles both before this).
   * - `%` (a comment: the rest of the line lost), `&` (an alignment tab: an error), `#` (a parameter: an error), `_`
   *   and `^` (scripts: math only) would silently drop text or stop the build, so they mean the printed character:
   *   `\\%`, `\\&`, `\\#`, `\\_`, `\\textasciicircum{}`.
   * - `{` and `}` outside a command's argument would group or unbalance the text: the printed braces `\\{`, `\\}`
   *   (an argument's `{` after a command typed since the caret was put is `typed`'s).
   * - `<`, `>`, `|` set other glyphs in OT1 (¡ ¿ —) and `"` is babel's active shorthand: their text commands, which
   *   every encoding has; in plain TeX (no such command) `<` `>` `|` as math, `"` as it is.
   * The one printer of typed and imported text: the dialogs' `texText` writes through it too. */
  const ESCAPED: Record<string, string> = { '\\': '\\textbackslash{}', '^': '\\textasciicircum{}' };
  const GLYPH: Record<string, string> = { '<': 'textless', '>': 'textgreater', '|': 'textbar', '"': 'textquotedbl' };
  const escaped = (c: string, has: () => (cs: string) => boolean = () => () => true) => /[\\&%#_{}^]/.test(c) ? ESCAPED[c] ?? `\\${c}`
    : !GLYPH[c] ? c : has()(GLYPH[c]!) ? `\\${GLYPH[c]}{}` : c === '"' ? c : `$${c}$`;
  /** The scope `text` is written in, asked once and only when a glyph needs it. */
  const scopeOf = (text: string) => { let h: ((cs: string) => boolean) | null = null; return () => (h ??= self.satexRefactor.scope(null, text)); };
  /** The inline math delimiters `text` uses most: `\(` where it has more `\(` than `$`, else `$`. */
  const inlineOf = (text: string) => (text.match(/\\\(/g)?.length ?? 0) > (text.match(/(?<![\\$])\$(?!\$)/g)?.length ?? 0) ? '\\(' : '$';
  /** A command name ending at `at` (an even run of backslashes before its `\`): its offset, else -1. */
  const nameEnd = (text: string, at: number) => { const m = /(?:^|[^\\])(?:\\\\)*(\\[A-Za-z@]+)$/.exec(text.slice(Math.max(0, at - 64), at)); return m ? at - m[1]!.length : -1; };
  /** A lone `\` just before `at` (an odd run of backslashes): a command being typed. */
  const lone = (text: string, at: number) => /(?:^|[^\\])(?:\\\\)*\\$/.test(text.slice(Math.max(0, at - 64), at));
  /** Whether a command's name is being typed at `at`: a lone `\` before it, or a name typed since the caret was put. */
  const naming = (text: string, at: number, fresh: [number, number] | null = null) => { const cs = nameEnd(text, at); return lone(text, at) || cs >= 0 && !!fresh && fresh[0] <= cs && cs < fresh[1]; };
  /** Where a write of `body` ending at `at` ends: past the space typed with a `\` (`fresh`) that kept the name off the next
   * word, once `body` no longer ends in a name. Every writer that ends a name takes it along (typing, the list's pick). */
  const past = (text: string, at: number, body: string, fresh: [number, number] | null | undefined) =>
    at + (text[at] === ' ' && !!fresh && fresh[0] <= at && at < fresh[1] && !/[A-Za-z@]$/.test(body) ? 1 : 0);
  /** What typing `c` at `at` of `text` writes so the source stays compilable: `[from, to, body, caret]`, the text
   * `from..to` replaced by `body` and the caret `caret` past `from`. In text a special character is escaped and `$`
   * opens math with its closer (`inline`: `\(`, `$` or `auto`, the document's most used). In math a character goes
   * in as typed, `{` with its `}`, `%`, `#`, `&` escaped, a closer typed where it stands steps over it, `$` elsewhere
   * leaves the formula. `\` starts a command (its own space keeps it off what follows); letters name it, another
   * character makes a control symbol (`\%`). After a command typed since the caret was put (`fresh`) `{` opens its
   * argument and `}` steps out of one; after an older one a letter or space gets a `{}` first, so the name stays.
   * `smart`: `x_42` writes `x_{42}`. */
  /** The script groups whose `{` was typed (`_{`), each as the text up to its brace: typed's only memory. */
  let explicitGroups: string[] = [];
  function typed(text: string, at: number, c: string, inline = '\\(', smart = false, fresh: [number, number] | null = null): [number, number, string, number] {
    // verbatim takes the character as it is; an inline body never its closer or a line break
    const v = verbatimAt(text, at);
    if (v) return !v.block && (c === v.close || c === '\n') ? [at, at, '', 0] : [at, at, c, c.length];
    const fr = (p: number) => !!fresh && fresh[0] <= p && p < fresh[1], letter = /^[A-Za-z@]$/.test(c);
    // the space typed after a `\` (to keep it off the next word) goes once the name is a control symbol
    // `\[` or `\(` outside math opens a formula: its closer comes with it, the caret inside (never a lone opener)
    if (lone(text, at) && (c === '[' || c === '(') && !readTo(text, at - 1).math) return [at, past(text, at, c, fresh), c === '[' ? '[\\]' : '(\\)', 1];
    // a formula's own closer typed by hand (`\)`): past the one that came with its opener, the typed `\` gone
    if (lone(text, at) && (c === ')' || c === ']') && readTo(text, at - 1).math === (c === ')' ? '\\(' : '\\[')) {
      const to = past(text, at, c, fresh), end = text.indexOf(`\\${c}`, to);
      if (end >= 0) return [at - 1, to, '', end - to + 2];
    }
    if (lone(text, at)) return letter ? [at, at, c, 1] : [at, past(text, at, c, fresh), c, 1];
    // its own space, never one of the text's: a letter typed then renames only what was typed
    if (c === '\\') return [at, at, '\\ ', 1];
    const cs = nameEnd(text, at), own = cs >= 0 && fr(cs);
    // an empty place right behind the command it belongs to (`\item|` at its line's end): a space parts the text from it
    if (cs >= 0 && !own && !/[\\[]/.test(c) && slots(text, at, at, []).some((q) => q.p === at && !q.pair)) {
      if (c === ' ') return [at, at, ' ', 1];
      const [a, b, body, caret] = typed(text.slice(0, at) + ' ' + text.slice(at), at + 1, c, inline, smart, fresh);
      return [at, b - 1, ' ' + body, caret + a - at];
    }
    if (cs >= 0 && letter) return own ? [at, at, c, 1] : [at, at, `{}${c}`, 3];
    // its argument ends the name: the space that kept it off the next word goes
    if (cs >= 0 && c === '{' && own) return [at, past(text, at, c, fresh), '{}', 1];
    if (cs >= 0 && c === ' ' && !own) return [at, at, '{} ', 3];
    if (c === '}' && text[at] === '}' && fr(at)) return [at, at, '', 1];
    // past the commands' own spaces too (`\\to\\infty  }`): they go, the group closes after the name
    const blanks = (/^( +)\}/.exec(text.slice(at, at + 64))?.[1].length ?? 0);
    if (c === '}' && blanks && fr(at) && fr(at + blanks)) return [at, at + blanks, '', 1];
    const st = readTo(text, at);
    if (!st.math) {
      // a further argument of a command typed here: `\href{…}{`, `\includegraphics[…]{`
      const call = c === '{' ? /\\[A-Za-z@]+\*?(?:\[[^[\]{}\n]*\]|\{(?:[^{}\n]|\{[^{}\n]*\})*\})+$/.exec(text.slice(Math.max(0, at - 400), at)) : null;
      if (call && fr(at - call[0].length)) return [at, past(text, at, c, fresh), '{}', 1];
      // the second `$` of a closing `$$`: the display formula is left already
      if (c === '$' && text.startsWith('\\]', at - 2) && fr(at - 1)) return [at, at, '', 0];
      if (c !== '$') { const body = escaped(c, scopeOf(text)); return [at, at, body, body.length]; }
      const open = inline === '$' || inline === '\\(' ? inline : inlineOf(text);
      // `$ $`, not `$$`: TeX reads `$$` as display math; the space goes with the first character typed
      return open === '$' ? [at, at, '$ $', 1] : [at, at, '\\(\\)', 2];
    }
    // smart scripts: `_`/`^` open a group, a space, an operator, the other script (`x_i^2`) or the formula's end typed
    // at its end leave it; `script` the `_` or `^` of the group the caret ends, past groups closed in it (`_{{i=1}`)
    // a `{` typed into the empty group a script opened takes that group as its own (`_{i=1}` stays one group): it is
    // remembered, by the text before it, as a group no space or operator leaves
    if (smart && c === '{' && text[at] === '}' && text[at - 1] === '{' && /[_^]/.test(text[at - 2] ?? '') && fr(at)) {
      explicitGroups = [...explicitGroups.slice(-7), text.slice(Math.max(0, at - 17), at)];
      return [at, at, '', 0];
    }
    let script = '';
    for (let j = at - 1, n = 0; smart && text[at] === '}' && j >= Math.max(0, at - 200); j--) {
      if (text[j - 1] === '\\') continue;
      if (text[j] === '}') n++;
      else if (text[j] === '{' && n) n--;
      else if (text[j] === '{') { script = /[_^]/.test(text[j - 1] ?? '') && !explicitGroups.includes(text.slice(Math.max(0, j - 16), j + 1)) ? text[j - 1]! : ''; break; }
    }
    if (script && (/[\s$+\-=<>,;:|/*!?()[\]]/.test(c) || /[_^]/.test(c) && c !== script)) {
      // past the `}` first, then the character as typed there (a space only leaves)
      return /\s/.test(c) ? [at, at, '', 1] : typed(text, at + 1, c, inline, smart, fresh);
    }
    if (smart && (c === '_' || c === '^')) {
      // a new group opened here is a script's own until a `{` is typed into it
      const key = (text.slice(0, at) + c + '{').slice(-17);
      explicitGroups = explicitGroups.filter((g) => g !== key);
      return [at, at, `${c}{}`, 2];
    }
    const empty = st.math === '$' && text[at - 1] === '$' && text.startsWith(' $', at);
    if (c === '$') {
      // `$$` typed in text: the empty formula its first `$` opened becomes a display one
      const opened = empty ? 1 : text.startsWith('\\(\\)', at - 2) ? 2 : 0;
      if (opened && fr(at - 1)) return [at - opened, at + 2, '\\[\\]', 2];
      if (empty) return [at, at, '', 2];
      for (const close of ['$', '\\)', '\\]']) if (text.startsWith(close, at)) return [at, at, '', close.length];
      // elsewhere in inline math: past the formula's closer
      const end = st.math === '$' ? /(?<!\\)\$/.exec(text.slice(at)) : st.math === '\\(' ? /\\\)/.exec(text.slice(at)) : null;
      return end ? [at, at, '', end.index + end[0].length] : [at, at, '', 0];
    }
    const body = c === '{' ? '{}' : /[%#&}]/.test(c) ? `\\${c}` : c;
    return [at, at + (empty ? 1 : 0), body, c === '{' ? 1 : body.length];
  }
  /** The clipboard's `clip` over `from..to` of `text`, one edit like typed's (the gate with `source` follows): LaTeX source as it
   * is, also in math, verbatim and a key; prose (no command, no formula) with its special characters printed, as typed
   * prose has them, in an argument that takes no paragraph on one line. */
  function pasted(text: string, from: number, to: number, clip: string): [number, number, string, number] {
    const put = (body: string, end = to): [number, number, string, number] => [from, end, body, body.length];
    if (verbatimAt(text, from)) return put(clip);
    const st = readTo(text, from);
    // the placeholder of an empty `$ $` goes with the first text in it
    if (st.math) return put(clip, from === to && st.math === '$' && text[from - 1] === '$' && text.startsWith(' $', from) ? to + 1 : to);
    if (st.groups.length && KEYS.test(st.groups.at(-1)![1])) return put(clip);
    // a `$` pair is a formula where its ends touch what is inside and no digit follows (`$5 and $6` are two prices)
    const tex = /\\/.test(clip) || /\$(?![\s$])[^$\n]*[^\s$]\$(?!\d)|\$\$[^$]+\$\$/.test(clip);
    const prose = st.groups.some(([, c]) => !LONG.test(c)) ? clip.replace(/\s*\n\s*/g, ' ') : clip;
    const has = scopeOf(text), body = tex ? clip : [...prose].map((c) => c === '$' ? '\\$' : escaped(c, has)).join('');
    return put(nameEnd(text, from) >= 0 && /^[A-Za-z@ ]/.test(body) ? `{}${body}` : body);
  }
  /** The math control at `at`: `[from, to, body, caret]` like typed's. Inline math in the `inline` convention's
   * delimiters, display `\[…\]` or an `align*`, the caret inside; in math already nothing. */
  function mathAt(text: string, at: number, kind: string, inline = '\\('): [number, number, string, number] {
    if (readTo(text, at).math) return [at, at, '', 0];
    if (kind === 'inline') return typed(text, at, '$', inline);
    if (kind !== 'align') return [at, at, '\\[\\]', 2];
    // an environment on lines of its own; never an empty line in it (a blank line is \par: "Paragraph ended before \align* was complete")
    const o = `${at && text[at - 1] !== '\n' ? '\n' : ''}\\begin{align*}\n  `, c = `\\end{align*}${/^[ \t]*(\n|$)/.test(text.slice(at)) ? '' : '\n'}`;
    return [at, at, o + c, o.length];
  }
  /** What Ctrl+Backspace (`back`) or Ctrl+Delete takes: the blanks next to the caret and the word past them, as far as
   * the text is plain letters; markup next to the caret goes as one Backspace takes it. */
  function wordErased(text: string, at: number, back: boolean, fresh: [number, number] | null = null): [number, number] {
    let p = at;
    for (const what of [/^[ \t]$/, /^[\p{L}\p{N}]\p{M}*$/u]) for (;;) {
      const q = charStep(text, p, back);
      if (q === p || !what.test(asRead(back ? text.slice(q, p) : text.slice(p, q)))) break;
      p = q;
    }
    // a letter after a `\` is a command's name, not a word
    const from = Math.min(p, at), to = Math.max(p, at);
    if (from === to || verbatimAt(text, at) || /\\[A-Za-z@]*$/.test(text.slice(Math.max(0, from - 40), from + 1)) && /[A-Za-z@]/.test(text[from] ?? '')) return erased(text, at, back, fresh);
    return [from, to];
  }
  /** What Backspace (`back`) or Delete takes at `at`: `[from, to]`, an escape or an empty pair (`$ $`, `{}`, `\(\)`)
   * whole, a formula whose last character goes with it, at a formula's `\)` (`\(` for Delete) its character inside,
   * a `\` typed with the space that kept it off a word. */
  /** The offset one character the reader sees (a grapheme cluster, UAX #29) before or after `at`: never half a
   * surrogate pair, a letter without its accent, half a flag. */
  function cluster(text: string, at: number, back: boolean): number {
    const a = Math.max(0, at - 64);
    for (const g of GRAPHEMES.segment(text.slice(a, at + 64))) {
      const from = a + g.index, to = from + g.segment.length;
      if (back ? from < at && at <= to : from <= at && at < to) return back ? from : to;
    }
    return back ? Math.max(0, at - 1) : Math.min(text.length, at + 1);
  }
  // a character written as a command: `\%`, `\textasciicircum{}`; no `\(`, no `\\` (an accent with its letter: accentAt)
  const WRITTEN = /\\(?:text(?:backslash|asciitilde|asciicircum|less|greater|bar|quotedbl)\{\}|[^A-Za-z@\\()[\]])/y, WRITTEN_MAX = 24;
  /** Where the character written as a command at `at` ends, -1 where none starts there. */
  function writtenEnd(text: string, at: number): number {
    if (text[at] !== '\\' && text[at] !== '{' || lone(text, at)) return -1;
    WRITTEN.lastIndex = at;
    return accentAt(text, at)?.[1] ?? (WRITTEN.test(text) ? WRITTEN.lastIndex : -1);
  }
  /** Where the character written as a command that ends at `at` starts, -1 where none does. */
  function writtenStart(text: string, at: number): number {
    for (let i = Math.max(0, at - WRITTEN_MAX); i < at; i++) if (writtenEnd(text, i) === at) return i;
    return -1;
  }
  /** The offset one step of an arrow key goes to: past a character, or past the whole command that writes one. */
  function charStep(text: string, at: number, back: boolean): number {
    const p = verbatimAt(text, at) ? -1 : back ? writtenStart(text, at) : writtenEnd(text, at);
    return p < 0 ? cluster(text, at, back) : p;
  }
  /** An empty place of the source: a caret stands at `p` in it; `from..to` is the construct it is in, markup and all. */
  type Slot = { from: number; p: number; to: number; pair: boolean };
  /** The empty places from `a` to `b`, in order: an opening mark and the closer or separator right after it with blanks
   * alone between, so an argument, a formula, a table's cell or a list's item with nothing in it. One rule for every
   * command: no page word stands for such a place, yet a caret does (`step`, Backspace and Delete). `pair`: braces,
   * brackets or math delimiters, which a key beside them goes into. */
  function slots(text: string, a: number, b: number, keys: [number, number][]): Slot[] {
    const from = text.lastIndexOf('\n', Math.max(0, a - 200)) + 1, to = Math.min(text.length, b + 200), marks: Mark[] = [], got: Slot[] = [], tables = new Set<number>();
    scan(text, from, to, readTo(text, from), marks);
    const put = (s: Slot) => {
      if (s.p < a || s.p > b || got.some((q) => q.p === s.p)) return;
      const why = editable(text, s.p, s.p, keys);
      if (!why || /math/.test(why)) got.push(s);
    };
    // the start of the command whose argument opens at `i`, its earlier arguments along
    const head = (i: number) => i - /(?:(?:\\[A-Za-z@]+\*?|[_^])(?:\{\}|\[\])*)?$/.exec(text.slice(Math.max(0, i - 80), i))![0].length;
    marks.forEach((m, k) => {
      const n = marks[k + 1], t = m.t;
      // a table's cells as its rows and rules divide them
      const table = t === '&' || t === '\\\\' ? cells(text, m.s) : null;
      if (table && !tables.has(table.rows[0]![0]![0])) {
        tables.add(table.rows[0]![0]![0]);
        for (const [p, q] of table.rows.flat()) if (p === q) put({ from: p, p, to: p, pair: false });
      }
      if (!n || !/^[ \t]*(?:\n[ \t]*)?$/.test(text.slice(m.e, n.s))) return;
      const pair = t === '{' && n.t === '}' || t === '[' && n.t === ']'
        || (t === '\\(' && n.t === '\\)') || (t === '\\[' && n.t === '\\]')
        || ((t === '$' || t === '$$') && n.t === t && readTo(text, m.e).math === t)
        || t.startsWith('\\begin{') && mathEnv(t.slice(7, -1)) && n.t === `\\end${t.slice(6)}`;
      // (a written character's own braces, `\textless{}`, are no argument)
      if (pair) { if (writtenStart(text, n.e) < 0) put({ from: head(m.s), p: m.e, to: n.e, pair: true }); return; }
      const item = t === '\\item' || t === ']' && /\\item\s*\[[^[\]]*\]$/.test(text.slice(Math.max(0, m.e - 200), m.e));
      if (item && (n.t === '\\item' || n.t.startsWith('\\end{')) || !table && (t === '&' || t === '\\\\') && (n.t === '&' || n.t === '\\\\' || n.t.startsWith('\\end{'))) {
        const p = m.e + (text[m.e] === ' ' ? 1 : 0);
        put({ from: p, p, to: p, pair: false });
      }
    });
    return got.sort((x, y) => x.p - y.p);
  }
  /** Home (`dir` -1) or End (1) from the place `at` a page line gave: on over the empty places between it and the source
   * line's end that no seen text stands behind, out of the last one. */
  function lineSlot(text: string, at: number, dir: number, keys: [number, number][]): number {
    const nl = dir > 0 ? text.indexOf('\n', at) : text.lastIndexOf('\n', at - 1), end = nl < 0 ? (dir > 0 ? text.length : 0) : nl + (dir > 0 ? 0 : 1);
    const bare = (x: number, y: number) => !/[\p{L}\p{N}]/u.test(text.slice(x, y).replace(/\\(?:begin|end)\s*\{[^}]*\}|\\[A-Za-z@]+/g, ''));
    const all = slots(text, Math.min(at, end), Math.max(at, end), keys).filter((s) => s.pair && (dir > 0 ? s.from >= at && bare(at, s.from) : s.to <= at && bare(s.to, at)));
    const s = dir > 0 ? all.at(-1) : all[0];
    return s ? (dir > 0 ? s.to : s.from) : at;
  }
  /** The markup touching the caret at `at`, `‸` where it stands (`\textbf{‸}`, `{‸}`, `}‸`): places the page draws alike
   * read apart by it. '' where text stands on both sides. */
  function sideTag(text: string, at: number): string {
    if (verbatimAt(text, at)) return '';
    const MARK = String.raw`(?:\\[A-Za-z@]+\*?(?=[[{])|\\item(?![A-Za-z])|\\\\|\\[()[\]]|\$\$?|[{}[\]&_^])`;
    const before = text.slice(Math.max(0, at - 60), at), after = text.slice(at, at + 60);
    let l = new RegExp(`${MARK}+$`).exec(before)?.[0] ?? '', r = new RegExp(`^${MARK}+`).exec(after)?.[0] ?? '';
    // (an escaped brace or dollar is text)
    if (/^[{}$&_^[\]]/.test(l) && /(?:^|[^\\])(?:\\\\)*\\$/.test(before.slice(0, before.length - l.length))) l = l.slice(1);
    if (!l && !r) {
      // an empty cell or item: the marks around its blanks
      if (!slots(text, at, at, []).length) return '';
      l = new RegExp(`${MARK}(?=\\s*$)`).exec(before)?.[0] ?? '';
      r = new RegExp(`(?<=^\\s*)${MARK}`).exec(after)?.[0] ?? '';
    }
    return `${l.slice(-20)}‸${r.slice(0, 20)}`;
  }
  /** The call around or before `at` whose arguments are all empty (`\\textbf{}`, `\\frac{}{}`, a script's `^{}`, a bare
   * `{}`), `[from, to]`; null where one holds something. */
  function emptyCall(text: string, at: number): [number, number] | null {
    const inside = text[at - 1] === '{' && text[at] === '}', m = /(?:\\([A-Za-z@]+)\*?(?:\[[^[\]{}]*\])?|[_^])?(?:\{\})+$/.exec(text.slice(Math.max(0, at - 200), inside ? at + 1 : at));
    if (!m || /^(begin|end)$/.test(m[1] ?? '') || lone(text, (inside ? at + 1 : at) - m[0].length)) return null;
    let to = inside ? at + 1 : at;
    // a later argument of a call whose earlier one holds something
    if (m[0][0] === '{' && /[}\]]/.test(text[to - m[0].length - 1] ?? '')) return null;
    if (m[1]) while (text.startsWith('{}', to)) to += 2;
    return [(inside ? at + 1 : at) - m[0].length, to];
  }
  function erased(text: string, at: number, back: boolean, fresh: [number, number] | null = null): [number, number] {
    const v = verbatimAt(text, at);
    if (v) return back ? (at > v.from ? [Math.max(v.from, cluster(text, at, true)), at] : [at, at]) : (at < v.to ? [at, Math.min(v.to, cluster(text, at, false))] : [at, at]);
    // an empty place beside the caret is a stop: the key goes into it, the next one takes it
    const beside = slots(text, Math.max(0, at - 100), Math.min(text.length, at + 100), []).find((s) => s.pair && (back ? s.to === at : s.from === at));
    if (beside) return [beside.p, beside.p];
    // an empty call goes whole, in it
    const call = back || text[at - 1] === '{' ? emptyCall(text, at) : null;
    if (call && writtenStart(text, at) < 0) return [call[0], call[1]];
    // in an empty argument behind another one (`\\frac{a}{|}`): on into that one
    if (back && text.slice(at - 2, at + 1) === '}{}') return erased(text, at - 1, true, fresh);
    for (const pair of ['{}', '\\(\\)', '\\[\\]']) {
      const h = pair.length / 2;
      if (text.slice(at - h, at + h) === pair) return [at - h, at + h];
    }
    for (const k of [1, 2]) if (text.slice(at - k, at - k + 3) === '$ $') return [at - k, at - k + 3];
    // next to a formula's delimiter (`\)` before, `\(` after): its character inside goes, never a lone delimiter
    const odd = (i: number) => { let n = 0; while (text[i - n] === '\\') n++; return n % 2 === 1; };
    // the same behind a group's `}`: its last character inside, of the last argument that holds one
    if (back && text[at - 1] === '}' && !odd(at - 2) && writtenStart(text, at) < 0) return erased(text, text.slice(at - 2, at) === '{}' ? at - 2 : at - 1, true, fresh);
    if (back && /^\\[)\]]$/.test(text.slice(at - 2, at)) && odd(at - 2)) return /^\\[(\[]$/.test(text.slice(at - 4, at - 2)) ? [at - 4, at] : erased(text, at - 2, true, fresh);
    if (!back && /^\\[(\[]$/.test(text.slice(at, at + 2)) && odd(at)) return /^\\[)\]]$/.test(text.slice(at + 2, at + 4)) ? [at, at + 4] : erased(text, at + 2, false, fresh);
    // the same at an inline `$`: its closer before the caret (Backspace), its opener after it (Delete)
    if (back && text[at - 1] === '$' && text[at - 2] !== '$' && !odd(at - 2) && readTo(text, at - 1).math === '$') return erased(text, at - 1, true, fresh);
    if (!back && text[at] === '$' && text[at + 1] !== '$' && !odd(at - 1) && !readTo(text, at).math) return erased(text, at + 1, false, fresh);
    let p = back ? cluster(text, at, true) : at, q = back ? at : cluster(text, at, false);
    const one = (a: number, b: number) => b > a && cluster(text, b, true) === a;
    if (back) {
      const w = writtenStart(text, at);
      // (a name still being typed, `\\l|` on its way to `\\label`, loses its last letter)
      if (w >= 0 && !(fresh && fresh[0] <= w && at <= fresh[1] && /^\\[A-Za-z]+$/.test(text.slice(w, at)))) p = w;
      else if (lone(text, at) && text[at] === ' ' && fresh && fresh[0] <= at && at < fresh[1]) q = at + 1;
      // a name's one letter left before text of the page: its `\\` goes too (alone it would take the next character;
      // a space typed with it goes along, above)
      else if (/[A-Za-z@]/.test(text[at - 1] ?? '') && lone(text, at - 1) && at < text.length && !/[A-Za-z@]/.test(text[at]!) && fresh && fresh[0] <= at - 2 && at <= fresh[1] && !(text[at] === ' ' && at < fresh[1])) p = at - 2;
    } else {
      q = charStep(text, at, false);
    }
    // the only character of a formula takes the formula with it
    if (one(p, q)) {
      if (text[p - 1] === '$' && text[q] === '$' && text[p - 2] !== '\\' && readTo(text, p).math === '$') return [p - 1, q + 1];
      for (const [o, c] of [['\\(', '\\)'], ['\\[', '\\]']]) if (text.slice(p - 2, p) === o && text.startsWith(c, q)) return [p - 2, q + 2];
    }
    return [Math.max(0, p), Math.min(text.length, q)];
  }
  /** Enter (`shift`: Shift+Enter) at `at`: a line in verbatim, a row in a table, a line break in math, a paragraph
   * in text (a line break with Shift); the reason where none may go. */
  function broken(text: string, at: number, shift: boolean, fresh: [number, number] | null = null): [number, number, string, number] | string {
    // Enter after an environment's `\\begin{name}` just typed: its `\\end{name}` comes with it, the caret on the line
    // between (the pair written whole, from the `\\begin` on: never a lone \\begin or \\end)
    const env = /\\begin\{([A-Za-z*@]+)\}$/.exec(text.slice(Math.max(0, at - 80), at));
    if (env && !shift && fresh && fresh[0] <= at - env[0].length) { const b = at - env[0].length, o = `${env[0]}\n`; return [b, at, `${o}\n\\end{${env[1]}}`, o.length]; }
    const v = verbatimAt(text, at);
    if (v) return v.block ? [at, at, '\n', 1] : 'inline verbatim holds one line';
    if (!shift && cells(text, at)) return rowAfter(text, at) ?? 'no row here';
    const st = readTo(text, at), br = shift || st.math ? '\n' : '\n\n';
    // an inline formula stays on one source line: Enter at its end steps out past its closer, inside it does nothing
    if (st.math === '$' || st.math === '\\(') { const m = /^[ \t]*(?:\\\)|\$)/.exec(text.slice(at)); return m ? [at, at, '', m[0].length] : 'an inline formula holds one line: Enter at its end leaves it'; }
    if (shift || st.math) return [at, at, br, br.length];
    // at the end of a command's argument (`\\textbf{world|}`, only spaces before its `}`): what follows starts
    // after the command, the argument keeps its text (a paragraph inside it is TeX's "Paragraph ended before … was
    // complete"); nested arguments ended alike are left together
    let end = at, k = st.groups.length - 1;
    // (a `\long` command's argument keeps the new paragraph: `\footnote{text|}`)
    for (; k >= 0 && st.groups[k]![1] && !LONG.test(st.groups[k]![1]); k--) {
      let j = end;
      while (text[j] === ' ' || text[j] === '\t') j++;
      if (text[j] !== '}') break;
      end = j + 1;
    }
    // text after `\title{…}` in the preamble stops the build
    if (end > at && end <= preambleEnd(text)) return 'a new paragraph cannot start in the preamble';
    end = pastUnset(text, end);
    // the last line of an item in a list (the rest of the source line blank): the next item, as a list's Enter does
    const list = listAt(text, end), rest = text.slice(end, (text.indexOf('\n', end) + 1 || text.length + 1) - 1);
    // (indented as the item's own line; in a group the list stands around, the group's own paragraph)
    if (list && !rest.trim() && !(st.groups[k] && st.groups[k]![0] > text.lastIndexOf(`\\begin{${list}}`, at))) {
      const indent = /(?:^|\n)([ \t]*)\\item(?![A-Za-z@])[^\n]*$/.exec(text.slice(0, end))?.[1] ?? '', item = `\n${indent}\\item${list === 'description' ? '[]' : ''} `;
      return [end, end, item, item.length];
    }
    // a heading ends with its line: the text on the next one stays a paragraph of its own
    const own = !rest.trim() && HEADING.test(text.slice(text.lastIndexOf('\n', at - 1) + 1, at)) && /^\n[ \t]*(?!\\(?:begin|end)\b)[^\s%]/.test(text.slice(end + rest.length));
    return [end, end, own ? br + '\n' : br, br.length];
  }
  /** Past what follows `at` and sets nothing there (`unset`: a heading's or an item's `\\label`, also on the next line
   * or behind a comment): it belongs to the text before it. */
  function pastUnset(text: string, at: number): number {
    const shown = unset(text, at, at + 400);
    let end = at, line = false;
    for (let i = at; i < text.length; i++) {
      const c = text[i]!;
      if (c === '%') { const nl = text.indexOf('\n', i); if (nl < 0) break; i = nl - 1; }
      else if (c === '\n') { if (line) break; line = true; }
      else if (/[ \t]/.test(c)) continue;
      else if (shown[i] === ' ') { end = i + 1; line = false; }
      else break;
    }
    return end;
  }
  /** The environments open at offset `at`, outermost first. */
  function envsAt(text: string, at: number): string[] {
    const open: string[] = [];
    for (const m of text.slice(0, at).matchAll(/(?<!\\)%[^\n]*|\\(begin|end)\s*\{([^{}]*)\}/g)) {
      if (!m[1]) continue;
      if (m[1] === 'begin') open.push(m[2]!); else if (open.at(-1) === m[2]) open.pop();
    }
    return open;
  }
  /** The bodies of the environments around `at`, innermost first: from after `\\begin{…}` to the `\\end`. */
  function envSpans(text: string, at: number): [number, number][] {
    const open: [string, number][] = [], out: [number, number][] = [];
    for (const m of text.matchAll(/(?<!\\)%[^\n]*|\\(begin|end)\s*\{([^{}]*)\}/g)) {
      if (m[1] === 'begin') open.push([m[2]!, m.index + m[0].length]);
      else if (m[1] && open.at(-1)?.[0] === m[2]) { const b = open.pop()![1]; if (b <= at && at <= m.index) out.push([b, m.index]); }
    }
    return out;
  }
  /** A new paragraph's indent and gap at `at`, in the text's size, where a LaTeX list sets them (ltlists `\listparindent`
   * 0; size10.clo `\parsep` 4, 2 and 0 pt by depth), else null: the page's own. */
  function listPar(text: string, at: number): [number, number] | null {
    const lists = envsAt(text, at).filter((e) => /^(itemize|enumerate|description|quote)$/.test(e)), last = envsAt(text, at).at(-1);
    return lists.length && last === lists.at(-1) ? [0, [0.4, 0.2][lists.length - 1] ?? 0] : null;
  }
  /** The list environment (`itemize`, `enumerate`, `description`) innermost around offset `at`, from its `\\begin`
   * after its first `\\item`, else null: the environments opened and not closed before `at`. */
  function listAt(text: string, at: number): string | null {
    const env = envsAt(text, at).at(-1) ?? '';
    if (!/^(itemize|enumerate|description)$/.test(env)) return null;
    const b = text.lastIndexOf(`\\begin{${env}}`, at);
    return /\\item(?![A-Za-z@])/.test(text.slice(b, at)) ? env : null;
  }
  /** A key at the caret (`Backspace`, `Delete`, `Enter`, `Shift+Enter` or a character): the edit it makes, checked,
   * or why it makes none. */
  function key(text: string, at: number, k: string, o: Opts = {}): [number, number, string, number] | string {
    const e = k === 'Backspace' || k === 'Delete' ? [...erased(text, at, k === 'Backspace', o.fresh ?? null), '', 0] as [number, number, string, number]
      : k === 'Ctrl+Backspace' || k === 'Ctrl+Delete' ? [...wordErased(text, at, k === 'Ctrl+Backspace', o.fresh ?? null), '', 0] as [number, number, string, number]
      : k === 'Enter' || k === 'Shift+Enter' ? broken(text, at, k === 'Shift+Enter', o.fresh ?? null)
        : typed(text, at, k, o.inline, o.smart, o.fresh ?? null);
    if (typeof e === 'string') return e;
    return checked(text, e, { ...o, row: k === 'Enter' }) ?? e;
  }
  /** The entries of a table of contents (`toc`), list of figures (`lof`) or of tables (`lot`), in the order the
   * document sets them from `root` (`\input`, `\include` followed in `texts`): where each entry's text is written,
   * `[file, from, to]`: a sectioning command's or caption's short title (`\section[Short]{Long}`) if it has one, else
   * its title. Starred sections and captions outside their float make none. */
  function entries(texts: Record<string, string>, root: string, kind: string): [string, number, number, number][] {
    const out: [string, number, number, number][] = [], seen = new Set<string>();
    const walk = (name: string) => {
      const file = name in texts ? name : `${name}.tex` in texts ? `${name}.tex` : null;
      if (!file || seen.has(file)) return;
      seen.add(file);
      const t = texts[file]!, floats: string[] = [];
      const re = /(?<!\\)%[^\n]*|\\(input|include)\s*\{([^}]*)\}|\\(begin|end)\s*\{(figure|table)\*?\}|\\(part|chapter|section|subsection|subsubsection|caption)(?![A-Za-z@])(\*?)/g;
      for (let m: RegExpExecArray | null; (m = re.exec(t));) {
        if (m[0][0] === '%' || verbatim(t).some((v) => v.from <= m!.index && m!.index < v.to)) continue;
        if (m[1]) { walk(m[2]!.trim()); continue; }
        if (m[3]) { if (m[3] === 'begin') floats.push(m[4]!); else floats.pop(); continue; }
        if (m[6] || (m[5] === 'caption' ? kind !== { figure: 'lof', table: 'lot' }[floats.at(-1) ?? ''] : kind !== 'toc')) continue;
        let i = re.lastIndex;
        while (/\s/.test(t[i] ?? '')) i++;
        let short: [number, number] | null = null;
        if (t[i] === '[') { const e = closing(t, i, '[', ']'); if (e < 0) continue; short = [i + 1, e]; i = e + 1; while (/\s/.test(t[i] ?? '')) i++; }
        if (t[i] !== '{') continue;
        const e = closing(t, i, '{', '}');
        if (e < 0) continue;
        out.push([file, ...(short ?? [i + 1, e]), m.index]);
        re.lastIndex = e + 1;
      }
    };
    walk(root);
    return out;
  }
  /** Where the group opened at `i` (`open`, `close`) closes, -1 if it does not; an option's `]` inside braces is text. */
  function closing(t: string, i: number, open: string, close: string): number {
    let d = 0, g = 0;
    for (let j = i; j < t.length; j++) {
      if (t[j] === '\\') { j++; continue; }
      if (open !== '{' && (t[j] === '{' || t[j] === '}')) { g += t[j] === '{' ? 1 : -1; continue; }
      if (g > 0) continue;
      if (t[j] === open) d++; else if (t[j] === close && --d === 0) return j;
    }
    return -1;
  }
  const HEAD = /^\\(?:part|chapter|section|subsection|subsubsection|paragraph|caption)\s*/;
  /** A short title for the sectioning command or caption at `head` (its `\\`) that has none: its title copied into
   * `[…]` before it, `[from, to, body, caret]` with the caret at `k` in the copy; null when it has one. A `]` outside
   * braces would end the option early: the copy goes in braces then. */
  function shortTitle(text: string, head: number, k: number): [number, number, string, number] | null {
    const m = HEAD.exec(text.slice(head)), at = head + (m?.[0].length ?? 0), e = m && text[at] === '{' ? closing(text, at, '{', '}') : -1;
    if (e < 0) return null;
    const t = text.slice(at + 1, e), wrap = /\]/.test(t.replace(/\{[^{}]*\}/g, ''));
    return [at, at, wrap ? `[{${t}}]` : `[${t}]`, (wrap ? 2 : 1) + Math.min(Math.max(k, 0), t.length)];
  }
  /** `\\section[S]{L}` at `head` written `\\section{S}`: the heading takes the short title. `[from, to, body]`. */
  function bothTitles(text: string, head: number): [number, number, string] | null {
    const m = HEAD.exec(text.slice(head)), at = head + (m?.[0].length ?? 0), e = m && text[at] === '[' ? closing(text, at, '[', ']') : -1;
    let i = e + 1;
    while (e >= 0 && /\s/.test(text[i] ?? '')) i++;
    const f = e >= 0 && text[i] === '{' ? closing(text, i, '{', '}') : -1;
    if (f < 0) return null;
    // the braces a copy got for its `]` (shortTitle's wrap) go, any other braces stay
    const s = text.slice(at + 1, e), bare = /^\{.*\}$/s.test(s) && closing(s, 0, '{', '}') === s.length - 1 && /\]/.test(s.slice(1, -1).replace(/\{[^{}]*\}/g, '')) ? s.slice(1, -1) : s;
    return [at, f + 1, `{${bare}}`];
  }
  /** Offsets of `text` inside a comment. */
  const commented = (text: string, at: number) => /(?<!\\)%/.test(text.slice(text.lastIndexOf('\n', at - 1) + 1, at));
  /** Where a line of the preamble goes: the start of `\\begin{document}`'s line, -1 without one. */
  const preambleEnd = (text: string) => { const d = /\\begin\s*\{document\}/.exec(text); return d ? text.lastIndexOf('\n', d.index - 1) + 1 : -1; };
  /** Generated text renamed (`\\contentsname` set to `value`): the `\\renewcommand` of `name` already written gets the
   * value, else a line of its own before `\\begin{document}`. Under babel (`lang`, its language) the names are set
   * anew at `\\begin{document}`: the line goes into `\\addto\\captions<lang>{…}`, a plain one is not the one in force.
   * `[from, to, body, value]`: `value` where the value starts after the edit; null without a preamble. */
  function renamed(text: string, name: string, value: string, lang = ''): [number, number, string, number] | null {
    const n = name.replace(/[\\@]/g, '\\$&'), re = new RegExp(`\\\\renewcommand\\*?\\s*(?:\\{\\s*${n}\\s*\\}|${n}(?![A-Za-z@]))\\s*\\{`, 'g');
    for (const m of text.matchAll(re)) {
      const open = m.index + m[0].length - 1, e = closing(text, open, '{', '}');
      if (e < 0 || commented(text, m.index) || !lang !== !text.slice(Math.max(0, m.index - 80), m.index).includes(`\\captions${lang}`)) continue;
      return [open + 1, e, value, open + 1];
    }
    const at = preambleEnd(text);
    if (at < 0) return null;
    const head = `${lang ? `\\addto\\captions${lang}{` : ''}\\renewcommand{${name}}{`;
    return [at, at, `${head}${value}}${lang ? '}' : ''}\n`, at + head.length];
  }
  /** A contents list's (`toc`, `lof`, `lot`) leaders or page numbers changed: `what` `none` (no dots), a number (the
   * dots' spacing in mu, 4.5 the kernel's), `nopage` (no page numbers, tocloft's). With tocloft (`tocloft`) per
   * entry kind in the preamble; else the kernel's `\\@dotsep`, set in the list's own file (`\\addtocontents` read
   * in the list's group) after `\\begin{document}`. A line written before for the same setting is rewritten. */
  function leaders(text: string, kind: string, what: string, tocloft: boolean, chapters = false): [number, number, string] | null {
    const page = what === 'nopage', kinds = { toc: [...chapters ? ['chap'] : [], 'sec', 'subsec', 'subsubsec'], lof: ['fig'], lot: ['tab'] }[kind];
    if (!kinds || !page && !(what === 'none' || +what > 0)) return null;
    const v = what === 'none' ? (tocloft ? '\\cftnodots' : '10000') : what;
    const line = page ? kinds.map((k) => `\\cftpagenumbersoff{${k}}`).join('')
      : tocloft ? kinds.map((k) => `\\renewcommand{\\cft${k}dotsep}{${v}}`).join('')
        : `\\makeatletter\\addtocontents{${kind}}{\\protect\\renewcommand\\protect\\@dotsep{${v}}}\\makeatother`;
    // the same setting written before: its line, values aside
    const key = (l: string) => l.trim().replace(/\{(?:\\cftnodots|[\d.]+)\}/g, '{}');
    let a = 0;
    for (const l of text.split('\n')) { if (key(l) === key(line)) return [a, a + l.length, line]; a += l.length + 1; }
    const end = preambleEnd(text);
    if (end < 0) return null;
    const after = text.indexOf('\n', end) + 1;
    return page || tocloft ? [end, end, `${line}\n`] : after > 0 ? [after, after, `${line}\n`] : null;
  }
  /** Sends the newest value put, one at a time: a value put while one is under way waits and the latest wins.
   * A send that fails stops there (no retry loop): the next `put` or `flush` sends again. */
  function sender<V>(send: (v: V) => Promise<boolean>) {
    let busy: Promise<void> | null = null, next: { v: V } | null = null;
    const run = (): Promise<void> => {
      if (busy || !next) return busy ?? Promise.resolve();
      const { v } = next;
      next = null;
      busy = send(v).catch(() => false).then((ok) => { busy = null; if (ok && next) return run(); });
      return busy;
    };
    return { put(v: V) { next = { v }; run(); }, async flush() { while (busy) await busy; await run(); } };
  }
  /** The word around offset `at` of `text` (letters and digits, the caret at its edge counts): its start, itself as
   * read (`caf\\'e`: café) and its end. */
  function wordAt(text: string, at: number): [number, string, number] | null {
    const s = text.lastIndexOf('\n', at - 1) + 1, nl = text.indexOf('\n', at), [read, off] = composed(text.slice(s, nl < 0 ? text.length : nl));
    let a = off.findLastIndex((o) => s + o <= at), b = a;
    while (a > 0 && /[\p{L}\p{N}]/u.test(read[a - 1]!)) a--;
    while (b < read.length && /[\p{L}\p{N}]/u.test(read[b]!)) b++;
    return a < b ? [s + off[a]!, read.slice(a, b), s + off[b]!] : null;
  }
  /** Where the call whose argument closes at `at` (a `}`) ends: past that `}` and the brace or bracket arguments right
   * after it. A glyph set past an argument's last character and not spelled after it (`\\greet{world}` setting
   * `world!`) is the macro body's: typing after it goes there, after the call. Null where `at` closes no argument
   * (no `}`, or a group no `\\name` opens: `{\\bf world}`). */
  function afterCall(text: string, at: number): number | null {
    if (text[at] !== '}') return null;
    // the `{` that `}` closes, then the arguments before it back to the macro's name
    const open = (end: number, o: string, c: string) => { for (let d = 0, i = end; i >= 0; i--) { if (text[i] === c && text[i - 1] !== '\\') d++; else if (text[i] === o && text[i - 1] !== '\\' && --d === 0) return i; } return -1; };
    let a = open(at, '{', '}');
    while (a > 0 && /[}\]]/.test(text[a - 1]!)) a = text[a - 1] === '}' ? open(a - 1, '{', '}') : open(a - 1, '[', ']');
    if (a <= 0 || !/\\[A-Za-z@]+\*?$/.test(text.slice(Math.max(0, a - 40), a))) return null;
    // the arguments after it: `{…}` or `[…]` groups with no space between
    let e = at + 1;
    for (;;) {
      const c = text[e] === '{' ? '}' : text[e] === '[' ? ']' : null;
      if (!c) return e;
      let d = 0, i = e;
      for (; i < text.length; i++) { if (text[i] === text[e] && text[i - 1] !== '\\') d++; else if (text[i] === c && text[i - 1] !== '\\' && --d === 0) break; }
      if (i >= text.length) return e;
      e = i + 1;
    }
  }
  /** Where the call whose last character is `text[end - 1]` starts (its `\\`): back over its brace and bracket
   * arguments to the name (`\\greet{world}`, `\\model`). The run sets a call's output at that character (the last
   * token TeX read), so it bounds the output in the source. Null where no call ends there (text, a group no name opens). */
  function callStart(text: string, end: number): number | null {
    const open = (at: number, o: string, c: string) => { for (let d = 0, i = at; i >= 0; i--) { if (text[i] === c && text[i - 1] !== '\\') d++; else if (text[i] === o && text[i - 1] !== '\\' && --d === 0) return i; } return -1; };
    let a = end;
    while (a > 0 && /[}\]]/.test(text[a - 1]!) && text[a - 2] !== '\\') a = text[a - 1] === '}' ? open(a - 1, '{', '}') : open(a - 1, '[', ']');
    const m = a > 0 ? /\\[A-Za-z@]+\*?$/.exec(text.slice(Math.max(0, a - 64), a)) : null;
    return m ? a - m[0].length : null;
  }
  /** Where the first argument of a use of macro `name` (`\greet`) starts, on line `line` (1-based) or a neighbour.
   * None for a macro the text defines without parameters: the `{}` of `\model{}` is an empty group, no argument. */
  function argAt(text: string, name: string, line: number): number | null {
    const q = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const def = new RegExp(`\\\\(?:re|provide)?newcommand\\*?\\s*\\{?\\s*${q}(?![A-Za-z@])\\s*\\}?\\s*(?:\\[\\s*(\\d))?|\\\\[gex]?def\\s*${q}(?![A-Za-z@])([^{]*)\\{|\\\\(?:New|Renew|Provide|Declare)DocumentCommand\\s*\\{?\\s*${q}(?![A-Za-z@])\\s*\\}?\\s*\\{([^}]*)\\}`).exec(text);
    if (def && !(+(def[1] ?? 0) > 0) && !def[2]?.includes('#') && !def[3]?.trim()) return null;
    const starts = [0];
    for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) starts.push(i + 1);
    const re = new RegExp(`${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![a-zA-Z@])\\s*\\{`, 'g');
    for (const n of [line, line + 1, line - 1]) {
      const a = starts[n - 1];
      if (a === undefined) continue;
      const m = re.exec(text.slice(a, starts[n] ?? text.length));
      re.lastIndex = 0;
      if (m) return a + m.index + m[0].length;
    }
    return null;
  }  /** The macro called at offset `at` (a site inside `\name`) and the definitions of it whose body spells `word`:
   * text a parameterless macro sets (`\def\tleapy{not }`), typed into where it is written. In source order,
   * each as [the macro, the word's offset, its 1-based line]; none when `at` is no call. */
  function defining(text: string, at: number, word: string): [string, number, number][] {
    let a = at;
    while (a > 0 && /[A-Za-z@]/.test(text[a] ?? '') && text[a - 1] !== '\\') a--;
    if (text[a - 1] === '\\') a--;
    const name = /^\\[A-Za-z@]+/.exec(text.slice(a))?.[0];
    if (!name || at > a + name.length) return [];
    const q = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), re = new RegExp(`\\\\[gex]?def\\s*${q}(?![A-Za-z@])\\s*\\{|\\\\(?:re)?newcommand\\*?\\s*\\{?\\s*${q}\\s*\\}?\\s*\\{`, 'g'), out: [string, number, number][] = [];
    for (const m of text.matchAll(re)) {
      const from = m.index + m[0].length;
      let depth = 1, to = from;
      for (; to < text.length && depth; to++) if (text[to] === '{' && text[to - 1] !== '\\') depth++; else if (text[to] === '}' && text[to - 1] !== '\\') depth--;
      for (const [p] of spans(text.slice(from, to - 1), word)) out.push([name, from + p, text.slice(0, from + p).split('\n').length]);
    }
    return out;
  }

  /** A row's words (`[left, right, text]`) after word `k` became `now`: it takes `width(now)` scaled as the old
   * word was set, the words after it move by the difference, the gaps stay. */
  /** A paragraph's glue as plain TeX has it: `\\parfillskip` 0pt plus 1fil alone. */
  const PLAIN: Skips = { left: [0, 0, 0, 0, 0], right: [0, 0, 0, 0, 0], fill: [0, 1, 1, 0, 0] };
  /** Greedy line breaking of `pieces` from `x0` on the first row (TeX without hyphenation): a piece that would pass the
   * right edge starts the next row, the paragraph's next page row (its words follow, so overflow runs on row by row),
   * past the last one a new row a line below; a `par` piece a new paragraph's row, indented, `parskip` lower. A piece
   * wider than a line stands alone on its row. With `pull` a row takes up the next row's words while they fit (a
   * deletion), its row then freed if all went. A `disp` piece stands centered on a new row, what follows it on the
   * next; past it no page row is taken (the page below is pushed down). `shrink`: the share of each space a full row
   * may give up (TeX's shrink, a third for Computer Modern), the row then set to the edge; with `justify` a row broken
   * for the next ends at the edge as TeX sets it (not the first, whose words before `x0` are the page's). Pure:
   * positions only, in bp. */
  /** TeX's passes over a paragraph with LaTeX's parameters (ltplain.dtx) where the run tells none. */
  const PASSES: Passes = { pretolerance: 100, tolerance: 200, emergency: 0 };
  /** TeX's badness of a line whose glue takes ratio `r`: a whole number (tex.web §108), so lines hardly shrunk tie. */
  const badness = (r: number) => { const t = Math.trunc(297 * Math.abs(r)); return t > 1290 ? 10000 : Math.floor((t ** 3 + 0x20000) / 0x40000); };
  /** One pass of TeX's total-fit line breaking (Knuth and Plass, tex.web §§ 829-890) over one paragraph's `pieces`: a
   * break before a piece with a space (`gap`, its `st` stretch and `sh` shrink, else half and a third of it, Computer
   * Modern's) or after a hyphen (`hy`, penalty 50; `hw` the hyphen's width where TeX puts one); the first line `first`
   * wide, the rest `width`, each with badness at most `tolerance`. The breaks with least total demerits: (10 + badness)²,
   * a penalty's square, 10000 where two lines' tightness differ by more than a class or both end in hyphens, 5000 for a
   * hyphen before the last line. The answer: the pieces starting each line after the first, and each line's glue ratio
   * (0 for the last). Null when no break sequence keeps every line within the tolerance.
   * `skips`: the glue at the lines' ends, inside `first` and `width`: its infinite stretch leaves the spaces natural.
   * `emergency`: stretch every line has besides (\emergencystretch), no part of its spaces' own. `cuts` false: no break
   * at a hyphenation point (TeX's first pass), only at hyphens written. `over`: TeX's last pass, which leaves a line
   * overfull where no other way is left (§854), so it always answers. None before the caret's empty word: TeX drops
   * a paragraph's last space (§816). */
  function fit(pieces: Piece[], first: number, width: number, tolerance = 200, skips: Skips = PLAIN, emergency = 0, cuts = true, over = false): { breaks: number[]; ratios: number[] } | null {
    const n = pieces.length, st = (q: Piece) => q.st ?? q.gap / 2, sh = (q: Piece) => q.sh ?? q.gap / 3;
    // prefix sums of widths, stretch and shrink, the glue before piece j counted from j on
    const W = [0], S = [0], H = [0];
    // (the space at the paragraph's end goes, § 816: what stands after the last ink is the caret's empty word)
    const text = lastSet(pieces);
    pieces.forEach((q, j) => { if (j > text) { W.push(W[j]!); S.push(S[j]!); H.push(H[j]!); return; } W.push(W[j]! + q.n + (j ? q.gap : 0)); S.push(S[j]! + (j ? st(q) : 0)); H.push(H[j]! + (j ? sh(q) : 0)); });
    const can = (j: number) => { const q = pieces[j]!, p = pieces[j - 1]!; return q.gap > 0 && !q.mg && !q.tie && j <= text || !!p.hy && (cuts || !p.hw) || p.pen != null; };
    // [node][tightness class of the line ending there]: least demerits, the node and class before, the ratio
    const ends = [[skips.left, skips.right], [skips.left, skips.right, skips.fill]].map((gs) => ({
      w: gs.reduce((m, g) => m + g[0], 0), st: gs.reduce((m, g) => m + (g[2] ? 0 : g[1]), emergency), sh: gs.reduce((m, g) => m + (g[4] ? 0 : g[3]), 0), fil: gs.some((g) => g[2] > 0 && g[1] > 0) }));
    type Node = { d: number; from: number; was: number; r: number } | null;
    const best = (qs: Node[]) => qs.reduce((m, q, c) => (q && (m < 0 || q.d < qs[m]!.d) ? c : m), -1);
    const at: Node[][] = Array.from({ length: n + 1 }, () => [null, null, null, null]);
    at[0]![2] = { d: 0, from: -1, was: 0, r: 0 };
    let live = [0];
    for (let j = 1; j <= n; j++) {
      if (j < n && !can(j)) continue;
      const last = j === n, e = ends[+last]!, end = pieces[j - 1]!, hyphen = !last && !!end.hy;
      // TeX's demerits (tex.web §859): a break's penalty squared, a hyphen's \hyphenpenalty 50
      const pen = last ? 0 : end.hy ? 50 : Math.max(0, end.pen ?? 0);
      for (let k = live.length - 1; k >= 0; k--) {
        // the line i..j-1: its glue from i+1 on (the space before i is dropped at a break)
        const i = live[k]!, L = i ? width : first, w = W[j]! - W[i]! - (i ? pieces[i]!.gap : 0) + (hyphen ? end.hw ?? 0 : 0) + e.w, str = S[j]! - S[i + 1]! + e.st, shr = H[j]! - H[i + 1]! + e.sh;
        if (w - shr > Math.max(first, width) + 0.01) break; // a line from further left is longer still: none fits
        const r = w <= L && e.fil ? 0 : w < L ? (str > 0 ? (L - w) / str : Infinity) : w > L ? (shr > 0 ? (L - w) / shr : -Infinity) : 0;
        if (r < -1 && w - shr > L + 0.01) continue;
        const bad = badness(r);
        if (bad > tolerance) continue;
        const cls = r < 0 ? (bad > 12 ? 3 : 2) : bad > 99 ? 0 : bad > 12 ? 1 : 2;
        const own = (10 + bad) ** 2 + pen ** 2 + (i && pieces[i - 1]!.hy ? (last ? 5000 : hyphen ? 10000 : 0) : 0);
        at[i]!.forEach((p, c) => {
          if (!p) return;
          const d = p.d + own + (Math.abs(c - cls) > 1 ? 10000 : 0), q = at[j]![cls];
          if (!q || d < q.d) at[j]![cls] = { d, from: i, was: c, r: Math.max(-1, r) };
        });
      }
      if (over && live.length && !at[j]!.some(Boolean)) {
        const i = live.at(-1)!, L = i ? width : first, least = W[j]! - W[i]! - (i ? pieces[i]!.gap : 0) + (hyphen ? end.hw ?? 0 : 0) + e.w - (H[j]! - H[i + 1]! + e.sh);
        if (least > L + 0.01 || last) { const c = best(at[i]!); at[j]![least > L ? 3 : 0] = { d: at[i]![c]!.d, from: i, was: c, r: least > L ? -1 : 0 }; live = []; }
      }
      if (at[j]!.some(Boolean)) live.push(j);
    }
    const least = best(at[n]!);
    if (least < 0) return null;
    const breaks: number[] = [], ratios: number[] = [];
    for (let j = n, c = least; j > 0;) { const q = at[j]![c]!; ratios.unshift(q.r); if (q.from > 0) breaks.unshift(q.from); [j, c] = [q.from, q.was]; }
    return { breaks, ratios };
  }
  /** TeX's lines of a paragraph (tex.web §863): a pass without hyphenation within \pretolerance, then one with it
   * within \tolerance, then one with \emergencystretch, the last of them with lines overfull where nothing fits. */
  function lines(pieces: Piece[], first: number, width: number, skips: Skips = PLAIN, p: Passes = PASSES): { breaks: number[]; ratios: number[] } | null {
    return (p.pretolerance >= 0 ? fit(pieces, first, width, p.pretolerance, skips, 0, false) : null)
      ?? (p.emergency > 0 ? fit(pieces, first, width, p.tolerance, skips) ?? fit(pieces, first, width, p.tolerance, skips, p.emergency, true, true) : fit(pieces, first, width, p.tolerance, skips, 0, true, true));
  }
  /** The interword glue after word `before` for a font whose space is `space` bp, as TeX's \\nonfrenchspacing sets
   * it with Computer Modern's proportions (stretch half the space, shrink a third, extra space a third): scaled by the
   * space factor of the word's last character (3000 after `.?!`, 2000 `:`, 1500 `;`, 1250 `,`; a closing bracket or
   * quote keeps the one before it; a capital before the stop 999), the extra space from 2000 on. */
  function glue(before: string, space: number): { gap: number; st: number; sh: number } {
    const t = before.replace(/[)\]'’”"]+$/, ''), c = t.at(-1) ?? '';
    const sf = /[.?!]/.test(c) && /\p{Lu}/u.test(t.at(-2) ?? '') ? 999 : ({ '.': 3000, '?': 3000, '!': 3000, ':': 2000, ';': 1500, ',': 1250 } as Record<string, number>)[c] ?? 1000;
    return { gap: space + (sf >= 2000 ? space / 3 : 0), st: space / 2 * sf / 1000, sh: space / 3 * 1000 / sf };
  }
  /** The glue before each word of a page row (`ws`: left, right, text; the first has none) for a font whose space is
   * `space`: a word's own space is the font's as the row stretched or shrank it, and what it differs from that by stays
   * its own (a bold space, a kern). */
  function rowGlue(ws: [number, number, string][], space: number): { gap: number; st: number; sh: number }[] {
    const g = ws.map((_, i) => glue(i ? ws[i - 1]![2] : '', space)), at = ws.map((w, i) => (i ? w[0] - ws[i - 1]![1] : 0));
    const rs = g.slice(1).map((q, i) => { const d = at[i + 1]! - q.gap; return d / (d > 0 ? q.st : q.sh); }).sort((a, b) => a - b), r = rs[rs.length >> 1] ?? 0;
    // (a gap a tenth of a space short of what such glue is here is none: a label's, set in a box of its own)
    return g.map((q, i) => { const own = at[i]! - r * (r > 0 ? q.st : q.sh); return !i ? q : own < q.gap - space / 10 ? { gap: at[i]!, st: 0, sh: 0 } : { ...q, gap: own }; });
  }
  /** The last of `pieces` that takes room: the space after it goes at the paragraph's end (§ 816), kept in an `\hbox`. */
  const lastSet = (pieces: Piece[]) => pieces.findLastIndex((q) => q.n > 0 || q.held);
  /** Pieces `a..b` set as a line `L` wide (the hyphen after a `hy` end, `last` the paragraph's last) between `skips`
   * (tex.web §§ 657-664): `x` how far right of the line's left edge they start, `r` the ratio their spaces take. */
  function setLine(all: Piece[], a: number, b: number, L: number, last: boolean, skips: Skips = PLAIN): { x: number; r: number } {
    const ends = [skips.left, skips.right, ...(last ? [skips.fill] : [])];
    let free = L - ends.reduce((m, g) => m + g[0], 0), str = 0, shr = 0;
    for (let j = a, e = last ? lastSet(all) + 1 || b : b; j < Math.min(b, e); j++) {
      const q = all[j]!;
      if (j > a) { free -= q.gap; str += q.st ?? q.gap / 2; shr += q.sh ?? q.gap / 3; }
      free -= q.n;
    }
    if (!last && all[b - 1]?.hy) free -= all[b - 1]!.hw ?? 0;
    const [i, o] = free > 0 ? [1, 2] : [3, 4], order = free > 0 ? Math.max(0, ...ends.filter((g) => g[1] > 0).map((g) => g[2])) : 0;
    const total = ends.reduce((m, g) => m + (g[o] === order ? g[i]! : 0), order ? 0 : free > 0 ? str : shr), r = total > 0 ? free / total : 0;
    return { x: skips.left[0] + (skips.left[o] === order ? r * skips.left[i]! : 0), r: order ? 0 : r };
  }
  /** The least a line's glue is set: all of its shrink (tex.web §664), and a tenth for words measured a little wide. */
  const TIGHTEST = -1.1;
  function reflow<P extends Piece>(pieces: P[], x0: number, line: Line<P>): Flow<P> {
    // `fit`: TeX's total fit over the typed pieces and every page row after them, each line but the last justified;
    // greedy below where nothing fits within the tolerance, or a new paragraph or display is typed
    const all = line.fit && !pieces.some((q) => q.par || q.brk || q.disp != null) ? [...pieces, ...line.rows.flatMap((r) => r.pieces)] : null;
    // `breaks`: the lines TeX's own breaker gave for these pieces (`satex/break`), else the echo's total fit
    // `skips`: the lines set between the paragraph's own glue, the first after a box `first` wide (its indent)
    const sk = line.skips ?? PLAIN, fil = sk.left[1] > 0, at0 = fil ? line.left + (line.first ?? 0) : x0 - sk.left[0];
    // (never lines too long to set with these pieces, broken for another text or width: their words ran together)
    // (each line where the page has that row, one past them where the last stands: a caption's hang under its label)
    const from = (li: number) => { const s = line.rows[li - 1] ?? line.rows.at(-1); return !li ? at0 : fil || !s ? line.left : s.x - sk.left[0]; };
    const given = !!all && !!line.breaks && line.breaks.breaks.every((b) => b > 0 && b < all.length)
      && [0, ...line.breaks.breaks].every((a, li, s) => setLine(all, a, s[li + 1] ?? all.length, line.right - from(li), s[li + 1] == null, sk).r > TIGHTEST);
    let k = all && (given ? line.breaks : lines(all, line.right - at0, line.right - from(1), sk, line.passes ?? PASSES));
    // TeX's last pass leaves a line past the edge where nothing else fits; the echo, which may not have a word's
    // hyphenation points yet, takes that word down instead (\emergencystretch as wide as a line)
    const past = !!all && !!k && !given && [0, ...k.breaks].some((a, li, s) => setLine(all, a, s[li + 1] ?? all.length, line.right - from(li), s[li + 1] == null, sk).r < TIGHTEST);
    if (past) k = lines(all!, line.right - at0, line.right - from(1), sk, { ...(line.passes ?? PASSES), emergency: line.right - line.left });
    if (all && k) {
      const starts = [0, ...k.breaks], rows: Flow<P>['rows'] = starts.map((a, li) => {
        const b = starts[li + 1] ?? all.length, slot = li ? line.rows[li - 1] : null, out: (P & { x: number })[] = [];
        // (an overfull line sticks out, as TeX's: its spaces shrunk further ran its words together)
        const l = from(li), set = setLine(all, a, b, line.right - l, b === all.length, sk), r = Math.max(set.r, TIGHTEST), start = l + set.x;
        let x = start;
        for (let j = a; j < b; j++) {
          const q = all[j] as P;
          if (j > a) x += q.gap + r * (r > 0 ? q.st ?? q.gap / 2 : q.sh ?? q.gap / 3);
          out.push({ ...q, x });
          x += q.n;
        }
        // a line broken at a hyphenation point ends with the hyphen
        const end = all[b - 1];
        if (b < all.length && end?.hy && end.hw !== 0) out.push({ gap: 0, n: end.hw ?? 0, t: '-', x } as unknown as P & { x: number });
        return { x: start, from: li ? (slot ? li - 1 : -1) : -2, dy: li && !slot ? line.skip : 0, par: false, out };
      });
      return { rows, freed: line.rows.map((_, i) => i).filter((i) => i >= starts.length - 1) };
    }
    const queue = [...pieces], rows: Flow<P>['rows'] = [{ x: x0, from: -2, dy: 0, par: false, out: [] }], slots: { x: number; from: number }[] = [];
    let ri = 0, x = x0, i = 0, after: number | null = null, sunk = false, gaps = 0, short = false;
    const shrink = line.shrink ?? 0;
    const take = () => { const r = line.rows[ri]!; queue.push(...r.pieces); return { x: r.x, from: ri++ }; };
    // (`fit`) a paragraph typed last (Enter, then its words to the end: no page row after it, no display, no `\\\\`) is set by
    // TeX's total fit like any other, its lines justified, a formula broken at its penalties; greedy where none fits
    const lastPar = pieces.findLastIndex((q) => q.par), tail = line.fit && lastPar > 0 && !line.rows.length ? pieces.slice(lastPar) : null;
    const tailFit = tail && !tail.some((q, j) => q.disp != null || q.brk || j && q.par) ? lines(tail, line.right - line.left - line.indent, line.right - line.left, PLAIN, line.passes ?? PASSES) : null;
    // no line ends before piece `k`: after a `~`, or in a formula but after its relations and binary operators
    const held = (k: number) => { const q = queue[k]!; return !q.par && !q.brk && q.disp == null && !!(q.tie || q.mg && queue[k - 1]?.pen == null); };
    const lay = () => {
      for (; i < queue.length; i++) {
        const q = queue[i]!;
        let r = rows.at(-1)!;
        if (tailFit && i === lastPar) {
          const starts = [0, ...tailFit.breaks];
          starts.forEach((a, li) => {
            const b = starts[li + 1] ?? tail!.length, out: (P & { x: number })[] = [];
            let x = line.left + (li ? 0 : line.indent);
            const ratio = tailFit.ratios[li]!;
            for (let j = a; j < b; j++) {
              const p = tail![j] as P;
              if (j > a) x += p.gap + ratio * (ratio > 0 ? p.st ?? p.gap / 2 : p.sh ?? p.gap / 3);
              out.push({ ...p, x });
              x += p.n;
            }
            const end = tail![b - 1];
            if (b < tail!.length && end?.hy && end.hw !== 0) out.push({ gap: 0, n: end.hw ?? 0, t: '-', x } as unknown as P & { x: number });
            rows.push({ x: line.left + (li ? 0 : line.indent), from: -1, dy: line.skip + (li ? 0 : after ?? line.parskip), par: !li, out });
          });
          sunk = true;
          i = queue.length;
          break;
        }
        const own = q.disp != null || after != null;
        // a piece fits a row with all that is held to it, else they go down together
        let n = q.n, gap = q.gap;
        for (let k = i + 1; k < queue.length && held(k); k++) { n += queue[k]!.gap + queue[k]!.n; gap += queue[k]!.gap; }
        if (own || r.out.length && (q.par || q.brk || !held(i) && n > 0 && x + q.gap + n - shrink * (gaps + gap) > line.right + 0.5)) {
          // a `\\\\` breaks here whatever room is left: a new row at the margin, no indent nor \\parskip, no page row taken
          sunk ||= own || !!q.brk;
          const s = !q.par && !sunk && (slots.shift() ?? (ri < line.rows.length ? take() : null));
          const at = q.disp != null ? (line.left + line.right - q.n) / 2 : line.left + (q.par ? line.indent : 0);
          // TeX's short skips about a display whose row before ends left of it (an empty row after Enter)
          short = q.disp != null && r.out.every((o) => o.x + o.n + (q.pad ?? 0) <= at);
          const dy = line.skip + (short ? q.dshort ?? q.disp! : q.disp ?? after ?? (q.par ? line.parskip : 0));
          rows.push(r = s ? { x: s.x, from: s.from, dy: 0, par: false, out: [] } : { x: at, from: -1, dy, par: !!q.par, out: [] });
          x = r.x - (own ? 0 : q.gap);
          gaps = own ? 0 : -q.gap;
        }
        after = q.disp != null ? (short ? q.bshort ?? q.below : q.below) ?? 0 : null;
        if (own) { r.out.push({ ...q, gap: 0, x }); x += q.n; continue; }
        x += q.gap;
        if (r.out.length) gaps += q.gap;
        r.out.push({ ...q, x });
        x += q.n;
      }
    };
    lay();
    // a row with room takes up the next row's words (one deleted, the rest shorter): their row then waits for overflow
    while (line.pull && !sunk && ri < line.rows.length) {
      const first = line.rows[ri]!.pieces[0];
      if (first && x + first.gap + first.n > line.right + 0.5) break;
      slots.push(take());
      lay();
    }
    // a row past the edge (its spaces shrunk) or broken for the next (justified) ends at the edge: its spaces share it
    rows.forEach((r, j) => {
      const last = r.out.at(-1), next = rows[j + 1];
      if (!last || r.out.length < 2) return;
      const d = line.right - (last.x + last.n), room = r.out.slice(1).reduce((n, q) => n + q.gap, 0);
      if (!room || !(shrink && d < -0.01 || line.justify && j > 0 && next && !next.par && next.out[0]?.disp == null && d > 0)) return;
      let acc = 0;
      for (const q of r.out.slice(1)) { acc += q.gap; q.x += d * acc / room; }
    });
    return { rows, freed: slots.map((s) => s.from) };
  }
  /** How far a centered row moves when it grows by `growth`: half of it, for a row as far from both edges of its line
   * box `box` (more than 4 bp, within 2 bp of each other); else 0. */
  /** Whether the source centers the line at `at`: inside `center`, after `\\centering` in the group or environment in force,
   * or in a caption's text (a one-line caption is centered). `flushleft`, `flushright`, `minipage`, `\\raggedright` and
   * `\\raggedleft` end it. Comments are skipped. The typing echo moves a centered row by half its change. */
  function centeredAt(text: string, at: number): boolean {
    const s = text.slice(0, at).replace(/(^|[^\\])%.*$/gm, (m, a) => a + ' '.repeat(m.length - a.length));
    const stack: { env?: string; on: boolean }[] = [{ on: false }];
    const re = /\\(begin|end)\s*\{([^{}]*)\}|\\(centering|raggedright|raggedleft)(?![A-Za-z@])|\\caption\*?\s*(?:\[[^\]]*\])?\s*\{|\\[{}]|\\[A-Za-z@]+|[{}]/g;
    for (let m; (m = re.exec(s));) {
      const top = stack[stack.length - 1]!, t = m[0];
      if (m[1] === 'begin') stack.push({ env: m[2], on: m[2] === 'center' ? true : /^(flushleft|flushright|minipage|tabular\*?|tabularx|verbatim)$/.test(m[2]!) ? false : top.on });
      else if (m[1] === 'end') { const k = stack.map((f) => f.env).lastIndexOf(m[2]); if (k > 0) stack.length = k; }
      else if (m[3]) top.on = m[3] === 'centering';
      else if (/^\\caption/.test(t)) stack.push({ on: true });
      else if (t === '{') stack.push({ on: top.on });
      else if (t === '}' && stack.length > 1 && !top.env) stack.pop();
    }
    return stack[stack.length - 1]!.on;
  }
  function centered(box: [number, number], row: [number, number], growth: number): number {
    const l = row[0] - box[0], r = box[1] - row[1];
    return l > 4 && Math.abs(l - r) < 2 ? growth / 2 : 0;
  }
  function relaid(row: [number, number, string][], k: number, now: string, width: (s: string) => number): [number, number, string][] {
    const [l, r, was] = row[k]!, scale = width(was) > 0 ? (r - l) / width(was) : 0, d = width(now) * scale - (r - l);
    return row.map(([a, b, t], i) => i < k ? [a, b, t] : i === k ? [a, b + d, now] : [a + d, b + d, t]);
  }
  /** `text` with what `from..to` writes but sets elsewhere or nowhere blanked (offsets kept): a sectioning command's or
   * caption's short title (`\\section[Short]{…}`, set in the contents) and the argument of `\\label` and `\\index`. */
  function unset(text: string, from: number, to: number): string {
    const re = /\\(?:(part|chapter|section|subsection|subsubsection|paragraph|caption)\*?\s*\[|(label|index)\s*\{)/g, cut: [number, number][] = [];
    re.lastIndex = from;
    for (let m; (m = re.exec(text)) && m.index < to;) {
      const open = re.lastIndex - 1, close = text[open] === '[' ? ']' : '}';
      let d = 0, e = -1;
      for (let j = open; j < text.length && j < to + 4096; j++) { if (text[j] === '\\') { j++; continue; } if (text[j] === text[open]) d++; else if (text[j] === close && --d === 0) { e = j; break; } }
      if (e < 0) continue;
      cut.push([m[1] ? open : m.index, e + 1]);
      re.lastIndex = e + 1;
    }
    let out = '', at = 0;
    for (const [a, b] of cut) { out += text.slice(at, a) + ' '.repeat(b - a); at = b; }
    return out + text.slice(at);
  }
  /** The words a paragraph's source `from..to` sets, by offset: runs between spaces (`~` too), commands, braces and
   * math shifts left out; a comment is no word. A word spelled by markup alone (`\\par`, `{}`) sets nothing. */
  function tokens(text: string, from: number, to: number): Tok[] {
    // (split as read: the space in `Stra\\ss e` ends a name, no word)
    const out: Tok[] = [], re = /(?<!\\)%[^\n]*|(?:\\%|[^\s~%])+/g, [read, off] = composed(unset(text, from, to).slice(from, to));
    for (const m of read.matchAll(re)) {
      if (m[0][0] === '%') continue;
      const t = m[0].replace(/\\\\|\\[()[\]]|\\[A-Za-z@]+\*?|\\(?![A-Za-z@])|[{}$^_]/g, '');
      if (t) out.push({ s: from + off[m.index]!, e: from + off[m.index + m[0].length]!, t });
    }
    return out;
  }
  /** Source words `toks` matched to the page's words `words` (both in reading order): per word of the source, the
   * index of the page word that shows it, -1 where none does. Of all matchings in order the one that pairs the most
   * letters: a glyph spelled as a later word (the `x` of `$x_1$ or x`) never takes that word's place, whatever a
   * macro's text, a dropped command or a display's glyphs put between. A word the page hyphenated across rows
   * (`consec-` `tetur`) is its first part, a formula's glyphs (`a` `+` `b`) go with it and stand for no word; one that
   * starts the other (`here.\footnote{A` is `here.A`, the page sets `here.` and the `A` in the footnote) pairs with it.
   * Case aside: TeX sets a `\\MakeUppercase`d title (amsart's) in capitals its source spells in small letters. */
  function aligned(toks: string[], words: string[]): number[] {
    const n = (t: string) => t.normalize('NFKC').replace(/[\u2010-\u2014]/g, '-').toLowerCase(), A = toks.map(n), B = words.map(n), w = B.length + 1;
    /** How many page words from `j` on spell token `a` together: parted by a hyphen at a row's end, or a formula's glyphs. */
    const spell = (a: string, j: number): number => {
      for (let k = j, got = 0; k < B.length; k++) {
        const b = B[k]!, rest = a.slice(got);
        if (b && rest.startsWith(b)) got += b.length;
        else if (b.length > 1 && b.endsWith('-') && rest.startsWith(b.slice(0, -1))) got += b.length - 1;
        else return 0;
        if (got === a.length) return k + 1 - j;
      }
      return 0;
    };
    /** What token `i` and page word `j` pair for: the letters they share (a part of a word half of them), the words taken. */
    const pair = (i: number, j: number): [number, number] => {
      const a = A[i]!, b = B[j]!;
      if (a === b) return [2 * a.length, 1];
      if (a[0] !== b[0]) return [0, 1];
      const k = spell(a, j);
      return k ? [2 * a.length - 1, k] : Math.min(a.length, b.length) >= 3 && (a.startsWith(b) || b.startsWith(a)) ? [Math.min(a.length, b.length), 1] : [0, 1];
    };
    // best[i, j]: the most letters tokens i.. and words j.. pair
    const best = new Int32Array((A.length + 1) * w);
    for (let i = A.length - 1; i >= 0; i--) for (let j = B.length - 1; j >= 0; j--) {
      const [v, k] = pair(i, j);
      best[i * w + j] = Math.max(best[(i + 1) * w + j]!, best[i * w + j + 1]!, v && v + best[(i + 1) * w + j + k]!);
    }
    const out = A.map(() => -1);
    for (let i = 0, j = 0; i < A.length && j < B.length;) {
      const [v, k] = pair(i, j), now = best[i * w + j]!;
      if (v && now === v + best[(i + 1) * w + j + k]!) {
        // (a formula's glyphs are no word to put a caret in: taken, not paired)
        if (k === 1 || B[j]!.endsWith('-') || B[j]!.length >= 3) out[i] = j;
        i++; j += k;
      } else if (now === best[i * w + j + 1]!) j++; else i++;
    }
    return out;
  }
  /** Where each glyph of `glyphs` (one character each, in the order the page sets them) was read in `text`'s `from..to`:
   * the source's characters and control words `[s, e]` paired with them in order, as many equal characters as can be.
   * A control word or a character TeX sets as another (`\\leq`, `-`, a grown `(`) pairs with a symbol only where no
   * equal character does. Null for a glyph with no source of its own (an equation's number, a macro's text), third whether they are the same
   * character (an accented letter and `\\"u`). */
  function glyphsAt(text: string, from: number, to: number, glyphs: string[]): ([number, number, boolean] | null)[] {
    const out: ([number, number, boolean] | null)[] = glyphs.map(() => null), toks: [number, number, string][] = [];
    const re = /(?<!\\)%[^\n]*|\\(?:begin|end|label|cite[a-z]*|[A-Za-z]*ref)\*?\s*\{[^{}]*\}|\\["'`^~=.]\s*(?:\{\\?[A-Za-z]\}|\\?[A-Za-z])|\\[uvHtcdbkr](?:\s+|(?=\{))(?:\{\\?[A-Za-z]\}|\\?[A-Za-z])|\\[A-Za-z@]+|\\[^\n]|[^\s{}$&^_~\\]/gu, src = unset(text, from, to);
    re.lastIndex = from;
    for (let m; (m = re.exec(src)) && m.index < to;) if (!/^(%|\\label|\\(?:begin|end)\s*\{|\\[\\,;:! ]$)/.test(m[0])) toks.push([m.index, m.index + m[0].length, /^\\[{}$&%#_]$/.test(m[0]) ? m[0][1]! : /^\\(?:["'`^~=.]|[uvHtcdbkr][\s{])/.test(m[0]) ? `${m[0].match(/[A-Za-z](?=\}?$)/)![0]}\u0300` : m[0]]);
    const gs = glyphs.map((g) => g.normalize('NFKC').replace(/[\u2010-\u2014\u2212]/g, '-').replace('\u2217', '*').replace('\u2032', "'")), n = toks.length, m = gs.length, W = m + 1;
    if (!n || !m || n * m > 2e7) return out;
    const accented = gs.map((g) => { const d = g.normalize('NFD'); return d.length > 1 ? d[0] : ''; });
    const symbol = gs.map((g) => !/^[A-Za-z0-9]$/.test(g)), best = new Uint16Array((n + 1) * W);
    const pair = (i: number, j: number) => { const t = toks[i]![2]; return t === gs[j] || t[1] === '\u0300' && accented[j] === t[0] ? 8 : /^\\(?!begin|end)/.test(t) ? 2 : symbol[j] && !/^[A-Za-z0-9]$/.test(t) ? 1 : 0; };
    for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) {
      const p = pair(i, j);
      best[i * W + j] = Math.max(best[(i + 1) * W + j]!, best[i * W + j + 1]!, p && p + best[(i + 1) * W + j + 1]!);
    }
    for (let i = 0, j = 0; i < n && j < m;) {
      const p = pair(i, j), b = best[i * W + j]!;
      if (p && b === p + best[(i + 1) * W + j + 1]!) { out[j++] = [toks[i]![0], toks[i]![1], p === 8]; i++; }
      else if (b === best[(i + 1) * W + j]) i++;
      else j++;
    }
    return out;
  }
  /** The offset of LSP position `p` (0-based line, UTF-16 character) in `text`: a character past its line's end is the
   * line's end (LSP's rule), a line past the text its end. */
  function offsetAt(text: string, p: { line: number; character: number }): number {
    let i = 0;
    for (let l = 0; l < p.line; l++) { const n = text.indexOf('\n', i); if (n < 0) return text.length; i = n + 1; }
    const e = text.indexOf('\n', i);
    return Math.min(i + Math.max(0, p.character), e < 0 ? text.length : e);
  }
  /** The words of a paragraph's text in the view, split where math meets text (`$x_{42}$Generally`: `x42`, `Generally`):
   * `math(i)` says whether character `i` is set in math, `cut(i)` whether a gap no character shows stands before it (the
   * fill before a contents line's page). Each a match-like `[word]` with its `index`. */
  function units(text: string, math: (i: number) => boolean, cut: (i: number) => boolean = () => false): (string[] & { index: number })[] {
    return [...text.matchAll(/[\p{L}\p{N}]+/gu)].flatMap((m) => {
      const out: (string[] & { index: number })[] = [];
      for (let s = 0, i = 1; i <= m[0].length; i++) if (i === m[0].length || cut(m.index + i) || math(m.index + i) !== math(m.index + i - 1)) { out.push(Object.assign([m[0].slice(s, i)], { index: m.index + s })); s = i; }
      return out;
    });
  }
  /** Where `now` differs from `was`: the length of their common start (`by` at most, where a change is known to start
   * at the latest), and of their common end after it. */
  function changed(was: string, now: string, by = Infinity): [number, number] {
    let p = 0, q = 0;
    const m = Math.min(was.length, now.length), n = 1 << 12;
    // (block by block first: letter by letter a book took 3 ms, two or three times a key)
    while (p + n <= m && p + n <= by && was.slice(p, p + n) === now.slice(p, p + n)) p += n;
    while (p < m && p < by && was[p] === now[p]) p++;
    while (q + n <= m - p && was.slice(was.length - q - n, was.length - q) === now.slice(now.length - q - n, now.length - q)) q += n;
    while (q < m - p && was[was.length - 1 - q] === now[now.length - 1 - q]) q++;
    return [p, q];
  }
  /** The edits that turn `was` into `now` as whole words, in order: `[from, to, text]` puts `text` for `was`'s
   * `from..to`. The words both share in between (a word-level longest common subsequence of the changed span) stay out,
   * so two places typed since a run are two edits, never one over the words between them. An edit that only inserts or
   * only deletes takes the word before it along (else the one after): each replaces some old text with some new. Null
   * past `max` words a side. */
  function hunks(was: string, now: string, max = 400): [number, number, string][] | null {
    if (was === now) return [];
    const [p, q] = changed(was, now), W = /[\p{L}\p{N}]/u;
    let a = p, e0 = was.length - q, e1 = now.length - q;
    while (a > 0 && W.test(was[a - 1]!)) a--;
    while (e0 < was.length && W.test(was[e0]!)) { e0++; e1++; }
    const toks = (t: string, e: number) => [...t.slice(a, e).matchAll(/\S+/g)].map((m) => ({ s: a + m.index!, e: a + m.index! + m[0].length, t: m[0] }));
    const A = toks(was, e0), B = toks(now, e1);
    if (A.length > max || B.length > max) return null;
    // L[i][j]: the common words of A[i..] and B[j..]
    const L = Array.from({ length: A.length + 1 }, () => new Array<number>(B.length + 1).fill(0));
    for (let i = A.length - 1; i >= 0; i--) for (let j = B.length - 1; j >= 0; j--) L[i]![j] = A[i]!.t === B[j]!.t ? L[i + 1]![j + 1]! + 1 : Math.max(L[i + 1]![j]!, L[i]![j + 1]!);
    const pairs: [number, number][] = [[-1, -1]];
    for (let i = 0, j = 0; i < A.length && j < B.length;) {
      if (A[i]!.t === B[j]!.t) pairs.push([i++, j++]); else if (L[i + 1]![j]! >= L[i]![j + 1]!) i++; else j++;
    }
    pairs.push([A.length, B.length]);
    const runs: number[][] = [];
    for (let k = 1; k < pairs.length; k++) {
      let [i0, j0] = pairs[k - 1]!, [i1, j1] = pairs[k]!;
      i0++; j0++;
      if (i0 === i1 && j0 === j1) continue;
      // one side empty: the shared word before (else after) goes along; one that meets the edit before joins it
      if (i0 === i1 || j0 === j1) { if (k > 1) { i0--; j0--; } else if (i1 < A.length) { i1++; j1++; } else return null; }
      const last = runs.at(-1);
      if (last && last[1]! > i0) { last[1] = i1; last[3] = j1; } else runs.push([i0, i1, j0, j1]);
    }
    return runs.map(([i0, i1, j0, j1]) => [A[i0]!.s, A[i1! - 1]!.e, now.slice(B[j0!]!.s, B[j1! - 1]!.e)]);
  }
  /** The paragraph around offset `at`: from after the blank line before it to the blank line after it, and within the
   * lines between environment edges (a line with `\\begin{` or `\\end{` other than `at`'s own): a float's caption is
   * set apart from the text above the float. */
  function paragraph(text: string, at: number): [number, number] {
    // the nearest blank line before, looked for backwards: a key in a book reads its own paragraph, never the book
    let p0 = 0;
    for (let nl = text.lastIndexOf('\n', at - 1); nl > 0;) { const up = text.lastIndexOf('\n', nl - 1); if (up >= 0 && !/[^ \t]/.test(text.slice(up + 1, nl))) { p0 = nl + 1; break; } nl = up; }
    const after = /\n[ \t]*\n/.exec(text.slice(at));
    let p1 = after ? at + after.index : text.length;
    // an environment's edge or a heading's line bounds it too: TeX sets a heading apart from the text after it
    const edge = /\\(begin|end)\s*\{|\\(part|chapter|(sub)*section|paragraph)\*?\s*[[{]/, l0 = text.lastIndexOf('\n', at - 1) + 1, e0 = text.indexOf('\n', at);
    for (let e = l0 - 1; e > p0;) { const s = text.lastIndexOf('\n', e - 1) + 1; if (edge.test(text.slice(s, e))) { p0 = e + 1; break; } e = s - 1; }
    for (let s = e0 < 0 ? p1 : e0 + 1; s < p1;) { const e = text.indexOf('\n', s), end = e < 0 || e > p1 ? p1 : e; if (edge.test(text.slice(s, end))) { p1 = Math.max(s - 1, at); break; } s = end + 1; }
    // a heading's own line ends it: the text after the heading is the next paragraph
    if (e0 >= 0 && e0 < p1 && HEADING.test(text.slice(l0, e0))) p1 = e0;
    return [p0, p1];
  }
  /** Why the place `r` (`at`, found in `text`) is none to type at in `text` as it stands, '' where it is one: found in
   * another text, no offset of it, or outside what a page is set from (between the preamble's commands, after the end). */
  function placed(text: string, r: { at: number; text: string }): string {
    if (r.text !== text) return 'the text changed while the click was read';
    if (!Number.isInteger(r.at) || r.at < 0 || r.at > text.length) return 'the clicked place was not found';
    const end = [...text.matchAll(/^[^%\n]*?\\end\s*\{document\}/gm)].at(-1), from = preambleEnd(text);
    // (a title is written in the preamble, in its command's argument)
    return r.at < from && !readTo(text, r.at).groups.length || end && r.at >= end.index + end[0].length ? 'no page shows that place of the source' : '';
  }
  const HEADING = /\\(part|chapter|(sub)*section|paragraph)\*?\s*[[{]/;
  /** The part of `paragraph` that stands on rows of its own around `at`: a list's item (`\\item` ends the paragraph
   * before it) or what stands before the first; with where its own text starts, past the `\\item` and its label. */
  function block(text: string, at: number): [number, number, number] {
    const [p, q] = paragraph(text, at);
    let a = p, b = q, from = p;
    for (const m of text.slice(p, q).matchAll(/(?<!\\)%[^\n]*|\\\\|[ \t]*\\item(?![A-Za-z@])[ \t]*(?:\[[^\]]*\][ \t]*)?/g)) {
      if (!/^[ \t]*\\item/.test(m[0])) continue;
      const s = p + m.index;
      if (at <= p + m.index + m[0].indexOf('\\') && s > p) { b = text[s - 1] === '\n' ? s - 1 : s; break; }
      a = s; from = s + m[0].length;
    }
    return [a, b, from];
  }
  /** Where a caret may stand in a word set from `l` to `r`: the boundary before each character and after the last,
   * at `width(prefix)` scaled to the box (`width`: the echo font's), evenly spaced when it measures nothing. */
  function boundaries(text: string, l: number, r: number, width: (s: string) => number): number[] {
    const all = width(text), n = Math.max(1, text.length);
    return [...Array(text.length + 1).keys()].map((i) => all > 0 ? l + (r - l) * width(text.slice(0, i)) / all : l + (r - l) * i / n);
  }
  /** The index of the boundary nearest `x`: a click between two characters goes there, never into a glyph. */
  const boundaryAt = (xs: number[], x: number) => xs.reduce((best, b, i) => Math.abs(b - x) < Math.abs(xs[best]! - x) ? i : best, 0);
  /** `x` (in pixel columns of a word, `ink` each column's darkness) moved to the gap between glyphs nearest it within
   * `reach` columns: the middle of the run of least ink. A font measure puts a boundary near its glyphs' gap, the
   * page's pixels put it there exactly. */
  function inkSnap(x: number, ink: number[], reach: number): number {
    const lo = Math.max(0, Math.ceil(x - reach)), hi = Math.min(ink.length - 1, Math.floor(x + reach));
    if (lo > hi) return x;
    const min = Math.min(...ink.slice(lo, hi + 1));
    let best = x, gap = Infinity;
    for (let c = lo; c <= hi; c++) {
      if (ink[c] !== min) continue;
      let e = c;
      while (e < hi && ink[e + 1] === min) e++;
      const mid = (c + e + 1) / 2;
      if (Math.abs(mid - x) < gap) { gap = Math.abs(mid - x); best = mid; }
      c = e;
    }
    return best;
  }
  /** Where characters `a..b` (inclusive) of a typeset row's text `row` (its spaces left out) stand among a page's
   * words `texts` (in reading order, spaces left out too): `[word, from, to]` per word they cover, by their place in
   * the row, never by their spelling alone. The run is found with as much of its row around it as the page spells
   * the same and only once (math the page writes otherwise, `−` for `-`, stays outside); null where none is unique. */
  const located = new WeakMap<string[], { all: string; starts: number[] }>();
  function locate(texts: string[], row: string, a: number, b: number): [number, number, number][] | null {
    // the words joined and where each starts, once per word list: every run of every row on a page asks with the same list
    let joined = located.get(texts);
    if (!joined) { let n = 0; located.set(texts, joined = { all: texts.join(''), starts: texts.map((t) => (n += t.length) - t.length) }); }
    const { all, starts } = joined;
    for (let reach = 16; reach >= 0; reach = reach ? reach >> 1 : -1) {
      for (const [l, r] of [[reach, reach], [reach, 0], [0, reach]] as const) {
        const lo = Math.max(0, a - l), probe = row.slice(lo, b + 1 + r), at = all.indexOf(probe);
        if (at < 0 || all.indexOf(probe, at + 1) >= 0) continue;
        const from = at + a - lo, to = from + b - a + 1, out: [number, number, number][] = [];
        texts.forEach((t, i) => { const p = Math.max(from, starts[i]!), q = Math.min(to, starts[i]! + t.length); if (p < q) out.push([i, p - starts[i]!, q - starts[i]!]); });
        return out;
      }
    }
    return null;
  }
  /** Boxes cut so that none overlaps another on its row: where two do, the narrower keeps the place and the wider
   * keeps what lies left and right of it. One highlight per spot: an argument's word inside its macro's text. */
  function apart<B extends Flat>(boxes: B[]): B[] {
    const byWidth = [...boxes].sort((a, b) => (a.r - a.l) - (b.r - b.l)), kept: B[] = [];
    for (const b of byWidth) {
      let parts = [b];
      for (const k of kept) {
        if (k.page !== b.page || k.d <= b.t || k.t >= b.d) continue;
        parts = parts.flatMap((p) => k.r <= p.l || k.l >= p.r ? [p] : [{ ...p, r: k.l }, { ...p, l: k.r }].filter((q) => q.r - q.l > 0.5));
      }
      kept.push(...parts);
    }
    return kept;
  }
  /** The index of the word nearest a point: distance across counts less than distance down (a row first). */
  function nearest(words: Word[], x: number, y: number): number {
    let best = -1, score = Infinity;
    words.forEach((w, i) => { const s = Math.max(0, w[1] - x, x - w[3]) + 4 * Math.max(0, w[2] - y, y - w[4]); if (s < score) { score = s; best = i; } });
    return best;
  }
  /** Selected words as one band per row: consecutive words on a baseline merged, the gaps between them covered. */
  function bands(words: Word[]): Flat[] {
    const out: Flat[] = [];
    for (const w of words) {
      const o = out.at(-1);
      if (o && o.page === w[0] && Math.abs(o.d - w[4]) < 1 && w[1] >= o.l) { o.r = Math.max(o.r, w[3]); o.t = Math.min(o.t, w[2]); }
      else out.push({ page: w[0], l: w[1], t: w[2], r: w[3], d: w[4] });
    }
    return out;
  }
  /** Words as the page reads: a space between words of a row, a line break between rows. */
  const joined = (words: Word[]) => bands(words).map((b) => words.filter((w) => w[0] === b.page && Math.abs(w[4] - b.d) < 1 && w[1] >= b.l && w[3] <= b.r).map((w) => w[5]).join(' ')).join('\n');
  /** The node contents of the forest tree around offset `at` (its `\begin` to its `\end` line), in reading order
   * (a level per row, left to right): each `[from, to)` the text after a `[` up to its first `[`, `]` or comma at
   * brace level 0, white space and one pair of outer braces off. Forest sets them all at its `\end`, so SyncTeX
   * names that line for each: the n-th same word on the page is the n-th node spelling it. */
  function treeNodes(text: string, at: number): [number, number][] {
    const b = text.lastIndexOf('\\begin{forest}', at), e = text.indexOf('\\end{forest}', b);
    if (b < 0 || e < 0 || at > e) return [];
    const out: [number, number, number][] = [];
    let depth = 0, group = 0;
    for (let i = b + 14; i < e; i++) {
      const c = text[i];
      if (c === '\\') { i++; continue; }
      if (c === '%') { while (i < e && text[i] !== '\n') i++; continue; }
      if (c === '{') group++; else if (c === '}') group--;
      else if (c === ']' && !group) depth--;
      else if (c === '[' && !group) {
        let j = i + 1, g = 0;
        for (; j < e; j++) { const d = text[j]; if (d === '\\') j++; else if (d === '{') g++; else if (d === '}') g--; else if (!g && (d === '[' || d === ']' || d === ',')) break; }
        let s0 = i + 1, s1 = j;
        while (s0 < s1 && /\s/.test(text[s0]!)) s0++;
        while (s1 > s0 && /\s/.test(text[s1 - 1]!)) s1--;
        if (text[s0] === '{' && text[s1 - 1] === '}') { s0++; s1--; }
        if (s1 > s0) out.push([s0, s1, depth]);
        depth++;
      }
    }
    return out.map((n, k) => [n, k] as const).sort((p, q) => p[0][2] - q[0][2] || p[1] - q[1]).map(([n]) => [n[0], n[1]]);
  }
  /** A key command's arguments from `at` (right after its name): its options, then its braced key argument `arg`,
   * `end` past its closing brace; null while the brace is not closed yet. */
  function keyCall(raw: string, at: number): { arg: string; end: number } | null {
    const m = /^\*?\s*(?:\[[^\]]*\]\s*)*\{([^{}]*)\}/.exec(raw.slice(at));
    return m ? { arg: m[1]!, end: at + m[0].length } : null;
  }
  /** The `\\newlabel{key}{{number}{page}…}` and `\\bibcite{key}{label}` lines of `aux` (the run's own aux files, never
   * LaTeX's): each key's groups. */
  function auxLabels(aux: string[]): { labels: Map<string, string[]>; bib: Map<string, string[]> } {
    const labels = new Map<string, string[]>(), bib = new Map<string, string[]>();
    for (const text of aux) for (const line of text.split('\n')) {
      const m = /^\s*\\(newlabel|bibcite)\s*\{([^{}]*)\}/.exec(line);
      if (!m) continue;
      const value = braced(line.slice(m[0].length))[0];
      if (value == null) continue;
      const parts = braced(value);
      (m[1] === 'newlabel' ? labels : bib).set(m[2]!.trim(), parts.length ? parts : [value]);
    }
    return { labels, bib };
  }
  /** What label `key` names and where, from the run's aux files (`\\newlabel{key}{{number}{page}{title}{anchor}…}`):
   * `Figure 1 · §2 Methodology · p. 1`. The kind is the anchor's counter (hyperref's `figure.1`), else the key's
   * prefix by convention (`fig:`); the section is the last one the aux lists for the contents before the label, the
   * order TeX wrote both in. Empty where the aux names no such label. */
  function labelWhere(aux: string[], key: string): string {
    const KIND: Record<string, string> = { figure: 'Figure', table: 'Table', equation: 'Equation', section: 'Section', subsection: 'Section', subsubsection: 'Section', chapter: 'Chapter', part: 'Part', item: 'Item', page: 'Page' };
    const PREFIX: Record<string, string> = { fig: 'figure', tab: 'table', eq: 'equation', sec: 'section', ssec: 'subsection', chap: 'chapter', ch: 'chapter' };
    let sec = '';
    for (const text of aux) for (const line of text.split('\n')) {
      const toc = /\\contentsline\s*\{(?:chapter|section)\}\{(?:\\numberline\s*\{([^{}]*)\})?([^{}]*)\}/.exec(line);
      if (toc && /\\@writefile\s*\{toc\}/.test(line)) { sec = `§${toc[1] ? `${toc[1]} ` : ''}${toc[2]!.trim()}`; continue; }
      const m = /^\s*\\newlabel\s*\{([^{}]*)\}/.exec(line);
      if (!m || m[1]!.trim() !== key) continue;
      const parts = braced(braced(line.slice(m[0].length))[0] ?? '');
      const counter = /^([a-z]+)\./i.exec(parts[3] ?? '')?.[1] ?? PREFIX[/^([a-z]+):/i.exec(key)?.[1]?.toLowerCase() ?? ''] ?? '';
      const what = KIND[counter] ?? '', num = parts[0] ?? '', own = /section|chapter|part/.test(counter);
      return [what || num ? `${what}${what && num ? ' ' : ''}${num}` : '', own ? (parts[2] ?? '').trim() : sec, parts[1] ? `p. ${parts[1]}` : ''].filter(Boolean).join(' · ');
    }
    return '';
  }
  /** The braced groups `text` starts with, spaces between them skipped. */
  function braced(text: string): string[] {
    const out: string[] = [];
    let i = 0;
    for (;;) {
      while (/\s/.test(text[i] ?? '')) i++;
      if (text[i] !== '{') return out;
      let d = 0, j = i;
      for (; j < text.length; j++) { const c = text[j]; if (c === '\\') j++; else if (c === '{') d++; else if (c === '}' && !--d) break; }
      if (j >= text.length) return out;
      out.push(text.slice(i + 1, j));
      i = j + 1;
    }
  }
  /** What each key command's call set in the run, learned from its typeset rows (`satex/typeset`'s `keys`, `sites`,
   * `origins`) over the source texts they were read from (`textOf`), and the labels of its own aux (`auxLabels`):
   * `calls` the text set per `cmd\0arg`, `shapes` per command which label group it sets and the text around it
   * (`\\eqref`: `(` and `)`), `false` where its calls disagree, `undef` the run's mark of an undefined key. */
  function refFacts(rows: RefRow[], textOf: (path: string) => string | null, aux: string[]): RefFacts {
    const { labels, bib } = auxLabels(aux), calls = new Map<string, string>(), kinds = new Map<string, string>(), defs = new Set<string>();
    const seen = new Map<string, { g: number[]; pre: string; post: string } | false>();
    const linesOf = new Map<string, string[]>(), split = (t: string) => linesOf.get(t) ?? (linesOf.set(t, t.split('\n')), linesOf.get(t)!);
    let undef: string | null = null;
    for (const r of rows) {
      const plain = (r.marked ?? r.detail ?? '').replace(/\uE000\u0006[^\uE001]*\uE001?/gu, '').replace(/[\uE000\uE001]/gu, ''), sites = r.sites ?? [], origins = r.origins ?? [];
      const at = <T extends { at: number }>(xs: T[], i: number) => xs.findLast((x) => x.at <= i);
      // (offsets as playground.js `rowChars` counts them: a math note's class letters and the note marks are none)
      // a character a macro set (the run read it from library or aux code), not the document's own text
      const made = (i: number) => { const o = at(origins, i); return !!o && o.line != null && (o.source ?? 'document') !== 'document'; };
      const uses = (r.keys ?? []).filter((k) => k.role === 'use' || k.role === 'def');
      for (const [a, ks] of Map.groupBy(uses, (k) => k.at)) {
        const nextAt = Math.min(...uses.map((k) => k.at).filter((b) => b > a), plain.length);
        // the call: the reader stands at its closing brace, so the site of the key's first set character ends it
        let s = a;
        while (s < nextAt && !made(s) && /\s/.test(plain[s]!)) s++;
        const site = at(sites, s < nextAt ? s : a), text = site && textOf(site.path ?? r.path ?? '');
        if (!site || text == null) continue;
        const col = (i: number) => { const x = at(sites, i); return x && x.line === site.line ? x.col + i - x.at : -1; };
        const line = split(text)[site.line - 1] ?? '', want = new Set(ks.map((k) => k.key)), end = col(s < nextAt ? s : a);
        const all = [...line.matchAll(/\\([A-Za-z@]+)\*?\s*(?:\[[^\]]*\]\s*)*\{([^{}]*)\}/g)].filter((c) => c[2]!.split(',').some((k) => want.has(k.trim())));
        const call = all.filter((c) => c.index + c[0].length <= end).at(-1) ?? all[0];
        if (!call) continue;
        const [cmd, arg] = [call[1]!, call[2]!];
        // what it set: macro output, and the document's text it read inside the call (an option: `p.~2`), spaces
        // between them too
        const own = (i: number) => made(i) || col(i) > call.index && col(i) <= call.index + call[0].length;
        let e = s;
        while (e < nextAt && (own(e) || /\s/.test(plain[e]!) && e + 1 < nextAt && own(e + 1))) e++;
        const set = plain.slice(s, e).trim();
        if (ks[0]!.role === 'def') { defs.add(cmd); continue; }
        calls.set(`${cmd}\0${arg}`, set);
        kinds.set(cmd, ks[0]!.kind);
        const keys = arg.split(',').map((k) => k.trim()), groups = keys.length === 1 ? (ks[0]!.kind === 'cite' ? bib : labels).get(keys[0]!) : null;
        if (!groups) { if (keys.length === 1 && ks[0]!.kind !== 'cite' && !labels.has(keys[0]!) && set) undef ??= set; continue; }
        // which group the call set, the text around it: candidates kept per command, narrowed by each call
        const was = seen.get(cmd);
        if (was === false) continue;
        const g = groups.map((v, i) => [v, i] as const).filter(([v]) => v && set.includes(v));
        const pick = g.find(([v]) => set.indexOf(v) >= 0);
        if (!pick) { seen.set(cmd, false); continue; }
        const i = set.indexOf(pick[0]), pre = set.slice(0, i), post = set.slice(i + pick[0].length);
        const cand = g.filter(([v]) => set.slice(0, set.indexOf(v)) === pre && set.slice(set.indexOf(v) + v.length) === post).map(([, i]) => i);
        if (!was) seen.set(cmd, { g: cand, pre, post });
        else if (was.pre !== pre || was.post !== post || !was.g.some((x) => cand.includes(x))) seen.set(cmd, false);
        else was.g = was.g.filter((x) => cand.includes(x));
      }
    }
    return { calls, shapes: seen, kinds, defs, labels, bib, undef: undef ?? '??' };
  }
  /** What `\\cmd{arg}` sets as the run would: the run's own text for this call, else its command's shape over the key's
   * label, else the label's first group as a guess (`sure` false), `…` for a key the text labels (`labelled`) that the
   * run has not seen yet, the run's undefined mark for any other key. A `\\label` (a key's definition) sets nothing. */
  function refSet(f: RefFacts, cmd: string, arg: string, labelled: (key: string) => boolean): RefSet {
    // a key not typed yet sets nothing yet
    if (!arg.trim()) return { t: '', sure: true };
    const exact = f.calls.get(`${cmd}\0${arg}`);
    if (exact != null) return { t: exact, sure: true };
    // what kind of key the command reads: as the run recorded its calls, else by its name's convention (`…cite…`,
    // `…ref`); any other key command (a `\\label`, a file's name) sets no text
    const kind = f.kinds.get(cmd) ?? (/cite/i.test(cmd) ? 'cite' : /ref$/i.test(cmd) ? 'ref' : null);
    if (!kind || f.defs.has(cmd)) return { t: '', sure: true };
    const keys = arg.split(',').map((k) => k.trim()), cite = kind === 'cite';
    const values = keys.map((k) => (cite ? f.bib : f.labels).get(k));
    if (keys.length === 1 && values[0]) {
      const shape = f.shapes.get(cmd), g = values[0];
      if (shape && g[shape.g[0]!] != null) return { t: shape.pre + g[shape.g[0]!] + shape.post, sure: shape.g.length === 1 };
      return { t: g[0] ?? '', sure: false };
    }
    if (keys.some(labelled)) return { t: '…', sure: false };
    if (keys.length === 1 && !cite) return { t: f.undef, sure: true };
    // several keys: their labels in the command's shape, a guess (the separator is the style's)
    const shape = f.shapes.get(cmd), first = (v: string[] | undefined) => shape ? v?.[shape.g[0]!] : v?.[0];
    return { t: values.every(Boolean) ? `${shape ? shape.pre : ''}${values.map(first).join(', ')}${shape ? shape.post : ''}` : '?', sure: false };
  }
  /** An environment's arguments after its `\\begin{name}`: brackets and braces (two levels nested), none between. */
  const ENV_ARGS = /(?:\[[^\]]*\]|\{(?:[^{}]|\{(?:[^{}]|\{[^{}]*\})*\})*\})*/y;
  /** The pieces prose `raw` sets, as the echo lays them out: markup dropped, a word split where its context changes. Each
   * piece its text, whether a space stands before it (`gap`, `tie` a `~`, where no line breaks), a blank line (`par`), a `\\\\` (`brk`), and its context `ctx`: the command
   * whose braced argument holds it (`textbf` of `\\textbf{…}`), else the last command before it in its group (`bfseries`
   * of `{\\bfseries …}`: whatever state that command left), else ''. Which font that is the run tells (the playground's `pdfCtxFont`), never a name table.
   * An environment's `\\begin{name}`/`\\end{name}` sets no word (the kernel reads `name` as a csname, ltmiscen.dtx).
   * The first piece has no gap and may be empty, as may the last (the caret's empty word after a space).
   * A control word eats the spaces after it, one line end among them (TeX's state S); one `sym` spells (`\\S`: §)
   * sets that glyph; one it gives a box (`\\TeX` as the run set it) is a piece of its own holding that box. */
  const ITEM_ARGS = /\s*(\[[^\]]*\]\s*)?/y;
  /** Whether `text` ends a row whatever room is left (`\\par`, `\\item`, `\\\\`, a heading, a list's or another
   * block's `\\begin`/`\\end`): TeX never runs a line on over one, nor takes words back across it. */
  const BLOCKS = /\\(?:par|item|chapter|(?:sub)*section|(?:sub)?paragraph)(?![A-Za-z@])|\\\\|\\(?:begin|end)\s*\{(?:itemize|enumerate|description|quote|quotation|center|flushleft|flushright|figure|table)\*?\}/;
  const breaksRow = (text: string) => BLOCKS.test(text);
  function prose(raw: string, refs?: (cmd: string, arg: string) => RefSet, outer: string[] = [], sym?: (name: string) => Spelled): Prose[] {
    const re = /(?<!\\)(%[^\n]*)|(\\\\\*?(?:\s*\[[^\]]*\])?)|\\(?:begin|end)\s*\{[^{}]*\}|\\([A-Za-z@]+)\*?\s*\{|\\([A-Za-z@]+)\*?|\\(?=[^A-Za-z@\s])|[{}$^_]|[\s~]+|[^]/gu;
    // per open group: its context
    // (`outer`: the contexts of the groups `raw` starts in, closed by its unmatched `}`)
    const groups = [{ ctx: '' }, ...outer.map((ctx) => ({ ctx }))], out: Prose[] = [];
    raw = asRead(raw);
    let cur: Prose = { t: '', gap: false, par: false, ctx: groups.at(-1)!.ctx };
    const top = () => groups.at(-1)!, next = (gap: boolean) => { out.push(cur); cur = { t: '', gap, par: false, ctx: top().ctx }; };
    for (let m; (m = re.exec(raw));) {
      const [x, com, brk, arg, cmd] = m;
      // a key's command (`\\label`, `\\ref`, `\\cite[p.~2]`…): its key is a name, never text; what the call sets
      // is what the run set for it (`refs`), nothing while its key is still typed (no closing brace)
      const name = arg ?? cmd;
      if (name && KEYS.test(name)) {
        const call = keyCall(raw, m.index + x.length - (arg ? 1 : 0));
        re.lastIndex = call?.end ?? raw.length;
        const set = call && refs ? refs(name, call.arg) : null;
        if (set?.t) {
          // set in the font around it; one not sure (a guess from the label) is a piece of its own, drawn as one
          if (!set.sure) { if (cur.t) next(false); cur.t = set.t; cur.ctx = top().ctx; cur.dim = true; next(false); }
          else { if (cur.t && cur.ctx !== top().ctx) next(false); if (!cur.t) cur.ctx = top().ctx; cur.t += set.t; }
        }
        continue;
      }
      // an `\\item` starts a row of its own as a paragraph does; its `[label]` is set as the label, never as text
      if (cmd === 'item') {
        if (cur.t || !out.length) next(false);
        cur.par = true;
        ITEM_ARGS.lastIndex = re.lastIndex; ITEM_ARGS.exec(raw); re.lastIndex = ITEM_ARGS.lastIndex;
        continue;
      }
      // `\\\\` (its `*` and `[len]` too) ends the row: the next piece starts the next one (ltspace.dtx `\\@normalcr`)
      if (brk) { if (cur.t || cur.brk || !out.length) next(false); cur.brk = true; continue; }
      // an environment's arguments (`[ht]`, a tabular's `{l>{…}p{3.9cm}r}`) are read by its `\\begin`, never set as text:
      // the brackets and braces right after it
      if (/^\\begin/.test(x)) { ENV_ARGS.lastIndex = re.lastIndex; ENV_ARGS.exec(raw); re.lastIndex = ENV_ARGS.lastIndex; continue; }
      if (com || x[0] === '\\' && !arg && !cmd) continue;
      if (cmd) { const sp = /[ \t]*(?:\n(?![ \t]*\n))?[ \t]*/y; sp.lastIndex = re.lastIndex; sp.exec(raw); re.lastIndex = sp.lastIndex; }
      // a box the run set for the command alone (`\\TeX{}`): it reads no argument, its braces are a group of their own
      const glyph = sym?.(cmd ?? arg ?? ''), boxed = !!glyph && typeof glyph === 'object';
      if (boxed) { if (cur.t) next(false); Object.assign(cur, { t: glyph.t, box: glyph.box, ctx: top().ctx }); next(false); if (arg) groups.push({ ctx: top().ctx }); }
      else if (arg) groups.push({ ctx: arg });
      else if (glyph) { if (cur.t && cur.ctx !== top().ctx) next(false); if (!cur.t) cur.ctx = top().ctx; cur.t += glyph; }
      else if (cmd) top().ctx = cmd;
      else if (x === '{') groups.push({ ctx: top().ctx });
      else if (x === '}') { if (groups.length > 1) groups.pop(); }
      else if (/^[\s~]/.test(x)) {
        if (cur.t || !out.length) next(true);
        else cur.gap = true;
        if (x.includes('~')) cur.tie = true;
        if (/\n[ \t]*\n/.test(x)) cur.par = true;
      } else if (!/^[$^_]$/.test(x)) {
        if (cur.t && cur.ctx !== top().ctx) next(false);
        if (!cur.t) cur.ctx = top().ctx;
        cur.t += x;
      }
    }
    out.push(cur);
    return out;
  }
  /** `text`'s characters `from..to` as runs of prose and math: `kind` '' (prose), 'inline' or 'display', the math's
   * body `b..be` inside its delimiters (to `to` while its closer is not typed yet). Read as scan reads it, from the
   * paragraph's start (no formula spans a blank line): per key, never the whole file. */
  function mathRuns(text: string, from: number, to: number): { s: number; e: number; kind: string; b: number; be: number }[] {
    const marks: Mark[] = [], out: { s: number; e: number; kind: string; b: number; be: number }[] = [];
    let open = scan(text, Math.max(0, text.lastIndexOf('\n\n', from - 1)), from, start()).math, s = from, b = from;
    scan(text, from, to, start(), marks);
    const kind = (m: string) => /^(\$|\\\(|math)$/.test(m) ? 'inline' : 'display';
    const run = (e: number, be: number) => { if (e > s) out.push({ s, e, kind: open ? kind(open) : '', b, be }); s = e; };
    for (const m of marks) {
      const env = /^\\(begin|end)\{(.*)\}$/.exec(m.t);
      const opensMath = /^(\$\$?|\\[([])$/.test(m.t) || env?.[1] === 'begin' && mathEnv(env[2]!);
      if (!open && opensMath) { run(m.s, m.s); open = env ? env[2]! : m.t; b = m.e; }
      else if (open && (m.t === open && m.t[0] === '$' || m.t === { '\\(': '\\)', '\\[': '\\]' }[open] || env?.[1] === 'end' && env[2] === open)) { run(m.e, m.s); open = ''; b = s; }
    }
    run(to, to);
    return out;
  }
  /** The closed display formula of one line whose body holds `at`: opener and closer `s..e`, body `b..be`; else null. */
  function displayAt(text: string, at: number) {
    const q = text.indexOf('\n\n', at), r = mathRuns(text, Math.max(0, text.lastIndexOf('\n\n', at - 1)), q < 0 ? text.length : q).find((x) => x.kind === 'display' && x.b <= at && at <= x.be && x.be < x.e);
    return r && !/\\\\/.test(text.slice(r.b, r.be)) ? r : null;
  }
  /** Whether the change `[p, s]` (changed) that gave `text` reaches over a paragraph break from `at`'s paragraph. Read
   * between the two only: every break of a book searched for took each key 2 ms. */
  function crosses(text: string, [p, s]: [number, number], at: number): boolean {
    const end = text.length - s, lo = Math.min(p, at);
    let from = lo;
    while (from > 0 && /[ \t\n]/.test(text[from - 1]!)) from--;
    return [...text.slice(from, Math.max(at, end)).matchAll(/\n[ \t]*\n/g)].some((m) => { const e = from + m.index + m[0].length; return e <= at ? e > p : e < end; });
  }
  /** The formula in the text (`$…$`, `\\(…\\)`) offset `at` is in or right after, as mathRuns gives it; null where none is. */
  function inlineAt(text: string, at: number) {
    const [p, q] = paragraph(text, at);
    return mathRuns(text, p, q).findLast((x) => x.kind === 'inline' && x.s < at && (at <= x.e || !/\S/.test(text.slice(x.e, at)))) ?? null;
  }
  // the footer typed in the PDF (playground `pdfFootAt`): the call that sets a cell, the page number in it
  /** The text of the last call that sets footer cell `letter` on odd pages (fancyhdr's `\fancyfoot[C]{…}`, `\cfoot{…}`
   * for L, C, R; scrlayer-scrpage's `\cfoot[…]{…}` for i, c, o): `[from, to]` inside its `{…}`, null where none does. */
  function footArg(text: string, pkg: string, letter: string): [number, number] | null {
    const koma = pkg === 'scrlayer-scrpage', re = koma ? new RegExp(`\\\\${letter}foot(?![A-Za-z@])\\*?\\s*(?:\\[[^\\]]*\\])?\\s*\\{`, 'g')
      : /\\(?:fancyfoot|([lcr])foot)(?![A-Za-z@])\s*(?:\[([^\]]*)\])?\s*\{/g;
    // a selector names the cell (or no column) and odd pages (or no side)
    const sel = (t: string) => t.split(',').some((x) => { const u = x.trim().toUpperCase(); return (!/[LCR]/.test(u) || u.includes(letter)) && (!/[EO]/.test(u) || u.includes('O')); });
    let got: [number, number] | null = null;
    for (const m of text.matchAll(re)) {
      if (commented(text, m.index) || !koma && (m[1] ? m[1] !== letter.toLowerCase() : m[2] != null && !sel(m[2]))) continue;
      const open = m.index + m[0].length - 1, e = closing(text, open, '{', '}');
      if (e >= 0) got = [open + 1, e];
    }
    return got;
  }
  /** What Backspace (`back`) or Delete takes in a footer cell at `at`: the page number's command whole (`\thepage`,
   * `\pagemark`, with its `{}` and the space after it), null where none is next to the caret. */
  function footBack(text: string, at: number, back: boolean): [number, number] | null {
    const m = back ? /\\(?:thepage|pagemark)(?:\{\}| ?)$/.exec(text.slice(Math.max(0, at - 16), at)) : /^ ?\\(?:thepage|pagemark)(?![A-Za-z@])(?:\{\}| ?)/.exec(text.slice(at, at + 16));
    if (!m || back && /[A-Za-z@]/.test(text[at] ?? '') && !m[0].endsWith('}') && !m[0].endsWith(' ')) return null;
    return back ? [at - m[0].length, at] : [at, at + m[0].length];
  }
  /** A footer cell's text `t` as set on page `page`: the page number for `\thepage` (`\pagemark`), other commands dropped. */
  const footShown = (t: string, page: string) => t.replace(/\\(?:thepage|pagemark)(?:\{\}|(?![A-Za-z@])\s*)/g, '\u0001').replace(/\\([^A-Za-z@])/g, '$1')
    .replace(/\\[A-Za-z@]+\*?\s*/g, '').replace(/[{}]/g, '').replace(/~/g, ' ').replace(/\u0001/g, page);
  /** The notes (`\\footnote`, `\\footnotetext`, `\\marginpar`) written in `text`'s `from..to`: each its argument's text span. */
  function notes(text: string, from: number, to: number): [number, number][] {
    return [...text.slice(from, to).matchAll(/\\(?:footnote|footnotetext|marginpar)\s*(?:\[[^\]]*\])?\{/g)].flatMap((m) => {
      const c = callAround(text, from + m.index! + m[0].length);
      return c ? [[c.open + 1, c.close] as [number, number]] : [];
    });
  }
  /** The note whose argument holds offset `at` (the innermost), as its text span; null outside one. A note is set at
   * the page's foot (or margin), apart from the paragraph it is written in: the Type caret's paragraph there is the note. */
  function noteAt(text: string, at: number): [number, number] | null {
    for (let c = callAround(text, at); c; c = callAround(text, c.from)) if (LONG.test(c.name)) return [c.open + 1, c.close];
    return null;
  }
  /** Whether a page row of `words` sets note text `arg`: its letters and digits, the note's mark aside, are part of it. */
  function noteRow(arg: string, words: string[]): boolean {
    const flat = (t: string) => t.normalize('NFKC').replace(/\\[A-Za-z@]+/g, '').replace(/[^\p{L}\p{N}]/gu, '');
    const row = flat(words.join('')).replace(/^\d+(?=\D)/, ''), a = flat(arg);
    return row.length >= 3 && a.length >= 3 && a.includes(row);
  }
  /** Where a click on empty page space puts the caret: `rows` the page's lines (`t`, `d`, `base`, `l`, `r` in bp, `line`
   * the 1-based line of `text` SyncTeX sets each from, `words` its page words), `(x, y)` the click. Below a footnote's
   * row: `{kind: 'end', row}`, that row's end. `{kind: 'end' | 'start' | 'near', row}` on
   * or between a paragraph's lines (its end, its start, the nearest word); `{kind: 'new', at, body, caret, ghost}` a
   * new paragraph the first key writes (`body` at `at`, the caret at `caret`): after the paragraph above (a heading's
   * line, a float's `\end`), before the page's first one; `ghost` where its first line starts (`x`, `base`, `h`). */
  function blankPlace(text: string, rows: { t: number; d: number; base: number; l: number; r: number; line: number; words?: Word[] }[], x: number, y: number) {
    const rs = [...rows].sort((a, b) => a.base - b.base);
    if (!rs.length) return null;
    const starts = [0];
    for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) starts.push(i + 1);
    const off = (n: number) => starts[Math.min(Math.max(n, 1), starts.length) - 1]!, lineOf = (n: number) => text.slice(off(n), (starts[n] ?? text.length + 1) - 1);
    // SyncTeX names the line where TeX ended the paragraph: the blank line after it, `\end{document}`: the text's line before
    const src = (n: number) => { while (n > 1 && (!lineOf(n).trim() || /^\s*\\end\s*\{document\}/.test(lineOf(n)))) n--; return n; };
    const heading = (r: { line: number }) => /^\s*\\(part|chapter|(sub)*section|paragraph)\*?\s*[[{]/.test(lineOf(src(r.line)));
    // a float the row is set in: its `\end` line's end
    const floatEnd = (r: { line: number }) => {
      const at = off(src(r.line)), re = /\\(begin|end)\s*\{(figure|table|wrapfigure|wraptable|algorithm)\*?\}/g, open: number[] = [];
      for (const m of text.matchAll(re)) {
        if (m[1] === 'begin') { if (m.index > at) break; open.push(m.index); continue; }
        if (open.pop() != null && m.index >= at && !open.length) { const e = text.indexOf('\n', m.index); return e < 0 ? text.length : e; }
      }
      return -1;
    };
    const para = (r: { line: number }) => paragraph(text, off(src(r.line)));
    const med = (xs: number[], d: number) => xs.length ? xs.sort((p, q) => p - q)[xs.length >> 1]! : d;
    const left = Math.min(...rs.map((r) => r.l)), skip = med(rs.slice(1).map((r, i) => r.base - rs[i]!.base).filter((d) => d > 4 && d < 30), 12);
    const indent = med(rs.map((r) => r.l - left).filter((d) => d > 3 && d < 40), 15);
    const on = rs.find((r) => y >= r.t && y <= r.d);
    if (on) return { kind: x > on.r ? 'end' : x < on.l ? 'start' : 'near', row: rows.indexOf(on), line: src(on.line) };
    const i = rs.findLastIndex((r) => r.d < y), above = rs[i];
    let below = rs[i + 1];
    // a note's row (noteRow): a click below one goes to that row's end, never to a new paragraph in the body
    const note = (r: typeof rs[0]) => { const [a, b] = para(r); return notes(text, a, b).some((n) => noteRow(text.slice(...n), (r.words ?? []).map((w) => w[5]))); };
    const near = (r: typeof rs[0]) => ({ kind: 'near', row: rows.indexOf(r), line: src(r.line) });
    if (!above) {
      // above the page's first line: a new paragraph before it where one starts there (a heading, an indented line)
      if (!(heading(below!) || below!.l - left > 3)) return near(below!);
      const p0 = para(below!)[0];
      return { kind: 'new', at: p0, body: '\n\n', caret: p0, ghost: { x: left + indent, base: below!.base - skip, h: below!.d - below!.t } };
    }
    if (note(above)) return { kind: 'end', row: rows.indexOf(above), line: src(above.line) };
    // the notes under the body text are no part of its paragraph's lines: a click above them is below the body
    if (below && note(below)) below = undefined;
    // between two lines of one paragraph: its nearest line
    const f = floatEnd(above), end = f >= 0 ? f : para(above)[1];
    if (below && f < 0 && !heading(above) && para(below)[0] === para(above)[0]) return near(y - above.d < below.t - y ? above : below);
    // a text line right after it gets a blank line of its own: the new paragraph never runs into it
    const next = /^\n([^\n]*)/.exec(text.slice(end))?.[1] ?? '', body = next.trim() && !/^\s*\\end\b/.test(next) ? '\n\n\n' : '\n\n';
    return { kind: 'new', at: end, body, caret: end + 2, ghost: { x: left + (heading(above) ? 0 : indent), base: above.base + skip, h: above.d - above.t } };
  }
  /** Whether page word `v` stands on the row of word `r`: its baseline; raised by three quarters of its height at most (a word of the row above, set close, is none), narrower than it
   * is tall or of a smaller size (a \\thanks ∗, a footnote's number, an exponent `−1`); or dipped below it by less than a third of the row's height, its top
   * above the baseline (the \\TeX logo's lowered E: `TEXbook` stood on no row and the echo dropped the row's rest). */
  function onRow(v: Word, r: Word): boolean {
    const h = r[4] - r[2];
    return Math.abs(v[4] - r[4]) < 1 || v[4] < r[4] && v[4] > r[2] + h / 4 && (v[3] - v[1] < h || v[4] - v[2] < h * 0.85) || v[4] > r[4] && v[4] - r[4] < h / 3 && v[2] < r[4] - h / 2;
  }
  /** The words of row `line` (in order) from word `w` on, while they follow each other (a gap under 3 em of their
   * height: never another column's or node's words on the same baseline); `back`: from the first of them before `w`. */
  function run(line: Word[], w: Word, back = false): Word[] {
    let i = line.findIndex((v) => v[1] >= w[1] - 0.5);
    const em = 3 * (w[4] - w[2]);
    while (back && i > 0 && line[i]![1] - line[i - 1]![3] < em) i--;
    const out = i < 0 ? [] : [line[i]!];
    for (let j = i + 1; i >= 0 && j < line.length && line[j]![1] - line[j - 1]![3] < em; j++) out.push(line[j]!);
    return out;
  }
  /** Whether `at` stands right after a display formula's closer (`\\]`, `$$`, `\\end{equation*}` and the like). */
  function displayEnd(text: string, at: number): boolean {
    const m = /(\\\]|\$\$|\\end\{([A-Za-z]+)\*?\})[ \t]*$/.exec(text.slice(Math.max(0, at - 40), at));
    return !!m && (!m[2] || self.satexEnv.display(m[2]));
  }
  /** The command whose braced argument holds `at` innermost (`\\textbf{wo|rld}`): its name, start, the `{` and the `}`
   * offsets; null in no argument. Options (`\\textcolor[rgb]{…}`) and earlier arguments are not looked through. */
  function callAround(text: string, at: number) {
    const i = readTo(text, at).groups.at(-1)?.[0], m = i == null ? null : /\\([A-Za-z@]+)\*?$/.exec(text.slice(Math.max(0, i - 64), i));
    if (i == null || !m) return null;
    let e = 0, close = -1;
    for (let j = i; j < text.length && close < 0; j++) { if (text[j] === '\\') { j++; continue; } if (text[j] === '{') e++; else if (text[j] === '}' && --e === 0) close = j; }
    return close < at ? null : { name: m[1]!, from: i - m[0].length, open: i, close };
  }
  /** The text style at `at` as the source sets it: the calls around it (`\textit{`, `\emph{`, `\section{` …) and the
   * switches before it in its group (`\itshape`, `\small`, `\fontsize{14pt}`), the nearest of each kind winning.
   * `size` in pt (normalsize 10), `null` where nothing sets it. The typing echo draws in it until the build lands. */
  const STYLE_CALL: Record<string, Partial<PeStyle>> = { textit: { it: true }, emph: { it: true }, textsl: { it: true }, textbf: { bf: true }, texttt: { tt: true }, textrm: { it: false, bf: false, tt: false }, textup: { it: false }, textmd: { bf: false }, textnormal: { it: false, bf: false, tt: false },
    part: { bf: true, size: 24.88 }, chapter: { bf: true, size: 20.74 }, section: { bf: true, size: 14.4 }, subsection: { bf: true, size: 12 }, subsubsection: { bf: true, size: 10 }, paragraph: { bf: true }, title: { size: 17.28 } };
  const STYLE_SWITCH: Record<string, Partial<PeStyle>> = { itshape: { it: true }, em: { it: true }, slshape: { it: true }, upshape: { it: false }, bfseries: { bf: true }, mdseries: { bf: false }, ttfamily: { tt: true }, rmfamily: { tt: false }, normalfont: { it: false, bf: false, tt: false },
    tiny: { size: 5 }, scriptsize: { size: 7 }, footnotesize: { size: 8 }, small: { size: 9 }, normalsize: { size: 10 }, large: { size: 12 }, Large: { size: 14.4 }, LARGE: { size: 17.28 }, huge: { size: 20.74 }, Huge: { size: 24.88 } };
  type PeStyle = { it: boolean | null; bf: boolean | null; tt: boolean | null; size: number | null };
  function styleAt(text: string, at: number): PeStyle {
    const s: PeStyle = { it: null, bf: null, tt: null, size: null };
    const take = (o: Partial<PeStyle>) => { for (const k of Object.keys(o) as (keyof PeStyle)[]) if (s[k] === null) (s as any)[k] = o[k]; };
    const pt = (v: string) => { const m = /^\s*([\d.]+)\s*(pt|bp|mm|cm|in)?/.exec(v); return m ? +m[1]! * ({ pt: 1, bp: 72.27 / 72, mm: 72.27 / 25.4, cm: 72.27 / 2.54, in: 72.27 } as Record<string, number>)[m[2] ?? 'pt']! : null; };
    let d = 0;
    for (let i = at - 1; i >= Math.max(0, at - 4000); i--) {
      const c = text[i];
      if (text[i - 1] === '\\' && (c === '{' || c === '}')) continue;
      if (c === '}') { d++; continue; }
      if (c === '{') {
        if (d > 0) { d--; continue; }
        const m = /\\([A-Za-z@]+)\*?\s*(?:\[[^\]]*\])?$/.exec(text.slice(Math.max(0, i - 80), i));
        if (m && STYLE_CALL[m[1]!]) take(STYLE_CALL[m[1]!]!);
        continue;
      }
      if (d === 0 && c === '\\') {
        const m = /^\\([A-Za-z]+)/.exec(text.slice(i, i + 24));
        if (m?.[1] === 'fontsize' && s.size === null) s.size = pt(/^\\fontsize\s*\{([^}]*)\}/.exec(text.slice(i, i + 40))?.[1] ?? '');
        else if (m && STYLE_SWITCH[m[1]!]) take(STYLE_SWITCH[m[1]!]!);
        if (m?.[1] === 'begin' && /^\\begin\s*\{document\}/.test(text.slice(i, i + 20))) break;
      }
    }
    return s;
  }
  /** Right at the end of a command's argument leaves the command (the caret after its `}`), Left at its start leaves before
   * it (before its `\\`): the caret's next place, null when `at` is at neither. */
  function leave(text: string, at: number, step: number) {
    const c = callAround(text, at);
    if (!c) return null;
    if (step > 0 && at === c.close) return c.close + 1;
    if (step < 0 && at === c.open + 1) return c.from;
    return null;
  }
  /** Ctrl+Right (`step` 1) or Ctrl+Left (-1) as an editor moves: past the blanks, markup and lines before the next word
   * to that word's end (its start going left). A word is a run of letters and digits the reader sees: `why(from, to)`
   * (pdfWhy) null or math for its first letter, so command names, keys and comments are crossed as markup, never
   * stopped in. No word that way: the caret stays. */
  function wordStep(text: string, at: number, step: number, why: (from: number, to: number) => string | null): number {
    const W = /[\p{L}\p{N}]/u, back = step < 0, char = (i: number) => text[back ? i - 1 : i] ?? '';
    const seen = (i: number) => {
      const k = back ? i - 1 : i;
      if (!W.test(text[k] ?? '')) return false;
      // a letter of a `\name` is code (cheap before the scan `why` makes)
      if (/\\[A-Za-z@]*$/.test(text.slice(Math.max(0, k - 64), k)) && /[A-Za-z@]/.test(text[k]!)) return false;
      const w = why(k, k + 1);
      return !w || /math/.test(w);
    };
    let i = at;
    const end = back ? 0 : text.length, go = () => { i = back ? i - 1 : i + 1; };
    while (i !== end && !seen(i)) go();
    if (i === end) return at;
    // the word: letters only (a run's first letter decided for it), so `bo\textbf{ld}` stops at `bo|`
    while (i !== end && W.test(char(i))) go();
    return i;
  }
  /** The move key event `e` asks for: `by` a char, word, line (its ends), row, view (a screen) or doc (its ends), `dir` -1 or
   * 1; null for another key. On a Mac Cmd takes an arrow to the line's or the document's end. */
  function moveOf(e: { key: string; ctrlKey?: boolean; altKey?: boolean; metaKey?: boolean }, mac = false): { by: string; dir: number } | null {
    const m = /^(?:Arrow(Left|Right|Up|Down)|(Home|End)|Page(Up|Down))$/.exec(e.key), k = m && (m[1] ?? m[2] ?? m[3])!;
    if (!m) return null;
    const cmd = mac && !!e.metaKey, dir = /^(Left|Up|Home)$/.test(k!) ? -1 : 1;
    const by = m[3] ? 'view' : m[2] ? (e.ctrlKey || cmd ? 'doc' : 'line') : /Up|Down/.test(k!) ? (cmd ? 'doc' : 'row') : cmd ? 'line' : e.ctrlKey || e.altKey ? 'word' : 'char';
    return { by, dir };
  }
  /** What stands between two places of the source: a character the reader sees (`T`), a blank (`B`), an opening (`O`)
   * or closing (`C`) brace, bracket or formula, a script's mark (`S`), other markup (`M`), markup that parts the text
   * (`X`: an environment, an item, a row, a cell, a blank line, a comment). */
  type Unit = { s: number; e: number; k: 'T' | 'B' | 'O' | 'C' | 'S' | 'M' | 'X' };
  /** The units of `text` from `from` to `to`, `from` a line's start, and at each one's start whether a caret may stand
   * there. A key call (`\ref{…}`) and a note the caret `at` is not in are one seen unit: the page shows a number. */
  function unitsAt(text: string, from: number, to: number, at: number, keys: [number, number][]): [Unit[], Set<number>] {
    const out: Unit[] = [], free = new Set<number>(), marks: Mark[] = [], st = readTo(text, from), verbs = verbatim(text);
    scan(text, from, to, copy(st), marks);
    let done = from, k = 0;
    const ok = (p: number) => { const why = editable(text, p, p, keys, st); return !why || why === 'it is math'; };
    const advance = (p: number) => { if (p > done) { scan(text, done, p, st); done = Math.max(p, st.last?.e ?? p); } };
    const put = (s: number, e: number, u: Unit['k']) => { out.push({ s, e, k: u }); };
    const gap = (i: number, j: number) => {
      if (i >= j) return;
      advance(i);
      const why = editable(text, i, i, keys, st), seen = !why || why === 'it is math';
      for (let p = i; p < j;) {
        const sp = /^\s+/.exec(text.slice(p, Math.min(j, p + 400)))?.[0].length ?? 0, e = p + (sp || (text.charCodeAt(p) < 128 && !(text.charCodeAt(p + 1) >= 128) ? 1 : Math.max(1, cluster(text, p, false) - p)));
        if (seen) free.add(p);
        put(p, e, sp ? (st.math ? 'M' : 'B') : seen ? 'T' : 'M');
        p = e;
      }
    };
    let p = from;
    for (let n = 0; n < marks.length; n++) {
      const m = marks[n]!;
      if (m.s < p) continue;
      while (verbs[k] && verbs[k]!.to < m.s) k++;
      // blanks of a blank line belong to its unit; the gap before this mark
      gap(p, m.s);
      advance(m.s);
      const math = st.math, here = ok(m.s);
      if (here) free.add(m.s);
      p = m.e;
      if (m.t === 'verb') {
        for (let i = Math.max(from, m.s); i < m.e;) { const e = cluster(text, i, false); free.add(i); put(i, e, 'T'); i = e; }
        free.add(m.e);
        advance(m.e);
        continue;
      }
      const written = writtenEnd(text, m.s);
      if (written > 0) put(m.s, p = written, 'T');
      else if (m.t[0] === '\\') {
        const name = m.t.slice(1);
        const call = (KEYS.test(name) || LONG.test(name)) && /^\*?(?:\s*\[[^[\]]*\])*\s*\{/.exec(text.slice(m.e, m.e + 200));
        let end = -1;
        if (call) for (let j = m.e + call[0].length - 1, d = 0; j < text.length && end < 0; j++) { if (text[j] === '\\') j++; else if (text[j] === '{') d++; else if (text[j] === '}' && --d === 0) end = j + 1; }
        const note = !!call && LONG.test(name), inside = note && at > m.s && at < end;
        if (end > 0 && !inside && !(note && !/[^\s{}]/.test(text.slice(m.e, end)))) p = end, put(m.s, p, 'T');
        else {
          const x = /^\\(?:(?:begin|end)\{|item$|\\$)/.test(m.t), delim = /^\\[()[\]]$/.test(m.t);
          put(m.s, m.e, x ? 'X' : delim ? (/[([]/.test(m.t[1]!) ? 'O' : 'C') : math && !/^\s*[[{]/.test(text.slice(m.e, m.e + 40)) ? 'T' : 'M');
        }
      } else {
        const u: Unit['k'] = m.t === '{' || m.t === '[' ? 'O' : m.t === '}' || m.t === ']' ? 'C' : m.t[0] === '$' ? (math ? 'C' : 'O') : m.t === '_' || m.t === '^' ? 'S' : 'X';
        put(m.s, m.e, u);
      }
      advance(p);
    }
    gap(p, to);
    advance(to);
    if (ok(to)) free.add(to);
    return [out, free];
  }
  /** Where a caret stops in `text` from `a` to `b`, in order: beside a character the reader sees, so on both sides of a
   * brace or a formula's mark; where one construct ends inside another or one opens in another; and in every empty
   * place (`slots`). One rule for both directions, so a key back undoes a key forth. */
  function stops(text: string, a: number, b: number, at: number, keys: [number, number][]): number[] {
    const from = text.lastIndexOf('\n', Math.max(0, a - 300)) + 1, to = Math.min(text.length, b + 300);
    const [list, free] = unitsAt(text, from, to, at, keys), got = new Set<number>();
    // a blank the page shows: seen text before it, braces and commands aside, and no break of the text between
    let text0 = false;
    const seen = list.map((u) => {
      const t = u.k === 'T' || u.k === 'B' && text0;
      if (u.k === 'T') text0 = true; else if (u.k === 'X' || u.k === 'B' && !t) text0 = false;
      return t;
    });
    list.forEach((u, i) => {
      const p = u.s, l = list[i - 1], breaks = u.k === 'X' || /^\s/.test(text[u.s] ?? '');
      if (p < a || p > b || !free.has(p)) return;
      // a construct begins at `u`: its brace or formula, or a command with an argument
      const begins = u.k === 'M' && list[i + 1]?.k === 'O';
      if (seen[i] || seen[i - 1] || (l?.k === 'C' || l?.k === 'O') && (u.k === 'C' || begins) || l?.k === 'C' && (u.k === 'S' || breaks) || l?.k === 'O' && u.k === 'O') got.add(p);
    });
    const last = list.length - 1, end = list[last]?.e;
    if (end != null && end >= a && end <= b && free.has(end) && (seen[last] || list[last]!.k === 'C')) got.add(end);
    for (const s of slots(text, a, b, keys)) got.add(s.p);
    return [...got].sort((x, y) => x - y);
  }
  /** The parts of `text` the page sets, in order: the body, and before it the title's, authors' and date's arguments
   * where the body makes a title of them. */
  function shownParts(text: string): [number, number][] {
    const begin = /\\begin\s*\{document\}/.exec(text);
    if (!begin) return [[0, text.length]];
    const lo = begin.index + begin[0].length, end = text.indexOf('\\end{document}', lo), hi = end < 0 ? text.length : end, out: [number, number][] = [];
    if (/\\(?:maketitle|titlepage)(?![A-Za-z@])/.test(text.slice(lo, hi))) for (const m of text.slice(0, begin.index).matchAll(/^[^%\n]*?\\(?:title|author|date)\s*(?:\[[^\]]*\]\s*)?\{/gm)) {
      let close = -1;
      for (let j = m.index + m[0].length - 1, d = 0; j < begin.index && close < 0; j++) { if (text[j] === '\\') j++; else if (text[j] === '{') d++; else if (text[j] === '}' && !--d) close = j; }
      if (close >= 0) out.push([m.index + m[0].length, close]);
    }
    return [...out, [lo, hi]];
  }
  /** Left (`dir` -1) or Right (1) at `at`: the caret's next stop (`stops`) among the parts the page sets; a caret
   * elsewhere in the preamble walks on from there. `at` where there is none. */
  function step(text: string, at: number, dir: number, keys: [number, number][]): number {
    const parts = shownParts(text), inside = (p: number) => parts.some(([a, b]) => a <= p && p <= b), shown = inside(at);
    const lo = shown ? parts[0]![0] : 0, hi = shown ? parts.at(-1)![1] : text.length;
    // a note the caret is not in stands as its mark, unless it is empty
    const note = noteAt(text, at)?.[0] ?? -1, mine = (p: number) => { const n = noteAt(text, p); return !n || n[0] === note || !/[^\s{}]/.test(text.slice(n[0], n[1]).replace(/^\\[A-Za-z@]+\*?/, '')); };
    for (let room = 200; ; room *= 8) {
      const a = dir > 0 ? at + 1 : Math.max(lo, at - room), b = dir > 0 ? Math.min(hi, at + room) : at - 1;
      const got = a <= b ? stops(text, a, b, at, keys) : [], want = (p: number) => (!shown || inside(p)) && mine(p);
      const p = dir > 0 ? got.find(want) : got.findLast(want);
      if (p != null) return p;
      if (dir > 0 ? b >= hi : a <= lo) return at;
    }
  }
  /** The nearest place past the markup beside `at` in direction `dir` where the reader sees text: before (Left: after) an
   * editable character, at a line's end behind text. Never in a note the caret is not in (its mark stands for it), never
   * from the document's body into its preamble or past its end. The text is read once, token by token. */
  function onward(text: string, at: number, dir: number, keys: [number, number][]): number {
    const begin = /\\begin\s*\{document\}/.exec(text), lo = begin && begin.index + begin[0].length <= at ? begin.index + begin[0].length : 0;
    const end = text.indexOf('\\end{document}', at), hi = end < 0 ? text.length : end, note = noteAt(text, at);
    const row = (p: number) => { const [a, b] = p < at ? [p, at] : [at, p]; return !text.slice(a, b).includes('\n') && /\S/.test(text.slice(text.lastIndexOf('\n', a - 1) + 1, a)); };
    const seen = (p: number, st: Scan, text0: boolean) => {
      const c = dir > 0 ? text[p] : text[p - 1];
      if (c == null || p >= hi && dir > 0 && !row(p)) return false;
      const why = editable(text, p, p, keys, st);
      if (why === 'it is math') return c !== (dir > 0 ? '{' : '}');
      if (why) return false;
      if (c === '\n' || /\s/.test(c) && /^\s*\n/.test(text.slice(p))) return dir > 0 && row(p);
      return /\s/.test(c) ? /\S/.test(text.slice(text.lastIndexOf('\n', p - 1) + 1, p)) : (dir > 0 ? !editable(text, p, p + 1, keys, st) : text0 || !!verbatimAt(text, p));
    };
    const mine = (p: number) => (noteAt(text, p)?.[0] ?? -1) === (note?.[0] ?? -1);
    for (let room = 2000; ; room *= 8) {
      const from = dir > 0 ? at : Math.max(lo, at - room), to = dir > 0 ? hi : at - 1, st = readTo(text, from);
      // `text0`: the character before `p` is text (Left stands behind it)
      const got: number[] = [];
      let text0 = false;
      for (let p = from; p <= to;) {
        if (p !== at && p >= (st.last?.e ?? 0) && seen(p, st, text0)) { if (dir < 0) got.push(p); else if (mine(p)) return p; }
        text0 = dir < 0 && !editable(text, p, p + 1, keys, st);
        scan(text, p, p + 1, st);
        p = Math.max(p + 1, st.last?.e ?? 0);
      }
      const p = got.findLast(mine);
      if (p != null || dir > 0 || from === lo) return p ?? at;
    }
  }
  /** The body's contents between the blanks at its ends (the whole file without one): what a key over everything replaces. */
  function bodyAll(text: string): [number, number] {
    const m = /\\begin\s*\{document\}\s*/.exec(text), end = text.indexOf('\\end{document}'), lo = m ? m.index + m[0].length : 0;
    return [lo, Math.max(lo, text.slice(0, end < 0 ? text.length : end).trimEnd().length)];
  }
  /** The first and the last place of the document in `text` that text is seen at: from the title on where the body sets
   * it, though written before `\\begin{document}`, to the body's last one (the whole file's without a body). */
  function bodyEnds(text: string, keys: [number, number][]): [number, number] {
    const m = /\\begin\s*\{document\}/.exec(text), end = text.indexOf('\\end{document}'), lo = m ? m.index + m[0].length : 0, hi = end < 0 ? text.length : end;
    const own = (p: number, c: number) => p >= lo && p <= hi && /\S/.test(text[c] ?? ' ') && !editable(text, c, c + 1, keys);
    const a = own(lo, lo) ? lo : onward(text, lo, 1, keys), b = own(hi, hi - 1) ? hi : onward(text, hi, -1, keys);
    // no place in it: `onward` stayed at an end
    if (a === lo && !own(lo, lo) || b === hi && !own(hi, hi - 1)) return [lo, lo];
    const title = m && /\\(maketitle|titlepage)(?![A-Za-z@])/.test(text.slice(lo, hi)) ? /^[^%\n]*?\\title\s*(?:\[[^\]]*\]\s*)?\{/m.exec(text.slice(0, m.index)) : null;
    const t = title ? title.index + title[0].length : -1;
    return [t >= 0 && text[t] !== '}' && !editable(text, t, t + 1, keys) ? t : a, b];
  }
  /** Ctrl+B (`textbf`) or Ctrl+I (`textit`) without a selection, as [from, to, text, caret] (the caret from `from`): in such
   * a command's argument at its end the caret leaves after it, at its start before it, in its middle the argument splits
   * (`\\textbf{wo}|\\textbf{rld}`, the caret between, upright); outside one an empty call starts with the caret in it. */
  function toggle(text: string, at: number, cmd: string): [number, number, string, number] {
    const c = callAround(text, at);
    if (c?.name === cmd) {
      if (at === c.close) return [at, at, '', 1];
      if (at === c.open + 1) return [c.from, c.from, '', 0];
      return [at, at, `}\\${cmd}{`, 1];
    }
    return [at, at, `\\${cmd}{}`, cmd.length + 2];
  }
  self.satexPdfEdit = { asRead, block, placed, stops, slots, lineSlot, sideTag, escaped, readTo, listPar, breaksRow, tableOp, tabMove, tabReach, callAround, styleAt, centeredAt, leave, wordStep, step, bodyEnds, bodyAll, moveOf, toggle, onRow, run, displayEnd, displayAt, inlineAt, crosses, offsetAt, units, treeNodes, naming, past, entries, shortTitle, bothTitles, renamed, leaders, checked, grow, key, broken, scan, start, cells, cellStep, rowAfter, verbatim, verbatimAt, nearest, bands, joined, place, extent, textBlock, failNote, room, form, measure, tableShift, respec, halign, HALIGN, padding, gap, widthBp, snapWidth, resized, stepped, plain, editable, spans, sender, typed, pasted, erased, cluster, charStep, readOffset, mathAt, boundaries, boundaryAt, inkSnap, locate, columns, wordAt, argAt, afterCall, callStart, defining, relaid, reflow, displaySpace, prose, refFacts, refSet, auxLabels, hunks, fit, glue, centered, apart, tokens, unset, aligned, glyphsAt, changed, paragraph, mathRuns, footArg, footBack, footShown, blankPlace, notes, noteAt, noteRow, labelWhere, envSpans, lines, rowGlue };
})();

// TikZ nodes moved by drag: where each `\node` and path label stands in the source, and the statement a drag
// rewrites. `at (x,y)` moves keeping its units and digits, a placed node (`right=of a`) gets `xshift`/`yshift`,
// a label on a path gets `pos=`. Lengths are cm in the picture's frame, y up.
declare global {
  /** A coordinate as written: its number, unit ('' is the picture's x or y unit), digits after the point. */
  type TikzLen = { v: number; unit: string; dec: number };
  /** A node of a picture: the statement it stands in (`from`..`to`), its `{…}` line, what places it. */
  interface TikzNode {
    kind: 'node' | 'label'; from: number; to: number; i: number; line: number; name: string | null; text: string;
    at: [TikzLen, TikzLen] | null; placed: boolean; plain: boolean; seg: [string, string] | null; pos: number | null; pic: TikzPic;
    /** Its own options. */
    opts: string[];
  }
  /** A path (`\draw (a) -- (b);`): its statement, its options' place, each segment between two points and where a label goes in it. */
  interface TikzEdge { from: number; to: number; line: number; opts: string[]; segs: TikzSeg[]; pic: TikzPic }
  /** A width argument a drag rewrites: the command (`minipage`, `includegraphics` …), its first line and the line its box
   * ends on, the value's range in the text and the value. */
  type TikzSizer = { kind: string; line: number; end: number; from: number; to: number; value: string };
  /** A path's segment from point `a` to `b`: its operation (`--`, `to`, `|-`, `-|`) at `op`, the keys of a `to[…]`, and `at` where a label goes. */
  type TikzSeg = { a: string; b: string; at: number; op: [number, number]; kind: string; keys: string[] };
  /** A statement's frame: `tf` takes its cm (bare numbers times the units `x`, `y`) to the page's cm from the picture's
   * origin, `[a, b, c, d, e, f]`: (x, y) to (a x + c y + e, b x + d y + f), y up; null with the reason `why` where a key
   * is not followed. `scale` its size factor, `root` the picture's own frame; the keys its `every node/.style` gives each node. */
  type TikzPic = { scale: number; x: number; y: number; tf?: number[] | null; why?: string; root?: TikzFrame; node?: string[]; at?: number; dist?: [number, number]; shape?: boolean; conv?: TikzConv; given?: TikzConv | null };
  /** The node names a text may declare: `names`, and `pre` the stems of names a macro completes (`n\i`). */
  type TikzNames = { names: Set<string>; pre: string[] };
  type TikzFrame = { tf: number[] | null; x: number; y: number; why?: string; shape?: boolean };
  /** A length convention: the unit lengths are written in ('' : the picture's own units) and the decimals they carry. */
  type TikzConv = { unit: string; dec: number };
  /** A move: by a distance (`by`), to a place (`to`, from the origin), or to `pos`. Lengths land on the 0.5 mm grid, `grid`
   * cm an axis where given (0: as is), off it with `free`. */
  type TikzMove = { by?: [number, number]; to?: [number, number]; pos?: number; free?: boolean; grid?: [number, number] };
  /** A box on a page, in bp, y down. */
  type TikzBox = { l: number; t: number; r: number; d: number };
  /** A guide line at `at` across axis `ax` (0: a vertical line at x) from `from` to `to`; a gap: equal spacings along `ax`, each [from, to, cross]. */
  type TikzSnap = { d: [number, number]; guides: { ax: number; at: number; from: number; to: number }[]; gaps: { ax: number; segs: [number, number, number][] }[] };
  /** A shape's name as TikZ spells it (`regular polygon`), `rounded` for `rounded corners`. */
  type TikzShape = string;
  interface Window {
    satexTikzMove: {
      nodes(text: string): TikzNode[]; move(stmt: string, i: number, pic: TikzPic, m: TikzMove): { text: string; label: string; by: [number, number] } | null;
      len(s: string): TikzLen | null; cm(l: TikzLen, unit: number): number; posOn(a: [number, number], b: [number, number], p: [number, number]): number;
      clipped(a: [number, number], ah: [number, number], b: [number, number], bh: [number, number]): [[number, number], [number, number]];
      snap(b: TikzBox, d: [number, number], others: TikzBox[], tol: number): TikzSnap;
      edges(text: string): TikzEdge[];
      shapeOf(n: TikzNode): TikzShape; shape(stmt: string, i: number, pic: TikzPic, to: TikzShape, extra?: string[]): { text: string; library: string | null } | null;
      looks(n: TikzNode): { draw: boolean; fill: boolean }; flip(stmt: string, i: number, pic: TikzPic, key: 'draw' | 'fill'): string | null;
      retext(stmt: string, i: number, text: string): string | null;
      tipOf(e: TikzEdge): string; tip(stmt: string, tip: string): string | null; tipEnds(spec: string): [string, string] | null; tipSpec(start: string, end: string): string;
      tipVary(t: string, flag: string, on: boolean): string | null; tipParts(t: string): { name: string; opts: string[] } | null; label(stmt: string, seg: number, text: string, opts?: string[]): { text: string; at: number } | null;
      SHAPES: [TikzShape, string][]; library(shape: TikzShape): string | null;
      keysAt(stmt: string, i: number): string[] | null; current(stmt: string, i: number, group: string, names?: string[]): string[];
      set(stmt: string, i: number, group: string, add: string[], names?: string[]): string | null;
      segOf(stmt: string, seg: number): TikzSeg | null; route(stmt: string, seg: number, kind: string): string | null;
      bend(stmt: string, seg: number, side: string | null, angle?: number): string | null; inout(stmt: string, seg: number, out: number, into: number): string | null;
      looseness(stmt: string, seg: number, v: number): string | null; segPath(a: [number, number], b: [number, number], g: TikzSeg): [number, number][];
      addEdge(text: string, picAt: number, a: string, b: string, opts?: string): { at: number; text: string } | null;
      named(stmt: string, i: number, name: string): string | null; names(text: string): TikzNames; fresh(used: TikzNames, base: string): string | null;
      onPage(pic: TikzPic, p: [number, number], lin?: boolean): [number, number] | null; fromPage(pic: TikzPic, p: [number, number], lin?: boolean): [number, number] | null;
      bendAdd(stmt: string, seg: number, pt: string): string | null; bendMove(stmt: string, seg: number, pt: string): string | null; isBend(stmt: string, seg: number): boolean;
      bendRemove(stmt: string, seg: number): string | null; bendCurve(stmt: string, seg: number, out: number, into: number): string | null;
      withKeys(stmt: string, i: number, list: string[]): string | null; picOrdinal(text: string, at: number): number; picAt(text: string, k: number): number | null;
      sizers(text: string): TikzSizer[]; snapSize(now: number, line: number, name: string, used: [string, number][]): string;
      picOpts(text: string, picAt: number): { from: number; to: number; keys: string[] } | null; picSet(text: string, picAt: number, group: RegExp, add: string[]): { from: number; to: number; was: string; now: string } | null;
      dependents(text: string, n: TikzNode): { direct: TikzNode[]; all: TikzNode[] };
      relation(b: TikzBox, ref: TikzBox, tol: number, dist: [number, number] | undefined, name: string, conv?: TikzConv, k?: number): string | null;
      placing(b: TikzBox, ref: TikzBox, tol: number, dist: [number, number] | undefined, name: string, conv?: TikzConv, k?: number): { text: string; fix: [number, number] } | null; place(stmt: string, i: number, rel: string): string | null;
      convention(text: string, own?: boolean, strict?: boolean): TikzConv | null; setConvention(c: Partial<TikzConv> | null): void; written(cmv: number, c: TikzConv): string;
      snapAngle(deg: number, step: number): number; angle(stmt: string, i: number): number; unlabel(stmt: string, i: number): string | null;
    };
  }
}
(() => {
  const UNIT: Record<string, number> = { cm: 1, mm: 0.1, in: 2.54, pt: 2.54 / 72.27, bp: 2.54 / 72 };
  /** `2.5cm`, `-3`, `.5in`: a length as written. */
  function len(s: string): TikzLen | null {
    const m = /^\s*([+-]?(?:\d+\.?\d*|\.\d+))\s*(cm|mm|in|pt|bp)?\s*$/.exec(s);
    return m ? { v: +m[1], unit: m[2] ?? '', dec: m[1].split('.')[1]?.length ?? 0 } : null;
  }
  /** A length in cm, `unit` the cm of a bare number. */
  const cm = (l: TikzLen, unit: number) => l.v * (l.unit ? UNIT[l.unit] : unit);
  const GRID = 0.05;
  /** The convention where a text shows none (`conventions.lengths` in satex.yaml, set by the playground). */
  let FALLBACK: TikzConv = { unit: 'cm', dec: 1 };
  const setConvention = (c: Partial<TikzConv> | null) => { FALLBACK = { unit: 'cm', dec: 1, ...(c ?? {}) }; };
  /** The length convention of `text` (a picture's body, a document): the unit most of its lengths carry, with the most
   * decimals one of them has; `own`: bare coordinate pairs count for the picture's units (''). The fallback where none
   * stands (`conventions.lengths`), null with `strict`. Every widget writing a length asks this one resolver. */
  function convention(text: string, own = false, strict = false): TikzConv | null {
    const seen = new Map<string, { n: number; dec: number }>(), add = (u: string, num: string, n = 1) => { const e = seen.get(u) ?? { n: 0, dec: 0 }; seen.set(u, { n: e.n + n, dec: Math.max(e.dec, num.split('.')[1]?.length ?? 0) }); };
    const t = text.replace(/(?<!\\)%.*$/gm, '');
    for (const m of t.matchAll(/(?<![\w.\\])(-?\d*\.?\d+)\s*(cm|mm|pt|in|bp)(?![a-zA-Z])/g)) add(m[2]!, m[1]!);
    if (own) for (const m of t.matchAll(/\(\s*(-?\d*\.?\d+)\s*,\s*(-?\d*\.?\d+)\s*\)/g)) { add('', m[1]!); add('', m[2]!); }
    const best = [...seen].sort((a, b) => b[1].n - a[1].n)[0];
    return best ? { unit: best[0], dec: Math.min(3, Math.max(best[1].dec, best[0] === 'mm' || best[0] === 'pt' ? 0 : 1)) } : strict ? null : own ? bare() : FALLBACK;
  }
  /** A picture without evidence: bare numbers where the fallback is cm (TikZ's unit), else the fallback. */
  const bare = (): TikzConv => (FALLBACK.unit === 'cm' ? { unit: '', dec: FALLBACK.dec } : FALLBACK);
  /** `cmv` cm written in convention `c` (a picture's units are cm here: the caller passes a length). */
  const written = (cmv: number, c: TikzConv) => { const u = c.unit || 'cm', v = +(cmv / UNIT[u]!).toFixed(c.dec); return `${Object.is(v, -0) ? 0 : v}${u}`; };
  /** `c` cm in the unit of `l` (bare: `unit` cm), on a grid of `step` cm (0: as is, to 0.01 mm), with the digits it needs, at least as written. */
  function write(l: TikzLen, c: number, unit: number, step: number): string {
    const per = l.unit ? UNIT[l.unit] : unit, mm = step ? Math.round(c / step) * step : c;
    let need = l.dec;
    while (need < 5 && Math.abs(+(mm / per).toFixed(need) * per - mm) > (step || 0.01) / 10) need++;
    let s = (mm / per).toFixed(need);
    if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '');
    if (l.dec && !s.includes('.')) s += '.';
    while (l.dec && s.split('.')[1].length < l.dec) s += '0';
    return `${/^-0(\.0*)?$/.test(s) ? s.slice(1) : s}${l.unit}`;
  }
  /** The end of the group opened at `i` (`[`, `(`, `{`), braces counted, else -1. */
  function close(t: string, i: number): number {
    const want: Record<string, string> = { '[': ']', '(': ')', '{': '}' }, stack = [want[t[i]]];
    for (let k = i + 1; k < t.length; k++) {
      const c = t[k];
      if (c === '\\') { k++; continue; }
      if (c === '{' || (stack.at(-1) !== '}' && (c === '[' || c === '(') && c === t[i])) stack.push(want[c]);
      else if (c === stack.at(-1)) { stack.pop(); if (!stack.length) return k; }
    }
    return -1;
  }
  /** The comma-separated keys of an option list, braces kept together. */
  function keys(s: string): string[] {
    const out = [''];
    let depth = 0;
    for (const c of s) { if (c === '{') depth++; if (c === '}') depth--; if (c === ',' && !depth) out.push(''); else out[out.length - 1] += c; }
    return out.map((k) => k.trim()).filter(Boolean);
  }
  const PLACED = /^(above|below|left|right)(\s+(left|right))?\s*=.*\bof\b/, SHIFTS = /^[xy]shift\s*=/;
  const ALONG: Record<string, number> = { 'at start': 0, 'very near start': 0.125, 'near start': 0.25, midway: 0.5, 'near end': 0.75, 'very near end': 0.875, 'at end': 1 };
  /** What moves a node's centre off its point: an anchor, a placement, a shift. A turn, a scale or a label leaves it there. */
  const OFFSET = /^(anchor|above|below|left|right|[xy]?shift)\b/;
  /** The parts of statement `s`: each node with its options (`o`: `[`..`]`, else where they go), name, `at`, text. */
  type Part = { kind: 'node' | 'label'; o: [number, number] | null; oAt: number; name: string | null; at: [number, number] | null; t: [number, number]; seg: [string, string] | null; after: boolean };
  function parts(s: string): Part[] {
    const head = /^\s*\\(node|draw|path|fill|filldraw|shade|shadedraw)\b/.exec(s);
    if (!head) return [];
    const out: Part[] = [], points: string[] = [];
    let k = head[0].length, op = false;
    const ws = () => { while (/\s/.test(s[k] ?? '')) k++; };
    /** A node from `k` (past `node`): options, name, `at`, text. */
    const node = (kind: 'node' | 'label', oAt: number) => {
      let o: [number, number] | null = null, name: string | null = null, at: [number, number] | null = null;
      for (;;) {
        ws();
        if (s[k] === '[') { const e = close(s, k); if (e < 0) return null; o = [k, e]; k = e + 1; }
        else if (s[k] === '(') { const e = close(s, k); if (e < 0) return null; name = s.slice(k + 1, e).trim(); k = e + 1; }
        else if (s.startsWith('at', k) && /\s|\(/.test(s[k + 2] ?? '')) { k += 2; ws(); const e = close(s, k); if (e < 0) return null; at = [k, e]; k = e + 1; }
        else if (s[k] === '{') { const e = close(s, k); if (e < 0) return null; const t: [number, number] = [k, e]; k = e + 1; return { kind, o, oAt, name, at, t, seg: null, after: false } as Part; }
        else return null;
      }
    };
    if (head[1] === 'node') { const p = node('node', k); return p ? [p] : []; }
    ws();
    if (s[k] === '[') k = close(s, k) + 1;
    while (k > 0 && k < s.length) {
      ws();
      if (k >= s.length) break;
      if (s.startsWith('--', k) || s.startsWith('|-', k) || s.startsWith('-|', k)) { op = true; k += 2; continue; }
      if (s.startsWith('to', k) && !/[a-z]/i.test(s[k + 2] ?? '')) { op = true; k += 2; ws(); if (s[k] === '[') k = close(s, k) + 1; continue; }
      if (s.startsWith('node', k) && !/[a-z]/i.test(s[k + 4] ?? '')) {
        const oAt = k + 4; k = oAt;
        const p = node('label', oAt);
        if (!p) return out;
        // on the segment it stands in, else the one it follows
        p.after = !op;
        p.seg = op ? [points.at(-1) ?? '', ''] : points.length > 1 ? [points.at(-2)!, points.at(-1)!] : null;
        out.push(p);
        continue;
      }
      if (s[k] === '(' || s.startsWith('+(', k) || s.startsWith('++(', k)) {
        if (s[k] === '+') { op = false; points.push(''); k = s.indexOf('(', k); k = close(s, k) + 1; continue; }
        const e = close(s, k), pt = s.slice(k + 1, e).trim();
        for (const p of out) if (p.seg && p.seg[1] === '' && !p.after) p.seg[1] = pt;
        points.push(pt); op = false; k = e + 1; continue;
      }
      // another operation (`|-`, `circle`, `rectangle`, `..`): the labels before it keep their segments
      op = false; points.push(''); k++;
      while (k < s.length && !/[\s(]/.test(s[k])) k++;
    }
    return out.map((p) => (p.seg && (!p.seg[0] || !p.seg[1]) ? { ...p, seg: null } : p));
  }
  /** The picture options' node keys, node distance and `transform shape`. */
  function picOf(opts: string): TikzPic {
    let node: string[] = [], dist: [number, number] = [1, 1], shape = false;
    for (const kv of keys(opts)) {
      const [k, v = ''] = kv.split('=').map((t) => t.trim());
      if (k === 'every node/.style') node = keys(kv.slice(kv.indexOf('=') + 1).trim().replace(/^\{|\}$/g, ''));
      if (k === 'transform shape') shape = true;
      // `1cm`, or `1cm and 2cm`: vertical, then horizontal
      if (k === 'node distance') { const d = v.split(/\s+and\s+/).map(len); if (d.every(Boolean)) dist = [cm(d[0]!, 1), cm((d[1] ?? d[0])!, 1)]; }
    }
    return { scale: 1, x: 1, y: 1, node, dist, shape };
  }
  const ID = [1, 0, 0, 1, 0, 0];
  /** `m` after `t`: `t` applies first, as TikZ's keys left to right. */
  const mul = (m: number[], t: number[]) => [m[0]! * t[0]! + m[2]! * t[1]!, m[1]! * t[0]! + m[3]! * t[1]!, m[0]! * t[2]! + m[2]! * t[3]!, m[1]! * t[2]! + m[3]! * t[3]!,
    m[0]! * t[4]! + m[2]! * t[5]! + m[4]!, m[1]! * t[4]! + m[3]! * t[5]! + m[5]!];
  /** A frame's matrix; a bare `{ scale, x, y }` scales. */
  const tfOf = (pic: TikzPic) => (pic.tf === undefined ? [pic.scale, 0, 0, pic.scale, 0, 0] : pic.tf);
  /** Point `p` (cm of frame `pic`) on the page in cm from the picture's origin, y up; `lin`: a distance. Null where unknown. */
  function onPage(pic: TikzPic, p: [number, number], lin = false): [number, number] | null {
    const m = tfOf(pic);
    return m && [m[0]! * p[0] + m[2]! * p[1] + (lin ? 0 : m[4]!), m[1]! * p[0] + m[3]! * p[1] + (lin ? 0 : m[5]!)];
  }
  /** Page point `p` in frame `pic`'s cm (`lin`: a distance); null where the frame is unknown or flat. */
  function fromPage(pic: TikzPic, p: [number, number], lin = false): [number, number] | null {
    const m = tfOf(pic), det = m ? m[0]! * m[3]! - m[1]! * m[2]! : 0;
    if (!m || Math.abs(det) < 1e-9) return null;
    const x = p[0] - (lin ? 0 : m[4]!), y = p[1] - (lin ? 0 : m[5]!);
    return [(m[3]! * x - m[2]! * y) / det, (m[0]! * y - m[1]! * x) / det];
  }
  /** The styles a text defines (`name/.style={…}`, appended ones joined), comments blanked. */
  function stylesOf(t: string): Map<string, string> {
    const out = new Map<string, string>();
    for (const m of t.matchAll(/([A-Za-z][\w \-]*?)\s*\/\.(append )?style\s*=\s*\{/g)) {
      const o = m.index! + m[0].length - 1, e = close(t, o), k = m[1]!.trim();
      if (e > 0) out.set(k, `${m[2] ? `${out.get(k) ?? ''},` : ''}${t.slice(o + 1, e)}`);
    }
    return out;
  }
  /** Transform keys TikZ has that no frame here follows. */
  const UNFOLLOWED = /^(reset cm|transform canvas|shift only|scale around|rotate around [xyz]|[xyz]{1,3}\s*(scale|shift) around|turn|z)$/;
  /** Frame `f` after keys `ks` left to right (a picture's, a scope's, a path's), the text's styles expanded: scale,
   * xscale, yscale, rotate, xshift, yshift, shift, xslant, yslant, cm, rotate around, units x and y. A value or key it
   * cannot follow (a macro, an expression, a vector unit) makes the matrix unknown, with the reason. */
  function frame(f: TikzFrame, ks: string[], styles: Map<string, string>, depth = 0): TikzFrame {
    let { tf, x, y, why, shape } = f;
    const num = (v: string) => (/^\s*[+-]?(\d+\.?\d*|\.\d+)\s*$/.test(v) ? +v : NaN);
    /** `(1,2)`, `(1cm,2)`, `(30:2)` in cm: bare numbers in the units. */
    const point = (v: string): [number, number] | null => {
      const m = /^\{?\s*\((.*)\)\s*\}?$/.exec(v.trim()), c = m?.[1]!.split(/[,:]/);
      if (!m || c!.length !== 2) return null;
      if (m[1]!.includes(':')) { const a = num(c![0]!) * Math.PI / 180, r = len(c![1]!); return r && !Number.isNaN(a) ? [cm(r, x) * Math.cos(a), cm(r, y) * Math.sin(a)] : null; }
      const l = c!.map(len);
      return l[0] && l[1] ? [cm(l[0], x), cm(l[1], y)] : null;
    };
    for (const kv of ks) {
      const eq = kv.indexOf('='), k = (eq < 0 ? kv : kv.slice(0, eq)).trim(), v = eq < 0 ? '' : kv.slice(eq + 1).trim(), n = num(v);
      let t: number[] | null | undefined;
      if (k === 'scale' || k === 'xscale' || k === 'yscale') t = Number.isNaN(n) ? null : [k === 'yscale' ? 1 : n, 0, 0, k === 'xscale' ? 1 : n, 0, 0];
      else if (k === 'rotate') { const a = n * Math.PI / 180; t = Number.isNaN(n) ? null : [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 0, 0]; }
      else if (k === 'xshift' || k === 'yshift') { const l = len(v), d = l && cm(l, UNIT.pt!); t = l ? [1, 0, 0, 1, k === 'xshift' ? d! : 0, k === 'yshift' ? d! : 0] : null; }
      else if (k === 'shift') { const p = point(v); t = p && [1, 0, 0, 1, ...p]; }
      else if (k === 'xslant' || k === 'yslant') t = Number.isNaN(n) ? null : k === 'xslant' ? [1, 0, n, 1, 0, 0] : [1, n, 0, 1, 0, 0];
      else if (k === 'cm') { const c = /^\{?([^,]+),([^,]+),([^,]+),([^,]+),(.*?)\}?$/.exec(v), a = c ? c.slice(1, 5).map(num) : [NaN], p = c && point(c[5]!); t = p && !a.some(Number.isNaN) ? [...a, ...p] : null; }
      else if (k === 'rotate around') {
        const m = /^\{?\s*([^:]+):(.*?)\}?$/.exec(v), a = m ? num(m[1]!) * Math.PI / 180 : NaN, p = m && point(m[2]!);
        t = p && !Number.isNaN(a) ? mul(mul([1, 0, 0, 1, ...p], [Math.cos(a), Math.sin(a), -Math.sin(a), Math.cos(a), 0, 0]), [1, 0, 0, 1, -p[0], -p[1]]) : null;
      } else if (k === 'x' || k === 'y') { const l = len(v); if (l) { if (k === 'x') x = cm(l, 1); else y = cm(l, 1); } else t = null; }
      else if (k === 'transform shape') shape = true;
      else if (UNFOLLOWED.test(k)) t = null;
      else if (styles.has(k) && depth < 16) ({ tf, x, y, why, shape } = frame({ tf, x, y, why, shape }, keys(styles.get(k)!.replace(/#1/g, v)), styles, depth + 1));
      if (t === null) { tf = null; why ??= `the key ${kv}`; } else if (t && tf) tf = mul(tf, t);
    }
    return { tf, x, y, why, shape };
  }
  const NONE = new Map<string, string>();
  const PATHS = /^\\(draw|path|fill|filldraw|shade|shadedraw|clip|pattern|useasboundingbox)\b\s*/;
  /** Each statement of the text's pictures, comments blanked: its text `s` from offset `at`, its line, its frame. Scopes
   * (`\begin{scope}[…]`, `{[…] …}` of the scopes library, any environment) are no statements: their keys stack. */
  function stmts(text: string): { s: string; at: number; line: (i: number) => number; pic: TikzPic }[] {
    const t = text.replace(/(?<!\\)%.*$/gm, (c) => ' '.repeat(c.length)), out: { s: string; at: number; line: (i: number) => number; pic: TikzPic }[] = [];
    const line = (i: number) => { let n = 1; for (let k = text.indexOf('\n'); k >= 0 && k < i; k = text.indexOf('\n', k + 1)) n++; return n; };
    const styles = t.includes('style') ? stylesOf(t) : new Map<string, string>();
    for (const m of t.matchAll(/\\begin\{tikzpicture\}/g)) {
      let k = m.index! + m[0].length;
      const end = t.indexOf('\\end{tikzpicture}', k);
      if (end < 0) continue;
      const ws = () => { while (k < end && /\s/.test(t[k]!)) k++; };
      /** The keys of an option list at `k`, `k` past it. */
      const opts = () => { ws(); if (t[k] !== '[') return []; const e = close(t, k); const o = e < 0 ? '' : t.slice(k + 1, e); k = e < 0 ? end : e + 1; return keys(o); };
      const own = opts(), root = frame({ tf: ID, x: 1, y: 1 }, ['every picture', ...own], styles), stack = [root];
      // lengths in its options (`node distance=1.2cm`): the unit of a new shift where its body has none (`x=2cm` is a unit of
      // its coordinates, no length)
      const given = convention(own.filter((o) => !/^[xyz]\s*=/.test(o)).join(','), false, true);
      const base = { ...picOf(own.join(',')), at: m.index, conv: convention(t.slice(k, end), true)!, given };
      const picIn = (f: TikzFrame): TikzPic => ({ ...base, ...f, shape: base.shape || !!f.shape, scale: f.tf ? Math.sqrt(Math.abs(f.tf[0]! * f.tf[3]! - f.tf[1]! * f.tf[2]!)) : 1, root });
      while (k < end) {
        ws();
        if (k >= end) break;
        const env = /^\\(begin|end)\s*\{([^}]*)\}/.exec(t.slice(k, k + 64));
        if (env || t[k] === '{' || t[k] === '}') {
          // a scope opens or closes; an environment's arguments (`{background}`) are no statement
          const open = env ? env[1] === 'begin' : t[k] === '{';
          k += env ? env[0].length : 1;
          if (!open) { if (stack.length > 1) stack.pop(); continue; }
          const ks = opts();
          if (env) for (ws(); t[k] === '{'; ws()) k = close(t, k) + 1 || end;
          stack.push(frame(stack.at(-1)!, env?.[2] === 'scope' ? ['every scope', ...ks] : ks, styles));
          continue;
        }
        const cs = /^\\(tikzset|pgf\w+)\b/.exec(t.slice(k, k + 64));
        if (cs) {
          // a style set or a basic-layer command: no statement; a transform here is one no frame follows
          k += cs[0].length;
          for (ws(); t[k] === '{' || t[k] === '['; ws()) k = close(t, k) + 1 || end;
          if (/^pgf(transform|lowlevel)/.test(cs[1]!)) { const f = stack.at(-1)!; stack[stack.length - 1] = { ...f, tf: null, why: f.why ?? `\\${cs[1]}` }; }
          continue;
        }
        // statements end at `;` outside groups; a loop (its body a group or one statement) stands for many nodes, skipped whole
        const from = k, loop = /^\\foreach\b/.test(t.slice(k, k + 8));
        let e = k, depth = 0;
        if (loop) for (;;) {
          // past `in {list}` (or `in \list`); the body a group, another loop, or one statement
          const l = /\bin\b\s*/g;
          l.lastIndex = e;
          if (!l.exec(t) || l.lastIndex >= end) { e = end; break; }
          k = l.lastIndex;
          k = t[k] === '{' ? close(t, k) + 1 || end : k + (/^\\[A-Za-z@]+/.exec(t.slice(k, k + 64))?.[0].length ?? 0);
          ws();
          if (t[k] === '{') { e = close(t, k); break; }
          if (!/^\\foreach\b/.test(t.slice(k, k + 8))) { for (e = k; e < end && t[e] !== ';'; e++) if ('{[('.includes(t[e]!)) e = close(t, e) < 0 ? end : close(t, e); break; }
          e = k + 8;
        }
        else for (; e < end; e++) { const c = t[e]; if (c === '\\') { e++; continue; } if ('{[('.includes(c!)) depth++; else if ('}])'.includes(c!)) depth--; else if (c === ';' && depth <= 0) break; }
        if (e < 0) e = end;
        k = e + 1;
        if (loop) continue;
        const s = t.slice(from, Math.min(e + 1, end)), path = PATHS.exec(s);
        let f = stack.at(-1)!;
        // a path's own keys transform its points and nodes; a node's own ones only its shape
        if (path && s[path[0].length] === '[') { const o = close(s, path[0].length); if (o > 0) f = frame(f, keys(s.slice(path[0].length + 1, o)), styles); }
        out.push({ s, at: from, line, pic: picIn(f) });
      }
    }
    return out;
  }
  /** Each node and path label of the text's pictures, comments blanked. */
  function nodes(text: string): TikzNode[] {
    return stmts(text).flatMap(({ s, at: k, line, pic }) => parts(s).map((p, i) => {
      const o = p.o ? keys(s.slice(p.o[0] + 1, p.o[1])) : [], xy = p.at ? s.slice(p.at[0] + 1, p.at[1]).split(',') : [];
      const at = xy.length === 2 && len(xy[0]) && len(xy[1]) ? [len(xy[0])!, len(xy[1])!] as [TikzLen, TikzLen] : null;
      const along = o.map((x) => x.startsWith('pos') ? +x.split('=')[1] : ALONG[x]).find((v) => v != null && !Number.isNaN(v));
      return { kind: p.kind, from: k, to: k + s.length, i, line: line(k + p.t[0]), name: p.name, text: s.slice(p.t[0] + 1, p.t[1]), at, placed: o.some((x) => PLACED.test(x)),
        plain: !o.some((x) => OFFSET.test(x)) && (!!at || !p.at), seg: p.seg, pos: p.kind === 'label' ? along ?? (p.after ? 1 : 0.5) : null, pic, opts: o };
    }));
  }
  /** Option list `o` (the text between `[`..`]`) with `drop` keys gone and `set` keys written over or added. */
  function setOpts(o: string, drop: RegExp, set: [string, string][]): string {
    const ks = keys(o).filter((k) => !drop.test(k)), names = (k: string) => k.split('=')[0].trim();
    for (const [n, v] of set) { const j = ks.findIndex((k) => names(k) === n); if (j >= 0) ks[j] = `${n}=${v}`; else ks.push(`${n}=${v}`); }
    return ks.join(', ');
  }
  /** Statement `stmt` with its `i`th node moved by page cm `by` or to page cm `to` from the picture's origin: its text,
   * what the ghost says, `by` the move on the page in cm (`to`: the place written, on the page). Null where its frame cannot say. */
  function move(stmt: string, i: number, pic: TikzPic, m: TikzMove) {
    const p = parts(stmt)[i];
    if (!p) return null;
    const free = !!m.free, step = (j: number) => (free ? 0 : m.grid?.[j] ?? GRID), opts = p.o ? stmt.slice(p.o[0] + 1, p.o[1]) : '';
    /** The statement with options `o` (and `at` text `at`, null to keep). */
    const out = (o: string, at: string | null, label: string, by: [number, number]) => {
      let s = stmt;
      if (at != null) s = p.at ? s.slice(0, p.at[0]) + at + s.slice(p.at[1] + 1) : s.slice(0, p.t[0]) + `at ${at} ` + s.slice(p.t[0]);
      s = p.o ? (o ? s.slice(0, p.o[0] + 1) + o + s.slice(p.o[1]) : s.slice(0, p.o[0]).trimEnd() + s.slice(p.o[1] + 1)) : o ? s.slice(0, p.oAt) + `[${o}]` + s.slice(p.oAt) : s;
      return { text: s, label, by };
    };
    if (m.pos != null) {
      const v = +Math.min(1, Math.max(0, m.pos)).toFixed(free ? 3 : 2);
      return out(setOpts(opts, new RegExp(`^(pos\\s*=|${Object.keys(ALONG).join('|')})`), [['pos', String(v)]]), null, `pos=${v}`, [0, 0]);
    }
    const ks = keys(opts), xy = p.at ? stmt.slice(p.at[0] + 1, p.at[1]).split(',') : [];
    const at = xy.length === 2 && len(xy[0]) && len(xy[1]) ? [len(xy[0])!, len(xy[1])!] : null, units = [pic.x, pic.y];
    // a node's own keys start from the page's frame, its picture's turns and scales under `transform shape`; `off`: where
    // they put its centre from its point, on the page
    const shape = !!pic.shape || [...(pic.node ?? []), ...ks].includes('transform shape'), lin = (d: number[]) => onPage(pic, d as [number, number], true);
    const tf = tfOf(pic), nodeFrame = (list: string[]) => { const b = shape ? tf && [...tf.slice(0, 4), 0, 0] : ID; return b && frame({ tf: b, x: pic.x, y: pic.y }, list, NONE).tf; };
    const off = (list: string[]) => { const f = nodeFrame([...(pic.node ?? []), ...list]); return f && [f[4]!, f[5]!]; };
    if (m.to) {
      // placed anew: the placement and its shifts dropped, `at` in the units written there, else cm
      // no `at` yet: the picture's convention (its own units for bare numbers)
      const kept = ks.filter((k) => !PLACED.test(k) && !SHIFTS.test(k)), o0 = off(kept), to = o0 && fromPage(pic, [m.to[0] - o0[0], m.to[1] - o0[1]]);
      if (!to) return null;
      const cv = pic.conv ?? bare(), z = { v: 0, unit: cv.unit, dec: cv.dec }, l = at ?? [z, z], u = at || !cv.unit ? units : [1, 1];
      const c = to.map((v, j) => write(l[j], v, u[j], step(j))), o = setOpts(kept.join(', '), /$^/, []), q = onPage(pic, [len(c[0])!, len(c[1])!].map((a, j) => cm(a, u[j])) as [number, number])!;
      return out(o, `(${c.join(',')})`, `at (${c.join(',')})`, [q[0] + o0[0]!, q[1] + o0[1]!]);
    }
    const by = at ? fromPage(pic, m.by!, true) : null;
    if (at && by) {
      const c = at.map((a, j) => write(a, cm(a, units[j]) + by[j], units[j], step(j)));
      return out(opts, `(${c.join(',')})`, `at (${c.join(',')})`, lin(c.map((s, j) => cm(len(s)!, units[j]) - cm(at[j], units[j])))!);
    }
    // the shifts that put the centre at page offset `want` from its point: written before the node's own turns and
    // scales where it has some, as written (a bare one is in pt), else new in the unit of the body's lengths, else the
    // options' (else mm); zero goes
    const was = off(ks), want = was && [was[0]! + m.by![0], was[1]! + m.by![1]], P = nodeFrame(pic.node ?? []), R = frame({ tf: ID, x: pic.x, y: pic.y }, ks.filter((k) => !SHIFTS.test(k)), NONE).tf;
    const Pl = P && { ...pic, tf: P }, aim = want && Pl && R && fromPage(Pl, want);
    if (!aim) return null;
    const set: [string, string][] = [], gone: string[] = [], said: string[] = [], s: number[] = [];
    ['xshift', 'yshift'].forEach((n, j) => {
      const k = ks.find((x) => x.split('=')[0].trim() === n), used = pic.conv?.unit ? pic.conv : pic.given, l = (k && len(k.split('=')[1])) || { v: 0, unit: used?.unit || 'mm', dec: used?.dec ?? 0 };
      const v = write(l.unit ? l : { ...l, unit: 'pt' }, aim[j]! - R![4 + j]!, 1, step(j));
      s.push(cm(len(v)!, 1));
      if (cm(len(v)!, 1) === 0) gone.push(n); else { set.push([n, v]); said.push(`${n}=${v}`); }
    });
    const turned = R!.some((v, j) => v !== ID[j]), page = onPage(Pl!, [s[0]! + R![4]!, s[1]! + R![5]!])!;
    const o = turned ? [...set.map(([n, v]) => `${n}=${v}`), ...ks.filter((k) => !SHIFTS.test(k))].join(', ') : setOpts(opts, new RegExp(`^(${gone.join('|') || '$^'})\\s*=`), set);
    return out(o, null, said.join(', ') || 'no shift', [page[0] - was![0]!, page[1] - was![1]!]);
  }
  /** Where `p` projects onto `a`→`b`, as a part of its length. */
  const posOn = (a: [number, number], b: [number, number], p: [number, number]) => { const dx = b[0] - a[0], dy = b[1] - a[1], n = dx * dx + dy * dy; return n ? ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / n : 0; };
  /** The line between two centres cut where it leaves their boxes (half sizes `ah`, `bh`): the path TikZ draws between two nodes. */
  function clipped(a: [number, number], ah: [number, number], b: [number, number], bh: [number, number]): [[number, number], [number, number]] {
    const d = [b[0] - a[0], b[1] - a[1]], exit = (h: [number, number]) => Math.min(d[0] ? h[0] / Math.abs(d[0]) : Infinity, d[1] ? h[1] / Math.abs(d[1]) : Infinity);
    const s = Math.min(0.5, exit(ah)), e = Math.max(0.5, 1 - exit(bh));
    return [[a[0] + s * d[0], a[1] + s * d[1]], [a[0] + e * d[0], a[1] + e * d[1]]];
  }
  /** Box `b` moved by `d` snapped to the `others`: its centre or an edge onto theirs, or its gap to a neighbour onto a gap
   * between two of them, each axis to the nearest within `tol`. The guides and equal gaps (bars 4 bp past the boxes) shown while snapped. */
  function snap(b: TikzBox, d: [number, number], others: TikzBox[], tol: number): TikzSnap {
    const out: [number, number] = [d[0], d[1]], lo = (ax: number, o: TikzBox) => (ax ? o.t : o.l), hi = (ax: number, o: TikzBox) => (ax ? o.d : o.r);
    const at = (ax: number, o: TikzBox) => [lo(ax, o), (lo(ax, o) + hi(ax, o)) / 2, hi(ax, o)];
    const moved = (): TikzBox => ({ l: b.l + out[0], r: b.r + out[0], t: b.t + out[1], d: b.d + out[1] });
    const guides: TikzSnap['guides'] = [], gaps: TikzSnap['gaps'] = [];
    for (const ax of [0, 1]) {
      const m = moved(), x = 1 - ax, cross = (o: TikzBox) => lo(x, o) < hi(x, m) && lo(x, m) < hi(x, o);
      let best: { diff: number; gap?: [number, number, number][] } | null = null;
      // centres and equal gaps before edges: an edge wins only when nearer by a third of the tolerance
      let rank = Infinity;
      const take = (diff: number, gap?: [number, number, number][], edge = false) => { const r = Math.abs(diff) + (edge ? tol / 3 : 0); if (Math.abs(diff) <= tol && r < rank - 1e-6) { best = { diff, gap }; rank = r; } };
      for (const o of others) at(ax, o).forEach((v, i) => at(ax, m).forEach((w, j) => take(v - w, undefined, i !== 1 || j !== 1)));
      // equal spacing: the neighbours in line on this axis, their gaps, and the moved box's gap to its nearest one
      const row = others.filter(cross).sort((p, q) => lo(ax, p) - lo(ax, q)), mid = (o: TikzBox, q: TikzBox) => Math.max(hi(x, o), hi(x, q)) + 4;
      const pairs = row.slice(1).map((q, k) => [row[k], q]).filter(([p, q]) => lo(ax, q) - hi(ax, p) > 0);
      const before = row.filter((o) => hi(ax, o) <= lo(ax, m) + tol).at(-1), after = row.find((o) => lo(ax, o) >= hi(ax, m) - tol);
      for (const [p, q] of pairs) {
        const g = lo(ax, q) - hi(ax, p), seg: [number, number, number] = [hi(ax, p), lo(ax, q), mid(p, q)];
        if (before) take(hi(ax, before) + g - lo(ax, m), [seg, [hi(ax, before), hi(ax, before) + g, mid(before, m)]]);
        if (after) take(lo(ax, after) - g - hi(ax, m), [seg, [lo(ax, after) - g, lo(ax, after), mid(after, m)]]);
      }
      if (!best) continue;
      out[ax] += (best as { diff: number }).diff;
      const gap = (best as { gap?: [number, number, number][] }).gap;
      if (gap) { gaps.push({ ax, segs: gap }); continue; }
      const now = moved();
      for (const w of at(ax, now)) {
        const with_ = others.filter((o) => at(ax, o).some((v) => Math.abs(v - w) < 0.01));
        if (with_.length) guides.push({ ax, at: w, from: Math.min(lo(x, now), ...with_.map((o) => lo(x, o))), to: Math.max(hi(x, now), ...with_.map((o) => hi(x, o))) });
      }
    }
    return { d: out, guides, gaps };
  }
  /** The paths of the text's pictures (`\draw`, `\path` …): their options and each segment from point to point, with where
   * a label (`node[…] {…}`) goes in it, right after its `--` or `to[…]`. */
  function edges(text: string): TikzEdge[] {
    const out: TikzEdge[] = [];
    for (const { s, at, line, pic } of stmts(text)) {
      const e = edgeOf(s);
      if (e?.segs.length) out.push({ from: at, to: at + s.length, line: line(at), opts: e.o ? keys(s.slice(e.o[0] + 1, e.o[1])) : [], segs: e.segs, pic });
    }
    return out;
  }
  /** A path statement's options and segments. */
  function edgeOf(s: string) {
    const head = /^\s*\\(draw|path|fill|filldraw)\b/.exec(s);
    if (!head) return null;
    let k = head[0].length, o: [number, number] | null = null, last = '', op: number | null = null, opAt: [number, number] = [0, 0], kind = '', tkeys: string[] = [];
    const oAt = k, segs: TikzSeg[] = [], ws = () => { while (/\s/.test(s[k] ?? '')) k++; };
    ws();
    if (s[k] === '[') { const e = close(s, k); if (e < 0) return null; o = [k, e]; k = e + 1; }
    while (k > 0 && k < s.length) {
      ws();
      const two = s.slice(k, k + 2);
      if (two === '--' || two === '|-' || two === '-|') { opAt = [k, k + 2]; kind = two; tkeys = []; k += 2; op = k; continue; }
      if (s.startsWith('to', k) && !/[a-z]/i.test(s[k + 2] ?? '')) {
        const a = k; k += 2; ws(); tkeys = [];
        if (s[k] === '[') { const e = close(s, k); if (e < 0) return null; tkeys = keys(s.slice(k + 1, e)); k = e + 1; }
        opAt = [a, k]; kind = 'to'; op = k; continue;
      }
      if (s.startsWith('node', k) && !/[a-z]/i.test(s[k + 4] ?? '')) {
        // past its options, name, `at` and text; a label on the segment goes after it
        k += 4;
        for (;;) { ws(); if (s.startsWith('at', k) && /\s|\(/.test(s[k + 2] ?? '')) { k += 2; ws(); } if (!'[({'.includes(s[k] ?? 'x')) break; const c = s[k]; k = close(s, k) + 1; if (k <= 0) return null; if (c === '{') break; }
        if (op != null) op = k;
        continue;
      }
      if (s[k] === '(') { const e = close(s, k), pt = s.slice(k + 1, e).trim(); if (e < 0) return null; if (op != null && last) segs.push({ a: last, b: pt, at: op, op: opAt, kind, keys: tkeys }); last = pt; op = null; k = e + 1; continue; }
      if (s[k] === ';') break;
      // `+(…)`, `|-`, `circle` …: no point known after it
      last = ''; op = null; k++;
      while (k < s.length && !/[\s(;]/.test(s[k])) k++;
    }
    return { o, oAt, segs };
  }
  /** `stmt` with option list `o` for the part whose options stand at `range`, else go at `oAt`; an empty list goes. */
  const withOpts = (stmt: string, range: [number, number] | null, oAt: number, o: string[]) => {
    const t = o.join(', ');
    return range ? stmt.slice(0, range[0]) + (t ? `[${t}]` : '') + stmt.slice(range[1] + 1) : t ? stmt.slice(0, oAt) + `[${t}]` + stmt.slice(oAt) : stmt;
  };
  /** The shapes the page menu offers, each with its label; `rounded` is `rounded corners` on a rectangle. */
  const SHAPE_LIST: [TikzShape, string][] = [['rectangle', 'Rectangle'], ['rounded', 'Rounded rectangle'], ['circle', 'Circle'], ['ellipse', 'Ellipse'], ['diamond', 'Diamond'],
    ['trapezium', 'Trapezium'], ['semicircle', 'Semicircle'], ['regular polygon', 'Regular polygon'], ['star', 'Star'], ['cylinder', 'Cylinder'], ['rectangle split', 'Rectangle split'],
    ['cloud', 'Cloud'], ['signal', 'Signal'], ['single arrow', 'Single arrow'], ['double arrow', 'Double arrow']];
  /** The TikZ library that declares a shape, when the run has not said (its `load` wins): pgf's manual, Part V. */
  const SHAPE_LIB: Record<string, string> = { ellipse: 'shapes.geometric', diamond: 'shapes.geometric', trapezium: 'shapes.geometric', semicircle: 'shapes.geometric',
    'regular polygon': 'shapes.geometric', star: 'shapes.geometric', cylinder: 'shapes.geometric', 'rectangle split': 'shapes.multipart', cloud: 'shapes.symbols',
    signal: 'shapes.symbols', 'single arrow': 'shapes.arrows', 'double arrow': 'shapes.arrows' };
  const library = (shape: TikzShape) => SHAPE_LIB[shape] ?? null;
  const NAMED = SHAPE_LIST.map(([n]) => n).filter((n) => n !== 'rounded').sort((x, y) => y.length - x.length).join('|');
  const SHAPES = new RegExp(`^(${NAMED}|shape\\s*=.*|rounded corners(\\s*=.*)?|sharp corners)$`);
  /** The keys one shape reads (`regular polygon sides`): they go with it when the shape changes. */
  const SHAPE_KEYS = /^(regular polygon sides|star points|star point (ratio|height)|rectangle split (parts|horizontal)|trapezium (left|right)? ?angle|trapezium stretches( body)?|cylinder uses custom fill|aspect|cloud puffs|cloud puff arc|signal (to|from|pointer angle)|single arrow (head extend|tip angle|head indent)|double arrow (head extend|tip angle|head indent)|shape border rotate)\s*(=|$)/;
  /** A node's shape as its keys and its picture's `every node` say: the last such key wins. */
  function shapeOf(n: TikzNode): TikzShape {
    const k = [...(n.pic.node ?? []), ...n.opts].filter((x) => SHAPES.test(x)).at(-1) ?? '', name = k.replace(/^shape\s*=\s*/, '');
    return name !== 'rectangle' && SHAPE_LIST.some(([s]) => s === name) ? name : /^rounded/.test(k) ? 'rounded' : 'rectangle';
  }
  /** Statement `stmt` with node `i` in shape `to` (`extra`: the keys it reads, `regular polygon sides=5`), and the library it needs, else null. */
  function shape(stmt: string, i: number, pic: TikzPic, to: TikzShape, extra: string[] = []) {
    const p = parts(stmt)[i];
    if (!p) return null;
    const own = (p.o ? keys(stmt.slice(p.o[0] + 1, p.o[1])) : []).filter((k) => !SHAPES.test(k) && !SHAPE_KEYS.test(k)), round = (pic.node ?? []).some((k) => /^rounded corners/.test(k));
    const add = to === 'rectangle' ? (round ? ['sharp corners'] : []) : to === 'rounded' ? (round ? [] : ['rounded corners']) : [to, ...extra];
    // a shape key goes first, as people write it
    return { text: withOpts(stmt, p.o, p.oAt, to === 'rectangle' || to === 'rounded' ? [...own, ...add] : [...add, ...own]), library: library(to) };
  }
  /** Whether a key list draws (`draw`) or fills (`fill`): the last say wins, `none` says no. */
  const says = (ks: string[], key: string) => ks.filter((k) => k.split('=')[0].trim() === key).map((k) => !/=\s*none\s*$/.test(k)).at(-1);
  const looks = (n: TikzNode) => ({ draw: says(n.opts, 'draw') ?? says(n.pic.node ?? [], 'draw') ?? false, fill: says(n.opts, 'fill') ?? says(n.pic.node ?? [], 'fill') ?? false });
  /** Statement `stmt` with node `i`'s frame (`draw`) or fill switched: its own key goes, `key=none` where the picture's style still gives it. */
  function flip(stmt: string, i: number, pic: TikzPic, key: 'draw' | 'fill') {
    const p = parts(stmt)[i];
    if (!p) return null;
    const ks = p.o ? keys(stmt.slice(p.o[0] + 1, p.o[1])) : [], style = says(pic.node ?? [], key) ?? false, on = says(ks, key) ?? style;
    const rest = ks.filter((k) => k.split('=')[0].trim() !== key), want = !on;
    return withOpts(stmt, p.o, p.oAt, want === style ? rest : [...rest, want ? (key === 'fill' ? 'fill=black!10' : 'draw') : `${key}=none`]);
  }
  /** Statement `stmt` with node `i`'s text `text`. */
  function retext(stmt: string, i: number, text: string) {
    const p = parts(stmt)[i];
    return p ? stmt.slice(0, p.t[0] + 1) + text + stmt.slice(p.t[1]) : null;
  }
  /** An arrow tip key: `->`, `<->`, `-Stealth`, `{Latex}-{Latex}`, never a key with a value. */
  const TIP = { test: (k: string) => /^[^=\s]*-[^=\s]*$/.test(k.replace(/\{[^{}]*\}|\[[^\]]*\]/g, 'x')) };
  const tipOf = (e: TikzEdge) => e.opts.filter((k) => TIP.test(k)).at(-1) ?? '';
  /** Path statement `stmt` with arrow tip `tip` (`''`: none, written `-` where a style may give one), after any style. */
  function tip(stmt: string, tip: string) {
    const e = edgeOf(stmt);
    if (!e) return null;
    const ks = e.o ? keys(stmt.slice(e.o[0] + 1, e.o[1])) : [], rest = ks.filter((k) => !TIP.test(k));
    const styled = rest.some((k) => !/^(thick|thin|very thick|ultra thick|semithick|dashed|dotted|densely dashed|loosely dashed|draw|rounded corners)$/.test(k) && !k.includes('='));
    // after a style, which may bring tips of its own (`flow/.style={-Stealth}`): the later key wins
    return withOpts(stmt, e.o, e.oAt, tip ? (styled ? [...rest, tip] : [tip, ...rest]) : styled ? [...rest, '-'] : rest);
  }
  /** `{x}` without its outer braces. */
  const unbrace = (t: string) => { t = t.trim(); return /^\{[^{}]*\}$/.test(t) ? t.slice(1, -1).trim() : t; };
  /** An arrow key's start and end tips, outer braces dropped (`<->`: `<`, `>`; `-{Stealth[open]}`: ``, `Stealth[open]`), null for no tip key. */
  function tipEnds(spec: string): [string, string] | null {
    if (!spec.trim()) return ['', ''];
    let d = 0, cut = -1;
    for (let i = 0; i < spec.length; i++) {
      const c = spec[i]!;
      if ('{['.includes(c)) d++;
      else if ('}]'.includes(c)) d--;
      else if (!d && c === '=') return null;
      else if (!d && c === '-') { if (cut >= 0) return null; cut = i; }
    }
    return cut < 0 ? null : [unbrace(spec.slice(0, cut)), unbrace(spec.slice(cut + 1))];
  }
  /** The arrow key of tips `start` and `end`: braced where a name has spaces or options, `''` for none. */
  function tipSpec(start: string, end: string) {
    const w = (t: string) => (/[\s[\]\-,=]/.test(t.trim()) ? `{${t.trim()}}` : t.trim());
    return start.trim() || end.trim() ? `${w(start)}-${w(end)}` : '';
  }
  /** Tip `t` (`Stealth[open, round]`) with option `flag` (open, round, reversed) on or off; null for a tip of several parts. */
  function tipVary(t: string, flag: string, on: boolean) {
    const m = /^([^[\]]+?)\s*(?:\[([^\]]*)\])?$/.exec(t.trim());
    if (!m) return null;
    const os = (m[2] ?? '').split(',').map((o) => o.trim()).filter((o) => o && o !== flag);
    if (on) os.push(flag);
    return os.length ? `${m[1]}[${os.join(', ')}]` : m[1]!;
  }
  /** Tip `t`'s name and options: `Stealth[open]` is `Stealth`, [`open`]. */
  const tipParts = (t: string) => { const m = /^([^[\]]*?)\s*(?:\[([^\]]*)\])?$/.exec(t.trim()); return m ? { name: m[1]!, opts: (m[2] ?? '').split(',').map((o) => o.trim()).filter(Boolean) } : null; };
  /** Path statement `stmt` with a label `text` on segment `seg` (`node[midway, above] {…}`): the text and the offset of the label's text in it. */
  function label(stmt: string, seg: number, text: string, opts = ['midway', 'above']) {
    const g = edgeOf(stmt)?.segs[seg];
    if (!g) return null;
    const put = ` node${opts.length ? `[${opts.join(', ')}]` : ''} {${text}}`;
    return { text: stmt.slice(0, g.at) + put + stmt.slice(g.at), at: g.at + put.length - 1 - text.length };
  }
  // ---- the page actions' rewrites (actions.ts): one option group of a node, a path or a segment at a time
  /** The keys each option group owns: setting a group drops all of them first. `names`: bare color names (`red`), a color group's too. */
  const GROUP: Record<string, RegExp> = {
    draw: /^(draw|color)\s*=/, fill: /^fill\s*=/, text: /^text\s*=/, font: /^font\s*=/, rotate: /^rotate\s*=/, opacity: /^opacity\s*=/,
    width: /^(ultra thin|very thin|thin|semithick|thick|very thick|ultra thick|line width\s*=.*)$/,
    corners: /^(rounded corners(\s*=.*)?|sharp corners)$/,
    dash: /^(solid|dashed|dotted|densely dashed|loosely dashed|densely dotted|loosely dotted|dash dot|dash dot dot|dash pattern\s*=.*)$/,
    'inner sep': /^inner sep\s*=/, 'minimum width': /^minimum width\s*=/, 'minimum height': /^minimum height\s*=/,
    pos: /^(midway|near start|near end|very near start|very near end|at start|at end|pos\s*=.*)$/,
    // a side, never a placement (`right=of a`)
    side: /^(above|below|left|right)( (left|right))?(\s*=(?!.*\bof\b).*)?$/, sloped: /^sloped$/, auto: /^(auto(\s*=.*)?|swap|')$/,
  };
  /** Groups that exclude each other: a side and `auto` both place a label. */
  const EXCLUDES: Record<string, string[]> = { side: ['auto'], auto: ['side'] };
  /** The option list of part `i` of `stmt` (a node or a label; -1: the path's own) as a range and where a new one goes. */
  function optsOf(stmt: string, i: number): { o: [number, number] | null; oAt: number } | null {
    if (i < 0) { const e = edgeOf(stmt); return e && { o: e.o, oAt: e.oAt }; }
    const p = parts(stmt)[i];
    return p ? { o: p.o, oAt: p.oAt } : null;
  }
  const keysAt = (stmt: string, i: number) => { const r = optsOf(stmt, i); return r ? (r.o ? keys(stmt.slice(r.o[0] + 1, r.o[1])) : []) : null; };
  // `style:box`: the one key `box`, a named style
  const inGroup = (k: string, group: string, names: string[] = []) => GROUP[group]?.test(k) || (group === 'draw' && names.includes(k)) || (group.startsWith('style:') && k === group.slice(6));
  /** The keys of part `i` that group `group` owns, as written. */
  const current = (stmt: string, i: number, group: string, names: string[] = []) => (keysAt(stmt, i) ?? []).filter((k) => inGroup(k, group, names));
  /** `stmt` with part `i`'s option list replaced by `list` as a whole (none: it goes), else null. */
  const withKeys = (stmt: string, i: number, list: string[]) => { const r = optsOf(stmt, i); return r && withOpts(stmt, r.o, r.oAt, list); };
  /** `stmt` with part `i`'s keys of `group` (and those it excludes) replaced by `add` (none: they go), else null. */
  function set(stmt: string, i: number, group: string, add: string[], names: string[] = []) {
    const r = optsOf(stmt, i), ks = keysAt(stmt, i);
    if (!r || !ks) return null;
    const drop = [group, ...(EXCLUDES[group] ?? [])], rest = ks.filter((k) => !drop.some((g) => inGroup(k, g, names)));
    return withOpts(stmt, r.o, r.oAt, [...rest, ...add]);
  }
  /** Segment `seg` of path statement `stmt`. */
  const segOf = (stmt: string, seg: number) => edgeOf(stmt)?.segs[seg] ?? null;
  /** `stmt` with segment `seg`'s operation written `op`. */
  const opSet = (stmt: string, g: TikzSeg, op: string) => stmt.slice(0, g.op[0]) + op + stmt.slice(g.op[1]);
  /** `stmt` with segment `seg` as a straight line (`--`) or a right-angle one (`|-` up or down first, `-|` across first). */
  function route(stmt: string, seg: number, kind: string) {
    const g = segOf(stmt, seg);
    return g && (g.kind === kind && !g.keys.length ? stmt : opSet(stmt, g, kind));
  }
  const CURVE = /^(bend (left|right)(\s*=.*)?|in\s*=.*|out\s*=.*|relative(\s*=.*)?)$/;
  /** `stmt` with segment `seg`'s `to[…]` keys passed through `f`: none left is a straight `--`. */
  function toKeys(stmt: string, seg: number, f: (ks: string[]) => string[]) {
    const g = segOf(stmt, seg);
    if (!g) return null;
    const ks = f(g.kind === 'to' ? g.keys : []);
    return opSet(stmt, g, ks.length ? `to[${ks.join(', ')}]` : g.kind === 'to' && g.keys.length ? '--' : g.kind);
  }
  /** `stmt` with segment `seg` bent to `side` (`left`, `right`; null: straight) by `angle` degrees (30, TikZ's default, unwritten). */
  const bend = (stmt: string, seg: number, side: string | null, angle = 30) =>
    toKeys(stmt, seg, (ks) => [...ks.filter((k) => !CURVE.test(k) && !(side == null && /^looseness\s*=/.test(k))), ...(side ? [angle === 30 ? `bend ${side}` : `bend ${side}=${angle}`] : [])]);
  /** `stmt` with segment `seg` leaving at `out` and entering at `into` degrees. */
  const inout = (stmt: string, seg: number, out: number, into: number) => toKeys(stmt, seg, (ks) => [...ks.filter((k) => !CURVE.test(k)), `out=${out}`, `in=${into}`]);
  /** `stmt` with segment `seg`'s looseness `v` (1, the default, unwritten). */
  const looseness = (stmt: string, seg: number, v: number) => toKeys(stmt, seg, (ks) => [...ks.filter((k) => !/^looseness\s*=/.test(k)), ...(v === 1 ? [] : [`looseness=${v}`])]);
  /** The pictures of `text` (`\begin{tikzpicture}` outside comments): their offsets, in order. A picture's ordinal among
   * them names it across edits above it, where its offset moves. */
  const picStarts = (text: string) => [...text.replace(/(?<!\\)%.*$/gm, (c) => ' '.repeat(c.length)).matchAll(/\\begin\{tikzpicture\}/g)].map((m) => m.index!);
  /** The ordinal of the picture at offset `at`, -1 for none. */
  const picOrdinal = (text: string, at: number) => picStarts(text).indexOf(at);
  /** The offset of picture `k`, null when the text has fewer. */
  const picAt = (text: string, k: number) => picStarts(text)[k] ?? null;
  // ---- box widths a drag on the pages rewrites
  /** Each width argument of `\begin{minipage}{W}`, `\parbox{W}`, `\makebox[W]`, `\framebox[W]`, `\resizebox{W}`,
   * `\includegraphics[width=W]` in `text`: the command, its lines (first to where the box ends), the value's range. */
  function sizers(text: string): TikzSizer[] {
    const out: TikzSizer[] = [], starts = [0];
    for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) starts.push(i + 1);
    const lineOf = (i: number) => { let lo = 0, hi = starts.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; if (starts[m]! <= i) lo = m; else hi = m - 1; } return lo + 1; };
    for (const m of text.matchAll(/\\(begin\{minipage\}|parbox|makebox|framebox|resizebox|includegraphics)(?![a-zA-Z])/g)) {
      if (/(?<!\\)%[^\n]*$/.test(text.slice(starts[lineOf(m.index!) - 1]!, m.index))) continue;
      let k = m.index! + m[0].length;
      const group = (c: string) => { while (/\s/.test(text[k] ?? '')) k++; if (text[k] !== c) return null; const e = close(text, k); if (e < 0) return null; const r: [number, number] = [k + 1, e]; k = e + 1; return r; };
      const kind = m[1]!.replace('begin{minipage}', 'minipage');
      let a: [number, number] | null = null, end = m.index!;
      if (kind === 'minipage' || kind === 'parbox') { group('['); group('['); group('['); a = group('{'); end = kind === 'parbox' ? (group('{')?.[1] ?? k) : Math.max(k, text.indexOf('\\end{minipage}', k)); }
      else if (kind === 'makebox' || kind === 'framebox') { a = group('['); end = group('{')?.[1] ?? k; }
      else if (kind === 'resizebox') { a = group('{'); group('{'); end = group('{')?.[1] ?? k; }
      else { const o = group('['); end = k; const w = o && /(?:^|,)\s*width\s*=\s*([^,]*?)\s*(?=,|$)/.exec(text.slice(o[0], o[1])); if (o && w) { const at = o[0] + w.index! + w[0].length - w[1]!.length; a = [at, at + w[1]!.length]; } }
      if (!a) continue;
      const value = text.slice(a[0], a[1]).trim();
      if (value && value !== '!') out.push({ kind, line: lineOf(m.index!), end: lineOf(end), from: a[0], to: a[1], value });
    }
    return out;
  }
  /** The width a Ctrl drag to `now` bp writes: a share of the line (¼ ⅓ ½ ⅔ ¾ 1, of `name`) or a width the document uses
   * (`used`: written, bp) within 3 mm, else the 5 mm grid in cm. `line`: the bp of `\linewidth`. */
  function snapSize(now: number, line: number, name: string, used: [string, number][]) {
    const MM = 72 / 25.4, FR: [number, string][] = [[1 / 4, '.25'], [1 / 3, '.333'], [1 / 2, '.5'], [2 / 3, '.667'], [3 / 4, '.75'], [1, '']];
    const cands: [string, number][] = [...(line > 0 ? FR.map(([f, t]): [string, number] => [`${t}\\${name}`, f * line]) : []), ...used];
    const best = cands.sort((a, b) => Math.abs(a[1] - now) - Math.abs(b[1] - now))[0];
    if (best && Math.abs(best[1] - now) <= 3 * MM) return best[0];
    return `${+(Math.max(0.5, Math.round(now / MM / 5) * 0.5)).toFixed(1)}cm`;
  }
  // ---- bend points: a coordinate between two segments (`(a) -- (1,2) -- (b)`), added, moved, removed, made a curve
  /** Where segment `seg`'s end point `(b)` stands in `stmt`: its parentheses. */
  function endAt(stmt: string, seg: number): [number, number] | null {
    const g = segOf(stmt, seg);
    if (!g) return null;
    let k = g.at;
    while (/\s/.test(stmt[k] ?? '')) k++;
    const e = stmt[k] === '(' ? close(stmt, k) : -1;
    return e < 0 ? null : [k, e + 1];
  }
  /** `stmt` with bend point `(pt)` (`1.5,2`) in segment `seg`: `(a) -- (pt) -- (b)`; a `to[…]` or right-angle segment is straight to it. */
  function bendAdd(stmt: string, seg: number, pt: string) {
    const g = segOf(stmt, seg);
    if (!g) return null;
    const s = g.kind === '--' ? stmt : opSet(stmt, g, '--'), b = endAt(s, seg);
    return b && `${s.slice(0, b[0])}(${pt}) -- ${s.slice(b[0])}`;
  }
  /** Whether segment `seg` ends in a bend point: a coordinate the next segment starts at. */
  const isBend = (stmt: string, seg: number) => { const gs = edgeOf(stmt)?.segs ?? []; return !!gs[seg + 1] && gs[seg + 1]!.a === gs[seg]!.b && /^[^,]+,[^,]+$/.test(gs[seg]!.b) && !!len(gs[seg]!.b.split(',')[0]!); };
  /** `stmt` with segment `seg`'s end point written `pt`. */
  function bendMove(stmt: string, seg: number, pt: string) {
    const b = endAt(stmt, seg);
    return b && `${stmt.slice(0, b[0])}(${pt})${stmt.slice(b[1])}`;
  }
  /** `stmt` without the bend point ending segment `seg`: the two segments one, the first's operation kept, both labels. */
  function bendRemove(stmt: string, seg: number) {
    const b = endAt(stmt, seg), next = segOf(stmt, seg + 1);
    if (!b || !next || !isBend(stmt, seg)) return null;
    const keep = stmt.slice(next.op[1], next.at).trim();
    return `${stmt.slice(0, b[0])}${keep ? `${keep} ` : ''}${stmt.slice(next.at).replace(/^\s*/, '')}`;
  }
  /** `stmt` with the bend point ending segment `seg` made a curve: one `to[out=…, in=…]` (degrees, TikZ's frame). */
  const bendCurve = (stmt: string, seg: number, out: number, into: number) => { const r = bendRemove(stmt, seg); return r && inout(r, seg, Math.round(out), Math.round(into)); };
  /** The points segment `g` draws from `a` to `b` (page bp, y down), for a hit test: a corner for `|-`/`-|`, a curve sampled for a bend or angles. */
  function segPath(a: [number, number], b: [number, number], g: TikzSeg): [number, number][] {
    if (g.kind === '-|') return [a, [b[0], a[1]], b];
    if (g.kind === '|-') return [a, [a[0], b[1]], b];
    const kv = (n: string) => g.keys.map((k) => k.split('=').map((x) => x.trim())).find(([k]) => k === n), bent = g.keys.map((k) => /^bend (left|right)(?:\s*=\s*(.*))?$/.exec(k)).find(Boolean);
    const out = kv('out'), into = kv('in');
    if (!bent && !(out && into)) return [a, b];
    // in TikZ's frame, y up: `to` leaves at `out`, enters at `in`, its controls 0.3915 × the distance × looseness away
    const d = [b[0] - a[0], a[1] - b[1]], dir = Math.atan2(d[1], d[0]) * 180 / Math.PI, th = bent ? +(bent[2] ?? 30) : 0;
    const o = bent ? dir + (bent[1] === 'left' ? th : -th) : +out![1], i = bent ? dir + 180 - (bent[1] === 'left' ? th : -th) : +into![1];
    const L = 0.3915 * Math.hypot(d[0], d[1]) * (+(kv('looseness')?.[1] ?? 1) || 1), r = (deg: number) => deg * Math.PI / 180;
    const c1 = [a[0] + L * Math.cos(r(o)), a[1] - L * Math.sin(r(o))], c2 = [b[0] + L * Math.cos(r(i)), b[1] - L * Math.sin(r(i))];
    return Array.from({ length: 17 }, (_, k) => { const t = k / 16, u = 1 - t; return [0, 1].map((j) => u * u * u * a[j] + 3 * u * u * t * c1[j] + 3 * u * t * t * c2[j] + t * t * t * b[j]) as [number, number]; });
  }
  /** Where `\draw[opts] (a) -- (b);` goes in the picture at `picAt`: its own line before `\end{tikzpicture}`, indented as the statement before. */
  function addEdge(text: string, picAt: number, a: string, b: string, opts = '->') {
    const end = text.indexOf('\\end{tikzpicture}', picAt);
    if (end < 0) return null;
    const stmt = `\\draw${opts ? `[${opts}]` : ''} (${a}) -- (${b});`, ls = text.lastIndexOf('\n', end - 1) + 1;
    if (text.slice(ls, end).trim()) return { at: end, text: `${stmt} ` };
    const prev = text.slice(text.lastIndexOf('\n', ls - 2) + 1, ls - 1), lead = /^\s*/.exec(prev)![0];
    return { at: ls, text: `${/\\begin\{tikzpicture\}/.test(prev) ? `${lead}  ` : lead}${stmt}\n` };
  }
  /** `stmt` with node `i` named `name` (a path end needs one), as it was when it has a name. */
  function named(stmt: string, i: number, name: string) {
    const p = parts(stmt)[i];
    if (!p) return null;
    if (p.name) return stmt;
    const at = p.o ? p.o[1] + 1 : p.oAt;
    return `${stmt.slice(0, at)} (${name})${stmt.slice(at)}`;
  }
  /** Every name the text may give a node or coordinate, comments blanked: `(name)` and `(name.anchor)` anywhere (nodes,
   * coordinates, pics, points inside paths), `name=`, `alias=`. A name a macro completes (`node (n\i)` in a loop)
   * keeps its stem. More than declared is fine: the names are only avoided. */
  function names(text: string): TikzNames {
    const t = text.replace(/(?<!\\)%.*$/gm, ''), used: TikzNames = { names: new Set(), pre: [] };
    for (const m of t.matchAll(/\(\s*([^(),:$\\#]+?)\s*\)|\b(?:node|coordinate|pic)\b[^;{]*?\(\s*([^(),:$]*[\\#][^(),:$]*?)\s*\)|\b(?:name|alias)\s*=\s*\{?([^,\]};]+)/g)) {
      const n = (m[1] ?? m[2] ?? m[3]!).trim(), cs = n.search(/[\\#]/);
      if (cs >= 0) used.pre.push(n.slice(0, cs));
      else used.names.add(n).add(n.split('.')[0]!);
    }
    return used;
  }
  /** A name for a node from `base` (its letters, lowercase, else `n`) that `used` has not: a number after it when taken,
   * a letter before it where a macro's names could take every one; null where any name could be taken. It joins `used`,
   * so the names one action gives are each new. */
  function fresh(used: TikzNames, base: string): string | null {
    const stem = base.replace(/\\[A-Za-z@]+|[^A-Za-z]/g, '').toLowerCase().slice(0, 8) || 'n', hit = (n: string) => used.pre.some((p) => n.startsWith(p));
    for (const s of [stem, ...'xyzqvw'.split('').map((c) => c + stem)]) {
      if (hit(s)) continue;
      for (let k = 1; ; k++) { const n = k === 1 ? s : `${s}${k}`; if (!used.names.has(n) && !hit(n)) { used.names.add(n); return n; } }
    }
    return null;
  }
  /** The options of the picture at `picAt`: their range (`[`..`]`, or the empty place after `\begin{tikzpicture}`) and keys. */
  function picOpts(text: string, picAt: number) {
    const m = /^\\begin\{tikzpicture\}\s*/.exec(text.slice(picAt));
    if (!m) return null;
    const k = picAt + m[0].length, at = picAt + '\\begin{tikzpicture}'.length;
    if (text[k] !== '[') return { from: at, to: at, keys: [] };
    const e = close(text, k);
    return e < 0 ? null : { from: k, to: e + 1, keys: keys(text.slice(k + 1, e)) };
  }
  /** The picture's options with the keys `group` matches replaced by `add`: the edit `from`..`to` of `was` to `now`. */
  function picSet(text: string, picAt: number, group: RegExp, add: string[]) {
    const o = picOpts(text, picAt);
    if (!o) return null;
    const ks = [...o.keys.filter((k) => !group.test(k)), ...add];
    return { from: o.from, to: o.to, was: text.slice(o.from, o.to), now: ks.length ? `[${ks.join(', ')}]` : '' };
  }
  /** `deg` on the nearest multiple of `step`, in -180..180. */
  const snapAngle = (deg: number, step: number) => { const v = Math.round(deg / step) * step, w = ((v % 360) + 540) % 360 - 180; return w === -180 ? 180 : w || 0; };
  /** Node `i`'s own rotation in degrees. */
  const angle = (stmt: string, i: number) => +(current(stmt, i, 'rotate')[0]?.split('=')[1] ?? 0) || 0;
  /** Where frame `b` stands beside frame `ref` (page bp, y down) as positioning writes it: a side when their centres line up
   * within `tol`, else a corner (`above right=⟨vertical⟩ and ⟨horizontal⟩ of a`), each gap between their borders in cm on
   * the 0.5 mm grid; gaps equal to the picture's node distance `dist` (vertical, horizontal) unwritten. Null: the same centre. */
  function relation(b: TikzBox, ref: TikzBox, tol: number, dist: [number, number] = [1, 1], name: string, conv?: TikzConv, k = 1) { return placing(b, ref, tol, dist, name, conv, k)?.text ?? null; }
  /** `relation`'s keys and `fix`, what to add to `b`'s place (bp) for where TikZ sets it: the gaps as written, on the grid. */
  function placing(b: TikzBox, ref: TikzBox, tol: number, dist: [number, number] = [1, 1], name: string, conv?: TikzConv, k = 1) {
    // `k`: a length's scale on the page (`transform shape` with `scale`); gaps written in `conv`, on its last decimal
    const bp = 72 / 2.54 * k, mid = (o: TikzBox, ax: number) => (ax ? o.t + o.d : o.l + o.r) / 2;
    const dx = mid(b, 0) - mid(ref, 0), dy = mid(b, 1) - mid(ref, 1);
    const h = Math.abs(dx) <= tol ? '' : dx > 0 ? 'right' : 'left', v = Math.abs(dy) <= tol ? '' : dy > 0 ? 'below' : 'above';
    if (!h && !v) return null;
    const gx = (h === 'right' ? b.l - ref.r : ref.l - b.r) / bp, gy = (v === 'below' ? b.t - ref.d : ref.t - b.d) / bp;
    const cv = conv?.unit ? conv : null, step = cv ? UNIT[cv.unit]! / 10 ** cv.dec : GRID;
    const grid = (c: number) => +(Math.round(c / step) * step).toFixed(6), fmt = (c: number) => (cv ? written(grid(c), cv) : `${+grid(c).toFixed(2)}cm`), same = (g: number, d: number) => Math.abs(g - d) < step / 2;
    // where a side puts `b` given the gap it lands at (cm): its near border that far from `ref`'s
    const atX = (g: number) => (h === 'right' ? ref.r + g * bp - b.l : ref.l - g * bp - b.r), atY = (g: number) => (v === 'below' ? ref.d + g * bp - b.t : ref.t - g * bp - b.d);
    // frames overlapping across a corner: the side they stand apart on, shifted by the centres' offset along the other axis
    if (h && v && (gx < 0 || gy < 0)) {
      const vert = gy >= gx, d = vert ? dist[0] : dist[1], g = vert ? gy : gx, land = same(g, d) ? d : grid(g), sh = grid((vert ? dx : -dy) / bp);
      return { text: `${vert ? v : h}=${same(g, d) ? '' : `${fmt(g)} `}of ${name}, ${vert ? `xshift=${fmt(dx / bp)}` : `yshift=${fmt(-dy / bp)}`}`,
        fix: (vert ? [mid(ref, 0) + sh * bp - mid(b, 0), atY(land)] : [atX(land), mid(ref, 1) - sh * bp - mid(b, 1)]) as [number, number] };
    }
    const gaps: [number, number][] = [...(v ? [[gy, dist[0]] as [number, number]] : []), ...(h ? [[gx, dist[1]] as [number, number]] : [])];
    const plain = gaps.every(([g, d]) => same(g, d)), val = plain ? '' : `${gaps.map(([g]) => fmt(g)).join(' and ')} `;
    const fix: [number, number] = [h ? atX(plain ? dist[1] : grid(gx)) : mid(ref, 0) - mid(b, 0), v ? atY(plain ? dist[0] : grid(gy)) : mid(ref, 1) - mid(b, 1)];
    return { text: `${[v, h].filter(Boolean).join(' ')}=${val}of ${name}`, fix };
  }
  // the keys that leave a node's border at its text and the default `inner sep`; a style's name, a shape or a size may move it
  const BORDER_KEPT = /^(?:draw|fill|text|color|font|name|label|pin|opacity|(?:draw|fill|text) opacity|rounded corners|sharp corners|solid|dashed|dotted|thin|thick|very (?:thin|thick)|line width|at|above|below|left|right|(?:above|below|base|mid) (?:left|right)|[xy]shift|node distance|on grid)$/;
  /** Whether a node with the keys `keys` in the file `text` has the default border: one `draw`n beside its words' box. */
  function plainBorder(keys: string[], text: string): boolean {
    return !/every (?:node|\w+ node)|\bnodes\s*=/.test(text) && keys.every((k) => BORDER_KEPT.test(k.split('=')[0]!.trim()) || /^[a-z]+(?:![\d.]+(?:![a-z]+)?)*$/.test(k.trim()) && /!|^(?:red|green|blue|cyan|magenta|yellow|black|gray|white|darkgray|lightgray|brown|lime|olive|orange|pink|purple|teal|violet)$/.test(k.trim()));
  }
  /** How far (page bp, y down) a node moves from positioning keys `was` to `now` (`right=2cm of a, xshift=1mm`) beside the
   * same node on the same side: exact, as TikZ measures both from the same borders; null when they differ. */
  function placeDelta(was: string[], now: string, dist: [number, number] = [1, 1]) {
    const read = (ks: string[]) => {
      const m = ks.map((k) => /^(above|below)?\s*(left|right)?\s*=\s*(.*?)\s*\bof\s+(.+)$/.exec(k)).find((x) => x && (x[1] || x[2]));
      if (!m) return null;
      const vals = m[3] ? m[3].split(/\s+and\s+/).map((x) => len(x)) : [];
      if (vals.some((x) => !x)) return null;
      const g = (j: number, d: number) => (vals.length ? cm(vals[Math.min(j, vals.length - 1)]!, 1) : d);
      const gv = m[1] ? g(0, dist[0]) : 0, gh = m[2] ? g(m[1] ? 1 : 0, dist[1]) : 0, sh = (n: string) => { const k = ks.find((x) => x.split('=')[0]!.trim() === n); const l = k && len(k.split('=')[1]!); return l ? cm(l, UNIT.pt) : 0; };
      return { side: `${m[1] ?? ''} ${m[2] ?? ''}`, of: m[4]!.trim(), x: (m[2] === 'right' ? gh : -gh) + sh('xshift'), y: (m[1] === 'below' ? gv : m[1] ? -gv : 0) - sh('yshift') };
    };
    const a = read(was), b = read(keys(now)), bp = 72 / 2.54;
    return a && b && a.side === b.side && a.of === b.of ? [(b.x - a.x) * bp, (b.y - a.y) * bp] : null;
  }
  /** `stmt` with node `i` placed by positioning keys `rel` (`right=of a`, a shift after it): its placement, shifts and `at` before go. */
  function place(stmt: string, i: number, rel: string) {
    const p = parts(stmt)[i];
    if (!p) return null;
    const LEGACY = /^(above|below|left|right)( (left|right))? of\s*=/;
    const ks = (p.o ? keys(stmt.slice(p.o[0] + 1, p.o[1])) : []).filter((k) => !PLACED.test(k) && !SHIFTS.test(k) && !LEGACY.test(k));
    let s = withOpts(stmt, p.o, p.oAt, [...ks, ...keys(rel)]);
    const q = parts(s)[i]!;
    if (q.at) s = s.slice(0, q.at[0]).replace(/\s*\bat\s*$/, '') + s.slice(q.at[1] + 1);
    return s;
  }
  /** The nodes placed from node `n` (`right=of n`, `at (n.east)`), in its picture: `direct` those naming it, `all` with the
   * chains placed from them. A node of a path statement counts by its own options only. */
  function dependents(text: string, n: TikzNode) {
    const ns = nodes(text).filter((m) => m.kind === 'node' && m.pic.at === n.pic.at && m.from > n.from);
    const uses = (m: TikzNode, name: string) => {
      const q = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), re = new RegExp(`\\(\\s*${q}\\s*(\\.[^)]*)?\\)|\\bof\\s*=?\\s*${q}(?![\\w])`);
      const own = /^\s*\\node\b/.test(text.slice(m.from, m.to)) ? text.slice(m.from, m.to).replace(/\{[^{}]*\}\s*;?\s*$/, '') : m.opts.join(', ');
      return re.test(m.name ? own.replace(new RegExp(`\\(\\s*${m.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*\\)`), '') : own);
    };
    const direct = n.name ? ns.filter((m) => uses(m, n.name!)) : [], all = [...direct];
    for (let k = 0; k < all.length; k++) for (const m of ns) if (all[k]!.name && !all.includes(m) && uses(m, all[k]!.name!)) all.push(m);
    return { direct, all };
  }
  /** `stmt` without its label `i` (`node[…] {…}` on a path). */
  function unlabel(stmt: string, i: number) {
    const p = parts(stmt)[i];
    if (!p || p.kind !== 'label') return null;
    let a = p.oAt - 4;
    while (a > 0 && /\s/.test(stmt[a - 1]!)) a--;
    return stmt.slice(0, a) + stmt.slice(p.t[1] + 1);
  }
  self.satexTikzMove = { nodes, move, len, cm, posOn, clipped, snap, edges, shapeOf, shape, looks, flip, retext, tipOf, tip, tipEnds, tipSpec, tipVary, tipParts, label,
    SHAPES: SHAPE_LIST, library, keysAt, current, set, segOf, route, bend, inout, looseness, segPath, addEdge, named, names, fresh, onPage, fromPage, bendAdd, bendMove, isBend, bendRemove, bendCurve, withKeys, picOrdinal, picAt, sizers, snapSize, picOpts, picSet, snapAngle, angle, unlabel, relation, placing, place, placeDelta, plainBorder, dependents, convention, setConvention, written };
})();

// References switched from the pages: a reference's printed number is no text to type into. Where its key stands in
// the command, whether a page word is such output, and a fuzzy rank for the list of keys to switch to.
declare global {
  interface Window {
    satexRefPick: { fuzzy(q: string, t: string): number; keyAt(line: string, col: number, key: string): [number, number] | null; unspelled(line: string, word: string): boolean };
  }
}
(() => {
  /** How well `q` matches `t` in order, case aside: higher is better, -1 none. Runs and word starts count more. */
  function fuzzy(q: string, t: string): number {
    const a = q.toLowerCase().replace(/\s+/g, ''), b = t.toLowerCase();
    if (!a) return 0;
    let score = 0, j = 0, run = 0;
    for (const c of a) {
      const k = b.indexOf(c, j);
      if (k < 0) return -1;
      run = k === j ? run + 1 : 1;
      score += run * 2 + (k === 0 || /[^a-z0-9]/.test(b[k - 1]) ? 3 : 0) - Math.min(k - j, 5) * 0.1;
      j = k + 1;
    }
    return score + (b.includes(a) ? 10 : 0);
  }
  /** Where `key` stands in the key list of the command at column `col` (from 1) of `line`: past its name and `[…]` options.
   * A command that looks past its call before it cites (`\futurelet`) reports the key's own column. */
  function keyAt(line: string, col: number, key: string): [number, number] | null {
    if (line.startsWith(key, col - 1) && /[{,\s]$/.test(line.slice(0, col - 1)) && /^\s*(?:[,}]|$)/.test(line.slice(col - 1 + key.length))) return [col - 1, col - 1 + key.length];
    const m = /^\\[A-Za-z@]+\*?\s*(?:\[[^\]]*\]\s*)*\{/.exec(line.slice(col - 1));
    if (!m) return null;
    const open = col - 1 + m[0].length, end = line.indexOf('}', open);
    let at = open;
    for (const item of line.slice(open, end < 0 ? undefined : end).split(',')) {
      const lead = item.length - item.trimStart().length;
      if (item.trim() === key) return [at + lead, at + lead + key.length];
      at += item.length + 1;
    }
    return null;
  }
  /** Whether page word `word` is not written in source line `line` outside its commands: the output of one. */
  function unspelled(line: string, word: string): boolean {
    const core = word.normalize('NFKC').replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');
    if (!core) return false;
    const plain = line.replace(/(?<!\\)%.*$/, '').replace(/\\[A-Za-z@]+\*?(\s*\[[^\]]*\])*(\s*\{[^}]*\})*/g, ' ');
    return !new RegExp(`(?<![\\p{L}\\p{N}])${core.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\p{L}\\p{N}])`, 'u').test(plain);
  }
  self.satexRefPick = { fuzzy, keyAt, unspelled };
})();
