// Refactor plugins (actions.ts registry, category `refactor`): rewrites of the source a right click offers in the
// editor, the PDF and the Typeset view. A float around a picture, a table or an image (and back), math from one
// display to another, a selection to a `\newcommand`. Insert (plugin `insert`): new content at the place clicked or at the caret. Each rewrite is a pure function of the text here (unit-tested in
// tests/refactor.test.mjs); a menu row writes its edits through `ctx.write`: one undo step through the snapshot printer.
export {};
declare global {
  /** A span of the source: `[from, to)` offsets; `env` an environment's name, `head` the end of its `\begin{..}[..]`. */
  type RfSpan = { kind: string; from: number; to: number; env?: string; head?: number; foot?: number };
  type RfMath = RfSpan & { open: string; close: string; body: string };
  /** What `shortcut` reads of a key event. */
  /** Shortcut action. */
  /** One way to write a meaning: `cs` the command it needs defined (none for `$`), the text around the body; `plain`
   * where plain.tex defines it (what a file without a class assumes until its run answers). */
  type Spelling = { cs: string; pre: string; post: string; plain?: true };
  /** Whether command `cs` (no backslash) is defined where a writer writes; `known`: the run said so, not the text's format. */
  type Has = ((cs: string) => boolean) & { known?: boolean };
  type KeyAct = { kind: 'wrap'; cmd: string } | { kind: 'math' } | { kind: 'env'; env: string } | { kind: 'template'; text: string } | { kind: 'run'; name: string };
  type KeyLike = { key: string; code?: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean; isComposing?: boolean };
  /** A thing Insert writes: its text (`\x01` the caret), the float it goes into, the widget opened on it; `flow` a mark in the running text, `tight` a display that may stand inside a paragraph, `before` a mark
   * set before the sentence's end. */
  type InsItem = { kind: string; label: string; group: string; hint?: string; body: string | ((text: string, at: number) => string); wrap?: boolean; widget?: string; tool?: 'draw'; flow?: boolean; tight?: boolean; before?: boolean };
  /** Where Insert goes: the caret (`caret`), a blank place between paragraphs (`place`, PE.blankPlace), the block clicked (its last line `to`). */
  type InsTarget = { caret?: number | null; place?: number | null; block?: { to: number; what: string } | null };
  /** `caret` at the caret; `after` a block of its own after the line ending at `at`; `end` a mark at a paragraph's end. */
  type InsMode = 'caret' | 'after' | 'end';
  /** An `\input`, `\include` or `\subfile` call in `file`: its span, the name written, the project file it reads; `via` the call that read `file`. */
  type RfCall = { file: string; via: RfCall | null; from: number; to: number; cmd: string; arg: string; target: string | null };
  /** A heading (`level` -1: what ends every section, `\end{document}`, `\appendix`) of `file` read through `via`: its command at `at`, its line from `from`, at `flat` in the whole document. */
  type RfHead = { file: string; via: RfCall | null; at: number; from: number; level: number; cmd: string; title: string; flat: number };
  type RfPiece = { file: string; via: RfCall | null; from: number; to: number; flat: number };
  /** The document read from its root with every `\input` in place (refactor.ts `project`). */
  type RfDoc = { texts: Record<string, string>; heads: RfHead[]; pieces: RfPiece[]; size: number };
  type RfPlace = { file: string; via: RfCall | null; off: number };
  type RfSpanIn = { file: string; via: RfCall | null; from: number; to: number };
  /** Edits of several files as one refactoring: per file, new files, files removed; `open` where the caret goes after. */
  type RfPlan = { edits: Record<string, PaEdit[]>; add?: Record<string, string>; remove?: string[]; open?: { file: string; at: number } };
  /** One undo step's edit; `caret` and `open` (the widget's place) are offsets in the text after it. */
  type InsPlan = { edits: PaEdit[]; caret: number; open: number; widget: string | null; tool?: 'draw' };
  interface Window {
    satexRefactor: {
      blank(text: string): string; envs(text: string): RfSpan[]; group(text: string, at: number): number;
      wrapTarget(text: string, at: number, end?: number): (RfSpan & { float: RfSpan | null }) | null;
      wrap(text: string, t: RfSpan, labels: string, alt?: string | null): { edit: PaEdit; caret: number };
      subfloats(text: string, f: RfSpan): boolean; unwrap(text: string, f: RfSpan): { edit: PaEdit; dropped: string[] };
      slug(s: string): string; firstWords(text: string, t: RfSpan): string;
      mathAt(text: string, at: number, end?: number): RfMath | null; rows(body: string): string[]; targets(m: RfMath): string[];
      mathTo(text: string, m: RfMath, to: string): string; mathEdit(text: string, m: RfMath, to: string): PaEdit; needsAms(to: string): boolean;
      pkgEdit(text: string, all: string, pkg: string): { have: true } | { edit: PaEdit } | { line: string };
      matrixAt(text: string, at: number, end?: number): (RfSpan & { grid: boolean; body: string }) | null; matrixTo(text: string, m: RfSpan & { grid: boolean; body: string }, to: string): string;
      extract(text: string, all: string, a: number, b: number, name: string, every: boolean, has?: Has): { edits: PaEdit[] } | { error: string };
      occurrences(text: string, body: string): number[];
      moveOut(text: string, a: number, b: number, name: string, cmd: 'input' | 'include', taken: (file: string) => boolean): { file: string; body: string; edit: PaEdit } | { error: string };
      unbalanced(text: string, a: number, b: number): string | null; defPlace(text: string): number;
      links(text: string): { from: number; to: number; url: [number, number] }[]; linkAt(text: string, at: number | null, url?: string): { from: number; to: number; url: [number, number] } | null;
      moveText(text: string, a: number, b: number, t: number): { edits: PaEdit[]; sel: [number, number] } | { error: string };
      project(texts: Record<string, string>, root: string, dir: string): RfDoc; places(doc: RfDoc, p: number): RfPlace[];
      sectionSpan(doc: RfDoc, i: number): RfSpanIn | null; sectionTo(doc: RfDoc, i: number, p: number): RfPlan | { error: string };
      sectionMove(doc: RfDoc, i: number, by: -1 | 1): RfPlan | { error: string }; headAt(doc: RfDoc, file: string, at: number): number;
      callAt(texts: Record<string, string>, dir: string, file: string, at: number): RfCall | null; inline(texts: Record<string, string>, call: RfCall): RfPlan | { error: string };
      sectionOut(doc: RfDoc, i: number, name: string, taken: (file: string) => boolean, dir?: string): RfPlan | { error: string };
      sectionEnd(doc: RfDoc, i: number): { next: number; end: number };
      resolve(texts: Record<string, string>, dir: string, arg: string): string | null;
      inserts: InsItem[];
      insertSpot(text: string, t: InsTarget, flow: boolean, float?: boolean): { at: number; mode: InsMode } | null;
      insertPlan(text: string, all: string, kind: string, at: number, mode: InsMode): InsPlan | null;
      lineHabit(text: string): number; wrapLine(text: string, at: number, max: number, indent?: boolean): PaEdit | null;
      fontAt(text: string, at: number): { bold: boolean; italic: boolean; family: string; size: string; color?: string };
      formatToggle(text: string, a: number, b: number, cmd: string): { edit: PaEdit; caret: number; anchor: number };
      shortcut(bindings: Record<string, string> | null | undefined, e: KeyLike, mac: boolean): string | null;
      keyAction(spec: string): KeyAct;
      keyEdit(text: string, a: number, b: number, act: KeyAct, has?: Has): { edit: PaEdit; caret: number; anchor?: number } | null;
      mathToggle(text: string, a: number, b: number, has?: Has): { edit: PaEdit; caret: number } | null;
      spell(cs: string, has: Has): Spelling | null; respell(src: string, has: Has): string | null; scope(names: string[] | null | undefined, all: string): Has;
      pieces(text: string, a: number, b: number): [number, number][];
      alphabet(cmd: string, t: string): string;
    };
  }
}
(() => {
  // ---------------------------------------------------------------- reading the source
  /** `text` with its comments blanked (same length): a `%` not escaped to the line's end. */
  const blank = (text: string) => text.replace(/(?<!\\)((?:\\\\)*)%[^\n]*/g, (m, bs: string) => bs + ' '.repeat(m.length - bs.length));
  /** The offset after the group (`{…}` or `[…]`) that opens at `at`, `at` when none opens there. */
  function group(text: string, at: number) {
    const o = text[at], c = o === '{' ? '}' : o === '[' ? ']' : null;
    if (!c) return at;
    let d = 0;
    for (let i = at; i < text.length; i++) {
      if (text[i] === '\\') { i++; continue; }
      if (text[i] === o) d++;
      else if (text[i] === c && --d === 0) return i + 1;
    }
    return at;
  }
  /** Where the braces open at `at` (counted from its paragraph's start) close again: `at` when none is open, null
   * when one never closes. */
  function groupEnd(text: string, at: number): number | null {
    const t = blank(text);
    let d = 0;
    for (let i = t.lastIndexOf('\n\n', at) + 1; i < at; i++) { if (t[i] === '\\') i++; else if (t[i] === '{') d++; else if (t[i] === '}') d--; }
    for (let i = at; d > 0 && i < t.length; i++) { if (t[i] === '\\') i++; else if (t[i] === '{') d++; else if (t[i] === '}' && --d === 0) return i + 1; }
    return d > 0 ? null : at;
  }
  /** Every `\begin{e}…\end{e}` pair, inner ones first: `head` after the `\begin{e}` and its options, `foot` at `\end`. */
  function envs(text: string): RfSpan[] {
    const t = blank(text), open: [string, number, number][] = [], out: RfSpan[] = [];
    for (const m of t.matchAll(/\\(begin|end)\s*\{([^}]*)\}/g)) {
      if (m[1] === 'begin') {
        let h = m.index! + m[0].length;
        if (t[h] === '[') h = group(t, h);
        open.push([m[2]!, m.index!, h]);
        continue;
      }
      const k = open.map(([e]) => e).lastIndexOf(m[2]!);
      if (k < 0) continue;
      const [env, from, head] = open.splice(k)[0]!;
      out.push({ kind: 'env', env, from, head, foot: m.index!, to: m.index! + m[0].length });
    }
    return out;
  }
  const lineStart = (text: string, at: number) => text.lastIndexOf('\n', at - 1) + 1;
  const lineEnd = (text: string, at: number) => { const e = text.indexOf('\n', at); return e < 0 ? text.length : e; };
  const indentAt = (text: string, at: number) => /^[ \t]*/.exec(text.slice(lineStart(text, at)))![0];
  /** The innermost of `spans` around `at`, else the first that starts in `[at, end]`. */
  const pick = <T extends RfSpan>(spans: T[], at: number, end: number) =>
    spans.filter((s) => s.from <= at && at < s.to).sort((a, b) => (a.to - a.from) - (b.to - b.from))[0] ?? spans.filter((s) => s.from >= at && s.from <= end).sort((a, b) => a.from - b.from)[0] ?? null;

  // ---------------------------------------------------------------- floats
  const WRAP = /^(?:tikzpicture|tabular\*?|tabularx|tabulary|forest)$/, FLOAT = /^(?:figure|table)\*?$/;
  /** What a float would hold at `at` (or first in `[at, end]`): a picture, a tabular, a forest tree, an
   * `\includegraphics`; `kind` the float it goes into, `float` the one around it already. */
  function wrapTarget(text: string, at: number, end = at) {
    const all = envs(text), t = blank(text);
    const gfx: RfSpan[] = [...t.matchAll(/\\includegraphics\s*(?=[[{])/g)].map((m) => { let e = m.index! + m[0].length; if (t[e] === '[') e = group(t, e); return { kind: 'figure', env: 'includegraphics', from: m.index!, to: group(t, e) }; });
    const own = pick([...all.filter((e) => WRAP.test(e.env!)).map((e) => ({ ...e, kind: /^tab/.test(e.env!) ? 'table' : 'figure' })), ...gfx], at, end);
    // the picture inside a float is the float's own, never a new float's
    const float = (own ? all.filter((f) => FLOAT.test(f.env!) && f.from <= own.from && own.to <= f.to) : all.filter((f) => FLOAT.test(f.env!) && f.from <= at && at < f.to)).sort((a, b) => (a.to - a.from) - (b.to - b.from))[0] ?? null;
    if (!own) return float && { kind: float.env!.replace(/\*$/, ''), from: float.from, to: float.to, float };
    return { ...own, float };
  }
  /** A label's slug: the first three words, lowercase, ASCII letters and digits joined by `-`. */
  const slug = (s: string) => s.replace(/\\[A-Za-z@]+\*?/g, ' ').normalize('NFKD').replace(/[^\w\s-]|_/g, '').toLowerCase().split(/[\s-]+/).filter(Boolean).slice(0, 3).join('-');
  /** The words a float's label and alt text come from: a node's text, a table's first cell, a tree's root, an image's file name. */
  function firstWords(text: string, t: RfSpan) {
    const s = text.slice(t.head ?? t.from, t.foot ?? t.to);
    if (t.env === 'includegraphics') return (/\{([^{}]*)\}\s*$/.exec(s)?.[1] ?? '').split('/').pop()!.replace(/\.\w+$/, '').replace(/[_-]+/g, ' ');
    if (t.env === 'tikzpicture') return /\\node\b[^;]*?\{((?:[^{}]|\{[^{}]*\})*)\}\s*;/.exec(s)?.[1] ?? '';
    if (t.env === 'forest') return /\[\s*([^[\]{,]*)/.exec(s)?.[1] ?? '';
    return s.replace(/^\s*\{[^}]*\}/, '').split(/&|\\\\/)[0] ?? '';
  }
  /** Lines `[a, b)` of the span when nothing else stands on them, else the span alone. */
  const ownLines = (text: string, from: number, to: number) => {
    const a = lineStart(text, from), b = lineEnd(text, to);
    return text.slice(a, from).trim() || text.slice(to, b).trim() ? null : [a, b] as const;
  };
  /** `t` in a float (`figure`, `table` for a tabular): centred, the caption empty with the caret in it, a label from
   * its first words not among `labels` (the document's text). An image gets `alt=` (tagging) when it has none. */
  function wrap(text: string, t: RfSpan, labels: string, alt: string | null = null) {
    const lines = ownLines(text, t.from, t.to), ind = indentAt(text, t.from), env = t.kind === 'table' ? 'table' : 'figure';
    let body = lines ? text.slice(lines[0], lines[1]) : text.slice(t.from, t.to);
    if (t.env === 'includegraphics' && alt != null && !/\balt\s*=/.test(body)) {
      const k = body.indexOf('\\includegraphics') + 16, opt = /^\s*\[/.test(body.slice(k)) ? body.indexOf('[', k) : -1, a = `alt={${alt.replace(/[{}]/g, '')}}`;
      body = opt >= 0 ? `${body.slice(0, group(body, opt) - 1).replace(/\s*$/, '')}, ${a}${body.slice(group(body, opt) - 1)}` : `${body.slice(0, k)}[${a}]${body.slice(k)}`;
    }
    const own = (lines ? body : `${ind}${body}`).split('\n').map((l) => l.trim() ? `  ${l}` : l).join('\n');
    const base = `${env === 'table' ? 'tab' : 'fig'}:${slug(firstWords(text, t)) || (t.env === 'tikzpicture' ? 'picture' : env)}`;
    let label = base;
    for (let k = 2; new RegExp(`\\\\label\\s*\\{${label.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\}`).test(labels); k++) label = `${base}-${k}`;
    const cap = `${ind}  \\caption{`, tail = `}\n${ind}  \\label{${label}}`;
    const head = `${ind}\\begin{${env}}[htbp]\n${ind}  \\centering\n`;
    const now = env === 'table' ? `${head}${cap}${tail}\n${own}\n${ind}\\end{${env}}` : `${head}${own}\n${cap}${tail}\n${ind}\\end{${env}}`;
    const from = lines ? lines[0] : t.from, to = lines ? lines[1] : t.to;
    // a float that shares its line with text stands on lines of its own
    const pre = lines || !text.slice(lineStart(text, from), from).trim() ? '' : '\n', post = lines || !text.slice(to, lineEnd(text, to)).trim() ? '' : '\n';
    const out = `${pre}${now}${post}`;
    // the spaces at the line break go with it
    const a = pre ? from - /[ \t]*$/.exec(text.slice(0, from))![0].length : from, b = post ? to + /^[ \t]*/.exec(text.slice(to))![0].length : to;
    return { edit: { from: a, to: b, now: out }, caret: a + out.indexOf(cap) + cap.length };
  }
  /** Whether float `f` holds `subfigure`s or `subtable`s (subcaption): they and their captions work in a float only. */
  const subfloats = (text: string, f: RfSpan) => envs(text).some((e) => e.from > f.from && e.to < f.to && /^sub(figure|table)\*?$/.test(e.env!));
  /** Float `f` removed, its content kept one level out: its `\centering`, `\caption` and `\label` go (`dropped` names them). */
  function unwrap(text: string, f: RfSpan) {
    const b = blank(text), dropped: string[] = [], cuts: [number, number][] = [];
    // the float's own commands: those not inside an environment of its content
    const inner = envs(text).filter((e) => e.from > f.from && e.to < f.to);
    const top = (i: number) => !inner.some((e) => e.from < i && i < e.to);
    const sp = (e: number) => e + /^[ \t]*/.exec(b.slice(e))![0].length;
    for (const m of b.slice(0, f.foot).matchAll(/\\(centering|caption|label)(?![A-Za-z@])/g)) {
      if (m.index! < f.head! || !top(m.index!)) continue;
      let e = sp(m.index! + m[0].length);
      if (m[1] !== 'centering') { if (b[e] === '[') e = sp(group(b, e)); e = group(b, e); }
      if (m[1] !== 'centering') dropped.push(text.slice(m.index!, e).trim());
      cuts.push([m.index!, e]);
    }
    let body = '', at = f.head!;
    for (const [x, y] of cuts) { body += text.slice(at, x); at = y; }
    body += text.slice(at, f.foot);
    const ind = indentAt(text, f.from), lines = body.split('\n').filter((l, i, all) => l.trim() || (i > 0 && i < all.length - 1 && all[i - 1]!.trim() && all[i + 1]?.trim()));
    const own = lines.map((l) => l.startsWith(`${ind}  `) ? ind + l.slice(ind.length + 2) : l).join('\n');
    const span = ownLines(text, f.from, f.to);
    return { edit: span ? { from: span[0], to: span[1], now: own } : { from: f.from, to: f.to, now: own.trim() }, dropped };
  }

  // ---------------------------------------------------------------- math
  const DELIMS: Record<string, string> = { '\\(': '\\)', '\\[': '\\]', $$: '$$', $: '$' };
  /** The math around `at` (or first in `[at, end]`): `\(…\)`, `$…$`, `\[…\]`, `$$…$$` or a display environment. */
  function mathAt(text: string, at: number, end = at): RfMath | null {
    const t = blank(text), spans: RfMath[] = [];
    // an environment that takes an argument (`alignat{2}`) is not rewritten
    for (const e of envs(text)) {
      if (!self.satexEnv.display(e.env!) || text[e.head!] === '{') continue;
      const open = text.slice(e.from, e.head), close = text.slice(e.foot, e.to);
      spans.push({ ...e, open, close, body: text.slice(e.head, e.foot) });
    }
    let open: [string, number] | null = null;
    for (const m of t.matchAll(/\\begin\s*\{([^}]*)\}|\\end\s*\{([^}]*)\}|\\[[\]()]|\\.|\$\$|\$/g)) {
      const s = m[0];
      if (s.length === 2 && s[0] === '\\' && !'[]()'.includes(s[1]!)) continue;
      if (s[1] === 'b' || s[1] === 'e') continue;
      if (open && DELIMS[open[0]] === s) { spans.push({ kind: open[0] === '\\(' || open[0] === '$' ? 'inline' : 'display', from: open[1], to: m.index! + s.length, open: open[0], close: s, body: text.slice(open[1] + open[0].length, m.index!) }); open = null; }
      else if (!open && s in DELIMS) open = [s, m.index!];
    }
    return pick(spans, at, end);
  }
  /** Where a body splits at the top level (outside groups and environments), by `sep` (`\\` or `&`): the offsets. */
  function tops(body: string, sep: RegExp) {
    const b = blank(body), at: [number, number][] = [];
    let d = 0;
    const whole = new RegExp(`^(?:${sep.source})$`);
    // the separator before `\\.`: a relation `\le` is one, an escaped `\&` none
    for (const m of b.matchAll(new RegExp(`\\\\begin\\s*\\{[^}]*\\}|\\\\end\\s*\\{[^}]*\\}|${sep.source}|\\\\\\\\|\\\\.|[{}]`, 'g'))) {
      const s = m[0];
      if (s === '{' || s.startsWith('\\begin')) d++;
      else if (s === '}' || s.startsWith('\\end')) d--;
      else if (d === 0 && whole.test(s)) at.push([m.index!, m.index! + s.length]);
    }
    return at;
  }
  const ROW = /\\\\(?:\s*\[[^\]]*\])?/;
  /** A body's rows: split at its top-level `\\`. */
  const rows = (body: string) => { const out: string[] = []; let at = 0; for (const [a, b] of tops(body, ROW)) { out.push(body.slice(at, a)); at = b; } out.push(body.slice(at)); return out.filter((r, i, all) => i < all.length - 1 || r.trim()); };
  const REL = /=|<|>|\\(?:le|leq|ge|geq|ne|neq|approx|equiv|sim|simeq|cong|propto|leqslant|geqslant|ll|gg|subset|subseteq|supset|supseteq|in|to|mapsto|Rightarrow|Leftarrow|iff|implies|coloneqq|eqqcolon)(?![A-Za-z])/;
  const ALIGNED = /^(?:align|flalign)\*?$/;
  const kindOf = (m: RfMath) => m.kind === 'env' ? m.env! : m.kind;
  /** The forms math `m` can take: one row also inline and as an equation, several rows the environments of rows; an
   * unnumbered form only without a `\label` (its references would go). */
  function targets(m: RfMath) {
    const n = rows(m.body).length, labelled = /\\label\s*\{/.test(m.body);
    const all = n > 1 ? ['align', 'align*', 'gather', 'gather*', 'multline', 'multline*'] : ['inline', 'display', 'equation', 'equation*', 'align', 'align*'];
    return all.filter((t) => t !== kindOf(m) && !(labelled && (t.endsWith('*') || t === 'inline' || t === 'display')) && !(t === 'inline' && /\n\s*\n/.test(m.body)));
  }
  /** The edit that writes math `m` as form `to`: an environment out of a line of text takes the spaces around it. */
  function mathEdit(text: string, m: RfMath, to: string): PaEdit {
    const now = mathTo(text, m, to), a = now.startsWith('\n') ? m.from - /[ \t]*$/.exec(text.slice(0, m.from))![0].length : m.from;
    const b = now.endsWith('\n' + indentAt(text, m.from)) && m.kind === 'inline' ? m.to + /^[ \t]*/.exec(text.slice(m.to))![0].length : m.to;
    return { from: a, to: b, now };
  }
  const needsAms = (to: string) => /^(?:align|gather|multline|flalign)\*?$|^equation\*$|^[pbBvV]matrix$|^cases$|^text$/.test(to);
  /** Math `m` as form `to`: the body kept, `&` before each row's first top-level relation into `align`, the `&` out of it. */
  function mathTo(text: string, m: RfMath, to: string) {
    let body = m.body;
    const amp = (s: string) => tops(s, /&/);
    if (ALIGNED.test(to) && !ALIGNED.test(kindOf(m))) {
      let out = '', at = 0;
      for (const [a, b] of [...tops(body, ROW), [body.length, body.length] as [number, number]]) {
        const row = body.slice(at, a);
        const rel = amp(row).length ? null : tops(row, REL)[0];
        out += rel ? `${row.slice(0, rel[0])}&${row.slice(rel[0])}` : row;
        out += body.slice(a, b);
        at = b;
      }
      body = out;
    } else if (!ALIGNED.test(to) && ALIGNED.test(kindOf(m))) {
      for (const [a, b] of amp(body).reverse()) body = body.slice(0, a) + body.slice(b);
    }
    const ind = indentAt(text, m.from);
    if (to === 'inline') return `\\(${body.trim().replace(/\s+/g, ' ')}\\)`;
    if (to === 'display') return `\\[${body}\\]`;
    const own = /\n[ \t]*$/.test(body) ? body : `\n${ind}  ${body.trim()}\n${ind}`;
    const pre = m.kind === 'inline' && text.slice(lineStart(text, m.from), m.from).trim() ? `\n${ind}` : '';
    const post = m.kind === 'inline' && text.slice(m.to, lineEnd(text, m.to)).trim() ? `\n${ind}` : '';
    return `${pre}\\begin{${to}}${own}\\end{${to}}${post}`;
  }
  /** How to have package `pkg` loaded: the one printer's answer (actions.ts `load`). */
  const pkgEdit = (text: string, all: string, pkg: string) => self.satexPageActions.load(text, all, pkg, false);
  const MATRIX = /^(?:[pbBvV]?matrix|array|cases)$/;
  /** The matrix around `at`: an environment of rows, or a display's body of rows and columns without one (`grid`). */
  function matrixAt(text: string, at: number, end = at) {
    const own = pick(envs(text).filter((e) => MATRIX.test(e.env!)), at, end);
    if (own) { let h = own.head!; if (own.env === 'array') h = group(text, text.slice(h).match(/^\s*/)![0].length + h); return { ...own, head: h, grid: false, body: text.slice(h, own.foot) }; }
    const m = mathAt(text, at, end);
    if (!m || m.kind === 'inline' || ALIGNED.test(kindOf(m)) || rows(m.body).length < 2 || !tops(m.body, /&/).length) return null;
    return { kind: 'grid', from: m.from + m.open.length, to: m.to - m.close.length, head: m.from + m.open.length, foot: m.to - m.close.length, grid: true, body: m.body };
  }
  /** Matrix `m` as environment `to`; `array` gets one centred column per column of its widest row. */
  function matrixTo(text: string, m: RfSpan & { grid: boolean; body: string }, to: string) {
    const cols = Math.max(...rows(m.body).map((r) => tops(r, /&/).length + 1));
    const open = `\\begin{${to}}${to === 'array' ? `{${'c'.repeat(cols)}}` : ''}`;
    if (!m.grid) return `${open}${m.body}\\end{${to}}`;
    const ind = indentAt(text, m.from), body = /^\s*\n/.test(m.body) ? m.body.replace(/\s*$/, '') : ` ${m.body.trim()}`;
    return `\n${ind}  ${open}${body}\n${ind}  \\end{${to}}\n${ind}`;
  }

  // ---------------------------------------------------------------- extract to \newcommand
  /** The offsets where `body` stands in `text` outside comments. */
  const occurrences = (text: string, body: string) => { const b = blank(text), out: number[] = []; if (!body) return out; for (let i = b.indexOf(body); i >= 0; i = b.indexOf(body, i + body.length)) if (text.startsWith(body, i)) out.push(i); return out; };
  /** Where a new definition goes: after the preamble's last definition or package, a file without one at its top. */
  function defPlace(text: string) {
    const end = /\\begin\s*\{document\}/.exec(text)?.index ?? -1, pre = blank(end < 0 ? '' : text.slice(0, end));
    const last = [...pre.matchAll(/^[^\n]*\\(?:usepackage|documentclass|(?:re)?newcommand|providecommand|DeclareMathOperator|NewDocumentCommand|def)\b[^\n]*\n/gm)].at(-1);
    return end < 0 ? (/^(?:[ \t]*%[^\n]*\n)*/.exec(text)![0].length) : last ? last.index! + last[0].length : end;
  }
  /** `\newcommand{\name}{…}` of the text at `[a, b)`, in the preamble after its last definition or package (a file without
   * one: at its top), the selection (`every`: each place the text stands) written as `\name`. */
  function extract(text: string, all: string, a: number, b: number, name: string, every: boolean, has: Has = scope(null, all)) {
    const body = text.slice(a, b), def = spell('newcommand', has);
    if (!/^[A-Za-z]+$/.test(name)) return { error: 'A command name is letters only' };
    if (new RegExp(`\\\\${name}(?![A-Za-z])`).test(blank(all)) || ['begin', 'end', 'par', 'relax', 'def', 'item', 'label', 'ref', 'cite', 'section', 'text', 'emph'].includes(name) || has.known && has(name)) return { error: `\\${name} is used already: pick another name` };
    if (!body.trim()) return { error: 'Select the text the command stands for' };
    if (group(`{${body}}`, 0) !== body.length + 2 || /(?<!\\)#/.test(body)) return { error: 'The selection must be balanced braces without #' };
    const end = /\\begin\s*\{document\}/.exec(text)?.index ?? -1, top = defPlace(text);
    const use = (at: number) => `\\${name}${/^[A-Za-z\s]/.test(text.slice(at, at + 1)) ? '{}' : ''}`;
    const sites = every ? occurrences(text, body).filter((i) => i >= top || end < 0) : [a];
    if (!sites.includes(a)) sites.push(a);
    return { edits: [{ from: top, to: top, now: def?.cs === 'def' ? `\\def\\${name}{${body}}\n` : `\\newcommand{\\${name}}{${body}}\n` }, ...sites.map((i) => ({ from: i, to: i + body.length, now: use(i + body.length) }))] };
  }
  /** The text at `[a, b)` as the file `name`(.tex), read in its place by `\input` or `\include`. */
  function moveOut(text: string, a: number, b: number, name: string, cmd: 'input' | 'include', taken: (file: string) => boolean) {
    const stem = name.trim().replace(/\.tex$/, ''), file = `${stem}.tex`, body = text.slice(a, b), code = blank(body);
    if (!/^(?!\/)(?:(?!\.\.?\/)[\w.-]+\/)*[\w-][\w.-]*$/.test(stem)) return { error: 'A file name inside the project: letters, digits, - _ . and /' };
    if (taken(file)) return { error: `${file} is already in the project: pick another name` };
    if (!body.trim()) return { error: 'Select the text to move' };
    if (/\\(?:documentclass|(?:begin|end)\s*\{document\})/.test(code)) return { error: 'The document\'s class and body stay in this file' };
    const bad = unbalanced(text, a, b);
    if (bad) return { error: bad };
    // ends inside a line: `%` keeps the file's last line end from becoming a space
    const ends = body.endsWith('\n'), mid = !ends && b < text.length && text[b] !== '\n';
    return { file, body: ends ? body : `${body}${mid ? '%' : ''}\n`, edit: { from: a, to: b, now: `\\${cmd}{${stem}}${ends ? '\n' : ''}` } };
  }
  /** Why `[a, b)` cannot leave its place as a whole: an environment or brace group cut, inside verbatim; null when it can. */
  function unbalanced(text: string, a: number, b: number): string | null {
    const code = blank(text.slice(a, b)), open: string[] = [];
    const whole = [...code.matchAll(/\\(begin|end)\s*\{([^}]*)\}/g)].every((m) => m[1] === 'begin' ? open.push(m[2]!) : open.pop() === m[2]);
    if (!whole || open.length || group(`{${code}}`, 0) !== code.length + 2) return 'The selection must hold whole environments and balanced braces';
    if ((code.match(/(?<!\\)\$/g)?.length ?? 0) % 2) return 'The selection must hold whole formulas';
    const around = envs(text).find((e) => e.from < a && e.to > b && self.satexEnv.verbatim(e.env ?? ''));
    return around ? `Inside ${around.env} the text is printed as it stands` : null;
  }
  // ---------------------------------------------------------------- moving text
  const SPACE = /[ \t]/, WORD = /[\p{L}\p{N}]/u;
  /** Whole lines `body` written between `before` and `after`, a blank line on each side (`tight`: none, as lines of `\input`): the text that goes in and the length before `body`. */
  function block(before: string, body: string, after: string, tight = false) {
    const pre = !before.trim() ? '' : !before.endsWith('\n') ? (tight ? '\n' : '\n\n') : tight || /\n[ \t]*\n$/.test(before) ? '' : '\n';
    const b = !after.trim() ? body.replace(/\s*$/, '\n') : body.endsWith('\n') ? body : `${body}\n`, post = tight || !after.trim() || /^[ \t]*\n/.test(after) || /\n[ \t]*\n$/.test(b) ? '' : '\n';
    return { pre: pre.length, now: pre + b + post };
  }
  /** The text at `[a, b)` moved to offset `t` (a drag on the pages): words and sentences keep one space between
   * them; whole lines go as a paragraph to the nearer edge of the paragraph at `t`. `sel`: the moved text after it. */
  function moveText(text: string, a: number, b: number, t: number): { edits: PaEdit[]; sel: [number, number] } | { error: string } {
    while (a < b && /\s/.test(text[a]!)) a++;
    while (b > a && /\s/.test(text[b - 1]!)) b--;
    if (a >= b) return { error: 'Select the text to move' };
    const bad = unbalanced(text, a, b);
    if (bad) return { error: bad };
    const inVerbatim = envs(text).some((e) => self.satexEnv.verbatim(e.env ?? '') && e.head! <= t && t <= e.foot!);
    if (inVerbatim) return { error: 'Not into verbatim text' };
    const la = lineStart(text, a), lb = lineEnd(text, b);
    if (!text.slice(la, a).trim() && !text.slice(b, lb).trim()) {
      // whole lines: they and one blank line beside them go; they land at the nearer edge of the paragraph at `t`
      let from = la, to = Math.min(text.length, lb + 1);
      const gap = /^[ \t]*\n/.exec(text.slice(to))?.[0], g = !gap && /\n[ \t]*\n$/.exec(text.slice(0, from));
      if (gap) to += gap.length; else if (g) from -= g[0].length - 1;
      const isBlank = (i: number) => !text.slice(lineStart(text, i), lineEnd(text, i)).trim();
      let ps = lineStart(text, t), pe = lineEnd(text, t);
      while (!isBlank(t) && ps > 0 && !isBlank(ps - 1)) ps = lineStart(text, ps - 1);
      while (!isBlank(t) && pe < text.length && !isBlank(pe + 1)) pe = lineEnd(text, pe + 1);
      const at = isBlank(t) || t - ps <= pe - t ? ps : Math.min(text.length, pe + 1);
      if (at >= from && at <= to) return { error: 'Drop it outside the selection' };
      const body = text.slice(la, lb).replace(/\s+$/, ''), r = block(at === to ? text.slice(0, from) : text.slice(0, at), body, at === from ? text.slice(to) : text.slice(at));
      const s0 = (at > to ? at - (to - from) : at) + r.pre;
      return { edits: [{ from, to, now: '' }, { from: at, to: at, now: r.now }], sel: [s0, s0 + body.length] };
    }
    // a word or sentence: a word edge at `t`, one space kept on each side
    if (WORD.test(text[t - 1] ?? '') && WORD.test(text[t] ?? '')) { let l = t, r = t; while (WORD.test(text[l - 1] ?? '')) l--; while (WORD.test(text[r] ?? '')) r++; t = t - l <= r - t ? l : r; }
    if (t >= a && t <= b) return { error: 'Drop it outside the selection' };
    let from = a, to = b;
    const L = text[a - 1] ?? '\n', R = text[b] ?? '\n';
    if (SPACE.test(R) && (SPACE.test(L) || L === '\n')) to++;
    else if (SPACE.test(L) && /[\s.,;:!?)\]}]/.test(R)) from--;
    const piece = text.slice(a, b), before = text[t - 1] ?? '\n', after = text[t] ?? '\n';
    const lead = !/[\s({[]/.test(before), tail = !lead && !/[\s.,;:!?)\]}]/.test(after);
    const now = `${lead ? ' ' : ''}${piece}${tail ? ' ' : ''}`, s0 = (t >= to ? t - (to - from) : t) + (lead ? 1 : 0);
    return { edits: [{ from, to, now: '' }, { from: t, to: t, now }], sel: [s0, s0 + piece.length] };
  }
  // ---------------------------------------------------------------- the project: files read by \input, sections across them
  const LEVEL: Record<string, number> = { part: 0, chapter: 1, section: 2, subsection: 3, subsubsection: 4, paragraph: 5, subparagraph: 6 };
  const HEAD = /\\(part|chapter|(?:sub){0,2}section|(?:sub)?paragraph)\*?\s*(?:\[[^\]]*\])?\s*(?=\{)/g;
  /** What ends every section: the document's end, the appendix, the bibliography, the back matter. */
  const STOP = /\\(?:end\s*\{document\}|appendix\b|backmatter\b|bibliography\s*\{|printbibliography\b|begin\s*\{thebibliography\}|printindex\b)/g;
  const CALL = /\\(input|include|subfile)\s*\{([^{}]*)\}/g;
  /** The project file `\input{arg}` reads: from the root's folder (`dir`), `.tex` added. */
  const resolve = (texts: Record<string, string>, dir: string, arg: string) => { const n = arg.trim().replace(/^\.\//, ''); return [dir + n, `${dir + n}.tex`, n, `${n}.tex`].find((f) => f in texts) ?? null; };
  /** The `\input`, `\include` or `\subfile` call on the line of `at` (or around it). */
  function callAt(texts: Record<string, string>, dir: string, file: string, at: number): RfCall | null {
    const text = texts[file] ?? '', a = lineStart(text, at), cs = [...blank(text).slice(a, lineEnd(text, at)).matchAll(CALL)]
      .map((m): RfCall => ({ file, via: null, from: a + m.index!, to: a + m.index! + m[0].length, cmd: m[1]!, arg: m[2]!.trim(), target: resolve(texts, dir, m[2]!) }));
    return cs.find((c) => c.from <= at && at <= c.to) ?? cs[0] ?? null;
  }
  /** `text` with its comments, verbatim environments and inline verbatim (`\verb|…|`, `\lstinline`) blanked, same length. */
  function verbless(text: string) {
    let t = blank(text.replace(/\\(?:verb\*?|lstinline(?:\[[^\]\n]*\])?|mintinline\{[^}\n]*\})([^\sA-Za-z{])(.*?)\1/g, (m, _d, body: string) => m.slice(0, m.length - body.length - 1) + ' '.repeat(body.length) + m.slice(-1)));
    for (const e of envs(text)) {
      if (!self.satexEnv.verbatim(e.env ?? '')) continue;
      t = t.slice(0, e.head!) + t.slice(e.head!, e.foot!).replace(/[^\n]/g, ' ') + t.slice(e.foot!);
    }
    return t;
  }
  /** The document from `root` with every `\input` read in place: its headings in reading order and the pieces of
   * files it is made of, each at its offset `flat` in the whole. */
  function project(texts: Record<string, string>, root: string, dir: string): RfDoc {
    const heads: RfHead[] = [], pieces: RfPiece[] = [];
    let flat = 0;
    const walk = (file: string, via: RfCall | null, chain: string[]) => {
      const text = texts[file] ?? '', code = verbless(text);
      const hs = [...[...code.matchAll(HEAD)].map((m) => { const o = m.index! + m[0].length, ls = lineStart(text, m.index!);
        return { at: m.index!, from: code.slice(ls, m.index!).trim() ? m.index! : ls, level: LEVEL[m[1]!]!, cmd: m[1]!, title: text.slice(o + 1, group(text, o) - 1).trim() }; }),
        ...[...code.matchAll(STOP)].map((m) => { const ls = lineStart(text, m.index!); return { at: m.index!, from: code.slice(ls, m.index!).trim() ? m.index! : ls, level: -1, cmd: 'end', title: '' }; })].sort((x, y) => x.at - y.at);
      let pos = 0;
      const take = (to: number) => {
        pieces.push({ file, via, from: pos, to, flat });
        for (const h of hs) if (h.at >= pos && h.at < to) heads.push({ ...h, file, via, flat: flat + Math.max(h.from, pos) - pos });
        flat += to - pos;
      };
      for (const m of code.matchAll(CALL)) {
        take(m.index!);
        const call: RfCall = { file, via, from: m.index!, to: m.index! + m[0].length, cmd: m[1]!, arg: m[2]!.trim(), target: resolve(texts, dir, m[2]!) };
        if (call.target && !chain.includes(call.target) && chain.length < 16) walk(call.target, call, [...chain, call.target]);
        pos = call.to;
      }
      take(text.length);
    };
    walk(root, null, [root]);
    return { texts, heads, pieces, size: flat };
  }
  /** The places of the files that flat offset `p` stands at: in the piece there, then out at the `\input` line that reads
   * a file with nothing before (or after) it, and at a file's end where only blank text follows. */
  function places(doc: RfDoc, p: number): RfPlace[] {
    const out: RfPlace[] = [], add = (c: RfPlace) => { if (!out.some((o) => o.file === c.file && o.via === c.via && o.off === c.off)) out.push(c); };
    for (const q of doc.pieces) if (q.flat <= p && p <= q.flat + q.to - q.from) add({ file: q.file, via: q.via, off: q.from + p - q.flat });
    for (let i = 0; i < out.length; i++) {
      const c = out[i]!, text = doc.texts[c.file] ?? '', code = blank(text);
      if (!code.slice(c.off).trim() && c.off < text.length) add({ ...c, off: text.length });
      const v = c.via;
      if (!v) continue;
      const up = doc.texts[v.file] ?? '', ucode = blank(up);
      if (!code.slice(0, c.off).trim()) { const ls = lineStart(up, v.from); add({ file: v.file, via: v.via, off: ucode.slice(ls, v.from).trim() ? v.from : ls }); }
      if (!code.slice(c.off).trim()) { const le = lineEnd(up, v.to); add({ file: v.file, via: v.via, off: ucode.slice(v.to, le).trim() ? v.to : Math.min(up.length, le + 1) }); }
    }
    return out;
  }
  /** Flat offset `p` moved back over blank text (spaces, comments, line ends). */
  function back(doc: RfDoc, p: number) {
    for (let k = doc.pieces.length - 1; k >= 0; k--) {
      const q = doc.pieces[k]!;
      if (q.flat >= p) continue;
      const code = blank(doc.texts[q.file] ?? '').slice(q.from, Math.min(q.to, q.from + p - q.flat)), kept = code.replace(/\s+$/, '').length;
      if (kept) return q.flat + kept;
      p = q.flat;
    }
    return p;
  }
  /** Section `i`'s headings index range end (the next heading of its level or higher) and its flat end. */
  const sectionEnd = (doc: RfDoc, i: number) => { let j = i + 1; while (j < doc.heads.length && doc.heads[j]!.level > doc.heads[i]!.level) j++; return { next: j, end: j < doc.heads.length ? doc.heads[j]!.flat : doc.size }; };
  /** Section `i` (its heading up to the next of its level or higher) as one span of one file: inside a file, else the
   * `\input` lines of the files it is made of; null when it ends inside another file than it starts. */
  function sectionSpan(doc: RfDoc, i: number): RfSpanIn | null {
    const h = doc.heads[i];
    if (!h || h.level < 0) return null;
    const { end } = sectionEnd(doc, i), S = places(doc, h.flat);
    for (const E of [places(doc, end), places(doc, back(doc, end))]) for (const s of S) {
      const e = Math.max(...E.filter((x) => x.file === s.file && x.via === s.via && x.off >= s.off).map((x) => x.off));
      if (e >= 0) return { file: s.file, via: s.via, from: s.off, to: e };
    }
    return null;
  }
  /** The place in the files for flat offset `p`, the one in `like`'s file first. */
  function placeAt(doc: RfDoc, p: number, like: RfSpanIn): RfPlace | null {
    const all = [...places(doc, p), ...places(doc, back(doc, p))], last = (ok: (c: RfPlace) => boolean) => all.filter(ok).sort((a, b) => b.off - a.off)[0];
    return last((c) => c.file === like.file && c.via === like.via) ?? last((c) => c.file === like.file) ?? all[0] ?? null;
  }
  /** Section `i` moved to flat offset `p` (a heading's start, a section's end): one cut and one insert, in one file or
   * two, a blank line kept on each side. */
  function sectionTo(doc: RfDoc, i: number, p: number): RfPlan | { error: string } {
    const sp = sectionSpan(doc, i), h = doc.heads[i]!;
    if (!sp) return { error: `${h.title || 'This section'} ends in another file than it starts` };
    const { end } = sectionEnd(doc, i);
    if (p >= h.flat && p <= end) return { error: 'Already there' };
    const c = placeAt(doc, p, sp);
    if (!c) return { error: 'No place in the files there' };
    const src = doc.texts[sp.file]!, T = doc.texts[c.file]!, same = c.file === sp.file;
    if (same && c.off > sp.from && c.off < sp.to) return { error: 'Already there' };
    // a blank line around it where one stood before it (the next section's own blank line goes with it)
    const tight = !!src.slice(0, sp.from).trim() && !/\n[ \t]*\n$/.test(src.slice(0, sp.from));
    const chunk = src.slice(sp.from, sp.to), r = block(same && c.off === sp.to ? T.slice(0, sp.from) : T.slice(0, c.off), chunk, same && c.off === sp.from ? T.slice(sp.to) : T.slice(c.off), tight);
    // the file's last section gone: the blank line before it goes too
    const keep = src.slice(0, sp.from).replace(/\s+$/, '').length, from = !src.slice(sp.to).trim() && keep && !(same && c.off === sp.from) ? keep + 1 : sp.from;
    const edits: Record<string, PaEdit[]> = { [sp.file]: [{ from, to: sp.to, now: '' }] };
    (edits[c.file] ??= []).push({ from: c.off, to: c.off, now: r.now });
    const at = (same && c.off > sp.to ? c.off - (sp.to - from) : c.off) + r.pre;
    return { edits, open: { file: c.file, at } };
  }
  /** Section `i` one place up or down among its siblings (the sections of its level under the same parent). */
  function sectionMove(doc: RfDoc, i: number, by: -1 | 1): RfPlan | { error: string } {
    const h = doc.heads[i]!;
    if (by < 0) {
      let k = i - 1;
      while (k >= 0 && doc.heads[k]!.level > h.level) k--;
      return k >= 0 && doc.heads[k]!.level === h.level ? sectionTo(doc, i, doc.heads[k]!.flat) : { error: 'First in its part already' };
    }
    const { next } = sectionEnd(doc, i);
    return next < doc.heads.length && doc.heads[next]!.level === h.level ? sectionTo(doc, i, sectionEnd(doc, next).end) : { error: 'Last in its part already' };
  }
  /** The heading of `file` at or before offset `at` on its line: its index in `doc.heads`, -1 when none. */
  const headAt = (doc: RfDoc, file: string, at: number) => { const t = doc.texts[file] ?? '', a = lineStart(t, at), b = lineEnd(t, at); return doc.heads.findIndex((h) => h.file === file && h.level >= 0 && h.at >= a && h.at <= b); };
  /** The file `call` reads, written in its place (its last line end dropped; a `%` that kept that line end from being a
   * space goes too): `moveOut` undone. */
  function inline(texts: Record<string, string>, call: RfCall): RfPlan | { error: string } {
    const body = call.target != null ? texts[call.target] : undefined;
    if (body == null) return { error: `${call.arg} is not a file of the project` };
    const text = texts[call.file]!, mid = blank(text).slice(call.to, lineEnd(text, call.to)).trim() !== '';
    let now = body.endsWith('\n') ? body.slice(0, -1) : body;
    if (mid && /(?<!\\)%$/.test(now)) now = now.slice(0, -1);
    return { edits: { [call.file]: [{ from: call.from, to: call.to, now }] }, open: { file: call.file, at: call.from } };
  }
  /** Section `i` into the file `name`, read in its place by `\input` (the blank line after it stays). */
  function sectionOut(doc: RfDoc, i: number, name: string, taken: (file: string) => boolean, dir = ''): RfPlan | { error: string } {
    const sp = sectionSpan(doc, i);
    if (!sp) return { error: 'The section ends in another file than it starts' };
    const src = doc.texts[sp.file]!, chunk = src.slice(sp.from, sp.to), to = sp.from + chunk.replace(/\n\s*$/, '\n').length;
    const r = moveOut(src, sp.from, to, name, 'input', taken);
    return r.error != null ? { error: r.error } : { edits: { [sp.file]: [r.edit!] }, add: { [dir + r.file!]: r.body! }, open: { file: sp.file, at: sp.from } };
  }
  // ---------------------------------------------------------------- smart wrap
  /** The document's own line length: the 95th percentile of its wrapped lines (a line the next one continues), 80
   * when it wraps too few lines to tell (one paragraph per line). */
  function lineHabit(text: string) {
    const L = text.split('\n'), wrapped = L.filter((l, i) => l.trim() && L[i + 1]?.trim() && !/^\s*[%\\]/.test(l)).map((l) => l.length).sort((a, b) => a - b);
    if (wrapped.length < 8) return 80;
    const p = wrapped[Math.floor(wrapped.length * 0.95)]!;
    return p >= 40 && p <= 160 ? p : 80;
  }
  /** The edit that breaks the line around `at` when it is longer than `max`: one space, at or before `max`, becomes a
   * line break (with the line's indentation when `indent`), the first one past it when none fits. The best space first: after a sentence's end, after an
   * argument's closing brace, after `,;:`, else the last. Never in math, an option list `[…]`, verbatim (`\verb`, `\url`, `\lstinline`), a comment,
   * after `\` (a control space) or where line breaks show. Null when the line fits or has no such space. */
  function wrapLine(text: string, at: number, max: number, indent = true): PaEdit | null {
    const a = lineStart(text, at), b = lineEnd(text, at), line = text.slice(a, b);
    const asWritten = (env: string) => self.satexEnv.verbatim(env) || self.satexEnv.lines(env);
    const keepsLines = () => envs(text).some((e) => asWritten(e.env!) && e.head! <= a && b <= e.foot!);
    if (line.length <= max || keepsLines()) return null;
    const ind = /^[ \t]*/.exec(line)![0], spaces: [number, number][] = [];
    let math: string | null = null, sq = 0, d = 0;
    for (let i = 0; i < line.length; i++) {
      const c = line[i]!, verb = self.satexPdfEdit.verbatimAt(text, a + i);
      // (verbatim sets every character of it: no space to break at, no brace or `%` to count)
      if (verb && a + i < verb.to) continue;
      if (c === '\\') {
        const s = /^\\(?:[A-Za-z@]+|.)/.exec(line.slice(i))?.[0] ?? c;
        if (s === '\\(' || s === '\\[') math = s === '\\(' ? '\\)' : '\\]';
        else if (s === math) math = null;
        i += s.length - 1;
        continue;
      }
      if (c === '%') break;
      if (c === '$') { if (math === '$' || math === '$$') { math = null; if (line[i + 1] === '$') i++; } else if (!math) { math = line[i + 1] === '$' ? '$$' : '$'; if (math === '$$') i++; } continue; }
      if (math) continue;
      if (c === '{') d++;
      else if (c === '}') d--;
      else if (c === '[' && /[\]A-Za-z@*}]$/.test(line.slice(0, i))) sq++;
      else if (c === ']' && sq) sq--;
      else if (c === ' ' && !sq && i > ind.length && line[i - 1] !== ' ' && line[i + 1] && line[i + 1] !== ' ') {
        const before = line.slice(0, i);
        // a sentence ends at `.!?` (a closing quote or bracket after it), not after one capital (`A. Turing`)
        const rank = /(?<![A-Z]|\b[a-z])[.!?]['")\]]*$/.test(before) && d === 0 ? 4 : /\}$/.test(before) && d === 0 ? 3 : /[,;:]$/.test(before) ? 2 : 1;
        spaces.push([i, rank]);
      }
    }
    // the best rank; within it the last, so the line stays as full as it can
    // no space that fits: the first one past the length, so the line is as short as it can be
    const best = spaces.filter(([i]) => i <= max).reduce<[number, number] | null>((x, y) => !x || y[1] > x[1] || y[1] === x[1] && y[0] > x[0] ? y : x, null) ?? spaces[0] ?? null;
    return best ? { from: a + best[0], to: a + best[0] + 1, now: `\n${indent ? ind : ''}` } : null;
  }

  // ---------------------------------------------------------------- insert
  const TIKZ = '\\begin{tikzpicture}\n  \\node[draw] (a) at (0,0) {A};\n  \\node[draw] (b) at (3,0) {B};\n  \\draw[->] (a) -- (b);\n\\end{tikzpicture}';
  /** The heading level of the last heading before `at` (a new one is its sibling), `section` when none. */
  const level = (text: string, at: number) => [...blank(text.slice(0, at)).matchAll(/\\(part|chapter|(?:sub)*section|(?:sub)?paragraph)\*?\s*[[{]/g)].at(-1)?.[1] ?? 'section';
  /** What Insert offers, in menu order. Figures and tables go into a float by `wrap` (caption, label, the caret in the caption). */
  const inserts: InsItem[] = [
    { kind: 'figure-image', label: 'Figure with an image', group: 'Floats', hint: '\\begin{figure} \\includegraphics', body: '\\includegraphics[width=0.8\\linewidth]{example-image}', wrap: true, widget: 'image' },
    { kind: 'figure-drawing', label: 'Figure with a drawing', group: 'Floats', hint: '\\begin{figure} tikzpicture', body: TIKZ, wrap: true, widget: 'tikz' },
    { kind: 'table', label: 'Table', group: 'Floats', hint: '\\begin{table} tabular', body: '\\begin{tabular}{ll}\n  Name & Value \\\\\n  \\hline\n  a & 1 \\\\\n\\end{tabular}', wrap: true, widget: 'table' },
    { kind: 'itemize', label: 'Bulleted list', group: 'Lists', hint: '\\begin{itemize}', body: '\\begin{itemize}\n  \\item \x01\n\\end{itemize}', tight: true },
    { kind: 'enumerate', label: 'Numbered list', group: 'Lists', hint: '\\begin{enumerate}', body: '\\begin{enumerate}\n  \\item \x01\n\\end{enumerate}', tight: true },
    { kind: 'description', label: 'Description list', group: 'Lists', hint: '\\begin{description}', body: '\\begin{description}\n  \\item[\x01] \n\\end{description}', tight: true },
    { kind: 'equation', label: 'Equation', group: 'Math', hint: '\\begin{equation}', body: '\\begin{equation}\n  \x01\n\\end{equation}', tight: true },
    { kind: 'align', label: 'Aligned equations', group: 'Math', hint: '\\begin{align}', body: '\\begin{align}\n  \x01\n\\end{align}', tight: true },
    { kind: 'heading', label: 'Section heading', group: 'Structure', hint: '\\section{…}', body: (text, at) => `\\${level(text, at)}{\x01}` },
    { kind: 'footnote', label: 'Footnote', group: 'Structure', hint: '\\footnote{…}', body: '\\footnote{\x01}', flow: true },
    { kind: 'cite', label: 'Citation', group: 'References', hint: '~\\cite{…}', body: '~\\cite{\x01}', flow: true, before: true },
    { kind: 'ref', label: 'Reference', group: 'References', hint: '~\\ref{…}', body: '~\\ref{\x01}', flow: true, before: true },
    { kind: 'figure-pen', label: 'Draw a figure', group: 'Pictures', hint: 'pen, then tikzpicture', body: '\\begin{tikzpicture}\n  \\node[draw] (a) at (0,0) {A};\n\\end{tikzpicture}', widget: 'tikz', tool: 'draw' },
    { kind: 'tikz', label: 'TikZ picture', group: 'Pictures', hint: '\\begin{tikzpicture}', body: TIKZ, widget: 'tikz' },
    { kind: 'forest', label: 'Forest tree', group: 'Pictures', hint: '\\begin{forest}', body: '\\begin{forest}\n  [Root\n    [Child]\n    [Child]\n  ]\n\\end{forest}', widget: 'forest' },
  ];
  /** The innermost box around `at` that holds no paragraph: math, a picture or tabular (WRAP), an alignment (a body
   * with a top-level `&`, which TeX takes only in one, tex.web § 1128); a float too for a `float`, which needs outer
   * paragraph mode (latex.ltx `\@xfloat`). Null in running text; a stray `&` in the document's body is its error, no box. */
  function boxAt(text: string, at: number, float: boolean): RfSpan | null {
    const inside = (s: RfSpan) => s.from < at && at < s.to;
    const all = envs(text).filter((e) => inside(e) && (WRAP.test(e.env!) || float && FLOAT.test(e.env!) || e.env !== 'document' && tops(text.slice(e.head, e.foot), /&/).length > 0));
    const m = mathAt(text, at);
    return [...all, ...m && inside(m) ? [m] : []].sort((a, b) => (a.to - a.from) - (b.to - b.from))[0] ?? null;
  }
  /** Where an insert goes: at the caret; at a blank place between paragraphs; after the block clicked (a mark of the
   * running text at its paragraph's last character). Null for a mark where no paragraph is. */
  function insertSpot(text: string, t: InsTarget, flow: boolean, float = false): { at: number; mode: InsMode } | null {
    if (t.caret != null) {
      // behind `\end{document}` TeX reads nothing, and the preamble sets no block: the body's end or its start
      const code = blank(text), begin = /\\begin\s*\{document\}/.exec(code), end = code.search(/\\end\s*\{document\}/);
      if (end >= 0 && t.caret > end) {
        const last = text.slice(0, end).trimEnd().length;
        return flow ? null : { at: last, mode: 'after' };
      }
      if (begin && !flow && t.caret < begin.index + begin[0].length) return { at: lineEnd(text, begin.index), mode: 'after' };
      // a block never splits a group (a macro's argument, `\greet{wo|rld}`) nor stands in a box: it goes after the
      // line the group or box closes on; a box in a group and a group in a box, each left in turn
      let out = t.caret;
      for (let was = -1; !flow && was !== out;) { was = out; out = groupEnd(text, out) ?? out; out = boxAt(text, out, float)?.to ?? out; }
      return out === t.caret ? { at: out, mode: 'caret' } : { at: lineEnd(text, out), mode: 'after' };
    }
    if (t.place != null) return flow ? null : { at: t.place, mode: 'after' };
    if (!t.block) return null;
    let end = 0;
    for (let n = 1; n < t.block.to && text.indexOf('\n', end) >= 0; n++) end = text.indexOf('\n', end) + 1;
    end = lineEnd(text, end);
    if (!flow) return { at: end, mode: 'after' };
    if (t.block.what !== 'paragraph') return null;
    while (end > 0 && /\s/.test(text[end - 1]!)) end--;
    return { at: end, mode: 'end' };
  }
  /** The edits that write insert `kind` at `at`: a block on lines of its own (blank lines around it, a display inside a
   * paragraph at the caret only on its own lines), a mark in the text (`~` after a word); a float by `wrap`. The
   * package a new name needs is the snapshot printer's: it loads what the run does not define, in the same write. */
  function insertPlan(text: string, all: string, kind: string, at: number, mode: InsMode): InsPlan | null {
    const it = inserts.find((k) => k.kind === kind);
    if (!it) return null;
    let body = typeof it.body === 'function' ? it.body(text, at) : it.body, pre = '', post = '';
    if (it.flow) {
      if (it.before && mode === 'end') while (/[.,;:!?]/.test(text[at - 1] ?? '')) at--;
      if (body[0] === '~' && (at === 0 || /\s/.test(text[at - 1]!))) body = body.slice(1);
    } else {
      const sep = it.tight && mode === 'caret' ? '\n' : '\n\n', a = lineStart(text, at), e = lineEnd(text, at), ind = indentAt(text, at);
      const before = text.slice(a, at), next = e < text.length ? text.slice(e + 1, lineEnd(text, e + 1)) : '', prev = a ? text.slice(lineStart(text, a - 1), a - 1) : '';
      pre = before.trim() ? sep + ind : before ? '' : prev.trim() ? sep.slice(1) : '';
      post = text.slice(at, e).trim() ? sep + ind : next.trim() && !/^\s*\\end\b/.test(next) ? sep.slice(1) : '';
      body = body.split('\n').map((l, i) => (i && l ? ind + l : l)).join('\n');
    }
    // a line of blanks is an empty line, a \par to TeX ("Paragraph ended before \align was complete"): a caret line with
    // nothing else on it takes the next line, so the insert builds as written before anything is typed
    body = body.replace(/\n([ \t]*)\x01\n[ \t]*/, '\n$1\x01');
    const k = body.indexOf('\x01'), clean = body.replace('\x01', ''), start = at + pre.length;
    let now = text.slice(0, at) + pre + clean + post + text.slice(at), caret = k >= 0 ? start + k : start + clean.length, open = start;
    if (it.wrap) {
      const r = wrap(now, wrapTarget(now, start)!, all);
      now = now.slice(0, r.edit.from) + r.edit.now + now.slice(r.edit.to);
      caret = r.caret;
      open = now.indexOf(clean.split('\n')[0]!, r.edit.from);
    }
    // one edit: what differs between the text and the text with the insert
    let p = 0, s = 0;
    while (p < text.length && text[p] === now[p]) p++;
    while (s < text.length - p && text[text.length - 1 - s] === now[now.length - 1 - s]) s++;
    const edits: PaEdit[] = [{ from: p, to: text.length - s, now: now.slice(p, now.length - s) }];
    return { edits, caret, open, widget: it.widget ?? null, tool: it.tool };
  }
  /** The URL arguments of `\\href{url}{text}` and `\\url{url}` in `text` (comments blanked): each call's span and its URL's. */
  function links(text: string): { from: number; to: number; url: [number, number] }[] {
    const t = blank(text), out: { from: number; to: number; url: [number, number] }[] = [];
    for (const m of t.matchAll(/\\(href|url|nolinkurl)\s*\{/g)) {
      const a = m.index! + m[0].length;
      const b = group(t, a - 1);
      if (b < a) continue; // never closed
      let to = b;
      // \href's text, the second argument, belongs to the call
      if (m[1] === 'href') { const n = /^\s*\{/.exec(t.slice(b)); if (n) { const at = b + n[0].length - 1, c = group(t, at); to = c > at ? c : t.length; } }
      out.push({ from: m.index!, to, url: [a, b - 1] });
    }
    return out;
  }
  /** The link call around `at`, or the first whose URL is `url`. */
  const linkAt = (text: string, at: number | null, url?: string) => links(text).find((l) => at != null ? l.from <= at && at <= l.to : text.slice(...l.url) === url) ?? null;

  self.satexRefactor = { subfloats, links, linkAt, defPlace, moveOut, unbalanced, moveText, project, places, sectionSpan, sectionEnd, sectionTo, sectionMove, headAt, callAt, inline, sectionOut, resolve, alphabet, fontAt, formatToggle, shortcut, keyAction, keyEdit, mathToggle, spell, respell, scope, pieces, inserts, insertSpot, insertPlan, lineHabit, wrapLine, blank, envs, group, wrapTarget, wrap, unwrap, slug, firstWords, mathAt, rows, targets, mathTo, mathEdit, needsAms, pkgEdit, matrixAt, matrixTo, extract, occurrences };

  // ---------------------------------------------------------------- the plugins
  const PA = self.satexPageActions, R = self.satexRefactor, TARGETS = ['source', 'block', 'tikz-node', 'tikz-label', 'tikz-edge', 'forest-node', 'table-column'];
  const LABELS: Record<string, string> = { inline: 'Inline \\(…\\)', display: 'Display \\[…\\]' };
  /** amsmath with the change, in the same undo step; null (and a toast with the line) when this file has no preamble. */
  function ams(ctx: PaCtx, to: string): PaEdit[] {
    if (!R.needsAms(to)) return [];
    const r = R.pkgEdit(ctx.text, ctx.all, 'amsmath');
    if ('edit' in r) return [r.edit];
    if ('line' in r) ctx.toast(`${to} needs ${r.line} in the preamble: add that line there`);
    return [];
  }
  PA.register({
    name: 'refactor-float', title: 'Wrap in a float', category: 'refactor', type: 'refactor', targets: TARGETS,
    about: 'A picture, tabular, forest tree or image wrapped in a figure or table (centered, caption, label, alt text), or a float unwrapped',
    groups(t, ctx) {
      const w = R.wrapTarget(ctx.text, t.at ?? 0, t.end ?? t.at ?? 0);
      if (t.at == null || !w) return [];
      const items: PaItem[] = [];
      if (!w.float) {
        const go = (alt: string | null) => { const r = R.wrap(ctx.text, w, ctx.all, alt); ctx.write([r.edit])?.then?.((ok: boolean) => { if (ok) ctx.caret?.(r.caret); }); };
        items.push(w.env === 'includegraphics'
          ? { label: 'Wrap in a figure…', hint: 'alt text', run: () => PA.ask(ctx.x, ctx.y, R.firstWords(ctx.text, w), 'the image\'s alt text, read aloud in its place', (v) => go(v), true) }
          : { label: `Wrap in a ${w.kind}`, hint: w.env, run: () => go(null) });
      } else if (!R.subfloats(ctx.text, w.float)) {
        items.push({ label: `Unwrap the ${w.float.env!.replace(/\*$/, '')}`, hint: 'keeps its content', run: () => {
          const r = R.unwrap(ctx.text, w.float!);
          ctx.write([r.edit]);
          if (r.dropped.length) ctx.toast(`Removed ${r.dropped.join(' ')}`);
        } });
      }
      return items.length ? [{ title: 'Refactor', items }] : [];
    },
  });
  PA.register({
    name: 'refactor-math', title: 'Math conversions', category: 'refactor', type: 'refactor', targets: ['source', 'block'],
    about: 'Inline and display math into each other and into equation, align, gather or multline (& at each row\'s relation), a grid into a matrix or cases; loads amsmath',
    groups(t, ctx) {
      if (t.at == null) return [];
      const m = R.mathAt(ctx.text, t.at, t.end ?? t.at), x = R.matrixAt(ctx.text, t.at, t.end ?? t.at), items: PaItem[] = [];
      if (m) for (const to of R.targets(m)) items.push({ label: `To ${LABELS[to] ?? to}`, run: () => ctx.write([...ams(ctx, to), R.mathEdit(ctx.text, m, to)]) });
      // text mode in and out (Ctrl/Cmd+M, mathToggle): letters in math as upright text (below), the formula back to
      // text; a text selection into inline math
      const a = t.sel?.[0] ?? t.at, b = t.sel?.[1] ?? t.end ?? t.at, flip = R.mathToggle(ctx.text, m ? m.from + m.open.length : a, m ? m.to - m.close.length : b);
      // letters typed in math as upright text: the selection, else the word at the caret (no command's name):
      // `\\text` where amsmath (or amstext) is loaded, else the kernel's `\\mbox`
      const word = m && !(t.sel && a < b) ? /[A-Za-z]+$/.exec(ctx.text.slice(m.from, a))?.[0].length ?? 0 : 0, w0 = a - word, w1 = a + (/^[A-Za-z]*/.exec(ctx.text.slice(a))![0].length);
      const span: [number, number] | null = !m ? null : t.sel && a < b ? [a, b] : ctx.text[w0 - 1] !== '\\' && w1 - w0 > 1 ? [w0, w1] : null;
      const txt = /\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{[^}]*\b(?:amsmath|amstext|mathtools)\b/.test(blank(ctx.all)) ? 'text' : 'mbox';
      if (span) items.push({ label: t.sel && a < b ? 'Selection as text' : `“${ctx.text.slice(...span)}” as text`, hint: `\\${txt}{…}`, run: () => ctx.write(pieces(ctx.text, ...span).map(([x0, y0]) => ({ from: x0, to: y0, now: `\\${txt}{${ctx.text.slice(x0, y0)}}` }))) });
      if (m && flip) items.push({ label: 'Back to text', hint: 'Ctrl+M', run: () => ctx.write([flip.edit]) });
      if (!m && t.sel && a < b) items.push({ label: 'To inline math', hint: 'Ctrl+M', run: () => { const r = R.mathToggle(ctx.text, a, b); if (r) ctx.write([r.edit]); } });
      if (x) {
        const now = x.grid ? null : x.env, cols = Math.max(...R.rows(x.body).map((r) => r.split('&').length));
        const kinds = ['pmatrix', 'bmatrix', 'vmatrix', 'array', ...(cols <= 2 ? ['cases'] : [])].filter((k) => k !== now);
        items.push({ label: x.grid ? 'Rows into a matrix' : 'Matrix as', items: kinds.map((k) => ({ label: k, run: () => ctx.write([...ams(ctx, k), { from: x.from, to: x.to, now: R.matrixTo(ctx.text, x, k) }]) })) });
      }
      return items.length ? [{ title: 'Refactor', items: [{ label: 'Math', items }] }] : [];
    },
  });
  PA.register({
    name: 'refactor-extract', title: 'Extract to \\newcommand', category: 'refactor', type: 'refactor', targets: ['source'],
    about: 'The selected text into a \\newcommand in the preamble, named at a prompt; there, or each place the same text stands',
    groups(t, ctx) {
      if (!t.sel || t.sel[0] === t.sel[1]) return [];
      // the selection without the line end a triple click takes
      const raw = ctx.text.slice(t.sel[0], t.sel[1]), lead = raw.length - raw.trimStart().length, s: [number, number] = [t.sel[0] + lead, t.sel[0] + raw.trimEnd().length];
      if (s[0] >= s[1]) return [];
      const body = ctx.text.slice(s[0], s[1]), n = R.occurrences(ctx.text, body).length;
      // an \input file has no preamble: the definition goes into the root's
      const P = ctx.project?.(), root = P && ctx.file !== P.root && !/\\begin\s*\{document\}/.test(blank(ctx.text)) && /\\begin\s*\{document\}/.test(blank(P.texts[P.root] ?? '')) ? P.root : null;
      const go = (every: boolean) => PA.ask(ctx.x, ctx.y, R.slug(body).replace(/-/g, '').replace(/[^a-z]/g, '').slice(0, 12) || 'mycmd', 'the new command\'s name, letters only', (v) => {
        const name = v.trim().replace(/^\\/, ''), r = R.extract(ctx.text, ctx.all, s[0], s[1], name, every, ctx.has);
        if ('error' in r) return ctx.toast(`Not extracted: ${r.error}`);
        if (!root || !ctx.apply || !ctx.file) return ctx.write(r.edits);
        const at = defPlace(P!.texts[root]!);
        ctx.apply({ edits: { [ctx.file]: r.edits.slice(1), [root]: [{ ...r.edits[0]!, from: at, to: at }] } });
      }, true);
      return [{ title: 'Refactor', items: [{ label: 'Extract to \\newcommand…', hint: root ? `in ${root.split('/').pop()}` : 'here', run: () => go(false) },
        ...(n > 1 ? [{ label: `Extract to \\newcommand, ${n} places…`, hint: 'each', run: () => go(true) }] : [])] }];
    },
  });
  PA.register({
    name: 'refactor-move', title: 'Move to a new file', category: 'refactor', type: 'refactor', targets: ['source'],
    about: 'The selected text into a file of its own, read in its place by \\input, a chapter also by \\include',
    groups(t, ctx) {
      const s = t.sel, files = ctx.files;
      if (!s || s[0] === s[1] || !files) return [];
      const body = ctx.text.slice(s[0], s[1]), head = /\\(part|chapter|(?:sub)*section|paragraph)\*?\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}/.exec(blank(body));
      const go = (cmd: 'input' | 'include') => PA.ask(ctx.x, ctx.y, R.slug(head?.[2] ?? '') || 'part', 'the new file\'s name, from the root document\'s folder', async (v) => {
        const r = R.moveOut(ctx.text, s[0], s[1], v, cmd, files.has), P = ctx.project?.();
        if ('error' in r) return ctx.toast(`Not moved: ${r.error}`);
        if (P && ctx.apply && ctx.file ? await ctx.apply({ edits: { [ctx.file]: [r.edit] }, add: { [P.dir + r.file]: r.body } }) : await ctx.write([r.edit]) && (files.add(r.file, r.body), true)) ctx.toast(`Moved to ${r.file}`);
      }, true);
      // \include starts a page and is not allowed inside an included file: a chapter of the root document's
      const page = files.root && /^\s*\\(?:part|chapter)\b/.test(blank(body)) && /(?:^|\n)[ \t]*$/.test(ctx.text.slice(0, s[0])) && (body.endsWith('\n') || /^[ \t]*(?:\n|$)/.test(ctx.text.slice(s[1])));
      return [{ title: 'Refactor', items: [{ label: 'Move to a new file…', hint: '\\input', run: () => go('input') },
        ...(page ? [{ label: 'Move to a new file…', hint: '\\include', run: () => go('include') }] : [])] }];
    },
  });
  /** Where target `t` stands in the project: its file and offset there (the editor's text, a page's block, an outline row). */
  function spot(t: PaTarget, ctx: PaCtx, texts: Record<string, string>): { file: string; at: number } | null {
    const file: string | undefined = t.kind === 'heading' ? t.file : t.block?.file ?? ctx.file, text = file != null ? texts[file] : undefined;
    if (file == null || text == null) return null;
    if (t.kind === 'source') return { file, at: t.at ?? 0 };
    const line: number = t.kind === 'heading' ? t.line : t.block?.from ?? 1;
    return { file, at: text.split('\n').slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0) };
  }
  const words = (s: string) => s.replace(/\\[A-Za-z@]+\*?/g, ' ').replace(/[^\p{L}\p{N}]+/gu, ' ').trim().toLowerCase();
  const fileName = (f: string) => f.split('/').pop()!;
  PA.register({
    name: 'refactor-section', title: 'Move sections, inline files', category: 'refactor', type: 'refactor', targets: ['source', 'block', 'heading'],
    about: 'A section one place up or down among its own (its subsections with it, across \\input files) or into a file of its own; an \\input file inlined or renamed',
    groups(t, ctx) {
      const P = ctx.project?.(), apply = ctx.apply;
      if (!P || !apply || t.sel && ctx.text.slice(t.sel[0], t.sel[1]).includes('\n')) return [];
      const at = spot(t, ctx, P.texts);
      if (!at) return [];
      const doc = R.project(P.texts, P.root, P.dir), text = P.texts[at.file]!, line = text.slice(at.at - (at.at - text.lastIndexOf('\n', at.at - 1) - 1)).split('\n')[0]!;
      let i = R.headAt(doc, at.file, at.at);
      // a line of the table of contents on the pages: its heading by the row's words
      if (i < 0 && t.row && /\\tableofcontents/.test(line)) {
        const row = words(t.row);
        i = doc.heads.map((h, k) => [k, words(h.title)] as const).filter(([k, w]) => doc.heads[k]!.level >= 0 && w && row.includes(w)).sort((a, b) => b[1].length - a[1].length)[0]?.[0] ?? -1;
      }
      const run = (plan: RfPlan | { error: string }) => 'error' in plan ? ctx.toast(`Not changed: ${plan.error}`) : apply(plan);
      const items: PaItem[] = [];
      let call = t.kind === 'source' || t.kind === 'block' ? R.callAt(P.texts, P.dir, at.file, at.at) : null;
      if (i >= 0) {
        const h = doc.heads[i]!, up = R.sectionMove(doc, i, -1), down = R.sectionMove(doc, i, 1), sp = R.sectionSpan(doc, i), what = h.cmd;
        if (!('error' in up)) items.push({ label: `Move ${what} up`, run: () => run(up) });
        if (!('error' in down)) items.push({ label: `Move ${what} down`, run: () => run(down) });
        if (sp && sp.file === h.file && ctx.files) {
          const files = ctx.files;
          items.push({ label: `Move ${what} to its own file…`, hint: '\\input', run: () => PA.ask(ctx.x, ctx.y, R.slug(h.title) || what, 'the new file\'s name, from the root document\'s folder', (v) => {
            const r = R.sectionOut(doc, i, v, files.has, P.dir);
            if ('error' in r) ctx.toast(`Not moved: ${r.error}`); else apply(r).then((ok) => ok && ctx.toast(`Moved to ${Object.keys(r.add ?? {})[0]}`));
          }, true) });
        }
        // a section that is a whole file: that file's rows too
        if (sp && sp.file !== h.file) for (let v = h.via; v; v = v.via) if (v.file === sp.file) { call = v; break; }
      }
      if (call?.target) {
        const f = call.target, uses = Object.values(P.texts).reduce((n, x) => n + [...R.blank(x).matchAll(/\\(?:input|include|subfile)\s*\{([^{}]*)\}/g)].filter((m) => R.resolve(P.texts, P.dir, m[1]!) === f).length, 0);
        const inl = R.inline(P.texts, call);
        if (!('error' in inl)) {
          items.push({ label: `Inline ${fileName(f)}`, hint: `\\${call.cmd}`, run: () => run(inl) });
          if (uses === 1) items.push({ label: `Inline ${fileName(f)} and delete it`, run: () => run({ ...inl, remove: [f] }) });
        }
        if (ctx.renameFile) items.push({ label: `Rename ${fileName(f)}…`, hint: 'updates \\input', run: () => ctx.renameFile!(f) });
      }
      // on a heading (an outline row, a page's heading) the rows stand in the menu itself, elsewhere under Refactor ▸
      const head = t.kind === 'heading' || t.kind === 'block' && i >= 0;
      return items.length ? [{ title: head ? 'Section' : 'Refactor', inline: head, items }] : [];
    },
  });
  /** A selection's format commands, text or math (the run's mode at it, as the source spells it): each wraps `\cmd{…}`.
   * Bold in math is `\bm` with bm loaded, `\boldsymbol` with amsmath, else `\mathbf`; Underline needs ulem (`\uline`) or
   * soul (`\ul`). A selection inside or around one of them unwraps it (Remove formatting). */
  const TEXT_FMT: [string, string][] = [['Bold', 'textbf'], ['Italic', 'textit'], ['Emphasis', 'emph'], ['Monospace', 'texttt'], ['Small caps', 'textsc']];
  const FMT_CMDS = /^(textbf|textit|emph|texttt|textsc|textrm|textsf|uline|ul|underline|mathbf|bm|boldsymbol|mathrm|mathit|mathsf|mathtt|mathcal|mathbb|mathfrak|textcolor|mathcolor|tiny|scriptsize|footnotesize|small|normalsize|large|Large|LARGE|huge|Huge)$/;
  /** The format command whose argument (or `{\size …}` group) is exactly `a`..`b` or holds it: [from, to, inner from, inner to]. */
  function formatAround(text: string, a: number, b: number): [number, number, number, number] | null {
    let best: [number, number, number, number] | null = null;
    const grp = [...SIZE_NAMES, ...SPELL.flat().filter((x) => x.pre.startsWith('{\\')).map((x) => x.cs)].join('|');
    for (const m of blank(text).matchAll(new RegExp(`\\\\([A-Za-z]+)(\\{[^{}]*\\})?\\{|\\{\\\\(${grp})\\s`, 'g'))) {
      const name = m[1] ?? m[3]!;
      if (!m[3] && !FMT_CMDS.test(name) || m.index! > a) continue;
      // `group` gives the offset after the closing brace
      const open = m[3] ? m.index! : m.index! + m[0].length - 1, end = group(text, open);
      if (end === open || end - 1 < b) continue;
      const inner: [number, number] = [m[3] ? m.index! + m[0].length : open + 1, end - 1];
      if (inner[0] > a) continue;
      if (!best || m.index! > best[0]) best = [m.index!, end, inner[0], inner[1]];
    }
    return best;
  }
  /** Binding for key event `e` (exact modifiers; `Mod` = Cmd on Mac, else Ctrl), else null. */
  function shortcut(bindings: Record<string, string> | null | undefined, e: KeyLike, mac: boolean): string | null {
    if (e.isComposing) return null;
    for (const [combo, cmd] of Object.entries(bindings ?? {})) {
      const parts = combo.split(/-(?!$)/), key = parts.pop()!.toLowerCase();
      const want = { ctrl: false, meta: false, alt: false, shift: false };
      for (const m of parts.map((x) => x.toLowerCase())) {
        if (m === 'mod') want[mac ? 'meta' : 'ctrl'] = true;
        else if (m === 'ctrl' || m === 'control') want.ctrl = true;
        else if (m === 'cmd' || m === 'meta') want.meta = true;
        else if (m === 'alt' || m === 'option') want.alt = true;
        else if (m === 'shift') want.shift = true;
      }
      if (want.ctrl !== e.ctrlKey || want.meta !== e.metaKey || want.alt !== e.altKey || want.shift !== e.shiftKey) continue;
      if (e.key.toLowerCase() === key || e.code === `Key${key.toUpperCase()}` || e.code === `Digit${key}`) return String(cmd).trim() || null;
    }
    return null;
  }
  /** Ctrl/Cmd+B or +I over a selection `[a, b]` (`cmd` textbf, textit): unwraps the call of `cmd` whose argument is the
   * selection (blanks aside), else wraps it. The edit and the selection after it, the same text again (`anchor`..`caret`),
   * so the key pressed again finds the call it made and takes it off. */
  function formatToggle(text: string, a: number, b: number, cmd: string): { edit: PaEdit; caret: number; anchor: number } {
    const call = (t: string) => t.trim() ? `\\${cmd}{${t}}` : t, sel = text.slice(a, b);
    // inside call: split selection out
    const c = callOf(text, a, b, cmd);
    if (c) {
      const before = call(text.slice(c[2], a));
      const anchor = c[0] + before.length;
      return { edit: { from: c[0], to: c[1], now: before + sel + call(text.slice(b, c[3])) }, anchor, caret: anchor + sel.length };
    }
    // whole call selected: unwrap
    const lead = sel.length - sel.trimStart().length, whole = callOf(text, a + lead + cmd.length + 2, a + lead + cmd.length + 2, cmd);
    if (whole && whole[0] === a + lead && !text.slice(whole[1], b).trim()) {
      const inner = text.slice(whole[2], whole[3]);
      return { edit: { from: whole[0], to: whole[1], now: inner }, anchor: whole[0], caret: whole[0] + inner.length };
    }
    return { edit: { from: a, to: b, now: `\\${cmd}{${sel}}` }, anchor: a + cmd.length + 2, caret: b + cmd.length + 2 };
  }
  /** The innermost `\\cmd{…}` whose argument holds `a`..`b`: [from, to, inner from, inner to]. */
  function callOf(text: string, a: number, b: number, cmd: string): [number, number, number, number] | null {
    let best: [number, number, number, number] | null = null;
    for (const m of blank(text).matchAll(new RegExp(`\\\\${cmd.replace(/[^A-Za-z@]/g, '')}\\s*\\{`, 'g'))) {
      const open = m.index! + m[0].length - 1;
      if (open + 1 > a) break;
      const end = group(text, open);
      if (end === open || end - 1 < b) continue;
      best = [m.index!, end, open + 1, end - 1];
    }
    return best;
  }
  // ---------------------------------------------------------------- one resolver for every writer
  const cmdForm = (cs: string): Spelling => ({ cs, pre: `\\${cs}{`, post: '}' });
  const grpForm = (cs: string, plain?: true): Spelling => ({ cs, pre: `{\\${cs} `, post: '}', ...plain ? { plain } : {} });
  /** Each meaning a writer writes, its spellings in the order tried: LaTeX's command, its declaration, plain TeX's. */
  const SPELL: Spelling[][] = [
    [cmdForm('textbf'), grpForm('bfseries'), grpForm('bf', true)], [cmdForm('textit'), grpForm('itshape'), grpForm('it', true)],
    [cmdForm('emph'), grpForm('em'), grpForm('it', true)], [cmdForm('texttt'), grpForm('ttfamily'), grpForm('tt', true)],
    [cmdForm('textsl'), grpForm('slshape'), grpForm('sl', true)], [cmdForm('textrm'), grpForm('rmfamily'), grpForm('rm', true)],
    [cmdForm('textsf'), grpForm('sffamily'), grpForm('sf')], [cmdForm('textsc'), grpForm('scshape'), grpForm('sc')],
    [cmdForm('textup'), grpForm('upshape')], [cmdForm('textmd'), grpForm('mdseries')],
    [cmdForm('mathbf'), grpForm('bf', true)], [cmdForm('mathrm'), grpForm('rm', true)], [cmdForm('mathit'), grpForm('it', true)],
    [cmdForm('mathtt'), grpForm('tt', true)], [cmdForm('mathcal'), grpForm('cal', true)],
    [{ cs: '(', pre: '\\(', post: '\\)' }, { cs: '', pre: '$', post: '$', plain: true }],
    [{ cs: '[', pre: '\\[', post: '\\]' }, { cs: '', pre: '$$', post: '$$', plain: true }],
    [{ cs: 'frac', pre: '\\frac{', post: '}' }, { cs: 'over', pre: '{', post: '}', plain: true }],
    [{ cs: 'newcommand', pre: '\\newcommand', post: '' }, { cs: 'def', pre: '\\def', post: '', plain: true }],
  ];
  /** The run's names; where it has not answered, a plain TeX file (`\\bye`, no LaTeX markup) has plain TeX's and what its
   * text defines, any other text is taken as LaTeX. */
  function scope(names: string[] | null | undefined, all: string): Has {
    if (names?.length) { const s = new Set(names); return Object.assign((cs: string) => s.has(cs), { known: true }); }
    const t = blank(all);
    if (!/\\bye\b/.test(t) || /\\(?:document(?:class|style)|usepackage)\b|\\begin\s*\{document\}/.test(t)) return () => true;
    const plain = new Set(SPELL.flat().filter((x) => x.plain).map((x) => x.cs));
    return (cs) => plain.has(cs) || new RegExp(`\\\\(?:[gex]?def|let|font|chardef|mathchardef|countdef|dimendef|skipdef|toksdef)\\s*\\\\${cs.replace(/[^A-Za-z@]/g, '')}(?![A-Za-z@])`).test(t);
  }
  /** How `cs` is written where `has` holds: itself where defined, else the first of its meaning's spellings that is;
   * null when none is (the writer then writes nothing and its row is greyed). */
  function spell(cs: string, has: Has): Spelling | null {
    const role = SPELL.find((r) => r.some((x) => x.cs === cs)), own = role?.find((x) => x.cs === cs) ?? cmdForm(cs), fits = (x: Spelling) => !x.cs || has(x.cs);
    return fits(own) ? own : role?.find(fits) ?? null;
  }
  /** LaTeX `src` a writer made, each command the scope lacks in a spelling it has (`\\textbf{x}` -> `{\\bf x}`,
   * `\\frac{a}{b}` -> `{a \\over b}`, `\\(x\\)` -> `$x$`); null when one has none. Other names stay. */
  function respell(src: string, has: Has): string | null {
    let out = '', i = 0;
    for (const m of blank(src).matchAll(/\\([A-Za-z@]+|[()[\]])/g)) {
      if (m.index! < i) continue;
      const cs = m[1]!, sp = has(cs) ? null : spell(cs, has), end = m.index! + m[0].length;
      // a closer, a defined command, a name of no meaning here (a symbol: its package is the loader's)
      if (has(cs) || /^[)\]]$/.test(cs) || !SPELL.some((r) => r.some((x) => x.cs === cs))) continue;
      if (!sp) return null;
      // the argument groups after the name
      const args: [number, number][] = [];
      for (let k = end; args.length < (cs === 'frac' ? 2 : 1); ) { const at = k + /^\s*/.exec(src.slice(k))![0].length, e = group(src, at); if (e === at || src[at] !== '{') break; args.push([at + 1, e - 1]); k = e; }
      const arg = (n: number) => { const g = args[n]!; return respell(src.slice(g[0], g[1]), has); };
      let now: string | null = null, to = end;
      if (cs === '(' || cs === '[') {
        const close = src.indexOf(cs === '(' ? '\\)' : '\\]', end);
        if (close < 0) return null;
        const body = respell(src.slice(end, close), has);
        if (body == null) return null;
        [now, to] = [`${sp.pre}${body}${sp.post}`, close + 2];
      } else if (sp.cs === 'over' && args.length === 2) {
        const [a, b] = [arg(0), arg(1)];
        if (a == null || b == null) return null;
        [now, to] = [`{${a} \\over ${b}}`, args[1]![1] + 1];
      } else if (args.length && sp.post === '}') {
        const a = arg(0);
        if (a == null) return null;
        [now, to] = [`${sp.pre}${a}${sp.post}`, args[0]![1] + 1];
      }
      if (now == null) return null;
      out += src.slice(i, m.index) + now;
      i = to;
    }
    return out + src.slice(i);
  }
  /** `[a, b]` wrapped in `pre`…`post`, or unwrapped where it is that wrapping's whole inside (or the whole wrapping). */
  function wrapToggle(text: string, a: number, b: number, pre: string, post: string): { edit: PaEdit; caret: number; anchor: number } {
    const sel = text.slice(a, b);
    if (text.slice(a - pre.length, a) === pre && text.startsWith(post, b)) return { edit: { from: a - pre.length, to: b + post.length, now: sel }, anchor: a - pre.length, caret: b - pre.length };
    if (b - a >= pre.length + post.length && sel.startsWith(pre) && sel.endsWith(post) && group(text, a) === b) {
      const inner = sel.slice(pre.length, sel.length - post.length);
      return { edit: { from: a, to: b, now: inner }, anchor: a, caret: a + inner.length };
    }
    return { edit: { from: a, to: b, now: pre + sel + post }, anchor: a + pre.length, caret: b + pre.length };
  }
  /** Playground action names. */
  const KEY_RUNS = new Set(['math', 'rename', 'menu', 'compile', 'references', 'files', 'search']);
  /** Parses a shortcut value: run name, `math`, `env:NAME`, command, or `#1` template. */
  function keyAction(spec: string): KeyAct {
    const t = String(spec).trim(), env = /^env:\s*([A-Za-z@*]+)$/.exec(t), cmd = /^\\?([A-Za-z@]+)$/.exec(t);
    if (KEY_RUNS.has(t)) return t === 'math' ? { kind: 'math' } : { kind: 'run', name: t };
    if (env) return { kind: 'env', env: env[1]! };
    if (cmd) return { kind: 'wrap', cmd: cmd[1]! };
    return { kind: 'template', text: t };
  }
  /** Edit for `act` over `a`..`b` with caret after; null for runs. */
  function keyEdit(text: string, a: number, b: number, act: KeyAct, has: Has = () => true): { edit: PaEdit; caret: number; anchor?: number } | null {
    if (act.kind === 'wrap') {
      const sp = spell(act.cmd, has);
      if (!sp) return null;
      if (sp.pre !== `\\${sp.cs}{`) return wrapToggle(text, a, b, sp.pre, sp.post);
      if (a !== b) return formatToggle(text, a, b, sp.cs);
      const [from, to, now, k] = self.satexPdfEdit.toggle(text, a, sp.cs);
      return { edit: { from, to, now }, caret: from + k };
    }
    if (act.kind === 'math') return mathToggle(text, a, b, has);
    if (act.kind === 'template') {
      const sel = text.slice(a, b), at = act.text.indexOf('#1');
      const now = act.text.split('#1').join(sel);
      return { edit: { from: a, to: b, now }, caret: a + (at < 0 ? now.length : at + sel.length) };
    }
    if (act.kind === 'env') {
      // whole selected lines
      const from = text.lastIndexOf('\n', a - 1) + 1, stop = b > a && text[b - 1] === '\n' ? b - 1 : b;
      const nl = text.indexOf('\n', stop), to = nl < 0 ? text.length : nl, indent = /^[ \t]*/.exec(text.slice(from))![0];
      const body = text.slice(from, to).split('\n').map((l) => l.trim() ? `  ${l}` : `${indent}  `).join('\n');
      const head = `${indent}\\begin{${act.env}}\n`, now = `${head}${body}\n${indent}\\end{${act.env}}`;
      return { edit: { from, to, now }, caret: from + head.length + body.length };
    }
    return null;
  }
  /** The parts of `a`..`b` that are balanced groups of their own: the selection is cut at a `}` that closes a group
   * opened before it (`\\textit{In the end everything we} do`: `everything we`, ` do`), and before a `\\name{` whose
   * group closes after it (the rest inside that group is a part of its own). A command wrapped around each part keeps
   * every brace matched; blank parts go. */
  function pieces(text: string, a: number, b: number): [number, number][] {
    const out: [number, number][] = [];
    const keep = (x: number, y: number) => { if (text.slice(x, y).trim()) out.push([x, y]); };
    let start = a;
    const open: number[] = [];
    for (let i = a; i < b; i++) {
      const c = text[i];
      if (c === '\\') { i++; continue; }
      if (c === '%') { const e = text.indexOf('\n', i); i = e < 0 ? b : e; continue; }
      if (c === '{') open.push(i);
      else if (c === '}') {
        if (open.length) open.pop();
        else { keep(start, i); start = i + 1; }
      }
    }
    if (open.length) {
      // the first group still open at the end: the part before it ends at its command, the rest is inside it
      const u = open[0]!;
      let cmd = u;
      while (cmd > start && /[A-Za-z@*]/.test(text[cmd - 1]!)) cmd--;
      if (text[cmd - 1] === '\\') cmd--;
      keep(start, cmd);
      for (const [x, y] of pieces(text, u + 1, b)) keep(x, y);
      return out;
    }
    keep(start, b);
    return out;
  }
  /** Ctrl/Cmd+M: math in and out. Outside math the selection goes into `\\(…\\)` (none: an empty one, the caret
   * inside); inside, the caret leaves the formula past its closer (an empty one goes), and a selection of the whole
   * body unwraps it. Null for a selection of part of a formula. */
  function mathToggle(text: string, a: number, b: number, has: Has = () => true): { edit: PaEdit; caret: number; anchor?: number } | null {
    const m = mathAt(text, a, b);
    if (!m) {
      const body = text.slice(a, b), d = spell('(', has)!;
      return { edit: { from: a, to: b, now: `${d.pre}${body}${d.post}` }, anchor: a === b ? undefined : a + d.pre.length, caret: a + d.pre.length + body.length };
    }
    if (a === b) {
      if (!m.body.trim()) return { edit: { from: m.from, to: m.to, now: '' }, caret: m.from };
      return { edit: { from: a, to: a, now: '' }, caret: m.to };
    }
    const head = m.from + m.open.length, foot = m.to - m.close.length;
    if (text.slice(head, a).trim() || text.slice(b, foot).trim()) return null;
    return { edit: { from: m.from, to: m.to, now: m.body.trim() }, anchor: m.from, caret: m.from + m.body.trim().length };
  }
  const SIZE_NAMES = ['tiny', 'scriptsize', 'footnotesize', 'small', 'normalsize', 'large', 'Large', 'LARGE', 'huge', 'Huge'];
  /** A heading's size and family in the standard classes (KOMA's set headings sans serif), bold in all. */
  const HEAD_SIZE: Record<string, string> = { part: 'Huge', chapter: 'huge', section: 'Large', subsection: 'large', subsubsection: 'normalsize', paragraph: 'normalsize', subparagraph: 'normalsize' };
  /** Math alphabets by command: the Unicode Mathematical Alphanumeric block's first capital, small letter and digit
   * (UTS #25; 0 where the alphabet has none), the letters Unicode keeps elsewhere (ℬ, ℂ, ℎ) and the package it needs. */
  const ALPHABETS: Record<string, { name: string; at: [number, number, number]; holes: string; pkg?: string }> = {
    mathrm: { name: 'Roman', at: [0x41, 0x61, 0x30], holes: '' }, mathit: { name: 'Italic', at: [0x1D434, 0x1D44E, 0], holes: 'hℎ' },
    mathbf: { name: 'Bold', at: [0x1D400, 0x1D41A, 0x1D7CE], holes: '' }, mathsf: { name: 'Sans serif', at: [0x1D5A0, 0x1D5BA, 0x1D7E2], holes: '' },
    mathtt: { name: 'Typewriter', at: [0x1D670, 0x1D68A, 0x1D7F6], holes: '' }, mathcal: { name: 'Calligraphic', at: [0x1D49C, 0x1D4B6, 0], holes: 'BℬEℰFℱHℋIℐLℒMℳRℛeℯgℊoℴ' },
    mathbb: { name: 'Blackboard bold', at: [0x1D538, 0x1D552, 0x1D7D8], holes: 'CℂHℍNℕPℙQℚRℝZℤ', pkg: 'amssymb' }, mathfrak: { name: 'Fraktur', at: [0x1D504, 0x1D51E, 0], holes: 'CℭHℌIℑRℜZℨ', pkg: 'amssymb' },
  };
  /** Text `t` as alphabet `cmd` sets it, in Unicode's math letters (a face such as Latin Modern Math draws them). */
  function alphabet(cmd: string, t: string): string {
    const a = ALPHABETS[cmd];
    if (!a) return t;
    return [...t].map((c) => {
      const k = a.holes.indexOf(c);
      if (k >= 0 && k % 2 === 0) return a.holes[k + 1]!;
      const [cap, small, digit] = a.at, n = c.charCodeAt(0);
      if (c >= 'A' && c <= 'Z') return String.fromCodePoint(cap + n - 65);
      if (c >= 'a' && c <= 'z') return String.fromCodePoint(small + n - 97);
      return c >= '0' && c <= '9' && digit ? String.fromCodePoint(digit + n - 48) : c;
    }).join('');
  }
  /** The face samples are set in: Latin Modern Math, the playground's math face (its ASCII letters are Latin Modern Roman's). */
  const SAMPLE_FONT = "satex-lm, 'Latin Modern Math', 'STIX Two Math', 'Cambria Math', serif";
  /** The font in force at offset `at`, read from the source's switches: each group around it (`\textbf{…}`, `{\small …}`,
   * a heading's argument, an environment) with its command, then the declarations before `at` inside it, outermost first.
   * A sound reading of what the text says, not of what macros do: a user macro's own switches stay unknown (off). */
  function fontAt(text: string, at: number): { bold: boolean; italic: boolean; family: string; size: string; color?: string } {
    const t = blank(text).slice(0, at), koma = /\\documentclass\s*(?:\[[^\]]*\])?\s*\{scr/.test(t);
    const st: { cmd: string; decl: string[]; color?: string }[] = [{ cmd: '', decl: [] }];
    let last = '', lastEnd = -1, paint = '';
    for (const m of t.matchAll(/\\(begin|end)\s*\{([^}]*)\}|\\([A-Za-z]+)\*?|\\.|[{}]/g)) {
      const end = m.index! + m[0].length;
      if (m[1] === 'begin') { st.push({ cmd: m[2]!.trim(), decl: [] }); last = ''; }
      else if (m[1] === 'end') { while (st.length > 1 && st.pop()!.cmd !== m[2]!.trim()); last = ''; }
      else if (m[3]) {
        st.at(-1)!.decl.push(m[3]); last = m[3]; lastEnd = end;
        // a color's name: `\\color{name}` a switch, `\\textcolor{name}{…}` its text group's color
        const cn = /^(?:text)?color$/.test(m[3]) ? /^\s*(?:\[[^\]]*\])?\{([^{}]*)\}/.exec(t.slice(end))?.[1]?.trim() : undefined;
        if (cn && m[3] === 'color') st.at(-1)!.decl.push(`color:${cn}`); else if (cn) paint = cn;
      }
      else if (m[0] === '{') {
        // a command's argument: the command acts in it, not as a switch of the group around
        const cmd = last && /^\s*(?:\[[^\]]*\]\s*)?$/.test(t.slice(lastEnd, m.index)) ? last : '', d = st.at(-1)!.decl;
        if (cmd && d.at(-1) === cmd) d.pop();
        st.push({ cmd, decl: [], ...cmd === 'textcolor' && paint ? { color: paint } : {} });
      }
      else if (m[0] === '}') { if (st.length > 1) st.pop(); lastEnd = end; }
      else last = '';
    }
    const f: { bold: boolean; italic: boolean; family: string; size: string; color?: string } = { bold: false, italic: false, family: 'rm', size: 'normalsize' };
    const apply = (n: string) => {
      if (/^(textbf|bfseries|bf)$/.test(n)) f.bold = true; else if (/^(textmd|mdseries)$/.test(n)) f.bold = false;
      else if (/^(textit|itshape|it|textsl|slshape|sl)$/.test(n)) f.italic = true; else if (n === 'emph' || n === 'em') f.italic = !f.italic;
      else if (/^(textup|upshape)$/.test(n)) f.italic = false;
      else if (/^(texttt|ttfamily|tt)$/.test(n)) f.family = 'tt'; else if (/^(textsf|sffamily|sf)$/.test(n)) f.family = 'sf'; else if (/^(textrm|rmfamily|rm)$/.test(n)) f.family = 'rm';
      else if (/^(textnormal|normalfont)$/.test(n)) Object.assign(f, { bold: false, italic: false, family: 'rm' });
      else if (SIZE_NAMES.includes(n)) f.size = n;
      else if (n.startsWith('color:')) f.color = n.slice(6);
      else if (n in HEAD_SIZE) Object.assign(f, { bold: true, size: HEAD_SIZE[n], family: koma ? 'sf' : f.family });
    };
    for (const g of st) { apply(g.cmd); if (g.color) f.color = g.color; g.decl.forEach(apply); }
    return f;
  }
  /** The selection menu's first row (both menus): B, I, T toggles on where that style is in force at the selection's
   * start, and the size and family dropdowns at their current values; each writes as the Format, Size and Font rows do. */
  /** Each size's points under the class's base size (size10/11/12.clo), until the run gives them. */
  const SIZE_PT: Record<string, number[]> = { 10: [5, 7, 8, 9, 10, 12, 14.4, 17.28, 20.74, 24.88], 11: [6, 8, 9, 10, 10.95, 12, 14.4, 17.28, 20.74, 24.88], 12: [6, 8, 10, 10.95, 12, 14.4, 17.28, 20.74, 24.88, 24.88] };
  /** The `\\fontsize` ladder of the document class's base size. */
  const sizesOf = (text: string) => SIZE_PT[/\\documentclass\s*\[[^\]]*\b(1[012])pt\b/.exec(text)?.[1] ?? '10']!;
  /** The faces the loaded packages set (roman, sans, typewriter), else Computer Modern (Latin Modern with lmodern). */
  const FACES: [RegExp, string, string][] = [[/\b(?:mathptmx|newtxtext|times|tgtermes)\b/, 'rm', 'Times'], [/\b(?:mathpazo|palatino|newpxtext|tgpagella)\b/, 'rm', 'Palatino'],
    [/\blibertine\b/, 'rm', 'Linux Libertine'], [/\blibertine\b/, 'sf', 'Linux Biolinum'], [/\b(?:charter|XCharter)\b/, 'rm', 'Charter'], [/\bfourier\b/, 'rm', 'Utopia'],
    [/\b(?:helvet|tgheros)\b/, 'sf', 'Helvetica'], [/\binconsolata\b/, 'tt', 'Inconsolata'], [/\bberamono\b/, 'tt', 'Bera Mono']];
  function formatBar(ctx: PaCtx, a: number, b: number, wrap: (pre: string, post?: string, pkg?: string | null) => () => void, customSize: () => void, colorPick: (c: string | null) => void, spelled: (cs: string) => () => void): PaItem {
    // the style of the selection's first letter: a selection from the page may start at the command around it (`\\textbf{word`)
    const lead = /^(?:\s|\\[A-Za-z]+\*?\s*(?:\[[^\]]*\])?\{|\{)*/.exec(ctx.text.slice(a, b))![0].length, f = fontAt(ctx.text, a + lead);
    const toggle = (cmd: string, off: string, on: boolean) => () => {
      const around = formatAround(ctx.text, a + lead, b), name = around && /^\\([A-Za-z]+)/.exec(ctx.text.slice(around[0]))?.[1];
      // the selection is the call's whole argument: unwrapped; else the style set (or, where it is on, set back)
      if (on && around && name === cmd && !ctx.text.slice(around[2], a + lead).trim() && !ctx.text.slice(b, around[3]).trim()) ctx.write([{ from: around[0], to: around[1], now: ctx.text.slice(around[2], around[3]) }]);
      else spelled(on ? off : cmd)();
    };
    // emphasis is on where the selection is a call's whole argument of \\emph (its italic is relative: no style to read)
    const ar = formatAround(ctx.text, a + lead, b), emph = !!ar && /^\\emph\b/.test(ctx.text.slice(ar[0]));
    const fam: [string, string][] = [['Roman', 'rm'], ['Sans serif', 'sf'], ['Typewriter', 'tt']];
    const has = ctx.has ?? scope(null, ctx.all), pre = blank(ctx.all), pt = sizesOf(pre);
    const { pkgs, face, sample } = families(ctx, a, b);
    const known = PA.colors(ctx.all, ctx.facts), colorCss = (n: string) => [...known.doc, ...known.base, ...known.more].find(([k]) => k === n)?.[1] ?? null;
    return { label: 'Format bar', bar: {
      toggles: [{ label: 'B', title: f.bold ? 'Bold is on: \\textmd' : 'Bold: \\textbf', on: f.bold, run: toggle('textbf', 'textmd', f.bold) },
        { label: 'I', title: f.italic ? 'Italic is on: \\textup' : 'Italic: \\textit', on: f.italic, run: toggle('textit', 'textup', f.italic) },
        { label: 'E', title: emph ? 'Emphasis is on: unwrap \\emph' : 'Emphasis: \\emph', on: emph, run: toggle('emph', 'emph', emph) },
        { label: 'T', title: f.family === 'tt' ? 'Typewriter is on: \\textrm' : 'Typewriter: \\texttt', on: f.family === 'tt', run: toggle('texttt', 'textrm', f.family === 'tt') }],
      selects: [{ title: 'Size', value: f.size, options: [...SIZE_NAMES.filter(has).map((z, k): [string, string] => [`${z} · ${pt[k]} pt`, z]), ['Custom…', '']], pick: (z: string) => { if (!z) customSize(); else if (z !== f.size) wrap(`{\\${z} `)(); } },
        { title: 'Family', value: f.family, options: [...fam.map(([l, v]): [string, string, PaSample?] => [`${l} · ${face(v)}`, v, sample(v)]), ['Custom…', '']], pick: (v: string) => {
          // the fonts this engine can set as suggestions: with fontspec a font by name for the selection; on pdfLaTeX a
          // font is a package, which sets the main font (its NFSS family is the package's own), so it says so
          const offers = (ctx.fonts?.() ?? Promise.resolve([])).then((fs) => fs.map((o): PaItem => /^\\setmainfont/.test(o.detail)
            ? { label: o.title, hint: '\\fontspec', sample: offerSample(o.svg), run: wrap(`{\\fontspec{${o.title}}`, '}', /\bfontspec\b/.test(pkgs) ? null : 'fontspec') }
            : { label: o.title, hint: `main font · ${o.detail}`, sample: offerSample(o.svg), run: o.main }));
          if (!v) PA.ask(ctx.x, ctx.y, '', 'a font family (NFSS name: ppl, phv, lmss)', (n) => { if (n.trim()) wrap(`{\\fontfamily{${n.trim()}}\\selectfont `)(); }, false, offers);
          else if (v !== f.family) spelled(`text${v}`)();
        } }],
      color: { css: f.color ? colorCss(f.color) : null, title: f.color ? `Color ${f.color}: pick another` : 'Color: pick one', run: () => PA.open(ctx.x, ctx.y, 'Color', [{ title: 'Color', inline: true, items: PA.colorRows(ctx, f.color ?? null, colorPick) }]) },
    } };
  }
  /** The text families' names and row samples for a selection `a`–`b`, one look in the format bar's Family dropdown and
   * the menu's Font ▸: each in Latin Modern (Computer Modern's outlines), its sans and typewriter as Latin Modern Math's
   * alphabets; a font package's face has no sample here. */
  function families(ctx: PaCtx, a: number, b: number) {
    const pkgs = [...blank(ctx.all).matchAll(/\\usepackage\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}/g)].map((m) => m[1]).join(','), lm = /\blmodern\b/.test(pkgs);
    const face = (v: string) => FACES.find(([re, k]) => k === v && re.test(pkgs))?.[2] ?? `${lm ? 'Latin Modern' : 'Computer Modern'}${v === 'sf' ? ' Sans' : v === 'tt' ? ' Typewriter' : ''}`;
    const own = blank(ctx.text.slice(a, b)).replace(/\\[A-Za-z@]+\*?|[{}\\]/g, '').replace(/\s+/g, ' ').trim().slice(0, 14) || 'Aa Bb 123';
    const sample = (v: string): PaSample | undefined => FACES.some(([re, k]) => k === v && re.test(pkgs)) ? undefined : { text: alphabet({ sf: 'mathsf', tt: 'mathtt' }[v] ?? 'mathrm', own), font: SAMPLE_FONT };
    return { pkgs, face, sample };
  }
  /** A font offer's row (the font widget's, Custom…): TeX's sample in the same place as a family's. */
  const offerSample = (svg?: string | null): PaSample | undefined => svg ? { svg } : undefined;
  function formatMenu(t: PaTarget, ctx: PaCtx): PaGroup[] {
    const s: [number, number] | null = t.sel;
    if (!s || s[0] === s[1]) return [];
    const [a, b] = s, body = ctx.text.slice(a, b), all = blank(ctx.all), has = (p: string) => new RegExp(`\\\\(?:usepackage|RequirePackage)\\s*(?:\\[[^\\]]*\\])?\\s*\\{[^}]*\\b${p}\\b`).test(all);
    const math = !!R.mathAt(ctx.text, a, b);
    const wrap = (pre: string, post = '}', pkg: string | null = null) => () => {
      const load = pkg ? pkgEdit(ctx.text, ctx.all, pkg) : { have: true as const };
      // a load the printer cannot place: nothing is written, the toast says the line
      if ('line' in load) { ctx.toast(`Needs ${load.line} in the preamble`); return; }
      // each balanced part on its own: a selection across a group's end keeps every brace matched
      const parts = pieces(ctx.text, a, b).map(([x, y]) => ({ from: x, to: y, now: `${pre}${ctx.text.slice(x, y)}${post}` }));
      ctx.write([...'edit' in load ? [load.edit] : [], ...parts]);
    };
    // each row written as the scope spells it (`{\\bf …}` in plain TeX), greyed where nothing fits
    const def = ctx.has ?? scope(null, ctx.all), spelled = (cs: string) => { const sp = spell(cs, def); return sp ? wrap(sp.pre, sp.post) : () => ctx.toast(`\\${cs} is not defined here`); };
    const row = (label: string, cs: string): PaItem => { const sp = spell(cs, def); return sp ? { label, hint: sp.post === '}' && sp.pre === `\\${sp.cs}{` ? `\\${sp.cs}` : `${sp.pre}…${sp.post}`, run: wrap(sp.pre, sp.post) } : { label, hint: `\\${cs}`, disabled: true, title: `\\${cs} is not defined here` }; };
    const fmt: PaItem[] = math
      ? [row('Bold', has('bm') ? 'bm' : has('(?:amsmath|amsbsy|mathtools)') ? 'boldsymbol' : 'mathbf')]
      : [...TEXT_FMT.map(([label, c]) => row(label, c)),
        ...has('ulem') ? [{ label: 'Underline', hint: '\\uline', run: wrap('\\uline{') }] : has('soul') ? [{ label: 'Underline', hint: '\\ul', run: wrap('\\ul{') }] : []];
    const around = formatAround(ctx.text, a, b);
    if (around) fmt.push({ label: 'Remove formatting', hint: ctx.text.slice(around[0], around[2]).trim(), run: () => ctx.write([{ from: around[0], to: around[1], now: ctx.text.slice(around[2], around[3]) }]) });
    // color in math: \mathcolor where the run has it (a newer kernel), else a group, which every kernel takes
    const hasMathColor = def.known && def('mathcolor');
    // the one color menu (PA.colorRows, as TikZ's): the document's colors, xcolor's, More, Mix…, Custom…; none takes none
    const colorPick = (n: string | null) => {
      if (!n) return;
      const inMath = hasMathColor ? `\\mathcolor{${n}}{` : `{\\color{${n}}`;
      const pre = math ? inMath : `\\textcolor{${n}}{`;
      wrap(pre, '}', 'xcolor')();
    };
    const color = PA.colorRows(ctx, null, colorPick).slice(1);
    // in math the alphabets, each with the selection set in it (its letters; `Ab1` for a command alone), the package
    // it needs loaded with it
    const letters = body.replace(/\\[A-Za-z@]+\*?|[^A-Za-z0-9]/g, '').slice(0, 10) || 'Ab1', symb = has('(?:amssymb|amsfonts)');
    const font: PaItem[] = math ? Object.entries(ALPHABETS).map(([cmd, x]) => x.pkg ? { label: x.name, hint: `\\${cmd}${!symb && !(def.known && def(cmd)) ? ` · ${x.pkg}` : ''}`, sample: { text: alphabet(cmd, letters), font: SAMPLE_FONT }, run: wrap(`\\${cmd}{`, '}', !symb && !(def.known && def(cmd)) ? x.pkg : null) } : { ...row(x.name, cmd), sample: { text: alphabet(cmd, letters), font: SAMPLE_FONT } }) : [['Roman', 'textrm', 'rm'], ['Sans serif', 'textsf', 'sf'], ['Typewriter', 'texttt', 'tt']].map(([label, cmd, v]) => ({ ...row(label!, cmd!), sample: families(ctx, a, b).sample(v!) }));
    // in math Custom… is another math font for the document: the installation's, each with TeX's sample of big
    // operators and letters in it, choosing one loads it (a package, or \\setmathfont with unicode-math)
    if (math && ctx.fonts) font.push({ label: 'Custom…', hint: 'math font', run: () => PA.ask(ctx.x, ctx.y, '', 'a math font of this installation', () => {}, false,
      ctx.fonts!(true).then((fs) => fs.map((o): PaItem => ({ label: o.title, hint: o.detail, sample: offerSample(o.svg), run: o.main })))) });
    const size: PaItem[] = math ? [] : SIZE_NAMES.filter(def).map((z) => ({ label: z, hint: `{\\${z} …}`, run: wrap(`{\\${z} `) }));
    // any size: `\fontsize{v}{1.2v}\selectfont`, the baseline at LaTeX's usual 1.2 of the size
    const customSize = () => PA.ask(ctx.x, ctx.y, '12pt', 'the font size with its unit (12pt, 1.2em)', (v) => {
      const m = /^\s*(\d+(?:\.\d+)?)\s*(pt|bp|mm|cm|in|em|ex|pc)\s*$/.exec(v);
      if (!m) { ctx.toast('A size is a number with a unit: 12pt, 4mm, 1.2em'); return; }
      const base = `${+(Number(m[1]) * 1.2).toFixed(2)}${m[2]}`;
      // a size the class's fonts lack (Computer Modern comes in fixed sizes) is scaled with anyfontsize, never substituted
      const fixed = m[2] === 'pt' && sizesOf(all).includes(Number(m[1]));
      wrap(`{\\fontsize{${m[1]}${m[2]}}{${base}}\\selectfont `, '}', fixed ? null : 'anyfontsize')();
    });
    if (!math && def('fontsize')) size.push({ label: 'Custom size…', hint: '\\fontsize', run: customSize });
    return [...math ? [] : [{ title: 'Format bar', inline: true, items: [formatBar(ctx, a, b, wrap, customSize, colorPick, spelled)] }], { title: 'Format', items: fmt }, { title: 'Color', items: color }, { title: 'Font', items: font }, { title: 'Size', items: size }].filter((g) => g.items.length);
  }
  PA.register({
    name: 'format', title: 'Format', category: 'refactor', type: 'refactor', targets: ['source'],
    about: 'The selection bold, italic, emphasized, monospace, small caps or underlined (with ulem or soul), in a color (xcolor loaded), a font family or a size; in math \\bm, \\boldsymbol or \\mathbf, the math alphabets (\\mathrm to \\mathfrak, each with the selection set in it), another math font (Custom…) and \\mathcolor. Remove formatting unwraps the command around it',
    groups: formatMenu,
  });
  /** Insert's rows by group (Math ▸, Floats ▸, Lists ▸, Structure ▸, References ▸, Pictures ▸), each hinted with the LaTeX
   * it writes; Math starts with the Type caret's inline, display and align* math when the caret is there (`ctx.math`). */
  function insertMenu(t: PaTarget, ctx: PaCtx, para: boolean): PaItem[] {
    const at = t.caret ?? t.place ?? t.at ?? 0;
    const math: PaItem[] = ctx.math && t.kind === 'caret' ? [['inline', 'Inline math', ctx.mathInline ?? '\\(…\\)'], ['display', 'Display math', '\\[…\\]'], ['align', 'Aligned', 'align*']]
      .map(([k, label, hint]) => ({ label: label!, hint, run: () => ctx.math!(k!) })) : [];
    // a row whose commands the scope lacks stays out, unless the printer can load their package (a LaTeX preamble)
    const def = ctx.has ?? scope(null, ctx.all), loads = def('usepackage');
    const fits = (k: InsItem) => loads || [...`${typeof k.body === 'function' ? k.body(ctx.text, at) : k.body}${k.wrap ? `\\begin{${k.kind === 'table' ? 'table' : 'figure'}}` : ''}`.matchAll(/\\(?:begin\s*\{([^}]*)\}|([A-Za-z@]+))/g)]
      .every((m) => m[1] ? def('begin') && def(m[1]) : def(m[2]!));
    const rows = R.inserts.filter((k) => (para || !k.flow) && fits(k)).map((k) => ({ group: k.group, label: k.label, hint: k.kind === 'heading' ? `\\${level(ctx.text, at)}{…}` : k.hint, run: () => ctx.insert!(k.kind, t) }));
    return ['Math', 'Floats', 'Lists', 'Structure', 'References', 'Pictures'].map((g) => ({ label: g, items: [...g === 'Math' ? math : [], ...rows.filter((r) => r.group === g).map(({ group: _, ...r }) => r)] }))
      .filter((g) => g.items.length);
  }
  PA.register({
    name: 'insert', title: 'Insert', type: 'insert', targets: ['block', 'place', 'caret'],
    about: 'New content where the PDF or the Typeset view is right-clicked (after the paragraph, or between paragraphs) and at the caret from the Type bar\'s Insert menu: a figure with an image or a drawing, a table, a list, an equation, a heading, a footnote, a citation or reference, a TikZ picture, a forest tree. Its widget opens at once, the package it needs is loaded, one undo step',
    groups(t, ctx) {
      if (!ctx.insert) return [];
      // a mark of the running text (a footnote, a citation) only where a paragraph is
      const para = t.kind === 'caret' || t.place == null && t.block?.what === 'paragraph';
      return [{ title: 'Insert', items: insertMenu(t, ctx, para) }];
    },
  });
  PA.register({
    name: 'link-target', title: 'Edit link target', category: 'refactor', type: 'refactor', targets: ['source', 'link'],
    about: 'The URL of an \\href or \\url: from the source at the call, or from a link on the PDF page (Alt+click edits the link\'s text instead of opening it)',
    groups(t, ctx) {
      // the open file's call at the caret, else the project's call with the clicked link's URL
      const texts: Record<string, string> = t.kind === 'link' && ctx.project ? ctx.project().texts : { [ctx.file ?? '']: ctx.text };
      const file = t.kind === 'link' ? [ctx.file ?? '', ...Object.keys(texts)].find((f) => f in texts && R.linkAt(texts[f]!, null, t.uri)) : ctx.file ?? '';
      const text = file != null ? texts[file] ?? '' : '', l = file == null ? null : R.linkAt(text, t.kind === 'link' ? null : t.at, t.uri);
      if (!l) return [];
      const now = text.slice(...l.url);
      const run = () => PA.ask(ctx.x, ctx.y, now, 'the link\'s target, a URL', (v) => {
        v = v.trim();
        if (!v || v === now) return;
        // \\href reads its URL as an argument: `#` and `%` escaped there, \\url takes them as they are
        const href = text.startsWith('\\href', l.from), e = { from: l.url[0], to: l.url[1], now: href ? v.replace(/(?<!\\)([#%])/g, '\\$1') : v };
        if (file === (ctx.file ?? '') || !ctx.apply) ctx.write([e]); else ctx.apply({ edits: { [file!]: [e] } });
      }, true);
      return [{ title: t.kind === 'link' ? 'Link' : 'Refactor', inline: t.kind === 'link', items: [{ label: 'Edit link target…', hint: now.length > 32 ? `${now.slice(0, 30)}…` : now, run }] }];
    },
  });
})();
