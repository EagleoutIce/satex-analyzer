// The type plugins' views (`satex/view`, crates/editor/src/lsp/plugins): one renderer for the playground and
// the VS Code webview. A view is `{plugin, title, sections: [{kind, …}]}`; each kind has a
// renderer in `RENDER`, and edits go back through `ctx.apply(edits)` as LSP TextEdits.
export {};
/** Where a relative node stands: `dir` its side(s), `of` the node, `dist` a gap, `centers` tikz's `of=` form, `shift` `at (n)`. */
interface Place { dir: number[]; of: string; centers?: boolean; dist?: string; shift?: boolean; opt?: string | null }
/** A statement of a picture: code kept as written, a node, a matrix, an edge or a layer mark. Only the fields of its `type` are set.
 * `at` is a node's "has a position", an edge's label side. */
interface Item {
  type: string; text: string; lead: string; code: string; layer: string;
  block?: Item | null; nested?: boolean; moved?: boolean; dirty?: boolean; deleted?: boolean; scope?: boolean; close?: boolean; closeCode?: string;
  coordinate: boolean; opts: string[]; name: string; label: string; at: boolean | string; x: number; y: number; place: Place | null;
  matrix?: boolean; cells: Item[]; cell?: boolean; row: number; col: number; named?: boolean; parent?: Item; orig?: string;
  geometry?: string; lost?: boolean; fixed?: boolean; path?: number[][];
  /** which of the run's drawn statements it is (undo copies items) */
  inked?: number;
  /** a fixed node's turn in degrees, from the run */
  rot?: number;
  arrow: string; from: string; fromAt: string; to: string; toAt: string; via?: string;
  /** a path: how its points are joined (a curve's are end, control, control, end; a rectangle's and an ellipse's opposite corners) */
  form: 'line' | 'curve' | 'smooth' | 'rectangle' | 'ellipse'; pts: PathPoint[]; closed?: boolean;
}
/** A path's point: where it is, and the node (with its anchor) it is written as. */
interface PathPoint { p: number[]; of?: string; at?: string }
/** A flowchart's node (Mermaid, or a picture's node), edge and graph. */
interface MNode { name: string; label: string; x: number; y: number; shape?: string; opts?: string[]; place?: Place | null; layer?: string }
interface MEdge { from: string; to: string; arrow: string; label: string; fromAt?: string; toAt?: string; opts?: string[]; layer?: string }
interface Graph { dir: string; nodes: MNode[]; edges: MEdge[] }
/** A forest node: its head's parts, the white space before its `[` and its children. */
interface TNode {
  place: string | null; lead: string; content: string; mid: string; opts: string[]; optsText: string; tail: string; hasOpts: boolean;
  children: TNode[]; inner: string; dirty?: boolean; moved?: boolean;
  /** The white space before each child's `[` as read: the places a changed child list fills in order. */
  slots?: string[];
}
interface Tree { pre: string; root: TNode; post: string }
/** The page as edited: lengths in sp, the geometry or typearea mode, the header's fields. */
type PKey = 'pw' | 'ph' | 'left' | 'right' | 'top' | 'bottom' | 'headheight' | 'headsep' | 'footskip' | 'mpwidth' | 'mpsep' | 'bcor' | 'tw' | 'th';
interface PageState extends Partial<Record<PKey, number>> {
  mode: string; paper: string; pw: number; ph: number; left: number; right: number; top: number; bottom: number;
  headheight: number; headsep: number; footskip: number; mpwidth: number; mpsep: number; bcor: number;
  div: number | null; ran: { div: number | null; bcor: number } | null; scope: string; from: string; to: string; header: Rec; open: string[];
  columns: number | null; styles: Rec; numbers: Record<string, string>; perChapter: boolean;
}
/** A parsed picture body: its statements and the text after the last. */
interface Parsed { items: Item[]; tail: string }
/** What `relocate` reads: nodes by name, the ones before, sizes in cm, the node distance, the grid step and the two modes. */
interface Env {
  by: Map<string, Item>; earlier: Item[]; size(n: Item): number[]; distance: (number | null)[]; onGrid: boolean; grid: number; keep?: boolean; exact?(n: Item): boolean;
  /** The picture's length convention (unit, decimals) new lengths are written in; cm without. */
  conv?: { unit: string; dec: number } | null;
}
/** The new options and place of a moved node. */
interface Moved { opts: string[]; place: Place | null; at: boolean; x?: number; y?: number; hint: string }
type Rgb = number[];
declare global {
  interface Edit { range: unknown; newText: string }
  interface WorkEdit { changes: Record<string, Edit[]> }
  /** What a host (playground, webview) gives a view. */
  interface ViewCtx extends SnapCtx {
    close?(): void; guard?(dirty: () => boolean): void; markdown(md: string): string; snippet?(file: string, line: number): string | undefined;
    insert?(text: string): void; fetch?(url: string, accept?: string): Promise<{ status: number; type: string; text: string }>;
    trace?(name: string): void;
    /** The text of the file the view edits, as the editor holds it. */
    text?(): string;
    /** What a view shows first: the page numbering in force at a line (1-based) of the root file, a header or footer field. */
    focus?: { tool?: 'draw'; numbers?: number; part?: 'head' | 'foot'; spot?: 0 | 1 | 2 } | null;
  }
  interface Window { satexViews: typeof satexViews }
}
const satexViews = (() => {
  const esc = self.satexEsc;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string | null, html?: string | null): HTMLElementTagNameMap[K] => Object.assign(document.createElement(tag), cls ? { className: cls } : {}, html != null ? { innerHTML: html } : {});
  const btn = (cls: string, html: string) => Object.assign(el('button', cls, html), { type: 'button' as const });
  // `${name}` the value; `${?name}…${/name}` kept only when the value is not empty (an optional field)
  let optsId = 0;
  const fill = (text: string, vars: Rec): string => text.replace(/\$\{\?(\w+)\}([\s\S]*?)\$\{\/\1\}/g, (m, k, body) => String(vars[k] ?? '').trim() ? body : '').replace(/\$\{(\w+)\}/g, (m, k) => vars[k] ?? m);
  // a WorkspaceEdit `{changes: {uri: [TextEdit]}}` with its templates filled, and several as one
  const filled = (edit: WorkEdit | undefined, vars: Rec): WorkEdit => ({ changes: Object.fromEntries(Object.entries(edit?.changes ?? {}).map(([u, es]) => [u, es.map((e: Edit) => ({ range: e.range, newText: fill(e.newText, vars) }))])) });
  // a form's writing: its snapshots (`print`) filled for the server to print, else its edit's templates; one per choice of `by` (`prints`, `edits`)
  const chosen = (f: Rec, vals: Rec): Rec => { const pick = (one: string, per: string) => f.by ? f[per]?.[vals[f.by]] : f[one], p = pick('print', 'prints'); return p ? { nodes: self.satexSnapshot.fill(p, vals) } : filled(pick('edit', 'edits'), vals); };
  const merge = (edits: WorkEdit[]): WorkEdit => ({ changes: edits.reduce((all: Record<string, Edit[]>, e) => { for (const [u, es] of Object.entries(e.changes)) (all[u] ??= []).push(...es); return all; }, {}) });
  // braces that close in order, as TeX reads a value (a `\{` is no group)
  /** The footer every view shares (dialogs.js `footer`): `status`, the undo tools, Reset, Cancel and Apply. Ctrl+Enter
   * and the undo keys go to the root before a focused child. Closing asks first only when Apply would write something:
   * the state moved from its first draw (taken once the view is built) and Apply is enabled. */
  const footer = (root: HTMLElement, ctx: ViewCtx, { status, apply, label = 'Apply', H, tools = false }: Rec) => {
    const D = self.satexDialogs;
    const f = D.footer({ note: status, tag: 'div', cls: 'tv-actions tv-foot', extra: tools ? H?.controls?.() ?? [] : [], reset: H?.reset && (() => H.reset()), cancel: ctx.close, apply, label });
    ctx.guard?.(() => !!H?.dirty && !f.apply.disabled);
    queueMicrotask(() => H?.rebase?.());
    D.keys(root, H, () => f.apply.click());
    return f;
  };
  const balanced = (text: string) => { let d = 0; for (const m of text.replace(/\\./g, '').matchAll(/[{}]/g)) if ((d += m[0] === '{' ? 1 : -1) < 0) return false; return d === 0; };

  // colors: rgb in 0..1 to each model's spec, as xcolor writes them (xcolor § 6.3)
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const num = (v: number) => { const s = clamp(v).toFixed(4).replace(/0+$/, '').replace(/\.$/, ''); return s || '0'; };
  const byte = (v: number) => Math.round(clamp(v) * 255);
  const hex = ([r, g, b]: Rgb) => '#' + [r, g, b].map((v) => byte(v).toString(16).padStart(2, '0')).join('');
  const toHsb = ([r, g, b]: Rgb): Rgb => {
    const max = Math.max(r, g, b), d = max - Math.min(r, g, b);
    const h = d === 0 ? 0 : max === r ? (((g - b) / d) % 6 + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return [h / 6, max === 0 ? 0 : d / max, max];
  };
  const fromHsb = ([h, s, v]: Rgb): Rgb => {
    const i = Math.floor(h * 6) % 6, f = h * 6 - Math.floor(h * 6), p = v * (1 - s), q = v * (1 - s * f), t = v * (1 - s * (1 - f));
    return [[v, t, p], [q, v, p], [p, v, t], [p, q, v], [t, p, v], [v, p, q]][i];
  };
  const luma = ([r, g, b]: Rgb) => 0.3 * r + 0.59 * g + 0.11 * b; // xcolor's rgb to gray (xcolor § 6.3)
  const SPEC: Record<string, (c: Rgb) => string> = {
    HTML: (c) => c.map((v) => byte(v).toString(16).padStart(2, '0')).join('').toUpperCase(),
    rgb: (c) => c.map(num).join(','),
    RGB: (c) => c.map(byte).join(','),
    cmyk: ([r, g, b]) => { const k = 1 - Math.max(r, g, b); return (k >= 1 ? [0, 0, 0, 1] : [(1 - r - k) / (1 - k), (1 - g - k) / (1 - k), (1 - b - k) / (1 - k), k]).map(num).join(','); },
    gray: (c) => num(luma(c)),
    hsb: (c) => toHsb(c).map(num).join(','),
  };
  // OKLCH of an sRGB color (Ottosson's OKLab): [lightness, chroma, hue in degrees]
  const oklch = (c: Rgb): Rgb => {
    const [r, g, b] = c.map((v) => v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
    const [l, m, s] = [0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b, 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b, 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b].map(Math.cbrt);
    const [L, A, B] = [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
    return [L, Math.hypot(A, B), (Math.atan2(B, A) * 180 / Math.PI + 360) % 360];
  };
  /** The defined color nearest to `c` as the eye sees it (distance in OKLab), or null. */
  const closest = (c: Rgb, defined?: Rec[]): Rec | null => {
    const lab = (x: Rgb) => { const [l, ch, h] = oklch(x); return [l, ch * Math.cos(h * Math.PI / 180), ch * Math.sin(h * Math.PI / 180)]; };
    const [l, a, b] = lab(c);
    let best: Rec | null = null, gap = Infinity;
    for (const d of defined ?? []) {
      if (!d.rgb) continue;
      const [l2, a2, b2] = lab(d.rgb), g = Math.hypot(l - l2, a - a2, b - b2);
      if (g < gap) { gap = g; best = d; }
    }
    return best;
  };
  /** The defined colors as groups by who defined them (the document first, then xcolor, then the rest by name),
   * each sorted by perception: hue families of 30° by lightness, greys (low chroma) last by lightness. */
  const colorBand = (defined: Rec[]) => {
    const key = (d: Rec) => { const [l, c, h] = oklch(d.rgb); return c < 0.03 ? [1, 0, l] : [0, Math.floor(((h + 15) % 360) / 30), l]; };
    const cmp = (a: Rec, b: Rec) => { const x = key(a), y = key(b); return x[0] - y[0] || x[1] - y[1] || x[2] - y[2]; };
    const rank = (g: string) => g === 'document' ? 0 : g === 'xcolor' ? 1 : 2;
    const groups = new Map<string, Rec[]>();
    for (const d of defined) (groups.get(d.group ?? '') ?? groups.set(d.group ?? '', []).get(d.group ?? ''))!.push(d);
    return [...groups].map(([name, colors]) => ({ name, colors: colors.sort(cmp) })).sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name));
  };
  // a spec typed in a model, back to rgb
  const PARSE: Record<string, (s: string) => Rgb | null> = {
    HTML: (s) => /^#?[0-9a-f]{6}$/i.test(s.trim()) ? [0, 2, 4].map((i) => parseInt(s.trim().replace('#', '').slice(i, i + 2), 16) / 255) : null,
    rgb: (s) => { const v = s.split(',').map(Number); return v.length === 3 && v.every((x) => x >= 0 && x <= 1) ? v : null; },
    RGB: (s) => { const v = s.split(',').map(Number); return v.length === 3 && v.every((x) => x >= 0 && x <= 255) ? v.map((x) => x / 255) : null; },
    cmyk: (s) => { const v = s.split(',').map(Number); return v.length === 4 && v.every((x) => x >= 0 && x <= 1) ? v.slice(0, 3).map((x) => (1 - x) * (1 - v[3])) : null; },
    gray: (s) => { const v = Number(s); return s.trim() && v >= 0 && v <= 1 ? [v, v, v] : null; },
    hsb: (s) => { const v = s.split(',').map(Number); return v.length === 3 && v.every((x) => x >= 0 && x <= 1) ? fromHsb(v) : null; },
  };
  // an xcolor expression `a!p!b!q…` over the colors defined (xcolor § 2.3.2), else null
  const mix = (expr: string, defined: Rec[]): Rgb | null => {
    const named = (n: string) => defined.find((d) => d.name === n.trim())?.rgb ?? null;
    const parts = expr.split('!');
    let acc: Rgb | null = named(parts.shift()!);
    while (acc && parts.length) {
      const p = Number(parts.shift());
      if (!(p >= 0 && p <= 100)) return null;
      const other = parts.length ? named(parts.shift()!) : [1, 1, 1];
      if (!other) return null;
      acc = acc.map((v: number, i: number) => p / 100 * v + (1 - p / 100) * other[i]!);
    }
    return acc;
  };

  // ---- the layout every manager shares (bibliography, glossary, index, theorems): search, chips with counts, a list,
  // a draggable divider and the selected row's detail. One component, so the managers look and work alike.
  /** A kind's badge colour: a hue from its name, the same in every view. */
  const hue = (type: unknown) => [...String(type).toLowerCase()].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  /** Whether `row` shows: every word of `q` is in `hay`, and of each group of the chips `on` one holds (chips of a group are alternatives). */
  const passes = (row: Rec, q: unknown, chips: Rec[], on: Set<string>, hay: string) => {
    const groups = new Map<string, Rec[]>();
    for (const c of chips) if (on.has(c.id)) groups.set(c.group ?? c.id, [...(groups.get(c.group ?? c.id) ?? []), c]);
    return [...groups.values()].every((cs) => cs.some((c) => c.test(row))) && String(q).toLowerCase().split(/\s+/).filter(Boolean).every((w) => hay.includes(w));
  };
  const MD = { key: 'satex-md-width', start: 35, min: 18, max: 70 };
  const mdWidth = () => { try { const v = Number(localStorage.getItem(MD.key)); return v >= MD.min && v <= MD.max ? v : MD.start; } catch { return MD.start; } };
  /** One selection sequence over the `leave` check (may be async): `go()` is true only for the newest request whose check allowed leaving; an older one still awaiting it, a refusal and a throw answer false (a throw is shown in the console, the list stays usable). */
  function selection(leave?: () => boolean | Promise<boolean>) {
    let n = 0;
    return async () => {
      const k = ++n;
      try { return (!leave || await leave()) && k === n; } catch (e) { console.error('leave check failed', e); return false; }
    };
  }
  /** A list and its detail side by side; `o`: `rows`, `chips` ({id, group, html, title, test}), `hay(row)`, `sorts` ({id, label, key}), `row(r)`
   * ({kind, title, sub, flags}), `head` (column names), `selected`, `show(row, pane)` filling the detail, `none` (the empty detail's text), `leave()` (false keeps the selection). */
  function masterDetail(o: Rec) {
    const node = el('div', 'tv-md'), left = el('div', 'tv-md-left'), right = el('div', 'tv-md-right'), bar = el('div', 'tv-md-bar');
    const search = Object.assign(el('input', 'tv-input'), { placeholder: o.placeholder ?? 'search', spellcheck: false, value: o.query ?? '' });
    search.ariaLabel = 'search';
    const head = el('div', 'tv-md-head'), chipBox = el('div', 'tv-md-chips'), scroll = el('div', 'tv-md-rows');
    scroll.tabIndex = 0;
    scroll.ariaLabel = o.label ?? 'entries';
    let sel: Rec | null = o.selected ?? null, rows: Rec[] = [], down = false;
    const on = new Set<string>(), by = el('select', 'tv-input', (o.sorts ?? []).map((k: Rec) => `<option value="${esc(k.id)}">${esc(k.label)}</option>`).join(''));
    by.ariaLabel = 'sort by';
    const dir = Object.assign(btn('tv-md-dir', '↑'), { title: 'sort direction', onclick: () => { down = !down; dir.textContent = down ? '↓' : '↑'; draw(); } });
    head.append(search);
    if (o.sorts?.length > 1) head.append(by, dir);
    for (const c of o.chips ?? []) {
      const n = o.rows.filter(c.test).length;
      if (!n) continue;
      const b = Object.assign(btn('tv-chip', `${c.html} <span class="tv-n">${n}</span>`), { title: c.title ?? '' });
      b.setAttribute('aria-pressed', 'false');
      b.onclick = () => { on.has(c.id) ? on.delete(c.id) : on.add(c.id); b.setAttribute('aria-pressed', String(on.has(c.id))); draw(); };
      chipBox.append(b);
    }
    // add and pick share one sequence: the last click wins, and a leave check that throws keeps the selection
    const go = selection(o.leave);
    // `o.add` {title, show(pane)}: a button under the list opens the detail empty, as a record would
    const NEW: Rec = {};
    const addBtn = o.add ? Object.assign(btn('tv-button tv-md-add', `+ ${esc(o.add.title)}`), { onclick: async () => {
      if (sel === NEW) return;
      if (!(await go())) return;
      sel = NEW;
      draw();
      show();
    } }) : null;
    left.append(head, chipBox, scroll, ...(addBtn ? [addBtn] : []));
    const draw = () => {
      addBtn?.setAttribute('aria-pressed', String(sel === NEW));
      const sort = o.sorts?.find((k: Rec) => k.id === by.value) ?? o.sorts?.[0];
      rows = o.rows.filter((r: Rec) => passes(r, search.value, o.chips ?? [], on, o.hay(r)));
      if (sort) rows.sort((a, b) => sort.key(a).localeCompare(sort.key(b), undefined, { numeric: true, sensitivity: 'base' }) * (down ? -1 : 1));
      // one kind for every row says nothing: no column (a cut `\newgloss…` chip in each row)
      const kinds = !!o.head?.[0] && new Set(o.rows.map((r: Rec) => o.row(r).kind)).size > 1;
      const table = el('table', 'tv-md-table', `<thead><tr>${kinds ? `<th class="k">${esc(o.head[0])}</th>` : ''}<th>${esc(o.head?.[1] ?? 'Entry')}</th></tr></thead>`);
      const body = el('tbody');
      for (const r of rows.slice(0, 500)) {
        const d = o.row(r), tr = el('tr', r === sel ? 'on' : '');
        tr.innerHTML = `${kinds ? `<td class="k">${d.kind ? `<span class="tv-type" style="--h:${hue(d.kind)}" title="${esc(d.kind)}">${esc(d.kind)}</span>` : ''}</td>` : ''}<td class="m" title="${esc([d.title, d.sub].filter(Boolean).join(': '))}"><b>${self.satexMark(d.title, search.value)}</b>${d.flags ?? ''}${d.sub ? `<small>${esc(d.sub)}</small>` : ''}</td>`;
        tr.onclick = () => pick(r);
        body.append(tr);
      }
      table.append(body);
      scroll.replaceChildren(rows.length ? table : el('div', 'tv-md-empty', 'Nothing found.'));
    };
    const show = () => sel === NEW ? o.add.show(right) : sel ? o.show(sel, right) : right.replaceChildren(el('div', 'tv-md-empty', o.none ?? 'Select an entry.'));
    const pick = async (r: Rec) => {
      if (r === sel) return;
      if (!(await go())) return;
      sel = r;
      draw();
      show();
      scroll.querySelector('tr.on')?.scrollIntoView({ block: 'nearest' });
    };
    scroll.onkeydown = (e) => {
      const i = rows.indexOf(sel!);
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); const r = rows[i < 0 ? (e.key === 'ArrowDown' ? 0 : rows.length - 1) : (i + (e.key === 'ArrowDown' ? 1 : rows.length - 1)) % rows.length]; if (r) pick(r); }
      if (e.key === 'Enter') { e.preventDefault(); right.querySelector('input, textarea')?.focus(); }
    };
    search.oninput = by.onchange = draw;
    search.onkeydown = (e) => { if (e.key === 'ArrowDown') { e.preventDefault(); scroll.focus(); if (!sel && rows[0]) pick(rows[0]); } };
    // the divider: dragged, or moved by the arrow keys; its place is kept (the same in every manager)
    let pct = mdWidth();
    const set = (v: number, keep?: boolean) => {
      pct = Math.min(MD.max, Math.max(MD.min, v));
      node.style.setProperty('--md-w', `${pct}%`);
      bar.setAttribute('aria-valuenow', String(Math.round(pct)));
      if (keep) try { localStorage.setItem(MD.key, String(Math.round(pct))); } catch {}
    };
    Object.assign(bar, { tabIndex: 0, title: 'Drag or use the arrow keys to resize; double-click resets' });
    for (const [k, v] of Object.entries({ role: 'separator', 'aria-orientation': 'vertical', 'aria-label': 'list width', 'aria-valuemin': MD.min, 'aria-valuemax': MD.max })) bar.setAttribute(k, String(v));
    bar.onpointerdown = (e) => {
      bar.setPointerCapture(e.pointerId);
      const r = node.getBoundingClientRect();
      bar.onpointermove = (ev) => set((ev.clientX - r.left) / r.width * 100);
      bar.onpointerup = () => { bar.onpointermove = bar.onpointerup = null; set(pct, true); };
    };
    bar.onkeydown = (e) => {
      const to = { ArrowLeft: pct - (e.shiftKey ? 10 : 2), ArrowRight: pct + (e.shiftKey ? 10 : 2), Home: MD.min, End: MD.max }[e.key];
      if (to != null) { e.preventDefault(); set(to, true); }
    };
    bar.ondblclick = () => set(MD.start, true);
    set(pct);
    node.append(left, bar, right);
    new ResizeObserver(([e]) => node.classList.toggle('tv-md-narrow', e!.contentRect.width < 640)).observe(node);
    return { node, search, right, scroll, bar, selected: () => sel === NEW ? null : sel, rows: () => rows, draw, pick, show, start: () => { draw(); show(); setTimeout(() => (sel ? scroll : search).focus(), 0); } };
  }
  /** Every use of a thing, from the run (`sites`: {file, line}), each with its source line and a link that opens it: the one view all managers show. */
  function usesView(sites: Rec[], ctx: ViewCtx, what = 'Uses', none = 'Not used.') {
    const box = el('section', 'tv-uses-view');
    box.append(el('div', 'tv-h', `${what} (${sites.length})`));
    if (!sites.length) return box.append(el('div', 'tv-muted', none)), box;
    const rows = [...sites].sort((a, b) => a.file.localeCompare(b.file) || a.line - b.line).map((u) => {
      const text = String(ctx.snippet?.(u.file, u.line) ?? '').trim().slice(0, 200);
      const row = el('div', 'tv-use', `<a class="place" href="#" data-path="${esc(u.file)}" data-line="${u.line}" title="open ${esc(u.file)} at line ${u.line}">${esc(String(u.file).split('/').pop())}:${u.line}</a><code>${esc(text)}</code>`);
      row.dataset.hay = `${u.file}:${u.line} ${text}`.toLowerCase();
      return row;
    });
    const list = el('div', 'tv-uses-list');
    list.append(...rows);
    // a place opens in the editor: the manager steps aside
    list.onclick = (e) => { if ((e.target as Element).closest('a.place')) ctx.close?.(); };
    if (rows.length > 6) {
      const find = Object.assign(el('input', 'tv-input'), { placeholder: 'filter the uses', spellcheck: false, ariaLabel: 'filter the uses' });
      find.oninput = () => rows.forEach((r) => { r.hidden = !find.value.toLowerCase().split(/\s+/).every((w) => r.dataset.hay!.includes(w)); });
      box.append(find);
    }
    box.append(list);
    return box;
  }
  /** What a detail keeps out of the way until asked for. */
  const fold = (title: string, ...nodes: (Node | null | undefined)[]) => { const d = el('details', 'tv-fold', `<summary>${esc(title)}</summary>`); d.append(...nodes.filter((n): n is Node => !!n)); return d; };

  /** Chips a group of defined colors shows before its `+N`. */
  const BAND = 10;
  type Stroke = { color: string | null; width: number | null; dash: string | null; bend: number | null; opacity: number | null };
  type Renderer = (s: Rec, view: Rec, ctx: ViewCtx) => HTMLElement;
  const RENDER: Record<string, Renderer> = {
    text: (s, view, ctx) => el('div', 'tv-text', ctx.markdown(s.markdown)),
    table: (s) => el('table', 'tv-table', `<thead><tr>${s.columns.map((c: Rec) => `<th>${esc(c)}</th>`).join('')}</tr></thead><tbody>${s.rows.map((r: Rec) => `<tr>${r.map((c: Rec) => `<td>${esc(c)}</td>`).join('')}</tr>`).join('')}</tbody>`),
    // buttons that apply their edits: `on` marks the run's own choice (pressed, nothing to write), `detail` is what one writes,
    // `svg` a sample TeX drew of it (a font's): an image, so the glyph ids of two samples never meet
    actions: (s, view, ctx) => {
      const box = el('div', s.items.some((a: Rec) => a.svg) ? 'tv-actions tv-samples' : 'tv-actions');
      for (const a of s.items) {
        const sample = a.svg ? `<img class="tv-sample" alt="" src="data:image/svg+xml,${encodeURIComponent(a.svg)}">` : '';
        const b = btn(a.on ? 'tv-button tv-on' : 'tv-button', sample + (sample ? `<span>${esc(a.title)}</span>` : esc(a.title)));
        if (a.detail) b.title = a.detail;
        if (a.on != null) b.setAttribute('aria-pressed', String(!!a.on));
        b.disabled = !!a.on || !a.edits?.length;
        b.onclick = () => ctx.apply(a.edits);
        box.append(b);
      }
      if (!s.title) return box;
      const group = el('div', 'tv-group');
      group.append(el('div', 'tv-h', esc(s.title)), box);
      return group;
    },
    // a filterable list: each choice applies its edits
    choices: (s, view, ctx) => {
      const box = el('div', 'tv-choices');
      const input = Object.assign(el('input', 'tv-input'), { placeholder: s.placeholder ?? 'filter', spellcheck: false, ariaLabel: s.placeholder ?? 'filter' });
      const list = el('div', 'tv-list');
      let at = 0;
      const draw = () => {
        const q = input.value.trim().toLowerCase();
        list.replaceChildren(...s.items.filter((c: Rec) => c.title.toLowerCase().includes(q)).slice(0, 200).map((c: Rec) => {
          const b = btn('tv-choice', `<b>${esc(c.title)}</b><span>${esc(c.detail ?? '')}</span>`);
          b.onclick = () => ctx.apply(c.edits);
          return b;
        }));
        mark();
      };
      // the highlighted row is the one Enter takes
      const mark = () => { const bs = [...list.children] as HTMLElement[]; at = Math.min(at, bs.length - 1); bs.forEach((b, i) => b.classList.toggle('on', i === at)); (bs[at] as HTMLElement | undefined)?.scrollIntoView({ block: 'nearest' }); };
      input.oninput = () => { at = 0; draw(); };
      input.onkeydown = (e) => {
        const n = list.children.length;
        if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && n) { e.preventDefault(); at = (at + (e.key === 'ArrowDown' ? 1 : n - 1)) % n; mark(); }
        else if (e.key === 'Enter') { e.preventDefault(); (list.children[at] as HTMLElement | undefined)?.click(); }
      };
      draw();
      box.append(input, list);
      // a list beside other sections (`focus: false`) leaves the keys where they are
      if (s.focus !== false) setTimeout(() => input.focus(), 0);
      if (!s.title) return box;
      const group = el('div', 'tv-group');
      group.append(el('div', 'tv-h', esc(s.title)), box);
      return group;
    },
    // a load's options (crates/editor/src/lsp/plugins/class.rs): the declared ones to tick, a template's common choices first,
    // others typed as a key list; the header line as the server's printer writes it, to copy, and Write
    options: (s, view, ctx) => {
      const box = el('div', 'tv-options'), snap = self.satexSnapshot;
      const known = new Set<string>(s.offered.map((o: Rec) => o.name));
      const given = new Set<string>(s.given);
      // `a, b={c,d}` as [key, value] pairs: commas inside braces stay
      const pairs = (t: string) => { const out: string[] = []; let d = 0, cur = ''; for (const c of t) { if (c === ',' && !d) { out.push(cur); cur = ''; continue; } d += c === '{' ? 1 : c === '}' ? -1 : 0; cur += c; } out.push(cur);
        return out.map((x) => x.trim()).filter(Boolean).map((x): [string, string | null] => { const i = x.indexOf('='); return i < 0 ? [x, null] : [x.slice(0, i).trim(), x.slice(i + 1).trim().replace(/^\{([\s\S]*)\}$/, '$1')]; }); };
      const filter = Object.assign(el('input', 'tv-input'), { placeholder: `filter ${s.offered.length} option${s.offered.length === 1 ? '' : 's'}`, spellcheck: false, ariaLabel: 'filter options' });
      const grid = el('div', 'tv-opts');
      const order = [...s.offered].sort((a: Rec, b: Rec) => Number(!!b.hint) - Number(!!a.hint) || Number(given.has(b.name)) - Number(given.has(a.name)) || a.name.localeCompare(b.name));
      const boxes = order.map((o: Rec) => {
        const lab = el('label', o.hint ? 'tv-opt tv-hint' : 'tv-opt', `<input type="checkbox"${given.has(o.name) ? ' checked' : ''}> <code>${esc(o.name)}</code>${o.default ? `<span class="tv-muted">=${esc(o.default)}</span>` : ''}`);
        lab.title = o.hint ? 'a common choice of the template' : 'declared by the code';
        return [o.name, lab, lab.querySelector('input')!] as [string, HTMLLabelElement, HTMLInputElement];
      });
      grid.append(...boxes.map(([, l]) => l));
      const more = Object.assign(el('input', 'tv-input'), { placeholder: 'other options: key=value, …', spellcheck: false, ariaLabel: 'other options' });
      // the last key of the list completes from the declared ones, the rest of the line kept
      const names = el('datalist', '') as HTMLDataListElement, nid = `tv-opts-${Math.random().toString(36).slice(2, 8)}`;
      names.id = nid; more.setAttribute('list', nid); more.autocomplete = 'off';
      const suggest = () => { const i = more.value.lastIndexOf(','), head = more.value.slice(0, i + 1), q = more.value.slice(i + 1).trim().toLowerCase(), had = new Set(pairs(more.value).map(([k]) => k));
        names.replaceChildren(...(q ? s.offered.filter((o: Rec) => o.name.toLowerCase().startsWith(q) && !had.has(o.name)) : []).map((o: Rec) => Object.assign(document.createElement('option'), { value: `${head}${head ? ' ' : ''}${o.name}` }))); };
      more.addEventListener('input', suggest);
      more.value = (snap.list(s.node) ?? []).filter((k) => !known.has(k.key)).map((k) => k.value == null ? k.key : `${k.key}=${k.value}`).join(', ');
      const line = el('pre', 'tv-headline'), said = el('span', 'tv-muted');
      line.textContent = s.node.text;
      const node = () => {
        const keys: [string, string | null][] = [...boxes.filter(([, , i]) => i.checked).map(([n]): [string, string | null] => [n, null]), ...pairs(more.value)];
        const n = structuredClone(s.node) as SnapNode;
        return snap.setKeys(n, (snap.list(n) ?? []).map((k) => k.key), keys);
      };
      let ask = 0;
      const show = () => { const k = ++ask; ctx.print([node()]).then((r) => { if (k === ask) { line.textContent = r?.texts?.[0] ?? s.node.text; said.textContent = r?.error ?? ''; } }).catch((e) => { said.textContent = `Could not print the header: ${e?.message ?? e}`; }); };
      filter.oninput = () => { const q = filter.value.trim().toLowerCase(); for (const [n, l] of boxes) l.hidden = !!q && !n.toLowerCase().includes(q); };
      grid.onchange = show;
      more.oninput = show;
      const copy = btn('tv-button', 'Copy'), write = btn('tv-button tv-primary', 'Write');
      copy.title = 'copy the header line';
      copy.onclick = () => navigator.clipboard?.writeText(line.textContent ?? '').then(() => { said.textContent = 'copied'; }, () => { getSelection()?.selectAllChildren(line); said.textContent = 'selected: press Ctrl+C'; });
      write.onclick = () => snap.write(ctx, [node()], (m) => { said.textContent = m; });
      const acts = el('div', 'tv-actions');
      acts.append(write, copy, said);
      box.append(filter, grid, more, names, el('div', 'tv-h', 'Header line'), line, acts);
      return box;
    },
    // a manager (bibliography, glossary, index, theorems): the shared master/detail list; each record opens to
    // its uses, its fields (edited through edit templates, `${value}` the new text), a table and actions; `add` is a form of templates
    records: (s, view, ctx) => {
      const box = el('div', 'tv-records');
      if (s.heading) box.append(el('h3', 'tv-records-head', esc(s.heading)));
      const sitesOf = (r: Rec) => r.sites ?? [];
      // what the run reports of each record sets the chips: every facet with two values or more, and which are used
      const facets = [...new Set<string>(s.items.flatMap((r: Rec) => Object.keys(r.facets ?? {})))];
      const values = (f: string) => [...new Set<string>(s.items.map((r: Rec) => r.facets?.[f]).filter(Boolean))].sort();
      const chips: Rec[] = facets.flatMap<Rec>((f: string) => values(f).length > 1 ? values(f).map((v) => ({ id: `${f}:${v}`, group: f, html: esc(v), title: f, test: (r: Rec) => r.facets?.[f] === v })) : [])
        .concat([{ id: 'used', html: 'used', test: (r: Rec) => sitesOf(r).length > 0 }, { id: 'unused', html: 'unused', test: (r: Rec) => !sitesOf(r).length }]);
      const first = (r: Rec) => Object.values(r.facets ?? {})[0];
      // the facets after the first: a pill each, beside the title in the list and in the detail
      const pills = (r: Rec, from: number) => Object.values(r.facets ?? {}).slice(from).map((v) => `<span class="tv-type" style="--h:${hue(v)}">${esc(v)}</span>`).join('');
      // a kind that `insert`s writes at the editor's cursor: only where the page has one
      const kinds: Rec[] = s.add ? (s.add.kinds ?? [s.add]).filter((k: Rec) => !k.insert || ctx.insert) : [];
      // the detail of a new record: its kind (when there are several) and the empty form
      const newRecord = () => {
        const body = el('div', 'tv-body'), slot = el('div');
        const pick = el('select', 'tv-input', kinds.map((k: Rec) => `<option>${esc(k.name ?? s.add.title)}</option>`).join(''));
        pick.ariaLabel = 'kind';
        const show = () => { const k = kinds[pick.selectedIndex]; slot.replaceChildren(form(k.fields, 'Save', (vals: Rec) => k.insert ? { insert: fill(k.insert, vals) } : chosen(k, vals), k.note)); };
        pick.onchange = show;
        body.append(el('div', 'tv-md-title', `<b>${esc(s.add.title)}</b>`));
        if (kinds.length > 1) body.append(pick);
        body.append(slot);
        show();
        return body;
      };
      const md = masterDetail({
        label: s.title ?? 'records', placeholder: s.placeholder ?? 'search', query: s.query, rows: s.items, chips, head: [first(s.items[0] ?? {}) ? 'Kind' : '', 'Entry'],
        hay: (r: Rec) => (r.search ?? r.title).toLowerCase(),
        sorts: (s.sorts ?? []).map((k: string) => ({ id: k, label: k, key: (r: Rec) => String(r.sort?.[k] ?? r.title) })),
        row: (r: Rec) => ({ kind: first(r), title: r.title, sub: r.detail, flags: pills(r, 1) + (r.badge ? `<span class="tv-flag">${esc(r.badge)}</span>` : '') }),
        selected: s.items.find((r: Rec) => r.title === s.focus) ?? s.items[0] ?? null, none: s.empty ?? 'Nothing found.',
        show: (r: Rec, pane: Rec) => pane.replaceChildren(record(r)),
        add: kinds.length ? { title: s.add.title, show: (pane: Rec) => pane.replaceChildren(newRecord()) } : null,
      });
      // what the manager shows again after an Apply: the search and the open record
      const kept = () => ({ q: md.search.value, open: md.selected()?.title });
      const record = (r: Rec) => {
        const body = el('div', 'tv-body');
        body.append(el('div', 'tv-md-title', `<b>${esc(r.title)}</b>${pills(r, 0)}${r.detail ? `<span class="tv-muted">${esc(r.detail)}</span>` : ''}`));
        // every use, from the run: one view for all managers; a place opens in the editor and the manager steps aside
        if (r.sites) body.append(usesView(r.sites, ctx));
        else if (r.uses) body.append(Object.assign(el('div', 'tv-text tv-uses', ctx.markdown(r.uses)), { onclick: (e: Rec) => { if (e.target.closest('a.place')) ctx.close?.(); } }));
        // an emptied field with a `remove` edit goes; the others write their value, snapshots (`print`) printed together
        const saved = (fs: Rec, vals: Rec) => fs.some((f: Rec) => f.print) ? { nodes: fs.flatMap((f: Rec) => chosen(f, { value: vals[f.name] }).nodes ?? []) } : merge(fs.map((f: Rec) => !vals[f.name].trim() && f.remove ? f.remove : filled(f.edit, { value: vals[f.name] })));
        if (r.fields?.length) body.append(form(r.fields, r.save ?? 'Save', (vals: Rec, changed: Rec) => saved(r.fields.filter((f: Rec) => changed.has(f.name)), vals)));
        // a new field of the record: a name the run knows (or any) and its value
        if (r.more) body.append(form([{ name: 'name', label: 'new field', value: '', placeholder: 'field name', options: r.more.names, check: ['required', 'key', 'unique'], taken: (r.fields ?? []).map((f: Rec) => f.name) }, { name: 'value', value: '', placeholder: 'value', check: ['required', r.more.check ?? 'tex'] }], r.more.title, (vals: Rec) => filled(r.more.edit, vals)));
        for (const f of r.forms ?? []) body.append(form(f.fields, f.title, (vals: Rec) => chosen(f, vals), f.note));
        if (r.why) body.append(el('div', 'tv-text', `<p>${esc(r.why)}</p>`));
        if (r.table?.rows.length) body.append(RENDER.table!(r.table, view, ctx));
        // deleting is kept, but behind the uses: what a record is used by comes first
        // a record's own choice (a label written into the reference) stands first, unfolded
        const picks = (r.actions ?? []).filter((a: Rec) => a.close);
        if (picks.length) {
          const acts = el('div', 'tv-actions');
          for (const a of picks) acts.append(Object.assign(btn('tv-button tv-primary', esc(a.title)), { onclick: () => { ctx.apply(a.edit, kept()); ctx.close?.(); } }));
          body.children[0]!.after(acts);
        }
        const rest = (r.actions ?? []).filter((a: Rec) => !a.close);
        if (rest.length) {
          const acts = el('div', 'tv-actions');
          for (const a of rest) {
            const b = btn('tv-button' + (a.danger ? ' tv-danger' : ''), esc(a.title));
            b.disabled = !!a.disabled;
            b.title = a.disabled ?? '';
            b.onclick = () => ctx.apply(a.edit, kept());
            acts.append(b);
          }
          const why = rest.filter((a: Rec) => a.disabled || a.note).map((a: Rec) => `${a.title}: ${a.disabled ?? a.note}`);
          body.append(fold(rest.some((a: Rec) => a.danger) ? 'Delete…' : 'More actions', acts, why.length ? el('div', 'tv-text', why.map((w: Rec) => `<p>${esc(w)}</p>`).join('')) : null));
        }
        // one primary button in the pane: the record's own form, the others plain
        body.querySelectorAll('.tv-form .tv-primary').forEach((b, k) => { if (k) b.classList.remove('tv-primary'); });
        return body;
      };
      // labelled inputs; `go(values, changed names)` makes the edit, applied when every value is balanced
      // `more` fields fold under "More fields"; `options` offer names to an input; `note` says what it writes
      const form = (fields: Rec[], title: string, go: (vals: Rec, changed: Set<string>) => Rec | null, note?: string) => {
        const f = el('form', 'tv-form');
        const fold = fields.some((d: Rec) => d.more) ? el('details', 'tv-more', `<summary>More fields (${fields.filter((d: Rec) => d.more).length})</summary>`) : null;
        const ins = fields.map((d: Rec) => {
          const lab = el('label', 'tv-field', `<span>${esc(d.label ?? d.name)}</span>`);
          const i = Object.assign(el(d.choices ? 'select' : d.long ? 'textarea' : 'input', 'tv-input'), { spellcheck: false, name: d.name });
          if (d.choices) i.innerHTML = d.choices.map((c: Rec) => `<option${c === d.value ? ' selected' : ''}>${esc(c)}</option>`).join('');
          else { i.value = d.value ?? ''; i.dataset.was = i.value; }
          if (d.placeholder) i.placeholder = d.placeholder;
          if (d.options?.length) {
            const list = el('datalist', null, d.options.map((o: Rec) => `<option value="${esc(o)}">`).join(''));
            list.id = `tv-opts-${++optsId}`;
            i.setAttribute('list', list.id);
            lab.append(list);
          }
          lab.append(i);
          (d.more ? fold! : f).append(lab);
          // the server's checks of the field (dialogs.js `check`), the message under it
          return [d, i, d.choices ? null : self.satexDialogs.guard(i, d.check ?? ['balanced'], d.taken ?? [])] as [Rec, HTMLInputElement, ReturnType<Window['satexDialogs']['guard']> | null];
        });
        if (fold) f.append(fold);
        if (note) f.append(el('div', 'tv-text tv-note', `<p>${esc(note)}</p>`));
        const b = el('button', 'tv-button tv-primary', esc(title)), said = el('span', 'tv-muted');
        b.type = 'submit';
        f.append(el('div', 'tv-actions'));
        f.lastChild!.append(b, said);
        // a field showing a problem holds the button; a submit shows every problem, `needed` too
        f.oninput = () => { b.disabled = ins.some(([, i]) => i.getAttribute('aria-invalid') === 'true'); };
        f.onsubmit = (e) => {
          e.preventDefault();
          const bad = ins.filter(([, , g]) => g && !g.ok(true));
          if (bad.length) { b.disabled = true; return bad[0][1].focus(); }
          const vals = Object.fromEntries(ins.map(([d, i]) => [d.name, i.value]));
          const changed = new Set(ins.filter(([d, i]) => i.value !== (d.value ?? '')).map(([d]) => d.name));
          const out = changed.size || !fields.some((d: Rec) => 'value' in d) ? go(vals, changed) : null;
          if (out?.insert != null) ctx.insert?.(out.insert); else if (out?.nodes) self.satexSnapshot.write(ctx, out.nodes, (m) => { said.textContent = m; }, kept()); else if (out) ctx.apply(out, kept());
        };
        return f;
      };
      // closing with a field typed in and not written asks first
      ctx.guard?.(() => [...box.querySelectorAll('[data-was]')].some((i) => i.value !== i.dataset.was));
      box.append(md.node);
      md.start();
      return box;
    },
    converter: (s, view, ctx) => {
      const box = el('div', 'tv-converter');
      const per = Object.fromEntries(s.units.map((u: Rec) => [u.name, u.sp]));
      const L = self.satexLengths, opt = () => ({ dflt: unit.value, per });
      const show = (sp: number, u: string) => Number.isFinite(sp) ? L.show(sp, u, { per, decimals: 5 }).slice(0, -u.length) : '–';
      const head = el('div', 'tv-row');
      const field = L.field({ value: show(s.lo, s.unit), label: 'length', bare: true, onvalue: () => draw() });
      const input = field.input;
      const unit = el('select', 'tv-input', s.units.map((u: Rec) => `<option${u.name === s.unit ? ' selected' : ''}>${esc(u.name)}</option>`).join(''));
      unit.ariaLabel = 'unit';
      head.append(field, unit);
      const grid = el('div', 'tv-units');
      const sp = () => L.sp(input.value, opt()) ?? NaN;
      const draw = () => {
        grid.innerHTML = '';
        const range = s.lo !== s.hi && Math.abs(sp() - s.lo) <= 1;
        for (const u of s.units) {
          // the value written: rounded to `decimals`; exact when TeX reads it back as the same sp
          const v = +(sp() / per[u.name]).toFixed(s.decimals ?? 2), exact = !range && Math.round(v * per[u.name]) === sp();
          const cell = btn('tv-unit' + (exact ? ' exact' : ''), `<b>${range ? `${show(s.lo, u.name)} … ${show(s.hi, u.name)}` : show(sp(), u.name)}</b><span>${esc(u.name)}${exact ? ' · exact' : ''}</span>`);
          cell.disabled = !s.range || range || u.name === 'em' || u.name === 'ex' || !Number.isFinite(sp());
          cell.title = u.name === 'em' || u.name === 'ex' ? L.CANNOT : cell.disabled ? u.name : `write as ${v}${u.name}${exact ? ' (exact)' : ' (rounded)'}`;
          cell.onclick = () => ctx.apply([{ range: s.range, newText: `${v}${u.name}` }]);
          grid.append(cell);
        }
      };
      unit.onchange = () => { if (L.parts(input.value)?.unit) input.value = L.show(sp(), unit.value, { per, decimals: 5 }); draw(); };
      draw();
      box.append(head, grid);
      return box;
    },
    color: (s, view, ctx) => {
      const box = el('div', 'tv-color');
      const start = s.rgb ?? [0.5, 0.5, 0.5];
      // `name`: the closest color a name stands for here, written as that name
      const models = s.defined?.length && s.pick ? [...s.models, 'name'] : s.models;
      const specOf = (m: string, c: Rgb) => m === 'name' ? closest(c, s.defined)?.name ?? '' : SPEC[m](c);
      const parse = (m: string, text: string): Rgb | null => m === 'name' ? s.defined.find((d: Rec) => d.name === text.trim())?.rgb ?? null : PARSE[m]?.(text) ?? null;
      let hsb = toHsb(start), model = s.models[0];
      // the model and spec the source has: opened on them, an untouched dialog writes the same text
      const { def, own } = s.apply?.nodes ?? {}, [inModel, inSpec] = def ? [def.args[2]?.text, def.args[3]?.text] : own?.args[0]?.open === '[' ? [own.args[0].text, own.args[1]?.text] : [];
      const opened = inModel && s.models.includes(inModel.trim()) && s.rgb && !!parse(inModel.trim(), inSpec ?? '');
      if (opened) model = inModel.trim();
      const rgb = () => fromHsb(hsb);
      // the saturation/brightness square and the hue strip
      const pick = el('div', 'tv-pick');
      const square = el('div', 'tv-square'), dot = el('i', 'tv-dot'), hue = el('div', 'tv-hue'), knob = el('i', 'tv-knob');
      square.append(dot);
      hue.append(knob);
      const drag = (node: HTMLElement, f: (x: number, y: number) => void) => node.onpointerdown = (e) => {
        node.setPointerCapture(e.pointerId);
        const move = (ev: PointerEvent) => { const r = node.getBoundingClientRect(); f(clamp((ev.clientX - r.left) / r.width), clamp((ev.clientY - r.top) / r.height)); draw(); };
        move(e);
        node.onpointermove = move;
        node.onpointerup = () => { node.onpointermove = null; };
      };
      // the shared undo model (dialogs.js) when the page has it: one step per gesture
      const hist = self.satexDialogs?.history?.(() => hsb, (v: Rgb) => { hsb = v; draw(); });
      const settle = () => hist?.settle();
      for (const n of [square, hue]) n.addEventListener('pointerup', settle);
      drag(square, (x: number, y: number) => { hsb = [hsb[0], x, 1 - y]; });
      drag(hue, (x: number) => { hsb = [Math.min(x, 0.9999), hsb[1], hsb[2]]; });
      pick.append(square, hue);
      // was and is, then the spec in each model
      const side = el('div', 'tv-side');
      const swatch = el('div', 'tv-swatches', `<span class="tv-was" title="${esc(s.name)}"></span><span class="tv-is"></span>`);
      swatch.querySelector<HTMLElement>('.tv-was')!.style.background = s.rgb ? hex(s.rgb) : 'repeating-linear-gradient(45deg, #8884 0 4px, transparent 4px 8px)';
      const tabs = el('div', 'tv-tabs');
      for (const m of models) {
        const t = btn('tv-tab', esc(m));
        t.onclick = () => { model = m; draw(); };
        tabs.append(t);
      }
      const spec = Object.assign(el('input', 'tv-input tv-spec'), { spellcheck: false, ariaLabel: 'spec' });
      const HOW: Record<string, string> = { HTML: 'six hex digits, as 1A2B3C', rgb: 'three numbers 0 to 1, as 0.2,0.4,0.6', RGB: 'three numbers 0 to 255', cmyk: 'four numbers 0 to 1', gray: 'one number 0 to 1', hsb: 'three numbers 0 to 1', name: 'a color defined here' };
      spec.oninput = () => {
        const ok = !!parse(model, spec.value);
        spec.classList.toggle('tv-bad', !ok);
        spec.title = ok ? '' : `not a ${model} spec: ${(HOW as Rec)[model] ?? 'unknown model'}`;
      };
      spec.onchange = () => { const c = parse(model, spec.value); if (c) { hsb = toHsb(c); draw(); settle(); } };
      // the text typed is written as typed, where it says the color shown (cmyk has many spellings of one color)
      if (opened) spec.value = inSpec.trim();
      const typedSpec = () => { const c = model !== 'name' && !spec.value.trim().startsWith('#') ? parse(model, spec.value) : null; return c && hex(c) === hex(rgb()) ? spec.value.trim() : SPEC[model](rgb()); };
      // what does not read goes back to the color shown
      spec.onblur = () => { if (!parse(model, spec.value)) { spec.value = specOf(model, rgb()); spec.classList.remove('tv-bad'); spec.title = ''; } };
      // a color from anywhere on the screen (EyeDropper), else the system's picker
      const pickers = el('div', 'tv-pickers');
      const native = Object.assign(el('input', 'tv-native'), { type: 'color', title: "The system's color picker", ariaLabel: "the system's color picker" });
      native.oninput = () => { const c = PARSE.HTML(native.value); if (c) { hsb = toHsb(c); draw(); } };
      native.onchange = settle;
      pickers.append(native);
      if ('EyeDropper' in self) {
        const eye = btn('tv-button', 'Pick from screen');
        eye.onclick = async () => { try { const { sRGBHex } = await new self.EyeDropper().open(); const c = PARSE.HTML(sRGBHex); if (c) { hsb = toHsb(c); draw(); settle(); } } catch {} };
        pickers.append(eye);
      }
      const all = el('div', 'tv-specs');
      side.append(swatch, tabs, spec, pickers, all);
      // an xcolor expression, mixed from the colors defined here
      let expr: string | null = null;
      if (s.expressions) {
        const row = el('label', 'tv-expr', '<span>mix</span>');
        const input = Object.assign(el('input', 'tv-input'), { placeholder: 'red!40!blue', spellcheck: false, value: s.name.includes('!') ? s.name : '' });
        // the defined colors offered at each name of the expression (`red!40!ora` completes the last name), a slider for the share
        const names = el('datalist', '') as HTMLDataListElement, id = `tv-names-${Math.random().toString(36).slice(2, 8)}`;
        names.id = id;
        input.setAttribute('list', id);
        const offer = () => { const head = /^(.*!)?[^!]*$/.exec(input.value)?.[1] ?? ''; names.innerHTML = s.defined.map((d: Rec) => `<option value="${esc(head + d.name)}"></option>`).join(''); };
        const share = Object.assign(el('input', 'tv-share'), { type: 'range', min: '0', max: '100', step: '5', title: 'the share of the first color (red!40!blue: 40% red)' });
        const shareOf = () => { const m = /^([^!]+)!(\d+)(?:!(.*))?$/.exec(input.value.trim()); share.disabled = !m && !/^[^!]+$/.test(input.value.trim()); share.value = m ? m[2]! : '100'; };
        share.oninput = () => { const m = /^([^!]+)(?:!\d+(?:!(.*))?)?$/.exec(input.value.trim()); if (!m) return; input.value = `${m[1]}!${share.value}${m[2] ? `!${m[2]}` : ''}`; input.oninput!(new Event('input')); };
        share.onchange = () => settle();
        const run = () => { const c = mix(input.value, s.defined); expr = c ? input.value.trim() : null; input.classList.toggle('tv-bad', !c && !!input.value); if (c) { hsb = toHsb(c); draw(false); } };
        input.oninput = () => { run(); offer(); shareOf(); };
        offer();
        shareOf();
        row.append(input, names, share);
        side.append(row);
      }
      box.append(pick, side);
      // the colors defined at the position: picking one writes its name
      // grouped by who defined them, alike colors side by side; a long group shows a few and `+N`
      if (s.defined.length) {
        const list = el('div', 'tv-defined');
        const chip = (d: Rec) => {
          const b = btn('tv-chip', `<i style="background:${d.css}"></i>${esc(d.name)}`);
          b.title = s.pick ? `write ${d.name} here` : d.name;
          b.onclick = () => s.pick && s.apply ? writeName(d.name) : (hsb = toHsb(d.rgb), draw(), settle());
          return b;
        };
        for (const g of colorBand(s.defined)) {
          const row = el('div', 'tv-band', `<span class="tv-band-name">${esc(g.name === 'document' ? 'this document' : g.name)} <small>${g.colors.length}</small></span>`);
          const few = g.colors.length > BAND ? BAND - 1 : g.colors.length;
          row.append(...g.colors.slice(0, few).map(chip));
          if (few < g.colors.length) {
            const more = btn('tv-chip tv-more', `+${g.colors.length - few}`);
            more.title = `show all ${g.colors.length} colors of ${g.name}`;
            more.ariaExpanded = 'false';
            more.onclick = () => more.replaceWith!(...g.colors.slice(few).map(chip));
            row.append(more);
          }
          list.append(row);
        }
        box.append(el('h4', 'tv-h', 'Defined here'), list);
      }
      // the shared footer when the color is written somewhere (status, Cancel, the write button), else the undo tools alone
      const said = el('span', 'tv-muted');
      let foot: HTMLElement = el('div', 'tv-actions');
      if (hist && !s.apply) { foot.append(...hist.controls(), el('span', 'tv-muted tv-hint', esc(self.satexDialogs.HINT.replace('Enter applies, ', '')))); hist.keys(box); }
      if (s.apply) {
        const writeIt = () => {
          // Enter on a spec that does not read: said, the text kept
          if (document.activeElement === spec && !parse(model, spec.value)) { said.textContent = `Not a ${model} spec: ${HOW[model] ?? 'unknown model'}`; return; }
          if (expr && s.pick) return writeName(expr);
          // a color some name already has: that name, never its value spelled out
          const same = model === 'name' ? closest(rgb(), s.defined) : named();
          if (same && s.pick) return same.name === s.name ? ctx.apply([]) : writeName(same.name);
          // the snapshots filled: the command's `[model]{spec}`, else a definition and its name in place
          const { own, define, def } = s.apply.nodes, value = typedSpec();
          // an argument with no new text (`\textcolor`'s body, a definition's name) stays
          const args = (n: Rec, texts: Rec) => ({ ...n, args: n.args.map((a: Rec, i: number) => ({ ...a, text: texts[i] ?? a.text })) });
          print(def ? [args(def, { 2: model, 3: value })] : own ? [args(own, [model, value])] : [args(define, [s.apply.name, model, value]), { ...s.apply.nodes.name, body: s.apply.name }]);
        };
        foot = footer(box, ctx, { status: said, apply: writeIt, H: hist, tools: true }).el;
      }
      if (foot.children.length) box.append(foot);
      const print = (nodes: SnapNode[]) => self.satexSnapshot.write(ctx, nodes, (m) => { said.textContent = m; });
      /** `name` written in the slot, through the printer. */
      function writeName(name: string) { print([{ ...s.apply.nodes.name, body: name }]); }
      /** The defined color the picked one equals, the color's own name first. */
      function named() {
        const h = hex(rgb());
        const all = (s.defined ?? []).filter((d: Rec) => d.rgb && hex(d.rgb) === h);
        return all.find((d: Rec) => d.name === s.name) ?? all[0] ?? null;
      }
      function draw(clearExpr = true) {
        if (clearExpr) expr = null;
        const c = rgb();
        square.style.background = `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, ${hex(fromHsb([hsb[0], 1, 1]))})`;
        dot.style.left = `${hsb[1] * 100}%`; dot.style.top = `${(1 - hsb[2]) * 100}%`;
        knob.style.left = `${hsb[0] * 100}%`;
        swatch.querySelector<HTMLElement>('.tv-is')!.style.background = hex(c);
        for (const t of tabs.children) t.classList.toggle('on', t.textContent === model);
        if (document.activeElement !== spec && typedSpec() !== spec.value) spec.value = specOf(model, c);
        native.value = hex(c);
        // each model's value is its own action: a click writes the color in that model
        all.replaceChildren(...s.models.map((m: string) => {
          const b = el(s.apply ? 'button' : 'span', 'tv-spec-value' + (m === model ? ' on' : ''), `<b>${esc(m)}</b> ${esc(SPEC[m](c))}`);
          if (s.apply) { b.type = 'button'; b.title = `write as [${m}]{${SPEC[m](c)}}`; b.onclick = () => { model = m; draw(); foot.querySelector('.tv-primary')?.click(); }; }
          return b;
        }));
        const w = foot.querySelector('.tv-primary');
        const same = !expr && s.pick && (model === 'name' ? closest(c, s.defined) : named());
        if (w) w.textContent = expr ? `Write ${expr}` : same ? (same.name === s.name ? `Keep ${s.name}` : `Write ${same.name}`) : s.apply.nodes.define ? `Define ${s.apply.name} as ${model} ${typedSpec()}` : `Write [${model}]{${typedSpec()}}`;
      }
      draw();
      return box;
    },
  };

  // drawings (tikz plugin): a picture's text as statements; nodes `\node[…] (n) at (x,y) {…};`,
  // or placed relative to another (`right of=a`, `right=of a`), arrows `\draw[->] (a.north) -- (b);`,
  // matrices of nodes and layer blocks are edited, any other statement is kept as code
  const NUM = String.raw`(-?\d*\.?\d+)\s*(?:cm)?`;
  const POINT = new RegExp(String.raw`^\s*${NUM}\s*,\s*${NUM}\s*$`);
  const END = String.raw`\(\s*([\w -]+?)\s*(?:\.\s*([A-Za-z][\w ]*?|-?\d*\.?\d+))?\s*\)`;
  const EDGE = new RegExp(String.raw`^\\draw\s*(?:\[((?:[^\[\]]|\[[^\]]*\])*)\])?\s*${END}\s*(--|to\b\s*(?:\[([^\]]*)\])?)\s*(?:node\s*(?:\[([^\]]*)\])?\s*\{([^{}]*)\}\s*)?${END}\s*;$`);
  const PATH = /^\\draw\s*(?:\[[^\]]*\])?\s*(\([^()]*\)(?:\s*--\s*\([^()]*\))+)\s*;$/;
  /** An option list split at its top-level commas. */
  const opts = (s = ''): string[] => {
    const out: string[] = [];
    let depth = 0, from = 0;
    for (let i = 0; i <= s.length; i++) {
      if (s[i] === '{') depth++;
      else if (s[i] === '}') depth--;
      else if (i === s.length || (s[i] === ',' && !depth)) { out.push(s.slice(from, i).trim()); from = i + 1; }
    }
    return out.filter(Boolean);
  };
  /** `key=value` as `[key, value]`, a value's outer braces dropped; a bare key has value ''. */
  const kv = (o: string): [string, string] => { const i = o.indexOf('='); return i < 0 ? [o.trim(), ''] : [o.slice(0, i).trim(), o.slice(i + 1).trim().replace(/^\{([^]*)\}$/, '$1')]; };
  /** `list` with `key`'s entries replaced by `key=value`, or dropped for null. */
  const setOpt = (list: string[], key: string, value: string | null) => {
    const i = list.findIndex((o) => kv(o)[0] === key), out = list.filter((o) => kv(o)[0] !== key);
    if (value != null) out.splice(i < 0 ? out.length : i, 0, value === '' ? key : `${key}=${/[,=]/.test(value) ? `{${value}}` : value}`);
    return out;
  };
  /** `->`, `Stealth-{Latex[open]}`: an arrow option's start and end tips, else null. */
  const tipsOf = (o: string): [string, string] | null => {
    const cuts: number[] = [];
    for (let i = 0, d = 0; i < o.length; i++) {
      const c = o[i];
      if ('{['.includes(c)) d++;
      else if ('}]'.includes(c)) d--;
      else if (!d && c === '=') return null;
      else if (!d && c === '-') cuts.push(i);
    }
    return cuts.length === 1 ? [o.slice(0, cuts[0]).trim(), o.slice(cuts[0] + 1).trim()] : null;
  };
  const fmt = (v: number | string) => String(+(+v).toFixed(3));
  /** The document's length convention (pdfedit.ts `convention`: its unit and decimals, `conventions.lengths` where it shows
   * none; `strict`: null then), null where the resolver is not loaded (VS Code). */
  const lenConv = (text: string, strict = false): { unit: string; dec: number } | null => (self as any).satexTikzMove?.convention(text, false, strict) ?? null;
  /** `v` cm written in convention `c`, else in cm as the canvas writes it. */
  const lenIn = (v: number, c: { unit: string; dec: number } | null) => (c?.unit ? (self as any).satexTikzMove.written(v, c) : `${fmt(v)}cm`);
  // a length in cm; a bare number is pt, as pgf reads a length
  const cm = (s?: string) => self.satexLengths.to(s ?? '', 'cm');
  const SIDES: Record<string, number[]> = { right: [1, 0], left: [-1, 0], above: [0, 1], below: [0, -1] };
  /** The words of a direction: `[1, 1]` is `above right`. */
  const words = ([dx, dy]: number[]) => [dy > 0 ? 'above' : dy < 0 ? 'below' : '', dx > 0 ? 'right' : dx < 0 ? 'left' : ''].filter(Boolean).join(' ');
  /** `right of=a` (centers apart, tikz) or `above right=1cm of a` (borders apart, positioning). */
  function placement(o: string): Place | null {
    const m = o.match(/^((?:above|below)?\s*(?:left|right)?)\s*(?:of\s*=\s*(.+)|=\s*(?:(.+?)\s+)?of\s+(.+))$/);
    if (!m || !m[1].trim()) return null;
    const dir = m[1].trim().split(/\s+/).reduce((v, w) => [v[0]! + SIDES[w]![0]!, v[1]! + SIDES[w]![1]!], [0, 0]);
    return m[2] != null ? { dir, of: m[2].trim(), centers: true, opt: null } : { dir, of: m[4]!.trim(), dist: m[3], opt: null };
  }
  /** A placement's option text again. */
  const placeText = (p: Place) => p.centers ? `${words(p.dir)} of=${p.of}` : `${words(p.dir)}=${p.dist ? `${p.dist} ` : ''}of ${p.of}`;
  /** A matrix of nodes' cells: `|[opts] (name)| text` split at `&` and `\\`, unnamed ones `m-r-c`. */
  function cellsOf(body: string, m: string): Item[] | null {
    const rows: string[][] = [];
    let row: string[] = [], depth = 0, from = 0;
    const end = (i: number) => { row.push(body.slice(from, i).trim()); from = i; };
    for (let i = 0; i < body.length; i++) {
      const c = body[i];
      if (c === '{') depth++;
      else if (c === '}') depth--;
      else if (depth) { if (c === '\\') i++; }
      else if (c === '&') { end(i); from = i + 1; }
      else if (c === '\\' && body[i + 1] === '\\') { end(i); rows.push(row); row = []; from = ++i + 1; }
      else if (c === '\\') i++;
    }
    end(body.length);
    if (row.some(Boolean)) rows.push(row);
    const cells: Item[] = [];
    for (const [r, texts] of rows.entries()) for (const [c, t] of texts.entries()) {
      if (!t) continue;
      const k = t.match(/^\|\s*(?:\[([^\]]*)\])?\s*(?:\(([\w -]+)\))?\s*\|\s*([^]*)$/);
      if (/\\node\b|\|/.test(k ? k[3] : t)) return null;
      cells.push({ type: 'node', cell: true, row: r, col: c, name: k?.[2]?.trim() ?? `${m}-${r + 1}-${c + 1}`, named: !!k?.[2], opts: opts(k?.[1]), label: k ? k[3] : t, at: true, x: 0, y: 0 } as Item);
    }
    return cells;
  }
  /** `\node`/`\coordinate`/`\matrix`: options, name, `at` and options in any order, then `{label};`. */
  function nodeOf(code: string): Item | null {
    const head = code.match(/^\\(node|coordinate|matrix)\b/);
    if (!head) return null;
    let i = head[0].length;
    const n: { coordinate: boolean; opts: string[]; name: string | null; at: RegExpMatchArray | null; atNode?: string; label: string | null } = { coordinate: head[1] === 'coordinate', opts: [], name: null, at: null, label: '' };
    const group = (open: string, close: string) => {
      for (let j = i, depth = 0; j < code.length; j++) {
        if (code[j] === '\\') j++;
        else if (code[j] === open) depth++;
        else if (code[j] === close && --depth === 0) { const s = code.slice(i + 1, j); i = j + 1; return s; }
      }
      return null;
    };
    for (;;) {
      i += code.slice(i).match(/^\s*/)![0].length;
      if (code[i] === '[') { const o = group('[', ']'); if (o == null) return null; n.opts.push(...opts(o)); }
      else if (code[i] === '(' && n.name == null) n.name = group('(', ')');
      else if (/^at\s*\(/.test(code.slice(i)) && !n.at && !n.atNode) {
        i = code.indexOf('(', i);
        const g = group('(', ')') ?? '';
        // `at (b)`: another node's center, shifts on top (`xshift=2cm`)
        if (/^\s*[A-Za-z][\w -]*\s*$/.test(g)) n.atNode = g.trim();
        else if (!(n.at = g.match(POINT))) return null;
      }
      else break;
    }
    if (!n.coordinate) { if (code[i] !== '{') return null; n.label = group('{', '}'); }
    if (n.label == null || !/^\s*;$/.test(code.slice(i)) || !/^[\w -]+$/.test(n.name ?? '')) return null;
    const p = n.opts.map(placement), k = p.findIndex(Boolean);
    // two placements, or one with `at`: the last wins in TikZ, kept as code here
    if (p.filter(Boolean).length > (n.at || n.atNode ? 0 : 1)) return null;
    const place: Place | null = n.atNode ? { dir: [0, 0], of: n.atNode, shift: true, opt: null } : k < 0 ? null : { ...p[k]!, opt: n.opts[k]! };
    const { atNode, ...rest } = n;
    const out = { ...rest, name: n.name!.trim(), x: n.at ? +n.at[1]! : 0, y: n.at ? +n.at[2]! : 0, at: !!n.at, place } as Item;
    if (head[1] !== 'matrix') return out;
    // a matrix: of nodes, placed by `at`
    const cells = n.opts.includes('matrix of nodes') && !out.place && cellsOf(n.label!, out.name);
    if (!cells) return null;
    for (const c of cells) c.parent = out;
    return { ...out, matrix: true, cells };
  }
  /** Options that move a path: where its points land is not the text's coordinates. */
  const MOVES = /^(?:[xy]?shift|[xy]?scale|[xy]?slant|rotate.*|cm|[xyz]|transform.*|turn.*)$/;
  /** A plain `\\draw` through points and nodes: lines (closed too), one Bézier curve, a smooth plot, a rectangle, a circle or an ellipse. */
  function pathOf(code: string): Partial<Item> | null {
    const m = code.match(/^\\draw(?![A-Za-z@])\s*(?:\[((?:[^[\]]|\[[^\]]*\])*)\])?\s*([^;%]*?)\s*;$/), o = opts(m?.[1]);
    if (!m || o.some((x) => MOVES.test(kv(x)[0]))) return null;
    const bits = (m[2]!.match(/\([^()]*\)|[^()]+/g) ?? []).map((b) => b.trim().replace(/\s+/g, ' ')).filter(Boolean);
    const pts = bits.filter((b) => b[0] === '(').map((b): PathPoint | null => {
      const n = b.slice(1, -1).match(POINT), e = !n && b.match(new RegExp(`^${END}$`));
      return n ? { p: [+n[1]!, +n[2]!] } : e ? { p: [0, 0], of: e[1]!.trim(), at: e[2]?.trim() ?? '' } : null;
    });
    const joins = bits.map((b) => (b[0] === '(' ? 'P' : b)).join(''), plot = /^plot ?\[smooth( cycle)?\] ?coordinates ?\{P+\}$/.exec(joins), closed = joins.endsWith('-- cycle');
    const it = { type: 'path', arrow: o.find(tipsOf) ?? '-', opts: o.filter((x) => !tipsOf(x)), label: '', closed: closed || !!plot?.[1] }, [a, b] = pts;
    if (/^P(?:circle|ellipse)P$/.test(joins)) {
      const r = bits[2]!.match(/^\( ?(\d*\.?\d+)(?: and (\d*\.?\d+))? ?\)$/);
      return r && a && !a.of ? { ...it, form: 'ellipse', pts: [-1, 1].map((d) => ({ p: [a.p[0]! + d * +r[1]!, a.p[1]! + d * +(r[2] ?? r[1]!)] })) } : null;
    }
    if (pts.length < 2 || !pts.every((p) => p)) return null;
    const form = plot ? 'smooth' : /^(?:P--)+(?:P| cycle)$/.test(joins) ? 'line' : joins === 'P.. controlsPandP..P' ? 'curve' : joins === 'PrectangleP' && !a!.of && !b!.of ? 'rectangle' : null;
    return form && { ...it, form, pts: pts as PathPoint[] };
  }
  const LAYER_OPEN = /^\\(?:begin\s*\{pgfonlayer\}|pgfonlayer)\s*\{([^{}]*)\}/;
  const LAYER_CLOSE = /^\\(?:end\s*\{pgfonlayer\}|endpgfonlayer\b)/;
  const STATEMENT = /^\\(node|coordinate|matrix|pic|draw|path|fill|filldraw|shade|clip)(?![A-Za-z@])/;
  /** Whether `code` is one macro call and its arguments, a statement without `;` (`\pingu[hat]`). */
  const callOnly = (code: string) => {
    let s = code, was = '';
    while (s !== was) { was = s; s = s.replace(/\{[^{}]*\}|\[[^[\]{}]*\]/g, ''); }
    return /^\\[A-Za-z@]+\*?\s*$/.test(s) && !STATEMENT.test(s);
  };
  /** The leading blank lines and comments of a statement's text, and its code. */
  const piece = (text: string) => { const code = text.replace(/^(\s|%[^\n]*\n?)*/, ''); return { text, lead: text.slice(0, text.length - code.length), code }; };
  /**
   * A picture's body as statements `{text, lead, code, type, layer…}` and the text after the last.
   * Layer blocks (`pgfonlayer`, a scope with a key of `layerKeys` that opens a layer) are items of
   * their own; the statements in one carry its layer.
   */
  function parse(body: string, layerKeys: Record<string, string> = {}): Parsed {
    const items: Item[] = [], blocks: { open: Item; scope?: boolean }[] = [];
    let depth = 0, from = 0, groups = 0, glued = false;
    // the innermost layer block; a statement in a plain scope inside one cannot leave it
    const open = () => blocks.findLast((b) => b.open.layer)?.open ?? null;
    const cut = (i: number, semi: boolean) => {
      const inner = blocks.at(-1)?.open, it = { ...piece(body.slice(from, i)), type: 'code', layer: open()?.layer ?? 'main', block: inner?.layer ? inner : null, nested: !!(inner && !inner.layer && open()) } as Item;
      const n = !glued && nodeOf(it.code), e = !glued && it.code.match(EDGE);
      if (n) Object.assign(it, { type: n.matrix ? 'matrix' : 'node' }, n);
      else if (e) {
        const o = opts(e[1]);
        Object.assign(it, { type: 'edge', arrow: o.find(tipsOf) ?? '-', opts: o.filter((x) => !tipsOf(x)), from: e[2].trim(), fromAt: e[3]?.trim() ?? '', at: e[6] ?? '', label: e[7] ?? '', to: e[8].trim(), toAt: e[9]?.trim() ?? '' });
        // `to[bend left]`: a curve; its own options kept with the operation
        if (e[4] !== '--') it.via = e[5] ?? '';
      } else if (!glued && blocks.every((b) => b.open.layer)) Object.assign(it, pathOf(it.code));
      if (it.cells) for (const c of it.cells) c.parent = it;
      items.push(it);
      from = i;
      // `\foreach \x in {…}` with its body on the next line: that statement is the loop's
      glued = !semi && groups < 2 && /^\\foreach\b/.test(it.code);
      groups = 0;
    };
    // a block's begin or end as an item; text before it without `;` stays code
    const mark = (i: number, len: number, what: Partial<Item>) => {
      if (body.slice(from, i).trim()) cut(i, false);
      const it = { ...piece(body.slice(from, i + len)), type: 'layer', ...what } as Item;
      items.push(it);
      from = i + len;
      glued = false;
      return it;
    };
    for (let i = 0; i < body.length; i++) {
      const c = body[i];
      if (c === '\\') {
        const rest = depth ? '' : body.slice(i);
        let m;
        if ((m = rest.match(LAYER_OPEN))) {
          const it = mark(i, m[0].length, { layer: m[1].trim() });
          blocks.push({ open: it });
          i += m[0].length - 1;
        } else if ((m = rest.match(LAYER_CLOSE)) && blocks.at(-1)?.open && !blocks.at(-1)!.scope) {
          blocks.pop()!.open.closeCode = mark(i, m[0].length, { close: true }).code;
          i += m[0].length - 1;
        } else if ((m = rest.match(/^\\begin\s*\{scope\}\s*(?=\[)/))) {
          // the scope's options: one that opens a layer makes it a block
          let j = i + m[0].length, d = 0;
          for (; j < body.length; j++) { if (body[j] === '[' || body[j] === '{') d++; else if ((body[j] === ']' || body[j] === '}') && --d === 0) break; }
          const layer = opts(body.slice(i + m[0].length + 1, j)).map((o) => layerKeys[kv(o)[0]]).find(Boolean);
          blocks.push({ open: mark(i, j + 1 - i, layer ? { layer } : { scope: true }), scope: true });
          i = j;
        } else if ((m = rest.match(/^\\begin\s*\{scope\}/))) {
          blocks.push({ open: mark(i, m[0].length, { scope: true }), scope: true });
          i += m[0].length - 1;
        } else if ((m = rest.match(/^\\end\s*\{scope\}/)) && blocks.at(-1)?.scope) {
          blocks.pop()!.open.closeCode = mark(i, m[0].length, { close: true }).code;
          i += m[0].length - 1;
        } else {
          // a macro call before it ends before the spaces and comments between them
          const before = STATEMENT.test(rest) ? body.slice(from, i).replace(/(?:\s|%[^\n]*\n)*$/, '') : '';
          if (before && callOnly(piece(before).code)) cut(from + before.length, false);
          i++;
        }
        continue;
      }
      if (c === '%') { while (i < body.length && body[i] !== '\n') i++; continue; }
      if ('{['.includes(c)) groups += +(depth++ === 0 && c === '{');
      else if ('}]'.includes(c)) {
        // a group closed at the end of its line (`\foreach … { … }`) ends a statement too
        if (--depth === 0 && c === '}' && /^[ \t]*(%[^\n]*)?\n/.test(body.slice(i + 1))) cut(i + 1, false);
      } else if (c === ';' && depth === 0) cut(i + 1, true);
    }
    return { items, tail: body.slice(from) };
  }
  /** A picture's transform as `[a, b, c, d]` (x' = ax + by, y' = cx + dy): where its text's coordinates land on the canvas. */
  type Xf = [number, number, number, number];
  const ID: Xf = [1, 0, 0, 1];
  const fwd = (m: Xf, x: number, y: number): [number, number] => [m[0] * x + m[1] * y, m[2] * x + m[3] * y];
  const back = (m: Xf, x: number, y: number): [number, number] => { const det = m[0] * m[3] - m[1] * m[2] || 1; return [(m[3] * x - m[1] * y) / det, (m[0] * y - m[2] * x) / det]; };
  /** The picture's `scale`, `xscale`, `yscale`, `rotate` (each applies to the ones before it, as TikZ does) and `x`, `y` unit lengths. */
  const picXf = (list: [string, string, string][]): Xf => {
    const num = (v: string) => (Number.isFinite(parseFloat(v)) ? parseFloat(v) : null);
    let m: Xf = ID;
    for (const [key, v] of list) {
      const t = num(v);
      // 0 is a factor half typed (`0.5`): it would put every node at the origin for good
      if (t == null || (t === 0 && key !== 'rotate') || !['scale', 'xscale', 'yscale', 'rotate'].includes(key)) continue;
      const r = key === 'rotate' ? (t * Math.PI) / 180 : 0, o: Xf = key === 'rotate' ? [Math.cos(r), -Math.sin(r), Math.sin(r), Math.cos(r)] : [key === 'yscale' ? 1 : t, 0, 0, key === 'xscale' ? 1 : t];
      m = [m[0] * o[0] + m[1] * o[2], m[0] * o[1] + m[1] * o[3], m[2] * o[0] + m[3] * o[2], m[2] * o[1] + m[3] * o[3]];
    }
    const unit = (key: string) => { const v = list.find(([k]) => k === key)?.[1]; return v && /^[-\d.]/.test(v) ? cm(v) || 1 : 1; };
    const [ux, uy] = [unit('x'), unit('y')];
    return [m[0] * ux, m[1] * uy, m[2] * ux, m[3] * uy];
  };
  // `at` only where the text had one or a drag put one: a relative node stays relative; `k` the picture's transform
  const nodeText = (n: Item, k: Xf = ID) => {
    const [tx, ty] = back(k, n.x, n.y), at = n.place?.shift ? ` at (${n.place.of})` : n.at ? ` at (${fmt(tx)},${fmt(ty)})` : '';
    return n.coordinate ? `\\coordinate (${n.name})${at};` : `\\node${n.opts.length ? `[${n.opts.join(', ')}]` : ''} (${n.name})${at} {${n.label}};`;
  };
  const cellText = (c: Item) => (c.opts.length || c.named ? `|${c.opts.length ? `[${c.opts.join(', ')}]` : ''}${c.named ? `${c.opts.length ? ' ' : ''}(${c.name})` : ''}| ` : '') + c.label;
  const matrixText = (m: Item, k: Xf = ID, indent = '  ') => {
    const cs = m.cells!, rows = Math.max(...cs.map((c) => c.row)) + 1, cols = Math.max(...cs.map((c) => c.col)) + 1;
    const grid = Array.from({ length: rows }, (_, r) => Array.from({ length: cols }, (_, c) => cs.find((x) => x.row === r && x.col === c && !x.deleted)));
    // a row ends at its last node: no empty cells after it
    const lines = grid.map((r) => `${indent}  ${r.slice(0, r.findLastIndex(Boolean) + 1).map((c) => (c ? cellText(c) : '')).join(' & ')} \\\\`);
    return `\\matrix (${m.name}) [${m.opts.join(', ')}]${m.at ? ` at (${back(k, m.x, m.y).map(fmt).join(',')})` : ''} {\n${lines.join('\n')}\n${indent}};`;
  };
  const end = (name: string, at?: string) => `(${name}${at ? `.${at}` : ''})`;
  /** A bend makes a curve only on a `to` path: an arrow with one is written with `to`. */
  const bends = (list: string[]) => list.some((o) => /^bend (left|right)\b/.test(o));
  const edgeText = (e: Item) => {
    const o = [...(e.arrow === '-' ? [] : [e.arrow]), ...e.opts];
    const op = e.via != null || bends(e.opts) ? `to${e.via ? `[${e.via}]` : ''}` : '--';
    return `\\draw${o.length ? `[${o.join(', ')}]` : ''} ${end(e.from, e.fromAt)} ${op} ${e.label ? `node[${e.at || 'above'}] {${e.label}} ` : ''}${end(e.to, e.toAt)};`;
  };
  const pathText = (i: Item, k: Xf = ID) => {
    const at = (p: number[]) => back(k, p[0]!, p[1]!), pt = (q: PathPoint) => q.of ? end(q.of, q.at) : `(${at(q.p).map(fmt).join(',')})`, P = i.pts.map(pt);
    const [[x0, y0], [x1, y1]] = [at(i.pts[0]!.p), at(i.pts[1]!.p)], rx = fmt(Math.abs(x1 - x0) / 2), ry = fmt(Math.abs(y1 - y0) / 2);
    const o = [...(i.arrow === '-' ? [] : [i.arrow]), ...i.opts];
    const body = i.form === 'curve' ? `${P[0]} .. controls ${P[1]} and ${P[2]} .. ${P[3]}` : i.form === 'smooth' ? `plot[smooth${i.closed ? ' cycle' : ''}] coordinates {${P.join(' ')}}`
      : i.form === 'rectangle' ? P.join(' rectangle ') : i.form === 'ellipse' ? `(${fmt((x0 + x1) / 2)},${fmt((y0 + y1) / 2)}) ${rx === ry ? `circle (${rx})` : `ellipse (${rx} and ${ry})`}` : P.join(' -- ') + (i.closed ? ' -- cycle' : '');
    return `\\draw${o.length ? `[${o.join(', ')}]` : ''} ${body};`;
  };
  /**
   * The body again: untouched statements as they were, edited and new ones written out. One
   * moved to another layer is written where it stood, out of its block and into one of its own.
   */
  function emit({ items, tail }: Parsed, k: Xf = ID) {
    const indent = items.find((i) => i.lead.includes('\n'))?.lead.split('\n').pop() ?? '  ';
    const stmt = (i: Item) => i.type === 'matrix' ? matrixText(i, k, indent) : i.type === 'node' ? nodeText(i, k) : i.type === 'path' ? pathText(i, k) : edgeText(i);
    const text = (i: Item) => {
      // a statement of the text keeps its own lead, none too (`\node…;` first in `\begin{tikzpicture}\node…;`)
      const nl = `\n${i.lead.includes('\n') ? i.lead.split('\n').pop() : indent}`, first = i.lead || (i.text != null ? '' : nl);
      if (!i.moved) return first + stmt(i);
      const own = i.layer === 'main' ? `${first}${stmt(i)}` : `${first}\\begin{pgfonlayer}{${i.layer}}${nl}  ${stmt(i)}${nl}\\end{pgfonlayer}`;
      if (!i.block) return own;
      // the block's end and begin again at the block's indent
      const bl = `\n${i.block.lead.split('\n').pop()}`;
      return `${first.replace(/\n[ \t]*$/, '') || ''}${bl}${i.block.closeCode}${nl}${own.slice(first.length)}${bl}${i.block.code}`;
    };
    // new: neither read from the text nor standing in for a statement of it (toMatrix keeps its first node's lead)
    const fresh = (i: Item) => i.text == null && !i.lead;
    const kept = items.filter((i) => !i.deleted && !fresh(i)), added = items.filter((i) => !i.deleted && fresh(i));
    // new statements go after the last one's line, its comment included
    const line = tail.match(/^[^\n]*/)![0];
    return kept.map((i) => i.dirty || i.moved ? text(i) : i.text).join('') + line + added.map(text).join('') + tail.slice(line.length);
  }
  /** Moves `it` to `layer`; written where it stands. */
  const toLayer = (it: Item, layer: string) => { if (it.nested) return; it.layer = layer; it.moved = layer !== (it.block?.layer ?? 'main'); };
  /**
   * The nodes in a grid as one `matrix of nodes`, centers kept: equal steps between origins, the
   * matrix anchored at its first node. Null, with why, when they are not in a grid.
   */
  function toMatrix(state: Parsed, nodes: Item[], name: string, k: Xf = ID): { why?: string; matrix?: Item } {
    if (nodes.length < 2) return { why: 'needs two nodes or more' };
    if (k[1] || k[2]) return { why: 'the picture is turned' };
    if (nodes.some((n) => n.coordinate || n.cell || n.layer !== 'main' || /&|\\\\/.test(n.label))) return { why: 'only plain nodes on the main layer' };
    const axis = (vs: number[]) => {
      const u = [...new Set(vs.map((v) => +v.toFixed(3)))].sort((a, b) => a - b);
      const step = Math.min(...u.slice(1).map((v, i) => v - u[i]));
      if (u.length > 1 && !u.every((v) => Math.abs((v - u[0]) / step - Math.round((v - u[0]) / step)) < 1e-3)) return null;
      return { lo: u[0]!, hi: u.at(-1)!, step: u.length > 1 ? step : 0 };
    };
    const X = axis(nodes.map((n) => n.x)), Y = axis(nodes.map((n) => n.y));
    if (!X || !Y) return { why: 'the nodes are not in a grid' };
    const at = (n: Item) => [Y.step ? Math.round((Y.hi - n.y) / Y.step) : 0, X.step ? Math.round((n.x - X.lo) / X.step) : 0];
    if (new Set(nodes.map((n) => at(n).join())).size < nodes.length) return { why: 'two nodes share a cell' };
    const first = nodes.reduce((a, b) => (state.items.indexOf(a) < state.items.indexOf(b) ? a : b));
    const m = { type: 'matrix', matrix: true, dirty: true, lead: first.lead, layer: 'main', name, label: '', at: true, x: first.x, y: first.y, coordinate: false, place: null,
      opts: ['matrix of nodes', ...(Y.step ? [`row sep={${fmt(Y.step)}cm,between origins}`] : []), ...(X.step ? [`column sep={${fmt(X.step)}cm,between origins}`] : []), `matrix anchor=${first.name}.center`] } as Item;
    m.cells = nodes.map((n) => {
      const [row, col] = at(n);
      const own = n.opts.filter((o) => o !== n.place?.opt && !/^[xy]shift\b|^node distance\b/.test(o));
      return { type: 'node', cell: true, parent: m, row, col, name: n.name, named: true, opts: own, label: n.label, at: true, x: n.x, y: n.y } as Item;
    });
    state.items.splice(state.items.indexOf(first), 1, m);
    for (const n of nodes) n.deleted = true;
    return { matrix: m };
  }
  /** Where a matrix's cells stand: steps between origins from its anchor cell, else null. */
  function cellPlaces(m: Item) {
    const o = new Map(m.opts.map(kv));
    const sep = (k: string) => { const [len, how] = (o.get(k) ?? '').split(',').map((s) => s.trim()); return how === 'between origins' ? cm(len) : o.has(k) ? null : 0; };
    const [rs, cs] = [sep('row sep'), sep('column sep')];
    const anchor = (o.get('matrix anchor') ?? '').match(/^(.+)\.center$/)?.[1], a = m.cells!.find((c) => c.name === anchor);
    if (rs == null || cs == null || !a || !m.at) return null;
    return m.cells!.map((c) => [m.x + (c.col - a.col) * cs, m.y - (c.row - a.row) * rs]);
  }
  // Mermaid flowcharts (`graph TD`, `A[x] -->|y| B((z))`)
  const MNODE = /^\s*([A-Za-z_][\w]*)\s*(?:\(\((.*?)\)\)|\[(.*?)\]|\((.*?)\)|\{(.*?)\})?/;
  const MLINK = /^\s*(?:(<-->|-->|---|==>|-\.->)|--\s*(.+?)\s*(-->|---))\s*(?:\|([^|]*)\|)?/;
  const unquote = (s?: string) => s?.trim().replace(/^"(.*)"$/, '$1').replace(/#quot;/g, '"');
  /** A flowchart's nodes in order of appearance and its edges. */
  function mermaidIn(src: string): Graph {
    const nodes = new Map<string, MNode>(), edges: MEdge[] = [];
    let dir = 'TD';
    const node = (m: RegExpMatchArray) => {
      const [, id, circle, rect, round, rhomb] = m;
      const label = unquote(circle ?? rect ?? round ?? rhomb);
      const n: MNode = nodes.get(id!) ?? { name: id!, label: id!, shape: 'rectangle', x: 0, y: 0 };
      if (label != null) Object.assign(n, { label, shape: circle != null ? 'circle' : round != null ? 'rounded' : 'rectangle' });
      nodes.set(id!, n);
      return id!;
    };
    for (const line of src.split(/\n|;/).map((l) => l.replace(/%%.*/, '').trim()).filter(Boolean)) {
      const head = line.match(/^(?:graph|flowchart)\s+(TD|TB|LR|RL|BT)\b/);
      if (head) { dir = head[1] === 'TB' ? 'TD' : head[1]; continue; }
      let m = line.match(MNODE), rest = line;
      if (!m) continue;
      let from = node(m);
      rest = rest.slice(m[0].length);
      while ((m = rest.match(MLINK))) {
        rest = rest.slice(m[0].length);
        const t = rest.match(MNODE);
        if (!t) break;
        rest = rest.slice(t[0].length);
        const to = node(t), kind = m[1] ?? m[3];
        edges.push({ from, to, arrow: kind === '<-->' ? '<->' : kind === '---' ? '-' : '->', label: unquote(m[4] ?? m[2]) ?? '' });
        from = to;
      }
    }
    return { dir, nodes: [...nodes.values()], edges };
  }
  /** Positions by rank (the longest path from a source), `spacing` cm apart, centered per rank. */
  function layout({ dir, nodes, edges }: Graph, spacing = 2) {
    // a depth-first walk in order of appearance drops the edges that close a cycle
    const state = new Map<string, number>(), dag: MEdge[] = [];
    const walk = (u: string) => {
      state.set(u, 1);
      for (const e of edges.filter((e) => e.from === u)) if (!state.has(e.to)) { dag.push(e); walk(e.to); } else if (state.get(e.to) === 2) dag.push(e);
      state.set(u, 2);
    };
    for (const n of nodes) if (!state.has(n.name)) walk(n.name);
    const rank = new Map<string, number>(nodes.map((n): [string, number] => [n.name, 0]));
    for (let k = 0; k < nodes.length; k++) for (const e of dag) rank.set(e.to, Math.max(rank.get(e.to)!, rank.get(e.from)! + 1));
    const per = new Map<number, MNode[]>();
    for (const n of nodes) per.set(rank.get(n.name)!, [...(per.get(rank.get(n.name)!) ?? []), n]);
    // boxes side by side are as far apart as the widest label needs (a letter about 0.19cm, the box's inner sep, a gap)
    const widest = Math.max(0, ...nodes.map((n) => Math.max(...(n.label || n.name).split('\\\\').map((l) => plain(l).length)))) * 0.19 + 1, sideways = dir === 'LR' || dir === 'RL';
    const [high, wide] = sideways ? [spacing, Math.max(spacing, widest)] : [Math.max(spacing, widest), spacing];
    for (const [r, row] of per) row.forEach((n, i) => {
      const across = (i - (row.length - 1) / 2) * high, along = r * wide;
      [n.x, n.y] = ({ TD: [across, -along], BT: [across, along], LR: [along, -across], RL: [-along, -across] } as Record<string, [number, number]>)[dir] ?? [across, -along];
    });
    return nodes;
  }
  const SHAPE_OPTS: Record<string, string[]> = { rectangle: ['draw'], circle: ['draw', 'circle'], rounded: ['draw', 'rounded corners'], text: [] };
  const shapeOf = (n: MNode) => n.opts?.includes('circle') ? 'circle' : n.opts?.some((o) => /^rounded corners\b/.test(o)) ? 'rounded' : n.shape ?? 'rectangle';
  const id = (s: string) => s.replace(/\W/g, '_');
  /** The flowchart of `nodes` and `edges`, top-down unless wider than tall. */
  function mermaidOut(nodes: MNode[], edges: MEdge[]) {
    const xs = nodes.map((n) => n.x), ys = nodes.map((n) => n.y);
    const wide = nodes.length && Math.max(...xs) - Math.min(...xs) > Math.max(...ys) - Math.min(...ys);
    const q = (s: string) => /[[\](){}|"]/.test(s) ? `"${s.replace(/"/g, '#quot;')}"` : s;
    // a label as it reads: TeX's markup dropped
    const box = (n: MNode) => { const l = q(plain(n.label) || n.name); return ({ circle: `((${l}))`, rounded: `(${l})` } as Record<string, string>)[shapeOf(n)] ?? `[${l}]`; };
    const link = (e: MEdge) => { const [s, t] = tipsOf(e.arrow) ?? ['', '']; return s && t ? '<-->' : s || t ? '-->' : '---'; };
    // a start tip alone points back: the flowchart's arrow runs the other way
    const back = (e: MEdge) => { const [s, t] = tipsOf(e.arrow) ?? ['', '']; return s && !t; };
    return [`graph ${wide ? 'LR' : 'TD'}`, ...nodes.map((n) => `  ${id(n.name)}${box(n)}`),
      ...edges.map((e) => { const [a, b] = back(e) ? [e.to, e.from] : [e.from, e.to]; return `  ${id(a)} ${link(e)}${e.label ? `|${q(e.label)}|` : ''} ${id(b)}`; })].join('\n');
  }
  /** What a flowchart of the picture leaves out, as short phrases. */
  function mermaidLoss(nodes: MNode[], edges: MEdge[], code = 0) {
    const kinds = new Set(['', 'draw', 'circle', 'rounded corners']);
    const out: string[] = [];
    if (nodes.length > 1) out.push('positions');
    if (nodes.some((n) => (n.opts ?? []).some((o) => !kinds.has(o) && o !== n.place?.opt))) out.push('node styles');
    if (nodes.some((n) => n.label !== '' && n.name !== id(n.name))) out.push('names with spaces or dashes');
    if (edges.some((e) => e.fromAt || e.toAt)) out.push('anchors');
    if (edges.some((e) => (tipsOf(e.arrow) ?? []).some((t) => t && t !== '>' && t !== '<'))) out.push('arrow tips');
    if (edges.some((e) => e.opts?.length)) out.push('arrow styles');
    if ([...nodes, ...edges].some((i) => (i.layer ?? 'main') !== 'main')) out.push('layers');
    if (code) out.push(`${code} statement${code > 1 ? 's' : ''} kept as code`);
    return out;
  }
  /** Adds a flowchart to `state`: names already there are reused, the rest laid out below; `replace` drops the nodes and arrows first. */
  function importMermaid(state: Parsed, src: string, spacing: number, replace = false) {
    const g = mermaidIn(src);
    if (!g.nodes.length) return g;
    if (replace) for (const i of state.items) if (['node', 'edge', 'matrix'].includes(i.type)) i.deleted = true;
    const live = state.items.filter((i) => i.type === 'node' && !i.deleted), have = new Set(live.map((i) => i.name));
    const below = live.length ? Math.min(...live.map((i) => i.y)) - spacing : 0;
    for (const n of layout(g, spacing)) if (!have.has(n.name)) state.items.push({ type: 'node', dirty: true, lead: '', layer: 'main', name: n.name, label: n.label, opts: SHAPE_OPTS[n.shape!], at: true, x: n.x, y: n.y + below } as Item);
    for (const e of g.edges) state.items.push({ type: 'edge', dirty: true, lead: '', layer: 'main', from: e.from, to: e.to, fromAt: '', toAt: '', arrow: e.arrow, opts: [], label: e.label, at: '' } as unknown as Item);
    return g;
  }
  /** The picture's options as `[key, value, text]`; `set` gives the text with `key` changed (null drops it). */
  const picOptions = (text: string) => {
    const list = opts(text).map((o): [string, string, string] => [...kv(o), o]);
    return {
      list,
      get: (k: string) => list.find(([key]) => key === k)?.[1],
      set(k: string, v?: string | null) { const i = list.findIndex(([key]) => key === k), o = v == null || v === '' ? null : `${k}=${/[,=]/.test(v) || /style$/.test(k) ? `{${v}}` : v}`; if (i < 0) { if (o) list.push([k, v!, o]); } else if (o) list[i] = [k, v!, o]; else list.splice(i, 1); },
      // as the snapshot's key list (snapshot.js): a bare key's value null
      keys: () => list.map(([key, v, o]) => ({ key, value: o.includes('=') ? v : null })),
    };
  };
  /** A key that defines a style: `box/.style`, `every node/.append style`. */
  const STYLE_DEF = /^(.+?)\s*\/\.(?:append )?style$/;
  /** Options with each style named in them followed by its keys (`bodies`: name → keys), as pgfkeys follows them, a few levels deep; a style with parameters stays as it is. */
  const expandStyles = (list: string[], bodies: Map<string, string>, depth = 4): string[] => list.flatMap((o) => {
    const [key, v] = kv(o), b = !v && depth ? bodies.get(key) : null;
    return typeof b === 'string' && !b.includes('#') ? [o, ...expandStyles(opts(b), bodies, depth - 1)] : [o];
  });
  /** TikZ's own `every …` styles apply by themselves, never by name. */
  const STYLE_EVERY = /^every /;
  /** A distance `v and h` (or one for both) as `[h, v]` in cm. */
  const apart = (d?: string): (number | null)[] => { const [v, h = v] = (d ?? '1cm').split(/\s+and\s+/).map(cm); return [h, v]; };
  /** Where TikZ puts relative node `n` from `r`, shifts included; null for a distance it cannot read. */
  function relPos(n: Item, r: Item, { size, distance, onGrid }: Pick<Env, 'size' | 'distance' | 'onGrid'>): number[] | null {
    const p = n.place!, o = new Map(n.opts.map(kv));
    // `at (r)` and shifts: r's center moved, whatever the sizes
    if (p.shift) return [r.x + (cm(o.get('xshift')) ?? 0), r.y + (cm(o.get('yshift')) ?? 0)];
    const nd = o.has('node distance') ? apart(o.get('node distance')) : distance;
    const [dx, dy] = p.dir, [h, v] = p.dist ? apart(p.dist) : nd, [rw, rh] = size(r), [w, ht] = size(n);
    if (h == null || v == null || nd[1] == null) return null;
    const flat = p.centers || onGrid, len = p.centers ? Math.hypot(dx, dy) : 1;
    return [r.x + dx * (p.centers ? nd[1]! / len : h + (flat ? 0 : (rw + w) / 2)) + (cm(o.get('xshift')) ?? 0),
      r.y + dy * (p.centers ? nd[1]! / len : v + (flat ? 0 : (rh + ht) / 2)) + (cm(o.get('yshift')) ?? 0)];
  }
  /** A shift up to this many cm is a nudge of a relative node, not a new place. */
  const NUDGE = 1;
  const SHIFTS = ['xshift', 'yshift'];
  /**
   * The smallest edit that puts relative node `n` near (x, y): its relation at a new distance, a
   * small shift, a relation to the nearest node before it, else `at`. Distances snap to `grid`. A
   * node without a relation gets one to the nearest node before it (`right=1cm of a`), else `at`.
   * With `env.keep` it never leaves its neighbours: `at` only when no node comes before it.
   * `{opts, place, at, x?, y?, hint}`.
   */
  function relocate(n: Item, x: number, y: number, env: Env): Moved {
    const { by, earlier, size, distance, onGrid, grid } = env, conv = () => env.conv ?? null;
    const sn = (v: number) => (grid ? Math.round(v / grid) * grid : v), tol = Math.max(grid, 0.2) / 2;
    const unshifted = n.opts.filter((o) => !SHIFTS.includes(kv(o)[0]));
    const bare = unshifted.filter((o) => kv(o)[0] !== 'node distance');
    // the placement option replaced where it stood, `extra` after it
    const put = (list: string[], p: Place, extra: string[]) => {
      const opt = placeText(p), i = list.indexOf(n.place?.opt as string), out = [...list];
      out.splice(i < 0 ? out.length : i, i < 0 ? 0 : 1, opt, ...extra);
      return { opts: out, place: { ...placement(opt)!, opt }, at: false };
    };
    const rel = (r: Item, centers: boolean): { p: Place; extra: string[]; d: string } | null => {
      const ox = x - r.x, oy = y - r.y;
      const dir = [Math.abs(ox) < tol ? 0 : Math.sign(ox), Math.abs(oy) < tol ? 0 : Math.sign(oy)];
      if (!dir[0] && !dir[1]) return null;
      if (centers) {
        if (dir[0] && dir[1] && Math.abs(Math.abs(ox) - Math.abs(oy)) >= tol) return null;
        const d = sn(Math.hypot(dir[0] ? ox : 0, dir[1] ? oy : 0));
        return d > 0 ? { p: { dir, of: r.name, centers: true }, extra: Math.abs(d - distance[1]!) < 1e-6 ? [] : [`node distance=${lenIn(d, conv())}`], d: fmt(d) } : null;
      }
      const [rw, rh] = size(r), [w, h] = size(n), gap = onGrid ? [0, 0] : [(rw + w) / 2, (rh + h) / 2];
      const hd = sn(Math.abs(ox) - gap[0]), vd = sn(Math.abs(oy) - gap[1]);
      if ((dir[0] && hd < 0) || (dir[1] && vd < 0)) return null;
      const d = dir[0] && dir[1] ? `${lenIn(vd, conv())} and ${lenIn(hd, conv())}` : lenIn(dir[0] ? hd : vd, conv());
      const same = (!dir[0] || Math.abs(hd - distance[0]!) < 1e-6) && (!dir[1] || Math.abs(vd - distance[1]!) < 1e-6);
      return { p: { dir, of: r.name, dist: same ? undefined : d }, extra: [], d: dir[0] && dir[1] ? `${fmt(vd)} and ${fmt(hd)}` : fmt(dir[0] ? hd : vd) };
    };
    const hint = (q: { p: Place; d: string }) => `${words(q.p.dir)} of ${q.p.of}, ${q.d} cm`;
    // a node at `at` (or none) gets a relation of positioning's kind
    const r = n.place && by.get(n.place.of), centers = n.place?.centers ?? false;
    // `at (r)` shifted: the shifts follow the pointer
    const shifted = (to: Item): Moved => {
      const sx = sn(x - to.x), sy = sn(y - to.y);
      return { opts: [...bare.filter((o) => o !== n.place?.opt), ...(sx ? [`xshift=${lenIn(sx, conv())}`] : []), ...(sy ? [`yshift=${lenIn(sy, conv())}`] : [])], place: { dir: [0, 0], of: to.name, shift: true, opt: null }, at: false, hint: `at (${to.name}) shifted ${fmt(sx)}, ${fmt(sy)} cm` };
    };
    if (n.place?.shift && r) return shifted(r);
    // the same relation, a new distance
    const q = r && rel(r, centers);
    if (q && q.p.dir.join() === n.place!.dir.join()) return { ...put(bare, q.p, q.extra), hint: hint(q) };
    // the relation as it is, nudged
    const at0 = r && relPos({ ...n, opts: unshifted }, r, env);
    if (at0) {
      const sx = sn(x - at0[0]), sy = sn(y - at0[1]);
      if (Math.max(Math.abs(sx), Math.abs(sy)) <= NUDGE) {
        const shift = [...(sx ? [`xshift=${lenIn(sx, conv())}`] : []), ...(sy ? [`yshift=${lenIn(sy, conv())}`] : [])];
        return { opts: [...unshifted, ...shift], place: n.place, at: false, hint: `${words(n.place!.dir)} of ${n.place!.of}${shift.length ? `, shifted ${fmt(sx)}, ${fmt(sy)} cm` : ''}` };
      }
    }
    // a relation to the nearest node before it
    const near = earlier.filter((m) => m.x != null && m !== n).sort((a, b) => Math.hypot(a.x - x, a.y - y) - Math.hypot(b.x - x, b.y - y))[0];
    // where a size is a guess (a new or restyled node), only a shift from its center is sure
    if (near && env.exact && !(env.exact(n) && env.exact(near))) return shifted(near);
    const q2 = near && rel(near, centers);
    if (q2) return { ...put(bare, q2.p, q2.extra), hint: hint(q2) };
    // kept relative (`env.keep`): a shift from the nearest node reaches any place
    if (near && env.keep) return shifted(near);
    return { opts: bare.filter((o) => o !== n.place?.opt), place: null, at: true, x: sn(x), y: sn(y), hint: `at (${fmt(sn(x))}, ${fmt(sn(y))})` };
  }
  // anchors: the compass points a shape has, as directions
  const COMPASS: Record<string, number[]> = { center: [0, 0], north: [0, 1], south: [0, -1], east: [1, 0], west: [-1, 0], 'north east': [1, 1], 'north west': [-1, 1], 'south east': [1, -1], 'south west': [-1, -1] };
  /** Anchor `a` of a node at `[x, y]` with size `[w, h]`, turned by `turn` degrees: a compass point or an angle on its border. */
  function anchorAt(n: Item, [w, h]: number[], round: boolean, a: string, turn = 0): number[] {
    const C = COMPASS[a], deg = C ? Math.atan2(C[1]!, C[0]!) : (+a * Math.PI) / 180;
    if (a === 'center' || Number.isNaN(deg)) return [n.x, n.y];
    const c = Math.cos(deg), s = Math.sin(deg);
    let dx: number, dy: number;
    // a rectangle's compass points are its corners and sides; an angle meets the border
    if (round) [dx, dy] = [(c * w!) / 2, (s * h!) / 2];
    else if (C) [dx, dy] = [(C[0]! * w!) / 2, (C[1]! * h!) / 2];
    else { const t = Math.min(Math.abs(w! / 2 / (c || 1e-9)), Math.abs(h! / 2 / (s || 1e-9))); [dx, dy] = [c * t, s * t]; }
    const r = (turn * Math.PI) / 180, cr = Math.cos(r), sr = Math.sin(r);
    return [n.x + dx * cr - dy * sr, n.y + dx * sr + dy * cr];
  }
  /** The anchor of `n` nearest to `[x, y]`: a compass point within `reach`, else the angle in steps of 15° (in the node's turned frame). */
  function nearestAnchor(n: Item, wh: number[], round: boolean, [x, y]: number[], reach = 0.25, turn = 0) {
    const [name, d] = Object.keys(COMPASS).map((a): [string, number] => [a, Math.hypot(...anchorAt(n, wh, round, a, turn).map((v, i) => v - [x!, y!][i]!))]).sort((a, b) => a[1] - b[1])[0]!;
    return d <= reach ? name : String(((Math.round((Math.atan2(y! - n.y, x! - n.x) * 180) / Math.PI / 15 - turn / 15) * 15) + 360) % 360);
  }

  /** What most of `lists` have, in the last one's order: the options like statements share. */
  const shared = (lists: string[][]): string[] => (lists.at(-1) ?? []).filter((o) => lists.filter((l) => l.includes(o)).length * 2 > lists.length);
  /** A name for one more node beside those named `like`: their stem with the next number, the next letter, else `n1`. */
  function nextName(like: string[], taken: (n: string) => boolean): string {
    const letter = like.length > 0 && like.every((n) => /^[A-Za-z]$/.test(n)) && 'abcdefghijklmnopqrstuvwxyz'.split('').map((c) => (/[A-Z]/.test(like[0]!) ? c.toUpperCase() : c)).find((c) => !taken(c));
    if (letter) return letter;
    const stems = like.map((n) => n.match(/^(.*\D)\d+$/)?.[1]).filter((b): b is string => !!b), base = stems.sort((a, b) => stems.filter((x) => x === b).length - stems.filter((x) => x === a).length)[0] ?? 'n';
    for (let i = 1; ; i++) if (!taken(`${base}${i}`)) return `${base}${i}`;
  }
  /** What a drawn shape is written by: the picture's nodes, its options in use and the grid. */
  interface Hand {
    snap(v: number): number; nodes: Item[]; lines: Item[]; size(n: Item): number[]; round(n: Item): boolean; framed(n: Item): boolean; shape(n: Item): string; tipped(e: Item): boolean;
    /** the tip of new arrows, `forced` when the viewer chose it */
    tip: string; forced: boolean; taken(n: string): boolean; len(v: number): string; turned: boolean;
  }
  /** An end this near a node (cm) is on it. */
  const REACH = 0.3;
  const onNode = (nodes: Item[], size: Hand['size'], [x, y]: number[], reach = REACH): Item | null =>
    nodes.map((n): [Item, number] => { const [w, h] = size(n); return [n, Math.max(Math.abs(n.x - x!) - w! / 2, Math.abs(n.y - y!) - h! / 2)]; }).filter(([, d]) => d < reach).sort((a, b) => a[1] - b[1])[0]?.[0] ?? null;
  /** A drawn shape (strokes.ts) as a statement in the picture's own way: a box or a circle as a node like its like ones, a
   * line between two nodes as an edge, anything else as a path. */
  function written(s: Shape, h: Hand): Partial<Item> {
    const sn = (p: number[]) => p.map(h.snap), cents = (p: number[]) => p.map((v) => +v.toFixed(2));
    if (s.kind === 'rectangle' || s.kind === 'ellipse') {
      let [x0, y0, x1, y1] = [...sn(s.pts[0]!), ...sn(s.pts[1]!)] as [number, number, number, number];
      if (x0 === x1) [x0, x1] = [s.pts[0]![0], s.pts[1]![0]];
      if (y0 === y1) [y0, y1] = [s.pts[0]![1], s.pts[1]![1]];
      const isRound = s.kind === 'ellipse', even = isRound && Math.abs(Math.log((s.pts[1]![0] - s.pts[0]![0]) / (s.pts[1]![1] - s.pts[0]![1]))) < 0.25;
      if (even) { const d = ((x1 - x0) + (y1 - y0)) / 2; [x1, y1] = [x0 + d, y0 + d]; }
      const w = x1 - x0, t = y1 - y0, forms = h.lines.filter((l) => l.form === s.kind);
      // a picture that draws its boxes as paths, none as a node
      if (forms.length && !h.turned && !h.nodes.some(h.framed)) return { type: 'path', form: s.kind, pts: [{ p: [x0, y0] }, { p: [x1, y1] }], arrow: '-', opts: shared(forms.map((l) => l.opts)) };
      const like = h.nodes.filter((n) => !n.coordinate && !n.fixed && h.framed(n) && (isRound ? h.round(n) : h.shape(n) === 'rectangle'));
      const list = shared(like.map((n) => n.opts.filter((o) => !placement(o) && !/^(?:[xy]?shift|node distance|rotate|minimum (?:width|height|size))$/.test(kv(o)[0]))));
      const n = { type: 'node', opts: list, label: '', name: '', at: true, place: null, x: (x0 + x1) / 2, y: (y0 + y1) / 2 } as unknown as Item;
      if (!h.framed(n)) n.opts = ['draw', ...n.opts];
      if (isRound ? !h.round(n) : h.shape(n) !== 'rectangle') n.opts = [...n.opts, isRound ? (even ? 'circle' : 'ellipse') : 'rectangle'];
      // as large as drawn, unless about as large as its like ones
      const mid = (v: number[]) => v.sort((a, b) => a - b)[v.length >> 1]!, usual = like.length ? [0, 1].map((i) => mid(like.map((l) => h.size(l)[i]!))) : null;
      if (!usual || [w / usual[0]!, t / usual[1]!].some((q) => q > 1.8 || q < 1 / 1.8)) n.opts = [...n.opts, ...(even ? [`minimum size=${h.len(w)}`] : [`minimum width=${h.len(w)}`, `minimum height=${h.len(t)}`])];
      n.name = nextName(like.length ? like.map((l) => l.name) : h.nodes.filter((l) => !l.coordinate && !l.fixed).map((l) => l.name), h.taken);
      return n;
    }
    // one tip is at the end: a line drawn from its head is turned round
    const turn = s.tips[0] && !s.tips[1], raw = turn ? [...s.pts].reverse() : s.pts, closed = s.kind === 'polygon' || s.kind === 'loop', tip = s.tips[0] || s.tips[1];
    const like = h.lines.filter((l) => !closed && !l.closed && l.form !== 'rectangle' && l.form !== 'ellipse' && h.tipped(l) === tip), looks = shared(like.map((l) => [l.arrow, ...l.opts].filter((o) => !/^(?:bend|loop|in=|out=|looseness)/.test(o))));
    const own = h.forced || !like.length, arrow = !tip ? '-' : s.tips[0] && s.tips[1] ? `${h.tip === '>' ? '<' : h.tip}-${h.tip}` : own ? `-${h.tip}` : looks.find(tipsOf) ?? '-', list = own && tip ? [] : looks.filter((o) => !tipsOf(o));
    const line = { arrow: tip && arrow === '-' && own ? '->' : arrow, opts: list, label: '' };
    const form = s.kind === 'curve' ? 'curve' : s.kind === 'smooth' || s.kind === 'loop' ? 'smooth' : 'line';
    const pts: PathPoint[] = raw.map((p, i) => ({ p: form === 'curve' && (i === 1 || i === 2) ? cents(p) : sn(p) })), last = pts.length - 1;
    if (!closed && form !== 'smooth') {
      const [a, b] = [onNode(h.nodes, h.size, raw[0]!), onNode(h.nodes, h.size, raw[last]!)];
      if (a && b && a !== b && (last === 1 || form === 'curve')) {
        // TikZ's `bend left=a` rises 0.2936 sin(a) of its chord
        const [c, d] = [raw[last]![0] - raw[0]![0], raw[last]![1] - raw[0]![1]], l = Math.hypot(c, d), rise = [1, 2].map((i) => (form === 'curve' ? (c * (raw[i]![1] - raw[0]![1]) - d * (raw[i]![0] - raw[0]![0])) / l / l : 0)) as [number, number];
        const deg = Math.max(15, Math.min(75, Math.round((Math.asin(Math.min(1, (0.75 * Math.abs(rise[0] + rise[1])) / 2 / 0.2936)) * 12) / Math.PI) * 15));
        if (form !== 'curve' || rise[0] * rise[1] > 0) return { type: 'edge', from: a.name, to: b.name, fromAt: '', toAt: '', at: '', ...line, opts: [...list, ...(form === 'curve' ? [`bend ${rise[0] > 0 ? 'left' : 'right'}${deg === 30 ? '' : `=${deg}`}`] : [])] };
      }
      for (const [n, i, j] of a === b ? [] : [[a, 0, 1], [b, last, last - 1]] as [Item | null, number, number][]) if (n) {
        pts[i] = { p: [n.x, n.y], of: n.name, at: '' };
        // level or upright towards the node: in line with its middle
        if (form === 'line' && !pts[j]!.of) for (const c of [0, 1]) if (raw[i]![c] === raw[j]![c]) pts[j]!.p[c] = [n.x, n.y][c]!;
      }
    }
    // snapped onto each other: one point
    const kept = form === 'curve' ? pts : pts.filter((q, i) => !i || q.p.some((v, c) => v !== pts[i - 1]!.p[c]));
    return { type: 'path', form, pts: kept.length > 1 ? kept : raw.map((p) => ({ p: cents(p) })), closed, ...line };
  }
  /** What a reading is called. */
  const readingName = (s: Shape) => {
    const [w, h] = [0, 1].map((i) => s.pts[1]![i]! - s.pts[0]![i]!) as [number, number], tip = s.tips.some(Boolean);
    return s.kind === 'ellipse' ? (Math.abs(Math.log(w / h)) < 0.25 ? 'Circle' : 'Ellipse') : { rectangle: 'Rectangle', polygon: 'Polygon', loop: 'Outline', line: tip ? 'Arrow' : 'Line', polyline: tip ? 'Bent arrow' : 'Corners', curve: tip ? 'Curved arrow' : 'Curve', smooth: tip ? 'Wavy arrow' : 'Wavy line' }[s.kind];
  };
  // the dialog: an SVG canvas in cm (y up), a tool bar, the selection's inspector, layers, the
  // picture's options, code kept, Mermaid
  const NS = 'http://www.w3.org/2000/svg';
  const svgEl = (tag: string, attrs: Record<string, string | number> = {}) => { const e = document.createElementNS(NS, tag) as SVGElement; for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v)); return e; };
  // a label as TeX sets it, near enough to read: the logos, `$…$` in italics, other commands and
  // braces dropped for their text; `[text, dx, dy, size]` runs (em)
  const LOGO: Record<string, (string | number)[][]> = { TeX: [['T'], ['E', -0.17, 0.22], ['X', -0.12, -0.22]] };
  LOGO.LaTeX = [['L'], ['A', -0.36, -0.2, 0.7], ['T', -0.15, 0.2], ...LOGO.TeX.slice(1)];
  type Run = [string, number?, number?, number?, boolean?];
  /** The document's text macros (`net` → `Größe-Net`, the run's `macros`): a label's `\\net` shows their text. */
  let labelMacros: Record<string, string> = {};
  const runs = (label?: string, macros = labelMacros, depth = 0): Run[] => {
    const out: Run[] = [];
    let italic = false;
    for (const [m, cs, sym] of (label ?? '').matchAll(/\\([A-Za-z]+)\s*(?:\{\})?|\\(.)|[^\\${}~]+|./g)) {
      // a macro's text, one level deep: a body naming another macro shows that one's name dropped as before
      if (cs && Object.hasOwn(macros, cs) && !depth) out.push(...runs(macros[cs], macros, 1).map((r): Run => [r[0], r[1], r[2], r[3], r[4] || italic]));
      else if (cs) out.push(...(Object.hasOwn(LOGO, cs) ? LOGO[cs]! : []).map(([t, dx = 0, dy = 0, size = 1]): Run => [t as string, dx as number, dy as number, size as number, italic]));
      else if (m === '$') italic = !italic;
      else if (m === '~' || sym === '\\' || sym === ',') out.push([' ']);
      else if (sym) out.push([sym, 0, 0, 1, italic]);
      else if (!'{}'.includes(m)) out.push([m, 0, 0, 1, italic]);
    }
    return out;
  };
  const plain = (label?: string, macros = labelMacros) => runs(label, macros).map((r) => r[0]).join('');
  function setLabel<T extends Element>(t: T, label?: string): T {
    for (const [text, dx, dy, size, italic] of runs(label)) {
      const span = Object.assign(svgEl('tspan'), { textContent: text });
      if (dx) span.setAttribute('dx', `${dx}em`);
      if (dy) span.setAttribute('dy', `${dy}em`);
      if (size && size !== 1) span.setAttribute('font-size', `${size}em`);
      if (italic) span.setAttribute('font-style', 'italic');
      t.append(span);
    }
    return t;
  }
  // LaTeX's font switches a `font=` key may hold: the size relative to \normalsize, and the face
  const FONT: Record<string, number> = { tiny: 0.5, scriptsize: 0.7, footnotesize: 0.8, small: 0.9, normalsize: 1, large: 1.2, Large: 1.44, LARGE: 1.73, huge: 2.07, Huge: 2.49 };
  const PT = 2.54 / 72.27;
  /** An arrow tip TeX drew (`previews.json`) as a marker: its last 8pt, the line's end and height its reference.
   * The sample's shaft (`M0 0H…`) is dropped: the edge draws its own line, dashed or bent as it is. */
  function tipMarker(svg: string) {
    const box = svg.match(/viewBox='([^']*)'/)?.[1].trim().split(/\s+/).map(Number), line = svg.match(/translate\(([-\d.]+),([-\d.]+)\)/);
    if (box?.length !== 4 || !line) return null;
    // `data-end`: where the sample's line ends; the view box reaches further (room for tips that stick out), an older sheet has none
    const [x, y, w, h] = box, cut = Math.min(w, 8), end = +(svg.match(/data-end='([^']*)'/)?.[1] ?? NaN) || x + w;
    const inner = svg.replace(/^[^]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '').replace(/\sid='[^']*'/g, '').replace(/<path d='M0 0H[\d.]+'[^>]*\/>/g, '').replace(/#888(888)?\b/g, 'currentColor');
    // where TeX's shaft stops short of the tip (a concave tip's notch): the line must stop there too
    const shaft = svg.match(/<path d='M0 0H([\d.]+)'/), scale = +(svg.match(/scale\(([-\d.]+)/)?.[1] ?? 1);
    const inset = svg.includes('data-end') && shaft ? Math.max(0, end - (+line[1]! + +shaft[1]! * scale)) : 0;
    return { box: [end - cut, y, cut, h], ref: [end, +line[2]], inner, inset };
  }
  /** A node shape TeX drew (`previews.json` `shape:…`) as the canvas draws it: its view box and paths,
   * without the sample's ink and widths, so the node's own fill, outline and width apply. A path TeX only
   * stroked keeps `fill='none'`. */
  function shapeSample(svg: string) {
    const box = svg.match(/viewBox='([^']*)'/)?.[1].trim().split(/\s+/).map(Number);
    if (box?.length !== 4 || !(box[2] > 0 && box[3] > 0)) return null;
    const inner = svg.replace(/^[^]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '').replace(/\sid='[^']*'/g, '')
      .replace(/\s(?:fill|stroke)='#[0-9a-fA-F]+'|\s(?:stroke-width|fill-opacity|stroke-opacity)='[^']*'/g, '');
    return { box, inner };
  }
  /** The shapes a run offers by name (`R.shapes`: names, or `{name, svg, keys, load}`), each with its sample;
   * rectangle and circle when the run names none. */
  function shapeList(R: Rec) {
    const list = (R.shapes?.length ? R.shapes : ['rectangle', 'circle']).map((x: string | Rec) => (typeof x === 'string' ? { name: x } : x));
    return new Map<string, Rec>(list.map((x: Rec): [string, Rec] => [x.name, { keys: [], ...x, sample: x.svg ? shapeSample(x.svg) : null }]));
  }
  // how wide, in screen pixels, the band is that takes an arrow's clicks
  const HIT_PX = 16;
  /** The next of `list` after `cur` (before it, `back`): Tab's order on the canvas; null past either end. */
  const cycle = <T>(list: T[], cur: T | null, back?: boolean): T | null => { const i = list.indexOf(cur as T); return list[i < 0 ? (back ? list.length - 1 : 0) : i + (back ? -1 : 1)] ?? null; };
  // the canvas grid each viewer chose: its step in cm (0: none) and whether drags snap to it
  const GRID_KEY = 'satex.canvas.grid';
  const gridPref = (step: number): Rec => { try { return { step, snap: true, ...JSON.parse(localStorage.getItem(GRID_KEY) ?? '{}') }; } catch { return { step, snap: true }; } };
  /** The gap of the grid lines drawn for step `step` over `size` cm: the step, or the power of ten times it that keeps them
   * under GRID_LINES (finer ones run into one gray, and a tiny step would fill the tab's memory). Drags snap to the step. */
  const GRID_LINES = 200;
  const gridGap = (step: number, size: number) => (step > 0 ? step * 10 ** Math.max(0, Math.ceil(Math.log10(size / step / GRID_LINES))) : 0);
  const TRASH = '<svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M6 2h4M2.5 4h11M4 4l.7 9.2a1 1 0 0 0 1 .8h4.6a1 1 0 0 0 1-.8L12 4M6.5 6.5v5M9.5 6.5v5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>';

  function drawing(s: Rec, view: Rec, ctx: ViewCtx) {
    const R = s.run ?? {}, keys = R.layer_keys ?? {};
    labelMacros = R.macros ?? {};
    const state = parse(s.body, keys), run = new Map<string, Rec>((s.nodes ?? []).map((n: Rec) => [n.name, n]));
    const S = self.satexSnapshot, pic = picOptions(S.text(s.node, '[') ?? '');
    let picDirty = false;
    // the styles the picture's options define
    const picStyles = () => pic.list.flatMap(([key, v]) => { const m = key.match(STYLE_DEF); return m ? [{ name: m[1]!, body: v, key: m[0] }] : []; });
    // the picture's options as the canvas applies them
    let style: string[], pathStyle: string[], distance: (number | null)[], k: Xf | null = null, font: string, tipDefault: string, onGrid: boolean;
    // the document's styles (`\tikzset{box/.style={…}}`) as edited here, each a key of a defining call's snapshot (`R.defs`)
    let docStyles: Rec[] = (R.keys ?? []).filter((x: Rec) => x.style).map((x: Rec) => ({ name: x.name, body: x.body ?? '', orig: x.body ?? '', ...x.style }));
    // a style's keys by name: the run's, the document's as edited, the picture's own
    const styleBody = () => new Map<string, string>([...(R.keys ?? []).filter((x: Rec) => x.body != null).map((x: Rec) => [x.name, x.body]),
      ...docStyles.filter((d: Rec) => !d.deleted).map((d: Rec) => [d.name, d.body]), ...picStyles().map((p) => [p.name, p.body])]);
    let bodies = new Map<string, string>();
    const expand = (list: string[]) => expandStyles(list, bodies);
    const applyPic = () => {
      bodies = styleBody();
      style = expand(['every node', ...['every node/.style', 'every node/.append style', 'nodes'].flatMap((key) => opts(pic.get(key)))]);
      // the picture's own keys reach every path, as its `every path` style does
      pathStyle = expand(['every path', ...pic.list.filter(([key]) => !STYLE_DEF.test(key)).map((e) => e[2]), ...['every path/.style', 'every path/.append style'].flatMap((key) => opts(pic.get(key)))]);
      distance = apart(pic.get('node distance'));
      const k1 = picXf(pic.list);
      // the text's coordinates stay; where they land changes with the transform
      if (k && k1.some((v, i) => v !== k![i])) for (const it of state.items) {
        if (it.at && (it.type === 'node' || it.type === 'matrix')) [it.x, it.y] = fwd(k1, ...back(k, it.x, it.y));
        if (it.type === 'path') it.pts = it.pts.map((q) => ({ ...q, p: fwd(k1, ...back(k!, q.p[0]!, q.p[1]!)) }));
      }
      k = k1;
      font = pic.get('font') ?? '';
      tipDefault = pic.get('>') || '';
      onGrid = pic.get('on grid') != null;
    };
    applyPic();
    for (const it of state.items) if (it.at && (it.type === 'node' || it.type === 'matrix')) [it.x, it.y] = fwd(k!, it.x, it.y);
    for (const it of state.items) if (it.type === 'path') {
      it.pts = it.pts.map((q) => ({ ...q, p: fwd(k!, q.p[0]!, q.p[1]!) }));
      // a box in a turned picture is no box on the canvas
      if ((it.form === 'rectangle' || it.form === 'ellipse') && (k![1] || k![2])) it.type = 'code';
    }
    // the keys that change a node's size: not where it stands
    const lookKey = (list?: string[]) => list?.filter((o) => !placement(o) && !['xshift', 'yshift', 'node distance'].includes(kv(o)[0])).join();
    for (const it of state.items) for (const n of it.cells ?? [it]) n.orig = lookKey(n.opts);
    const pref: Rec = { relative: !!s.relative, ...gridPref(s.grid || 0.5) };
    // relative placement: moved and new nodes are written relative to a neighbour, not `at`
    const relMode = () => !!pref.relative;
    // nodes locked relative (by name, kept per viewer): a drag never writes them `at`
    const locked = new Set<string>(Array.isArray(pref.locked) ? pref.locked : []);
    const keep = (n: Item) => relMode() || locked.has(n.name);
    const step = () => pref.step || 0, snapping = () => pref.snap && step() > 0;
    const colors = new Map<string, string>((R.colors ?? []).map((c: Rec) => [c.name, c.hex]));
    const defined: { name: string; rgb: Rgb }[] = (R.colors ?? []).filter((c: Rec) => c.hex).map((c: Rec) => ({ name: c.name, rgb: [1, 3, 5].map((i) => parseInt(c.hex.slice(i, i + 2), 16) / 255) as Rgb }));
    const css = (name?: string) => { if (!name) return null; if (colors.get(name)) return colors.get(name); const m = mix(name, defined); return m ? hex(m) : name; };
    // every shape pgf knows: the run's, then those the installation's libraries declare with the load each needs
    const shapeInfo = shapeList(R), shapes = [...shapeInfo.keys()];
    // the proportions a sample was asked for: one drawn otherwise keeps its own (circle, regular polygon)
    const asked = R.sample ? R.sample[0] / R.sample[1] : 2;
    const tips = (R.tips ?? []).map((t: Rec) => t.name);
    const order = R.layers?.order?.length ? R.layers.order : ['main'];
    const layers = [...new Set([...order, ...(R.layers?.declared ?? []), ...state.items.map((i) => i.layer).filter(Boolean)])];
    const hidden = new Set<string>();
    let tool = ctx.focus?.tool ?? 'select', arrow = '->', tipChosen = false, sel: Item | null = null, pending: string | null = null, box: number[] | null = null, hint = '', anchorsOf: Item | null = null;
    const live = () => state.items.filter((i) => !i.deleted);
    const own = () => live().flatMap((i) => (i.type === 'node' ? [i] : i.type === 'matrix' ? i.cells!.filter((c) => !c.deleted) : []));
    const said = new Map<string, string>(state.items.flatMap((i) => i.cells ?? [i]).filter((i) => i.name).map((i): [string, string] => [i.name, i.label]));
    const mats = () => new Set(live().filter((i) => i.type === 'matrix').map((m) => m.name));
    // the names of statements deleted here: the last run still has their nodes
    const gone = () => new Set(state.items.filter((i) => i.deleted && i.type === 'node').map((i) => i.name));
    // the nodes the run made that no statement here edits: read-only where the run placed them
    const fixed = () => [...run.values()].filter((n) => n.x != null && !gone().has(n.name) && !mats().has(n.name) && !own().some((o) => o.name === n.name)) as Item[];
    const nodes = (): Item[] => [...own(), ...fixed().map((n) => ({ ...n, fixed: true, label: said.get(n.name) ?? n.name }))];
    const touch = (n: Item) => { drawn = []; n.dirty = true; if (n.parent) n.parent.dirty = true; };
    const lookOf = (n: Item) => [...style, ...expand(n.opts ?? [])];
    const shapeName = (n: Item) => { const e = lookOf(n).map(kv).findLast(([key, v]) => key === 'shape' || (!v && shapes.includes(key))); return e ? e[1] || e[0] : run.get(n.name)?.shape ?? 'rectangle'; };
    const round = (n: Item) => ['circle', 'ellipse'].includes(shapeName(n));
    /** A node's turn in degrees, counterclockwise: the run's for a node of code, else its `rotate=` key. */
    const rot = (n: Item): number => (n.fixed ? n.rot : +(lookOf(n).map(kv).findLast(([key]) => key === 'rotate')?.[1] ?? 0)) || 0;
    // the run's size while label and options are the text's, else one from the label's length and the minimum size
    /** Whether the run's size of `n` holds: its text and look as the run had them. */
    const exact = (n: Item) => { const r = run.get(n.name); return r?.w != null && (n.label === undefined || n.label === said.get(n.name)) && (lookKey(n.opts) ?? n.orig) === n.orig; };
    const size = (n: Item) => {
      const r = run.get(n.name);
      if (exact(n)) return [r!.w, r!.h];
      if (n.coordinate) return [0.15, 0.15];
      const o = new Map(lookOf(n).map(kv)), min = cm(o.get('minimum size')) ?? 0;
      const wh = [Math.max(0.6, 0.19 * plain(n.label || ' ').length + 0.3, cm(o.get('minimum width')) ?? 0, min), Math.max(0.6, cm(o.get('minimum height')) ?? 0, min)];
      // a sample drawn in the proportions asked stretches to the box; one in its own covers the box in them
      const box = shapeInfo.get(shapeName(n))?.sample?.box, a = box && box[2] / box[3];
      if (a ? Math.abs(a / asked - 1) < 0.15 : shapeName(n) !== 'circle') return wh;
      const t = Math.max(wh[0] / (a ?? 1), wh[1]);
      return [t * (a ?? 1), t];
    };
    const env = () => ({ size, distance, onGrid, grid: snapping() ? step() : 0, exact, conv: lenConv(s.body ?? '') });
    /** Relative nodes where TikZ puts them, from where their reference is now: they follow a drag. */
    const settle = () => {
      const by = new Map([...run].filter(([, r]) => r.x != null));
      for (const it of live()) {
        if (it.type === 'matrix') {
          const at = it.geometry !== 'run' && cellPlaces(it);
          if (at) it.cells.forEach((c, i) => { [c.x, c.y] = at[i]; });
          for (const c of it.cells) by.set(c.name, c);
        } else if (it.type === 'node') {
          const r = it.place && by.get(it.place.of), at = r && relPos(it, r as Item, env());
          if (it.place) it.lost = !at;
          if (at) [it.x, it.y] = at;
          by.set(it.name, it);
        }
      }
    };
    // a matrix the canvas cannot lay out stands where the run put its cells
    for (const m of state.items.filter((i) => i.type === 'matrix')) if (!cellPlaces(m)) m.geometry = m.cells.every((c) => run.get(c.name)?.x != null) ? 'run' : 'none';
    for (const m of state.items.filter((i) => i.geometry === 'run')) for (const c of m.cells) Object.assign(c, { x: run.get(c.name)!.x, y: run.get(c.name)!.y });
    settle();
    // a node TikZ puts elsewhere than the canvas would (a scope, a loop, a key it does not read) is code
    for (const it of state.items.filter((i) => i.type === 'node' || i.type === 'matrix')) {
      const off = (n: Item) => { const r = run.get(n.name); return r?.x != null ? Math.hypot(r.x - n.x, r.y - n.y) > 0.05 : n.lost; };
      if (it.geometry === 'none' || (it.cells ?? [it]).some(off)) it.type = 'code';
    }
    const snap = (v: number) => (snapping() ? Math.round(v / step()) * step() : +v.toFixed(3));
    const layerOf = (i: Item) => (i.parent ?? i).layer ?? 'main';
    const rank = (i: Item) => { const r = order.indexOf(layerOf(i)); return r < 0 ? order.indexOf('main') : r; };

    // undo: the shared history of the dialogs, one step per gesture
    // a snapshot without cycles: a block by its index, cells without their matrix
    const snapshot = () => ({ items: state.items.map((i) => ({ ...i, block: i.block ? state.items.indexOf(i.block) : null, cells: i.cells?.map(({ parent, ...c }) => c) })), pic: pic.list, picDirty, docStyles });
    const H = self.satexDialogs?.history?.(snapshot, (v: Rec) => {
      state.items = v.items;
      for (const i of v.items) { i.block = i.block == null ? null : v.items[i.block]; for (const c of i.cells ?? []) c.parent = i; }
      pic.list.splice(0, pic.list.length, ...v.pic);
      picDirty = v.picDirty;
      docStyles = v.docStyles;
      sel = null;
      drawn = [];
      applyPic();
      draw();
      fields();
      picture();
      styles();
    });
    const done = () => H?.settle?.();

    const root = el('div', 'tv-draw');
    const bar = el('div', 'tv-tools');
    const modes = el('div', 'tv-tabs tv-modes');
    for (const [key, label] of [['select', 'Move'], ['rectangle', 'Rectangle'], ['circle', 'Circle'], ['text', 'Text'], ['connect', 'Connect'], ['draw', 'Draw']]) {
      const b = btn('tv-tab', esc(label));
      b.dataset.tool = key;
      if (key === 'draw') b.title = 'Draw by hand (D): boxes, circles, lines, arrows';
      b.onclick = () => useTool(key);
      modes.append(b);
    }
    const useTool = (key: string) => { tool = key; pending = null; drawn = []; draw(); fields(); };
    const tipOptions = (chosen: string) => ['', ...new Set([...(tips.includes('>') ? [] : ['>']), ...tips])].map((t) => `<option value="${esc(t)}"${t === chosen ? ' selected' : ''}>${esc(t || 'none')}</option>`).join('');
    const arrows = el('select', 'tv-input', tipOptions('>'));
    arrows.ariaLabel = 'arrow tip of new arrows';
    arrows.title = 'The tip new arrows end in';
    arrows.onchange = () => { arrow = `-${arrows.value}`; tipChosen = true; };
    // the grid: presets, a custom step, snapping; each viewer's own
    const grid = el('span', 'tv-row tv-grid-pick');
    const L = self.satexLengths, gsnap = Object.assign(el('label', 'tv-muted', '<input type="checkbox"> snap'), { title: 'Snap drags to the grid' }), gtick = gsnap.firstChild as HTMLInputElement;
    const gcm = (t: string) => L.to(t, 'cm', { dflt: 'cm' });
    // the step as the viewer wrote it while it still means the step; empty is off
    const stepText = () => !pref.step ? '' : pref.text && Math.abs(gcm(pref.text)! - pref.step) < 1e-6 ? pref.text : `${+pref.step.toFixed(4)}cm`;
    const gfield = L.field({
      value: stepText(), label: 'grid step', bare: true, placeholder: 'off', list: 'tv-grid-presets',
      ok: (t) => t.trim() && !((gcm(t) ?? 0) > 0) ? 'a step above zero (0.5cm, 1in, 12pt), empty for none' : '',
      oncommit: (t: string) => { pref.step = t ? gcm(t) : 0; pref.text = t; saveGrid(); },
    });
    gfield.input.title = 'The grid step: any TeX length (a bare number is cm), empty for no grid';
    const showGrid = () => { gfield.input.value = stepText(); gtick.checked = pref.snap; };
    const saveGrid = () => { try { localStorage.setItem(GRID_KEY, JSON.stringify(pref)); } catch { /* storage off */ } showGrid(); box = null; draw(true); };
    gtick.onchange = () => { pref.snap = gtick.checked; saveGrid(); };
    const presets = el('datalist', '', ['0.25cm', '0.5cm', '1cm', '1in'].map((v) => `<option value="${v}">`).join(''));
    presets.id = 'tv-grid-presets';
    grid.append(el('span', 'tv-muted', 'grid'), gfield, presets, gsnap);
    showGrid();
    const matrix = btn('tv-button', 'Convert to matrix');
    matrix.title = 'Write the nodes, laid out in a grid, as one matrix of nodes';
    matrix.onclick = () => {
      const r = toMatrix(state, own().filter((n) => !n.cell), fresh('m'), k!);
      hint = r.why ? `Convert to matrix: ${r.why}` : `matrix (${r.matrix!.name}) made of ${r.matrix!.cells.length} node${r.matrix!.cells.length === 1 ? '' : 's'}${(R.libraries ?? []).includes('matrix') ? '' : ', loads the matrix library'}`;
      sel = null;
      draw(true);
      if (r.matrix) done();
    };
    const trash = btn('tv-button tv-danger sd-icon', TRASH);
    trash.title = 'Delete';
    trash.ariaLabel = 'Delete';
    trash.onclick = () => sel && remove(sel);
    bar.append(modes, arrows, grid, matrix, ...(H?.controls?.() ?? []), trash);
    const svg = svgEl('svg', { class: 'tv-canvas', role: 'img', 'aria-label': 'drawing', tabindex: '0' });
    const side = el('div', 'tv-inspect');
    const layerRow = el('div', 'tv-row tv-layers');
    const kept = el('div', 'tv-kept');
    const status = el('span', 'tv-muted');
    // where a pointer is, in cm
    const at = (e: { clientX: number; clientY: number }) => { const p = svg.createSVGPoint(); p.x = e.clientX; p.y = e.clientY; const q = p.matrixTransform(svg.getScreenCTM().inverse()); return [q.x, -q.y]; };
    /** A name nothing in the picture may mean: no item's, no name its text declares in any form (pdfedit's `names`,
     * a loop's stem too), a letter before `base` where a stem takes all of its. */
    const taken = (n: string) => {
      const d = (self as any).satexTikzMove?.names(s.body ?? '') as { names: Set<string>; pre: string[] } | undefined;
      return nodes().some((o) => o.name === n) || mats().has(n) || !!d && (d.names.has(n) || d.pre.some((p) => n.startsWith(p)));
    };
    const fresh = (base: string) => {
      for (const b of [base, ...'xyzqvw'.split('').map((c) => c + base)]) for (let i = 1; i < 1000; i++) if (!taken(`${b}${i}`)) return `${b}${i}`;
      return `${base}${nodes().length + mats().size + 1}`;
    };
    const add = (it: Partial<Item>) => { state.items.push({ dirty: true, lead: '', opts: [], label: '', layer: 'main', ...it } as Item); };
    const pick = (n: Item) => {
      if (tool === 'connect') {
        if (!pending) { pending = n.name; return draw(); }
        if (pending !== n.name) { add({ type: 'edge', from: pending, to: n.name, fromAt: '', toAt: '', arrow, at: '' }); done(); }
        pending = null;
        return draw(true);
      }
      sel = n;
      draw();
      fields();
    };
    const remove = (it: Item) => {
      if (it.fixed) return;
      it.deleted = true;
      if (it.parent) it.parent.dirty = true;
      if (it.type === 'node') for (const e of live()) if (e.type === 'edge' ? e.from === it.name || e.to === it.name : e.type === 'path' && e.pts.some((q) => q.of === it.name)) e.deleted = true;
      sel = null;
      draw(true);
      fields();
      done();
    };
    root.onkeydown = (e) => {
      if (/^(INPUT|TEXTAREA|SELECT)$/.test((e.target as Element).tagName) || e.ctrlKey || e.metaKey || e.altKey) return;
      if ((e.key === 'Delete' || e.key === 'Backspace') && sel) { e.preventDefault(); remove(sel); }
      else if (e.key === 'd' || e.key === 'D') { e.preventDefault(); useTool(tool === 'draw' ? 'select' : 'draw'); svg.focus({ preventScroll: true }); }
      // a tool first, then the dialog
      else if (e.key === 'Escape' && tool !== 'select') { e.preventDefault(); e.stopPropagation(); useTool('select'); }
    };
    // Tab walks the nodes and arrows in the text's order, then leaves the canvas
    svg.onkeydown = (e) => {
      if (e.key !== 'Tab' || e.altKey || e.ctrlKey || e.metaKey) return;
      const list = live().flatMap((i) => (i.type === 'matrix' ? i.cells.filter((c) => !c.deleted) : ['node', 'edge', 'path'].includes(i.type) ? [i] : [])).filter((i) => !i.coordinate && !hidden.has(layerOf(i)));
      const next = cycle(list, sel, e.shiftKey);
      if (!next) return;
      e.preventDefault();
      sel = next;
      draw();
      fields();
    };
    svg.onpointerdown = (e) => {
      if (e.target !== svg && !(e.target as Element).classList.contains('tv-grid')) return;
      if (!SHAPE_OPTS[tool]) { sel = null; pending = null; draw(); return fields(); }
      const [x, y] = at(e).map(snap);
      add({ type: 'node', name: fresh('n'), label: tool === 'text' ? 'Text' : 'Node', opts: [...SHAPE_OPTS[tool]], at: true, x, y });
      sel = state.items[state.items.length - 1];
      if (relMode()) hint = relate(sel).hint;
      tool = 'select';
      draw(true);
      fields();
      side.querySelector('input')?.select();
      done();
    };
    // drawing by hand: a stroke is at once the statement it looks like, and the last few wait for strokes that belong to
    // them (a head, the sides of a box); the ink stays until the next one, its other readings one click away
    let drawn: { strokes: Pt[][]; item: Item; shapes: Shape[]; pick: number }[] = [], wet: SVGElement | null = null;
    const inkLine = (st: Pt[]) => svgEl('polyline', { class: 'tv-ink', points: st.map(([x, y]) => `${x},${-y}`).join(' ') });
    const framed = (look: string[]) => (look.map(kv).findLast(([key]) => key === 'draw')?.[1] ?? 'none') !== 'none';
    const tipIn = (e: Item) => tipsOf(e.arrow !== '-' ? e.arrow : expand(e.opts).findLast(tipsOf) ?? '-') ?? ['', ''];
    const hand = (): Hand => ({
      snap, nodes: nodes().filter((n) => !hidden.has(layerOf(n))), lines: live().filter((i) => i.type === 'edge' || i.type === 'path'), size, round, shape: shapeName, framed: (n) => framed(lookOf(n)),
      tipped: (e) => tipIn(e).some(Boolean), tip: arrow.slice(1) || '>', forced: tipChosen, taken, len: (v) => lenIn(v, lenConv(s.body ?? '')), turned: !!(k![1] || k![2]),
    });
    /** The last drawing read as its `pick`ed shape, written in place of what it was. */
    const read = (d: typeof drawn[number], pick = 0) => {
      state.items = state.items.filter((i) => i !== d.item);
      d.pick = pick;
      add(written(d.shapes[pick]!, hand()));
      sel = d.item = state.items.at(-1)!;
      const all = drawn;
      hint = sel.type === 'node' && relMode() ? relate(sel).hint : '';
      drawn = all;
      draw();
      fields();
      done();
    };
    self.satexStrokes?.pen(svg, {
      at: (e) => at(e) as Pt, on: () => tool === 'draw',
      start: (st) => { svg.focus({ preventScroll: true }); svg.append(wet = inkLine(st)); },
      move: (st) => wet!.setAttribute('points', st.map(([x, y]) => `${x},${-y}`).join(' ')),
      end: (st) => {
        wet?.remove();
        const [x0, y0, x1, y1] = self.satexStrokes.box(st);
        // a tap selects what it is on
        if (Math.hypot(x1 - x0, y1 - y0) < 0.12) { sel = onNode(nodes(), size, st[0]!, 0); drawn = []; draw(); return fields(); }
        for (let n = Math.min(3, drawn.length); n >= 0; n--) {
          const parts = n ? drawn.slice(-n) : [], strokes = [...parts.flatMap((d) => d.strokes), st], shapes = self.satexStrokes.shapes(strokes);
          if (!shapes.length) continue;
          state.items = state.items.filter((i) => !parts.some((d) => d.item === i));
          drawn = [...drawn.slice(0, drawn.length - n), { strokes, item: null as unknown as Item, shapes, pick: 0 }];
          return read(drawn.at(-1)!);
        }
      },
    });
    // a pointer gesture on the canvas: `move([x, y])` while it lasts, `up()` at its end
    const gesture = (e: PointerEvent, move: (p: number[]) => void, up: () => void) => {
      try { svg.setPointerCapture(e.pointerId); } catch { /* a synthetic pointer */ }
      svg.onpointermove = (ev) => move(at(ev));
      svg.onpointerup = () => { svg.onpointermove = svg.onpointerup = null; hint = ''; anchorsOf = null; up(); draw(true); fields(); };
    };
    /** `n` placed relative to the nearest node before it, where it stands now (its `at` the fallback). */
    const relate = (n: Item) => {
      const by = new Map(nodes().map((o) => [o.name, o]));
      const earlier = own().filter((o) => !o.cell && o !== n && state.items.indexOf(o) < state.items.indexOf(n));
      const r = relocate({ ...n, place: null }, n.x, n.y, { ...env(), by, earlier, keep: true });
      Object.assign(n, r);
      touch(n);
      return r;
    };
    const drag = (g: SVGElement, n: Item) => g.onpointerdown = (e) => {
      e.stopPropagation();
      // the canvas keeps the focus for Tab and Delete: the element pressed is drawn anew
      e.preventDefault();
      svg.focus({ preventScroll: true });
      if (n.fixed || tool !== 'select') return pick(n);
      sel = n;
      const m = n.parent;
      if (m && m.geometry === 'run') { draw(); return fields(); }
      const [x0, y0] = at(e), it = m ?? n, [nx, ny] = [it.x, it.y], before = { opts: [...n.opts], place: n.place, at: n.at };
      let moved = false;
      gesture(e, ([x, y]: number[]) => {
        const tx = nx + x - x0, ty = ny + y - y0;
        if (!moved && Math.hypot(x - x0, y - y0) < 0.05) return;
        moved = true;
        if ((n.place || keep(n)) && !m) {
          // relative: the smallest edit of its placement
          const by = new Map(nodes().map((o) => [o.name, o]));
          const earlier = own().filter((o) => state.items.indexOf(o.parent ?? o) < state.items.indexOf(n));
          Object.assign(n, before);
          const r = relocate(n, tx, ty, { ...env(), by, earlier, keep: keep(n) });
          Object.assign(n, r);
          hint = r.hint;
        } else {
          // a node TikZ puts at the origin, unplaced: a drag gives it `at`
          it.x = snap(tx); it.y = snap(ty); it.at = true;
          hint = `at (${back(k!, it.x, it.y).map(fmt).join(', ')})`;
        }
        touch(n);
        draw();
      }, () => { if (moved) done(); });
      draw();
      fields();
    };
    // an arrow's end dragged onto a node's anchor
    const endDrag = (h: SVGElement, e: Item, which: 'from' | 'to') => h.onpointerdown = (ev) => {
      ev.stopPropagation();
      let to: [string, string] | null = null;
      gesture(ev, ([x, y]: number[]) => {
        const near = nodes().map((n): [Item, number] => [n, Math.max(Math.abs(n.x - x) - size(n)[0] / 2, Math.abs(n.y - y) - size(n)[1] / 2)]).sort((a, b) => a[1] - b[1])[0];
        to = near && near[1] < 0.4 ? [near[0].name, nearestAnchor(near[0], size(near[0]), round(near[0]), [x, y], 0.25, rot(near[0]))] : null;
        anchorsOf = to && near![0];
        hint = to ? `${which === 'from' ? 'from' : 'to'} (${to[0]}.${to[1]})` : 'drop on a node';
        draw();
      }, () => {
        if (!to) return;
        [e[which], e[`${which}At` as 'fromAt' | 'toAt']] = [to[0], to[1]];
        e.dirty = true;
        done();
      });
    };
    // the markers of the tips in use, by tip and color
    const markers = new Map<string, SVGElement>(), insets = new Map<string, number>();
    const marker = (defs: Element, tip: string, color: string | null, start: boolean) => {
      // a start tip is the end tip drawn backwards: `<` at the start is `>` turned round
      let name = start ? tip.replace(/[<>]/g, (c) => (c === '<' ? '>' : '<')) : tip;
      if (name === '>' && tipDefault) name = tipDefault;
      const key = `${name}|${color}`;
      if (!markers.has(key)) {
        const t = (R.tips ?? []).find((x: Rec) => x.name === name)?.svg, m = t && tipMarker(t), mid = `tv-tip-${markers.size}`;
        const e = m ? svgEl('marker', { id: mid, viewBox: m.box.join(' '), refX: m.ref[0], refY: m.ref[1], markerUnits: 'userSpaceOnUse', markerWidth: m.box[2] * PT, markerHeight: m.box[3] * PT, orient: 'auto-start-reverse', overflow: 'visible' })
          : svgEl('marker', { id: mid, viewBox: '0 0 10 10', refX: 9, refY: 5, markerWidth: 5, markerHeight: 5, orient: 'auto-start-reverse' });
        e.innerHTML = m ? m.inner : '<path d="M0 0L10 5L0 10z" fill="currentColor"/>';
        e.style.color = color ?? '';
        markers.set(key, e);
        insets.set(mid, (m?.inset ?? 0) * PT);
      }
      defs.append(markers.get(key)!);
      return `url(#${markers.get(key)!.id})`;
    };
    // a path's look from its options, styles followed: color, width (cm), dashes, bend (degrees, left positive)
    const isColor = (key: string) => colors.has(key) || !!mix(key, defined);
    const stroke = (list: string[]): Stroke => {
      let color: string | null = null, width: number | null = null, dash: string | null = null, bend: number | null = null, opacity: number | null = null;
      for (const o of expand(list)) {
        const [key, v] = kv(o);
        if ((key === 'draw' || key === 'color') && v && v !== 'none') color = css(v) ?? null;
        else if (!v && isColor(key)) color = css(key) ?? null;
        else if (key === 'line width') width = cm(v) ?? width;
        // `on \pgflinewidth` (dotted): a dash as long as the line is wide
        else if (key === 'dash pattern') dash = [...v.matchAll(/(?:on|off)\s+([^\s]+)/g)].map((m) => cm(m[1]) ?? (/^\\pgflinewidth$/.test(m[1]!) ? width ?? 0.03 : 0)).join(' ') || null;
        else if (key === 'solid') dash = null;
        else if (key === 'bend left' || key === 'bend right') bend = (key === 'bend left' ? 1 : -1) * (v === '' ? 30 : +v || 30);
        else if (key === 'opacity' || key === 'draw opacity') opacity = +v;
      }
      return { color, width, dash, bend, opacity };
    };
    function draw(refit: boolean | 'all' = false) {
      settle();
      for (const b of modes.querySelectorAll('[data-tool]')) { b.classList.toggle('on', b.dataset.tool === tool); b.ariaPressed = String(b.dataset.tool === tool); }
      svg.dataset.tool = tool;
      trash.disabled = !sel || !!sel.fixed;
      const all = nodes(), by = new Map(all.map((n) => [n.name, n]));
      if (refit || !box) {
        const xs = all.flatMap((n) => [n.x - size(n)[0] / 2, n.x + size(n)[0] / 2]), ys = all.flatMap((n) => [n.y - size(n)[1] / 2, n.y + size(n)[1] / 2]);
        for (const it of live()) for (const [x, y] of it.path ?? []) { const [px, py] = fwd(k!, x, y); xs.push(px); ys.push(py); }
        for (const it of live()) if (it.type === 'path') for (const { p } of it.pts) { xs.push(p[0]!); ys.push(p[1]!); }
        if (ink) { xs.push(ink.box[0]!, ink.box[2]!); ys.push(ink.box[1]!, ink.box[3]!); }
        const lo = [Math.min(0, ...xs) - 1, Math.min(0, ...ys) - 1], hi = [Math.max(4, ...xs) + 1, Math.max(2, ...ys) + 1];
        let b = [Math.floor(lo[0]), Math.floor(lo[1]), Math.ceil(hi[0]) - Math.floor(lo[0]), Math.ceil(hi[1]) - Math.floor(lo[1])];
        // a refit only grows the view: what stays inside does not move under the pointer
        if (box && refit !== 'all') { const x0 = Math.min(b[0], box[0]), y0 = Math.min(b[1], box[1]); b = [x0, y0, Math.max(b[0] + b[2], box[0] + box[2]) - x0, Math.max(b[1] + b[3], box[1] + box[3]) - y0]; }
        // at least 4:3, widened on both sides, so the grid fills the canvas
        const wide = Math.ceil(Math.max(0, b[3] * 4 / 3 - b[2]) / 2);
        box = [b[0] - wide, b[1], b[2] + 2 * wide, b[3]];
        svg.setAttribute('viewBox', `${box[0]} ${-box[1] - box[3]} ${box[2]} ${box[3]}`);
      }
      const lines: string[] = [];
      const gap = gridGap(step(), Math.max(box[2], box[3]));
      if (gap) {
        for (let x = box[0]; x <= box[0] + box[2] + 1e-9; x += gap) lines.push(`M${x} ${-box[1]}V${-box[1] - box[3]}`);
        for (let y = box[1]; y <= box[1] + box[3] + 1e-9; y += gap) lines.push(`M${box[0]} ${-y}H${box[0] + box[2]}`);
      }
      const defs = svgEl('defs'), out = [svgEl('path', { class: 'tv-grid', d: lines.join('') || 'M0 0' }), defs];
      const base = stroke(pathStyle), lw = cm(pic.get('line width'));
      // what the run drew of the statements kept as code, else (no run yet) their plain paths
      if (ink) out.push(ink.el());
      for (const it of live()) if (it.path && !it.inked) out.push(svgEl('polyline', { class: 'tv-path', points: it.path.map(([x, y]) => { const [px, py] = fwd(k!, x, y); return `${px},${-py}`; }).join(' ') }));
      const shown = (i: Item) => !hidden.has(layerOf(i));
      // in layer order, each layer in the text's order
      const items = [...live().filter((i) => i.type === 'edge' || i.type === 'path'), ...all].map((i, n): [Item, number] => [i, n]).sort((a, b) => rank(a[0]) - rank(b[0]) || a[1] - b[1]).map(([i]) => i);
      handles.length = 0;
      for (const it of items.filter(shown)) out.push(it.type === 'edge' ? edgeG(it, by, defs, base, lw) : it.type === 'path' ? pathG(it, by, defs, base, lw) : nodeG(it));
      // the selected arrow's end handles over the nodes they sit on
      out.push(...handles);
      if (anchorsOf) for (const a of Object.keys(COMPASS)) { const [x, y] = anchorAt(anchorsOf, size(anchorsOf), round(anchorsOf), a, rot(anchorsOf)); out.push(svgEl('circle', { class: 'tv-anchor', cx: x, cy: -y, r: 0.06 })); }
      if (drawn.length && drawn.at(-1)!.item === sel) out.push(...drawn.at(-1)!.strokes.map(inkLine));
      if (hint && sel && sel.type !== 'edge' && sel.type !== 'path') out.push(Object.assign(svgEl('text', { class: 'tv-hint', x: sel.x, y: -sel.y - size(sel)[1] / 2 - 0.25 }), { textContent: hint }));
      svg.replaceChildren(...out);
      const changed = state.items.filter((i) => i.dirty || i.deleted || i.moved).length + (picDirty ? 1 : 0) + docStyles.filter((d: Rec) => d.isNew || d.deleted || d.body !== d.orig).length;
      status.textContent = hint || (changed ? `${changed} change${changed > 1 ? 's' : ''} to apply` : tool === 'connect' ? (pending ? `from (${pending}): click the target node` : 'Click the node an arrow starts at') : tool === 'select' ? 'Drag a node to move it. Click one to edit it.' : tool === 'draw' ? 'Draw a box, a circle, a line or an arrow' : 'Click the canvas to place a node');
      write.disabled = !changed && !s.wrap;
      layersRow();
      mermaid();
    }
    /** Where the way from node `p` to `q` leaves its box, at most the share `most` along; a turned node's box is met in its own frame. */
    const border = (p: Item, q: number[], most = 1) => {
      const [w, h] = size(p), dx = q[0] - p.x, dy = q[1] - p.y, r = rot(p) * Math.PI / 180, lx = dx * Math.cos(r) + dy * Math.sin(r), ly = dy * Math.cos(r) - dx * Math.sin(r);
      const t = Math.min(Math.abs(w / 2 / (lx || 1e-9)), Math.abs(h / 2 / (ly || 1e-9)), most);
      return [p.x + dx * t, p.y + dy * t];
    };
    function edgeG(e: Item, by: Map<string, Item>, defs: Element, base: Stroke, lw: number | null) {
      const a = by.get(e.from), b = by.get(e.to), g = svgEl('g', { class: `tv-edge${sel === e ? ' on' : ''}` });
      if (!a || !b) return g;
      const look: Stroke = { ...base, ...Object.fromEntries(Object.entries(stroke([...e.opts, ...opts(e.via ?? '')])).filter(([, v]) => v != null)) };
      if (e.via == null && !bends(e.opts)) look.bend = null;
      // `bend left=a`: out at a to the chord, in at 180-a, control points 0.3915 of the chord away (TikZ's looseness 1)
      const turn = (look.bend ?? 0) * Math.PI / 180, chord = Math.atan2(b.y - a.y, b.x - a.x);
      const away = (n: Item, ang: number) => [n.x + Math.cos(ang), n.y + Math.sin(ang)];
      // from border to border, or from the anchors the text names
      const cut = (p: Item, q: number[]) => border(p, q, turn ? Infinity : 0.5);
      const fa = e.fromAt ? anchorAt(a, size(a), round(a), e.fromAt, rot(a)) : null, ta = e.toAt ? anchorAt(b, size(b), round(b), e.toAt, rot(b)) : null;
      const p = fa || cut(a, turn ? away(a, chord + turn) : ta || [b.x, b.y]), q = ta || cut(b, turn ? away(b, chord + Math.PI - turn) : fa || [a.x, a.y]);
      // TikZ's `to` puts its controls 0.3915 of the distance away
      const d = Math.hypot(q[0] - p[0], q[1] - p[1]) * 0.3915;
      const c1 = [p[0] + d * Math.cos(chord + turn), p[1] + d * Math.sin(chord + turn)], c2 = [q[0] + d * Math.cos(chord + Math.PI - turn), q[1] + d * Math.sin(chord + Math.PI - turn)];
      const T = tipsOn(e, defs, look), { back } = T;
      const dir = turn ? chord : Math.atan2(q[1] - p[1], q[0] - p[0]), p1 = back(0, p, dir + turn), q1 = back(1, q, dir + Math.PI - turn);
      const path = turn ? `M${p1[0]} ${-p1[1]}C${c1[0]} ${-c1[1]} ${c2[0]} ${-c2[1]} ${q1[0]} ${-q1[1]}` : `M${p1[0]} ${-p1[1]}L${q1[0]} ${-q1[1]}`;
      const mid = turn ? [0, 1].map((i) => (p[i] + 3 * c1[i] + 3 * c2[i] + q[i]) / 8) : [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
      T.lay(g, path, lw);
      if (e.label) {
        // `sloped`: along the line, never upside down
        const deg = chord * 180 / Math.PI, slope = /\bsloped\b/.test(String(e.at)) ? deg > 90 ? deg - 180 : deg <= -90 ? deg + 180 : deg : 0;
        g.append(Object.assign(svgEl('text', { x: mid[0], y: -mid[1] + (slope && /\bbelow\b/.test(String(e.at)) ? 0.2 : -0.15), ...(slope ? { transform: `rotate(${-slope} ${mid[0]} ${-mid[1]})` } : {}) }), { textContent: plain(e.label) }));
      }
      g.onpointerdown = (ev) => press(ev, e);
      if (sel === e) for (const [which, [x, y]] of [['from', p], ['to', q]] as ['from' | 'to', number[]][]) endDrag(handle(x!, y!, 'Drag onto an anchor of a node'), e, which);
      return g;
    }
    const press = (ev: Event, e: Item) => { ev.stopPropagation(); ev.preventDefault(); svg.focus({ preventScroll: true }); sel = e; draw(); fields(); };
    const handle = (x: number, y: number, title: string) => {
      const h = svgEl('circle', { class: 'tv-handle', cx: x, cy: -y, r: 0.09 });
      h.append(Object.assign(svgEl('title'), { textContent: title }));
      handles.push(h);
      return h;
    };
    /** The tips of arrow `e` as markers: `back` where the line stops for one (a concave tip's notch), `lay` its line and the band that takes its clicks. */
    function tipsOn(e: Item, defs: Element, look: Stroke) {
      const color = sel === e ? 'var(--tv-accent)' : look.color ?? 'currentColor';
      // tips written in the arrow's options, else those a style of it brings (`flow/.style={-Stealth}`)
      const urls = tipIn(e).map((t, i) => (t ? marker(defs, t, color, !i) : ''));
      return {
        back: (which: 0 | 1, at: number[], ang: number) => { const k = insets.get(urls[which]!.slice(5, -1)) ?? 0; return [at[0]! + k * Math.cos(ang), at[1]! + k * Math.sin(ang)]; },
        lay(g: SVGElement, d: string, lw: number | null, seen = true) {
          const line = svgEl('path', { d }), hit = svgEl('path', { d, class: 'tv-hit' });
          if (look.color) line.style.stroke = look.color;
          if (look.width ?? lw) line.style.strokeWidth = String(Math.max(look.width ?? lw!, 0.012));
          if (look.dash) line.style.strokeDasharray = look.dash;
          if (look.opacity != null) line.style.opacity = String(look.opacity);
          if (urls[1]) line.setAttribute('marker-end', urls[1]);
          if (urls[0]) line.setAttribute('marker-start', urls[0]);
          // a band of HIT_PX screen pixels, however far the view is zoomed out
          hit.style.strokeWidth = String(HIT_PX / (svg.getScreenCTM()?.a || 60));
          g.append(hit);
          if (seen) g.append(line);
        },
      };
    }
    /** A path's points where the canvas has them: an end on a node at its border, or at the anchor the text names. */
    const pointsOf = (e: Item, by: Map<string, Item>): number[][] => {
      const raw = e.pts.map((q) => { const n = q.of && by.get(q.of); return n ? q.at ? anchorAt(n, size(n), round(n), q.at, rot(n)) : [n.x, n.y] : q.p; });
      return raw.map((p, i) => { const { of, at } = e.pts[i]!, n = of && !at && e.form !== 'smooth' ? by.get(of) : null; return n && !n.coordinate ? border(n, raw[i ? i - 1 : 1]!) : p; });
    };
    function pathG(e: Item, by: Map<string, Item>, defs: Element, base: Stroke, lw: number | null) {
      const g = svgEl('g', { class: `tv-edge${sel === e ? ' on' : ''}` }), P = pointsOf(e, by), xy = (p: number[]) => `${+p[0]!.toFixed(4)} ${+(-p[1]!).toFixed(4)}`, n = P.length - 1;
      const T = tipsOn(e, defs, { ...base, ...Object.fromEntries(Object.entries(stroke(e.opts)).filter(([, v]) => v != null)) } as Stroke);
      const [a, b] = [P[0]!, P[1]!], [rx, ry] = [Math.abs(b[0]! - a[0]!) / 2, Math.abs(b[1]! - a[1]!) / 2], to = (p: number[], q: number[]) => Math.atan2(q[1]! - p[1]!, q[0]! - p[0]!);
      const Q = e.closed ? P : P.map((p, i) => (i === 0 ? T.back(0, p, to(p, P[1]!)) : i === n ? T.back(1, p, to(p, P[n - 1]!)) : p));
      // TikZ's `smooth` (tension 0.55): each control point 0.1526 of the way between its neighbours
      const bend = (i: number, j: number, sign: number) => { const m = P.length, q = (l: number) => Q[e.closed ? (l + m) % m : Math.max(0, Math.min(n, l))]!, p = q(i); return i === j ? p : [0, 1].map((c) => p[c]! + sign * 0.1526 * (q(i + 1)[c]! - q(i - 1)[c]!)); };
      const d = e.form === 'rectangle' ? `M${xy(a)}H${b[0]}V${-b[1]!}H${a[0]}Z` : e.form === 'ellipse' ? `M${xy([a[0]!, (a[1]! + b[1]!) / 2])}a${rx} ${ry} 0 1 0 ${b[0]! - a[0]!} 0a${rx} ${ry} 0 1 0 ${a[0]! - b[0]!} 0Z`
        : e.form === 'curve' ? `M${xy(Q[0]!)}C${Q.slice(1).map(xy).join(' ')}`
        : e.form === 'smooth' ? `M${xy(Q[0]!)}${(e.closed ? [...Q, Q[0]!] : Q).slice(1).map((p, i) => `C${xy(!e.closed && !i ? Q[0]! : bend(i, -1, 1))} ${xy(!e.closed && i + 1 === n ? p : bend(i + 1, -1, -1))} ${xy(p)}`).join('')}`
        : `M${Q.map(xy).join('L')}${e.closed ? 'Z' : ''}`;
      // one the text has is as the run drew it until it is edited
      T.lay(g, d, lw, !e.inked || !!e.dirty || sel === e);
      g.onpointerdown = (ev) => {
        press(ev, e);
        const [x0, y0] = at(ev), from = e.pts;
        let moved = false;
        gesture(ev, ([x, y]) => {
          if (!moved && Math.hypot(x! - x0!, y! - y0!) < 0.05 || from.every((q) => q.of)) return;
          moved = true;
          e.pts = from.map((q) => (q.of ? q : { p: [q.p[0]! + snap(x! - x0!), q.p[1]! + snap(y! - y0!)] }));
          touch(e);
          draw();
        }, () => { if (moved) done(); });
      };
      if (sel === e) P.forEach((p, i) => {
        const h = handle(p[0]!, p[1]!, 'Drag to move this point'), joins = !e.closed && (e.form === 'line' || e.form === 'curve') && (i === 0 || i === n);
        h.onpointerdown = (ev) => {
          ev.stopPropagation();
          gesture(ev, (q) => {
            const on = joins ? onNode(nodes(), size, q) : null;
            e.pts = e.pts.map((o, j) => (j !== i ? o : on ? { p: [on.x, on.y], of: on.name, at: '' } : { p: q.map(snap) }));
            hint = on ? `on (${on.name})` : `(${back(k!, e.pts[i]!.p[0]!, e.pts[i]!.p[1]!).map(fmt).join(', ')})`;
            touch(e);
            draw();
          }, done);
        };
      });
      return g;
    }
    const handles: SVGElement[] = [];
    function nodeG(n: Item) {
      const look = lookOf(n), [w, h] = size(n), shape = shapeName(n), o = new Map(look.map(kv));
      const outlined = framed(look) || n.fixed;
      const g = svgEl('g', { class: `tv-node${n.fixed ? ' fixed' : ''}${outlined ? '' : ' bare'}${sel === n ? ' on' : ''}${pending === n.name ? ' pending' : ''}` });
      const rc = o.has('rounded corners') ? cm(o.get('rounded corners')) ?? 4 * PT : 0;
      // a shape but the rectangle (rounded corners its own) is TeX's sample, stretched to the node's box
      const smp = shape !== 'rectangle' && shapeInfo.get(shape)?.sample;
      const body = smp ? svgEl('svg', { class: 'tv-shape', x: n.x - w / 2, y: -n.y - h / 2, width: w, height: h, viewBox: smp.box.join(' '), preserveAspectRatio: 'none', overflow: 'visible' })
        : shape === 'circle' ? svgEl('circle', { cx: n.x, cy: -n.y, r: Math.max(w, h) / 2 })
        : svgEl('rect', { x: n.x - w / 2, y: -n.y - h / 2, width: w, height: h, rx: rc });
      if (smp) { body.innerHTML = smp.inner; body.style.setProperty('--k', String(Math.sqrt(smp.box[2] / w * smp.box[3] / h))); }
      if (o.get('fill')) body.style.fill = css(o.get('fill')) ?? '';
      if (o.get('draw')) body.style.stroke = css(o.get('draw')) ?? '';
      // turned about its centre, as `rotate=` turns it: the frame and the label in one group
      const ink = rot(n) ? svgEl('g', { transform: `rotate(${-rot(n)} ${n.x} ${-n.y})` }) : g;
      ink.append(body);
      if (ink !== g) g.append(ink);
      const t = setLabel(svgEl('text', { x: n.x, y: -n.y }), n.coordinate ? '' : n.label);
      const grown = Math.abs(+(o.get('scale') ?? 1)) || 1;
      if (grown !== 1) t.style.fontSize = `${0.32 * grown}px`;
      const f = (o.get('font') ?? font).match(/\\(\w+)/g) ?? [];
      for (const cs of f.map((x) => x.slice(1))) {
        if (FONT[cs]) t.style.fontSize = `${0.32 * grown * FONT[cs]}px`;
        if (cs === 'bfseries') t.style.fontWeight = 'bold';
        if (cs === 'itshape') t.style.fontStyle = 'italic';
        if (cs === 'ttfamily') t.style.fontFamily = 'ui-monospace, monospace';
        if (cs === 'sffamily') t.style.fontFamily = 'ui-sans-serif, sans-serif';
      }
      const text = o.get('text') ?? look.map(kv).findLast(([key, v]) => !v && colors.has(key))?.[0];
      // on a fill, black text as TikZ sets it, white on a dark one, in either theme
      const bg = /^#[0-9a-f]{6}$/i.test(body.style.fill ? String(css(o.get('fill'))) : '') && PARSE.HTML!(css(o.get('fill'))!);
      if (text) t.style.fill = css(text) ?? '';
      else if (bg) t.style.fill = luma(bg) > 0.45 ? '#000' : '#fff';
      ink.append(t);
      if (n.fixed) g.append(Object.assign(svgEl('title'), { textContent: `${n.name}: made by code, kept as it is` }));
      else if (!outlined) g.append(Object.assign(svgEl('title'), { textContent: `${n.name}: no outline drawn (no draw key), the faint frame shows its size` }));
      drag(g, n);
      return g;
    }
    // the layers the run declared, in the order pgf stacks them: shown or hidden
    function layersRow() {
      layerRow.hidden = layers.length < 2;
      if (layerRow.hidden || layerRow.childElementCount) return layerRow.querySelectorAll('input').forEach((i) => { i.checked = !hidden.has(i.name); });
      layerRow.append(el('span', 'tv-muted', 'Layers'));
      for (const l of layers) {
        const off = !order.includes(l);
        const lab = el('label', `tv-chip${off ? ' tv-off' : ''}`, `<input type="checkbox" name="${esc(l)}" checked> ${esc(l)}`);
        lab.title = off ? `${l} is declared but not in \\pgfsetlayers: pgf does not draw it` : `Show or hide what is on ${l}`;
        (lab.firstChild as HTMLInputElement).onchange = (e) => { if ((e.target as HTMLInputElement).checked) hidden.delete(l); else hidden.add(l); draw(); };
        layerRow.append(lab);
      }
    }
    // the property editor (dialogs.js `properties`) over a list of options, completed from the run's keys
    const D = self.satexDialogs;
    const keyList = () => {
      const have = new Set((R.keys ?? []).map((x: Rec) => x.name));
      const more = [...picStyles(), ...docStyles.filter((d: Rec) => !d.deleted)].filter((x) => !have.has(x.name)).map((x) => ({ name: x.name, type: 'flag' }));
      return [...(R.keys ?? []), ...more];
    };
    const props = (o: { get: () => string[]; set: (l: string[]) => void; skip?: (o: string) => unknown; label?: string }) => D?.properties?.({ keys: keyList() as PropKey[], colors: [...colors.keys()], nodes: nodes().map((n) => n.name), css, commit: done, ...o }) ?? el('span');
    // the selection's inspector: a node's text and shape, an arrow's label, tips and anchors, the
    // layer of either; every other key in the property editor
    function fields() {
      side.replaceChildren();
      const it = sel;
      if (!it || it.deleted || it.fixed || it.coordinate) {
        side.append(el('span', 'tv-muted', it?.fixed ? `(${esc(it.name)}) is made by code: edit it in the source` : 'Select a node or an arrow to edit it.'));
        return styles();
      }
      const grid = el('div', 'tv-form tv-inspector');
      const row = <E extends Node>(label: string, input: E) => { const l = el('label', 'tv-field', `<span>${esc(label)}</span>`); l.append(input); grid.append(l); return input; };
      const input = (value: string | undefined, placeholder: string, set: (v: string) => void) => {
        const i = Object.assign(el('input', 'tv-input'), { value: value ?? '', placeholder, spellcheck: false });
        i.oninput = () => { if (!balanced(i.value)) return i.classList.add('tv-bad'); i.classList.remove('tv-bad'); set(i.value); touch(it); draw(); };
        i.onchange = done;
        return i;
      };
      const select = (choices: string[][], value: unknown, set: (v: string) => void) => {
        const i = el('select', 'tv-input', choices.map(([v, l]) => `<option value="${esc(v)}"${v === value ? ' selected' : ''}>${esc(l)}</option>`).join(''));
        i.onchange = () => { set(i.value); touch(it); draw(); done(); };
        return i;
      };
      const isShape = (o: string) => { const [key, v] = kv(o); return key === 'shape' || (!v && shapes.includes(key)); };
      const shapeKeys = new Set<string>(shapeInfo.get(it.type === 'node' ? shapeName(it) : '')?.keys.map((x: Rec) => x.name));
      const handled = (o: string) => isShape(o) || o === it.place?.opt || tipsOf(o) || SHIFTS.includes(kv(o)[0]) || shapeKeys.has(kv(o)[0]);
      const head = el('div', 'tv-row');
      head.append(el('b', 'tv-muted', esc(it.type === 'path' ? 'path' : it.type === 'edge' ? `${it.from} ${it.arrow === '-' ? '--' : it.arrow} ${it.to}` : `(${it.name})${it.parent ? ` in matrix (${it.parent.name})` : ''}`)));
      if (it.place) head.append(el('span', 'tv-muted', esc(`placed ${it.place.opt ?? `at (${it.place.of}) shifted`}: drag to change`)));
      if (it.type === 'node' && !it.parent && !it.cell) {
        // the lock: this node stays relative to a neighbour, whatever the global toggle says
        const lock = Object.assign(el('label', 'tv-muted', '<input type="checkbox"> keep relative'), { title: 'Drags write this node relative to a neighbour, never at (x,y)' });
        (lock.firstChild as HTMLInputElement).checked = keep(it);
        (lock.firstChild as HTMLInputElement).disabled = relMode();
        (lock.firstChild as HTMLInputElement).onchange = () => {
          if ((lock.firstChild as HTMLInputElement).checked) locked.add(it.name); else locked.delete(it.name);
          pref.locked = [...locked];
          saveGrid();
          if ((lock.firstChild as HTMLInputElement).checked && it.at) { relate(it); done(); }
          fields();
        };
        head.append(lock);
      }
      side.append(head);
      // the other shapes the last drawing may be
      const d = drawn.at(-1);
      if (d?.item === it) {
        const chips = el('div', 'tv-row tv-readings', '<span class="tv-muted">Drawn as</span>'), names = new Map<string, number>();
        d.shapes.forEach((x, i) => { const name = readingName(x); if (!names.has(name) && (i === d.pick || x.err < d.shapes[0]!.err + 0.1) && names.size < 5) names.set(name, i); });
        for (const [name, i] of names) {
          const b = Object.assign(btn('tv-chip', esc(name)), { ariaPressed: String(name === readingName(d.shapes[d.pick]!)), onclick: () => read(d, i) });
          chips.append(b);
        }
        side.append(chips);
      }
      side.append(grid);
      const tipRows = () => {
        const [st, en] = tipsOf(it.arrow) ?? ['', ''];
        const tip = (which: 0 | 1, value: string) => {
          const wrap = el('span', 'tv-row');
          const sel2 = select([], value, (v: string) => { const t = tipsOf(it.arrow) ?? ['', '']; t[which] = v; it.arrow = `${t[0]}-${t[1]}`; fields(); });
          sel2.innerHTML = tipOptions(value);
          wrap.append(sel2);
          const svg2 = (R.tips ?? []).find((t: Rec) => t.name === (value === '>' && tipDefault ? tipDefault : value))?.svg;
          if (svg2) wrap.append(Object.assign(el('img', 'tv-tip-preview'), { src: `data:image/svg+xml;utf8,${encodeURIComponent(svg2)}`, alt: value, style: which ? '' : 'transform: scaleX(-1)' }));
          return wrap;
        };
        row('start tip', tip(0, st));
        row('end tip', tip(1, en));
      };
      if (it.type === 'path') { if (!it.closed && it.form !== 'rectangle' && it.form !== 'ellipse') tipRows(); } else if (it.type === 'edge') {
        row('label', input(it.label, 'label on the arrow', (v: string) => { it.label = v; }));
        const lat = row('label at', input((it.label ? it.at || 'above' : it.at) as string, 'above, below left, sloped, near end', (v: string) => { it.at = v.trim(); }));
        lat.setAttribute('list', 'tv-label-at');
        grid.append(el('datalist', '', ['above', 'below', 'left', 'right', 'above left', 'above right', 'below left', 'below right', 'midway', 'near start', 'near end', 'sloped, above', 'swap'].map((w) => `<option value="${w}">`).join('')));
        (grid.lastChild as Element).id = 'tv-label-at';
        tipRows();
        row('anchors', el('span', 'tv-muted', esc(`${it.fromAt || 'border'} → ${it.toAt || 'border'}: drag an end onto a node's anchor`)));
      } else {
        row('text', input(it.label, 'text', (v: string) => { it.label = v; }));
        const sh = it.opts.map(kv).find(([key, v]) => key === 'shape' || (!v && shapes.includes(key)));
        const shape = sh ? sh[1] || sh[0] : 'rectangle', info = shapeInfo.get(shapeName(it));
        const pickShape = select([], shape, (v: string) => {
          const i = it.opts.findIndex(isShape), own = new Set(shapeInfo.get(shape)?.keys.map((x: Rec) => x.name));
          // rectangle is the default: no key for it; the old shape's options go with it
          const list = it.opts.filter((o, j: number) => j !== i && !own.has(kv(o)[0]));
          if (v !== 'rectangle') list.splice(i < 0 ? list.length : Math.min(i, list.length), 0, v);
          it.opts = list;
          fields();
        });
        // the run's shapes first, then one group per library not loaded
        const groups = new Map<string, string[]>();
        for (const x of shapeInfo.values()) groups.set(x.load ?? '', [...(groups.get(x.load ?? '') ?? []), x.name]);
        const option = (x: string) => `<option value="${esc(x)}"${x === shape ? ' selected' : ''}>${esc(x)}</option>`;
        pickShape.innerHTML = [...groups].map(([load, names]) => (load ? `<optgroup label="${esc(`loads ${load}`)}">${names.map(option).join('')}</optgroup>` : names.map(option).join(''))).join('');
        const shapeRow = el('span', 'tv-row');
        shapeRow.append(pickShape);
        if (info?.svg) shapeRow.append(Object.assign(el('img', 'tv-shape-preview'), { src: `data:image/svg+xml;utf8,${encodeURIComponent(info.svg)}`, alt: info.name }));
        row('shape', shapeRow);
        if (info?.load) grid.append(el('span', 'tv-muted', esc(`loads ${info.load} when applied`)));
        // the options the shape's code reads (`regular polygon sides`), the run's value as the placeholder
        for (const key of info?.keys ?? []) {
          const at = () => it.opts.findIndex((o) => kv(o)[0] === key.name);
          row(key.name, input(at() < 0 ? '' : kv(it.opts[at()])[1] ?? '', key.default, (v: string) => {
            const i = at(), o = v.trim() ? `${key.name}=${v.trim()}` : null;
            it.opts = i < 0 ? (o ? [...it.opts, o] : it.opts) : it.opts.flatMap((x, j: number) => (j === i ? (o ? [o] : []) : [x]));
          }));
        }
        if (!it.parent) {
          // a new node beside this one, placed relative to it (positioning's `right=of`, else TikZ's `right of=`)
          const beside = el('span', 'tv-row tv-beside');
          for (const [dir, arrowGlyph] of [['left', '←'], ['above', '↑'], ['below', '↓'], ['right', '→']]) {
            const b = btn('tv-button', arrowGlyph);
            b.title = `Add a node ${dir} of (${it.name})`;
            b.ariaLabel = b.title;
            b.onclick = () => addBeside(it, dir);
            beside.append(b);
          }
          row('add beside', beside);
        }
      }
      if (layers.length > 1) row('layer', select(layers.map((l) => [l, l]), layerOf(it), (v: string) => { toLayer(it.parent ?? it, v); }));
      side.append(el('h4', 'tv-h', 'Properties'), props({ get: () => it.opts, set: (l: string[]) => { it.opts = l; touch(it); draw(); }, skip: handled }));
      styles();
    }
    /** A node `dir` of `n`, its look copied: positioning's `dir=of n` when loaded, else `dir of=n`. */
    const addBeside = (n: Item, dir: string) => {
      const opt = (R.libraries ?? []).includes('positioning') ? `${dir}=of ${n.name}` : `${dir} of=${n.name}`;
      const look = n.opts.filter((o) => o !== n.place?.opt && !SHIFTS.includes(kv(o)[0]) && kv(o)[0] !== 'node distance');
      add({ type: 'node', name: fresh('n'), label: 'Node', opts: [opt, ...look], at: false, x: n.x, y: n.y, place: { ...placement(opt)!, opt } });
      sel = state.items.at(-1)!;
      draw(true);
      fields();
      side.querySelector('input')?.select();
      done();
    };
    /** The run's drawing (`s.sketch`) of what the canvas does not draw itself: the statements kept as code, the arrows
     * between nodes it does not know. Each path and text names the place of its call; `box` in cm, y up. */
    const ink = ((): { el(): SVGElement; box: number[] } | null => {
      if (!s.sketch || !s.body_at) return null;
      const starts = [0, ...[...s.body.matchAll(/\n/g)].map((m) => m.index! + 1)], [line, col] = s.body_at, of = new Set<Item>();
      let end = 0;
      const ends = state.items.map((i) => (end += i.text?.length ?? 0)), known = new Set(nodes().map((n) => n.name));
      const whose = new Map<Rec, Item>();
      const own = (what: Rec) => {
        const at = what.at, from = !at ? -1 : at[0] === line ? at[1] - col : (starts[at[0] - line] ?? NaN) + at[1] - 1, it = from >= 0 ? state.items[ends.findIndex((e) => from < e)] : undefined;
        if (it && (it.type === 'node' || it.type === 'matrix' || it.type === 'edge' && known.has(it.from) && known.has(it.to))) return false;
        if (it) { of.add(it); whose.set(what, it); it.inked ??= of.size; }
        return true;
      };
      const paths = s.sketch.paths.filter(own), texts = s.sketch.texts.filter(own);
      if (!paths.length && !texts.length) return null;
      const make = (paths: Rec[], texts: Rec[]): [SVGElement, number[]] => {
        const host = el('div', '', self.satexSketch.svg({ ...s.sketch, box: null, paths, texts }, 1)).firstElementChild as SVGElement;
        const [x, y, w, h] = ['x', 'y', 'w', 'h'].map((a) => +host.dataset[a]! * PT) as [number, number, number, number];
        for (const [a, v] of Object.entries({ x, y, width: w, height: h, overflow: 'visible' })) host.setAttribute(a, String(v));
        return [host, [x, -y - h, x + w, -y]];
      };
      // a path stands where the run drew it, else (a style moves it) it is code
      const by = new Map(nodes().map((n) => [n.name, n]));
      for (const it of of) if (it.type === 'path') {
        const xs = paths.filter((p: Rec) => whose.get(p) === it).flatMap((p: Rec) => (p.d.match(/-?\d+(?:\.\d+)?/g) ?? []).map(Number)), at = pointsOf(it, by).filter((_, i) => it.form !== 'curve' || i % 3 === 0);
        if (at.some(([x, y]) => !xs.some((v: number, i: number) => i % 2 === 0 && (it.form === 'ellipse' || Math.hypot(v * PT - x!, -xs[i + 1]! * PT - y!) < 0.4)))) it.type = 'code';
      }
      // what an edited path was drawn as goes
      const left = (p: Rec) => { const it = whose.get(p); return it?.type !== 'path' || state.items.some((i) => i.inked === it.inked && !i.dirty && !i.deleted && sel !== i); };
      let last = '', shown = make(paths, texts);
      const box = shown[1];
      return {
        box,
        el() {
          const [p, t] = [paths.filter(left), texts.filter(left)], key = [...p, ...t].map((x: Rec) => [...paths, ...texts].indexOf(x)).join();
          if (key !== last && (p.length || t.length)) shown = make(p, t);
          else if (!p.length && !t.length) shown = [svgEl('g'), box];
          last = key;
          return shown[0];
        },
      };
    })();
    // what stays code: listed read-only, never dropped
    const code = state.items.filter((i) => i.type === 'code' && i.code.trim());
    for (const it of code) { const m = it.code.match(PATH); if (m) { const pts = [...m[1]!.matchAll(/\(\s*(-?[\d.]+)\s*(?:cm)?\s*,\s*(-?[\d.]+)\s*(?:cm)?\s*\)/g)].map((p): number[] => [+p[1]!, +p[2]!]); if (pts.length === m[1]!.split('--').length) it.path = pts; } }
    if (code.length) kept.innerHTML = `<h4 class="tv-h">Kept as code (${code.length})</h4>` + code.map((i) => `<pre>${esc(i.code.length > 160 ? i.code.slice(0, 160) + '…' : i.code)}</pre>`).join('');
    // the picture's options: its snapshot's `[…]`, applied as typed
    const settings = el('details', 'tv-mermaid', '<summary>Picture options</summary>');
    const picChanged = () => { picDirty = true; applyPic(); draw(); };
    const picSet = (l: string[]) => { pic.list.splice(0, pic.list.length, ...l.map((o): [string, string, string] => [...kv(o), o])); picChanged(); };
    // relative placement: a toggle each viewer keeps, and converting the nodes at `at` once
    const relRow = el('div', 'tv-row tv-relative');
    const relBox = Object.assign(el('label', 'tv-muted', '<input type="checkbox"> place nodes relative to a neighbour'), { title: 'Moved and new nodes are written as right=1cm of a (positioning), not at (x,y)' });
    (relBox.firstChild as HTMLInputElement).checked = relMode();
    const relAll = el('button', 'tv-button', 'Make all relative');
    // on, the toggle enforces: every node at (x,y) is made relative at once
    (relBox.firstChild as HTMLInputElement).onchange = () => { pref.relative = (relBox.firstChild as HTMLInputElement).checked; saveGrid(); if (pref.relative) relAll.click(); else fields(); };
    relAll.type = 'button';
    relAll.title = 'Write every node at (x,y) relative to the nearest node before it, distances on the grid';
    relAll.onclick = () => {
      const absolute = own().filter((n) => !n.cell && n.at);
      let made = 0;
      for (const n of absolute) if (!relate(n).at) made++;
      draw(true);
      fields();
      done();
      status.textContent = `${made} of ${absolute.length} node${absolute.length === 1 ? '' : 's'} at (x,y) now relative${made < absolute.length ? '; the rest have no node before them to refer to' : ''}`;
    };
    relRow.append(relBox, relAll);
    const picture = () => {
      settings.replaceChildren(settings.firstChild!, relRow);
      settings.append(props({ get: () => pic.list.map((e) => e[2]), set: picSet, skip: (o: string) => STYLE_DEF.test(kv(o)[0]), label: 'Add a picture key' }));
    };
    picture();
    // named styles: the picture's (`box/.style={…}` in its options) and the document's (`\tikzset`), each
    // edited with the property editor, applied to the selection by name, new ones in either place
    const stylesBox = el('details', 'tv-mermaid tv-styles', '<summary>Styles</summary>');
    let openStyle: string | null = null;
    function styles() {
      const list: Rec[] = [...picStyles().map((p) => ({ ...p, where: 'picture' })), ...docStyles.filter((d: Rec) => !d.deleted).map((d: Rec) => ({ ...d, where: 'document' }))];
      const target = sel && !sel.fixed && !sel.deleted && !sel.coordinate ? sel : null;
      const rows = list.map((st) => {
        const r = el('div', 'tv-style' + (openStyle === `${st.where}:${st.name}` ? ' on' : ''));
        const head = el('div', 'tv-row');
        const name = btn('tv-choice', `<b>${esc(st.name)}</b><span>${esc(st.body || 'no keys')}</span>`);
        name.title = `Edit the keys of ${st.name}`;
        name.onclick = () => { openStyle = openStyle === `${st.where}:${st.name}` ? null : `${st.where}:${st.name}`; styles(); };
        const has = target?.opts.includes(st.name);
        const use = btn('tv-button', has ? 'Remove' : 'Apply');
        use.disabled = !target || STYLE_EVERY.test(st.name);
        use.title = !target ? 'Select a node or an arrow first' : has ? `Take ${st.name} off the selection` : `Add ${st.name} to the selection's options`;
        use.onclick = () => { target!.opts = has ? target!.opts.filter((o) => o !== st.name) : [...target!.opts, st.name]; touch(target!); draw(); fields(); done(); };
        const del = btn('tv-button tv-danger sd-icon', TRASH);
        del.title = `Delete the style ${st.name}`;
        del.ariaLabel = del.title;
        del.onclick = () => {
          if (st.where === 'picture') picSet(pic.list.map((e) => e[2]).filter((o) => kv(o)[0] !== st.key));
          else { const d = docStyles.find((x: Rec) => x.name === st.name); if (d!.isNew) docStyles = docStyles.filter((x: Rec) => x !== d); else d!.deleted = true; applyPic(); draw(); }
          done();
          styles();
        };
        head.append(name, el('span', 'tv-badge', st.where), use, del);
        r.append(head);
        if (openStyle === `${st.where}:${st.name}`) {
          const setBody = (l: string[]) => {
            const body = l.join(', ');
            if (st.where === 'picture') { pic.set(st.key, body); picChanged(); }
            else { docStyles.find((x: Rec) => x.name === st.name)!.body = body; applyPic(); draw(); }
            name.querySelector('span')!.textContent = body || 'no keys';
          };
          r.append(props({ get: () => opts((st.where === 'picture' ? picStyles() : docStyles).find((x: Rec) => x.name === st.name)?.body ?? ''), set: setBody, label: `Add a key to ${st.name}` }));
        }
        return r;
      });
      // a new style: a name, where it goes, its keys from the selection's own keys if one is selected
      const add = el('div', 'tv-row tv-style-new');
      const nm = Object.assign(el('input', 'tv-input'), { placeholder: 'new style name', spellcheck: false, ariaLabel: 'new style name' });
      const where = el('select', 'tv-input', `<option value="picture">in this picture</option>${R.load_at ? '<option value="document">in the preamble (\\tikzset)</option>' : ''}`);
      where.ariaLabel = 'where the style goes';
      const make = btn('tv-button', target ? 'Create from selection' : 'Create');
      make.title = target ? 'A style of the selection\'s keys (not its shape or place); the selection then uses it' : 'A new style with no keys yet';
      make.disabled = !where.options.length;
      make.onclick = () => {
        const n = nm.value.trim();
        const taken = list.some((x) => x.name === n) || (R.keys ?? []).some((x: Rec) => x.name === n && !x.style);
        if (!/^[A-Za-z][\w -]*$/.test(n) || taken) { nm.classList.add('tv-bad'); nm.title = taken ? `${n} is a key already` : 'letters, digits, spaces and dashes'; return; }
        const own: string[] = target ? target.opts.filter((o) => !(kv(o)[0] === 'shape' || shapes.includes(o) || o === target.place?.opt || tipsOf(o) || SHIFTS.includes(kv(o)[0]))) : [];
        const body = own.join(', ');
        if (where.value === 'picture') { pic.set(`${n}/.style`, body); picDirty = true; }
        else docStyles = [...docStyles, { name: n, body, orig: null, isNew: true }];
        if (target) { target.opts = [...target.opts.filter((o) => !own.includes(o)), n]; touch(target); }
        openStyle = `${where.value}:${n}`;
        applyPic();
        draw();
        fields();
        done();
      };
      nm.onkeydown = (e) => { nm.classList.remove('tv-bad'); if (e.key === 'Enter') { e.preventDefault(); make.click(); } };
      add.append(nm, where, make);
      stylesBox.replaceChildren(stylesBox.firstChild!, ...(list.length ? rows : [el('div', 'tv-muted', 'No named styles yet. A style is a set of keys under a name: apply it to many nodes, change it once.')]), add);
      stylesBox.firstChild!.textContent = `Styles${list.length ? ` (${list.length})` : ''}`;
    }
    // Mermaid: the drawing as a flowchart, live; a flowchart typed or pasted imports
    const mer = el('details', 'tv-mermaid', '<summary>Mermaid flowchart</summary>');
    const text = Object.assign(el('textarea', 'tv-input'), { rows: 6, spellcheck: false, ariaLabel: 'Mermaid flowchart' });
    let typed = false;
    text.oninput = () => { typed = true; };
    const loss = el('div', 'tv-muted');
    const mrow = el('div', 'tv-actions');
    const button = (label: string, title: string, f: () => void) => { const b = btn('tv-button', label); b.title = title; b.onclick = f; mrow.append(b); };
    const take = (replace: boolean) => () => { if (importMermaid(state, text.value, s.spacing || 2, replace).nodes.length) { typed = false; sel = null; draw(true); fields(); done(); } };
    button('Import, replace', 'Replace the nodes and arrows by the flowchart', take(true));
    button('Import, merge', 'Add the flowchart: nodes with a name already here are kept', take(false));
    button('Copy', 'Copy the flowchart', () => { if (typed) { typed = false; mermaid(); } navigator.clipboard?.writeText(text.value); text.select(); });
    function mermaid() {
      const edges = live().filter((i) => i.type === 'edge');
      if (!typed) text.value = mermaidOut(nodes(), edges);
      const lost = mermaidLoss(own(), edges, code.length + live().filter((i) => i.type === 'path').length);
      loss.textContent = lost.length ? `Not in the flowchart: ${lost.join(', ')}.` : '';
    }
    mer.append(text, loss, mrow);
    /** The defining calls with the document's styles edited, and new preamble calls: the libraries the drawing now needs (matrix, positioning for `right=of`), new styles. */
    const preamble = () => {
      const out = structuredClone(R.defs ?? []), tikz = { name: 'tikz', options: '' };
      for (const d of docStyles.filter((d: Rec) => d.def != null && (d.deleted || d.body !== d.orig))) d.deleted ? S.setKeys(out[d.def], [d.key], []) : S.set(out[d.def], d.key, d.body);
      // a shape of a library not loaded: its load as the run's shapes name it (`\usetikzlibrary{shapes.geometric}`)
      const shapeLoads = own().map((n) => shapeInfo.get(shapeName(n))?.load?.match(/^\\use(tikz|pgf)library\{(.+)\}$/)).filter((m): m is RegExpMatchArray => !!m);
      const need = ([['matrix', live().some((i) => i.type === 'matrix')], ['positioning', own().some((n) => n.place && !n.place.centers)], ...shapeLoads.filter((m) => m[1] === 'tikz').map((m) => [m[2]!, true])] as [string, boolean][])
        .filter(([l, used]) => used && !(R.libraries ?? []).includes(l)).map(([l]) => l);
      const made = docStyles.filter((d: Rec) => d.isNew && !d.deleted).map((d: Rec) => ({ key: `${d.name}/.style`, value: d.body }));
      // library loads: the printer joins them to the preamble's list, the root's for an `\input` file (no place needed)
      const at = R.load_at ?? { line: 0, character: 0 };
      if (need.length) out.push(S.call('usetikzlibrary', [S.keys('{', [...new Set(need)].map((l) => [l, '']))], at, tikz));
      const pgfLibs = [...new Set(shapeLoads.filter((m) => m[1] === 'pgf').map((m) => m[2]))];
      if (pgfLibs.length) out.push(S.call('usepgflibrary', [S.keys('{', pgfLibs.map((l) => [l, '']))], at, tikz));
      if (made.length && R.load_at) out.push(S.call('tikzset', [{ ...S.keys('{'), keys: made }], R.load_at, tikz));
      return out;
    };
    const writeIt = () => {
      // the server prints the picture's snapshot with its body and options, tikz loaded when the run lacks it
      const node = { ...structuredClone(s.node), body: emit(state, k!) }, keys = pic.keys(), a = node.args.find((x: Rec) => x.keys);
      if (picDirty && a) a.keys = keys; else if (picDirty && keys.length) node.args.unshift({ ...S.keys('['), keys });
      return S.write(ctx, [node, ...preamble()], (m) => { status.textContent = m; });
    };
    const { el: foot, apply: write } = footer(root, ctx, { status, apply: writeIt, label: s.wrap ? 'Insert drawing' : 'Apply', H });
    // the canvas and, beside it, a panel that scrolls on its own: tools and footer stay in view
    const panel = el('div', 'tv-draw-side');
    panel.append(side, layerRow, stylesBox, settings, mer, kept);
    if (s.note) panel.append(el('div', 'tv-text', ctx.markdown(s.note)));
    const main = el('div', 'tv-draw-main');
    main.append(svg, panel);
    root.append(bar, main);
    root.append(foot);
    draw(true);
    fields();
    return root;
  }
  // ---- a command's definition history (crates/editor/src/lsp/plugins/history.rs): newest first, then other paths
  /** One event as text: what changed the text, its state, the copy it made, the calls its body holds. */
  const historyEvent = (e: Rec) => {
    const c = e.change, tick = (t: unknown) => `\`${t}\``;
    const change = !c ? '' : c.kind === 'replaces' ? `replaces ${tick(c.removed)} by ${tick(c.added)}` : c.kind === 'removes' ? `removes ${tick(c.removed)}`
      : c.kind === 'same' ? 'keeps the text' : `${c.kind} ${tick(c.added)}`;
    return {
      by: e.by ?? '', at: e.file && e.line ? `${e.path ?? e.file}:${e.line}` : '', owner: e.owner ?? '', state: e.state ?? '', change,
      copies: e.copies ? { name: e.copies.name, at: `${e.copies.path ?? e.copies.file}:${e.copies.line}`, by: e.copies.by } : null,
      calls: (e.calls ?? []).map((k: Rec) => ({ name: k.name, note: k.holds ? `holds ${k.holds} of ${k.at}` : '' })),
      when: (e.when ?? []).join(' and '), local: !!e.local,
    };
  };
  function history(s: Rec, ctx: ViewCtx) {
    const box = el('div', 'tv-history'), trail = [s.name];
    let pretty = true;
    const of = (n: string): Rec | undefined => (n === s.name ? s.history : s.histories?.[n]);
    const tick = (t: string) => esc(t).replace(/`([^`]*)`/g, '<code>$1</code>');
    // a name with a history here opens it, others are plain
    const cs = (n: string) => (of(n) && n !== trail.at(-1) ? `<button type="button" class="tv-hist-cs" data-cs="${esc(n)}" title="its definition history">${esc(n)}</button>` : `<code>${esc(n)}</code>`);
    // a body's names open their own history in place: no separate list of calls
    const linked = (text: string, calls: Rec[]) => {
      const note = new Map(calls.map((k: Rec) => [k.name, k.note]));
      return text.split(/(\\[A-Za-z@:_]+)/).map((t, i) => {
        if (i % 2 === 0 || !of(t) || t === trail.at(-1)) return esc(t);
        const n = note.get(t);
        return `<button type="button" class="tv-hist-cs tv-hist-inline" data-cs="${esc(t)}" title="${esc(`${t}: its definition history${n ? `, ${n}` : ''}`)}">${esc(t)}</button>`;
      }).join('');
    };
    const event = (e: Rec) => {
      const v = historyEvent(e), text = pretty && e.pretty ? e.pretty : e.body;
      const row = el('div', 'tv-hist-event');
      row.dataset.state = v.state;
      row.innerHTML = `<div class="tv-hist-head"><span class="tv-hist-state">${esc(v.state)}</span> <code>${esc(v.by)}</code>${v.at ? ` ${place(v.at)}` : ''}${v.owner ? ` <span class="tv-muted">${esc(v.owner)}</span>` : ''}${v.local ? ' <span class="tv-muted">local to a group</span>' : ''}</div>` +
        (v.when ? `<div class="tv-hist-when">when ${tick(v.when)}</div>` : '') +
        (v.change ? `<div class="tv-hist-change">${tick(v.change)}</div>` : '') +
        (v.copies ? `<div class="tv-hist-copy">copies ${cs(v.copies.name)} as ${esc(v.copies.by)} made it at ${place(v.copies.at)}</div>` : '') +
        (text != null ? (text === '' ? '<div class="tv-muted">empty</div>' : `<pre class="tv-hist-body"><code>${linked(text, v.calls)}</code></pre>`) : '');
      return row;
    };
    const draw = () => {
      const name = trail.at(-1)!, h: Rec = of(name) ?? { entries: [], other: [] }, all = [...h.entries, ...h.other];
      const nav = el('div', 'tv-hist-nav', trail.map((n: string, i: number) => (i < trail.length - 1 ? `<button type="button" class="tv-hist-cs" data-back="${i}">${esc(n)}</button> ›` : `<b><code>${esc(n)}</code></b>`)).join(' '));
      const tools = el('div', 'tv-actions');
      if (all.some((e: Rec) => e.pretty)) {
        const b = btn('tv-button', pretty ? 'Show raw' : 'Pretty print');
        b.title = pretty ? 'each body as one line, as TeX shows it' : 'one statement per line, groups and conditionals indented';
        b.onclick = () => { pretty = !pretty; draw(); };
        tools.append(b);
      }
      if (ctx.trace) {
        const b = btn('tv-button tv-primary', `Trace a call of ${esc(name)}`);
        b.onclick = () => { ctx.close?.(); ctx.trace!(name); };
        tools.append(b);
      }
      // a timeline, newest on top: this path's events on one line, other paths' forked off beside it
      const lane = el('div', 'tv-hist-lane'), parts = [nav, tools, el('div', 'tv-h', 'Newest first'), lane];
      lane.append(...h.entries.map(event));
      if (!h.entries.length) lane.append(el('div', 'tv-text', `<p>The run recorded no definition of ${esc(name)} on the path that ends here.</p>`));
      if (h.earlier) lane.append(el('div', 'tv-text tv-muted', `<p>${h.earlier} earlier events not shown.</p>`));
      if (h.other?.length || h.undefined_elsewhere) {
        const fork = el('div', 'tv-hist-lane tv-hist-fork');
        fork.append(el('div', 'tv-h', 'On other paths'), ...(h.other ?? []).map(event));
        if (h.undefined_elsewhere) fork.append(el('div', 'tv-text', `<p>${esc(name)} is undefined on some paths.</p>`));
        parts.push(fork);
      }
      box.replaceChildren(...parts);
    };
    box.onclick = (e: MouseEvent) => {
      const t = e.target as HTMLElement, b = t.closest<HTMLElement>('[data-cs], [data-back]');
      if (b?.dataset.cs) { trail.push(b.dataset.cs); draw(); } else if (b) { trail.length = +b.dataset.back! + 1; draw(); } else if (t.closest('a.place')) ctx.close?.();
    };
    draw();
    return box;
  }
  RENDER.history = (s, _view, ctx) => history(s, ctx);
  RENDER.drawing = drawing;
  // ---- circuits (circuitikz, opened by the playground): components between two points `\draw (0,0) to[R, l=$R_1$] (2,0);`
  // (chains too), wires `--`, ground `\draw (0,0) node[ground] {};`, gates `\node[and port] (G1) at (4,1) {};`.
  // A statement the canvas cannot read stays code; one it can stays as written until edited.
  /** The palette: circuitikz's name, the button's label, the placement (two points, one point, a gate). */
  const PARTS: [string, string, string][] = [['short', 'Wire', 'two'], ['R', 'Resistor', 'two'], ['C', 'Capacitor', 'two'], ['L', 'Inductor', 'two'],
    ['V', 'Voltage', 'two'], ['I', 'Current', 'two'], ['nos', 'Switch', 'two'], ['D', 'Diode', 'two'], ['ground', 'Ground', 'one'],
    ['and port', 'AND', 'gate'], ['or port', 'OR', 'gate'], ['not port', 'NOT', 'gate']];
  const placeOf = (kind: string) => PARTS.find((p) => p[0] === kind)?.[2];
  /** A point or a gate's anchor (`G1.in 1`). */
  type CPt = number[] | string;
  interface CPart { kind: string; a: CPt; b?: CPt; label: string; opts: string[]; name?: string }
  interface CStmt { lead: string; code: string; parts: CPart[] | null; dirty?: boolean }
  /** The anchors of the ports, about where circuitikz puts them around the node, in cm. */
  const PORTS: Record<string, Record<string, number[]>> = { and: { 'in 1': [-0.8, 0.28], 'in 2': [-0.8, -0.28], out: [0.8, 0] }, not: { in: [-0.8, 0], out: [0.8, 0] } };
  PORTS.or = PORTS.and;
  const cPt = (s: string): CPt => { const m = /^\s*(-?\d*\.?\d+)\s*,\s*(-?\d*\.?\d+)\s*$/.exec(s); return m ? [+m[1]!, +m[2]!] : s.trim(); };
  const cNum = (v: number) => String(+v.toFixed(2));
  const cText = (p: CPt) => typeof p === 'string' ? `(${p})` : `(${cNum(p[0]!)},${cNum(p[1]!)})`;
  /** A part's options read: its kind first, `l=` its label, the rest kept. */
  function cOpts(list: string[], gate = false): Omit<CPart, 'a'> | null {
    const [first, ...rest] = list, [k, v] = kv(first ?? '');
    if (!placeOf(k) || gate !== (placeOf(k) === 'gate')) return null;
    const l = rest.find((o) => kv(o)[0] === 'l');
    return { kind: k, label: l ? kv(l)[1] : v, opts: rest.filter((o) => o !== l) };
  }
  /** A circuit's body as statements: the ones of components, wires, ground and gates read, the others code. */
  function cParse(body: string): { stmts: CStmt[]; tail: string } {
    const stmts: CStmt[] = [];
    let depth = 0, from = 0;
    for (let i = 0; i < body.length; i++) {
      const c = body[i];
      if (c === '%') { i = body.indexOf('\n', i); if (i < 0) break; continue; }
      if (c === '{') depth++; else if (c === '}') depth--;
      else if (c === ';' && !depth) {
        const raw = body.slice(from, i + 1), lead = /^\s*/.exec(raw)![0], code = raw.slice(lead.length);
        stmts.push({ lead, code, parts: cRead(code) });
        from = i + 1;
      }
    }
    return { stmts, tail: body.slice(from) };
  }
  function cRead(code: string): CPart[] | null {
    let m = /^\\draw\s*\(([^()]*)\)\s*node\s*\[([^\]]*)\]\s*\{\}\s*;$/.exec(code);
    if (m) { const o = cOpts(opts(m[2])); return o && placeOf(o.kind) === 'one' ? [{ ...o, a: cPt(m[1]!) }] : null; }
    m = /^\\node\s*\[([^\]]*)\]\s*(?:\(([\w-]+)\))?\s*at\s*\(([^()]*)\)\s*\{([^{}]*)\}\s*;$/.exec(code);
    if (m) { const o = cOpts(opts(m[1]), true); return o && m[2] ? [{ ...o, label: m[4]!, name: m[2], a: cPt(m[3]!) }] : null; }
    m = /^\\draw\s*\(([^()]*)\)((?:\s*(?:--|to\s*\[[^\]]*\])\s*\([^()]*\))+)\s*;$/.exec(code);
    if (!m) return null;
    const parts: CPart[] = [];
    let a = cPt(m[1]!);
    for (const [, to, o, b] of m[2]!.matchAll(/(--|to\s*\[([^\]]*)\])\s*\(([^()]*)\)/g)) {
      const read = to === '--' ? { kind: 'short', label: '', opts: [] } : cOpts(opts(o));
      if (!read || placeOf(read.kind) !== 'two') return null;
      parts.push({ ...read, a, b: cPt(b!) });
      a = cPt(b!);
    }
    return parts;
  }
  /** One part as circuitikz reads it. */
  function cEmit(p: CPart): string {
    const o = (lead: string[]) => [...lead, ...p.opts].join(', ');
    if (placeOf(p.kind) === 'one') return `\\draw ${cText(p.a)} node[${o([p.kind])}] {};`;
    if (placeOf(p.kind) === 'gate') return `\\node[${o([p.kind])}] (${p.name}) at ${cText(p.a)} {${p.label}};`;
    const plain = p.kind === 'short' && !p.label && !p.opts.length;
    return `\\draw ${cText(p.a)} ${plain ? '--' : `to[${o([p.kind, ...p.label ? [`l=${/[,=]/.test(p.label) ? `{${p.label}}` : p.label}`] : []])}]`} ${cText(p.b!)};`;
  }
  const cBody = (st: { stmts: CStmt[]; tail: string }) => st.stmts.map((s) => !s.dirty ? s.lead + s.code : s.parts!.length ? s.lead + s.parts!.map(cEmit).join(s.lead || '\n  ') : '').join('') + st.tail;
  /** Local paths of the symbols along x (a two-point part, its middle at `c`) or around their point, y down. */
  const SYMBOL: Record<string, (c: number) => string> = {
    R: (c) => `M${c - 0.5} 0l.083 -.2l.167 .4l.167 -.4l.167 .4l.167 -.4l.167 .4l.083 -.2`,
    C: (c) => `M${c - 0.5} 0H${c - 0.08}M${c - 0.08} -.3V.3M${c + 0.08} -.3V.3M${c + 0.08} 0H${c + 0.5}`,
    L: (c) => `M${c - 0.5} 0${'a.125 .125 0 0 1 .25 0'.repeat(4)}`,
    V: (c) => `M${c - 0.5} 0H${c - 0.35}M${c + 0.35} 0H${c + 0.5}M${c + 0.2} -.07v.14M${c + 0.13} 0h.14M${c - 0.27} 0h.14`,
    I: (c) => `M${c - 0.5} 0H${c - 0.35}M${c + 0.35} 0H${c + 0.5}M${c - 0.2} 0H${c + 0.2}M${c + 0.08} -.1L${c + 0.2} 0L${c + 0.08} .1`,
    nos: (c) => `M${c - 0.5} 0H${c - 0.3}L${c + 0.28} -.3M${c + 0.3} 0H${c + 0.5}`,
    D: (c) => `M${c - 0.5} 0H${c - 0.25}M${c - 0.25} -.25L${c + 0.25} 0L${c - 0.25} .25ZM${c + 0.25} -.25V.25M${c + 0.25} 0H${c + 0.5}`,
    short: () => '',
    ground: () => 'M0 0V.3M-.3 .3H.3M-.2 .4H.2M-.1 .5H.1',
    and: () => 'M-.6 -.4H0A.4 .4 0 0 1 0 .4H-.6ZM-.8 -.28H-.6M-.8 .28H-.6M.4 0H.8',
    or: () => 'M-.6 -.4Q-.4 0 -.6 .4Q.2 .4 .5 0Q.2 -.4 -.6 -.4ZM-.8 -.28H-.52M-.8 .28H-.52M.5 0H.8',
    not: () => 'M-.5 -.35L.3 0L-.5 .35ZM-.8 0H-.5M.46 0H.8',
  };
  function circuit(s: Rec, _view: Rec, ctx: ViewCtx) {
    const env = /^(\\begin\{circuitikz\}(?:\s*\[[^\]]*\])?)([^]*?)(\\end\{circuitikz\})$/.exec(s.text ?? '');
    let st = cParse(env ? env[2]! : '\n'), sel: CPart | null = null, was = '', tool = 'select', drag: Rec | null = null;
    const H = self.satexDialogs?.history?.(() => st, (v: typeof st) => { st = v; sel = null; draw(); });
    const parts = () => st.stmts.flatMap((x) => x.parts ?? []);
    const owner = (p: CPart) => st.stmts.find((x) => x.parts?.includes(p))!;
    const touch = (p: CPart) => { owner(p).dirty = true; };
    const where = (p: CPt): number[] => {
      if (typeof p !== 'string') return p;
      const [name, anchor = 'center'] = p.split('.'), g = parts().find((q) => q.name === name);
      const off = g && PORTS[g.kind.split(' ')[0]!]?.[anchor];
      return g ? [(g.a as number[])[0]! + (off?.[0] ?? 0), (g.a as number[])[1]! + (off?.[1] ?? 0)] : [0, 0];
    };
    const root = el('div', 'tv-draw tv-circuit'), bar = el('div', 'tv-tools'), modes = el('div', 'tv-tabs tv-modes');
    for (const [key, label] of [['select', 'Move'], ...PARTS] as string[][]) {
      const b = btn('tv-tab', esc(label));
      b.dataset.tool = key!;
      b.title = key === 'select' ? 'Select and move parts, drag an end' : placeOf(key!) === 'two' ? `${label}: drag from one grid point to another` : `${label}: click a grid point`;
      b.onclick = () => { tool = key!; draw(); };
      modes.append(b);
    }
    const trash = btn('tv-button tv-danger sd-icon', TRASH);
    trash.title = 'Delete the selected part (Del)';
    trash.ariaLabel = 'Delete the selected part';
    const remove = () => {
      if (!sel) return;
      // wires at a gate's anchors stay where they end: its name is gone
      if (sel.name) for (const q of parts()) for (const e of ['a', 'b'] as const) { const r = q[e]; if (q !== sel && typeof r === 'string' && r.split('.')[0] === sel.name) { q[e] = where(r).map((v) => +v.toFixed(2)); touch(q); } }
      const o = owner(sel); o.parts = o.parts!.filter((q) => q !== sel); o.dirty = true; sel = null; H?.settle(); draw();
    };
    trash.onclick = remove;
    bar.append(modes, ...(H?.controls?.() ?? []), trash);
    const svg = svgEl('svg', { class: 'tv-canvas', role: 'img', 'aria-label': 'circuit', tabindex: '0' }) as SVGSVGElement;
    const side = el('div', 'tv-inspect'), status = el('span', 'tv-muted');
    const at = (e: { clientX: number; clientY: number }) => { const p = svg.createSVGPoint(); p.x = e.clientX; p.y = e.clientY; const q = p.matrixTransform(svg.getScreenCTM()!.inverse()); return [q.x, -q.y]; };
    // the visible area stays put while a part is dragged: grown under the pointer, it ran away with the part
    let area: number[] | null = null;
    /** A pointer's grid point (half a cm), or a gate's anchor near it. */
    const snap = ([x, y]: number[]): CPt => {
      for (const g of parts().filter((q) => q.name)) for (const k of Object.keys(PORTS[g.kind.split(' ')[0]!] ?? {})) { const w = where(`${g.name}.${k}`); if (Math.hypot(w[0]! - x!, w[1]! - y!) < 0.2) return `${g.name}.${k}`; }
      return [Math.round(x! * 2) / 2, Math.round(y! * 2) / 2];
    };
    const fresh = () => { let i = 1; while (parts().some((q) => q.name === `G${i}`)) i++; return `G${i}`; };
    const add = (p: CPart) => { st.stmts.push({ lead: '\n  ', code: '', parts: [p], dirty: true }); sel = p; };
    svg.onpointerdown = (e) => {
      const p = at(e), hit = (e.target as Element).closest?.('[data-i]') as SVGElement | null, end = (e.target as Element).getAttribute?.('data-end');
      svg.setPointerCapture(e.pointerId);
      svg.focus();
      if (tool === 'select') {
        sel = hit ? parts()[+hit.dataset.i!]! : null;
        drag = sel && { p, a: sel.a, b: sel.b, end };
        return draw();
      }
      const place = placeOf(tool), q = snap(p);
      if (place === 'two') { const part: CPart = { kind: tool, a: q, b: q, label: '', opts: [] }; add(part); drag = { fresh: part }; }
      else add({ kind: tool, a: snap(p), label: '', opts: [], ...place === 'gate' ? { name: fresh(), a: [Math.round(p[0]! * 2) / 2, Math.round(p[1]! * 2) / 2] } : {} }), H?.settle();
      draw();
    };
    svg.onpointermove = (e) => {
      if (!drag) return;
      const p = at(e);
      if (drag.fresh) drag.fresh.b = snap(p);
      else if (drag.end) sel![drag.end as 'a'] = snap(p);
      else {
        // the whole part by grid steps; an end on a gate's anchor stays there
        const d = [Math.round((p[0]! - drag.p[0]) * 2) / 2, Math.round((p[1]! - drag.p[1]) * 2) / 2], mv = (q: CPt) => typeof q === 'string' ? q : [q[0]! + d[0]!, q[1]! + d[1]!];
        sel!.a = mv(drag.a);
        if (drag.b) sel!.b = mv(drag.b);
      }
      if (sel) touch(sel);
      draw();
    };
    svg.onpointerup = () => {
      const f = drag?.fresh as CPart | undefined;
      area = null;
      // a click without a drag places no part between two points
      if (f && JSON.stringify(f.a) === JSON.stringify(f.b)) { st.stmts.pop(); sel = null; }
      drag = null;
      H?.settle();
      draw();
    };
    svg.onkeydown = (e) => { if ((e.key === 'Delete' || e.key === 'Backspace') && sel) { e.preventDefault(); remove(); } };
    function draw(fields = true) {
      for (const b of modes.querySelectorAll<HTMLElement>('[data-tool]')) { b.setAttribute('aria-pressed', String(b.dataset.tool === tool)); b.classList.toggle('on', b.dataset.tool === tool); }
      status.textContent = cBody(st) === was ? 'no changes' : 'changes to apply';
      trash.disabled = !sel;
      const pts = parts().flatMap((p) => [where(p.a), ...p.b ? [where(p.b)] : []]);
      const xs = [0, 8, ...pts.map((p) => p[0]!)], ys = [0, 5, ...pts.map((p) => p[1]!)];
      const [x0, x1, y0, y1] = drag && area ? area as [number, number, number, number] : [Math.floor(Math.min(...xs)) - 1, Math.ceil(Math.max(...xs)) + 1, Math.floor(Math.min(...ys)) - 1, Math.ceil(Math.max(...ys)) + 1];
      area = [x0, x1, y0, y1];
      svg.setAttribute('viewBox', `${x0} ${-y1} ${x1 - x0} ${y1 - y0}`);
      let grid = '';
      for (let x = x0; x <= x1; x++) grid += `M${x} ${-y1}V${-y0}`;
      for (let y = y0; y <= y1; y++) grid += `M${x0} ${-y}H${x1}`;
      const out: SVGElement[] = [svgEl('path', { class: 'tv-grid', d: grid })];
      parts().forEach((p, i) => {
        const g = svgEl('g', { class: `tv-edge tv-cpart${p === sel ? ' on' : ''}`, 'data-i': i }), [ax, ay] = where(p.a);
        const local = (d: string, tf: string) => { g.append(svgEl('path', { d, transform: tf }), svgEl('path', { class: 'tv-hit', d, transform: tf, style: 'stroke-width: .3' })); };
        let lx = ax!, ly = ay! + 0.45;
        if (p.b) {
          const [bx, by] = where(p.b), len = Math.hypot(bx! - ax!, by! - ay!), deg = Math.atan2(by! - ay!, bx! - ax!) * 180 / Math.PI, c = len / 2;
          const sym = SYMBOL[p.kind]?.(c) ?? '', tf = `translate(${ax} ${-ay!}) rotate(${-deg})`;
          local(`M0 0H${sym ? c - 0.5 : len}${sym ? `M${c + 0.5} 0H${len}` : ''}${sym}`, tf);
          if (p.kind === 'V' || p.kind === 'I') g.append(svgEl('circle', { cx: c, cy: 0, r: 0.35, transform: tf }));
          [lx, ly] = [(ax! + bx!) / 2 - Math.sin(deg * Math.PI / 180) * 0.45, (ay! + by!) / 2 + Math.cos(deg * Math.PI / 180) * 0.45];
          if (p === sel) for (const end of ['a', 'b']) { const [x, y] = where(p[end as 'a']); g.append(svgEl('circle', { class: 'tv-cend', cx: x!, cy: -y!, r: 0.12, 'data-end': end })); }
        } else {
          local(SYMBOL[p.kind.split(' ')[0]!]!(0), `translate(${ax} ${-ay!})`);
          if (p.kind === 'not port') g.append(svgEl('circle', { cx: ax! + 0.38, cy: -ay!, r: 0.08 }));
          ly = ay! + (p.name ? 0.6 : -0.75);
        }
        const t = svgEl('text', { x: lx, y: -ly });
        t.textContent = plain(p.label).replace(/[_^]/g, '') || (p.name ?? '');
        g.append(t);
        out.push(g);
      });
      svg.replaceChildren(...out);
      // a field being typed in stays: built anew it loses the focus
      if (fields) inspect();
    }
    /** The selected part's fields: its kind among those placed alike, label, gate name, other options. */
    function inspect() {
      if (!sel) { side.replaceChildren(el('div', 'tv-muted', 'Pick a part from the bar and place it on the grid; with Move, click a part to edit it, drag it or its ends.')); return; }
      const p = sel, kinds = PARTS.filter((k) => k[2] === placeOf(p.kind));
      const row = (label: string, input: HTMLElement) => { const r = el('label', 'tv-field', esc(label)); r.append(input); return r; };
      const kind = el('select', 'tv-input', kinds.map(([k, l]) => `<option value="${esc(k)}"${k === p.kind ? ' selected' : ''}>${esc(l)} (${esc(k)})</option>`).join(''));
      const text = (v: string, set: (v: string) => void, hint: string) => { const i = el('input', 'tv-input'); i.value = v; i.placeholder = hint; i.oninput = () => { set(i.value); touch(p); draw(false); }; i.onchange = () => H?.settle(); return i; };
      kind.onchange = () => { p.kind = kind.value; touch(p); H?.settle(); draw(); };
      side.replaceChildren(el('div', 'tv-h', 'Part'), row('kind', kind), row(p.name ? 'text' : 'label', text(p.label, (v) => { p.label = v; }, p.name ? '' : '$R_1$, 10k')),
        ...p.name ? [row('name', text(p.name, (v) => { const was = p.name; p.name = v.replace(/[^\w-]/g, ''); for (const q of parts()) for (const e of ['a', 'b'] as const) { const r = q[e]; if (typeof r === 'string' && r.startsWith(`${was}.`)) { q[e] = p.name + r.slice(was!.length); touch(q); } } }, 'G1'))] : [],
        row('options', text(p.opts.join(', '), (v) => { p.opts = opts(v); }, 'v=$U$, i=$I$, color=red')));
    }
    const writeIt = () => {
      const now = `${env?.[1] ?? '\\begin{circuitikz}'}${cBody(st)}${env?.[3] ?? '\\end{circuitikz}'}${env ? '' : '\n'}`;
      const node = { ...self.satexSnapshot.span(s.range, s.text ?? '', now), package: { name: 'circuitikz', options: '' } };
      return self.satexSnapshot.write(ctx, [node], (m) => { status.textContent = m; });
    };
    const { el: foot } = footer(root, ctx, { status, apply: writeIt, label: env ? 'Apply' : 'Insert circuit', H });
    const panel = el('div', 'tv-draw-side'), main = el('div', 'tv-draw-main'), kept = st.stmts.filter((x) => !x.parts).length;
    panel.append(side);
    if (kept) panel.append(el('div', 'tv-muted', `${kept} statement${kept === 1 ? '' : 's'} the canvas cannot show stay as written.`));
    if (!/\\usepackage(\[[^\]]*\])?\{[^}]*\bcircuitikz\b/.test(s.preamble ?? '')) panel.append(el('div', 'tv-muted', ctx.markdown('Writing adds `\\usepackage{circuitikz}`.')));
    main.append(svg, panel);
    root.append(bar, main, foot);
    was = cBody(st);
    draw();
    return root;
  }
  RENDER.circuit = circuit;

  // trees (forest plugin): the bracket notation `[content, options [child] …]` after the
  // preamble (`for tree={…}, …`); untouched text comes back as it was
  /** Splits `s` at top-level commas, braces kept. */
  function splitTop(s: string) {
    const out: string[] = [];
    let depth = 0, from = 0;
    for (let i = 0; i < s.length; i++) {
      const c = s[i];
      if (c === '\\') i++;
      else if (c === '{') depth++;
      else if (c === '}') depth--;
      else if (c === ',' && depth === 0) { out.push(s.slice(from, i)); from = i + 1; }
    }
    out.push(s.slice(from));
    return out.map((o) => o.trim()).filter(Boolean);
  }
  /** A node's head `content, options` as its parts, the text around them kept. */
  function head(text: string) {
    let depth = 0, comma = -1;
    for (let i = 0; i < text.length && comma < 0; i++) {
      const c = text[i];
      if (c === '\\') i++;
      else if (c === '{') depth++;
      else if (c === '}') depth--;
      else if (c === ',' && depth === 0) comma = i;
    }
    const part = comma < 0 ? text : text.slice(0, comma), rest = comma < 0 ? '' : text.slice(comma + 1);
    const lead = part.match(/^\s*/)![0], content = part.trim(), tail = (comma < 0 ? part : rest).match(/\s*$/)![0];
    return { lead, content, mid: comma < 0 ? '' : part.slice(lead.length + content.length), opts: comma < 0 ? [] : splitTop(rest), optsText: rest.slice(0, rest.length - tail.length), tail, hasOpts: comma >= 0 };
  }
  /** A forest body: `{pre, root, post}`, each node `{place, …head, children, inner}`; null without a tree. */
  function treeParse(body: string): Tree | null {
    let i = 0;
    const skip = () => { // to the next top-level `[` or `]`, over groups, escapes and comments
      let depth = 0;
      for (; i < body.length; i++) {
        const c = body[i];
        if (c === '\\') i++;
        else if (c === '%') { while (i < body.length && body[i] !== '\n') i++; }
        else if (c === '{') depth++;
        else if (c === '}') depth--;
        else if ((c === '[' || c === ']') && depth === 0) return;
      }
    };
    const ws = (from: number): [string, string] => { const m = body.slice(from, i).match(/\s*$/)![0]; return [body.slice(from, i - m.length), m]; };
    skip();
    if (body[i] !== '[') return null;
    const [pre, rootLead] = ws(0);
    const node = (place: string): TNode => {
      i++; // `[`
      let from = i;
      skip();
      const [h, gap] = ws(from);
      const n: TNode = { place, ...head(h), children: [], inner: '' };
      let pending = gap;
      while (body[i] === '[') {
        n.children.push(node(pending));
        from = i;
        skip();
        if (body.slice(from, i).trim()) throw new Error(`text between nodes: ${body.slice(from, i).trim()}`);
        pending = body.slice(from, i);
      }
      if (body[i] !== ']') throw new Error('a node is not closed');
      // head + gap with no children: the gap is the head's own tail
      if (!n.children.length) { n.tail += pending; pending = ''; }
      n.slots = n.children.map((c) => c.place!);
      n.inner = pending;
      i++;
      return n;
    };
    const root = node(rootLead);
    return { pre, root, post: body.slice(i) };
  }
  const braced = (s: string) => /[,[\]]/.test(s.replace(/\{[^{}]*\}/g, '')) ? `{${s}}` : s;
  /** A node's text: an untouched head as it was, an edited one written from its parts. */
  function nodeOut(n: TNode): string {
    const h = n.dirty ? n.lead + braced(n.content) + (n.opts.length ? `${n.hasOpts ? n.mid : ''}, ${n.opts.join(', ')}` : '') + n.tail
      : n.lead + n.content + n.mid + (n.hasOpts ? ',' + n.optsText : '') + n.tail;
    return `${n.place ?? ''}[${h}${n.children.map(nodeOut).join('')}${n.inner}]`;
  }
  const treeEmit = (t: Tree) => t.pre + nodeOut(t.root) + t.post;
  /** The children's `place`s (the white space before a `[`) of a node whose child list changed: the places it was
   * read with, in order (a later one as its last but one has it); a list never read is spaced as the tree is. */
  function settle(t: Tree) {
    const all = (n: TNode): TNode[] => [n, ...n.children.flatMap(all)], lined = all(t.root).some((o) => o !== t.root && o.place?.includes('\n'));
    const walk = (n: TNode, depth: number) => {
      const s = n.slots ?? [], now = n.children.map((c) => c.place);
      if (n.children.some((c) => c.place == null || c.moved) || now.length !== s.length || now.some((p, k) => p !== s[k])) {
        const own = n.inner.includes('\n') || lined ? `\n${'  '.repeat(depth + 2)}` : ' ';
        n.children.forEach((c, k) => { c.place = k < s.length ? s[k]! : s.length > 1 ? s[s.length - 1]! : s[0]?.includes('\n') ? s[0] : own; c.moved = false; });
        n.slots = n.children.map((c) => c.place!);
      }
      n.children.forEach((c) => walk(c, depth + 1));
    };
    walk(t.root, 0);
  }
  const fresh = (content: string): TNode => ({ place: null, lead: '', content, mid: '', opts: [], optsText: '', tail: '', hasOpts: false, children: [], inner: '', dirty: true });
  /** An indented outline (`-`, `*`, `+`, `1.` markers dropped) as nodes. */
  function outlineIn(src: string) {
    const top = { children: [] as TNode[] }, stack: [number, { children: TNode[] }][] = [[-1, top]];
    for (const raw of src.split('\n')) {
      if (!raw.trim()) continue;
      const depth = raw.replace(/\t/g, '    ').match(/^ */)![0].length, text = raw.trim().replace(/^(?:[-*+]|\d+[.)])\s+/, '');
      while (stack.length > 1 && stack[stack.length - 1]![0] >= depth) stack.pop();
      const n = fresh(text);
      stack[stack.length - 1]![1].children.push(n);
      stack.push([depth, n]);
    }
    return top.children;
  }
  const outlineOut = (n: TNode, d = 0): string => [`${'  '.repeat(d)}- ${n.content}`, ...n.children.map((c) => outlineOut(c, d + 1))].join('\n');
  // the store's moves: by path into the tree
  const parentOf = (t: Tree, x: TNode): TNode | undefined => { const go = (n: TNode): TNode | undefined => n.children.includes(x) ? n : n.children.map(go).find(Boolean); return go(t.root); };
  const within = (a: TNode, b: TNode): boolean => a === b || a.children.some((c) => within(c, b));
  const texIssue = (text: string) => self.satexDialogs.texIssue(text.replace(/^\{([^]*)\}$/, '$1'));
  const size = (n: TNode): number => 1 + n.children.reduce((k, c) => k + size(c), 0);
  /** Moves `n` before or after `target` (`where` = 'before' | 'after'), or under it ('child'). */
  function move(t: Tree, n: TNode, target: TNode, where: string) {
    // the root has no siblings: nothing goes before or after it (checked first, so a refused move loses no node)
    const from = parentOf(t, n);
    if (within(n, target) || !from || where !== 'child' && !parentOf(t, target)) return false;
    from.children.splice(from.children.indexOf(n), 1);
    n.moved = true;
    if (where === 'child') target.children.push(n);
    else { const p = parentOf(t, target)!; p.children.splice(p.children.indexOf(target) + +(where === 'after'), 0, n); }
    return true;
  }
  // the dialog's edits, each returning the node to select (null: nothing done)
  const addChild = (n: TNode) => { const c = fresh('new'); n.children.push(c); return c; };
  const addSibling = (t: Tree, n: TNode) => { const p = parentOf(t, n); if (!p) return null; const c = fresh('new'); p.children.splice(p.children.indexOf(n) + 1, 0, c); return c; };
  const remove = (t: Tree, n: TNode) => { const p = parentOf(t, n); if (!p) return null; p.children.splice(p.children.indexOf(n), 1); return p; };
  /** Moves `n` one place among its siblings (`by` -1 before, 1 after). */
  const shift = (t: Tree, n: TNode, by: number) => { const p = parentOf(t, n), k = p ? p.children.indexOf(n) + by : -1, o = p?.children[k]; return o && move(t, n, o, by < 0 ? 'before' : 'after') ? n : null; };
  /** The `for tree={…}` option of the preamble: `[start, end]` of its braces' inside, or null. */
  function forTree(pre: string): [number, number] | null {
    const m = /for\s+tree\s*=\s*\{/.exec(pre);
    if (!m) return null;
    let depth = 1, i = m.index + m[0].length;
    for (; i < pre.length && depth; i++) if (pre[i] === '\\') i++; else if (pre[i] === '{') depth++; else if (pre[i] === '}') depth--;
    return depth ? null : [m.index + m[0].length, i - 1];
  }
  function setForTree(t: Tree, text: string) {
    const at = forTree(t.pre);
    if (at) t.pre = t.pre.slice(0, at[0]) + text + t.pre.slice(at[1]);
    else if (text.trim()) {
      const lead = t.pre.match(/^\s*/)![0], rest = t.pre.slice(lead.length);
      t.pre = rest ? `${lead}for tree={${text}}, ${rest}` : `${t.root.place ?? '\n'}for tree={${text}}`;
    }
  }
  // a node's keys by name: `k=v` items of its options
  const keyOf = (o: string) => o.split('=')[0]!.trim();
  /** Key `k` of node `n`: its value ('' bare), null when not set. */
  const valOf = (n: TNode, k: string) => { const o = n.opts.find((x) => keyOf(x) === k); return o == null ? null : o.includes('=') ? o.slice(o.indexOf('=') + 1).trim() : ''; };
  /** Sets key `k` of node `n` to `v` (null: the key goes). */
  const setKey = (n: TNode, k: string, v: string | null) => { n.opts = [...n.opts.filter((o) => keyOf(o) !== k), ...v == null ? [] : [`${k}=${v}`]]; n.dirty = true; };
  const order = (n: TNode): TNode[] => [n, ...n.children.flatMap(order)];
  /** The label of the edge into `n`, as forest writes it on the child: `edge label={node[midway, side]{text}}`. */
  const EDGE_LABEL = /^\s*node\s*\[([^\]]*)\]\s*\{([^]*)\}\s*$/;
  const edgeLabel = (n: TNode) => { const m = EDGE_LABEL.exec((valOf(n, 'edge label') ?? '').replace(/^\{([^]*)\}$/, '$1')); return m ? { text: m[2]!, side: splitTop(m[1]!).find((k) => k !== 'midway') ?? '' } : null; };
  const setEdgeLabel = (n: TNode, text: string, side: string) => setKey(n, 'edge label', text.trim() ? `{node[${['midway', side].filter(Boolean).join(', ')}]{${text}}}` : null);
  /** Node `n`'s name: its `name` key, else one made from its text, unique in the tree and among `taken` (the run's), written on it. */
  function nameFor(t: Tree, n: TNode, taken: string[] = []) {
    const own = valOf(n, 'name');
    if (own) return own.replace(/^\{(.*)\}$/, '$1');
    const all = [...taken, ...order(t.root).map((x) => valOf(x, 'name') ?? '')], base = n.content.replace(/\\[a-zA-Z]+/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '') || 'node';
    let name = base;
    for (let k = 2; all.includes(name); k++) name = `${base}${k}`;
    setKey(n, 'name', name);
    return name;
  }
  /** The lines drawn after the tree between named nodes (`\draw[->] (a) -- (b);`): each one's place in `post`, options and ends. */
  const LINK = /\\draw\s*(?:\[([^\]]*)\])?\s*\(([^().\s]+)(?:\.[^)]*)?\)\s*(?:--|to\b(?:\s*\[[^\]]*\])?)\s*\(([^().\s]+)(?:\.[^)]*)?\)\s*;/g;
  const linksOf = (t: Tree) => [...t.post.matchAll(LINK)].map((m) => ({ from: m.index!, to: m.index! + m[0].length, opts: m[1] ?? '', a: m[2]!, b: m[3]! }));
  /** A line from node `a` to `b` (TikZ options `opts`) drawn on top of the tree: forest runs the code after the tree in its picture. */
  function link(t: Tree, a: TNode, b: TNode, taken: string[] = [], opts = '->') {
    const x = nameFor(t, a, taken), y = nameFor(t, b, taken), tail = t.post.match(/\s*$/)![0];
    t.post = `${t.post.slice(0, t.post.length - tail.length)}\n  \\draw[${opts}] (${x}) -- (${y});${tail || '\n'}`;
  }
  const unlink = (t: Tree, k: number) => { const l = linksOf(t)[k]; if (l) t.post = t.post.slice(0, l.from).replace(/\n[ \t]*$/, '') + t.post.slice(l.to); };
  /** Adds item `item` to the preamble's key list. */
  const preAdd = (t: Tree, item: string) => { t.pre = !t.pre.trim() ? `${t.root.place ?? '\n'}${item}` : /,\s*$/.test(t.pre) ? `${t.pre} ${item}` : `${t.pre}, ${item}`; };
  /** The braces of `where level=N{…}{…}` in the preamble: start of the item, its first group's inside, the item's end; null without one. */
  function whereLevel(pre: string, lvl: number) {
    const m = new RegExp(`where\\s+level\\s*=\\s*${lvl}\\s*\\{`).exec(pre);
    if (!m) return null;
    const close = (i: number) => { for (let d = 1; i < pre.length; i++) { if (pre[i] === '\\') i++; else if (pre[i] === '{') d++; else if (pre[i] === '}' && !--d) return i; } return -1; };
    const a = m.index + m[0].length, b = close(a), c = b < 0 ? -1 : pre.slice(b + 1).match(/^\s*\{/)?.[0].length ?? -1, e = c < 0 ? b + 1 : close(b + 1 + c) + 1;
    return b < 0 || e <= 0 ? null : { item: m.index, keys: [a, b] as [number, number], end: e };
  }
  /** The nodes on level `lvl` styled with `keys` (`where level=lvl{keys}{}`); empty keys drop the item. */
  function setWhereLevel(t: Tree, lvl: number, keys: string) {
    const w = whereLevel(t.pre, lvl);
    if (w && keys.trim()) t.pre = t.pre.slice(0, w.keys[0]) + keys + t.pre.slice(w.keys[1]);
    else if (w) t.pre = (t.pre.slice(0, w.item).replace(/,\s*$/, '') + t.pre.slice(w.end).replace(/^\s*,\s*/, t.pre.slice(0, w.item).trim() ? ', ' : '')).replace(/^\s*$/, '');
    else if (keys.trim()) preAdd(t, `where level=${lvl}{${keys}}{}`);
  }
  /** The keys of `for tree` as a list, and setting key `key` there on or off. */
  const forTreeKeys = (t: Tree) => { const f = forTree(t.pre); return f ? splitTop(t.pre.slice(...f)) : []; };
  const forTreeToggle = (t: Tree, key: string, on: boolean) => setForTree(t, [...forTreeKeys(t).filter((k) => k !== key), ...on ? [key] : []].join(', '));
  /** Where an edge meets a node box of half width `w` and half height `h` at anchor `a` (forest's default: `dflt`), as an offset. */
  const treeAnchor = (a: string | null, w: number, h: number, dflt: string) => { const s = a || dflt; return [/east/.test(s) ? w : /west/.test(s) ? -w : 0, /north/.test(s) ? -h : /south/.test(s) ? h : 0]; };
  // a feature model's roles in pairs, each set by a style the run found by its name (forest plugin `features`): what a
  // node is, how its edge binds it, how its children group; '' is the pair's unstyled default (concrete, none, and)
  const FEATURE_PAIRS: Record<string, string[]> = { kind: ['abstract', 'concrete'], edge: ['mandatory', 'optional'], group: ['or', 'alternative'] };
  const MARKS: Record<string, string> = { abstract: 'A', concrete: 'C', mandatory: '●', optional: '○', or: '∨', alternative: '⊕' };
  /** A role's mark on a toggle; the unstyled default's: C, –, and – for no group. */
  const featureMark = (pair: string, role: string) => MARKS[role] ?? { kind: 'C', edge: '–', group: '–' }[pair] ?? '';
  /** The role of pair `pair` node `n` has: the role whose style (`feats[role]`) is among its options, else ''. */
  const featureOf = (n: TNode, feats: Rec, pair: string) => FEATURE_PAIRS[pair]!.find((r) => feats[r] && n.opts.some((o) => o.trim() === feats[r])) ?? '';
  /** Gives node `n` role `role` of pair `pair` ('' none): the pair's other styles go. */
  function setFeature(n: TNode, feats: Rec, pair: string, role: string) {
    const keys = FEATURE_PAIRS[pair]!.map((r) => feats[r]).filter(Boolean);
    n.opts = [...n.opts.filter((o) => !keys.includes(o.trim())), ...role && feats[role] ? [feats[role]] : []];
    n.dirty = true;
  }
  /** A toggle's next role: abstract ↔ concrete, mandatory ↔ optional (a role without a style is ''), and → or → alternative. */
  function nextFeature(n: TNode, feats: Rec, pair: string) {
    const have = FEATURE_PAIRS[pair]!.filter((r) => feats[r]), states = pair === 'group' || have.length < 2 ? ['', ...have] : have, now = featureOf(n, feats, pair);
    return states[(states.indexOf(now) + 1) % states.length]!;
  }
  /** The toggles node `n` (child of `parent`) offers with the run's feature styles: [pair, its role now, the next]. */
  const featureToggles = (n: TNode, parent: TNode | undefined, feats: Rec | null | undefined) => !feats ? [] : (['kind', 'edge', 'group'] as const)
    .filter((p) => FEATURE_PAIRS[p]!.some((r) => feats[r]) && (p !== 'edge' || parent) && (p !== 'group' || n.children.length > 1))
    .map((p) => ({ pair: p, now: featureOf(n, feats, p), next: nextFeature(n, feats, p) }));
  /** The run's feature styles when tree `t` uses one of them (a node's option or a `for tree` key) or a preset, else
   * null: a syntax tree beside a feature model in one document gets no toggles, a fresh feature model gets them at once. */
  const featuresIn = (t: Tree, feats: Rec | null | undefined) => {
    const used = new Set(Object.values(feats ?? {}));
    return used.size && (presetOf(t) || order(t.root).some((n) => n.opts.some((o) => used.has(o.trim()))) || forTreeKeys(t).some((k) => used.has(k))) ? feats! : null;
  };
  const featureName = (pair: string, role: string) => role || (pair === 'kind' ? 'concrete' : pair === 'group' ? 'no group' : 'unmarked');
  // presets of the tree dialog: a preset names option sets (each a choice of keys, '' none) and the styles that
  // define the keys; it is on when a tree uses its keys, or started from its template
  // a group's arc between its first and last edge, 3mm below the parent (calc comes with forest)
  const FM_ARC = '($(.parent anchor)!3mm!(!1.child anchor)$) to[bend right=35] ($(.parent anchor)!3mm!(!l.child anchor)$)';
  const PRESETS: Rec = {
    'feature model': {
      every: 'fm feature',
      // per node: its edge's decoration, abstract or concrete; per group (a node's children): and, alternative, or
      node: { kind: ['', 'fm mandatory', 'fm optional'], abstract: ['', 'fm abstract'] },
      group: { group: ['', 'fm alternative', 'fm or'] },
      labels: { '': 'none', 'fm mandatory': 'mandatory ●', 'fm optional': 'optional ○', 'fm abstract': 'abstract', 'fm alternative': 'alternative (xor) ⌒', 'fm or': 'or ◠ filled' },
      styles: [
        ['fm feature/.style', '{draw, rounded corners=1pt, font=\\sffamily, inner sep=3pt, parent anchor=south, child anchor=north, l sep=8mm, s sep=4mm}'],
        ['fm abstract/.style', '{font=\\sffamily\\itshape, fill=black!8}'],
        ['fm mandatory/.style', '{edge label={node[pos=1, circle, draw, fill=black, inner sep=1.5pt]{}}}'],
        ['fm optional/.style', '{edge label={node[pos=1, circle, draw, fill=white, inner sep=1.5pt]{}}}'],
        ['fm alternative/.style', `{tikz+={\\draw ${FM_ARC};}}`],
        ['fm or/.style', `{tikz+={\\fill (.parent anchor) -- ${FM_ARC} -- cycle;}}`],
        ['/tikz/fm constraints/.style', '{anchor=north, align=left, font=\\sffamily\\small, inner sep=0pt}'],
      ],
      template: '\n  for tree={fm feature}\n  [Car, fm abstract [Body, fm mandatory] [Engine, fm mandatory, fm alternative [Electric] [Gas]] [Extras, fm optional, fm or [Radio] [Navigation]]]\n  \\node[fm constraints] at ([yshift=-4mm]current bounding box.south) {Navigation requires Electric};\n',
    },
  };
  /** The keys preset `p` sets on single nodes. */
  const presetKeys = (p: string): string[] => Object.values({ ...PRESETS[p].node, ...PRESETS[p].group } as Record<string, string[]>).flat().filter(Boolean);
  /** The preset a tree uses: one whose keys it writes, else null. */
  const presetOf = (t: Tree): string | null => Object.keys(PRESETS).find((p) => forTreeKeys(t).includes(PRESETS[p].every) || order(t.root).some((n) => n.opts.some((o) => presetKeys(p).includes(o.trim())))) ?? null;
  /** A node's choice in option set `set` of preset `p` ('' none). */
  const optOf = (p: string, n: TNode, set: string) => { const all = { ...PRESETS[p].node, ...PRESETS[p].group }[set] as string[]; return all.find((k) => k && n.opts.includes(k)) ?? ''; };
  /** Sets a node's choice in option set `set`: the set's other keys go, the chosen one is added. */
  function setPresetOpt(p: string, n: TNode, set: string, key: string) {
    const all = { ...PRESETS[p].node, ...PRESETS[p].group }[set] as string[];
    n.opts = [...n.opts.filter((o) => !all.includes(o)), ...key ? [key] : []];
    n.dirty = true;
  }
  /** The cross-tree constraints the text after a tree lists (`\node[fm constraints] … {a\\b};`), one per line. */
  const CONSTR = /\n?[ \t]*\\node\s*\[fm constraints\][^{]*\{([^]*?)\};/;
  const constraintsOf = (t: Tree) => (CONSTR.exec(t.post)?.[1] ?? '').split(/\\\\/).map((c) => c.trim()).filter(Boolean);
  function setConstraints(t: Tree, list: string[]) {
    const lines = list.map((c) => c.trim()).filter(Boolean), node = lines.length ? `\n  \\node[fm constraints] at ([yshift=-4mm]current bounding box.south) {${lines.join(' \\\\ ')}};` : '';
    t.post = CONSTR.test(t.post) ? t.post.replace(CONSTR, node) : node + t.post;
  }
  /** Turns preset `p` on, or ('') all off: their keys leave `for tree` and the nodes, the constraints they style go. */
  function setPreset(t: Tree, p: string) {
    const off = Object.keys(PRESETS).filter((x) => x !== p), every = Object.values(PRESETS).map((x: Rec) => x.every), keys = off.flatMap(presetKeys);
    setForTree(t, [...forTreeKeys(t).filter((k) => !every.includes(k.trim())), ...p ? [PRESETS[p].every] : []].join(', '));
    for (const n of order(t.root)) if (n.opts.some((o) => keys.includes(o.trim()))) { n.opts = n.opts.filter((o) => !keys.includes(o.trim())); n.dirty = true; }
    if (!p) setConstraints(t, []);
  }
  /** Leaves side by side, each `width(n)` wide, parents centered over their children, a level per row. */
  function treeLayout(root: TNode, width: (n: TNode) => number = () => 1) {
    const out: { n: TNode; x: number; y: number; g?: SVGElement }[] = [];
    let leaf = 0;
    const walk = (n: TNode, depth: number): { n: TNode; x: number; y: number } => {
      const kids = n.children.map((c) => walk(c, depth + 1));
      const x = kids.length ? (kids[0]!.x + kids[kids.length - 1]!.x) / 2 : (leaf += width(n)) - width(n) / 2;
      const it = { n, x, y: -depth };
      out.push(it);
      return it;
    };
    walk(root, 0);
    return out;
  }
  const forestFns = { splitTop, head, parse: treeParse, emit: treeEmit, settle, fresh, outlineIn, outlineOut, move, forTree, setForTree, layout: treeLayout, PRESETS, presetOf, optOf, setOpt: setPresetOpt, setPreset, addChild, addSibling, remove, shift, constraintsOf, setConstraints, parentOf,
    FEATURE_PAIRS, featureMark, featureOf, featuresIn, setFeature, nextFeature, featureToggles, featureName, valOf, setKey, edgeLabel, setEdgeLabel, nameFor, linksOf, link, unlink, whereLevel, setWhereLevel, forTreeKeys, forTreeToggle };

  function forest(s: Rec, view: Rec, ctx: ViewCtx) {
    const root = el('div', 'tv-draw tv-forest');
    let t0: Tree | null;
    try { t0 = s.wrap ? { pre: '\n  ', root: fresh('root'), post: '\n' } : treeParse(s.body); } catch (e) { t0 = null; root.append(el('div', 'tv-text', esc(`The tree reads as code only: ${(e as Error).message}`))); }
    if (!t0) { if (!root.childElementCount) root.append(el('div', 'tv-text', 'No bracket tree in this environment.')); return root; }
    let t: Tree = t0;
    if (s.wrap) t.root.place = '';
    // what forest computed, in creation order, which is the bracket order
    const ran = () => { const order: TNode[] = []; const pre = (n: TNode) => { order.push(n); n.children.forEach(pre); }; pre(t.root);
      return (s.nodes ?? []).length === order.length && s.nodes.every((r: Rec, k: number) => r.content === order[k]!.content) ? new Map<TNode, Rec>(order.map((n, k): [TNode, Rec] => [n, s.nodes[k]])) : new Map<TNode, Rec>(); };
    let run = ran();
    // the selection: a node, else the edge into `edge`, else line `line` drawn after the tree; `linking`: a line's start, its end picked next
    let sel = t.root, dragging: TNode | null = null, edge: TNode | null = null, line: number | null = null, linking: TNode | null = null, level = 1;
    const unselect = () => { edge = null; line = null; };
    // undo: the shared history of the tree's data; a step back selects the root
    const H = self.satexDialogs.history(() => t, (v: Tree) => { t = v; sel = t.root; unselect(); run = ran(); draw(); });
    const changed = () => H.changed;
    const svg = svgEl('svg', { class: 'tv-canvas', role: 'img', 'aria-label': 'tree' });
    // the selected node's actions float beside it over the canvas
    const stage = el('div', 'tv-forest-stage'), bar = el('div', 'tv-forest-bar');
    bar.setAttribute('role', 'toolbar');
    bar.ariaLabel = 'node actions';
    stage.append(svg, bar);
    // the names the run gave the nodes: a new name never takes one
    const runNames = () => [...run.values()].map((r) => String(r.name ?? ''));
    const form = el('div', 'tv-forest-form');
    const status = el('span', 'tv-muted');
    const touch = () => { H.settle(); draw(); };
    const edited = () => { drawTree(); status.textContent = 'changes to apply'; write.disabled = false; };
    const button = (row: Element, label: string, f: () => void, title?: string) => { const b = btn('tv-button', esc(label)); b.onclick = f; if (title) b.title = title; row.append(b); return b; };
    // a form row: its label in the first column, the control across the rest
    const labelled = (label: string, control: HTMLElement) => { const row = el('label', 'tv-row'); row.append(el('span', 'tv-muted', esc(label)), control); return row; };
    const field = (label: string, value: string, f: (v: string) => void, rules = ['balanced'], area = false) => {
      const input = area ? Object.assign(el('textarea', 'tv-input'), { value, rows: 2, spellcheck: false, ariaLabel: label }) : Object.assign(el('input', 'tv-input'), { value, spellcheck: false, ariaLabel: label });
      // typing is one undo step: held while the field has the focus
      input.onfocus = () => H.hold(true);
      input.onblur = () => H.hold(false);
      input.oninput = () => { f(input.value); edited(); };
      const row = labelled(label, input);
      self.satexDialogs.guard(input, rules);
      return row;
    };
    const choice = (label: string, keys: string[], now: string, f: (k: string) => void, names: Rec = {}) => {
      const box = el('select', 'tv-input');
      box.ariaLabel = label;
      for (const k of keys) box.append(Object.assign(el('option'), { value: k, textContent: names[k] ?? k, selected: k === now }));
      box.onchange = () => { f(box.value); touch(); };
      return labelled(label, box);
    };
    const at = (e: { clientX: number; clientY: number }) => { const p = svg.createSVGPoint(); p.x = e.clientX; p.y = e.clientY; return p.matrixTransform(svg.getScreenCTM()!.inverse()); };
    const depthOf = (x: TNode): number => { const p = parentOf(t, x); return p ? depthOf(p) + 1 : 0; };
    function drawTree() {
      const fm = presetOf(t);
      // the preset's look at once (`fm feature`: sans serif, tight corners), before any node has a kind
      svg.classList.toggle('tv-fm', !!fm);
      const text = (n: TNode) => n.content.replace(/^\{(.*)\}$/, '$1') || (n.children.length ? '∘' : '·');
      const wide = (n: TNode) => Math.max(0.5, 0.17 * text(n).length + 0.3);
      const pos = treeLayout(t.root, (n) => wide(n) + 0.3);
      // positions from the run when it computed every one (forest's x, y in pt; y grows up)
      const known = run.size && [...run.values()].every((r) => r.x != null && r.y != null);
      for (const p of pos) if (known && !changed()) { const r = run.get(p.n)!; p.x = r.x * PT; p.y = r.y * PT; } else p.y *= 1.1;
      const by = new Map(pos.map((p) => [p.n, p]));
      const xs = pos.map((p) => p.x), ys = pos.map((p) => p.y);
      // at least 8 by 4 units, so a small tree keeps its letters small
      const w = Math.max(8, Math.max(...xs) - Math.min(...xs) + 2), h = Math.max(4, Math.max(...ys) - Math.min(...ys) + 1.2);
      const box = [(Math.max(...xs) + Math.min(...xs) - w) / 2, -Math.max(...ys) - 0.6, w, h];
      svg.setAttribute('viewBox', box.join(' '));
      const out: SVGElement[] = [];
      // an edge from the parent's `parent anchor` to the child's `child anchor` (forest: south and north when the tree grows down); a click selects it
      const end = (n: TNode, k: string, dflt: string) => { const q = by.get(n)!, [dx, dy] = treeAnchor(valOf(n, k), wide(n) / 2, 0.2, dflt); return [q.x + dx, -q.y + dy]; };
      for (const p of pos) for (const c of p.n.children) {
        const [x1, y1] = end(p.n, 'parent anchor', 'south'), [x2, y2] = end(c, 'child anchor', 'north'), g = svgEl('g', { class: `tv-edge${edge === c ? ' on' : ''}`, 'data-child': c.content });
        g.append(svgEl('line', { class: 'tv-tree-edge', x1, y1, x2, y2 }), svgEl('line', { class: 'tv-hit', x1, y1, x2, y2, 'stroke-width': 0.22 }));
        const lab = edgeLabel(c);
        if (lab) g.append(Object.assign(svgEl('text', { class: 'tv-edge-label', x: (x1 + x2) / 2 + (lab.side === 'left' ? -0.25 : lab.side === 'right' ? 0.25 : 0), y: (y1 + y2) / 2 }), { textContent: lab.text }));
        g.onpointerdown = (e) => { e.stopPropagation(); unselect(); edge = c; draw(); };
        out.push(g);
      }
      // the lines drawn after the tree between named nodes, dashed, an arrow where they end
      const named = (x: string) => pos.find((p) => (valOf(p.n, 'name') ?? run.get(p.n)?.name) === x);
      linksOf(t).forEach((l, k) => {
        const a = named(l.a), b = named(l.b);
        if (!a || !b) return;
        const g = svgEl('g', { class: `tv-edge tv-tree-link${line === k ? ' on' : ''}` }), d = `M${a.x} ${-a.y} L${b.x} ${-b.y}`;
        g.append(svgEl('path', { d, ...(/>/.test(l.opts) ? { 'marker-end': 'url(#tv-tree-tip)' } : {}) }), svgEl('path', { class: 'tv-hit', d, 'stroke-width': 0.22 }));
        g.onpointerdown = (e) => { e.stopPropagation(); unselect(); line = k; draw(); };
        out.push(g);
      });
      out.unshift(Object.assign(svgEl('defs'), { innerHTML: '<marker id="tv-tree-tip" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M0 0L10 5L0 10z" fill="currentColor"/></marker>' }));
      // a feature model's marks as its styles draw them: a circle where an edge meets the child, an arc under a group
      if (fm) for (const p of pos) {
        const kind = optOf(fm, p.n, 'kind'), group = optOf(fm, p.n, 'group'), kids = p.n.children.map((c) => by.get(c)!);
        if (kind) out.push(svgEl('circle', { class: `tv-fm-dot${kind === 'fm optional' ? ' open' : ''}`, cx: p.x, cy: -p.y - 0.2, r: 0.09 }));
        if (group && kids.length > 1) {
          const ang = (q: { x: number; y: number }) => Math.atan2(-q.y - 0.2 - (-p.y + 0.2), q.x - p.x), r = 0.35, a = ang(kids[0]!), b = ang(kids[kids.length - 1]!);
          const pa = [p.x + r * Math.cos(a), -p.y + 0.2 + r * Math.sin(a)], pb = [p.x + r * Math.cos(b), -p.y + 0.2 + r * Math.sin(b)];
          const arc = `M${pa.join(' ')} A${r} ${r} 0 0 0 ${pb.join(' ')}`;
          out.push(svgEl('path', { class: `tv-fm-arc${group === 'fm or' ? ' fill' : ''}`, d: group === 'fm or' ? `M${p.x} ${-p.y + 0.2} L${pa.join(' ')} ${arc.slice(arc.indexOf('A'))} Z` : arc }));
        }
      }
      for (const p of pos) {
        const label = text(p.n), w = wide(p.n);
        const g = svgEl('g', { class: `tv-node${sel === p.n ? ' on' : ''}${p.n.dirty ? ' dirty' : ''}${fm && optOf(fm, p.n, 'abstract') ? ' abstract' : ''}`, 'data-content': p.n.content });
        g.append(svgEl('rect', { x: p.x - w / 2, y: -p.y - 0.2, width: w, height: 0.4, rx: fm ? 0.035 : 0.08 }), Object.assign(svgEl('text', { x: p.x, y: -p.y }), { textContent: label }));
        const name = run.get(p.n)?.name;
        if (name) g.append(Object.assign(svgEl('title'), { textContent: `name: ${name}` }));
        g.onpointerdown = (e) => {
          e.stopPropagation();
          // a line being drawn ends at the node pressed
          if (linking) { const a = linking; linking = null; if (a !== p.n) { link(t, a, p.n, runNames()); line = linksOf(t).length - 1; edge = null; touch(); } else draw(); return; }
          sel = p.n; unselect(); dragging = p.n; try { svg.setPointerCapture(e.pointerId); } catch { /* synthetic */ } draw();
        };
        g.dataset.x = String(p.x); g.dataset.w = String(w);
        out.push(g);
        p.g = g;
      }
      // a drop: on a node's left or right third a sibling before or after it, in the middle its last child
      svg.onpointerup = (e) => {
        const n = dragging; dragging = null;
        if (!n) return;
        const q = at(e), hit = pos.find((p) => Math.abs(q.x - p.x) < +p.g!.dataset.w! / 2 && Math.abs(-q.y - p.y) < 0.3);
        if (!hit || hit.n === n) return;
        const third = (q.x - hit.x) / +hit.g!.dataset.w!;
        const where = hit.n === t.root ? 'child' : third < -1 / 6 ? 'before' : third > 1 / 6 ? 'after' : 'child';
        if (move(t, n, hit.n, where)) touch();
      };
      svg.replaceChildren(...out);
    }
    /** The selected node's toolbar over the canvas: above, below, right or left of it, the first place that covers no other
     * node; none while an edge or line is selected. */
    function placeBar() {
      const g = svg.querySelector('.tv-node.on');
      bar.hidden = !g || edge != null || line != null;
      if (bar.hidden || !stage.isConnected) return;
      const r = g!.getBoundingClientRect(), box = stage.getBoundingClientRect(), w = bar.offsetWidth, h = bar.offsetHeight;
      const others = [...svg.querySelectorAll('.tv-node:not(.on)')].map((o) => o.getBoundingClientRect());
      const x = Math.max(box.left, Math.min(r.left + r.width / 2 - w / 2, box.right - w)), y = r.top + r.height / 2 - h / 2;
      const places = [[x, r.top - h - 4], [x, r.bottom + 4], [r.right + 4, y], [r.left - w - 4, y]].filter(([a, b]) => a! >= box.left && a! + w <= box.right && b! >= box.top && b! + h <= box.bottom);
      const covered = ([a, b]: number[]) => others.filter((o) => o.left < a! + w && o.right > a! && o.top < b! + h && o.bottom > b!).length;
      const [a, b] = places.sort((p, q) => covered(p) - covered(q))[0] ?? [x, r.bottom + 4];
      bar.style.left = `${a! - box.left}px`;
      bar.style.top = `${b! - box.top}px`;
    }
    function draw() {
      drawTree();
      const n = sel, parent = parentOf(t, n), fm = presetOf(t);
      // the toolbar: the tree around the selected node, one undo step each
      const act = (f: () => TNode | null) => () => { const to = f(); if (to) { sel = to; touch(); } };
      const tool = (label: string, title: string, f: () => void, off = false) => { const b = btn('tv-tool', esc(label)); b.title = title; b.ariaLabel = title; b.disabled = off; b.onclick = f; bar.append(b); };
      bar.replaceChildren();
      tool('+↓', 'Add child', act(() => addChild(n)));
      if (parent) {
        const k = parent.children.indexOf(n);
        tool('+→', 'Add sibling', act(() => addSibling(t, n)));
        tool('←', 'Move before its left sibling', act(() => shift(t, n, -1)), k === 0);
        tool('→', 'Move after its right sibling', act(() => shift(t, n, 1)), k === parent.children.length - 1);
      }
      // a feature model's toggles, from the styles the run found (forest plugin `features`)
      const feats = featuresIn(t, s.features);
      for (const f of featureToggles(n, parent, feats)) tool(featureMark(f.pair, f.now), `${featureName(f.pair, f.now)}: switch to ${featureName(f.pair, f.next)}`, () => { setFeature(n, feats!, f.pair, f.next); touch(); });
      tool('⤳', 'Draw a line to another node: click it next', () => { linking = n; status.textContent = `click the node the line from ${n.content || 'this node'} goes to`; });
      // a subtree goes as one undoable step; the status says what went
      if (parent) tool('✕', n.children.length ? `Delete this node and the ${size(n) - 1} below it (Ctrl+Z undoes)` : 'Delete this node',
        () => { act(() => remove(t, n))(); const k = size(n) - 1; if (k) status.textContent = `deleted ${n.content || 'a node'} and ${k} below it: Ctrl+Z brings them back`; });
      requestAnimationFrame(placeBar);
      const label = (x: TNode) => x.content.replace(/^\{(.*)\}$/, '$1') || '(empty)';
      const up = edge && parentOf(t, edge), lk = line == null ? null : linksOf(t)[line];
      if (edge && up) {
        // an edge: where it leaves the parent (all its edges) and meets the child, the run's anchors of their shapes; its label
        const c = edge, lab = edgeLabel(c), anchors = (now: string | null) => ['', ...new Set([...s.anchors ?? [], ...now ? [now] : []])];
        form.replaceChildren(el('h4', 'tv-h', esc(`Selected edge ${label(up)} → ${label(c)}`)),
          choice('leaves at', anchors(valOf(up, 'parent anchor')), valOf(up, 'parent anchor') ?? '', (k) => setKey(up, 'parent anchor', k || null), { '': `default (parent anchor of ${label(up)})` }),
          choice('arrives at', anchors(valOf(c, 'child anchor')), valOf(c, 'child anchor') ?? '', (k) => setKey(c, 'child anchor', k || null), { '': 'default (child anchor)' }),
          field('label', lab?.text ?? '', (v: string) => setEdgeLabel(c, v, edgeLabel(c)?.side ?? lab?.side ?? 'left'), ['tex']),
          choice('label side', ['left', 'right', 'above', 'below', 'auto'], lab?.side || 'left', (k) => { const now = edgeLabel(c); if (now) setEdgeLabel(c, now.text, k); }));
      } else if (lk) {
        const k = line!;
        form.replaceChildren(el('h4', 'tv-h', esc(`Selected line ${lk.a} → ${lk.b}`)),
          field('options', lk.opts, (v: string) => { const l = linksOf(t)[k]; if (l) t.post = `${t.post.slice(0, l.from)}\\draw[${v}] (${l.a}) -- (${l.b});${t.post.slice(l.to)}`; }));
        const row = el('div', 'tv-actions');
        button(row, 'Delete line', () => { unlink(t, k); line = null; touch(); });
        form.append(row);
      } else form.replaceChildren(el('h4', 'tv-h', 'Selected node'),
        field('content', n.content, (v: string) => { n.content = v; n.dirty = true; }, ['tex']),
        field('options', n.opts.join(', '), (v: string) => { n.opts = splitTop(v); n.dirty = true; }));
      if (feats && !edge && line == null) for (const f of featureToggles(n, parent, feats)) {
        const roles = f.pair === 'group' || FEATURE_PAIRS[f.pair]!.filter((r) => feats[r]).length < 2 ? ['', ...FEATURE_PAIRS[f.pair]!.filter((r) => feats[r])] : FEATURE_PAIRS[f.pair]!.filter((r) => feats[r]);
        form.append(choice({ kind: 'feature is', edge: 'its edge', group: 'children are' }[f.pair], roles, f.now, (k) => setFeature(n, feats, f.pair, k), Object.fromEntries(roles.map((r) => [r, `${featureName(f.pair, r)} ${featureMark(f.pair, r)}`]))));
      }
      else if (fm && !edge && line == null) {
        const P = PRESETS[fm];
        if (parent) form.append(choice('feature', P.node.kind, optOf(fm, n, 'kind'), (k) => setPresetOpt(fm, n, 'kind', k), P.labels));
        form.append(choice('kind', P.node.abstract, optOf(fm, n, 'abstract'), (k) => setPresetOpt(fm, n, 'abstract', k), { ...P.labels, '': 'concrete' }));
        if (n.children.length > 1) form.append(choice('children', P.group.group, optOf(fm, n, 'group'), (k) => setPresetOpt(fm, n, 'group', k), { ...P.labels, '': 'and (each on its own)' }));
      }
      form.append(el('h4', 'tv-h', 'Every node (for tree)'));
      const ft = forTree(t.pre);
      form.append(field('for tree', ft ? t.pre.slice(...ft) : '', (v: string) => setForTree(t, v)));
      // TikZ's strut key from the run (tikz plugin `strut_key`): every node as high and deep as a line
      if (s.strut) {
        const box = Object.assign(el('input'), { type: 'checkbox', checked: forTreeKeys(t).includes(s.strut), ariaLabel: 'strut every node' });
        box.onchange = () => { forTreeToggle(t, s.strut, box.checked); touch(); };
        form.append(labelled('strut', box));
      }
      // the nodes of one level styled (`where level=N{keys}{}`): the levels forest computed, else the tree's depth
      const levels = [...new Set(order(t.root).map((x) => run.get(x)?.level ?? depthOf(x)))].filter((l) => l >= 0).sort((a, b) => a - b);
      if (!levels.includes(level)) level = levels.at(-1) ?? 0;
      const w = whereLevel(t.pre, level);
      form.append(choice('level', levels.map(String), String(level), (k) => { level = +k; }, Object.fromEntries(levels.map((l) => [String(l), l ? `level ${l}` : 'level 0 (root)']))),
        field(`level ${level} keys`, w ? t.pre.slice(...w.keys) : '', (v: string) => setWhereLevel(t, level, v)));
      // a preset: its keys on every node, its styles written with the tree
      form.append(choice('preset', ['', ...Object.keys(PRESETS)], fm ?? '', (p) => setPreset(t, p), { '': 'none (plain forest)' }));
      const rest = t.pre.trim();
      if (rest && !(ft && rest.replace(/^for\s+tree\s*=\s*\{[\s\S]*\}\s*,?$/, '') === '')) form.append(el('pre', 'tv-kept', esc(rest)));
      if (fm) form.append(el('h4', 'tv-h', 'Cross-tree constraints'), field('one per line', constraintsOf(t).join('\n'), (v: string) => setConstraints(t, v.split('\n')), ['balanced'], true));
      status.textContent = changed() ? 'changes to apply' : 'no changes';
      write.disabled = !changed() && !s.wrap;
    }
    // a new tree starts plain or from a preset's template
    const start = el('div', 'tv-actions');
    if (s.wrap) for (const p of Object.keys(PRESETS)) button(start, `Start a ${p}`, () => { const n = treeParse(PRESETS[p].template); if (!n) return; t = n; t.root.place = ''; sel = t.root; touch(); }, `Replace the tree by a small ${p} to edit`);
    // indented outlines in and out
    const out = el('details', 'tv-mermaid', '<summary>Indented outline</summary>');
    const text = Object.assign(el('textarea', 'tv-input'), { rows: 5, spellcheck: false, placeholder: '- root\n  - child\n    - grandchild\n  - child', ariaLabel: 'outline' });
    const orow = el('div', 'tv-actions');
    button(orow, 'Add under selection', () => { const kids = outlineIn(text.value); if (!kids.length) return; sel.children.push(...kids); touch(); });
    button(orow, 'Replace tree', () => { const kids = outlineIn(text.value); if (!kids.length) return; const r = kids.length === 1 ? kids[0]! : Object.assign(fresh(''), { children: kids }); r.place = t.root.place; r.lead = t.root.lead; t.root = r; sel = r; touch(); });
    button(orow, 'Export', () => { text.value = outlineOut(t.root); text.select(); });
    out.append(text, orow);
    const writeIt = () => {
      // a node whose text breaks the TeX (`50% off`) is shown with its message and the Escape fix, nothing written
      const slip = (n: TNode): TNode | undefined => texIssue(n.content) ? n : n.children.map(slip).find(Boolean);
      const bad = slip(t.root);
      if (bad) { sel = bad; draw(); status.textContent = `not written: ${bad.content}: ${texIssue(bad.content)}`; return form.querySelector('input')?.focus(); }
      settle(t);
      // the server prints the environment's snapshot with its new body, forest loaded when the run lacks it; a
      // preset's styles go before `\begin{document}` once
      const S = self.satexSnapshot, out: SnapNode[] = [{ ...s.node, body: treeEmit(t) }], fm = presetOf(t), doc = ctx.text?.() ?? '';
      const begin = doc.search(/^[ \t]*\\begin\s*\{document\}/m);
      if (fm && begin >= 0 && !doc.includes(`${PRESETS[fm].every}/.style`)) {
        const keys = (PRESETS[fm].styles as [string, string][]).map(([k, v]): [string, string] => [k, v.slice(1, -1)]);
        out.push(S.call('forestset', [S.keys('{', keys)], { line: doc.slice(0, begin).split('\n').length - 1, character: 0 }, { name: 'forest', options: '' }));
      }
      return S.write(ctx, out, (m) => { status.textContent = m; });
    };
    const { el: foot, apply: write } = footer(root, ctx, { status, apply: writeIt, label: s.wrap ? 'Insert tree' : 'Apply', H, tools: true });
    root.append(stage, ...start.childElementCount ? [start] : [], form, out);
    if (s.note) root.append(el('div', 'tv-text', ctx.markdown(s.note)));
    root.append(foot);
    draw();
    return root;
  }
  RENDER.forest = forest;

  // page layout (page plugin): LaTeX's page model in sp as the run computed it, edited as body
  // margins; geometry's keys, typearea's DIV and BCOR, `\newgeometry` around a part, set in the
  // server's snapshots (snapshot.js), which the server prints
  const ONE_IN = 4736286; // 1in in sp (TeXbook p. 57)
  const SP = 65536; // sp per pt
  /** geometry's paper keys: another paper drops them and writes its own. */
  const GEOMETRY: Record<string, string[]> = {
    paper: ['paper', 'papername', 'paperwidth', 'paperheight', 'papersize', 'landscape', 'portrait'],
  };
  /** The page as edited, from the view: body margins in sp (an interval's middle), the lengths the run left open. */
  function pageOf(s: Rec): PageState {
    const st = pageRun(s);
    st.ran = { div: st.div, bcor: st.bcor };
    return st;
  }
  function pageRun(s: Rec): PageState {
    const mid = (k: string) => { const v = s.run?.[k]; return v ? Math.round((v[0] + v[1]) / 2) : 0; };
    const pw = mid('paperwidth'), ph = mid('paperheight'), tw = mid('textwidth'), th = mid('textheight');
    const left = ONE_IN + mid('hoffset') + mid('oddsidemargin'), top = ONE_IN + mid('voffset') + mid('topmargin') + mid('headheight') + mid('headsep');
    // a paper within a point of the run's (geometry's sizes in mm, the class's in pt), the one the source names first
    const fits = (s.papers ?? []).filter((p: Rec) => Math.abs(p.w - pw) < SP && Math.abs(p.h - ph) < SP);
    const written = [s.geometry?.global, s.koma, s.columns?.class].flatMap((n: SnapNode | undefined) => (n && self.satexSnapshot.list(n)) ?? []);
    // else the server's names for the run's size (`paper`, the class's own options first)
    const named = (s.paper ?? []).map((n: string) => fits.find((p: Rec) => p.name === n)).find(Boolean);
    const paper = (fits.find((p: Rec) => written.some((k) => k.key === p.name || k.value === p.name)) ?? named ?? fits[0])?.name ?? '';
    const bcor = s.koma?.bcor ?? s.binding ?? 0;
    return {
      mode: s.koma ? 'koma' : 'geometry', paper, pw, ph, left, right: pw - left - tw, top, bottom: ph - top - th,
      headheight: mid('headheight'), headsep: mid('headsep'), footskip: mid('footskip'), mpwidth: mid('marginparwidth'), mpsep: mid('marginparsep'),
      div: s.koma ? s.koma.div ?? Math.round(3 / (1 - tw / (pw - bcor))) : null, bcor, ran: null,
      scope: 'all', from: s.part?.here ? 'here' : '0', to: 'end', header: headerOf(s.header, s.twoside),
      open: Object.entries(s.run ?? {}).filter(([, v]) => (v as number[])[0] !== (v as number[])[1]).map(([k]) => k),
      columns: s.columns?.two == null ? null : s.columns.two ? 2 : 1, styles: {},
      numbers: Object.fromEntries(numberPoints(s).map((p) => [p.id, p.style])), perChapter: !!s.numbering?.per_chapter,
    };
  }
  /** The text area of the run's page in bp from the page's top left corner (TeX's origin 1in in from both edges):
   * `left` of an odd page, `even` of an even one (\\evensidemargin of a two-sided document), `foot` the footer's
   * baseline (\\footskip below the area). Null when a length it needs is unknown or the run left it open. */
  function textArea(s: Rec): { top: number; bottom: number; left: number; right: number; even: number; foot: number } | null {
    const at = (k: string, need = true) => { const v = s.run?.[k]; return v ? (v[0] === v[1] ? v[0] : NaN) : need ? NaN : 0; };
    const bp = (sp: number) => sp / SP * 72 / 72.27, side = (k: string) => ONE_IN + at('hoffset', false) + at(k);
    const top = ONE_IN + at('voffset', false) + at('topmargin') + at('headheight') + at('headsep'), th = at('textheight'), tw = at('textwidth');
    const left = side('oddsidemargin'), even = s.twoside ? side('evensidemargin') : left;
    const out = { top: bp(top), bottom: bp(top + th), left: bp(left), right: bp(left + tw), even: bp(even), foot: bp(top + th + at('footskip')) };
    return Object.values(out).every(Number.isFinite) ? out : null;
  }
  /** The body's margins `st` sets: typearea's from DIV and BCOR (inner 1, outer 2 stripes; one-sided both alike), else its own. */
  function pageBox(st: PageState, twoside: boolean): PageState {
    // as the run computed it, until DIV or BCOR change
    if (st.mode !== 'koma' || (st.div === st.ran?.div && st.bcor === st.ran?.bcor)) return st;
    const div = st.div!, aw = st.pw - st.bcor, tw = aw * (div - 3) / div, inner = twoside ? aw / div : (aw - tw) / 2;
    return { ...st, left: st.bcor + inner, right: aw - inner - tw, top: st.ph / div, bottom: 2 * st.ph / div };
  }
  /** geometry's keys of each group for `st`, lengths through `len`. */
  function geometryKeys(st: PageState, twoside: boolean, len: (sp: number) => string): Record<string, string[][]> {
    const b = pageBox(st, twoside);
    return {
      paper: st.paper ? [[st.paper, '']] : [['paperwidth', len(st.pw)], ['paperheight', len(st.ph)]],
      // geometry measures the inner margin past `bindingoffset`
      margins: [[twoside ? 'inner' : 'left', len(b.left - st.bcor)], [twoside ? 'outer' : 'right', len(b.right)], ['top', len(b.top)], ['bottom', len(b.bottom)], ...(st.bcor > 1 ? [['bindingoffset', len(st.bcor)]] : [])],
      head: [['headheight', len(st.headheight)], ['headsep', len(st.headsep)], ['footskip', len(st.footskip)]],
      marginpar: [['marginparwidth', len(st.mpwidth)], ['marginparsep', len(st.mpsep)]],
    };
  }
  /** The groups whose lengths differ between two states. */
  const changedGroups = (a: PageState, b: PageState) => Object.entries({ paper: ['paper', 'pw', 'ph'], margins: ['left', 'right', 'top', 'bottom', 'div', 'bcor', 'mode'], head: ['headheight', 'headsep', 'footskip'], marginpar: ['mpwidth', 'mpsep'] })
    .filter(([, ks]) => ks.some((k) => typeof (a as Rec)[k] === 'number' ? Math.abs((a as Rec)[k] - (b as Rec)[k]) > 1 : (a as Rec)[k] !== (b as Rec)[k])).map(([g]) => g);
  /** geometry's keys of `groups` dropped (papers by name too) and set anew in `node`. */
  const regroup = (s: Rec, node: SnapNode, groups: string[], keys: Record<string, string[][]>) => self.satexSnapshot.setKeys(node, groups.flatMap((g) => GEOMETRY[g]!).concat(groups.includes('paper') ? (s.papers ?? []).map((p: Rec) => p.name) : []), groups.flatMap((g) => keys[g]!) as [string, string | null][]);
  // a page side's own keys, the keys that set it with its opposite, and those that set the axis another way
  const AXES = [
    { sides: [['left', 'inner', 'lmargin'], ['right', 'outer', 'rmargin']], both: ['hmargin', 'margin'],
      other: ['textwidth', 'width', 'hscale', 'hmarginratio', 'hcentering', 'includemp', 'includeall'] },
    { sides: [['top', 'tmargin'], ['bottom', 'bmargin']], both: ['vmargin', 'margin'],
      other: ['textheight', 'height', 'vscale', 'lines', 'vmarginratio', 'vcentering'] },
  ];
  // the keys that set both axes by the body: one margin written beside them moves the other axis too
  const BODY = ['scale', 'body', 'total', 'text', 'marginratio', 'ratio', 'centering'];
  /** Sets in geometry's call `node` what `st` changed over `st0` of the margins, the header's lengths and the notes': a
   * side left alone keeps its key and the keys that say how it is measured (`includehead`). A side not written as one
   * (a ratio, a text size) is written with its opposite, as it would move. */
  function setMargins(node: SnapNode, st0: PageState, st: PageState, twoside: boolean, len: (sp: number) => string): SnapNode {
    const S = self.satexSnapshot, l = S.list(node)!, has = (ks: string[]) => l.some((k) => ks.includes(k.key));
    const b0 = pageBox(st0, twoside), b = pageBox(st, twoside), moved = (x: number, y: number) => Math.abs(x - y) > 1;
    const lengths = ([['headheight', 'headheight', 'head'], ['headsep', 'headsep'], ['footskip', 'footskip', 'foot'], ['mpwidth', 'marginparwidth', 'marginpar'], ['mpsep', 'marginparsep']] as const);
    const zeroed = ['nohead', 'nofoot', 'noheadfoot', 'nomarginpar'], changed = lengths.filter(([k]) => moved(st0[k] as number, st[k] as number));
    // `nohead` and its like set several lengths to 0: gone, each of them is written
    const write = changed.length && has(zeroed) ? lengths : changed;
    S.setKeys(node, changed.length ? zeroed : [], write.map(([k, ...names]) => [names.find((n) => has([n])) ?? names[0]!, len(st[k] as number)]));
    const on = (ks: string[], off: string[]) => { const k = l.filter((x) => ks.includes(x.key) || off.includes(x.key)).at(-1); return !!k && ks.includes(k.key) && k.value !== 'false'; };
    const head = on(['includehead', 'includeheadfoot', 'includeall'], ['ignorehead', 'ignoreheadfoot', 'ignoreall']), foot = on(['includefoot', 'includeheadfoot', 'includeall'], ['ignorefoot', 'ignoreheadfoot', 'ignoreall']);
    const bound = moved(st.bcor, st0.bcor) || (st.bcor > 1 && !has(['bindingoffset']));
    // each side as geometry measures it: past the binding, outside a header or footer counted to the body
    const at = (x: PageState, box: PageState) => [[box.left - x.bcor, box.right], [box.top - (head ? x.headheight + x.headsep : 0), box.bottom - (foot ? x.footskip : 0)]];
    const was = at(st0, b0), now = at(st, b), fresh = !node.range || st.mode !== st0.mode, turned = [0, 1].map((i) => fresh || (!i && moved(st.bcor, st0.bcor)) || [0, 1].some((j) => moved(was[i]![j]!, now[i]![j]!)));
    if (!turned.some(Boolean)) return node;
    const body = has(BODY);
    AXES.forEach(({ sides, both, other }, i) => {
      if (!turned[i] && !body) return;
      const alone = !fresh && !body && !has(other), write = sides.map((names, j) => !alone || moved(was[i]![j]!, now[i]![j]!) || !has([...names, ...both]));
      // `includeall` gone, what it says of the header and footer stays
      if (!i && has(['includeall'])) S.setKeys(node, [], [['includeheadfoot', '']]);
      S.setKeys(node, alone ? [] : other, []);
      sides.forEach((names, j) => {
        if (!write[j]) return;
        const own = l.filter((k) => names.includes(k.key)).at(-1), name = own?.key ?? (i ? names[0]! : names[twoside ? 1 : 0]!);
        // a key for both sides after it would win: it goes behind that one
        const last = !!own && l.slice(l.indexOf(own)).some((k) => both.includes(k.key));
        S.setKeys(node, last ? names : names.filter((n) => n !== name), []);
        S.setKeys(node, [], [[name, len(now[i]![j]!)]]);
      });
      if (!alone) S.setKeys(node, i ? ['vmargin'] : ['hmargin'], []);
    });
    S.setKeys(node, [...(body ? BODY : []), ...(st.bcor > 1 ? [] : ['bindingoffset'])], bound && st.bcor > 1 ? [['bindingoffset', len(st.bcor)]] : []);
    return node;
  }
  /** The snapshots that write `st` over the view's `s` as it opened (`st0`): geometry or typearea for the whole document, `\newgeometry` around a part. */
  function pageNodes(s: Rec, st0: PageState, st: PageState, len: (sp: number) => string) {
    const S = self.satexSnapshot, two = !!s.twoside, out: SnapNode[] = [];
    if (st.scope === 'part') {
      const at = (k: string) => k === 'here' ? s.part.here : k === 'end' ? null : s.part.marks[+k]?.at;
      const keys = geometryKeys(st, two, len), from = at(st.from), to = at(st.to);
      out.push(S.call('newgeometry', [S.keys('{', [...keys.margins!, ...keys.head!, ...keys.marginpar!] as [string, string][])], from, s.geometry.package));
      if (to) out.push(S.call('restoregeometry', [], to, s.geometry.package));
    } else {
      let groups = changedGroups(st0, st);
      const keys = geometryKeys(st, two, len);
      // typearea's margins are class options; the rest geometry's keys
      if (st.mode === 'koma' && s.koma && groups.includes('margins')) {
        const k = structuredClone(s.koma);
        if (st.div !== st0.div) S.set(k, 'DIV', String(st.div));
        if (Math.abs(st.bcor - st0.bcor) > 1) S.set(k, 'BCOR', len(st.bcor));
        if (!S.same(k, s.koma)) out.push(k);
        groups = groups.filter((g) => g !== 'margins');
      }
      if (groups.length) {
        const g = regroup(s, structuredClone(s.geometry.global), groups.filter((k) => k === 'paper'), keys);
        out.push(groups.some((k) => k !== 'paper') ? setMargins(g, groups.includes('margins') ? st0 : { ...st0, left: st.left, right: st.right, top: st.top, bottom: st.bottom, div: st.div, bcor: st.bcor, mode: st.mode }, st, two, len) : g);
      }
    }
    // columns are class options: in the class's snapshot, typearea's when that is it
    if (st.columns && st.columns !== st0.columns && s.columns?.class) {
      const c = out.find((n) => S.same(n.range, s.columns.class.range)) ?? structuredClone(s.columns.class);
      const two = st.columns === 2, had = S.list(c)!.some((k) => k.key === 'twocolumn');
      S.setKeys(c, ['onecolumn', 'twocolumn'], two ? [['twocolumn', '']] : had ? [] : [['onecolumn', '']]);
      if (!out.includes(c)) out.push(c);
    }
    return out.concat(headerNodes(s.header, st.header, s.twoside), styleNodes(s, st.styles), numberNodes(s, st0, st));
  }
  // page numbering (page.rs `numbering`): `\pagenumbering` sets a style and restarts at 1, a matter mark sets its own
  const NUMBER_STYLES = [['arabic', '1, 2, 3'], ['roman', 'i, ii, iii'], ['Roman', 'I, II, III'], ['alph', 'a, b, c'], ['Alph', 'A, B, C']];
  /** Where numbering may restart: the document's start, each matter mark (a new call goes after them), each call as written. */
  const numberPoints = (s: Rec): { id: string; label: string; row?: number; at?: unknown; node?: SnapNode; style: string }[] => {
    const n = s.numbering;
    if (!n) return [];
    return [{ id: 'start', label: 'Start of the document', at: n.start, style: '' },
      ...[...n.marks.map((m: Rec, i: number) => ({ id: `m${i}`, row: m.row, label: `After \\${m.name} (line ${m.row})`, at: m.at, style: '' })),
        ...n.calls.map((c: Rec, i: number) => ({ id: `c${i}`, row: c.row as number, label: `\\pagenumbering (line ${c.row})`, node: c.node, style: self.satexSnapshot.text(c.node, '{') ?? '' }))].sort((a, b) => a.row - b.row)];
  };
  /** The point whose numbering is in force at line `line` (1-based, as the run's rows): the last at or before it. */
  const numberInForce = (s: Rec, line: number) => numberPoints(s).filter((q) => (q.row ?? 0) <= line).at(-1)?.id;
  /** The calls that write the numbering `st` sets over `st0`: a style changed in place, a call removed, a new one at its place; the chapter reset in the preamble. */
  function numberNodes(s: Rec, st0: PageState, st: PageState): SnapNode[] {
    const S = self.satexSnapshot, out: SnapNode[] = [];
    for (const p of numberPoints(s)) {
      const v = st.numbers[p.id] ?? '';
      if (v === (st0.numbers[p.id] ?? '')) continue;
      if (p.node) out.push(v ? { ...structuredClone(p.node), args: p.node.args.map((a) => a.open === '{' ? { ...a, text: v } : a) } : S.drop(p.node));
      else if (v) out.push(S.call('pagenumbering', [S.arg('{', v)], p.at));
    }
    if (st.perChapter !== st0.perChapter) {
      if (st.perChapter) out.push({ ...S.call('counterwithin', [S.arg('{', 'page'), S.arg('{', 'chapter')], s.numbering.insert), star: true });
      else if (s.numbering.reset) out.push(S.drop(s.numbering.reset));
    }
    return out;
  }

  // heading styles (crates/editor/src/lsp/plugins/styles.rs): a format text read as fields over its tokens; a
  // change rewrites only its field's tokens, the rest stays as written
  const FIELDS = ['family', 'series', 'shape', 'size', 'color', 'align'];
  /** The tokens of a format: `\color[m]{x}` whole, a command with its spaces, a group, other text; null when it does not split so (`#`, unbalanced). */
  function fmtTokens(t: string): string[] | null {
    const toks = t.match(/\\color\s*(?:\[[^\]]*\])?\s*\{[^{}]*\}|\\[A-Za-z@]+\s*|\\.|\{(?:[^{}]|\{[^{}]*\})*\}|[^\\{}#]+/g) ?? [];
    return toks.join('') === t ? toks : null;
  }
  /** What a token sets: `[field, value]` pairs from the run's switches, sizes and alignments (`h`). */
  function fmtSets(tok: string, h: Rec): [string, string][] {
    const t = tok.trim(), c = /^\\color\s*(\[[^\]]*\])?\s*\{([^{}]*)\}$/.exec(t);
    if (c) return [['color', c[1] ? `${c[1]}{${c[2]}}` : c[2]!.trim()]];
    if (t === '\\normalcolor') return [['color', '']];
    if (t === '\\normalfont') return [['family', 'serif'], ['series', 'normal'], ['shape', 'upright']];
    for (const [f, vals] of Object.entries(h.switches ?? {}) as [string, string[][]][]) for (const [v, cmd] of vals) if (cmd === t) return [[f, v!]];
    if ((h.sizes ?? []).includes(t)) return [['size', t]];
    const a = (h.align ?? []).find((r: string[]) => r.slice(1).includes(t));
    return a ? [['align', a[0]]] : [];
  }
  /** The fields a format sets, the last of each winning. */
  const fmtRead = (t: string, h: Rec): Rec => Object.fromEntries((fmtTokens(t) ?? []).flatMap((k) => fmtSets(k, h)));
  /** The token that sets `field` to `v`. */
  function fmtToken(field: string, v: string, h: Rec): string {
    if (field === 'color') return v ? `\\color${v.startsWith('[') ? v : `{${v}}`}` : '\\normalcolor';
    if (field === 'size') return v;
    if (field === 'align') return h.align.find((r: string[]) => r[0] === v)?.[1] ?? '';
    return (h.switches?.[field] ?? []).find((r: string[]) => r[0] === v)?.[1] ?? '';
  }
  /** Format `t` with fields `ch` set: their single-field tokens dropped, the new ones after the last command before
   * any text; null when `t` is not this dialog's to rewrite or a value has no command in the run. */
  function fmtWrite(t: string, h: Rec, ch: Rec): string | null {
    const toks = fmtTokens(t), add = FIELDS.filter((f) => f in ch).map((f) => fmtToken(f, ch[f], h));
    if (!toks || add.includes('')) return null;
    const kept = toks.filter((k) => { const f = fmtSets(k, h); return !(f.length === 1 && f[0]![0] in ch); });
    // a control word's spaces go before another command
    const tidy = kept.map((k, i) => /^\\[A-Za-z@]+\s+$/.test(k) && (kept[i + 1] ?? '\\').startsWith('\\') ? k.trimEnd() : k);
    const at = tidy.findIndex((k) => /^[^\\{]/.test(k) && k.trim()), cut = at < 0 ? tidy.length : at;
    const head = tidy.slice(0, cut).join('').trimEnd() + add.join(''), tail = tidy.slice(cut).join('').trim();
    // a control word before text needs its space
    return tail ? head + (/\\[A-Za-z@]+$/.test(head) ? ' ' : '') + tail : head;
  }
  /** A call's format: its second `{…}`. */
  const fmtArg = (c: SnapNode) => c.args.filter((a) => a.open === '{')[1];
  /** Whether level `l` is offered: not refused, its call's format readable. */
  const styleable = (l: Rec) => !l.refuse && fmtTokens(l.font ?? '') != null && (!l.call || (fmtArg(l.call) && fmtTokens(fmtArg(l.call)!.text)));
  /** The fields level `l` shows: the run's, KOMA's shared alignment, then the edits `ch`. */
  function styleOf(h: Rec, l: Rec, ch: Rec): Rec {
    const out = { ...fmtRead(l.font ?? '', h), ...ch.levels?.[l.name] };
    if (l.ragged) out.align = ch.ragged?.[l.ragged] ?? fmtRead(h.ragged?.[l.ragged]?.text ?? '', h).align;
    return out;
  }
  /** A call's snapshot with its format (`i`th `{…}`) set to `text`, a new one at `at` when there is none. */
  function withText(c: SnapNode | null, text: string, make: () => SnapNode, i = 1): SnapNode {
    const n = c ? structuredClone(c) : make();
    n.args.filter((a) => a.open === '{')[i]!.text = text;
    return n;
  }
  /** The snapshots that write style edits `ch` (`{levels, ragged, depth, pagecolor}`): each changed field in the level's last call, new calls before `\begin{document}`. */
  function styleNodes(s: Rec, ch: Rec): SnapNode[] {
    const S = self.satexSnapshot, h = s.headings ?? {}, at = h.insert, out: SnapNode[] = [];
    const star = (n: SnapNode) => Object.assign(n, { star: true });
    for (const l of (h.refuse ? [] : h.levels ?? []).filter(styleable)) {
      const run = styleOf(h, l, {}), want = { ...ch.levels?.[l.name] };
      if (l.ragged) delete want.align;
      const diff = Object.fromEntries(Object.entries(want).filter(([f, v]) => FIELDS.includes(f) && run[f] !== v));
      if (!Object.keys(diff).length) continue;
      const text = fmtWrite(l.call ? fmtArg(l.call)!.text : h.scheme === 'koma' ? '' : l.font, h, diff);
      if (text != null) out.push(withText(l.call, text, () => h.scheme === 'koma' ? S.call('addtokomafont', [S.arg('{', l.name), S.arg('{', '')], at)
        : star(S.call('titleformat', [S.arg('{', `\\${l.name}`), S.arg('{', '')], at))));
    }
    for (const [name, v] of Object.entries(ch.ragged ?? {}) as [string, string][]) {
      const r = h.ragged?.[name];
      if (!r || fmtRead(r.text ?? '', h).align === v) continue;
      const was = r.call ? fmtArg(r.call)?.text : '';
      const text = was != null && fmtWrite(was, h, { align: v });
      if (text) out.push(withText(r.call, text, () => star(S.call('renewcommand', [S.arg('{', `\\${name}`), S.arg('{', '')], at))));
    }
    const d = h.secnumdepth;
    if (ch.depth != null && d && ch.depth !== d.value) out.push(withText(d.call, String(ch.depth), () => S.call('setcounter', [S.arg('{', 'secnumdepth'), S.arg('{', '')], at)));
    const p = s.pagecolor, was = p?.call ? S.text(p.call, '{') ?? '' : '';
    if (p && ch.pagecolor != null && ch.pagecolor !== was) {
      if (!ch.pagecolor) { if (p.call) out.push(S.drop(p.call)); } else out.push(withText(p.call, ch.pagecolor, () => S.call('pagecolor', [S.arg('{', '')], at), 0));
    }
    return out;
  }
  /** A named style set: each offered level's fields, the numbering depth and the page color as they show with edits `ch`. */
  function styleSet(s: Rec, ch: Rec): Rec {
    const h = s.headings ?? {}, levels: Rec = {};
    for (const l of (h.refuse ? [] : h.levels ?? []).filter(styleable)) levels[l.name] = styleOf(h, l, ch);
    const p = s.pagecolor;
    return { levels, depth: ch.depth ?? h.secnumdepth?.value ?? null, pagecolor: ch.pagecolor ?? (p?.call ? self.satexSnapshot.text(p.call, '{') : '') };
  }
  /** Whether this document can write `field` = `v`: a command the run defines, a color it defines (or a model's spec). */
  function styleValid(s: Rec, field: string, v: string): boolean {
    const h = s.headings ?? {}, named = (n: string) => (s.pagecolor?.colors ?? []).some((c: Rec) => c.name === n);
    if (field === 'color') return v === '' || v.startsWith('[') || named(v);
    if (field === 'size') return (h.sizes ?? []).includes(v);
    if (field === 'align') return (h.align ?? []).some((r: string[]) => r[0] === v);
    return (h.switches?.[field] ?? []).some((r: string[]) => r[0] === v);
  }
  /** The edits that make the document show style set `set` (saved maybe from another document), and what it cannot
   * take here: levels it lacks, values the run does not define, a page color not defined, a depth past its levels,
   * a second alignment for KOMA's shared `\raggedsection`. */
  function styleEdits(s: Rec, set: Rec): { ch: Rec; skipped: string[] } {
    const h = s.headings ?? {}, ch: Rec = { levels: {}, ragged: {} }, skipped: string[] = [], by: Rec = {};
    const levels = (h.refuse ? [] : h.levels ?? []).filter(styleable) as Rec[];
    for (const [name, f] of Object.entries(set.levels ?? {}) as [string, Rec][]) {
      const l = levels.find((x) => x.name === name);
      if (!l) { skipped.push(name); continue; }
      ch.levels[name] = {};
      for (const [k, v] of Object.entries(f).filter(([k]) => FIELDS.includes(k)) as [string, string][]) {
        if (!styleValid(s, k, v)) { skipped.push(`${name} ${k} ${v}`); continue; }
        if (k !== 'align' || !l.ragged) { ch.levels[name][k] = v; continue; }
        if (!(l.ragged in ch.ragged)) { ch.ragged[l.ragged] = v; by[l.ragged] = name; } else if (ch.ragged[l.ragged] !== v) skipped.push(`${name} align (\\${l.ragged} follows ${by[l.ragged]})`);
      }
    }
    const nums = levels.map((l) => l.level).filter((n) => n != null);
    if (set.depth != null) { if (nums.length && set.depth >= Math.min(...nums) - 1 && set.depth <= Math.max(...nums)) ch.depth = set.depth; else skipped.push(`numbering ${set.depth}`); }
    if (set.pagecolor != null) { if (set.pagecolor === '' || styleValid(s, 'color', set.pagecolor) && !set.pagecolor.startsWith('[')) ch.pagecolor = set.pagecolor; else skipped.push(`page color ${set.pagecolor}`); }
    return { ch, skipped };
  }

  // header and footer: fancyhdr's `\fancyhead[LE,RO]{…}` fields or scrlayer-scrpage's `\ihead{…}`
  const SPOTS: Record<string, string[]> = { fancyhdr: ['L', 'C', 'R'], 'scrlayer-scrpage': ['i', 'c', 'o'] };
  /** A call's snapshot as `{name, opt, args}`: its `[…]` and its `{…}` texts. */
  const callOf = (c: SnapNode) => ({ name: c.name, opt: self.satexSnapshot.text(c, '[') ?? null, args: c.args.filter((a) => a.open === '{').map((a) => a.text) });
  /** The fields the header's calls set, in order: `{package, head: {OL: text}, foot, rules, …}`. */
  /** What the page style in force prints (the server's `styles`), in a sentence: each non-empty field of the header and
   * footer, even pages only when two-sided and other than odd. '' when the run did not know. */
  function styleNow(st: Rec | undefined, twoside: boolean) {
    if (!st?.head || !st?.foot) return '';
    const names: Record<string, string> = { left: 'left', center: 'center', right: 'right' }, out: string[] = [];
    let known = true;
    for (const part of ['head', 'foot']) for (const side of twoside ? ['odd', 'even'] : ['odd']) {
      const f = st[part]?.[side] ?? {};
      if (side === 'even' && ['left', 'center', 'right'].every((k) => f[k] === st[part].odd?.[k])) continue;
      for (const k of ['left', 'center', 'right']) {
        if (f[k] == null) { known = false; continue; }
        if (String(f[k]).trim()) out.push(`${part === 'head' ? 'header' : 'footer'} ${names[k]}${twoside ? ` (${side} pages)` : ''} \`${String(f[k]).trim()}\``);
      }
    }
    if (out.length) return `The page style in force prints: ${out.join(', ')}.`;
    return known ? 'The page style in force prints no header or footer.' : '';
  }
  /** A note for a package an edit would load (`name`) when `\DocumentMetadata` turned tagging on and the
   * installation's status list says it is not compatible; '' otherwise (compatible or not known). */
  const taggedNote = (tagging: Rec | undefined, name: string) => {
    const t = tagging?.status?.[name], say: Record<string, string> = { partial: 'only partly compatible', incompatible: 'not compatible' };
    return tagging?.active && say[t] ? ` For a tagged PDF, ${name} is ${say[t]} with tagging.` : '';
  };
  function headerOf(h: Rec | undefined, twoside: boolean) {
    const m: Rec = { package: h?.package ?? null, head: {}, foot: {}, opt: {}, rules: { head: h?.rules?.head ?? null, foot: h?.rules?.foot ?? null }, ruled: {} };
    for (const c of (h?.calls ?? []).map(callOf) as ReturnType<typeof callOf>[]) {
      if (c.name === 'renewcommand') { const k = c.args[0]?.trim().startsWith('\\head') ? 'head' : 'foot'; m.rules[k] = c.args[1]?.trim() ?? m.rules[k]; m.ruled[k] = true; continue; }
      if (m.package === 'scrlayer-scrpage') { const [spot, part] = [c.name[0], c.name.slice(1)]; m[part][`O${spot}`] = c.args[0] ?? ''; if (c.opt != null) m.opt[`${part}${spot}`] = c.opt; continue; }
      const parts = c.name === 'fancyhead' ? ['head'] : c.name === 'fancyfoot' ? ['foot'] : null;
      for (const sel of (c.opt ?? '').split(',').map((x) => x.trim().toUpperCase())) {
        const pick = (set: string) => { const got = [...set].filter((x) => sel.includes(x)); return got.length ? got : [...set]; };
        for (const part of parts ?? pick('HF').map((x) => (x === 'H' ? 'head' : 'foot'))) for (const side of pick('EO')) for (const spot of pick('LCR')) m[part][side + spot] = c.args[0] ?? '';
      }
    }
    if (!twoside && m.package === 'fancyhdr') for (const part of ['head', 'foot']) for (const k of Object.keys(m[part])) if (k[0] === 'E') delete m[part][k];
    return m;
  }
  /** The calls of fields `m` as `[name, opt, args]`: fancyhdr's selectors grouped by text, scrlayer-scrpage's one call per field. */
  function headerCalls(m: Rec, twoside: boolean, clear: number): [string, string | null, string[]][] {
    const out: [string, string | null, string[]][] = [];
    if (m.package === 'scrlayer-scrpage') {
      for (const part of ['head', 'foot']) for (const spot of SPOTS[m.package]!) {
        const t = m[part][`O${spot}`] ?? '', o = m.opt[`${part}${spot}`];
        if (t || o != null) out.push([`${spot}${part}`, o ?? null, [t]]);
      }
      return out;
    }
    for (const part of ['head', 'foot']) {
      const by = new Map<string, string[]>();
      for (const side of twoside ? ['E', 'O'] : ['O']) for (const spot of SPOTS.fancyhdr!) {
        const t = m[part][side + spot] ?? '';
        if (t) by.set(t, [...(by.get(t) ?? []), twoside ? spot + side : spot]);
      }
      for (const [t, sel] of by) out.push([`fancy${part}`, sel.join(','), [t]]);
    }
    if (out.length || clear) out.unshift(['fancyhf', null, ['']]);
    return out;
  }
  /** The snapshots from header `h` as written to fields `m`: its calls dropped, the new ones where the first stood. */
  function headerNodes(h: Rec | undefined, m: Rec, twoside: boolean) {
    if (!h || !m.package) return [];
    const S = self.satexSnapshot, first = headerOf(h, twoside), rules: [string, string | null, string[]][] = [];
    for (const k of ['head', 'foot']) if (m.rules[k] && (m.ruled[k] || m.rules[k] !== first.rules[k])) rules.push(['renewcommand', null, [`\\${k}rulewidth`, m.rules[k]]]);
    if (JSON.stringify({ ...m, ruled: 0 }) === JSON.stringify({ ...first, ruled: 0 })) return [];
    const calls = h.calls ?? [];
    const at = calls.length ? { line: calls[0].range.start.line, character: 0 } : h.insert;
    const style: [string, string | null, string[]][] = !h.package || h.style ? [['pagestyle', null, [m.package === 'scrlayer-scrpage' ? 'scrheadings' : 'fancy']]] : [];
    const all = [...style, ...headerCalls(m, twoside, calls.length), ...(m.package === 'fancyhdr' ? rules : [])];
    const nodes = all.map(([name, opt, args]) => S.call(name, [...(opt != null ? [S.arg('[', opt)] : []), ...args.map((t) => S.arg('{', t))], at, h.load ?? null));
    return [...calls.map(S.drop), ...nodes];
  }
  /** Typing into footer cell `spot` (0 left, 1 center, 2 right) of page section `s`; `has`: a call of the source sets
   * that cell already. With no header package: fancyhdr (scrlayer-scrpage for a KOMA class) with the plain style's
   * page number kept (fancyhdr's head rule off, KOMA's plain style numbered too); then an empty call for a cell none
   * sets (fancyhdr's own page number where it fills it). `{package, letter, nodes}`, the nodes one snapshot write. */
  function footSetup(s: Rec, spot: number, has: boolean) {
    const S = self.satexSnapshot, h0: Rec = s.header ?? {}, fresh = !h0.package, koma = fresh ? s.family === 'koma' : h0.package === 'scrlayer-scrpage';
    const h: Rec = fresh && koma ? { ...h0, load: { name: 'scrlayer-scrpage' } } : h0, two = !!s.twoside, m = headerOf(h, two);
    if (fresh) {
      m.package = koma ? 'scrlayer-scrpage' : 'fancyhdr';
      if (koma) Object.assign(m.foot, { Oc: '\\pagemark' }), Object.assign(m.opt, { footc: '\\pagemark' });
      else { m.foot.OC = '\\thepage'; if (two) m.foot.EC = '\\thepage'; m.rules.head = '0pt'; }
    }
    const letter = SPOTS[m.package]![spot]!, nodes = fresh ? headerNodes(h, m, two) : [];
    if (fresh && koma) nodes.splice(1, 0, S.call('clearpairofpagestyles', [], h.insert, h.load));
    if (!fresh && h.style && m.package === 'fancyhdr') nodes.push(S.call('pagestyle', [S.arg('{', 'fancy')], h.insert, null));
    if (!has && !(fresh && (m.foot[`O${letter}`] ?? ''))) {
      const calls = h.calls ?? [], end = calls.at(-1)?.range?.end, at = fresh || !end ? h.insert : { line: end.character ? end.line + 1 : end.line, character: 0 };
      const dflt = m.package === 'fancyhdr' && letter === 'C' && !calls.some((c: Rec) => c.name === 'fancyhf') ? '\\thepage' : '';
      nodes.push(m.package === 'fancyhdr' ? S.call('fancyfoot', [S.arg('[', letter), S.arg('{', dflt)], at, h.load ?? null) : S.call(`${letter}foot`, [S.arg('{', '')], at, h.load ?? null));
    }
    return { package: m.package as string, letter, nodes };
  }

  /** What the class family means for the dialog (the page plugin's `family`, from the run). */
  const FAMILY: Record<string, string> = { memoir: 'memoir has its own page commands. Changes are written with geometry, which memoir accepts.' };
  function page(s: Rec, view: Rec, ctx: ViewCtx) {
    const root = el('div', 'tv-page');
    const st0 = pageOf(s), two = !!s.twoside;
    let st: PageState = structuredClone(st0), tab = ctx.focus?.numbers != null && s.numbering ? 'options' : ctx.focus?.part ? 'header' : 'margins', unit = s.unit ?? 'cm';
    // the document's convention where it shows one (pdfedit.ts `convention`), else the run's
    const docConv = lenConv(ctx.text?.() ?? '', true);
    if (docConv && s.units.some((u: Rec) => u.name === docConv.unit)) unit = docConv.unit;
    // a page number clicked: the numbering in force at its row (the last point at or before it) is the one picked
    const inForce = tab === 'options' ? numberInForce(s, ctx.focus!.numbers!) : undefined;
    const per = Object.fromEntries(s.units.map((u: Rec) => [u.name, u.sp]));
    const num = (sp: number, u = unit) => +(sp / per[u]).toFixed(docConv && u === docConv.unit ? Math.max(docConv.dec, 1) : s.decimals ?? 2);
    const len = (sp: number) => `${num(sp)}${unit}`;
    const H = self.satexDialogs?.history?.(() => st, (v: PageState) => { st = v; draw(); });
    const svg = svgEl('svg', { class: 'tv-canvas tv-sheet', role: 'img', 'aria-label': 'the page to scale' });
    const side = el('div', 'tv-page-side'), status = el('span', 'tv-muted');
    const tabs = el('div', 'tv-tabs');
    for (const [k, label] of [['margins', 'Margins'], ['options', 'Page'], ['header', 'Header and footer'], ['headings', 'Headings']]) {
      const b = btn('tv-tab', esc(label)); b.dataset.tab = k;
      b.onclick = () => { tab = k; draw(); };
      tabs.append(b);
    }
    const units = el('select', 'tv-input', s.units.filter((u: Rec) => u.name !== 'sp').map((u: Rec) => `<option${u.name === unit ? ' selected' : ''}>${esc(u.name)}</option>`).join(''));
    units.ariaLabel = 'unit';
    units.onchange = () => { unit = units.value; draw(); };
    const bar = el('div', 'tv-tools');
    bar.append(tabs, units);
    const touch = () => { H?.settle?.(); paint(); };
    // the lengths the run knows by name (`0.5\textwidth`)
    const names = Object.fromEntries(Object.entries(s.run ?? {}).map(([k, v]) => [k, Math.round(((v as number[])[0]! + (v as number[])[1]!) / 2)]));
    const L = self.satexLengths, opt = () => ({ dflt: unit, per, names });
    // what each field was typed as: kept while it still means the field's value, so `1.5in` stays `1.5in`
    const typed: Record<string, string> = {};
    /** A length field: any TeX unit as typed, the dropdown's unit for a bare number and for the run's values; an interval of the run as its range. */
    const field = (label: string, key: PKey, title: string, f?: (sp: number) => void) => {
      const row = el('label', 'tv-field');
      // the text size is derived: paper minus margins
      const now = key === 'tw' ? st.pw - st.left - st.right : key === 'th' ? st.ph - st.top - st.bottom : st[key]!;
      const open = st.open.includes(title) && Math.abs(st[key]! - st0[key]!) <= 1 && s.run[title];
      const kept = typed[key] && Math.abs(L.sp(typed[key]!, opt())! - now) <= 1 ? typed[key] : null;
      const w = L.field({
        value: kept ?? L.show(now, unit, { per, decimals: s.decimals ?? 2 }), label, bare: true,
        ok: (t: string) => t.trim() && L.sp(t, opt()) == null ? L.CANNOT : '',
        onvalue: (t: string) => { const v = L.sp(t, opt()); if (t === '' || v == null) return; typed[key] = t; (f ?? ((sp: number) => { st[key] = sp; }))(v); paint(); },
        oncommit: touch,
      });
      w.input.dataset.key = key;
      if (open) { w.input.placeholder = `${num(s.run[title][0])} … ${num(s.run[title][1])}`; w.input.title = `the run left \\${title} open: ${w.input.placeholder} ${unit}`; }
      row.append(el('span', '', esc(label) + (open ? ' <i title="an interval: the run did not decide it">≈</i>' : '')), w);
      return row;
    };
    /** A tagged PDF (\\DocumentMetadata): what the tagging project says of package `name`, when not compatible (`s.tagging`, the run's status per package). */
    const tagged = (name: string) => taggedNote(s.tagging, name);
    const group = (title: string, ...rows: Node[]) => { const g = el('div', 'tv-form'); g.append(el('h4', 'tv-h', esc(title)), ...rows); return g; };
    function margins() {
      const out: HTMLElement[] = [];
      if (s.koma) {
        const modes = el('div', 'tv-tabs');
        for (const [k, label] of [['koma', 'typearea: DIV and BCOR'], ['geometry', 'geometry: exact margins']]) {
          const b = btn(`tv-tab${st.mode === k ? ' on' : ''}`, esc(label));
          b.onclick = () => { if (k === 'geometry' && st.mode === 'koma') Object.assign(st, pageBox(st, two)); st.mode = k; touch(); draw(); };
          modes.append(b);
        }
        out.push(modes, el('div', 'tv-text', ctx.markdown(st.mode === 'koma'
          ? `The class loads typearea: DIV cuts the page into stripes, the text keeps ${two ? 'one inside and two outside' : 'the rest, split evenly'}, one above and two below; BCOR is the binding's loss. Written as class options.`
          : 'geometry sets each margin itself and overrides what typearea computed.')));
      }
      if (st.mode === 'koma') {
        const div = Object.assign(el('input', 'tv-input'), { type: 'number', min: 4, step: 1, value: String(st.div), ariaLabel: 'DIV' });
        div.oninput = () => { const v = Math.round(Number(div.value)); if (v >= 4) { st.div = v; paint(); } };
        div.onchange = touch;
        const row = el('label', 'tv-field'); row.append(el('span', '', 'DIV'), div);
        // larger DIV: a wider text and narrower margins
        const picks = el('div', 'tv-presets');
        picks.role = 'group'; picks.ariaLabel = 'DIV presets';
        for (const d of [8, 10, 12, 14]) { const b = btn('tv-chip', `DIV ${d}`); b.setAttribute('aria-pressed', String(st.div === d)); b.onclick = () => { st.div = d; touch(); draw(); }; picks.append(b); }
        out.push(group('Type area', picks, row, field('BCOR', 'bcor', 'ta@bcor')));
      } else {
        const paper = el('select', 'tv-input', `<option value="">custom</option>${(s.papers ?? []).map((p: Rec) => `<option value="${esc(p.name)}"${p.name === st.paper ? ' selected' : ''}>${esc(p.name)}${(s.papers.filter((q: Rec) => q !== p && q.w === p.w && q.h === p.h).map((q: Rec) => ` = ${q.name}`).join(''))}</option>`).join('')}`);
        paper.ariaLabel = 'paper';
        paper.onchange = () => { const p = s.papers.find((x: Rec) => x.name === paper.value); st.paper = paper.value; if (p) { const [dw, dh] = [p.w - st.pw, p.h - st.ph]; Object.assign(st, { pw: p.w, ph: p.h, right: st.right + dw, bottom: st.bottom + dh }); } touch(); draw(); };
        const prow = el('label', 'tv-field'); prow.append(el('span', '', 'Paper'), paper);
        const custom = (k: 'pw' | 'ph') => (sp: number) => { st.paper = ''; st[k === 'pw' ? 'right' : 'bottom'] += sp - st[k]; st[k] = sp; };
        // \newgeometry keeps the paper
        if (st.scope !== 'part') out.push(group('Paper', prow, field('Width', 'pw', 'paperwidth', custom('pw')), field('Height', 'ph', 'paperheight', custom('ph'))));
        // quick picks: every margin at one width (in cm), or the text centred across the page
        const preset = (label: string, title: string, f: () => void) => { const b = btn('tv-chip', esc(label)); b.title = title; b.onclick = () => { f(); touch(); draw(); }; return b; };
        const presets = el('div', 'tv-presets');
        presets.role = 'group'; presets.ariaLabel = 'margin presets';
        if (per.cm) for (const c of [2, 2.5, 3]) presets.append(preset(`${c} cm`, `Every margin ${c} cm`, () => { const v = Math.round(c * per.cm); Object.assign(st, { left: v + st.bcor, right: v, top: v, bottom: v }); }));
        presets.append(preset('Centered', two ? 'Inner and outer margin alike' : 'Left and right margin alike', () => { const v = Math.round((st.left - st.bcor + st.right) / 2); st.left = v + st.bcor; st.right = v; }));
        out.push(group('Margins', presets, field(two ? 'Inner' : 'Left', 'left', 'oddsidemargin'), field(two ? 'Outer' : 'Right', 'right', 'textwidth'),
          field('Top', 'top', 'topmargin'), field('Bottom', 'bottom', 'textheight'),
          field('Text width', 'tw', 'textwidth', (sp: number) => { st.right = st.pw - st.left - sp; }), field('Text height', 'th', 'textheight', (sp: number) => { st.bottom = st.ph - st.top - sp; }),
          // the binding takes its share of the inner margin's place: the text narrows
          ...(st.scope === 'part' ? [] : [field('Binding', 'bcor', 'Gm@bindingoffset', (sp: number) => { st.left += sp - st.bcor; st.bcor = sp; })])));
      }
      out.push(group('Header and footer', field('Head height', 'headheight', 'headheight'), field('Head sep', 'headsep', 'headsep'), field('Foot skip', 'footskip', 'footskip')),
        group('Margin notes', field('Width', 'mpwidth', 'marginparwidth'), field('Sep', 'mpsep', 'marginparsep')));
      // the whole document, or from a place to another with \newgeometry … \restoregeometry
      const scope = el('div', 'tv-tabs');
      for (const [k, label] of [['all', 'Whole document'], ['part', 'Part of it']]) {
        const b = btn(`tv-tab${st.scope === k ? ' on' : ''}`, esc(label));
        b.disabled = k === 'part' && !(s.part?.here || s.part?.marks?.length);
        b.onclick = () => { st.scope = k; touch(); draw(); };
        scope.append(b);
      }
      const where = group('Applies to', scope);
      if (st.scope === 'part') {
        const places: string[][] = [...(s.part.here ? [['here', `the cursor (line ${s.part.here.line + 1})`]] : []), ...s.part.marks.map((m: Rec, i: number) => [String(i), `${m.level ?? 'section'} ${m.title} (line ${m.at.line + 1})`])];
        const line = (k: string): number => (k === 'here' ? s.part.here : k === 'end' ? { line: Infinity } : s.part.marks[+k].at).line;
        const pick = (label: string, key: 'from' | 'to', list: string[][]) => {
          const sel = el('select', 'tv-input', list.map(([k, t]) => `<option value="${k}"${k === st[key] ? ' selected' : ''}>${esc(t)}</option>`).join(''));
          sel.ariaLabel = label;
          sel.onchange = () => { st[key] = sel.value; if (line(st.to) <= line(st.from)) st.to = 'end'; touch(); draw(); };
          const row = el('label', 'tv-field'); row.append(el('span', '', esc(label)), sel); return row;
        };
        where.append(pick('From', 'from', places), pick('Up to', 'to', [...places.filter(([k]) => line(k) > line(st.from)), ['end', 'the end of the document']]),
          el('div', 'tv-text', ctx.markdown('Writes `\\newgeometry` there and `\\restoregeometry` before the end. Both start a new page. Places are chosen in the source: which page numbers they get, only typesetting tells.' + (s.geometry.package ? ' Adds `\\usepackage[pass]{geometry}`: the layout elsewhere stays.' : ''))));
      }
      out.unshift(where);
      return out;
    }
    function header() {
      const m = st.header, out: HTMLElement[] = [], loaded = !!st0.header.package;
      // another system sets the page style: nothing here would be right
      if (s.header?.refuse) return [el('div', 'tv-text', ctx.markdown(s.header.refuse))];
      // no package for headers: the fields stand ready, the first text typed loads fancyhdr, the last one cleared drops it
      if (!loaded) out.push(el('div', 'tv-text tv-start', ctx.markdown(`No package for headers is loaded. Type into a field: Apply loads fancyhdr for it.${tagged('fancyhdr')}`)));
      else if (tagged(m.package)) out.push(el('div', 'tv-text', ctx.markdown(tagged(m.package).trim())));
      const now = styleNow(s.styles, two);
      if (now) out.push(el('div', 'tv-text tv-now', ctx.markdown(now)));
      const used = () => ['head', 'foot'].some((part) => Object.values(m[part]).some((v) => String(v ?? '').trim()));
      // the fields' texts the run's page style prints, by part, side and spot (`styles`: head/foot, odd/even, left/center/right)
      const SPOT: Record<string, string> = { L: 'left', C: 'center', R: 'right', i: 'left', c: 'center', o: 'right' };
      const inForce = (part: string, side: string, spot: string) => String(s.styles?.[part]?.[side === 'E' ? 'even' : 'odd']?.[SPOT[spot]!] ?? '').trim();
      // completion: every text the page style in force prints and every text a field holds, as the field's suggestions
      const fieldsList = el('datalist', '') as HTMLDataListElement;
      fieldsList.id = `tv-hf-${Math.random().toString(36).slice(2)}`;
      const texts = new Set<string>();
      for (const part of ['head', 'foot']) for (const side of ['odd', 'even']) for (const k of ['left', 'center', 'right']) { const t = String(s.styles?.[part]?.[side]?.[k] ?? '').trim(); if (t) texts.add(t); }
      for (const part of ['head', 'foot']) for (const v of Object.values(m[part])) if (String(v ?? '').trim()) texts.add(String(v).trim());
      fieldsList.append(...[...texts].map((t) => Object.assign(document.createElement('option'), { value: t })));
      out.push(fieldsList);
      const spots = SPOTS[m.package ?? 'fancyhdr']!, names: Record<string, string> = { L: 'Left', C: 'Center', R: 'Right', i: 'Inner', c: 'Center', o: 'Outer' };
      const sides = (m.package ?? 'fancyhdr') === 'fancyhdr' && two ? [['O', 'odd pages'], ['E', 'even pages']] : [['O', '']];
      for (const part of ['head', 'foot']) for (const [side, on] of sides) {
        const rows = spots.map((spot) => {
          const row = el('label', 'tv-field');
          // what the page style in force prints in this field stands in it, grey, until a text is typed (footer center `\\thepage`)
          const now = inForce(part, side, spot);
          const input = Object.assign(el('input', 'tv-input'), { value: m[part][side + spot] ?? '', placeholder: now, spellcheck: false, ariaLabel: `${part} ${names[spot]} ${on}`.trim() });
          input.setAttribute('list', fieldsList.id);
          // Tab or → on an empty field takes the text in force, to edit from there
          input.onkeydown = (e) => { if (!input.value && now && (e.key === 'Tab' || e.key === 'ArrowRight') && !e.shiftKey) { e.preventDefault(); input.value = now; input.oninput?.(new Event('input')); } };
          input.oninput = () => { m[part][side + spot] = input.value; if (!loaded) m.package = used() ? 'fancyhdr' : null; paint(); };
          input.onchange = touch;
          row.append(el('span', '', names[spot]), input);
          return row;
        });
        out.push(group(`${part === 'head' ? 'Header' : 'Footer'}${on ? `, ${on}` : ''}`, ...rows));
      }
      if (!m.package) return out;
      if (m.package === 'fancyhdr') {
        const rule = (k: string) => {
          const row = el('label', 'tv-field');
          const input = Object.assign(el('input', 'tv-input'), { value: m.rules[k] ?? '', placeholder: 'as the package sets it', spellcheck: false, ariaLabel: `${k} rule width` });
          input.oninput = () => { m.rules[k] = input.value.trim(); paint(); };
          input.onchange = touch;
          row.append(el('span', '', k === 'head' ? 'Header rule' : 'Footer rule'), input);
          return row;
        };
        out.push(group('Rules', rule('head'), rule('foot')));
      } else out.push(el('div', 'tv-text', ctx.markdown('Rules under the header and over the footer: KOMA-Script\'s `headsepline` and `footsepline` options.')));
      return out;
    }
    /** Buttons of which one is on: `opts` as `[value, label]`. */
    const seg = (label: string, opts: string[][], on: unknown, pick: (v: string) => void, off = false) => {
      const row = el('div', 'tv-field'), bs = el('div', 'tv-tabs');
      bs.role = 'group'; bs.ariaLabel = label;
      for (const [v, t] of opts) {
        const b = btn('tv-tab', esc(t!)); b.disabled = off;
        b.setAttribute('aria-pressed', String(v === on)); b.classList.toggle('on', v === on);
        b.onclick = () => { pick(v!); touch(); draw(); };
        bs.append(b);
      }
      row.append(el('span', '', esc(label)), bs);
      return row;
    };
    /** A select of `opts` (`[value, label]`), `none` first when given. */
    const pick = (label: string, opts: string[][], on: unknown, set: (v: string) => void, none?: string) => {
      const row = el('label', 'tv-field');
      const sel = el('select', 'tv-input', (none != null ? [['', none], ...opts] : opts).map(([v, t]) => `<option value="${esc(v!)}"${v === (on ?? '') ? ' selected' : ''}>${esc(t!)}</option>`).join(''));
      sel.ariaLabel = label;
      sel.onchange = () => { set(sel.value); touch(); draw(); };
      row.append(el('span', '', esc(label)), sel);
      return row;
    };
    const colors = (s.pagecolor?.colors ?? []) as Rec[], css = (name: string) => colors.find((c) => c.name === name)?.css;
    const colorOpts = colors.map((c) => [c.name, c.name]);
    /** `opts` with the value as written when they lack it, so a select never shows another. */
    const withNow = (opts: string[][], now: string | undefined) => now && !opts.some(([v]) => v === now) ? [...opts, [now, `${now} (as written)`]] : opts;
    const ch = () => st.styles;
    function options() {
      const out: HTMLElement[] = [];
      const cols = seg('Columns', [['1', 'One'], ['2', 'Two']], String(st.columns ?? ''), (v) => { st.columns = +v; }, !s.columns?.class || st.columns == null);
      out.push(group('Columns', cols, el('div', 'tv-text', ctx.markdown(s.columns?.class ? 'A class option: `twocolumn` or none.' : 'The class is loaded elsewhere: not written here.'))));
      const p = s.pagecolor, now = styleSet(s, ch()).pagecolor;
      if (colors.length) {
        const sw = el('span', 'tv-swatch'); sw.style.background = css(now) ?? 'transparent';
        const row = pick('Color', withNow(colorOpts, now), now, (v) => { ch().pagecolor = v; }, 'none (white paper)');
        row.append(sw);
        out.push(group('Page color', row, el('div', 'tv-text', ctx.markdown('`\\pagecolor` in the preamble: every page. The colors defined there.'))));
      } else {
        const b = btn('tv-button tv-start', 'Load xcolor');
        b.onclick = () => self.satexSnapshot.write(ctx, [self.satexSnapshot.call('usepackage', [self.satexSnapshot.arg('{', 'xcolor')], s.headings?.insert)], (m) => { status.textContent = m; });
        out.push(group('Page color', el('div', 'tv-text', ctx.markdown(`No color package is loaded${p?.defined ? '' : ': `\\pagecolor` is not defined'}. xcolor defines the colors to choose from.`)), b));
      }
      const points = numberPoints(s);
      if (points.length) {
        const rows = points.map((q) => {
          const r = pick(q.label, NUMBER_STYLES, st.numbers[q.id], (v) => { st.numbers[q.id] = v; }, q.node ? 'remove this call' : 'as the class sets');
          if (q.id === inForce) r.classList.add('tv-focus');
          return r;
        });
        const n = s.numbering, chapter = el('label', 'tv-field');
        if (n.chapters) {
          const box = Object.assign(el('input', ''), { type: 'checkbox', checked: st.perChapter, disabled: n.per_chapter && !n.reset, ariaLabel: 'restart with each chapter' });
          box.onchange = () => { st.perChapter = box.checked; touch(); draw(); };
          chapter.append(el('span', '', 'Restart with each chapter'), box);
        }
        out.push(group('Page numbers', ...rows, ...(n.chapters ? [chapter] : []), el('div', 'tv-text', ctx.markdown('Each `\\pagenumbering` sets the style and starts again at 1. `\\frontmatter` and `\\mainmatter` set their own, so a new call goes after them.' +
          (n.chapters ? ` Each chapter restarts at 1 with \`\\counterwithin*{page}{chapter}\`${n.per_chapter && !n.reset ? ': the class does it here, so it stays' : ''}.` : '')))));
      }
      return out;
    }
    // named style sets: kept in this browser, switched by writing their edits
    const KEY = 'satex-style-sets';
    const sets = (): Rec => { try { return JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {}; } catch { return {}; } };
    const keep = (v: Rec) => { try { localStorage.setItem(KEY, JSON.stringify(v)); return true; } catch { return false; } };
    let chosen = '';
    function headings() {
      const h = s.headings ?? {}, out: HTMLElement[] = [];
      if (h.refuse) return [el('div', 'tv-text', ctx.markdown(h.refuse))];
      const all = sets(), names = Object.keys(all).sort();
      const name = Object.assign(el('input', 'tv-input'), { placeholder: 'name', value: chosen, spellcheck: false, ariaLabel: 'style set name' });
      const save = btn('tv-button', 'Save');
      save.onclick = () => { const n = name.value.trim(); if (!n) return name.focus(); chosen = n; status.textContent = keep({ ...sets(), [n]: styleSet(s, ch()) }) ? `saved “${n}”` : 'this browser keeps no data here'; draw(); };
      const forget = btn('tv-button', 'Forget'); forget.disabled = !Object.hasOwn(all, chosen);
      forget.onclick = () => { const v = sets(); delete v[chosen]; keep(v); chosen = ''; draw(); };
      const row = el('div', 'tv-row tv-sets'); row.append(name, save, forget);
      const use = pick('Switch to', names.map((n) => [n, n]), Object.hasOwn(all, chosen) ? chosen : '', (v) => {
        chosen = v;
        if (!Object.hasOwn(all, v)) { st.styles = {}; return; }
        const { ch: next, skipped } = styleEdits(s, all[v]);
        st.styles = next;
        if (skipped.length) setTimeout(() => { status.textContent = `not in this document: ${skipped.join(', ')}`; });
      }, 'as written');
      out.push(group('Style sets', use, row, el('div', 'tv-text', ctx.markdown('A set keeps every level\'s font, the numbering and the page color. Switching fills them in, Apply writes them.'))));
      const label = (n: string) => n[0]!.toUpperCase() + n.slice(1);
      for (const l of h.levels ?? []) {
        if (!styleable(l)) { out.push(group(label(l.name), el('div', 'tv-text', ctx.markdown(l.refuse ?? 'Its call is written by hand: kept as it is.')))); continue; }
        const f = styleOf(h, l, ch()), set = (field: string) => (v: string) => {
          if (field === 'align' && l.ragged) (ch().ragged ??= {})[l.ragged] = v;
          else ((ch().levels ??= {})[l.name] ??= {})[field] = v;
        };
        const rows: HTMLElement[] = Object.entries(h.switches ?? {}).filter(([, v]) => (v as unknown[]).length).map(([k, v]) => seg(label(k), (v as string[][]).map(([x]) => [x!, label(x!)]), f[k], set(k)));
        rows.push(pick('Size', (h.sizes ?? []).map((z: string) => [z, z.slice(1)]), f.size, set('size'), f.size ? undefined : 'as the class sets it'));
        if (colorOpts.length || f.color) rows.push(pick('Color', withNow(colorOpts, f.color), f.color, set('color'), 'text color'));
        rows.push(seg('Align', h.align.map((r: string[]) => [r[0], label(r[0]!)]), f.align, set('align')));
        const shared = l.ragged && (h.levels as Rec[]).filter((m) => m.ragged === l.ragged).length > 1;
        out.push(group(label(l.name), ...rows, ...(shared ? [el('div', 'tv-text', ctx.markdown(`Alignment: \`\\${l.ragged}\`, shared by the levels below.`))] : [])));
      }
      const numbered = (h.levels as Rec[]).filter((l) => l.level != null);
      if (h.secnumdepth?.value != null && numbered.length) {
        const depth = ch().depth ?? h.secnumdepth.value, low = Math.min(...numbered.map((l) => l.level));
        out.push(group('Numbering', pick('Numbered', [[String(low - 1), 'none of these'], ...numbered.map((l) => [String(l.level), `down to ${l.name}`])], String(Math.max(low - 1, Math.min(depth, Math.max(...numbered.map((l) => l.level))))), (v) => { ch().depth = +v; })));
      }
      return out;
    }
    /** The headings as the style edits show them, drawn with the browser's fonts: a sketch, the PDF has the real result. */
    function preview() {
      const h = s.headings ?? {}, box = el('div', 'tv-style-preview');
      box.role = 'figure'; box.ariaLabel = 'preview of the headings';
      box.style.background = css(styleSet(s, ch()).pagecolor) ?? '';
      const depth = ch().depth ?? h.secnumdepth?.value ?? 9, nums: number[] = [];
      for (const l of (h.levels ?? []).filter(styleable) as Rec[]) {
        const f = styleOf(h, l, ch()), i = (h.sizes ?? []).indexOf(f.size), at = (h.levels as Rec[]).indexOf(l);
        nums[at] = 1; nums.length = at + 1;
        const line = el('div', 'tv-style-line', `${l.level != null && l.level <= depth ? `<span>${nums.join('.')}</span> ` : ''}${esc(l.name[0].toUpperCase() + l.name.slice(1))} title`);
        Object.assign(line.style, {
          fontFamily: { serif: 'Georgia, serif', sans: 'system-ui, sans-serif', mono: 'ui-monospace, monospace' }[f.family as string] ?? 'Georgia, serif',
          fontWeight: f.series === 'bold' ? '700' : '400', fontStyle: f.shape === 'italic' || f.shape === 'slanted' ? 'italic' : 'normal',
          fontVariant: f.shape === 'small caps' ? 'small-caps' : 'normal', fontSize: `${i < 0 ? 1.2 : 1.2 ** (i - 4)}em`, color: css(f.color) ?? '',
          textAlign: { left: 'left', center: 'center', right: 'right' }[f.align as string] ?? 'left',
        });
        box.append(line);
      }
      box.append(el('p', 'tv-style-body', 'Body text follows the heading. A sketch in the browser\'s fonts: the PDF shows the result.'));
      return box;
    }
    /** The page (both, two-sided) to scale, in pt, each margin labelled. */
    function sheet() {
      const b = pageBox(st, two), pt = (sp: number) => sp / SP, W = pt(st.pw), Hh = pt(st.ph), gap = W / 12, fs = W / (two ? 20 : 28);
      const tw = st.pw - b.left - b.right, th = st.ph - b.top - b.bottom;
      const out: Element[] = [];
      const label = (x: number, y: number, text: string | number, cls = '') => Object.assign(svgEl('text', { x, y, class: `tv-page-label ${cls}`, style: `font-size:${fs}px` }), { textContent: text });
      const pages = (two ? [[0, true], [W + gap, false]] : [[0, false]]) as [number, boolean][];
      for (const [x0, even] of pages) {
        const left = even ? b.right : b.left, x = x0 + pt(left), y = pt(b.top);
        const rect = (cls: string, rx: number, ry: number, w: number, h: number, title: string) => { const r = svgEl('rect', { class: cls, x: rx, y: ry, width: Math.max(0, w), height: Math.max(0, h) }); r.append(Object.assign(svgEl('title'), { textContent: title })); out.push(r); };
        rect('tv-page-paper', x0, 0, W, Hh, `paper ${len(st.pw)} × ${len(st.ph)}`);
        const tint = css(styleSet(s, st.styles).pagecolor);
        if (tint) Object.assign((out.at(-1) as SVGElement).style, { fill: tint, fillOpacity: '.4' });
        if (st.bcor > 1) rect('tv-page-bind', even ? x0 + W - pt(st.bcor) : x0, 0, pt(st.bcor), Hh, `binding ${len(st.bcor)}`);
        rect('tv-page-head', x, y - pt(st.headsep + st.headheight), pt(tw), pt(st.headheight), `header: \\headheight ${len(st.headheight)}, \\headsep ${len(st.headsep)}`);
        rect('tv-page-body', x, y, pt(tw), pt(th), `text: \\textwidth ${len(tw)}, \\textheight ${len(th)}`);
        const base = y + pt(th + st.footskip), fh = Math.min(pt(st.headheight), pt(st.footskip));
        rect('tv-page-foot', x, base - fh, pt(tw), fh, `footer: \\footskip ${len(st.footskip)} to its baseline`);
        rect('tv-page-mp', even ? x - pt(st.mpsep + st.mpwidth) : x + pt(tw + st.mpsep), y, pt(st.mpwidth), pt(th), `margin notes: \\marginparwidth ${len(st.mpwidth)}, \\marginparsep ${len(st.mpsep)}`);
        // the header's and footer's fields as written, at their places
        const m = st.header, side = two && even && m.package === 'fancyhdr' ? 'E' : 'O';
        (SPOTS[m.package] ?? []).forEach((spot, i) => {
          for (const [part, fy] of [['head', y - pt(st.headsep) - fs * 0.4], ['foot', base - fs * 0.4]] as [string, number][]) {
            const t = (m[part][side + spot] ?? '').replace(/\\(\w+)/g, '$1').slice(0, 24);
            if (t) { const n = label(x + [0, pt(tw) / 2, pt(tw)][i], fy, t, 'tv-page-field'); n.style.textAnchor = ['start', 'middle', 'end'][i]; out.push(n); }
          }
        });
        // the body's edges drag its margins: the page's own side, mirrored on an even page
        const grip = (edge: string, x1: number, y1: number, x2: number, y2: number) => { const g = svgEl('line', { class: `tv-page-grip tv-grip-${x1 === x2 ? 'x' : 'y'}`, x1, y1, x2, y2, 'data-edge': edge, style: `stroke-width:${fs * 0.9}px` }); g.append(Object.assign(svgEl('title'), { textContent: 'drag to set this margin' })); out.push(g); };
        grip(even ? 'right' : 'left', x, y, x, y + pt(th)); grip(even ? 'left' : 'right', x + pt(tw), y, x + pt(tw), y + pt(th));
        grip('top', x, y, x + pt(tw), y); grip('bottom', x, y + pt(th), x + pt(tw), y + pt(th));
        out.push(label(x + pt(tw) / 2, y + pt(th) / 2 - fs * 0.7, `${num(tw)} × ${num(th)} ${unit}`, 'tv-page-big'), label(x + pt(tw) / 2, y + pt(th) / 2 + fs * 0.7, 'text'));
        const mid = y + pt(th) * 0.75;
        out.push(label(x0 + pt(left) / 2, mid, num(left)), label(x + pt(tw) + pt(even ? b.left : b.right) / 2, mid, num(even ? b.left : b.right)),
          label(x + pt(tw) / 2, pt(b.top) / 2 - pt(st.headheight + st.headsep) / 2, num(b.top)), label(x + pt(tw) / 2, Hh - pt(b.bottom) / 2 + fs * 0.6, num(b.bottom)));
      }
      const width = two ? 2 * W + gap : W;
      svg.setAttribute('viewBox', [-fs, -fs, width + 2 * fs, Hh + 2 * fs].join(' '));
      svg.replaceChildren(...out);
    }
    /** Dragging a body edge moves its margin, in steps of a tenth of the unit; typearea's DIV follows the text size. */
    svg.addEventListener('pointerdown', (e) => {
      const edge = (e.target as Element).dataset?.edge as 'left' | 'right' | 'top' | 'bottom' | undefined;
      if (!edge) return;
      e.preventDefault(); svg.setPointerCapture(e.pointerId);
      const at = (ev: { clientX: number; clientY: number }) => { const m = svg.getScreenCTM()!.inverse(); return new DOMPoint(ev.clientX, ev.clientY).matrixTransform(m); };
      const p0 = at(e), b0 = pageBox(st, two), step = per[unit] / 10;
      // a dragged margin grows toward the page's middle; a mirrored even page moves the other way
      const sign = { left: 1, right: -1, top: 1, bottom: -1 }[edge], horiz = edge === 'left' || edge === 'right';
      const even = two && +(e.target as Element).getAttribute('x1')! < pt0(st.pw), dir = horiz && even ? -1 : 1;
      const move = (ev: PointerEvent) => {
        const p = at(ev), d = (horiz ? p.x - p0.x : p.y - p0.y) * SP * sign * dir;
        const v = Math.max(0, Math.round((b0[edge] + d) / step) * step);
        const other = ({ left: 'right', right: 'left', top: 'bottom', bottom: 'top' } as const)[edge], size = horiz ? st.pw : st.ph;
        if (size - v - b0[other] < step) return;
        if (st.mode === 'koma') {
          // typearea: the text's share of the page sets DIV (text = page · (DIV − 3) / DIV)
          const t = size - v - b0[other] - (horiz ? st.bcor : 0), whole = size - (horiz ? st.bcor : 0);
          st.div = Math.max(4, Math.round(3 / (1 - t / whole)));
        } else st[edge] = v;
        paint();
      };
      const up = () => { svg.removeEventListener('pointermove', move); svg.removeEventListener('pointerup', up); svg.removeEventListener('pointercancel', up); touch(); };
      svg.addEventListener('pointermove', move); svg.addEventListener('pointerup', up); svg.addEventListener('pointercancel', up);
    });
    const pt0 = (sp: number) => sp / SP;
    /** The snapshots Apply sends. */
    const nodes = () => pageNodes(s, st0, st, len);
    function paint() {
      st.tw = st.pw - st.left - st.right; st.th = st.ph - st.top - st.bottom;
      sheet();
      const e = nodes().length;
      status.textContent = e ? 'changes to write' : 'no changes';
      write.disabled = !e;
      for (const f of side.querySelectorAll('input[type=number]')) if (f !== document.activeElement && f.dataset.key) f.value = num(st[f.dataset.key as PKey]!);
    }
    function draw() {
      for (const b of tabs.children) b.classList.toggle('on', b.dataset.tab === tab);
      // the panel is drawn anew: the focused control (by its place among the controls) and the scroll stay
      const controls = () => [...side.querySelectorAll('button, select, input')] as HTMLElement[];
      const focused = controls().indexOf(document.activeElement as HTMLElement), top = side.scrollTop;
      side.replaceChildren(...(tab === 'margins' ? margins() : tab === 'options' ? options() : tab === 'headings' ? headings() : header()));
      main.classList.toggle('tv-page-styles', tab === 'headings');
      if (tab === 'headings') main.replaceChildren(preview(), side); else if (main.firstChild !== svg) main.replaceChildren(svg, side);
      side.scrollTop = top;
      if (focused >= 0) controls()[focused]?.focus({ preventScroll: true });
      paint();
    }
    // the server prints the snapshots; its notes (a package loaded) stay in the status
    const print = () => self.satexSnapshot.write(ctx, nodes(), (m) => { status.textContent = m; });
    const { el: foot, apply: write } = footer(root, ctx, { status, apply: print, H, tools: true });
    // what the page shows and what Apply adds, in short sentences
    const notes = el('div', 'tv-text', ctx.markdown([`The page as the last run left it${s.class ? ` (${s.class}${two ? ', two-sided' : ''})` : two ? ' (two-sided)' : ''}.`,
      st0.open.length ? `The run did not decide ${st0.open.map((k) => `\\${k}`).join(', ')}: the drawing uses the middle of each range.` : '',
      FAMILY[s.family] ?? '', s.geometry.global.note && s.family !== 'koma' ? `Margin changes go through geometry, so Apply then ${s.geometry.global.note}.${tagged('geometry')}` : ''].filter(Boolean).join(' ')));
    const main = el('div', 'tv-page-main');
    main.append(svg, side);
    root.append(bar, notes, main, foot);
    draw();
    // the numbering in force: its group in view, its choice focused
    if (inForce) setTimeout(() => { const f = side.querySelector<HTMLElement>('.tv-focus'); f?.scrollIntoView({ block: 'center' }); f?.querySelector('select')?.focus({ preventScroll: true }); }, 0);
    // a header or footer clicked: its field at the click's third (left, center, right; inner, center, outer), else its Load button
    else if (tab === 'header') setTimeout(() => {
      const f = [...side.querySelectorAll<HTMLInputElement>(`input[aria-label^="${ctx.focus!.part}"]`)][ctx.focus!.spot ?? 1] ?? side.querySelector<HTMLElement>('.tv-start');
      f?.scrollIntoView({ block: 'center' }); f?.focus({ preventScroll: true });
    }, 0);
    return root;
  }
  RENDER.page = page;

  const STYLE = `
.tv { --tv-bg: var(--panel, var(--vscode-editor-background, #fff)); --tv-fg: var(--fg, var(--vscode-foreground, #222)); --tv-muted: var(--muted, var(--vscode-descriptionForeground, #666));
  --tv-border: var(--border, var(--vscode-widget-border, #ccc)); --tv-accent: var(--accent, var(--vscode-button-background, #0b3d91)); --tv-accent-fg: var(--accent-fg, var(--vscode-button-foreground, #fff));
  --tv-sunk: var(--sunk, var(--vscode-input-background, #f1f3f6)); color: var(--tv-fg); display: grid; gap: .8rem; font-size: .9rem; }
.tv h3.tv-title { margin: 0; font-size: 1rem; }
.tv-h { margin: .2rem 0 0; font-size: .75rem; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--tv-muted); }
.tv-text p { margin: .2rem 0; } .tv-text { color: var(--tv-muted); font-size: .82rem; }
.tv-table { border-collapse: collapse; } .tv-table td, .tv-table th { padding: .2rem .6rem; border-bottom: 1px solid var(--tv-border); text-align: left; }
.tv-actions { display: flex; flex-wrap: wrap; gap: .4rem; }
.tv-input { font: inherit; font-size: .88rem; padding: .3rem .5rem; border-radius: 6px; border: 1px solid var(--tv-border); background: var(--tv-sunk); color: var(--tv-fg); min-width: 0; }
.tv-input.tv-bad { border-color: var(--error); } .tv-row:has(> .sd-err.on) { flex-wrap: wrap; } .tv-row > .sd-err { flex-basis: 100%; } .tv-field > .sd-err { grid-column: 2; }
.tv-converter { display: grid; gap: .5rem; } .tv-row { display: flex; gap: .4rem; } .tv-row input { flex: 1; font-size: 1.1rem; }
.tv-units { display: grid; grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr)); gap: .4rem; }
.tv-unit { font: inherit; display: flex; flex-direction: column; align-items: flex-start; gap: .1rem; padding: .45rem .6rem; border-radius: 8px; border: 1px solid var(--tv-border); background: var(--tv-sunk); color: var(--tv-fg); cursor: pointer; text-align: left; }
.tv-unit b { font-variant-numeric: tabular-nums; font-weight: 600; } .tv-unit span { font-size: .72rem; color: var(--tv-muted); }
.tv-unit:not(:disabled):hover, .tv-unit:focus-visible { border-color: var(--tv-accent); background: color-mix(in srgb, var(--tv-accent) 10%, var(--tv-sunk)); transform: translateY(-1px); } .tv-unit:disabled { cursor: default; opacity: .85; }
.tv-specs .tv-spec-value { font: inherit; display: block; width: 100%; text-align: left; background: none; border: 0; border-radius: 6px; padding: .1rem .35rem; color: inherit; font-variant-numeric: tabular-nums; }
button.tv-spec-value { cursor: pointer; } button.tv-spec-value:hover, button.tv-spec-value:focus-visible { background: color-mix(in srgb, var(--tv-accent) 12%, transparent); color: var(--tv-accent); outline: none; }
.tv-unit { transition: border-color .12s, background .12s, transform .12s; } .tv-unit.exact b { color: var(--tv-accent); }
@media (prefers-reduced-motion: reduce) { .tv-unit { transition: none; } .tv-unit:hover { transform: none; } }
.tv-options { display: grid; gap: .5rem; } .tv-opts { display: grid; grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr)); gap: .1rem .6rem; max-height: 40vh; overflow: auto; }
.tv-opt { display: flex; align-items: center; gap: .3rem; font-size: .85rem; } .tv-opt.tv-hint code { color: var(--tv-accent); font-weight: 600; } .tv-opt[hidden] { display: none; }
.tv-headline { margin: 0; padding: .45rem .6rem; border-radius: 6px; background: var(--tv-sunk); border: 1px solid var(--tv-border); white-space: pre-wrap; word-break: break-all; font-size: .85rem; user-select: all; }
.tv-samples .tv-button { display: inline-flex; flex-direction: column; align-items: flex-start; gap: .2rem; } .tv-samples .tv-button span { font-size: .78rem; } .tv-sample { height: 1.2rem; width: auto; display: block; }
.tv-choices { display: grid; gap: .5rem; } .tv-list { display: grid; gap: .2rem; max-height: 50vh; overflow: auto; }
.tv-choice { font: inherit; display: flex; flex-wrap: wrap; justify-content: space-between; gap: .1rem 1rem; max-width: 100%; min-width: 0; overflow-wrap: anywhere; padding: .35rem .6rem; border-radius: 6px; border: 1px solid transparent; background: none; color: var(--tv-fg); cursor: pointer; text-align: left; }
.tv-choice:hover, .tv-choice:focus { border-color: var(--tv-accent); background: var(--tv-sunk); } .tv-choice span { color: var(--tv-muted); font-family: ui-monospace, monospace; font-size: .8rem; }
.tv-color { display: grid; grid-template-columns: minmax(10rem, 15rem) minmax(0, 1fr); gap: .9rem; align-items: start; }
.tv-side > * { min-width: 0; max-width: 100%; } .tv-side .tv-tabs { overflow-x: auto; scrollbar-width: thin; } .tv-expr input { min-width: 0; }
.tv-color > .tv-h, .tv-color > .tv-defined, .tv-color > .tv-actions { grid-column: 1 / -1; }
.tv-pick { display: grid; gap: .5rem; }
.tv-square { position: relative; aspect-ratio: 1; border-radius: 8px; cursor: crosshair; touch-action: none; border: 1px solid var(--tv-border); }
.tv-hue { position: relative; height: 14px; border-radius: 7px; cursor: ew-resize; touch-action: none; border: 1px solid var(--tv-border);
  background: linear-gradient(to right, #f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00); }
.tv-dot, .tv-knob { position: absolute; width: 14px; height: 14px; border-radius: 50%; border: 2px solid #fff; box-shadow: 0 0 0 1px #0008, 0 1px 3px #0006; transform: translate(-50%, -50%); pointer-events: none; }
.tv-knob { top: 50%; }
.tv-side { display: grid; gap: .5rem; align-content: start; min-width: 0; }
.tv-swatches { display: flex; height: 2.4rem; border-radius: 8px; overflow: hidden; border: 1px solid var(--tv-border); }
.tv-swatches span { flex: 1; }
.tv-spec { font-family: ui-monospace, monospace; }
.tv-specs { display: grid; gap: .1rem; font-family: ui-monospace, monospace; font-size: .75rem; color: var(--tv-muted); }
.tv-specs b { display: inline-block; min-width: 3.2rem; color: var(--tv-fg); font-weight: 600; }
.tv-expr { display: flex; align-items: center; gap: .4rem; font-size: .8rem; color: var(--tv-muted); } .tv-expr input { flex: 1; font-family: ui-monospace, monospace; } .tv-expr input.tv-share { flex: 0 0 6rem; accent-color: var(--tv-accent, currentColor); } .tv-expr input.tv-share:disabled { opacity: .35; }
.tv-defined { display: grid; gap: .45rem; max-height: 16rem; overflow: auto; }
.tv-band { display: flex; flex-wrap: wrap; gap: .3rem; align-items: center; } .tv-band-name { flex: 0 0 100%; font-size: .72rem; color: var(--tv-muted); } .tv-band-name small { opacity: .7; }
.tv-more { padding-left: .5rem; color: var(--tv-muted); }
.tv-chip i { width: .9rem; height: .9rem; border-radius: 50%; border: 1px solid #8886; }
.tv-md { --md-w: 35%; display: grid; grid-template-columns: var(--md-w) .7rem minmax(0, 1fr); height: min(66vh, 38rem); min-height: 20rem; min-width: 0; }
/* two lists in one view (a manager's kinds and their instances): both fit the dialog */
.tv-records:has(+ .tv-records) .tv-md, .tv-records + .tv-records .tv-md { height: min(34vh, 22rem); min-height: 13rem; }
.tv-md-left, .tv-md-right { display: flex; flex-direction: column; gap: .45rem; min-width: 0; min-height: 0; } .tv-md-right { overflow: auto; }
.tv-md-bar { cursor: col-resize; touch-action: none; position: relative; outline: none; }
.tv-md-bar::before { content: ''; position: absolute; inset: 0 auto 0 50%; width: 1px; background: var(--tv-border); transition: background .12s, width .12s; }
.tv-md-bar:hover::before, .tv-md-bar:focus-visible::before { width: 3px; margin-left: -1px; background: var(--tv-accent); }
.tv-md-head { display: flex; flex-wrap: wrap; gap: .4rem; align-items: center; } .tv-md-head > input { flex: 1 1 8rem; } .tv-md-head > select { width: auto; flex: 0 1 auto; }
.tv-md-dir { font: inherit; border: 1px solid var(--tv-border); border-radius: 6px; background: none; color: var(--tv-muted); cursor: pointer; padding: .2rem .5rem; }
.tv-md-chips { display: flex; flex-wrap: wrap; gap: .25rem; } .tv-md-chips:empty { display: none; }
.tv-chip { font: inherit; font-size: .74rem; padding: .08rem .45rem; border-radius: 999px; border: 1px solid var(--tv-border); background: none; color: var(--tv-muted); cursor: pointer; }
.tv-chip[aria-pressed=true] { background: color-mix(in srgb, var(--tv-accent) 16%, transparent); border-color: var(--tv-accent); color: var(--tv-fg); } .tv-chip .tv-n { opacity: .7; }
.tv-type { display: inline-block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; vertical-align: bottom; font-size: .7rem; font-weight: 600; padding: .02rem .4rem; border-radius: 4px; white-space: nowrap;
  color: hsl(var(--h) 55% 32%); background: hsl(var(--h) 70% 90%); }
:root[data-theme=dark] .tv-type, .vscode-dark .tv-type { color: hsl(var(--h) 70% 82%); background: hsl(var(--h) 35% 24%); }
@media (prefers-color-scheme: dark) { :root:not([data-theme=light]) .tv-type { color: hsl(var(--h) 70% 82%); background: hsl(var(--h) 35% 24%); } }
.tv-md-rows { flex: 1; min-height: 0; overflow: auto; outline: none; } .tv-md-rows:focus-visible tr.on td:first-child { box-shadow: inset 2px 0 var(--tv-accent); }
.tv-md-table { display: table; margin: 0; width: 100%; border-collapse: collapse; font-size: .82rem; table-layout: fixed; }
.tv-md-table th { position: sticky; top: 0; z-index: 1; background: var(--tv-bg); text-align: left; font-weight: 600; padding: .25rem .4rem; color: var(--tv-muted); font-size: .74rem; border-bottom: 1px solid var(--tv-border); }
.tv-md-table :is(th, td) { border-width: 0 0 1px; border-style: solid; }
.tv-md-table th.k, .tv-md-table td.k { width: 8rem; } .tv-md-table td { padding: .3rem .4rem; border-bottom: 1px solid color-mix(in srgb, var(--tv-border) 50%, transparent); vertical-align: top; overflow: hidden; }
.tv-md-table td.m { white-space: nowrap; text-overflow: ellipsis; } .tv-md-table td.m small { display: block; overflow: hidden; text-overflow: ellipsis; color: var(--tv-muted); }
.tv-md-table tbody tr { cursor: pointer; } .tv-md-table tbody tr:hover { background: color-mix(in srgb, var(--tv-accent) 6%, transparent); } .tv-md-table tr.on { background: color-mix(in srgb, var(--tv-accent) 16%, transparent); }
td.m > .tv-type { margin-left: .3rem; } .tv-records-head { margin: .8rem 0 .3rem; font-size: .8rem; text-transform: uppercase; letter-spacing: .04em; color: var(--tv-muted); }
.tv-flag { font-size: .66rem; padding: 0 .3rem; border-radius: 4px; margin-left: .25rem; background: var(--tv-sunk); color: var(--tv-muted); } .tv-flag.warn { background: color-mix(in srgb, var(--warning) 22%, transparent); color: inherit; }
.tv-md-empty { color: var(--tv-muted); padding: 1rem; text-align: center; } .tv-md-title { display: flex; flex-wrap: wrap; gap: .2rem .6rem; align-items: baseline; } .tv-md-title b { font-size: 1rem; }
.tv-uses-view { display: grid; gap: .3rem; } .tv-uses-list { display: grid; max-height: 11rem; overflow: auto; border-radius: 6px; background: var(--tv-sunk); }
.tv-use { display: grid; grid-template-columns: minmax(5rem, max-content) minmax(0, 1fr); gap: .6rem; padding: .2rem .5rem; align-items: baseline; font-size: .8rem; } .tv-use[hidden] { display: none; }
.tv-use code { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--tv-muted); font-size: .76rem; } .tv-use + .tv-use { border-top: 1px solid color-mix(in srgb, var(--tv-border) 50%, transparent); }
.tv-fold > summary { cursor: pointer; font-size: .82rem; color: var(--tv-muted); } .tv-fold[open] { display: grid; gap: .4rem; }
/* stacked only where the list and its detail do not fit side by side (masterDetail measures its width) */
.tv-md.tv-md-narrow { grid-template-columns: minmax(0, 1fr); height: auto; } .tv-md-narrow > .tv-md-bar { display: none; } .tv-md-narrow .tv-md-rows { max-height: 40vh; flex: none; } .tv-md-narrow > .tv-md-right { overflow: visible; padding-top: .6rem; border-top: 1px solid var(--tv-border); margin-top: .6rem; }
.tv-records { display: grid; gap: .5rem; }
.tv-body { display: grid; gap: .6rem; padding: .3rem .6rem .7rem; min-width: 0; } .tv-body .tv-table { font-size: .8rem; display: block; overflow-x: auto; }
.tv-form { display: grid; gap: .4rem; } .tv-field { display: grid; grid-template-columns: 7rem 1fr; gap: .5rem; align-items: center; font-size: .8rem; color: var(--tv-muted); }
.tv-field textarea { min-height: 3.2rem; resize: vertical; } .tv-field .tv-input { font-family: ui-monospace, monospace; font-size: .82rem; }
.tv-md-add { align-self: flex-start; } .tv-md-add[aria-pressed=true] { border-color: var(--tv-accent); }
@media (max-width: 560px) { .tv-field { grid-template-columns: 1fr; gap: .15rem; } .tv-field > .sd-err { grid-column: auto; } }
@media (max-width: 560px) { .tv-color { grid-template-columns: 1fr; } .tv-pick { max-width: 16rem; } }
.tv-draw { display: grid; grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr) auto; gap: .5rem; min-width: min(40rem, 100%); height: min(calc(90vh - 6rem), 48rem); } .tv-tools { display: flex; flex-wrap: wrap; gap: .3rem; align-items: center; }
.tv-circuit .tv-modes { flex-wrap: wrap; } .tv-draw-main { display: grid; grid-template-columns: minmax(0, 1fr) minmax(17rem, 24rem); gap: .7rem; min-height: 0; }
.tv-draw-main > .tv-canvas { height: 100%; max-height: none; min-height: 16rem; }
.tv-draw-side { display: flex; flex-direction: column; gap: .5rem; overflow: auto; min-height: 0; padding-right: .2rem; } .tv-draw-side .tv-inspector { grid-template-columns: 1fr; }
.tv-draw-side .tv-h { margin: .3rem 0 0; font-size: .72rem; text-transform: uppercase; letter-spacing: .06em; color: var(--tv-muted); font-weight: 650; }
.tv-style { display: grid; gap: .3rem; padding: .15rem 0; } .tv-style.on { border: 1px solid var(--tv-border); border-radius: 8px; padding: .3rem; background: var(--tv-sunk); }
.tv-style > .tv-row { display: grid; grid-template-columns: minmax(0, 1fr) auto auto auto; gap: .3rem; align-items: center; } .tv-style .tv-choice { min-width: 0; padding: .2rem .4rem; overflow: hidden; } .tv-style .tv-choice span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tv-style-new { display: flex; flex-wrap: wrap; gap: .3rem; margin-top: .3rem; } .tv-style-new input { flex: 1 1 7rem; min-width: 0; } .tv-style-new select { flex: 0 1 11rem; min-width: 0; } .tv-draw-side .tv-input { font-size: .82rem; } .tv-styles[open], .tv-draw-side > .tv-mermaid[open] { display: grid; gap: .35rem; }
.tv-group { display: grid; gap: .3rem; } .tv-button.tv-on:disabled { opacity: 1; cursor: default; border-color: var(--accent); color: var(--accent); font-weight: 600; }
.tv-beside { display: flex; gap: .2rem; } .tv-beside .tv-button { min-width: 2rem; padding: 0 .4rem; }
@media (max-width: 760px) { .tv-draw { height: auto; } .tv-draw-main { grid-template-columns: minmax(0, 1fr); } .tv-draw-side { overflow: visible; } .tv-draw-main > .tv-canvas { height: auto; max-height: 55vh; } }
.tv-muted { color: var(--tv-muted); font-size: .78rem; } .tv-sel { align-items: center; min-height: 2rem; } .tv-sel input { flex: 1; font-size: .88rem; }
.tv-canvas { width: 100%; max-height: 55vh; background: var(--tv-sunk); border: 1px solid var(--tv-border); border-radius: 8px; overflow: hidden; clip-path: inset(0 round 8px); touch-action: none; color: var(--tv-fg); font-family: ui-sans-serif, system-ui, sans-serif; }
.tv-grid { stroke: var(--tv-border); stroke-width: .01; fill: none; }
.tv-cpart circle { fill: none; stroke: currentColor; stroke-width: .03; } .tv-cpart.on circle { stroke: var(--tv-accent); } .tv-cpart circle.tv-cend { fill: var(--tv-accent); cursor: move; }
.tv-canvas .ts-sketch { pointer-events: none; } .tv-canvas .ts-sketch text { font-family: ui-monospace, monospace; }
.tv-canvas text:not(.ts-sketch *) { font-size: .32px; text-anchor: middle; dominant-baseline: central; fill: currentColor; pointer-events: none; }
.tv-node { cursor: grab; } .tv-node text { font: .32px var(--serif, Georgia, serif); } .tv-node rect, .tv-node circle { fill: var(--tv-bg); stroke: currentColor; stroke-width: .03; }
.tv-node.bare rect, .tv-node.bare circle { stroke-dasharray: .04 .06; stroke-width: .015; }
.tv-node.fixed { cursor: not-allowed; color: var(--tv-muted); } .tv-node.fixed rect, .tv-node.fixed circle { stroke-dasharray: .1 .07; }
.tv-node.on rect, .tv-node.on circle, .tv-node.pending rect, .tv-node.pending circle { stroke: var(--tv-accent); stroke-width: .06; }
.tv-edge :is(line, path) { stroke: currentColor; stroke-width: .03; fill: none; }
.tv-edge :is(line, path).tv-hit { stroke: transparent; stroke-linecap: round; cursor: pointer; } .tv-edge, .tv-edge text { cursor: pointer; pointer-events: auto; }
.tv-canvas:focus-visible { outline: 2px solid var(--tv-accent); outline-offset: 1px; }
.tv-edge.on :is(line, path):not(.tv-hit) { stroke: var(--tv-accent); stroke-width: .05; } .tv-edge text { font-size: .26px; }
.tv-node .tv-shape { fill: var(--tv-bg); stroke: currentColor; stroke-width: calc(.03 * var(--k)); } .tv-node.bare .tv-shape { stroke-dasharray: calc(.04 * var(--k)) calc(.06 * var(--k)); stroke-width: calc(.015 * var(--k)); }
.tv-node.fixed .tv-shape { stroke-dasharray: calc(.1 * var(--k)) calc(.07 * var(--k)); } .tv-node:is(.on, .pending) .tv-shape { stroke: var(--tv-accent); stroke-width: calc(.06 * var(--k)); }
.tv-shape-preview { height: 1.4rem; width: 2.4rem; object-fit: contain; flex: none; }
.tv-handle { fill: var(--tv-bg); stroke: var(--tv-accent); stroke-width: .03; cursor: crosshair; } .tv-anchor { fill: var(--tv-accent); opacity: .75; pointer-events: none; }
.tv-hint { font-size: .26px; fill: var(--tv-accent) !important; }
.tv-tools .tv-danger { margin-left: auto !important; }
.tv-grid-pick { gap: .3rem; align-items: center; } .tv-grid-pick .sd-len input { width: 6rem; font-size: .9rem; }
.tv-inspect { display: grid; gap: .3rem; } .tv-inspector { grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr)); gap: .3rem .8rem; }
.tv-tip-preview { height: 1rem; width: 2.2rem; object-fit: cover; object-position: right; flex: none; border-radius: 4px; }
.tv-inspector .tv-row { display: flex; gap: .3rem; align-items: center; min-width: 0; } .tv-inspector .tv-row select { flex: 1; min-width: 0; }
.tv-layers { flex-wrap: wrap; gap: .3rem; align-items: center; } .tv-off { opacity: .55; }
.tv-ink { fill: none; stroke: var(--tv-accent); stroke-width: .04; stroke-linecap: round; stroke-linejoin: round; opacity: .45; pointer-events: none; } .tv-readings { flex-wrap: wrap; }
.tv-canvas[data-tool=draw] { cursor: crosshair; } .tv-canvas[data-tool=draw] * { cursor: inherit; }
.tv-path { fill: none; stroke: var(--tv-muted); stroke-width: .03; stroke-dasharray: .1 .07; }
.tv-kept pre { margin: .15rem 0; padding: .3rem .5rem; border-radius: 6px; background: var(--tv-sunk); font-size: .75rem; white-space: pre-wrap; color: var(--tv-muted); }
.tv-mermaid summary { cursor: pointer; font-size: .82rem; color: var(--tv-muted); } .tv-mermaid textarea { width: 100%; box-sizing: border-box; font-family: ui-monospace, monospace; margin: .4rem 0; }
.tv-tree-edge { stroke: currentColor; stroke-width: .02; } .tv-tree-link path:not(.tv-hit) { stroke-dasharray: .08 .05; } .tv-edge text.tv-edge-label { font: .22px var(--serif, Georgia, serif); }
.tv-forest-stage { position: relative; } .tv-forest-stage > .tv-canvas { display: block; height: clamp(8rem, 30vh, 22rem); }
.tv-forest-bar { position: absolute; display: flex; gap: 2px; padding: 2px; z-index: 2; background: var(--tv-bg); border: 1px solid var(--tv-border); border-radius: 6px; box-shadow: 0 2px 6px rgb(0 0 0 / .18); }
.tv-forest-bar[hidden] { display: none; } .tv-forest-bar .tv-tool { min-width: 1.6rem; height: 1.5rem; padding: 0 .3rem; font-size: .8rem; line-height: 1; border: 0; border-radius: 4px; background: transparent; color: var(--tv-fg); cursor: pointer; }
.tv-forest-bar .tv-tool:hover:not(:disabled), .tv-forest-bar .tv-tool:focus-visible { background: color-mix(in srgb, var(--tv-accent) 18%, transparent); } .tv-forest-bar .tv-tool:disabled { opacity: .4; cursor: default; } .tv-node.dirty rect { stroke: var(--tv-accent); }
.tv-forest { height: auto; grid-template-rows: none; }
.tv-forest-form { display: grid; grid-template-columns: 6.5rem minmax(0, 1fr); gap: .4rem .6rem; align-items: center; }
.tv-forest-form > .tv-h, .tv-forest-form > .tv-actions, .tv-forest-form > .tv-kept { grid-column: 1 / -1; } .tv-forest-form > .tv-h { margin: .5rem 0 0; } .tv-forest-form > .tv-h:first-child { margin-top: 0; }
.tv-forest-form > .tv-row { display: contents; } .tv-forest-form > .tv-row > span { grid-column: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } .tv-forest-form .sd-err { grid-column: 2; }
.tv-forest-form .tv-input { grid-column: 2; width: 100%; box-sizing: border-box; min-height: var(--btn-h, 1.85rem); padding: .2rem .5rem; font-size: .88rem; } .tv-forest-form textarea.tv-input { resize: vertical; font-family: ui-monospace, monospace; font-size: .82rem; }
.tv-forest .tv-actions .tv-button { min-height: var(--btn-h, 1.85rem); } .tv-forest .tv-actions .tv-button:disabled { opacity: .45; cursor: default; }
.tv-fm-dot { fill: currentColor; stroke: currentColor; stroke-width: .02; } .tv-fm-dot.open { fill: var(--tv-bg, #fff); } .tv-fm-arc { fill: none; stroke: currentColor; stroke-width: .025; } .tv-fm-arc.fill { fill: currentColor; } .tv-node.abstract text { font-style: italic; } .tv-fm .tv-node text { font-family: system-ui, sans-serif; } .tv-fm .tv-node.abstract rect { fill: color-mix(in srgb, currentColor 8%, var(--tv-bg)); }
@media (max-width: 480px) { .tv-forest-form { grid-template-columns: 5rem minmax(0, 1fr); } }
.tv-page { min-width: min(46rem, 100%); } .tv-page-main { display: grid; grid-template-columns: minmax(14rem, 1.2fr) minmax(15rem, 1fr); gap: .9rem; align-items: start; }
.tv-page-side .tv-field.tv-focus { box-shadow: inset 2px 0 var(--tv-accent); padding-left: .4rem; color: var(--tv-fg); }
.tv-sheet { max-height: 62vh; } .tv-page-side { display: grid; gap: .6rem; max-height: 62vh; overflow: auto; padding-right: .2rem; } .tv-page-side .tv-field { grid-template-columns: 6.5rem minmax(0, 1fr); }
.tv-page-grip { stroke: transparent; } .tv-page-grip:hover { stroke: color-mix(in srgb, var(--tv-accent) 35%, transparent); } .tv-grip-x { cursor: ew-resize; } .tv-grip-y { cursor: ns-resize; }
.tv-page-paper { fill: var(--tv-bg); stroke: var(--tv-muted); stroke-width: .6; } .tv-page-body { fill: color-mix(in srgb, var(--tv-accent) 16%, transparent); stroke: var(--tv-accent); stroke-width: .8; }
.tv-page-head, .tv-page-foot { fill: color-mix(in srgb, var(--tv-accent) 10%, transparent); stroke: var(--tv-accent); stroke-width: .8; stroke-dasharray: 3 2; } .tv-start { justify-self: start; } .tv-presets { display: flex; flex-wrap: wrap; gap: .3rem; margin: .1rem 0 .3rem; grid-column: 1 / -1; }
.tv-sheet text.tv-page-field { fill: var(--tv-fg); font-style: italic; } .tv-page-mp { fill: none; stroke: var(--tv-muted); stroke-width: .5; stroke-dasharray: 2 2; }
.tv-page-bind { fill: color-mix(in srgb, var(--tv-muted) 22%, transparent); stroke: none; } .tv-swatch { display: inline-block; width: 1.4rem; height: 1.4rem; border-radius: 4px; border: 1px solid var(--tv-border); margin-left: .4rem; vertical-align: middle; }
.tv-page-main > * { min-width: 0; } .tv-page-side .tv-field > .tv-tabs { display: flex; flex-wrap: wrap; row-gap: .25rem; min-width: 0; }
.tv-page-side .tv-field:has(> .tv-swatch) { grid-template-columns: 6.5rem minmax(0, 1fr) auto; } .tv-sets { flex-wrap: wrap; } .tv-sets input { flex: 1 1 6rem; font-size: .88rem; }
.tv-page-styles { grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr); }
.tv-style-preview { position: sticky; top: 0; border: 1px solid var(--tv-border); border-radius: 8px; padding: 1rem 1.2rem; background: #fff; color: #222; display: grid; gap: .6rem; align-content: start; max-height: 62vh; overflow: auto; }
.tv-style-line { line-height: 1.2; } .tv-style-line span { margin-right: .4em; } .tv-style-body { margin: 0; font-family: Georgia, serif; font-size: .9rem; color: #444; }
.tv-sheet text.tv-page-label { fill: var(--tv-muted); font-family: ui-sans-serif, system-ui, sans-serif; } .tv-sheet text.tv-page-big { fill: var(--tv-fg); font-weight: 600; }
@media (max-width: 640px) { .tv-page-main { grid-template-columns: 1fr; } }
.tv-hint { margin-right: auto; align-self: center; } .tv-foot { justify-content: flex-end; align-items: center; } .tv-foot .tv-muted { margin-right: auto; }.tv-history { display: grid; gap: .5rem; } .tv-hist-nav { font-size: .85rem; } .tv-hist-lane { position: relative; display: grid; gap: .7rem; padding-left: 1.1rem; }
.tv-hist-lane::before { content: ""; position: absolute; left: .32rem; top: .4rem; bottom: .4rem; width: 2px; background: var(--tv-border); border-radius: 1px; }
.tv-hist-fork { margin-left: 1.1rem; } .tv-hist-fork::after { content: ""; position: absolute; left: -.8rem; top: -.7rem; width: 1.1rem; height: 1rem; border: 2px solid var(--tv-border); border-top: 0; border-right: 0; border-bottom-left-radius: .6rem; }
.tv-hist-event { position: relative; display: grid; gap: .2rem; }
.tv-hist-event::before { content: ""; position: absolute; left: -1.03rem; top: .35rem; width: .55rem; height: .55rem; border-radius: 50%; border: 2px solid var(--tv-muted); background: var(--tv-bg, Canvas); box-sizing: border-box; }
.tv-hist-event[data-state="in force"]::before, .tv-hist-event[data-state="in force on another path"]::before { border-color: var(--tv-accent); background: var(--tv-accent); }
.tv-hist-event[data-state="undone"]::before { border-style: dashed; }
.tv-hist-inline { padding: 0 .1rem; border-color: transparent; background: color-mix(in srgb, var(--tv-accent) 10%, transparent); }
.tv-hist-state { font-size: .72rem; text-transform: uppercase; letter-spacing: .04em; color: var(--tv-muted); } .tv-hist-when, .tv-hist-change, .tv-hist-copy, .tv-hist-calls { font-size: .82rem; } .tv-hist-change code { white-space: pre; }
.tv-hist-body { margin: 0; padding: .4rem .5rem; background: var(--tv-sunk); border-radius: 6px; overflow-x: auto; max-height: 18rem; font-size: .8rem; }
.tv-hist-cs { font: inherit; font-family: ui-monospace, monospace; font-size: .85em; padding: 0 .25rem; border: 1px solid var(--tv-border); border-radius: 4px; background: var(--tv-sunk); color: var(--tv-accent); cursor: pointer; }
`;

  /** Renders `view` into `container`; `ctx.apply(edits)` writes, `ctx.markdown(md)` makes HTML. */
  function render(view: Rec, container: Element, ctx: Partial<ViewCtx> & Pick<SnapCtx, 'print' | 'apply'>) {
    if (!document.getElementById('tv-style')) document.head.append(Object.assign(document.createElement('style'), { id: 'tv-style', textContent: STYLE }));
    const c: ViewCtx = { markdown: (md: string) => `<p>${esc(md)}</p>`, ...ctx };
    const root = el('div', 'tv');
    root.dataset.plugin = view.plugin ?? '';
    for (const s of view.sections ?? []) {
      const node = RENDER[s.kind]?.(s, view, c);
      if (node) root.append(node);
    }
    container.replaceChildren(root);
    return root;
  }
  // ---- dev mode: a trace step's abstract state (`trace_state`, crates/core/src/analysis/machine/inspect.rs) and the trace as CSV
  const cell = (v: unknown) => { const t = v == null ? '' : typeof v === 'object' ? JSON.stringify(v) : String(v); return /[",\n]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t; };
  /** Records as CSV: every key any record has is a column, a nested value one JSON cell. */
  const traceCsv = (records: Rec[]) => {
    const cols = [...new Set<string>(records.flatMap((r) => Object.keys(r)))];
    return [cols.join(','), ...records.map((r) => cols.map((c) => cell(r[c])).join(','))].join('\n') + '\n';
  };
  const known = (v: Rec) => (v.interval ? `[${v.interval.join(', ')}]` : v.set ? `{${v.set.join(', ')}}` : v.unknown ? '?' : v.exact ?? v.abstract ?? '');
  const list = (title: string, items: Rec[] | undefined, row: (x: Rec) => string) => (items?.length ? `<div class="ds-sec"><b>${title}</b><ul>${items.map((x) => `<li>${row(x)}</li>`).join('')}</ul></div>` : '');
  /** A `file:line[:col]` as a place that opens (playground.js), with its upstream source as the cards link it (site.js), else as text. */
  const place = (at?: string) => {
    const m = /^(.+?):(\d+)(?::\d+)?$/.exec(String(at ?? ''));
    if (!m) return esc(at);
    return self.satexCards?.placeLink?.(m[1], +m[2]) ?? `<a class="place" href="#" data-path="${esc(m[1])}" data-line="${m[2]}" title="open ${esc(m[1])} at line ${m[2]}">${esc(at)}</a>`;
  };
  /** One step's state, each domain a section; `cs` marks up a command name. */
  const stateHtml = (st: Rec, cs = esc) => {
    if (!st) return '<p class="muted">No state: the trace ran without dev mode.</p>';
    const p = st.paths ?? {};
    const head = `<div class="ds-sec"><b>paths</b><span>${p.live} live · ${p.forks} forks so far · peak ${p.peak}</span>${p.apart ? `<pre class="ds-apart">${esc(p.apart)}</pre>` : ''}</div>`;
    const rows = (st.bindings ?? []).map((b: Rec) => `<tr><td>${cs(b.name)}</td><td><code>${esc(b.meaning)}</code>${b.may ? `<div class="ds-may">may: ${b.may.map((m: Rec) => `<code>${esc(m)}</code>`).join(' | ')}${b.maybe_undefined ? ' <i>maybe undefined</i>' : ''}</div>` : ''}</td>` +
      `<td>${b.value ? `<span class="ds-ty">${esc(b.value.type)}</span> ${esc(known(b.value))}` : ''}</td><td>${[b.certain === false && 'uncertain', b.global && 'global'].filter(Boolean).join(', ')}</td></tr>`).join('');
    const cats = Object.entries(st.catcodes ?? {}).map(([c, k]) => `<code class="ds-cat" title="catcode ${k}">${esc(c === ' ' ? '␣' : c)}<sub>${k}</sub></code>`).join('');
    return head +
      list('choices', st.choices, (c: Rec) => `arm ${c.arm + 1} of ${c.arms}: ${cs(c.by)} at ${place(c.at)}${c.joined ? ' (joined)' : ''}`) +
      `<div class="ds-sec"><b>mode</b><span>${esc((st.mode ?? []).join(' | ') || 'unknown')}</span></div>` +
      list('conditionals', st.conditionals, (c: Rec) => `${place(c.at)} · ${esc(c.limit)}${c.many ? ' · widened' : ''}`) +
      list('groups', st.groups, (g: Rec) => `${esc(g.kind)} at ${place(g.at)}${g.many ? ' · widened' : ''}`) +
      list('input', st.input, (f: Rec) => (f.file ? `file ${place(f.file)}` : f.scantokens ? `\\scantokens at ${place(f.scantokens)}` : f.returned != null ? `${f.returned} tokens given back` : `${f.tokens} tokens${f.expanding ? ` of ${cs(f.expanding)}` : ''}`)) +
      (rows ? `<div class="ds-sec"><b>bindings</b><table class="ds-bind"><thead><tr><th>name</th><th>meaning</th><th>value</th><th></th></tr></thead><tbody>${rows}</tbody></table></div>` : '') +
      (st.paired?.names?.length ? `<div class="ds-sec"><b>paired by a join</b><span>${st.paired.names.map(cs).join(' ')} · ${st.paired.arms} arms</span></div>` : '') +
      (cats ? `<div class="ds-sec"><b>catcodes ahead</b><span>${cats}</span></div>` : '');
  };
  /** satex.yaml as the settings dialog writes and reads it: block maps and lists, plain text where YAML reads it back
   * as the same string, long text folded (`>-`). `read` also takes flow values (`[a, b]`, JSON) and `|` blocks. */
  const yaml = (() => {
    const WIDTH = 80;
    const KEY = String.raw`"(?:[^"\\]|\\.)*"|[^\s"#:][^\s:]*`, KEY_LINE = new RegExp(`^(${KEY})\\s*:(?:\\s+(.*?))?\\s*$`);
    /** A map key as YAML writes it: plain when YAML takes it so, else quoted (a start such as `%` or `*`, `: `). */
    const key = (k: string) => (/^[^\s#%*&!@`|>'"{}[\],?:-][^\s]*$/u.test(k) && !/:(\s|$)/.test(k) ? k : JSON.stringify(k));
    const keyName = (raw: string) => { try { return raw.startsWith('"') ? JSON.parse(raw) : raw; } catch { return raw; } };
    /** Whether text stays itself unquoted: no indicator first, no `: ` or ` #`, nothing YAML reads as a number, bool or null. */
    const plain = (s: string) => s !== '' && s.trim() === s && !/[\u0000-\u001f]/.test(s) && !/^([?:,[\]{}#&*!|>'"%@`]|-(\s|$))/.test(s) && !/: |:$| #/.test(s)
      && !/^(~|null|true|false|yes|no|on|off|y|n|[-+]?(\.?\d[\d_.]*([eE][-+]?\d+)?|0x[\da-f]+|0o[0-7]+|\.inf|\.nan))$/i.test(s);
    /** A scalar starting at column `col`, its block (when folded) indented by `pad`. */
    const scalar = (v: unknown, col: number, pad: string): string => {
      if (typeof v !== 'string') return JSON.stringify(v) ?? 'null';
      if (!plain(v)) return JSON.stringify(v);
      if (col + v.length <= WIDTH || !v.includes(' ') || / {2}/.test(v)) return v;
      const lines: string[] = [];
      let at = '';
      for (const w of v.split(' ')) { if (at && pad.length + at.length + 1 + w.length > WIDTH) { lines.push(at); at = w; } else at = at ? `${at} ${w}` : w; }
      return `>-\n${[...lines, at].map((l) => pad + l).join('\n')}`;
    };
    /** A value after `key:` (or `-`) at indentation `pad`: a space and a scalar, or its block below. */
    const node = (v: unknown, pad: string, col: number, flow: boolean): string => {
      if (Array.isArray(v)) return !v.length || flow ? ` ${JSON.stringify(v)}` : `\n${v.map((x) => item(x, `${pad}  `)).join('\n')}`;
      if (v && typeof v === 'object') return !Object.keys(v).length ? ' {}' : `\n${map(v as Rec, `${pad}  `, flow)}`;
      return ` ${scalar(v, col + 1, `${pad}  `)}`;
    };
    const item = (x: unknown, pad: string): string => (x && typeof x === 'object' && !Array.isArray(x) && Object.keys(x).length
      ? `${pad}- ${map(x as Rec, `${pad}  `, false).slice(pad.length + 2)}` : `${pad}-${node(x, pad, pad.length + 1, Array.isArray(x))}`);
    const map = (o: Rec, pad = '', flow = false): string => Object.entries(o).map(([k, v]) => `${pad}${key(k)}:${node(v, pad, pad.length + key(k).length + 1, flow)}`).join('\n');
    /** Dotted settings (`cache.enabled`) as nested maps. */
    const tree = (set: Rec) => {
      const out: Rec = {};
      for (const [k, v] of Object.entries(set)) { const parts = k.split('.'); let at = out; for (const p of parts.slice(0, -1)) at = at[p] ??= {}; at[parts.at(-1)!] = v; }
      return out;
    };
    /** The settings as satex.yaml; `flow` keeps lists on their key's line. */
    const dump = (set: Rec, flow = false) => map(tree(set), '', flow);
    /** A scalar's text as its value: JSON, `'quoted'`, a flow list of plain items, else YAML's plain types. */
    const value = (s: string): unknown => {
      try { return JSON.parse(s); } catch { /* not JSON */ }
      if (/^'.*'$/.test(s)) return s.slice(1, -1).replaceAll("''", "'");
      s = s.replace(/\s+#.*$/, '');
      if (/^\[.*\]$/.test(s)) return s.slice(1, -1).split(',').map((x) => x.trim()).filter(Boolean).map(value);
      if (/^(~|null)$/.test(s)) return null;
      if (/^(true|false)$/.test(s)) return s === 'true';
      if (/^[-+]?(\d+(\.\d*)?|\.\d+)([eE][-+]?\d+)?$/.test(s)) return Number(s);
      return s;
    };
    /** satex.yaml's text as nested maps, null when it does not read. An empty `key:` holds `{}`. */
    const read = (text: string): Rec | null => {
      const ls = text.split('\n').map((t) => t.replace(/\r$/, ''));
      let i = 0;
      const ind = (t: string) => t.match(/^ */)![0].length, dash = (t: string) => /^\s*-( |$)/.test(t);
      const skip = () => { while (i < ls.length && (!ls[i]!.trim() || /^\s*#/.test(ls[i]!))) i++; };
      const fail = () => { throw new Error('yaml'); };
      // a value after `key:` or `- `, the line already taken; its block lies deeper than `n`
      const after = (rest: string, n: number): unknown => {
        const block = rest.match(/^([|>])([+-]?)$/);
        if (block) {
          const body: string[] = [];
          for (; i < ls.length && (!ls[i]!.trim() || ind(ls[i]!) > n); i++) body.push(ls[i]!);
          while (body.length && !body.at(-1)!.trim()) body.pop();
          const cut = Math.min(...body.filter((l) => l.trim()).map(ind)), lines = body.map((l) => l.slice(cut));
          const s = block[1] === '|' ? lines.join('\n') : lines.reduce((a, l) => (!l ? `${a}\n` : !a || a.endsWith('\n') ? a + l : `${a} ${l}`), '');
          return block[2] === '-' ? s : `${s}\n`;
        }
        if (rest) return value(rest);
        skip();
        return i < ls.length && (ind(ls[i]!) > n || (ind(ls[i]!) === n && dash(ls[i]!))) ? nodeAt(ind(ls[i]!)) : {};
      };
      const nodeAt = (n: number): unknown => (dash(ls[i]!) ? list(n) : mapAt(n));
      const mapAt = (n: number): Rec => {
        const o: Rec = {};
        for (skip(); i < ls.length && ind(ls[i]!) === n && !dash(ls[i]!); skip()) {
          const m = ls[i]!.slice(n).match(KEY_LINE) ?? fail()!;
          i++;
          o[keyName(m[1]!)] = after(m[2] ?? '', n);
        }
        if (i < ls.length && ind(ls[i]!) > n) fail();
        return o;
      };
      const list = (n: number): unknown[] => {
        const out: unknown[] = [];
        for (skip(); i < ls.length && ind(ls[i]!) === n && dash(ls[i]!); skip()) {
          const rest = ls[i]!.slice(n + 1), content = rest.trimStart(), col = n + 1 + rest.length - content.length;
          // `- key: v` opens a map at the key's column
          if (KEY_LINE.test(content) && !/^[[{"']/.test(content)) { ls[i] = ' '.repeat(col) + content; out.push(mapAt(col)); continue; }
          i++;
          out.push(after(content, n));
        }
        return out;
      };
      try {
        skip();
        const r = i < ls.length ? nodeAt(ind(ls[i]!)) : {};
        skip();
        return i < ls.length || Array.isArray(r) ? null : r as Rec;
      } catch { return null; }
    };
    /** The settings a tree holds: dotted keys down to a value, a map-valued setting (`isObj`) whole. */
    const flat = (t: Rec, isObj: (k: string) => boolean, at = '', out: Rec = {}) => {
      for (const [k, v] of Object.entries(t)) {
        const p = at + k;
        if (isObj(p) || !v || typeof v !== 'object' || Array.isArray(v)) out[p] = v; else flat(v, isObj, `${p}.`, out);
      }
      return out;
    };
    /** Each line's key path and whether it is inside a value (a list item, a folded block) rather than a `key:` line. */
    const paths = (text: string) => {
      const stack: [number, string][] = [];
      let under = -1, last: string[] = [];
      return text.split('\n').map((t) => {
        if (!t.trim() || /^\s*#/.test(t)) return null;
        const n = t.match(/^ */)![0].length;
        if (under >= 0 && n > under) return { path: last, inner: true, indent: n };
        under = -1;
        if (/^\s*-( |$)/.test(t)) {
          while (stack.length && stack.at(-1)![0] > n) stack.pop();
          under = n; last = stack.map((s) => s[1]);
          return { path: last, inner: true, indent: n };
        }
        while (stack.length && stack.at(-1)![0] >= n) stack.pop();
        const m = t.slice(n).match(KEY_LINE);
        if (!m) return { path: stack.map((s) => s[1]), inner: true, indent: n };
        const path = [...stack.map((s) => s[1]), keyName(m[1]!)];
        stack.push([n, keyName(m[1]!)]);
        if (/^[|>][+-]?$/.test(m[2] ?? '')) { under = n; last = path; }
        return { path, inner: false, indent: n };
      });
    };
    /** Whether a line at `path` belongs to a changed setting (`set`'s keys, `key+` an addition): `@changed` in the YAML tab. */
    const changed = (path: string[], set: Rec) => path.some((_, i) => { const k = path.slice(0, i + 1).join('.'); return k in set || `${k}+` in set; });
    return { dump, read, flat, tree, paths, changed, key, keyName, plain, KEY };
  })();
  /** The next tip each call: the list in random order, none again until all were shown, never the same twice in a row. */
  /** Package loads, as the playground tracks them: `asked` the bundles fetched or fetching, `flying` the downloads under way,
   * `landedAt` each landed one's count. A run began when `saw` had landed: it lacked one not in yet, or one in only since. */
  const unlanded = (ids: string[], asked: Map<string, unknown>, flying: Set<string>[]) => ids.filter((id) => !asked.has(id) || flying.some((f) => f.has(id)));
  const lacked = (ids: string[], asked: Map<string, unknown>, flying: Set<string>[], landedAt: Map<string, number>, saw: number) =>
    ids.filter((id) => unlanded([id], asked, flying).length || (landedAt.get(id) ?? 0) > saw);
  /** Quick open: `names` matching `query` (case ignored), best first: a run in the base name, at its start, then a
   * run in the path, then the letters in order (word starts count); `at` the matched offsets. An empty query keeps the order. */
  function fuzzy(query: string, names: string[]) {
    const q = query.toLowerCase().replace(/\s+/g, '');
    const out: { name: string; score: number; at: number[] }[] = [];
    const run = (i: number) => Array.from(q, (_, k) => i + k);
    for (const name of names) {
      const n = name.toLowerCase(), base = n.lastIndexOf('/') + 1, inBase = n.indexOf(q, base), inPath = n.indexOf(q);
      let at: number[] = [], score = 0;
      if (inBase >= 0) [at, score] = [run(inBase), 300 + (inBase === base ? 100 : 0)];
      else if (inPath >= 0) [at, score] = [run(inPath), 200];
      else {
        // letters in order, from the base name if they all fit there
        for (const from of [base, 0]) {
          at = [];
          for (let i = from, k = 0; k < q.length; i++, k++) { i = n.indexOf(q[k]!, i); if (i < 0) break; at.push(i); }
          if (at.length === q.length) break;
        }
        if (at.length < q.length) continue;
        score = at.reduce((t, i, k) => t + (i >= base ? 2 : 0) + (i === 0 || /[/._\- ]/.test(n[i - 1]!) ? 3 : 0) + (at[k - 1] === i - 1 ? 2 : 0), 0);
      }
      out.push({ name, score: score - n.length / 100, at });
    }
    return q ? out.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name)) : out;
  }
  /** Project search: each line of `texts` holding `query` (case ignored unless it has a capital), by file in the
   * order given; at most `cap` hits, `more` the rest. */
  function grep(query: string, texts: [string, string][], cap = 500) {
    const fold = query === query.toLowerCase(), out: { file: string; hits: { line: number; col: number; text: string }[] }[] = [];
    let n = 0;
    if (!query) return { files: out, more: 0 };
    for (const [file, text] of texts) {
      const hits: { line: number; col: number; text: string }[] = [];
      text.split('\n').forEach((line, i) => {
        const col = (fold ? line.toLowerCase() : line).indexOf(query);
        if (col >= 0 && n++ < cap) hits.push({ line: i, col, text: line });
      });
      if (hits.length) out.push({ file, hits });
    }
    return { files: out, more: Math.max(0, n - cap) };
  }
  function tipBag(tips: string[], random = Math.random) {
    let bag: string[] = [], last: string | null | undefined = null;
    return () => {
      if (!bag.length) {
        bag = [...tips];
        for (let i = bag.length - 1; i > 0; i--) { const j = Math.floor(random() * (i + 1)); [bag[i], bag[j]] = [bag[j]!, bag[i]!]; }
        if (bag.length > 1 && bag.at(-1) === last) bag.unshift(bag.pop()!);
      }
      return (last = bag.pop());
    };
  }
  /** Whether rows of a run (`version`, `preview`: a lax run's rows sent mid-run) may replace the shown ones (`final`:
   * the newest version whose final rows are shown): never older rows, never a preview of a text already final. */
  const rowsWin = (final: number | undefined, version: number | null | undefined, preview: boolean) =>
    version == null || final == null || (preview ? version > final : version >= final);
  /** One `satex/typesetRows` message (crates/editor/src/lsp/typeset_stream.rs) taken into `wire`: the rows it completes, null while
   * they are not whole, or 'lost' where they cannot be made (the caller asks for them).
   * Rows come in parts (`part` from 0, `more` on all but the last); a set is whole once its last part is in, and a part
   * out of turn loses the set. Final rows (`serial`) are kept as the base later messages name (`base`): the next run's
   * rows begin with the base's first `keep` rows, which are not sent again; a preview's `patch` puts its `rows` in at
   * row `at` and drops the base's rows `drop`. A patch of another base says nothing: the final rows follow. */
  type RowsWire = { parts: { key: string; next: number; rows: Rec[] } | null; base: { uri: string; serial: number; rows: Rec[] } | null };
  const rowsOf = (wire: RowsWire, p: { uri: string; version?: number | null; rows: Rec[]; preview?: boolean; part?: number; more?: boolean; serial?: number;
    base?: number; keep?: number; patch?: { base: number; at: number; drop: number[] } }): Rec[] | null | 'lost' => {
    const based = (serial: number | undefined) => wire.base && wire.base.uri === p.uri && wire.base.serial === serial ? wire.base.rows : null;
    if (p.patch) {
      const b = based(p.patch.base), { at } = p.patch;
      if (!b) return null;
      const drop = new Set(p.patch.drop);
      return [...b.slice(0, at), ...p.rows, ...b.slice(at).filter((_, i) => !drop.has(at + i))];
    }
    let rows = p.rows;
    if (p.part !== undefined) {
      const key = `${p.uri}@${p.version}@${p.serial}@${!!p.preview}`;
      if (p.part === 0) {
        const kept = p.keep === undefined ? [] : based(p.base)?.slice(0, p.keep);
        wire.parts = kept ? { key, next: 0, rows: kept } : null;
      }
      const set = wire.parts;
      if (!set || set.key !== key || set.next !== p.part) { wire.parts = null; return p.more ? null : 'lost'; }
      set.next++;
      for (const r of p.rows) set.rows.push(r);
      if (p.more) return null;
      wire.parts = null;
      rows = set.rows;
    }
    if (p.serial !== undefined && !p.preview) wire.base = { uri: p.uri, serial: p.serial, rows };
    return rows;
  };
  /** Completion lists the playground answers from while the worker is busy (playground.js `completions`). */
  type Completion = { label: string; detail?: string; filterText?: string; sortText?: string; insertText?: string; insertTextFormat?: number; textEdit?: { newText: string };
    additionalTextEdits?: unknown[]; args?: string; math?: boolean; kept?: boolean; doc?: string; data?: { math?: boolean; wrap?: [string, string]; args?: string | null; known?: boolean; package?: string; load?: boolean; class?: string; doc?: string; prior?: string };
    labelDetails?: { detail?: string; description?: string } };
  /** A command's snippet from its argument letters (`m` mandatory, `o` optional, `s` star: the lean scope's `args`), as the
   * server writes one: a mandatory argument `{}` with a field, what may be left out (`[…]`, the star) left to the writer.
   * The caret takes the first field, Tab the next. Null without a mandatory argument. */
  const snippet = (label: string, args: string | undefined | null): string | null => {
    let k = 0, out = label;
    for (const a of args ?? '') if (a === 'm') out += `{$${++k}}`;
    return k ? `${out}$0` : null;
  };
  /** Whether what command item `i` writes is not known yet. An item says its arguments (`args`, empty: it takes none, or
   * `known`) or brings its text: one that does neither may take some, and its bare name is no answer. */
  const unknown = (i: Completion): boolean => !i.data?.known && typeof (i.args ?? i.data?.args) !== 'string' && bare(i) === i.label;
  /** Item `i` once its text is known (`\\subsection{$1}$0`, a name alone takes no argument). */
  const itemWriting = <T extends Completion>(i: T, text: string): T => ({ ...i, insertText: text, insertTextFormat: text === i.label ? 1 : 2, data: { ...i.data, known: true } });
  /** The change that writes the arguments of a command taken before they were known: `snippet` its text, `at` the end of
   * its name in the text `length` long then, `doc` the text now, the caret at `head`. What was typed meanwhile is the
   * first argument's: `\\subsectionQ|` is `\\subsection{Q|}`. Null where there is none, the text changed elsewhere, or the
   * person writes the arguments (a brace, a space). */
  const argumentsLate = (snip: string, name: string, at: number, length: number, doc: string, head: number): { from: number; to: number; insert: string; caret: number } | null => {
    if (snip === name || !snip.startsWith(name) || head < at || doc.slice(at - name.length - 1, at) !== `\\${name}`) return null;
    const typed = doc.slice(at, head);
    if (doc.length - length !== typed.length || /[\s{}[\]\\%$&#~]/.test(typed)) return null;
    const { text, caret } = plainSnippet(snip.slice(name.length).replace(/\$\{(\d+):[^}]*\}/g, '$$$1'));
    return { from: at, to: head, insert: text.slice(0, caret) + typed + text.slice(caret), caret: at + caret + typed.length };
  };
  /** The change that writes the braces (`snip`) of environment `name`, taken before they were known: after the last
   * `\begin{name}` before the caret at `head` in `doc`, the caret in the first. Null where something follows it. */
  const bracesLate = (snip: string, name: string, doc: string, head: number): { from: number; to: number; insert: string; caret: number } | null => {
    const opened = `\\begin{${name}}`, start = doc.lastIndexOf(opened, head), end = start + opened.length;
    if (!snip || start < 0 || !/^[ \t]*(\n|$)/.test(doc.slice(end))) return null;
    const { text, caret } = plainSnippet(snip);
    return { from: end, to: end, insert: text, caret: end + caret };
  };
  /** The arguments a command item shows beside its name (`*[⟨options⟩]{⟨arg⟩}`): the server's signature. */
  const argShape = (i: Completion): string => i.labelDetails?.detail ?? '';
  /** What the server said of each name last (its shape, description and snippet), kept so that a list answered from the
   * kept items during a run shows them as well: `remember` takes the items of an answer, `recall` fills an item from it. */
  const remember = (memo: Map<string, Completion>, items: Completion[]) => {
    for (const { textEdit: _, sortText: _s, ...i } of items) if (argShape(i) || docOf(i)) memo.set(i.label, i);
  };
  const recall = <T extends Completion>(memo: Map<string, Completion> | undefined, i: T): T => {
    const m = memo?.get(i.label);
    if (!m) return i;
    const doc = docOf(i) || docOf(m), snip = !i.insertText && m.insertText ? { insertText: m.insertText, insertTextFormat: m.insertTextFormat } : {};
    const bare = !i.detail || i.detail === `\\${i.label}`;
    return { ...i, ...snip, ...(i.data ? { data: { ...m.data, ...i.data, ...(m.data?.prior && { prior: m.data.prior }) } } : { data: m.data }), labelDetails: i.labelDetails ?? m.labelDetails, ...(doc ? { doc } : {}), detail: bare ? m.detail ?? i.detail : i.detail };
  };
  /** Whether a completion item is a math command: the server's flag (lean `math`, an item's `data.math`), else the preview's own
   * table of math symbols (mathlayout.ts), so a list the server never flagged still ranks `\\sum` first in math. */
  const mathItem = (i: Completion): boolean => i.math ?? i.data?.math ?? !!self.satexMath?.isMath?.(i.label);
  /** A snippet as plain text, each field its default text, and the caret's offset: the first field's (`$1`), else `$0`'s,
   * else the end. For an item written together with other edits in one undo step (a package load), where the editor's
   * snippet would make a step of its own. */
  const plainSnippet = (snip: string): { text: string; caret: number } => {
    let text = '', last = 0, first: number | null = null, zero: number | null = null;
    for (const m of snip.matchAll(/\$\{(\d+)(?::([^}]*))?\}|\$(\d+)/g)) {
      text += snip.slice(last, m.index);
      const n = m[1] ?? m[3];
      if (n === '0') zero ??= text.length; else first ??= text.length;
      text += m[2] ?? '';
      last = m.index! + m[0].length;
    }
    text += snip.slice(last);
    return { text, caret: first ?? zero ?? text.length };
  };
  /** The text of command item `i` after its `\\`, without the math delimiters the server wrote for the place it was asked at. */
  const bare = (i: Completion): string => {
    const raw = i.insertText ?? i.textEdit?.newText ?? i.label, [open, close] = i.data?.wrap ?? ['', ''];
    return open && raw.startsWith(`${open}\\`) && raw.endsWith(`$0${close}`) ? raw.slice(open.length + 1, -close.length - 2) : raw;
  };
  /** The snippet that sets math command `i` in math (`\\(\\sum$0\\)`), written over its `\\` too, or null where the plain name
   * goes in. `math`: whether the text now at the `\\` is in math. In text a math-only command is wrapped, unless a list
   * made for this very place (not `kept`) came without delimiters: the run has math there. */
  const mathWrap = (i: Completion, math: boolean): string | null => {
    if (math || !i.data?.wrap && !(i.kept && (i.math ?? i.data?.math))) return null;
    const [open, close] = i.data?.wrap ?? ['\\(', '\\)'];
    return `${open}\\${bare(i)}$0${close}`;
  };
  /** Whether taking item `i` leaves the caret in a braced first argument (`usepackage{$1}`, `textbf{${1:text}}`): its
   * completion (packages, files, environments, labels) opens there at once, whatever the command. */
  const opensArgument = (i: Completion): boolean => i.insertTextFormat === 2 && /^[^{[$\\]*\{\$(?:1|\{1[:}])/.test(i.insertText ?? i.textEdit?.newText ?? '');
  /** Whether a `}` typed at column `col` of `line` steps over the `}` standing there instead of adding one: the line's braces
   * (outside a comment, `\\{` and `\\}` aside) are closed already, so another would be one too many (`\\end{tabular}}`). */
  const stepsOver = (line: string, col: number): boolean => {
    if (line[col] !== '}') return false;
    let depth = 0;
    for (let k = 0; k < line.length; k++) {
      const c = line[k];
      if (c === '\\') { k++; continue; }
      if (c === '%') break;
      depth += c === '{' ? 1 : c === '}' ? -1 : 0;
    }
    return depth <= 0;
  };
  /** TeX's picture for a completion label from previews.json's `sheet` (`arrow:-Kite`, `shape:circle`, `pattern:dots`), an arrow
   * tip cropped to its end (12pt of the sample, as the TikZ menu draws it), else undefined. `glyph:` keys are [`glyphSheet`]'s. */
  const previewOf = (sheet: Record<string, string>, label: string): string | undefined => {
    const tip = sheet[`arrow:${label}`];
    if (!tip) return sheet[`shape:${label}`] ?? sheet[`pattern:${label}`] ?? sheet[`glyph:${label}`];
    const box = tip.match(/viewBox=['"]([^'"]*)['"]/)?.[1]!.trim().split(/\s+/).map(Number);
    if (box?.length !== 4) return tip;
    const cut = Math.min(box[2]!, 12), start = /^[^-]+-$/.test(label);
    return tip.replace(/viewBox=['"][^'"]*['"]/, `viewBox='${start ? box[0] : box[0]! + box[2]! - cut} ${box[1]} ${cut} ${box[3]}'`);
  };
  /** Draw's symbols no font sets as a sheet of the same kind (`glyph:name` -> SVG), from the rows of symbols.json
   * (name second, bitmap seventh) and their bitmaps. */
  const glyphSheet = (rows: (string | number | null)[][], bitmaps: Bitmap[]): Record<string, string> => {
    const sheet: Record<string, string> = {};
    for (const [, name, , , , , at] of rows) {
      const bitmap = bitmaps[at as number], key = `glyph:${String(name).replace(/^\\/, '')}`;
      if (!bitmap || key in sheet) continue;
      const path = pixelRuns(bitmap);
      if (!path) continue;
      const { w, h } = bitmap;
      const size = `width='${w}' height='${h}' viewBox='0 0 ${w} ${h}'`;
      sheet[key] = `<svg xmlns='http://www.w3.org/2000/svg' ${size}><path fill='#888888' d='${path}'/></svg>`;
    }
    return sheet;
  };
  /** A bitmap's set pixels as SVG path data, one rectangle per run of a row. */
  const pixelRuns = ({ w, h, bits }: Bitmap): string => {
    const set = (x: number, y: number) => (bits[(y * w + x) >> 3]! >> (7 - ((y * w + x) & 7))) & 1;
    let d = '';
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        if (!set(x, y)) continue;
        let n = 1;
        while (x + n < w && set(x + n, y)) n++;
        d += `M${x} ${y}h${n}v1h-${n}z`;
        x += n;
      }
    }
    return d;
  };
  /** Whether a TikZ path's next target is being typed after `text` (what precedes the caret, a few thousand characters): after
   * `--`, `-|`, `|-` or a positioning `of `, inside a `tikzpicture` or on a `\\draw`-like line. Its node names open there. */
  const tikzTarget = (text: string): boolean => {
    if (!/(?:--|-\||\|-|\bof)\s*$/.test(text)) return false;
    const open = text.lastIndexOf('\\begin{tikzpicture}'), close = text.lastIndexOf('\\end{tikzpicture}');
    return open > close || /\\(?:tikz|draw|path|node|fill|filldraw)\b[^;\n]*$/.test(text);
  };
  /** The control symbol the caret stands right after (`\\\\`, `\\,`), else null: a `\\` and one non-letter are a whole name
   * (tex.web §354), so no longer name is being typed there. The `\\` must not be the second half of a `\\\\`. */
  const controlSymbol = (before: string, letters = ''): string | null => {
    const x = before.at(-1);
    if (!x || /\s/.test(x) || isLetter(x, letters)) return null;
    return /\\*$/.exec(before.slice(0, -1))![0].length % 2 ? x : null;
  };
  /** The run's letter changes of one file (query `letters`: `{line, col, char, letter}`, line 0 the letters the file
   * opened with), replayed up to 1-based `line`:`col`: the non-alphabetic characters that are letters there, as the
   * server's `letters_at`. A file the run never read has none: TeX's own letters only. */
  type LetterChange = { line: number; col: number; char: string; letter: boolean };
  const lettersAt = (changes: LetterChange[] | null | undefined, line: number, col: number): string => {
    let out = '';
    // in the run's order, as the server replays them (a file read twice is not in place order)
    for (const c of changes ?? []) if (c.line < line || c.line === line && c.col < col) out = out.replace(c.char, '') + (c.letter ? c.char : '');
    return out;
  };
  /** Whether `c` is a letter (catcode 11) where `letters` are the non-alphabetic ones: a name goes on through it. */
  const isLetter = (c: string, letters: string) => /\p{Alphabetic}/u.test(c) || letters.includes(c);
  /** The command name being typed at the end of `before` (`\\su` gives `su`, a lone `\\` gives ''), else null: its
   * letters are the letters there (tex.web §356), so after `\\sum_` in a document's body (`_` a subscript) no name is
   * typed. The `\\` must not be the second half of a `\\\\`. */
  const nameBefore = (before: string, letters: string): string | null => {
    let k = before.length;
    while (k > 0 && isLetter(before[k - 1]!, letters)) k--;
    return k > 0 && before[k - 1] === '\\' && /\\*$/.exec(before.slice(0, k))![0].length % 2 ? before.slice(k) : null;
  };
  /** Whether a command named `label` can be typed where `letters` are the letters: every character of a longer name a
   * letter there (`\\c__fp_…` under `\\ExplSyntaxOn` only, `\\c__socket_x/y` nowhere), a control symbol always. */
  const typeable = (label: string, letters: string) => [...label].length < 2 || [...label].every((c) => isLetter(c, letters));
  /** `name` typed in full, and taking item `i` (the server's, with its snippet) writes nothing more (`\\noindent`: no
   * braces, no load): Enter after it is the key's own new line, not the item. A prefix or a name with arguments takes it. */
  const whole = (i: Completion | undefined | null | false, name: string): boolean => !!i && i.label === name
    && String(i.insertText ?? i.textEdit?.newText ?? i.label) === name && !opensArgument(i) && !i.additionalTextEdits?.length && !i.data?.load;
  /** The one-line description of an item: the lean record's `doc`, else the server item's. */
  const docOf = (i: Completion): string => i.doc ?? i.data?.doc ?? '';
  /** Completion order: how well the item matches first (the exact name, a prefix of the label, a part of it, a part of
   * what it is found by such as a citation's title, the label's characters in order: `m/f` finds `mode/fast`); then the
   * project's own commands, documented ones, internals (`@`, `_`, `:`) last; then the server's order (its own ranking,
   * typos forgiven) and shorter names. Items that match none are dropped. */
  const tier = (i: Completion) => /\(document\)$/.test(i.detail ?? '') ? 0 : /[@_:]/.test(i.label) ? 2 : 1;
  const subsequence = (text: string, typed: string) => { let k = 0; for (const c of text) if (c === typed[k]) k++; return k === typed.length; };
  const closeness = (i: Completion, cased: string) => {
    const typed = cased.toLowerCase(), label = i.label.toLowerCase(), found = (i.filterText ?? '').toLowerCase();
    // one letter typed starts a name: `\\t` is the start of `\\textbf` far more often than the tie accent `\\t`
    return i.label === cased && typed.length > 1 ? -1 : label.startsWith(typed) ? 0 : label.includes(typed) ? 1 : found.includes(typed) ? 2 : subsequence(label, typed) ? 3 : null;
  };
  /** LSP's `sortText` order: by code point, as the server sorts (`~` after digits); `localeCompare` puts `~` first. */
  const byCode = (a: string, b: string) => a < b ? -1 : a > b ? 1 : 0;
  /** `math`: the caret is in math, so math commands come first among equally close ones, text ones after them. */
  // A command of a package the document does not load comes after every name it has. The server ranks some with the
  // loaded ones (`prior`); one only another class has comes last.
  const unloaded = (i: Completion) => i.data?.class ? 2 : i.data?.prior ? 0 : i.additionalTextEdits?.length || /^~/.test(i.sortText ?? '') ? 1 : 0;
  /** The server's rank of a command whatever is typed (tier, the document's uses, the seed of common commands): kept
   * with the item, so a list answered from kept items ranks as the server does; `~` (after digits) where none. */
  const prior = (i: Completion): string => i.data?.prior ?? '~';
  const placed = (i: Completion): string => i.data?.prior ? '' : i.sortText ?? '';
  const cased = (i: Completion, typed: string) => i.label.startsWith(typed) ? 2 : i.label.includes(typed) ? 1 : 0;
  /** Whether `i` holds what is typed only as characters scattered over its label (`\\toprul` in `topfigrule`). */
  const scattered = (i: Completion, typed: string) => closeness(i, typed) === 3;
  /** Whether what is typed is the start of `i`'s label, in its case: the only match a Tab pressed at once may take, any
   * other is a guess the person has to see first (`\\maketitl` is no `\\MakeTitlecase`). */
  const prefixed = (i: Completion, typed: string) => i.label.startsWith(typed);
  const same = (i: Completion, typed: string) => typed.length > 1 && i.label.toLowerCase() === typed.toLowerCase();
  const rank = <T extends Completion>(items: T[], typed: string, math = false): T[] => items
    .map((i) => [i, tier(i) + (math ? (mathItem(i) ? -3 : 3) : 0), closeness(i, typed), same(i, typed)] as const).filter((x) => x[2] !== null)
    // the case typed decides between equally close names: `\\Blind` takes `Blinddocument` before `blinddocument`
    // (scattered letters after every closer name: `\\toprul` takes booktabs' `\\toprule` before the kernel's `\\topfigrule`)
    // (a command's `sortText` was made for the letters typed then: only its prior counts, in a kept list as in the server's)
    .sort((a, b) => +(a[2] === 3) - +(b[2] === 3) || unloaded(a[0]) - unloaded(b[0]) || a[2]! - b[2]! || cased(b[0], typed) - cased(a[0], typed) || +b[3] - +a[3] || a[1] - b[1] || byCode(prior(a[0]), prior(b[0])) || byCode(placed(a[0]), placed(b[0])) || a[0].label.length - b[0].label.length || a[0].label.localeCompare(b[0].label)).map((x) => x[0]);
  /** The kept list of a kind of place: the server's last items there, then the names in force it lacks (no snippet, they
   * add only names). An item asked elsewhere replaces no range here: its text goes in at the cursor's word. The server's
   * order stays (the open environment first in `\\end{`, keys before colours), so its next answer moves nothing; a
   * command's, made for another word, ranks nothing here: `\\emp` takes `emph` before `empty`. */
  const kept = (served: Completion[] | undefined, names: Completion[] | undefined, memo?: Map<string, Completion>) => {
    // (of two rows of a name the first says it: what the text's class lets a call read, before the kernel's own)
    const args = new Map([...names ?? []].reverse().map((n) => [n.label, n.args])), both = [...(served ?? []), ...(names ?? [])].filter(function (this: Set<string>, i) { return !this.has(i.label) && this.add(i.label); }, new Set<string>());
    // what the server said of a name last, else (or where it knew no arguments then) a name in force's snippet from its `args`
    const filled = (i: Completion) => { i = recall(memo, i); const s = (!i.insertText || i.insertText === i.label) && snippet(i.label, args.get(i.label) ?? i.args); return s ? { ...i, insertText: s, insertTextFormat: 2 } : args.get(i.label) != null ? { ...i, args: args.get(i.label) } : i; };
    return served || names ? both.map(({ textEdit, sortText, ...i }) => ({ ...(names ? {} : { sortText }), ...filled(textEdit ? { ...i, insertText: bare({ ...i, textEdit }) } : i), kept: true })) : null;
  };
  /** `items`, those among `was` (the labels an open list shows) first and in its order, the new ones after: a list
   * refreshed under the person's eyes moves none it showed, so the highlighted one stays where it is. */
  const settled = <T extends { label: string }>(items: T[], was?: string[]): T[] => {
    const at = new Map((was ?? []).map((l, k) => [l, k])), old = items.filter((i) => at.has(i.label)).sort((a, b) => at.get(a.label)! - at.get(b.label)!);
    return [...old, ...items.filter((i) => !at.has(i.label))];
  };
  /** The selection of a list refreshed under the person's eyes: the item of the same label, else the first. */
  const reselect = (items: Completion[], label: string | undefined) => Math.max(0, label == null ? 0 : items.findIndex((i) => i.label === label));
  /** The PDF's "you are here" rows of a source line: each SyncTeX row (`{page, l, t, r, d}` in bp, which reaches to the
   * glue at the line's end and the word after it) shrunk to the page words in it (`[page, l, t, r, d, text]`), so the
   * tint hugs the glyphs, not the line box to the margin. A row without words goes. When some rows hold a word the line
   * spells (`spelled`), only those count: a page number the output routine set while the line's box closed (the footer)
   * drops out, and so do the words the line does not spell standing apart at a row's ends (a picture's other node).
   * Rows that overlap become one, so no place is tinted twice. */
  type FollowRow = { page: number; l: number; t: number; r: number; d: number };
  type PageWord = [number, number, number, number, number, string];
  const APART = 6; // bp: wider than an interword space
  const followRows = (rows: FollowRow[], words: PageWord[], spelled: (word: string) => boolean): FollowRow[] => {
    const hugged = rows.map((r) => words.filter((w) => w[0] === r.page && w[4] >= r.t && w[2] <= r.d && w[3] > r.l && w[1] < r.r).sort((a, b) => a[1] - b[1])).filter((ws) => ws.length);
    const own = hugged.filter((ws) => ws.some((w) => spelled(w[5])));
    for (const ws of own) {
      // the unspelled words before the first spelled one and after the last go when a gap sets them apart
      const first = ws.findIndex((w) => spelled(w[5])), last = ws.findLastIndex((w) => spelled(w[5]));
      if (last < ws.length - 1 && ws[last + 1]![1] - ws[last]![3] > APART) ws.splice(last + 1);
      if (first > 0 && ws[first]![1] - ws[first - 1]![3] > APART) ws.splice(0, first);
    }
    const boxes = (own.length ? own : hugged).map((ws) => ({ page: ws[0]![0], l: Math.min(...ws.map((w) => w[1])), t: Math.min(...ws.map((w) => w[2])), r: Math.max(...ws.map((w) => w[3])), d: Math.max(...ws.map((w) => w[4])) }));
    const out: FollowRow[] = [];
    for (const b of boxes) {
      const o = out.find((o) => o.page === b.page && o.l < b.r && b.l < o.r && o.t < b.d && b.t < o.d);
      if (o) Object.assign(o, { l: Math.min(o.l, b.l), t: Math.min(o.t, b.t), r: Math.max(o.r, b.r), d: Math.max(o.d, b.d) });
      else out.push(b);
    }
    return out;
  };
  return { selection, followRows, rowsWin, rowsOf, complete: { rank, scattered, prefixed, kept, remember, recall, shapeOf: argShape, reselect, settled, controlSymbol, lettersAt, isLetter, nameBefore, typeable, whole, snippet, unknown, itemWriting, argumentsLate, bracesLate, mathItem, docOf, plainSnippet, bare, mathWrap, opensArgument, stepsOver, previewOf, glyphSheet, tikzTarget }, loads: { unlanded, lacked }, find: { fuzzy, grep }, tipBag, yaml, history: { historyEvent }, render, RENDER, hue, passes, masterDetail, usesView, fold, SPEC, mix, colorBand, oklch, drawing: { expandStyles, STYLE_DEF, parse, emit, plain, mermaidIn, mermaidOut, mermaidLoss, layout, importMermaid, tipsOf, toMatrix, cellPlaces, toLayer, picOptions, picXf, relocate, relPos, nearestAnchor, anchorAt, tipMarker, shapeSample, shapeList, cycle, gridGap, written, readingName, nextName, STYLE }, forest: forestFns, circuit: { parse: cParse, body: cBody, emit: cEmit }, page: { pageOf, pageBox, textArea, styleNow, taggedNote, pageNodes, numberNodes, numberInForce, headerOf, headerCalls, headerNodes, footSetup, fmtRead, fmtWrite, styleNodes, styleSet, styleEdits }, dev: { traceCsv, stateHtml }, templates: { fill, filled, chosen } };
})();
self.satexViews = satexViews;
