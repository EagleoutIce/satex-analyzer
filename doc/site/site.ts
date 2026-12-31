export {};
type At = Element | { left: number; top: number; right: number; bottom: number };
interface SiteFloat {
  el: HTMLDivElement; show(at: At, html: string, host?: Element | null): void; hide(ms?: number): void; later(f: () => void, ms: number): void;
}
interface SiteTex { language: any; withLetters: (lettersAt: ((line: number, col: number) => string) | null) => any; bib: any; highlighter: any; unbreakable: RegExp }
interface FindingAction { label: string; title: string; cls: string; fix?: Rec }
interface SiteCards {
  findingActions(d: Rec, editable: boolean): FindingAction[];
  ignoresOf(offered: Rec[], d: Rec): Rec[];
  retried<T>(get: () => Promise<T>, empty: T): () => Promise<T>;
  sketchSvg(pic: Rec, fixed?: number): string;
  keyTitle(k: Rec): string;
  chipList(names: string[], chip: (name: string) => string, shown?: number): string;
  explain(r: Rec, brief?: boolean): string;
  brief(r: Rec): string;
  signature(spec: string): string;
  slots(html: string, kinds?: Record<string, string>): string;
  usage(text: string, types?: Record<string, string>): { html: string; kinds: Record<string, string> };
  tex(text: string, link?: boolean): string;
  inline(text: string): string;
  markdown(text: string): string;
  ruleCard(r: Rec, href?: string, own?: boolean): string;
  placeLink(path: string, line: number, file?: string): string;
  upstream(path: string): unknown;
  csChip(name: string): string;
  csName(name: unknown): string;
  value(v: unknown): string;
  esc(s: unknown): string;
  notation(marked: unknown, sketches?: unknown[], picture?: unknown): string;
  withKeys(marked: unknown, keys?: unknown[], fonts?: unknown[], align?: unknown[], ligatures?: unknown[], lines?: unknown[]): string;
  typesetView(rows: Rec[], o?: Rec): string;
  typesetWire(root: HTMLElement): void;
  hover(value: any): any;
  useOf(r: Rec): string;
  duration(ms: number): string;
}
declare global {
  type SatexConfig = { math_environments: string[]; verbatim: string[] };
  type SatexVerbatim = { envs: string[]; lines?: string[]; commands: string[] };
  type SatexRun = { loaded?: string[]; verbatim?: SatexVerbatim; config?: SatexConfig };
  interface Window {
    siteDark: () => boolean;
    siteChristmas(date?: Date): boolean;
    siteCM: { (): Promise<any>; loaded?: Promise<any> };
    siteTex: { (): Promise<SiteTex>; loaded?: Promise<SiteTex> };
    satexVerb: { rule: RegExp; body(m: RegExpMatchArray): { from: number; to: number; close: string } };
    satexConfig: SatexConfig;
    satexEnv: {
      math(env: string): boolean; display(env: string): boolean;
      verbatim(env: string): boolean; lines(env: string): boolean;
    };
    satexRun?: () => SatexRun | undefined;
    satexCards: SiteCards;
    satexTip: { card: SiteFloat; note: SiteFloat };
    satexCalls(gone?: (why: string) => void, silentMs?: number): SatexCalls;
    satexAnswers(box: SharedArrayBuffer): Rec[];
    satexProgress: {
      html(done?: number | null, label?: string): string; set(el: HTMLElement, done?: number | null): void; left(done: number, ms: number): number | null;
    };
    satexEmbedButton(tools: Element | null, snippet: string): void;
    satexRule: { named(name: string): Promise<any>; link(code: string): string };
    satexTiles: (data: Rec[], switches?: Record<string, any> | null) => string;
    satexTileIcon(name: string): string;
    satexClaimWraps: Record<string, [RegExp, string | ((w: string) => string)][]>;
  }
}
interface SatexCalls { ask(send: (req: number) => void, what?: string): Promise<any>; take(data: Rec): boolean; heard(): void; fail(why: Error): void; owes(): string[] }
interface Stream {
  match(re: RegExp | string, consume?: boolean): RegExpMatchArray | boolean | null; eatSpace(): boolean; skipTo(ch: string): boolean; skipToEnd(): void; next(): string | void;
  sol(): boolean; peek(): string | undefined; string: string; pos: number; current(): string; backUp(n: number): void;
}
(() => {
  const root = document.documentElement;
  const dark = () => (root.dataset.theme ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')) === 'dark';
  self.siteDark = dark;
  self.siteChristmas = (date = new Date()) => date.getMonth() === 11 || (date.getMonth() === 0 && date.getDate() <= 6);
  self.satexTablist = (list: HTMLElement) => {
    const tabs = () => [...list.querySelectorAll<HTMLElement>('[role=tab]')];
    const shown = () => tabs().filter((t) => t.offsetParent);
    const rove = () => {
      const all = tabs(), selected = all.find((t) => t.getAttribute('aria-selected') === 'true') ?? all[0];
      for (const t of all) t.tabIndex = t === selected ? 0 : -1;
    };
    list.addEventListener('keydown', (e) => {
      const row = shown(), i = row.indexOf((e.target as Element).closest('[role=tab]') as HTMLElement), n = row.length;
      const to = ({ ArrowLeft: (i + n - 1) % n, ArrowRight: (i + 1) % n, Home: 0, End: n - 1 } as Record<string, number>)[e.key!];
      if (i < 0 || to == null || e.ctrlKey || e.altKey || e.metaKey) return;
      e.preventDefault();
      row[to]!.click();
      shown()[to]?.focus();
    });
    new MutationObserver(rove).observe(list, { subtree: true, childList: true, attributeFilter: ['aria-selected'] });
    rove();
  };
  for (const list of document.querySelectorAll<HTMLElement>('[role=tablist]')) self.satexTablist(list);
  document.addEventListener('click', (e) => {
    const b = (e.target as Element).closest?.('[data-copy]') as HTMLElement | null;
    if (!b) return;
    const say = (copied: boolean, text: string) => {
      b.classList.toggle('copied', copied);
      if (!b.firstElementChild) b.textContent = text;
    };
    const back = () => setTimeout(() => say(false, 'Copy'), 900);
    // without a clipboard (a page not served securely) the call throws: said like a refusal
    Promise.resolve().then(() => navigator.clipboard.writeText(b.dataset.copy!)).then(
      () => { say(true, 'Copied'); back(); },
      () => { say(false, 'Not copied'); back(); },
    );
  });
  for (const pre of document.querySelectorAll<HTMLElement>('body.doc main pre:not(.mermaid)')) {
    const button = Object.assign(document.createElement('button'), { type: 'button', className: 'pill copy-code', textContent: 'Copy' });
    button.dataset.copy = pre.textContent!;
    const box = Object.assign(document.createElement('div'), { className: 'copyable' });
    pre.before(box);
    box.append(pre, button);
  }
  self.satexMoreSides = (left: number, width: number, view: number) =>
    [left > 1 && 'left', left + view < width - 1 && 'right'].filter(Boolean).join(' ');
  for (const box of document.querySelectorAll<HTMLElement>('main :is(pre, table, .table-scroll, .table-wrap, .film-box)')) {
    const mark = () => { box.dataset.more = self.satexMoreSides(box.scrollLeft, box.scrollWidth, box.clientWidth); };
    box.addEventListener('scroll', mark, { passive: true });
    new ResizeObserver(mark).observe(box);
  }
  const button = document.getElementById('theme');
  const label = () => button?.setAttribute('aria-pressed', String(dark()));
  if (button) button.onclick = () => {
    root.dataset.theme = dark() ? 'light' : 'dark';
    try { localStorage.setItem('satex-theme', root.dataset.theme); } catch {}
    label();
  };
  label();
  const menu = document.getElementById('menu'), top = menu?.closest('.top');
  if (menu) {
    const set = (on: boolean) => { top!.classList.toggle('open', on); menu.setAttribute('aria-expanded', String(on)); };
    menu.onclick = () => set(!top!.classList.contains('open'));
    document.addEventListener('click', (e) => { if (!top!.contains(e.target as Node) || (e.target as Element).closest('nav a')) set(false); });
    document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && top!.classList.contains('open')) { set(false); menu.focus(); } });
  }

  self.satexShowTab = (tabs: HTMLElement[], chosen: HTMLElement | undefined) => {
    for (const t of tabs) {
      t.setAttribute('aria-selected', String(t === chosen));
      document.getElementById(t.getAttribute('aria-controls')!)!.hidden = t !== chosen;
    }
  };
  for (const list of document.querySelectorAll<HTMLElement>('.examples > .tabs, .contrast')) {
    const tabs = [...list.querySelectorAll<HTMLElement>('[role=tab]')];
    list.onclick = (e) => {
      const tab = (e.target as Element).closest<HTMLElement>('[role=tab]');
      if (tab) self.satexShowTab(tabs, tab);
    };
  }
  for (const form of document.querySelectorAll<HTMLFormElement>('.db-search')) {
    const input = form.querySelector('input')!;
    const tabs = [...form.parentElement!.querySelectorAll<HTMLElement>('.contrast [role=tab]')];
    form.parentElement!.querySelector('.contrast')!.addEventListener('click', (e) => { const tab = (e.target as Element).closest('[role=tab]'); if (tab) input.value = tab.textContent!; });
    input.addEventListener('input', () => self.satexShowTab(tabs, tabs.find((t) => t.textContent === input.value.trim())));
    form.addEventListener('submit', (e) => { e.preventDefault(); location.href = `${form.getAttribute('action')}#q=${encodeURIComponent(input.value.trim())}`; });
  }
  // Inline `\verb` and verbatim commands of listings and minted. Used by the editor, `tex` below, pdfedit.ts and
  // build.py, which reads this line, so keep it on one line.
  const INLINE_VERB = /(\\(?:verb\*?(?![A-Za-z@*])|lstinline(?![A-Za-z@])(?:\s*\[[^\]\n]*\])?|mintinline(?![A-Za-z@])(?:\s*\[[^\]\n]*\])?(?:\{[^}\n]*\})?))(?:(?<!verb)(?<!verb\*)\{([^}\n]*)\}|([^\s])([^\n]*?)\3)/;
  self.satexVerb = {
    rule: INLINE_VERB,
    body: (m) => { const from = m[1]!.length + 1; return { from, to: from + (m[2] ?? m[4]!).length, close: m[2] != null ? '}' : m[3]! }; },
  };
  const VERB_HERE = new RegExp(`^${INLINE_VERB.source}`);
  const cmAt = document.querySelector<HTMLMetaElement>('meta[name=satex-cm]'), cmUrl = new URL(cmAt?.content ?? 'codemirror.js', cmAt ? location.href : (document.currentScript as HTMLScriptElement).src).href;
  self.siteCM = () => (self.siteCM.loaded ??= import(cmUrl));
  const peAt = document.querySelector<HTMLMetaElement>('meta[name=satex-pe]'), peUrl = new URL(peAt?.content ?? 'pdfedit.js', peAt ? location.href : (document.currentScript as HTMLScriptElement).src).href;
  let peLoad: Promise<any> | null = null;
  const loadPE = () => (peLoad ??= new Promise((ok, bad) => {
    const s = Object.assign(document.createElement('script'), { src: peUrl });
    s.onload = () => ok((self as any).satexPdfEdit);
    s.onerror = () => { peLoad = null; bad(new Error('pdfedit.js did not load')); };
    document.head.append(s);
  }));
  self.siteTex = () => (self.siteTex.loaded ??= (async () => {
    const { language: { StreamLanguage }, stex: { stex }, highlight: hl } = await self.siteCM();
    const t = hl.tags;
    const PARAMS: any[] = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(() => hl.Tag.define(t.variableName));
    const highlighter = hl.tagHighlighter([[t.tagName, 'cmd'], [t.bracket, 'br'], [t.keyword, 'kw'], [t.comment, 'com'], [t.atom, 'atom'],
      [t.number, 'num'], [t.string, 'str'], [t.definition(t.variableName), 'def'], [t.special(t.variableName), 'arg'], ...PARAMS.map((tag, i) => [tag, `p${i + 1}`]), [t.variableName, 'arg'], [t.operator, 'br'], [t.meta, 'magic'], [t.attributeValue, 'magicv'], [t.processingInstruction, 'dir']].map(([tag, c]) => ({ tag, class: `tok-${c}` })));
    // BibTeX (btxdoc § 2): `@type{key, field = value # value}`; `@string`, `@preamble` and `@comment`
    // are commands, not entries. A braced value is TeX: commands, braces and math in the TeX mode's classes.
    const COMMANDS = /^@(string|preamble|comment)\b/i;
    const bib = StreamLanguage.define({
      startState: () => ({ depth: 0, key: false, command: '', field: true }),
      token(s: Stream, st: Rec) {
        if (st.depth === 0) {
          const command = s.match(COMMANDS);
          if (command) { st.command = (command as RegExpMatchArray)[1]!.toLowerCase(); st.key = false; return 'keyword'; }
          if (s.match(/@[A-Za-z]+/)) { st.command = ''; st.key = true; return 'tag'; }
          if ((st.key || st.command) && s.match(/[{(]/)) { st.depth = 1; st.field = true; return 'bracket'; }
          if (s.eatSpace()) return null;
          s.skipTo('@') || s.skipToEnd(); return 'comment';
        }
        if (st.command === 'comment') {
          if (s.match(/[{(]/)) { st.depth++; return 'comment'; }
          if (s.match(/[})]/)) { if (--st.depth === 0) st.command = ''; return 'comment'; }
          s.match(/[^{}()]+/) || s.next(); return 'comment';
        }
        if (st.depth > 1) {
          if (s.match(/\\(?:[A-Za-z@]+|.)/)) return 'tagName';
          if (s.match(/\$/)) return 'atom';
          if (s.match(/[{]/)) { st.depth++; return 'bracket'; }
          if (s.match(/[}]/)) { st.depth--; return 'bracket'; }
          s.match(/[^{}\\$]+/) || s.next(); return 'string';
        }
        if (s.eatSpace()) return null;
        if (st.key) { st.key = false; if (s.match(/[^,\s{}]+/)) return 'atom'; }
        if (s.match(/[{]/)) { st.depth = 2; return 'bracket'; }
        if (s.match(/[})]/)) { st.depth = 0; st.key = false; st.command = ''; return 'bracket'; }
        if (s.match(/"(?:[^"\\]|\\.)*"?/)) return 'string';
        if (s.match(/\d+/)) return 'number';
        if (s.match(/#/)) return 'operator';
        if (s.match(/,/)) { st.field = true; return 'punctuation'; }
        if (s.match(/=/)) { st.field = false; return 'punctuation'; }
        if (s.match(/[A-Za-z_][\w:.+/-]*/)) return st.field ? (st.command === 'string' ? 'variableName.definition' : 'keyword') : 'variableName.special';
        s.next(); return null;
      },
    });
    const MAGIC = /^%\s*(?:!T[eE]X\s+(?:TS-)?[\w-]+\s*=?|arara:)/;
    const EXPL = /^\\(?:__[A-Za-z@_]+:?[A-Za-z]*|[A-Za-z@]+(?:_[A-Za-z@]+)*_[A-Za-z@]{2,}:[A-Za-z]*|[lgcq]_[A-Za-z@_]*_[A-Za-z@]+)/;
    const EXPL_ON = /^\\(?:ExplSyntaxO(n|ff)|ProvidesExpl(?:Package|Class|File))(?![A-Za-z])/;
    // `(?![\w@.])`: a number followed by more of a word (`0B3D91`) is part of that word.
    const NUM = /^[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?(?:(?:true)?(?:pt|pc|in|bp|cm|mm|dd|cc|sp|em|ex|mu|px|nd|nc)|fil{1,3})?(?!\w|\.\d)/;
    const numberIn = (cur: string) => { for (let k = 1; k < cur.length; k++) if (!/[\w@.]/.test(cur[k - 1]!) && /^[-+]?\.?\d/.test(cur.slice(k))) return k; return -1; };
    const VERBATIM = /\\begin\{(lstlisting|verbatim\*?|Verbatim|BVerbatim|minted|comment)\}(?:\[([^\]]*)\])?(?:\{([^}]*)\})?/;
    const COMMENT: [RegExp, string][] = [[/^(python|ruby|r|perl|bash|sh|make|yaml|julia)$/i, '#'], [/^(tex|latex|matlab|octave|erlang|prolog)$/i, '%'], [/^(lua|sql|haskell|ada)$/i, '--'], [/./, '//']];
    const code = (s: Stream, lang: string | null | undefined) => {
      const mark = lang ? COMMENT.find(([re]) => re.test(lang))![1] : null;
      if (mark && s.match(mark)) { s.skipToEnd(); return 'comment'; }
      if (s.match(/^"(?:[^"\\]|\\.)*"?/) || s.match(/^'(?:[^'\\]|\\.)*'?/)) return 'string';
      if (s.match(/^\d[\d._]*(?:e[+-]?\d+)?/i)) return 'number';
      if (s.match(/^[A-Za-z_]\w*(?=\s*\()/)) return 'variableName.function';
      if (s.match(/^[A-Za-z_]\w*/)) return lang ? 'variableName' : null;
      s.next();
      return null;
    };
    const STEX_NAME = /^\\[a-zA-Z@\xc0-\u1fff\u2060-\uffff]+/;
    const texFor = (lettersAt: ((line: number, col: number) => string) | null) => ({
      ...stex,
      tokenTable: { ...stex.tokenTable, ...Object.fromEntries(PARAMS.map((tag, i) => [`param${i + 1}`, tag])) },
      startState: () => ({ ...stex.startState(), magic: false, verb: null, inline: null, opening: null, expl: false, line: 0 }),
      copyState: (st: Rec) => ({ ...stex.copyState(st), magic: st.magic, verb: st.verb, inline: st.inline, opening: st.opening, expl: st.expl, line: st.line }),
      blankLine: (st: Rec) => { st.line++; },
      token: (s: Stream, st: Rec) => {
        if (s.sol()) { st.line++; st.magic = false; if (st.opening) [st.verb, st.opening] = [st.opening, null]; }
        if (st.verb) {
          if (s.sol() && s.match(new RegExp(`^\\s*\\\\end\\{${st.verb.env.replace('*', '\\*')}\\}`), false)) st.verb = null;
          else if (!/^(tex|latex)$/i.test(st.verb.lang ?? '')) return code(s, st.verb.lang);
        }
        if (!st.verb && s.sol()) {
          const open = s.string.match(VERBATIM);
          if (open) st.opening = { env: open[1], lang: open[1] === 'minted' ? open[3] : open[2]?.match(/language\s*=\s*(?:\[[^\]]*\])?\s*(\w+)/)?.[1] ?? null };
        }
        if (st.magic) { s.skipToEnd(); return 'attributeValue'; }
        if (s.sol() && s.match(MAGIC)) { st.magic = true; return 'meta'; }
        if (s.match(/^%\s*\\satex@[A-Za-z]+/)) return 'processingInstruction';
        if (st.inline && s.pos >= st.inline[0] - 1) {
          if (s.pos < st.inline[0] || s.pos >= st.inline[1]) { if (s.pos >= st.inline[1]) st.inline = null; s.next(); return 'bracket'; }
          s.pos = st.inline[1];
          return 'string';
        }
        // a space alone, so a number after it starts its own token (`- 0.05pt`)
        if (s.eatSpace()) return null;
        const verb = !st.inline && s.peek() === '\\' && s.match(VERB_HERE, false);
        if (verb) {
          const at = self.satexVerb.body(verb as RegExpMatchArray);
          st.inline = [s.pos + at.from, s.pos + at.to];
          s.match(/^\\[A-Za-z]+\*?/);
          return 'tag';
        }
        if (lettersAt && s.peek() === '\\') {
          const letters = lettersAt(st.line, s.pos + 1), rest = s.string.slice(s.pos + 1);
          let n = 0;
          while (n < rest.length && (/\p{Alphabetic}/u.test(rest[n]!) || letters.includes(rest[n]!))) n++;
          const ours = s.string.slice(s.pos, s.pos + 1 + Math.max(n, 1));
          if (ours !== (s.string.slice(s.pos).match(STEX_NAME)?.[0] ?? ours)) { s.pos += ours.length; return 'tag'; }
        }
        const on = !lettersAt && s.match(EXPL_ON);
        if (on) { st.expl = (on as RegExpMatchArray)[1] !== 'ff'; return 'tag'; }
        if (!lettersAt && s.match(st.expl ? /^\\[A-Za-z@_:]+/ : EXPL)) return 'tag';
        const param = s.match(/^#+([1-9])/);
        if (param) return `param${(param as RegExpMatchArray)[1]}`;
        if (st.verb == null && !/[\d.]/.test(s.string.charAt(s.pos - 1)) && s.match(NUM)) return 'number';
        if (s.match(/^\d\w*/)) return null;
        if (s.match(/^\\[^A-Za-z@\xc0-\uffff]/)) return 'tag';
        const style = stex.token(s, st), cut = style === 'tag' || style === 'comment' ? -1 : numberIn(s.current());
        if (cut > 0) s.backUp(s.current().length - cut);
        return style;
      },
    });
    const unbreakable = /\\\((?:(?!\\\))[^\n]){0,40}\\\)|\$(?:[^$\\\n]|\\.){1,40}\$|\\(?:[A-Za-z@]+\*?|[^\sA-Za-z@])/g;
    const withLetters = (changes: Parameters<typeof texFor>[0]) => StreamLanguage.define(texFor(changes));
    return { language: withLetters(null), withLetters, bib, highlighter, unbreakable };
  })());

  const duration = (ms: number) => ms < 1000 ? `${Math.round(ms)} ms` : ms < 60e3 ? `${(ms / 1000).toFixed(1)} s` : `${Math.floor(ms / 60e3)} min ${Math.round(ms % 60e3 / 1000)} s`;
  const CHIPS_SHOWN = 10;
  const chipList = (names: string[], chip: (name: string) => string, shown = CHIPS_SHOWN) => `<span class="chips">${names.slice(0, shown).map(chip).join('')}${names.length > shown
    ? `<details class="chip-more"><summary title="show the other ${names.length - shown}">+${names.length - shown}</summary><span class="chips">${names.slice(shown).map(chip).join('')}</span></details>` : ''}</span>`;
  const esc = self.satexEsc;
  const keyTitle = (k: Rec) => `${({ def: 'defines', use: 'refers to' } as Record<string, string>)[k.role] ?? k.kind} ${k.key}${k.role ? ` (${k.kind})` : ''}`;
  const TEX_TOKEN = new RegExp(`${INLINE_VERB.source}|(%[^\\n]*)|(\\\\(?:[A-Za-z@_:]+|.))|([{}[\\]])|(#+\\d)`, 'g');
  const tex = (text: string, link = false) => {
    const src = String(text ?? ''), tok = (c: string, t: string) => `<span class="tok-${c}">${link && c === 'cmd' && /^\\[A-Za-z@_:]+$/.test(t) ? `<a class="cs bl" href="#" data-cs="${t}">${t}</a>` : esc(t)}</span>`;
    let out = '', at = 0;
    for (const m of src.matchAll(TEX_TOKEN)) {
      out += esc(src.slice(at, m.index));
      at = m.index + m[0].length;
      if (m[1]) {
        const v = self.satexVerb.body(m), name = /^\\[a-z]+/.exec(m[1])![0];
        out += tok('cmd', name) + esc(m[0].slice(name.length, v.from - 1)) + tok('br', m[0][v.from - 1]!) + tok('str', m[0].slice(v.from, v.to)) + tok('br', v.close);
      } else out += tok(m[5] ? 'com' : m[6] ? 'cmd' : m[7] ? 'br' : 'arg', m[0]);
    }
    return out + esc(src.slice(at));
  };
  // Security: a message quotes the document, so a command link is made only in satex's own Markdown (`commands`).
  const inline = (t: string, commands = false) => {
    const codes: string[] = [];
    const aside = (html: string) => `\u0000${codes.push(html) - 1}\u0000`;
    const text = esc(t.replace(/\u0000/g, '')).replace(/\\(&(?:amp|lt|gt|quot|#39);|[!-/:-@[-`{-~])|(`+)([^`]|[^`][\s\S]*?[^`])\2(?!`)/g, (_, char, ticks, span) => {
      if (char) return aside(char);
      const code = ticks.length > 1 ? span.trim() : span, at = code.match(/^([\w./-]+\.\w+):(\d+)$/);
      const bar = code.match(/^([\u2588-\u258F]+)(░*)$/);
      return aside(at ? placeLink(at[1]!, +at[2]!) : bar ? `<code class="bar"><b>${bar[1]}</b><i>${bar[2]}</i></code>` : `<code>${code}</code>`);
    });
    // Only inline SVG data URLs become pictures. Tags are set aside so that the rules below act on text alone.
    const shown = text.replace(/!\[([^\]\u0000]*)\]\((data:image\/svg\+xml;[^)\s\u0000]+)\)/g, (_, alt, src) => aside(`<img class="md-img" alt="${alt}" src="${src}">`));
    return (!commands ? shown : shown.replace(/\[([^\]]+)\]\(command:satex\.applyEdit\?([^)\s\u0000]+)\)/g, (_, shown, args) => {
      // `[uri, range, text, exact]`: the value is the action
      let to = '', exact: boolean | null = false;
      try { [, , to, exact] = JSON.parse(decodeURIComponent(args)); } catch {}
      return `${aside(`<a href="#" role="button" class="cmd-edit${exact ? ' exact' : ''}" data-args="${args}" title="write ${exact == null ? '' : 'as '}${esc(to || 'nothing')}${exact == null ? '' : exact ? ' (exact)' : ' (rounded)'}">`)}${shown}</a>`;
    })
      .replace(/\[([^\]]+)\]\(command:satex\.openDialog\?([^ )\u0000]+)(?: &quot;[^)]*&quot;)?\)/g, (_, title, q) => {
        let pos: unknown = null;
        try { pos = JSON.parse(decodeURIComponent(q))?.[0]?.position ?? null; } catch {}
        return pos ? `${aside(`<a href="#" role="button" class="sd-open" data-position="${esc(JSON.stringify(pos))}">`)}${title}</a>` : title;
      }))
      .replace(/\[([^\]]+)\]\((https?:[^)\s\u0000]+)\)/g, (_, title, to) => `${aside(`<a href="${to}" target="_blank" rel="noopener">`)}${title}</a>`).replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>')
      .replace(/\*\(([^*]+)\)\*/g, '<span class="x-from">($1)</span>').replace(/\*([^*\s][^*]*)\*/g, '<em>$1</em>')
      .replace(/\u0000(\d+)\u0000/g, (_, i) => codes[+i]);
  };

  type Args = string[];
  const ARG: Record<string, [string, string | ((a: Args) => string), string | ((a: Args) => string)]> = {
    m: ['mand', '{…}', 'mandatory argument: one token or a {…} group'],
    r: ['mand', (a) => `${a[0]}…${a[1]}`, (a) => `required argument between ${a[0]} and ${a[1]}`],
    R: ['mand', (a) => `${a[0]}…${a[1]}`, (a) => `required argument between ${a[0]} and ${a[1]}, ${a[2]} (with an error) when missing`],
    v: ['mand', '|…|', 'verbatim argument, between two equal characters or in braces'],
    b: ['mand', 'body', 'the environment\'s body, up to its \\end'],
    l: ['mand', '…{', 'everything up to the next {'],
    u: ['mand', (a) => `…${a[0]}`, (a) => `everything up to ${a[0]}`],
    o: ['opt', '[…]', 'optional argument in […]'],
    O: ['opt', (a) => `[${a[0]}]`, (a) => `optional argument in […], ${a[0] === '' ? 'empty' : a[0]} when left out`],
    d: ['opt', (a) => `${a[0]}…${a[1]}`, (a) => `optional argument between ${a[0]} and ${a[1]}`],
    D: ['opt', (a) => `${a[0]}${a[2]}${a[1]}`, (a) => `optional argument between ${a[0]} and ${a[1]}, ${a[2]} when left out`],
    g: ['opt', '{…}?', 'optional argument in {…}'],
    G: ['opt', (a) => `{${a[0]}}?`, (a) => `optional argument in {…}, ${a[0]} when left out`],
    s: ['flag', '*', 'optional star: true when a * follows'],
    t: ['flag', (a) => a[0], (a) => `optional ${a[0]}: true when it follows`],
    e: ['emb', (a) => a[0], (a) => `embellishments: each of ${a[0].split('').join(' ')} may follow, with an argument`],
    E: ['emb', (a) => a[0], (a) => `embellishments ${a[0].split('').join(' ')}, with defaults ${a[1]}`],
  };
  const PARAMS: Record<string, number> = { r: 2, R: 3, d: 2, D: 3, O: 1, G: 1, t: 1, e: 1, E: 2, u: 1 };
  // The placeholders of a primitive's syntax (The TeXbook, chapter 24).
  const SLOT: Record<string, string> = {
    'control sequence': 'a control sequence like \\foo, or an active character', cs: 'a control sequence like \\foo, or an active character',
    'parameter text': 'what a use looks like: #1#2… with any delimiters between them',
    'replacement text': 'the body: what a use expands to, its #1… replaced',
    'balanced text': 'tokens with balanced braces', 'general text': 'a {…} group',
    number: 'an integer: digits, a count register, \\numexpr …', dimen: 'a length: 3pt, \\parindent, \\dimexpr …', glue: 'a length that may stretch: 3pt plus 1fil',
    muglue: 'math glue: 3mu plus 1fill', 'file name': 'a file name, up to a space', equals: 'an optional =', 'optional spaces': 'spaces, skipped',
    filler: 'spaces and \\relax, skipped', token: 'one token', box: 'a box: \\hbox{…}, \\vbox{…}, \\box0 …', rule: 'a rule: \\hrule or \\vrule with its sizes',
    by: 'the keyword by, may be left out', 'optional by': 'the keyword by, may be left out', relation: 'a relation: <, = or >',
    'numeric variable': 'a numeric variable: a count, dimen, skip or muskip register or parameter',
    'math field': 'a math character or a {…} group', 'math character': 'a character in math', delim: 'a delimiter: (, \\langle …', font: 'a font identifier like \\tenrm',
  };
  const slot = (name: string, kind?: string, ty?: string) => {
    const tip = SLOT[name.toLowerCase()] ?? (/^arg\d+$/.test(name) ? `the ${name.slice(3)}. argument${kind ? `, ${KIND[kind]}` : ''}${ty ? `, read as ${ty}` : ''}` : `${name}, read by the command`);
    const named = TY.has(name) ? tyLink(name) : esc(name);
    return `<span class="arg arg-${kind ?? 'slot'}" data-tip="${esc(tip)}">&#x27E8;${named}${ty ? `<small>: ${tyLink(ty)}</small>` : ''}&#x27E9;</span>`;
  };
  const TY = new Set(['number', 'dimen', 'glue', 'muglue', 'control sequence']);
  const tyLink = (t: string) => `<a class="ty${TYPES().has(t) ? '' : ' ty-plain'}" target="_blank" rel="noopener" href="${document.querySelector('a.brand')?.getAttribute('href')?.replace(/index\.html$/, '') ?? ''}wiki/domains.html#argument-types" data-ty="${esc(t)}" data-fam="${esc(TYPES().get(t)?.family ?? '')}"${TYPES().has(t) ? '' : ` title="the type ${esc(t)} in the Ty lattice"`}>${esc(t)}</a>`;
  const TYPES = () => (window.satexTypes ??= new Map((window.satexTypeList ?? []).map((t: Rec): [string, Rec] => [t.name, t])));
  function tyCard(name: string) {
    const types = TYPES(), t = types.get(name);
    if (!t) return '';
    const up: string[] = [];
    for (let x = t; x && x.name !== 'any' && !up.includes(x.name); x = types.get(x.parent)) up.unshift(x.name);
    const below = [...types.values()].filter((x) => x.parent === name && x.name !== name).map((x) => x.name);
    const chips = (names: string[]) => chipList(names, (n) => `<a class="ty ty-chip" href="#" data-ty="${esc(n)}">${esc(n)}</a>`);
    const badge = t.family === 'expl3' ? ' <span class="ty-badge">expl3</span>' : '';
    return `<div class="ty-chain"><b>${esc(name)}</b>${badge}</div><p>${esc(t.about).replace(/`([^`]+)`/g, '<code>$1</code>')}</p>` +
      `<div class="ty-low"><div>${up.length > 1 ? `<div class="ty-below"><span>more general:</span> ${chips(up.slice(0, -1).reverse())}</div>` : ''}` +
      (below.length ? `<div class="ty-below"><span>more specific:</span> ${chips(below)}</div>` : '') +
      `<div class="ty-foot">click: the lattice in the wiki</div></div>${tyMini(name, up.slice(-3, -1), below)}</div>`;
  }
  function tyMini(name: string, above: string[], below: string[]) {
    const W = 150, rows = [...above.map((n) => [n]), [name], ...(below.length ? [below.slice(0, 3)] : [])], gap = 26, H = rows.length * gap + 4;
    const at = rows.map((row, i) => row.map((n, j): [string, number, number] => [n, W * (j + 1) / (row.length + 1), 12 + i * gap]));
    const edges = at.slice(1).flatMap((row, i) => row.map(([, x, y]) => { const [, px, py] = at[i]!.length === 1 ? at[i]![0]! : at[i]!.find(([n]) => n === name)!; return `<line x1="${px}" y1="${py + 5}" x2="${x}" y2="${y - 8}"/>`; }));
    const nodes = at.flat().map(([n, x, y]) => `<text x="${x}" y="${y}" text-anchor="middle"${n === name ? ' class="me"' : ''}>${esc(n.length > 16 ? `${n.slice(0, 15)}…` : n)}</text>`);
    return `<svg class="ty-mini" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" aria-hidden="true">${edges.join('')}${nodes.join('')}</svg>`;
  }
  const clamp = (x: number, lo: number, hi: number) => Math.min(Math.max(x, lo), hi);
  const covered = (at: At) => {
    const inside = (o: Element) => (at as Element).closest && o.contains(at as Element);
    const dialog = document.querySelector('dialog[open]');
    if (dialog && !inside(dialog)) return true;
    const r = (at as Element).getBoundingClientRect?.() ?? at;
    return [...document.querySelectorAll('.ctx:not([hidden]), .cm-tooltip-autocomplete')].some((o) => {
      if (inside(o)) return false;
      const b = o.getBoundingClientRect();
      return r.left < b.right && b.left < r.right && r.top < b.bottom && b.top < r.bottom;
    });
  };
  function floating(cls: string): SiteFloat {
    const el = Object.assign(document.createElement('div'), { className: `tip ${cls}`, hidden: true, role: 'tooltip' });
    let timer = 0, shown = '';
    const later = (f: () => void, ms: number) => { clearTimeout(timer); timer = setTimeout(f, ms); };
    const hide = (ms = 0) => later(() => { el.hidden = true; shown = ''; delete el.dataset.pin; }, ms);
    el.addEventListener('mouseenter', () => clearTimeout(timer));
    el.addEventListener('mouseleave', () => { if (!el.dataset.pin) hide(120); });
    const show = (at: At, html: string, host: Element | null = null) => {
      clearTimeout(timer);
      if (covered(at)) return hide();
      // a modal dialog's top layer hides anything outside it
      const layer = (at as Element).closest?.('dialog[open]') ?? document.querySelector('dialog[open]') ?? document.body;
      if (el.parentElement !== layer) layer.append(el);
      if (el.hidden || html !== shown) { el.innerHTML = html; shown = html; }
      el.hidden = false;
      const a = (at as Element).getBoundingClientRect?.() ?? (at as DOMRect), h = host?.getBoundingClientRect() ?? a, w = el.offsetWidth, ht = el.offsetHeight;
      let left = clamp(a.left, 8, innerWidth - w - 8), top = h.bottom + 6 + ht <= innerHeight ? h.bottom + 6 : h.top - ht - 6;
      if (top < 8) { top = clamp(a.top, 8, innerHeight - ht - 8); left = h.right + 6 + w <= innerWidth ? h.right + 6 : Math.max(8, h.left - w - 6); }
      Object.assign(el.style, { left: `${left}px`, top: `${top}px` });
    };
    return { el, show, hide, later };
  }
  self.satexEmbedButton = (tools, snippet) => {
    if (!tools || tools.querySelector('.embed-open')) return;
    const b = Object.assign(document.createElement('button'), { type: 'button', className: 'pill embed-open', title: 'Copy the snippet that embeds this pad in a page. A pick posts {type: \'satex-draw\', text, package} to that page' });
    b.setAttribute('aria-label', 'Copy the embed snippet');
    b.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"/></svg>';
    const offer = () => {
      tips.card.show(b, `<p>Copy this into your page:</p><textarea class="embed-snippet" readonly rows="4">${esc(snippet)}</textarea>`);
      tips.card.el.dataset.pin = '1';
      tips.card.el.querySelector('textarea')?.select();
    };
    b.onclick = () => {
      const done = () => { tips.note.show(b, `Embed snippet copied: <code>${esc(snippet)}</code>`); tips.note.hide(4000); };
      if (navigator.clipboard?.writeText) navigator.clipboard.writeText(snippet).then(done, offer);
      else offer();
    };
    tools.append(b);
  };
  {
    let downOut: HTMLDialogElement | null = null;
    const outside = (e: MouseEvent) => {
      const d = e.target instanceof HTMLDialogElement && e.target.open && e.target.matches(':modal') ? e.target : null;
      const r = d?.getBoundingClientRect()!;
      return d && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) ? d : null;
    };
    document.addEventListener('pointerdown', (e) => { downOut = outside(e); });
    document.addEventListener('click', (e) => {
      const d = outside(e);
      if (d && d === downOut) { if (d.requestClose) d.requestClose(); else if (d.dispatchEvent(new Event('cancel', { cancelable: true }))) d.close(); }
      downOut = null;
    });
  }
  if (/^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname)) {
    for (const v of document.querySelectorAll('a.version')) {
      if (v.querySelector('.ver-local')) continue;
      v.insertAdjacentHTML('beforeend', '<span class="ver-local"> · local</span>');
      v.title = `${v.title} · served from this machine`;
    }
  }
  const tips = self.satexTip = { card: floating('tip-card'), note: floating('tip-note') };
  // The answers a worker put into the shared `box` since the last call (worker.ts `answerInto`). A page busy with keys
  // gets no message: the browser hands it input and frames first.
  self.satexAnswers = (box) => {
    const counts = new Int32Array(box, 0, 2), ring = new Uint8Array(box, 8);
    const from = Atomics.load(counts, 1), to = Atomics.load(counts, 0);
    const bytes = Uint8Array.from({ length: (to - from) | 0 }, (_, i) => ring[((from + i) >>> 0) % ring.length]!);
    Atomics.store(counts, 1, to);
    return new TextDecoder().decode(bytes).split('\n').filter(Boolean).map((line) => JSON.parse(line));
  };
  self.satexCalls = (gone, silentMs = 300000) => {
    const owed = new Map<number, { resolve(v: any): void; reject(e: Error): void; what: string }>();
    let last = 0, dog = 0;
    const heard = () => { clearTimeout(dog); if (gone && owed.size) dog = setTimeout(() => gone(`said nothing for ${Math.round(silentMs / 1000)} s`), silentMs) as unknown as number; };
    return {
      ask: (send, what = '') => new Promise((resolve, reject) => {
        const req = ++last;
        owed.set(req, { resolve, reject, what });
        heard();
        try { send(req); } catch (e) { owed.delete(req); heard(); reject(e); }
      }),
      take(data) {
        const w = owed.get(data.req);
        owed.delete(data.req);
        heard();
        if (data.type === 'error') w?.reject(new Error(data.message.split('\n')[0])); else w?.resolve(data);
        return !!w;
      },
      heard,
      fail(why) { const all = [...owed.values()]; owed.clear(); heard(); for (const w of all) w.reject(why); },
      owes: () => [...owed.values()].map((w) => w.what),
    };
  };
  self.satexProgress = {
    html: (done = null, label = 'progress') => `<span class="sx-progress${done == null ? ' sx-busy' : ''}" role="progressbar" aria-label="${esc(label)}" aria-valuemin="0" aria-valuemax="100"${done == null ? '' : ` aria-valuenow="${Math.round(done * 100)}"`} style="--done: ${done ?? 0}"><span class="sx-fill"></span></span>`,
    set(el, done = null) {
      el.hidden = false;
      el.classList.toggle('sx-busy', done == null);
      el.style.setProperty('--done', String(done ?? 0));
      if (done == null) el.removeAttribute('aria-valuenow'); else el.setAttribute('aria-valuenow', String(Math.round(done * 100)));
    },
    left: (done, ms) => (done > 0.05 && done < 1 ? Math.max(1, Math.round((ms * (1 - done)) / done / 1000)) : null),
  };
  {
    const { note } = tips;
    // A native `title` would add the browser's own tooltip, so the note takes it while the pointer is there.
    let titled: HTMLElement | null = null;
    const untitle = () => { if (titled) { titled.title = titled.dataset.title!; delete titled.dataset.title; titled = null; } };
    const gone = () => !!titled && !(titled.isConnected && titled.checkVisibility({ visibilityProperty: true }));
    // where the pointer was last moved to: a browser also says `mouseover` when the page changes under a resting one
    let rest = [NaN, NaN];
    document.addEventListener('mousemove', (e) => { const moved = e.clientX !== rest[0] || e.clientY !== rest[1]; rest = [e.clientX, e.clientY]; if (moved && gone()) over(e); }, true);
    const over = (e: MouseEvent) => {
      if (document.querySelector('.pa-menu')) { untitle(); note.hide(); return; }
      if ((e.target as Element).closest?.('.tip-note') && !note.el.hidden) return;
      const a = (e.target as Element).closest?.('a.ty[data-ty]'), chip = (e.target as Element).closest?.('.arg[data-tip], svg.map [data-tip]');
      const ty = a?.dataset.ty ?? chip?.querySelector('a.ty[data-ty]')?.dataset.ty;
      const card = ty ? tyCard(ty) : '', html = card || (chip ? `<div class="ty-what">${esc(chip.dataset.tip)}</div>` : '');
      const t = !html && ((e.target as Element).closest?.('[title]') ?? (titled?.contains(e.target) ? titled : null));
      if (t) {
        if (t === titled) { if (!note.el.hidden) note.show(t, esc(t.dataset.title), t.closest('.tip')); return; }
        const again = !note.el.hidden && gone() && t.title === titled!.dataset.title;
        untitle();
        if (!t.title.trim()) return;
        titled = t as HTMLElement;
        t.dataset.title = t.title;
        t.removeAttribute('title');
        const open = () => { if (titled === t) note.show(t, esc(t.dataset.title), t.closest('.tip')); };
        if (again) open(); else note.later(open, 450);
        return;
      }
      if (!html && !note.el.hidden && gone() && e.clientX === rest[0] && e.clientY === rest[1]) return note.hide(3000);
      untitle();
      if (!html) { if (!(e.target as Element).closest?.('.tip-note')) note.hide(250); return; }
      note.show((chip ?? a)!, html, (chip ?? a)!.closest('.tip, .cm-tooltip'));
    };
    document.addEventListener('mouseover', over);
    document.addEventListener('click', (e) => {
      const chip = (e.target as Element).closest?.('.tip-note a.ty-chip');
      if (!chip) return;
      e.preventDefault();
      note.el.innerHTML = tyCard(chip.dataset.ty);
    });
    document.addEventListener('contextmenu', () => { untitle(); note.hide(); }, true);
    // Hiding an open card on the press would swallow the click inside it.
    document.addEventListener('pointerdown', (e) => { if ((e.target as Element).closest?.('.tip-note, .tip-card')) return; untitle(); note.hide(); if (!(e.target as Element).closest?.('.tip-card')) tips.card.hide(); }, true);
  }
  // A failed load is not kept, so a network error does not blank every card until reload.
  function retried<T>(get: () => Promise<T>, empty: T): () => Promise<T> {
    let p: Promise<T> | null = null;
    return () => p ??= get().catch(() => { p = null; return empty; });
  }
  {
    const meta = document.querySelector('meta[name=satex-cards]'), base = meta ? new URL('.', new URL(meta.content, location.href)).href : '';
    const load = retried(() => meta ? fetch(meta.content).then((r) => r.json()) : Promise.resolve({}), {});
    const lean = (() => { try { return JSON.parse(document.getElementById('lean-decls')?.textContent ?? '{}'); } catch { return {}; } })();
    const go = (href: string) => esc(new URL(href, base).href);
    const csCard = (name: string, c: Rec) => {
      const chip = (t: unknown, cls = '') => `<span class="cs-chip ${cls}">${esc(t)}</span>`;
      const sem = c.sem;
      return `<div class="cs-card"><div class="cs-head"><b>${esc(name)}</b>${c.k ? chip(c.k, 'cs-k') : ''}${c.pkg ? chip(`from ${c.pkg}`) : ''}${c.re ? chip(`redefined by ${c.re}`) : ''}${c.e ? chip(c.e) : ''}</div>` +
        (c.pv ? `<div class="cs-pv">${c.pv}</div>` : '') +
        (c.sig ? `<div class="cs-sig"><code>${esc(c.sig)}</code></div>` : '') +
        (c.doc ? `<p>${esc(c.doc).replace(/`([^`]+)`/g, '<code>$1</code>')}</p>` : '') +
        (sem ? `<div class="cs-sem"><a href="${go(sem.row)}">${esc(sem.kind)}</a>` +
          (sem.rules?.length ? ` · rule ${sem.rules.map(([n, h]: string[]) => `<a href="${go(h)}">${esc(n)}</a>`).join(', ')}` : '') +
          (sem.rust ? ` · <a href="${esc(sem.rust[1])}">${esc(sem.rust[0])}</a>` : '') + (sem.refs?.length ? ` · ${sem.refs.map(([t, u]: string[]) => u ? `<a href="${esc(u)}">${esc(t)}</a>` : esc(t)).join(', ')}` : '') + '</div>' : '') +
        (c.at ? `<div class="cs-src">defined at ${esc(c.at)}</div>` : '') + '</div>';
    };
    const leanCard = (name: string, d: Rec) => `<div class="cs-card"><div class="cs-head"><b>${esc(name.replace(/^Satex\./, ''))}</b><span class="cs-chip cs-k">${esc(d.k)}</span></div>` +
      (d.t ? `<div class="cs-sig"><code>${esc(d.t)}</code></div>` : '') +
      (d.d ? `<p>${esc(d.d).replace(/`([^`]+)`/g, '<code>$1</code>')}</p>` : '') + `<div class="cs-src">${esc(d.f)}.lean:${d.l}</div></div>`;
    document.addEventListener('mouseover', async (e) => {
      const cs = (e.target as Element).closest?.('code.cs[data-cs] span[data-cs], code.cs[data-cs], pre.tex [data-cs]'), ln = (e.target as Element).closest?.('[data-lean]');
      const el = cs ?? ln;
      if (!el) return;
      let html = '';
      if (cs) { const c = (await load())[cs.dataset.cs!]; html = c ? csCard(cs.dataset.cs!, c) : ''; }
      else if (ln && lean[ln.dataset.lean!]) html = leanCard(ln.dataset.lean!, lean[ln.dataset.lean!]);
      if (html && el.matches(':hover')) tips.note.show(el, html, el.closest('.tip, .cm-tooltip'));
    });
  }
  {
    const meta = document.querySelector('meta[name=satex-cli]');
    const load = retried(() => fetch(meta!.content).then((r) => r.json()), null);
    const caret = (x: number, y: number): [Node?, number?] => {
      const p = document.caretPositionFromPoint?.(x, y);
      if (p) return [p.offsetNode, p.offset];
      const r = document.caretRangeFromPoint?.(x, y);
      return r ? [r.startContainer, r.startOffset] : [];
    };
    for (const code of document.querySelectorAll('pre > code')) {
      const text = code.textContent, lines = text.split('\n');
      if (!/^\$ satex\s/.test(lines[0] ?? '') || code.dataset.out) continue;
      code.dataset.out = '1';
      const omitted = +(text.match(/… (\d+) more lines? omitted/)?.[1] ?? 0), shown = lines.slice(1).filter((l) => l && !l.startsWith('… ')).length;
      const body = (l: string) => esc(l).replace(/(\\[A-Za-z@]+)|([\w./-]+\.(?:tex|sty|cls|ltx|bib|aux|def)(?::\d+(?::\d+)?)?)|(\b\d+(?:\.\d+)?\b)/g,
        (m, cs, loc, num) => cs ? `<span class="tok-cmd">${cs}</span>` : loc ? `<span class="out-loc">${loc}</span>` : `<span class="tok-num">${num}</span>`);
      const header = (l: string) => /^[a-z][\w-]*(\s{2,}[a-z][\w-]*)+\s*$/.test(l);
      code.innerHTML = lines.map((l, i) => i === 0 ? `<span class="out-cmd">${esc(l)}</span>` : l.startsWith('… ') ? `<span class="out-omit">${esc(l)}</span>`
        : i === 1 && header(l) ? `<span class="out-head">${esc(l)}</span>` : body(l)).join('\n');
      code.parentElement!.classList.add('out-block');
      code.parentElement!.insertAdjacentHTML('beforeend', `<span class="out-meta" aria-hidden="true">${shown} ${shown === 1 ? 'line' : 'lines'} shown${omitted ? `, ${omitted} omitted` : ''} · the output of this command when the page was built</span>`);
    }
    let last = '';
    if (meta && self.satexCli) document.addEventListener('mousemove', async (e) => {
      const code = (e.target as Element).closest?.('pre > code');
      if (!code || !/(^|\n)\s*(\$\s+)?satex\s/.test(code.textContent)) return;
      const [node, offset] = caret(e.clientX, e.clientY);
      if (!node || !code.contains(node)) return;
      const walk = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      let at = 0;
      while (walk.nextNode() && walk.currentNode !== node) at += (walk.currentNode as Text).data.length;
      at += offset!;
      const text = code.textContent, start = text.lastIndexOf('\n', at - 1) + 1, line = text.slice(start, (text.indexOf('\n', at) + 1 || text.length + 1) - 1);
      const t = await load();
      const hit = t && /^\s*(\$\s+)?satex\s/.test(line) ? self.satexCli.at(t, line, at - start) : null;
      const key = hit ? `${start}:${hit.from}` : '';
      if (key === last) return;
      last = key;
      if (!hit) return tips.note.hide(250);
      const range = document.createRange(), walk2 = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
      let seen = 0;
      for (let n; (n = walk2.nextNode());) {
        const len = (n as Text).data.length;
        if (seen + len > start + hit.from && !(range.startContainer as Text).data) range.setStart(n, start + hit.from - seen);
        if (seen + len >= start + hit.to) { range.setEnd(n, start + hit.to - seen); break; }
        seen += len;
      }
      const html = self.satexCli.card(hit);
      if (html) tips.note.show(range.getBoundingClientRect(), html, code.closest('.tip, .cm-tooltip'));
    });
  }
  const typesOf = (r: Rec): Record<string, string> => Object.fromEntries((r.types ?? []).map((t: string) => t.match(/^#(\d+) (.+)$/)).filter(Boolean).map(([, n, t]: RegExpMatchArray) => [`arg${n}`, t]));
  const KIND: Record<string, string> = { mand: 'mandatory', opt: 'optional', emb: 'an embellishment' };
  const slots = (html: string, kinds: Record<string, string> = {}) => html.replace(/⟨([^⟩<]+)⟩/g, (m, n, at: number) =>
    slot(n, kinds[n] ?? (/\{(?:<\/span>)?$/.test(html.slice(0, at)) ? 'mand' : /\[(?:<\/span>)?$/.test(html.slice(0, at)) ? 'opt' : undefined)));
  function usage(text: string, types: Record<string, string> = {}) {
    const kinds: Record<string, string> = {};
    types = { ...types };
    let n = 0;
    const numbered = String(text ?? '').replace(/([{[(<])(\d)(?=[}\])>])|\[([^\]⟨⟩]*)\]/g, (m: string, open: string, d: string, dflt: string, at: number, all: string) => {
      if (d && +d === n + 1) { n = +d; return m; }
      if (m[0] !== '[') return m;
      const next = /[{[(<](\d)[}\])>]/.exec(all.slice(at + (d ? 3 : m.length)));
      if (!next || +next[1]! !== n + 2) return m;
      n++;
      return d ? `[${n}` : `[${n}]`;
    });
    n = 0;
    const marked = numbered.replace(/([{[(<]?)(⟨arg(\d+)⟩|\d)(?:: ([^}\])>⟩]+))?([}\])>]?)(\??)/g, (m: string, open: string, arg: string, k: string, ty: string, close: string, opt: string, at: number, all: string) => {
      if (!k && (!open || !close || +arg !== n + 1)) return m;
      n = k ? +k : n + 1;
      if (ty) types[`arg${n}`] = ty;
      if (open) kinds[`arg${n}`] = open === '[' ? 'opt' : !opt ? 'mand' : open === '{' && /[^A-Za-z0-9\s\]})>]/.test(all[at - 1] ?? '') ? 'emb' : 'opt';
      return `${open}\uE000${n}\uE001${close}${opt}`;
    }).replace(/^(\\[A-Za-z@]+)\*\??/, '$1\uE002');
    const html = slots(tex(marked), kinds).replace(/\uE000(\d+)\uE001/g, (m, k) => slot(`arg${k}`, kinds[`arg${k}`], types[`arg${k}`]))
      .replace('\uE002', '<span class="arg arg-flag" title="the star: the starred form">*</span>');
    return { html, kinds };
  }
  function signature(spec: string) {
    const out: { key?: string; html: string }[] = [];
    let i = 0, prefix = '';
    const group = () => {
      if (spec[i] === '{') {
        let depth = 0, j = i;
        do { depth += spec[j] === '{' ? 1 : spec[j] === '}' ? -1 : 0; j++; } while (j < spec.length && depth);
        const g = spec.slice(i + 1, j - 1);
        i = j;
        return g;
      }
      if (spec[i] === '\\') { const m = spec.slice(i).match(/^\\(?:[A-Za-z@]+|.)/)!; i += m[0].length; return m[0]; }
      return spec[i++] ?? '';
    };
    while (i < spec.length) {
      const c = spec[i]!;
      if (/\s/.test(c)) { i++; continue; }
      if (c === '⟨') { const j = spec.indexOf('⟩', i); out.push({ key: spec.slice(i, j + 1), html: slot(spec.slice(i + 1, j)) }); i = j + 1; continue; }
      if (c === '‹') { const j = spec.indexOf('›', i); const lit = spec.slice(i + 1, j < 0 ? spec.length : j); out.push({ key: lit, html: `<span class="arg arg-lit" title="text the command requires here">${esc(lit)}</span>` }); i = j < 0 ? spec.length : j + 1; continue; }
      if (c === '[') { const j = spec.indexOf(']', i); const lit = spec.slice(i + 1, j < 0 ? spec.length : j); out.push({ key: `[${lit}]`, html: `<span class="arg arg-lit arg-optlit" title="optional text: may be left out">${esc(lit)}<small>optional</small></span>` }); i = j < 0 ? spec.length : j + 1; continue; }
      if (c === '…') { out.push({ html: '<span class="arg arg-more" title="SaTeX saw no more: the command may read further arguments">…</span>' }); i++; continue; }
      if (c === '+' || c === '!') { prefix += c; i++; continue; }
      if (c === '>') { i++; group(); prefix += '>'; continue; }
      i++;
      const a = Array.from({ length: PARAMS[c] ?? 0 }, group);
      const key = `${prefix}${c}${a.map((x) => `{${x}}`).join('')}`;
      if (!ARG[c]) { out.push({ key, html: `<span class="arg arg-slot" title="argument type ${esc(c)}"><b>${esc(c)}</b></span>` }); prefix = ''; continue; }
      const [cls, shape, tip] = ARG[c]!.map((x) => typeof x === 'function' ? x(a) : x) as string[];
      const extra = (prefix.includes('+') ? ', may hold paragraphs (+)' : '') + (prefix.includes('!') ? ', no spaces before it (!)' : '') + (prefix.includes('>') ? ', processed first (>)' : '');
      const label = `${prefix.replace('>', '')}${c}${'ORDGE'.includes(c) ? `{${a.at(-1)}}` : ''}`;
      out.push({ key, html: `<span class="arg arg-${cls}" title="${esc(c)}: ${esc(tip + extra)}"><b>${esc(label)}</b><small>${esc(shape)}</small></span>` });
      prefix = '';
    }
    const runs: { key?: string; html: string; n: number }[] = [];
    for (const x of out) { const last = runs.at(-1); if (last && x.key && last.key === x.key) last.n++; else runs.push({ ...x, n: 1 }); }
    return `<span class="sig">${runs.map((r) => r.n > 1 ? r.html.replace(/<\/span>$/, `<small class="times">×${r.n}</small></span>`) : r.html).join('')}</span>`;
  }
  const argumentCount = (t: Rec) => {
    const n = (k: number) => `${k} argument${k === 1 ? '' : 's'}`;
    return t.max == null ? `at least ${n(t.min ?? 0)}` : t.min === t.max ? (t.min ? n(t.min) : 'no arguments') : `${t.min}–${t.max} arguments`;
  };
  function upstream(path: unknown): [string, string] | null {
    const m = String(path ?? '').match(/(?:^|\/)tex\/latex\/([^/]+)\/[^/]+$/);
    if (!m) return null;
    const dir = m[1]!;
    if (dir === 'base') return ['https://github.com/latex3/latex2e/tree/HEAD/base', 'latex2e'];
    if (['tools', 'amsmath', 'graphics', 'cyrillic', 'firstaid', 'latex-lab'].includes(dir)) return [`https://github.com/latex3/latex2e/tree/HEAD/required/${dir}`, 'latex2e'];
    if (/^l3/.test(dir)) return [`https://github.com/latex3/latex3/tree/HEAD/${dir}`, 'latex3'];
    return [`https://ctan.org/pkg/${dir}`, 'CTAN'];
  }
  function placeLink(path: string, line: number, file = String(path).split('/').pop()!) {
    const play = document.body.classList.contains('play');
    const home = document.querySelector('a.brand')?.getAttribute('href')?.replace(/index\.html$/, '') ?? '';
    const href = play ? '#' : `${home}play/index.html#open=${encodeURIComponent(path)}:${line}`;
    const up = upstream(path);
    return `<a class="place" href="${esc(href)}" data-path="${esc(path)}" data-line="${line}" title="open ${esc(path)} at line ${line}">${esc(file)}:${line}</a>` +
      (up ? ` <a class="upstream" href="${esc(up[0])}" target="_blank" rel="noopener" title="the sources of ${esc(file)} in ${esc(up[1])}">source ↗</a>` : '');
  }
  const csName = (name: unknown) => esc(String(name ?? '').replace(/^\\ $/, '\\␣'));
  const csChip = (name: string) => `<a class="cs" href="#" data-cs="${esc(name)}">${csName(name)}</a>`;
  const pkgChip = (kind: string, name: string) => `<span class="cache-kind k-${kind}" title="${kind === 'kernel' ? 'defined by the kernel' : `from the ${kind} ${esc(name)}`}">${esc(name)}</span>`;
  const traceButton = (r: Rec) => !document.body.classList.contains('play') || !/^\\/.test(r.name) ? ''
    : r.uses !== 0 && ((self as Rec).satexCalled?.(r.name) ?? true) ? ` <button type="button" class="small ghost x-trace" data-trace="${esc(r.name)}" title="step through how a call of ${csName(r.name)} expands">Trace</button>`
      : ` <button type="button" class="small ghost x-trace" data-try="${esc(r.effective ?? r.name)}" title="the project never calls ${csName(r.name)}: try a call in a scratch run, its arguments yours to fill in">Try</button>`;
  function chainOf(chain: Rec[], keep = 2): string {
    const step = (c: Rec) => {
      const what = c.role === 'kernel' ? 'kernel' : c.package ? `${c.from ?? 'package'} ${esc(c.package)}` : 'document';
      const saves = c.saved?.length ? ` <span class="muted">saves the old meaning as ${c.saved.map((x: string) => csChip(x)).join(' ')}</span>` : '';
      const role = c.role === 'kernel' ? '' : c.role === 'in force' ? ' in force here' : ' redefined';
      return `<span class="x-step"><a class="place" href="#" data-path="${esc(c.path)}" data-line="${c.line}" title="open ${esc(c.path)} at line ${c.line}">${esc(c.file)}:${c.line}</a> <span class="muted">(${what}${role})</span>${saves}</span>`;
    };
    const hidden = chain.length > keep ? chain.slice(0, -keep) : [];
    const early = hidden.length ? `<details class="x-more"><summary>+${hidden.length} earlier</summary>${hidden.map(step).join(' → ')} →</details> ` : '';
    return early + chain.slice(hidden.length).map(step).join(' → ');
  }
  function chainRow(r: Rec) {
    const alts = r.one_of?.filter((a: Rec) => a.chain?.length);
    if (alts?.length) return alts.map((a: Rec) => `<div>${chainOf(a.chain)}</div>`).join('');
    return r.chain?.length ? chainOf(r.chain) : '';
  }
  const RAW = 'satex-body-raw', BODY_LINES = 4;
  function bodyOf(r: Rec) {
    if (r.body === '') return '<span class="muted">empty</span>';
    const pre = (t: string, cls = '') => `<pre class="x-body x-clamp${cls}"><code>${tex(t, true)}</code></pre>`;
    const long = [r.body, r.pretty ?? ''].some((t: string) => t.split('\n').length > BODY_LINES || t.length > BODY_LINES * 60);
    const all = long ? '<button type="button" class="x-all" aria-expanded="false">all of it</button>' : '';
    if (!r.pretty) return `<div class="x-bodies" data-shown="raw">${pre(r.body)}${all}</div>`;
    const raw = (() => { try { return localStorage.getItem(RAW) !== '0'; } catch { return true; } })();
    return `<div class="x-bodies" data-shown="${raw ? 'raw' : 'pretty'}"><button type="button" class="x-pretty" aria-pressed="${!raw}" title="pretty print: one statement per line, groups and conditionals indented">pretty</button>` +
      pre(r.pretty, ' x-body-pretty') + pre(r.body, ' x-body-raw') + all + '</div>';
  }
  document.addEventListener('click', (e) => {
    const a = (e.target as Element).closest?.('.x-all');
    if (a) { const open = a.closest('.x-bodies')!.classList.toggle('x-open'); a.setAttribute('aria-expanded', String(open)); a.textContent = open ? 'first lines' : 'all of it'; return; }
    const b = (e.target as Element).closest?.('.x-pretty');
    if (!b) return;
    const box = b.closest<HTMLElement>('.x-bodies')!, raw = box.dataset.shown === 'pretty';
    box.dataset.shown = raw ? 'raw' : 'pretty';
    b.setAttribute('aria-pressed', String(!raw));
    try { localStorage.setItem(RAW, raw ? '1' : '0'); } catch { }
  });
  function explain(r: Rec, brief = false) {
    const rows: [string, string][] = [];
    const primitive = r.kind === 'primitive';
    const link = r.reference ? `<a href="${esc(r.reference)}" target="_blank" rel="noopener">${esc(r.documentation ?? 'documentation')} ↗</a>` : '';
    const from = r.does_from && r.does_from !== 'satex' ? ` <span class="muted">(from ${esc(r.does_from)}${r.via ? `, as ${esc(r.via)}` : ''})</span>` : '';
    const none = !r.does && r.tried?.length ? `<span class="muted">No documentation found (tried ${esc(r.tried.join(', '))}).</span>` : '';
    if (r.does || link || none) rows.push(['docs', [r.does && esc(r.does) + from, none, link].filter(Boolean).join(' · ')]);
    if (r.signature) {
      const counted = (r.signature.match(/⟨[^⟩]*⟩|[mrRvbluoOdDgGste]/g) ?? []).length;
      const more = r.takes && !r.signature.endsWith('…') && !(r.takes.min <= counted && (r.takes.max ?? Infinity) <= counted);
      rows.push(['signature', signature(r.signature) + (more ? ` <span class="muted">reads ${argumentCount(r.takes)} with what it calls</span>` : '')]);
    } else if (r.takes) rows.push(['arguments', argumentCount(r.takes)]);
    const types = typesOf(r);
    if (r.syntax) rows.push(['usage', `<code class="usage">${slots(esc(r.syntax))}</code>`]); // a primitive's TeXbook syntax
    else if (r.effective && r.effective !== r.name) rows.push(['usage', `<code class="usage">${usage(r.effective, types).html}</code>`]);
    if (r.types?.length) rows.push(['types', `<span class="chips">${Object.entries(types).map(([n, t]) => `<span class="x-type"><code>#${n.slice(3)}</code> ${tyLink(t)}</span>`).join('')}</span>`]);
    if (r.tag === 'register' && r.value != null) rows.push(['value', `<code>${esc(r.value)}</code> <span class="muted">when the run ends</span>`]);
    if (r.forms?.length) rows.push(['forms', r.forms.map((f: string) => `<code>${esc(f)}</code>`).join(' ')]);
    if (!primitive && r.body != null) rows.push(['body', bodyOf(r)]);
    if (r.by) rows.push(['by', csChip(r.by)]);
    if (r.one_of?.length) {
      const by = new Map<string, number[]>();
      for (const a of r.one_of) by.set(a.body ?? '', [...(by.get(a.body ?? '') ?? []), a.line]);
      rows.push(['one of, by path', [...by].map(([b, ls]) => `${b ? `<code>${esc(b)}</code>` : '<span class="muted">(empty)</span>'} <span class="muted">(line${ls.length > 1 ? 's' : ''} ${ls.join(', ')})</span>`).join(' / ')]);
    }
    const along = r.together ?? [], own = r.together_internal ?? [];
    if (along.length || own.length) rows.push(['made with it', chipList(along, csChip) +
      (own.length ? `<details class="x-more"><summary>${own.length} internal</summary>${chipList(own, csChip)}</details>` : '')]);
    const owner = r.class ? pkgChip('class', r.class) : r.package ? (r.package === 'kernel' ? pkgChip('kernel', 'the kernel') : pkgChip('package', r.package)) : '';
    if (r.path && r.line) rows.push(['defined at', `${placeLink(r.path, r.line, r.file)}${owner ? ` ${owner}` : ''}`]);
    else if (owner) rows.push(['from', owner]);
    const redefined = chainRow(r);
    if (redefined) rows.push(['redefined by', redefined]);
    if (r.context) rows.push(['context', esc(r.context)
      .replace(/: ([^:]+?)(?=, in |, outside|$)/g, (m, list) => `: ${list.split(', ').map((e: string) => `<code class="cs-ref env-ref" data-cs="\\${e}" tabindex="0">${e}</code>`).join(' ')}`)
      .replace(/(^|[\s(])(\\[A-Za-z@]+)/g, (m, pre, cs) => `${pre}<code class="cs-ref" data-cs="${cs}" tabindex="0">${cs}</code>`)]);
    if (r.uses != null) rows.push(['uses', r.uses ? `${r.uses} in this run` : 'none in this run']);
    if (!brief) for (const [key, label] of [['expands', 'always expands'], ['may_expand', 'may expand']]) if (r[key]?.length) rows.push([label, chipList(r[key], csChip)]);
    const made = r.creates ?? [], inner = r.creates_internal ?? [];
    if (made.length || inner.length) rows.push(['creates', chipList(made, csChip) +
      (inner.length ? `<details class="x-more"><summary>${inner.length} internal</summary>${chipList(inner, csChip)}</details>` : '')]);
    if (r.error) rows.push(['error', `<span class="x-err">${esc(r.error)}</span>`]);
    const tags = [primitive ? 'primitive' : r.tag, r.when && `in the ${r.when}`, r.certain === false && 'uncertain'].filter(Boolean);
    return `<div class="xcard"><div class="x-head"><code class="x-name">${csName(r.name)}</code>${tags.map((t) => ` <span class="x-kind">${esc(t)}</span>`).join('')}${traceButton(r)}</div>` +
      `<dl>${rows.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join('')}</dl></div>`;
  }
  const useOf = (r: Rec) => (r.effective && r.effective !== r.name ? `<code class="usage">${usage(r.effective, typesOf(r)).html}</code>`
    : r.signature ? signature(r.signature) : r.syntax ? `<code class="usage">${slots(esc(r.syntax))}</code>` : '');
  function brief(r: Rec) {
    const primitive = r.kind === 'primitive';
    const tags = [primitive ? 'primitive' : r.tag, r.when && `in the ${r.when}`].filter(Boolean);
    const use = r.signature ? signature(r.signature) : r.effective && r.effective !== r.name ? `<code class="usage">${usage(r.effective).html}</code>`
      : r.takes ? argumentCount(r.takes) : '';
    const where = r.path && r.line ? placeLink(r.path, r.line, r.file) : '';
    const docs = r.reference ? `<a href="${esc(r.reference)}" target="_blank" rel="noopener">${esc(r.documentation ?? 'docs')} ↗</a>` : '';
    return `<div class="xcard brief"><div class="x-head"><code class="x-name">${csName(r.name)}</code>${tags.map((t) => ` <span class="x-kind">${esc(t)}</span>`).join('')}` +
      `${where ? ` <span class="x-where">${where}</span>` : ''}${traceButton(r)}</div>` +
      (r.does ? `<div class="x-does">${esc(r.does)}</div>` : r.tried?.length ? `<div class="x-does muted">No documentation found (tried ${esc(r.tried.join(', '))}).</div>` : '') + (use ? `<div class="x-use">${use}</div>` : '') +
      (chainRow(r) ? `<div class="x-chain"><span class="muted">redefined by</span> ${chainRow(r)}</div>` : '') + (r.together?.length ? `<div class="x-with muted">defined together with ${chipList(r.together, csChip)}</div>` : '') + (r.error ? `<div class="x-err">${esc(r.error)}</div>` : '') +
      (docs ? `<div class="x-docs">${docs}</div>` : '') + '</div>';
  }
  const value = (v: any): string => v == null ? '' : Array.isArray(v) ? v.map((x: any) => typeof x === 'object' ? value(x) : /^\\/.test(String(x)) ? csChip(String(x)) : `<code>${esc(x)}</code>`).join(' ')
    : typeof v === 'object' ? ('min' in v && 'max' in v ? argumentCount(v) : Object.entries(v).map(([k, x]) => `${esc(k)} ${value(x)}`).join(', '))
      : /^\\/.test(String(v)) ? csChip(String(v)) : /^[{}#]/.test(String(v)) ? `<code>${esc(v)}</code>` : esc(v);
  const RULES: Record<string, [string, string]> = { '│': ['ts-vrule', 'a \\vrule: a table\'s |'], '―': ['ts-hrule', 'an \\hrule: \\hline'], '▬': ['ts-bar', 'a \\rule'] };
  function withKeys(marked: string, keys: Rec[] = [], fonts: Rec[] = [], align: Rec[] = [], ligatures: Rec[] = [], lines: Rec[] = []) {
    const at: Rec[] = [...(keys ?? []).filter((k) => k?.key != null), ...(fonts ?? []), ...(align ?? []), ...(ligatures ?? []), ...(lines ?? [])].sort((a, b) => a.at - b.at);
    if (!at.length) return marked;
    // a math note (`\u0006` and its class) is no text the query counts
    let out = '', seen = 0, i = 0, note = false, math = false, first = false;
    const mark = (k: Rec) => k.style != null ? `\u0002${k.style}\u0001${k.color ?? ''}` : k.line != null ? `\u0007${k.line}` : k.mark != null ? `\u0003${k.mark}` : k.from != null ? `\u0005${k.from}\u0001${k.to}` : `\u0001${k.kind ?? 'key'}\u0001${k.key}\u0001${k.role ?? ''}`;
    const put = (n: number) => { while (i < at.length && at[i]!.at <= n) out += `\uE000${mark(at[i++])}\uE001`; };
    for (const c of marked) {
      if (c === '\uE000') { put(seen); note = first = true; } else if (c === '\uE001') note = math = false;
      else {
        if (first && c === '\u0006') math = true;
        first = false;
        if (!note) put(seen);
        if (!math) seen++;
      }
      out += c;
    }
    put(Infinity);
    return out;
  }
  const poseStyle = ([a, b, c, d, n]: number[]) => {
    if (!b && !c && a === d && a! > 0) return `font-size: ${a}em`;
    const w = n! * 0.42, xs = [0, a! * w, c!, a! * w + c!], ys = [0, b! * w, d!, b! * w + d!], em = (v: number) => `${+Math.max(-9, v).toFixed(2)}em`;
    return `transform: matrix(${a}, ${-b!}, ${-c!}, ${d}, 0, 0); margin: ${em(Math.max(...ys) - 1)} ${em(Math.max(...xs) - w)} ${em(Math.max(0, -Math.min(...ys)))} ${em(-Math.min(...xs))}`;
  };
  const sketchSvg = (pic: Rec, fixed?: number): string => self.satexSketch.svg(pic, fixed);
  /** A subscript right next to a superscript (`x_i^2`) stacked in one column, as TeX sets them (rule 18), not one
   * after the other. */
  function stacked(html: string) {
    const open: [string, number][] = [], spans: [string, number, number][] = [];
    for (const m of html.matchAll(/<span\b[^>]*>|<\/span>/g)) {
      if (m[0] !== '</span>') { open.push([/^<span class="ts-(sub|sup)">$/.exec(m[0])?.[1] ?? '', m.index!]); continue; }
      const [kind, s] = open.pop() ?? [''];
      if (kind) spans.push([kind, s!, m.index! + 7]);
    }
    const at = new Map(spans.map((x) => [x[1], x])), cuts: [number, string][] = [];
    for (const [kind, s, e] of spans) { const next = at.get(e); if (next && next[0] !== kind) cuts.push([s, '<span class="ts-scripts">'], [next[2], '</span>']); }
    for (const [i, t] of cuts.sort((a, b) => b[0] - a[0])) html = html.slice(0, i) + t + html.slice(i);
    return html;
  }
  // The glue and boxes before the first vertical glue belong to the line above.
  function leadingLine(marked: string) {
    const lead = /^(?:\uE000[^\uE001]*\uE001)*/.exec(marked)![0], notes = lead.match(/\uE000[^\uE001]*\uE001/g) ?? [];
    const grid = (n: string) => n[1] === '\u0003' ? n.slice(2, -1) : '';
    const cut = notes.findLastIndex((n) => /^vskip /.test(grid(n)));
    if (cut < 0) return marked;
    const head = notes.slice(0, cut), left = head.filter((n) => grid(n)), count = (re: RegExp) => left.filter((n) => re.test(grid(n))).length;
    if (count(/^box /) !== count(/^boxend$/) || count(/^hide$/) !== count(/^show$/) || count(/^frame$/) !== count(/^frameend$/) || count(/^pose /) !== count(/^poseend$/) || count(/^ground /) !== count(/^groundend$/)) return marked;
    return head.filter((n) => !grid(n)).join('') + marked.slice(head.join('').length);
  }
  function notation(marked: string, sketches: Rec[] = [], picture: Rec | null = null) {
    marked = leadingLine(marked);
    let drawn = 0;
    let open = 0, font = '', ink = '', table = 0, row: boolean | null = null, lig: string[] | null = null, math = '';
    const MATH_CLASS: Record<string, string> = { i: 'ts-mi', 2: 'ts-mbin', 3: 'ts-mrel', 6: 'ts-mpunct' };
    let limits = 0, limitDone = false;
    const limitAt: number[] = [];
    const mathSpan = (html: string) => math === 'L' ? (limits++, `<span class="ts-limits"><span class="ts-op">${html}</span>`)
      : MATH_CLASS[math] ? `<span class="${MATH_CLASS[math]}">${html}</span>` : html;
    const closeLimits = (mark: string | null) => { if (!limitDone || mark === 'over' || mark === 'under') return ''; limitDone = false; limits--; return '</span>'; };
    const ligature = (from: string, to: string) => {
      const code = [...to].length === 1 ? ` (U+${to.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')})` : '';
      return `Ligature: the font sets ${[...from].join(' + ')} as one glyph, ${to}${code}, as its ligature table says`;
    };
    const joined = (part: string) => {
      if (!lig) return esc(part);
      const [from, to] = lig as [string, string], n = [...to].length, glyph = [...part].slice(0, n).join('');
      lig = null;
      return `<span class="ts-lig" data-from="${esc(from)}" title="${esc(ligature(from, to))}"><span class="ts-lig-to">${esc(glyph)}</span></span>${esc([...part].slice(n).join(''))}`;
    };
    const opened = () => {
      if (row === null) return '';
      const tr = `<span class="ts-tr${row ? ' ts-ruled' : ''}"><span class="ts-td">`;
      row = null;
      return tr;
    };
    let boxes = 0;
    let pars = 0;
    const around: number[] = [];
    let inked = false, hidden = 0, framed = 0, posed = 0, grounds = 0, bar: number[] | null = null, scripts = 0, eqno = 0, choices = 0, pick: string | null = null;
    const GLUE: Record<string, string> = { fill: 'infinite glue in the line', hskip: 'glue in the line', vskip: 'glue between lines', parskip: '\\parskip before the paragraph' };
    const spans: [string, string][] = [];
    const opens = (kind: string, tag: string) => (spans.push([kind, tag]), tag);
    const closes = (kind: string) => {
      const at = spans.findLastIndex((x) => x[0] === kind);
      if (at < 0) return '';
      const above = spans.splice(at).slice(1);
      spans.push(...above);
      return '</span>'.repeat(above.length + 1) + (kind === 'box' ? '\u0000' : '') + above.map((x) => x[1]).join('');
    };
    const grid = (mark: string) => {
      const glue = /^(fill|hskip|vskip|parskip) (.+)$/.exec(mark);
      if (glue) {
        const [, kind, spec] = glue as unknown as [string, string, string], about = `title="${esc(`${GLUE[kind]}: ${spec}`)}" data-glue="${esc(spec)}"`;
        return kind === 'fill' ? `<i class="ts-fill ts-fill-${inked ? 'r' : 'l'}" ${about}></i>`
          : `<i class="ts-glue ts-glue-${kind}${/fil/.test(spec) ? ' ts-inf' : ''}" ${about} style="--glue: ${Math.max(parseFloat(spec) || 0, 0)}pt"></i>`;
      }
      if (mark === 'sup' || mark === 'sub' || mark === 'over' || mark === 'under') { if (mark === 'over' || mark === 'under') { limitAt.push(scripts); limitDone = false; } scripts++; return `<span class="ts-${mark}">`; }
      if (mark === 'scriptend') { if (!scripts) return ''; scripts--; if (limitAt.at(-1) === scripts) { limitAt.pop(); limitDone = true; } return '</span>'; }
      if (mark === 'eqno' || mark === 'leqno') { eqno++; return `<span class="ts-${mark}" title="the equation's number, set at the ${mark === 'eqno' ? 'right' : 'left'} margin">`; }
      if (mark === 'frame') { framed++; return opens('frame', '<span class="ts-frame" title="a framed box: its rules drawn around it">'); }
      if (mark === 'frameend') { if (!framed) return ''; framed--; return closes('frame'); }
      if (mark.startsWith('pose ')) { posed++; return opens('pose', `<span class="ts-pose" style="${poseStyle(mark.slice(5).split(' ').map(Number))}">`); }
      if (mark === 'poseend') { if (!posed) return ''; posed--; return closes('pose'); }
      if (mark.startsWith('ground ')) { grounds++; return opens('ground', `<span class="ts-ground" title="a colored box" style="background: ${esc(mark.slice(7))}">`); }
      if (mark === 'groundend') { if (!grounds) return ''; grounds--; return closes('ground'); }
      if (mark.startsWith('bar ')) { bar = mark.slice(4).split(' ').map(parseFloat); return ''; }
      if (mark === 'hide') { hidden++; return opens('hide', '<span class="ts-hidden" title="covered on this slide: set and its space kept, but not visible">'); }
      if (mark === 'show') { if (!hidden) return ''; hidden--; return closes('hide'); }
      if (mark !== 'boxend') inked = false;
      if (mark.startsWith('box ')) { boxes++; return opens('box', `<span class="ts-boxto" style="min-width: ${parseFloat(mark.slice(4))}pt">`); }
      if (mark === 'boxend') { if (!boxes) return ''; boxes--; return closes('box'); }
      if (mark === 'leaders') return '<span class="ts-leaders" aria-hidden="true"></span>';
      if (mark === 'break') return '<br>';
      if (mark === 'begin') { table++; row = false; around.push(pars); pars = 0; return '<span class="ts-table">'; }
      if (!table) return '';
      if (mark.startsWith('par ')) { const tr = opened(); pars++; return tr + opens('par', `<span class="ts-par" style="width: ${parseFloat(mark.slice(4))}pt">`); }
      if (mark === 'parend') { if (!pars) return ''; pars--; return closes('par'); }
      if (mark !== 'cell' && mark !== 'row' && mark !== 'end') return '';
      let left = '';
      for (; pars; pars--) left += closes('par');
      if (mark === 'cell') return `${left}${opened()}</span><span class="ts-td">`;
      const shut = row === null ? '</span></span>' : row ? '<span class="ts-tr ts-ruled ts-rule-after"></span>' : '';
      if (mark === 'row') { row = false; return left + shut; }
      table--;
      pars = around.pop() ?? 0;
      row = null;
      return `${left}${shut}</span>`;
    };
    let html = marked.split(/(\uE000[^\uE001]*\uE001)/).map((part) => {
      const note = /^\uE000([^\uE001]*)\uE001$/.exec(part)?.[1];
      if (part === '' || note?.[0] === '\u0006') return note === undefined ? '' : (math = note.slice(1), '');
      return closeLimits(note?.[0] === '\u0003' ? note.slice(1) : null) + piece(part, note);
    }).join('').replace(/<span class="ts-boxto" style="[^"]*">(?:<i class="ts-(?:fill|glue)[^>]*><\/i>)*<\/span>\u0000/g, '');
    function piece(part: string, note: string | undefined): string {
      if (note === undefined) {
        if (row !== null && !part.trim()) return '';
        if (part.trim()) inked = true;
        const tr = table ? opened() : '';
        return tr + mathSpan((font || ink) && part ? `<span${font ? ` class="${font}"` : ''}${ink ? ` style="color: ${esc(ink)}"` : ''}>${joined(part)}</span>` : joined(part));
      }
      if (note[0] === '\u0006') { math = note.slice(1); return ''; }
      if (note[0] === '\u0003') return grid(note.slice(1));
      if (note[0] === '\u0005') { lig = note.slice(1).split('\u0001'); return ''; }
      if (note === '―' && table && row !== null) { row = true; return ''; }
      if (note[0] === '\u0002') { const [style, color = ''] = note.slice(1).split('\u0001'); font = style!.split(' ').filter(Boolean).map((x) => `ts-${x}`).join(' '); ink = color; return ''; }
      if (note[0] === '\u0007') return '';
      if (note === '·') return '';
      const tr = table ? opened() : '';
      if (note === '⟦') { open++; return `${tr}<span class="ts-box" title="set in a box: on the page only if the box is used">`; }
      if (note === '⟧') { if (!open) return tr; open--; return `${tr}</span>`; }
      if (note[0] === '\u0001') {
        const [, kind, key, role] = note.split('\u0001');
        if (kind === 'choice') { pick = key; return ''; }
        return `${tr}<span class="ts-key ts-key-${esc(kind)}${role ? ` ts-key-${esc(role)}` : ''}" title="${esc(keyTitle({ kind, key, role }))}">${esc(key)}</span>`;
      }
      if (note === '{' && pick != null) { choices++; const on = pick; pick = null; return `${tr}<span class="ts-choice" data-on="${esc(on)}"><span class="ts-arm ts-arm-true">`; }
      if (note === '|' && choices) return '</span><span class="ts-arm ts-arm-false">';
      if (note === '}' && choices) { choices--; return '</span></span>'; }
      if (note[0] === '▢') { const sk = sketches?.[drawn++]; return sk ? tr + sketchSvg(sk) : `${tr}<span class="ts-note">${esc(note)}</span>`; }
      if (note === '▬' && bar && bar[0]! > 0) {
        const [w, h] = bar as [number, number];
        bar = null;
        return `${tr}<span class="ts-bar" style="width: ${w}pt; height: ${Math.max(h, 0.4)}pt" title="a \\rule ${w}pt wide, ${h}pt high"></span>`;
      }
      if (RULES[note]) return `${tr}<span class="${RULES[note]![0]}${table && note === '│' ? ' ts-cvr' : ''}" title="${RULES[note]![1]}"></span>`;
      return `${tr}<span class="ts-note"${/^⟨.*⟩$/.test(note) ? ` title="${esc(unknownTip(note))}"` : ''}>${esc(note)}</span>`;
    }
    html = html.replace(/<span class="ts-td">\s*<span class="ts-leaders" aria-hidden="true"><\/span>((?:<i class="ts-fill[^>]*><\/i>)?)\s*(?=<\/span>)/g, '<span class="ts-td ts-rule" title="a rule over this column">$1');
    const pad = '(?:<i [^>]*><\\/i>|\\s)*';
    html = html.replace(new RegExp(`(<span class="ts-td">${pad})<span class="ts-vrule ts-cvr"`, 'g'), '$1<span class="ts-vrule ts-cvr ts-edge-l"')
      .replace(new RegExp(`<span class="ts-vrule ts-cvr"(?=[^>]*><\\/span>${pad}<\\/span>)`, 'g'), '<span class="ts-vrule ts-cvr ts-edge-r"')
      .replace(new RegExp(`(<span class="ts-vrule ts-cvr ts-edge-l"[^>]*><\\/span>${pad})<span class="ts-vrule ts-cvr"`, 'g'), '$1<span class="ts-vrule ts-cvr ts-edge-l ts-edge-2"')
      .replace(new RegExp(`<span class="ts-vrule ts-cvr"(?=[^>]*><\\/span>${pad}<span class="ts-vrule ts-cvr ts-edge-r")`, 'g'), '<span class="ts-vrule ts-cvr ts-edge-r ts-edge-2"');
    const bare = html.replace(/<i class="ts-glue ts-glue-(?:vskip|parskip)[^>]*><\/i>/g, '');
    const aligned = bare.startsWith('<span class="ts-boxto"') && bare.endsWith('\u0000') || html.includes('ts-leaders');
    if (picture) return sketchSvg(picture);
    const done = stacked(html.replaceAll('\u0000', '') + '</span>'.repeat(open + 2 * table + boxes + hidden + framed + posed + grounds + scripts + limits + eqno + 2 * choices));
    const ends = done.replace(/<i class="ts-glue ts-glue-(?:vskip|parskip)[^>]*><\/i>/g, '');
    if (/^<i class="ts-fill/.test(ends) && /<i class="ts-fill[^>]*><\/i>$/.test(ends) && !done.includes('class="ts-note"')) return `<span class="ts-fillrow">${done}</span>`;
    const tail = !boxes && done.includes('ts-boxto') && !bare.endsWith('\u0000') ? '<i hidden></i>' : '';
    return (aligned ? '<i class="ts-row" hidden></i>' : '') + done + tail;
  }
  const tsRow = (r: Rec, depth = 0, k: number | null | undefined = r.k, extra: Rec | null = null) => envMarks(r.envOpen, 'begin', depth, extra) + tsPara(r, depth, k) + envMarks(r.envClose, 'end', depth);
  const envMarks = (list: Rec[] = [], edge: 'begin' | 'end', depth: number, extra: Rec | null = null) => (edge === 'end' ? [...list].reverse() : list).map((e) => {
    const line = edge === 'end' ? e.end : e.line;
    return `<div class="ts-envmark ts-env-${edge}" data-env="${esc(e.env)}" style="--depth: ${e.depth + depth}" data-line="${line}"><span class="ts-at">${line}</span><span class="ts-rails" aria-hidden="true"></span>` +
      `<span class="ts-envline"><span class="ts-envtag" title="the environment ${esc(e.env)} ${edge === 'end' ? 'ends' : 'begins'} on line ${line}: click to go there">\\${edge}{${esc(e.env)}}</span>${edge === 'begin' && extra?.key === `${e.env}@${e.line}` ? extra.html : ''}</span></div>`;
  }).join('');
  const splitKind = (name: string): [string, string, string] | null => {
    const m = /^`?\\([rb])@(.+?)`?$/.exec(name ?? '');
    return m ? (m[1] === 'r' ? ['reference', m[2], 'the reference'] : ['citation', m[2], 'the citation']) : null;
  };
  const switches = (r: Rec) => (r.causes ?? []).filter((c: Rec) => c.on != null && splitKind(c.test || c.parted || c.mark)).map((c: Rec) => {
    const name = c.test || c.parted || c.mark, kind = splitKind(name);
    const label = (i: number) => c.test || !c.arms ? ['true', 'false'][i] : c.arms[i] ? `“${c.arms[i]}”` : 'nothing';
    const arm: Record<string, string> = { both: 'show the text of every path', true: c.test || !c.arms ? `show the text when ${name} is true` : `show the paths where ${name} sets ${c.arms[0] ? `“${c.arms[0]}”` : 'nothing'}`,
      false: c.test || !c.arms ? `show the text when ${name} is false` : `show the paths where ${name} sets ${c.arms[1] ? `“${c.arms[1]}”` : 'nothing'}` };
    const now = armsPicked.get(c.on) ?? 'both';
    const tip = kind ? `${kind[2]} ${kind[1]}: the .aux of an earlier run sets it, so the first run prints ?? and a rerun its text` : maybeTip(c);
    return `<span class="ts-switch${kind ? ` ts-ref ts-switch-${kind[0]}` : ''}" data-on="${esc(c.on)}" title="${esc(tip)}. Pick a case to see its text"><span class="ts-switch-q">${kind ? kind[0] : 'maybe'}</span><code>${esc(kind ? kind[1] : name)}</code>` +
      `<span class="ts-pick" role="group" aria-label="the case of ${esc(name)}">` +
      ['both', 'true', 'false'].map((a, i) => `<button type="button" data-arm="${a}" aria-pressed="${a === now}" title="${esc(arm[a])}">${esc(i ? label(i - 1) : 'all')}</button>`).join('') + '</span></span>';
  }).join('');
  const unknownTip = (note: string) => (note === '⟨?⟩' ? '' : `SaTeX knows only ${note.slice(1, -1)}; `) + UNKNOWN_TIP;
  const UNKNOWN_TIP = 'unknown here (from a clock or an input, say): any text may stand here. Edit what sets it in the editor';
  const maybeTip = (c: Rec) => `typeset or not, depending on ${c.test || c.parted || c.mark} (line ${c.line})`;
  const choiceTip = (c: Rec) => {
    const name = c.test || c.parted || c.mark, say = (t: string) => t ? `“${t}”` : 'empty';
    return c.arms && !c.test ? `${name} is ${say(c.arms[0])} or ${say(c.arms[1])} here (line ${c.line}): SaTeX keeps both`
      : `the text when ${name} is true, or when it is false (line ${c.line}): SaTeX keeps both`;
  };
  const choiceSpaces = (h: string) => h.replace(/(<span class="ts-choice[^>]*><span class="ts-arm ts-arm-true">)([^<]*)(<\/span><span class="ts-arm ts-arm-false">)([^<]*)(<\/span><\/span>)/g,
    (m, a, x: string, b, y: string, e) => (x.endsWith(' ') || !x) && (y.endsWith(' ') || !y) && (x || y) ? `${a}${x.trimEnd()}${b}${y.trimEnd()}${e} ` : m);
  function envEdges(rows: Rec[]) {
    const id = (e: Rec) => `${e.env}@${e.line}`;
    let last: Rec | null = null, before: Rec[] = [];
    for (const r of rows) {
      if (r.kind !== 'paragraph') continue;
      const chain: Rec[] = (r.envs ?? []).map((e: Rec, i: number) => ({ ...e, depth: i + 1 }));
      let same = 0;
      while (same < chain.length && same < before.length && id(chain[same]) === id(before[same])) same++;
      if (last) last.envClose = before.slice(same);
      r.envOpen = chain.slice(same);
      last = r;
      before = chain;
    }
    if (last) last.envClose = before;
  }
  const tsPara = (r: Rec, depth = 0, k: number | null | undefined = r.k) => {
    const d = (r.depth ?? 0) + depth;
    const last = Math.max(r.line ?? 0, ...[...(r.marked ?? '').matchAll(/\u0007(\d+)/g)].map((m) => +m[1]));
    const ind = self.satexLayers?.indentOf(r);
    return `<p class="ts${r.heading ? ` ts-h ts-${esc(r.heading)}` : ''}${r.footnote ? ' ts-foot' : ''}${r.held ? ' ts-held' : ''}"${r.env ? ` data-env="${esc(r.env)}" title="set in ${esc(r.env)}"` : ''}${r.just && r.just !== 'justified' ? ` data-just="${esc(r.just)}"` : ''}` +
      `${k != null ? ` data-k="${k}"` : ''} data-path="${esc(r.path ?? '')}" data-line="${r.line}"${last > r.line ? ` data-last="${last}"` : ''} data-col="${r.col}" data-plain="${esc(r.detail ?? '')}"${r.lines?.length ? ` data-lines="${esc(JSON.stringify(r.lines))}"` : ''}` +
      ` style="--depth: ${d}${typeof r.skip === 'number' && !r.heading ? `; --skip: ${Math.max(r.skip, 0)}pt` : ''}${ind != null && !r.heading ? `; --indent: ${Math.max(ind, 0)}pt` : ''}${typeof r.margin === 'number' && !r.heading ? `; --margin: ${Math.max(r.margin, 0)}pt` : ''}">` +
      `<span class="ts-at"${last > r.line ? ` title="lines ${r.line}–${last}"` : ''}>${r.line ?? ''}</span><span class="ts-rails" aria-hidden="true"></span>` +
      `<span class="ts-text">${switches(r)}${choiceSpaces((r.causes ?? []).filter((c: Rec) => c.on != null).reduce((h: string, c: Rec) => { const ref = splitKind(c.test || c.parted || c.mark); return h.replaceAll(`<span class="ts-choice" data-on="${esc(c.on)}">`, `<span class="ts-choice${ref ? ' ts-ref' : ''}" data-on="${esc(c.on)}" title="${esc(ref ? maybeTip(c) : choiceTip(c))}">`); },
        notation(withKeys(r.marked ?? r.detail ?? '', r.keys, r.fonts, r.align, r.ligatures, r.lines), r.sketches, r.sketch)))}</span>` +
      (r.linebreaks?.length ? `<span class="ts-linebreaks">${r.linebreaks.map((l: string) => `<span class="ts-tl">${esc(l)}</span>`).join('')}</span>` : '') + '</p>';
  };
  const tsPage = (r: Rec) => `<div class="ts-page${r.filled ? ` ts-page-fill ts-${esc(r.filled)}` : ''}" role="separator" data-line="${r.line}" data-page="${r.page ?? ''}" title="${r.filled
    ? `the page passed \\vsize ${r.filled === 'surely' ? '' : 'maybe '}by line ${r.line}: pdfTeX breaks it there or before (the run breaks pages only where forced)`
    : `the run shipped page ${r.page} out while reading line ${r.line}`}. Click: its page numbering">` +
    `<span class="ts-at"></span><span class="ts-rails" aria-hidden="true"></span><span class="ts-page-label">${esc(r.detail)}</span></div>`;
  function typesetView(rows: Rec[], { file = null, closed = new Set<string>(), plural = (n: number, w: string) => `${n} ${w}${n === 1 ? '' : 's'}`, lineOf = null }: { file?: string | null; closed?: Set<string>; plural?: (n: number, w: string) => string; lineOf?: ((n: number) => string | null | undefined) | null } = {}) {
    const shown: Rec[] = rows.map((r, k): Rec => ({ ...r, k })).filter((r) => r.kind === 'page' || r.kind === 'paragraph' && (r.line || (r.detail ?? '').trim()))
      .filter((r, i, all) => !(r.kind === 'page' && all[i - 1]?.kind === 'page' && all[i - 1].line === r.line && !all[i - 1].filled === !r.filled));
    envEdges(shown);
    const mine = (r: Rec) => !file || (r.path ?? '').endsWith(file);
    const keyOf = (r: Rec) => r.kind === 'paragraph' && mine(r) && r.outer ? `${r.outer.env}@${r.outer.line}` : null;
    const html: string[] = [];
    const docAt = (re: RegExp) => { for (let n = 1, l; lineOf && (l = lineOf(n)) != null; n++) if (re.test(l.replace(/(?<!\\)%.*/, ''))) return n; return null; };
    const docBegin = docAt(/\\begin\s*\{document\}/), docEnd = docAt(/\\end\s*\{document\}/);
    const docMark = (edge: 'begin' | 'end', line: number) => envMarks([{ env: 'document', line, end: line, depth: 0 }], edge, 0);
    // it begins after the last paragraph of the open file set before its line (the preamble's), else first
    const pre = docBegin ? shown.findLastIndex((r) => r.kind === 'paragraph' && mine(r) && r.line < docBegin) : -1;
    let docOpen = false;
    for (let i = 0; i < shown.length;) {
      const r = shown[i];
      if (docBegin && !docOpen && i > pre && r.kind === 'paragraph') { html.push(docMark('begin', docBegin)); docOpen = true; }
      if (r.kind === 'page') { html.push(tsPage(r)); i++; continue; }
      if (!mine(r)) {
        let j = i;
        while (j < shown.length && shown[j].kind === 'paragraph' && shown[j].path === r.path) j++;
        const run = shown.slice(i, j), name = (r.path ?? '').split('/').pop(), id = `${r.path}|${r.line}`;
        html.push(`<details class="ts-other" data-id="${esc(id)}"${closed.has(id) ? '' : ' open'}><summary><span class="ts-at"></span><span class="ts-rails" aria-hidden="true"></span><span class="ts-file">${esc(name)}</span> <span class="muted">${plural(run.length, 'paragraph')}</span></summary>${run.map((x) => tsRow(x)).join('')}</details>`);
        i = j;
        continue;
      }
      const key = keyOf(r);
      if (!key) { html.push(tsRow(r)); i++; continue; }
      let j = i;
      while (j < shown.length && (keyOf(shown[j]) === key || shown[j].kind === 'page' && keyOf(shown[j + 1] ?? {}) === key)) j++;
      if (shown[j]?.kind === 'page') j++;
      const place = lineOf?.(r.outer.line)?.match(new RegExp(`\\\\begin\\{${r.outer.env.replace(/[*]/g, '\\*')}\\}\\s*\\[([^\\]]*)\\]`))?.[1];
      html.push(tsBlock(shown.slice(i, j), r.outer, place));
      i = j;
    }
    if (docOpen) html.push(docMark('end', (docEnd ?? docBegin)!));
    const rails = Math.max(0, ...shown.map((r) => r.depth ?? 0));
    return html.length ? `<div class="ts-view" style="--rails: ${rails}">${html.join('')}</div>` : '';
  }
  function tsBlock(items: Rec[], o: Rec, place?: string) {
    const steps: Rec[][] = [[]];
    for (const x of items) if (x.kind === 'page') steps.push([]); else steps.at(-1)!.push(x);
    while (steps.length > 1 && !steps.at(-1)!.length) steps.pop();
    // Order by `placed`, not by when the rows were set: a frame's title is set after the rows it stands above.
    const heads = steps.map((rs) => {
      const order = rs.map((x, k): [Rec, number] => [x, k]).sort((a, b) => (a[0].placed ?? Infinity) - (b[0].placed ?? Infinity) || a[1] - b[1]);
      const fromBegin = ([x]: [Rec, number]) => x.line > o.line && x.origins?.length && x.origins.every((g: Rec) => g.source === 'document' && g.line === o.line);
      order.sort((a, b) => +!fromBegin(a) - +!fromBegin(b));
      rs.splice(0, rs.length, ...order.map(([x]) => x));
      let n = order.filter(fromBegin).length;
      while (n < order.length - 1 && order.slice(n + 1).some(([, k]) => k < order[n]![1])) n++;
      return rs.splice(0, n);
    });
    const body = (rs: Rec[]) => rs;
    const first = (rs: Rec[]) => body(rs)[0]?.line;
    const stepped = steps.length > 1 && steps.every((rs) => body(rs).length && first(rs) === first(steps[0]!));
    const chip = `<span class="ts-block-env">${esc(o.env)}</span>${place ? `<code class="ts-block-place" title="placement: where LaTeX may put it">[${esc(place)}]</code>` : ''}<span class="ts-block-line">line ${o.line}</span>${(o.labels ?? []).map((l: string) => `<code class="ts-block-label" title="label">${esc(l)}</code>`).join('')}`;
    const head = (more = '', lead = '') => `<div class="ts-block-head"><span class="ts-at"></span><span class="ts-rails" aria-hidden="true"></span><span class="ts-block-chip">${lead}${chip}${more}</span></div>`;
    const extra = { key: `${o.env}@${o.line}`, html: chip.replace(/<span class="ts-block-env">[^<]*<\/span>|<span class="ts-block-line">[^<]*<\/span>/g, '') };
    if (!stepped) return `<div class="ts-block" data-env="${esc(o.env)}" data-line="${o.line}">${head()}${items.map((x: Rec) => x.kind === 'page' ? tsPage(x) : tsRow(x, 0, x.k, extra)).join('')}</div>`;
    const title = heads[0]!.filter((x) => /[\p{L}\p{N}]/u.test(x.detail ?? '')).map((x) => x.detail.trim()).join(' · ');
    const n = steps.length;
    const stepper = `<span class="ts-stepper" role="group" aria-label="overlay step">${steps.map((_, k) => `<button type="button" data-step="${k + 1}" aria-pressed="${k === 0}" title="step ${k + 1} of ${n}: page ${k + 1} the run shipped for this ${esc(o.env)}">${k + 1}</button>`).join('')}</span>` +
      `<label class="ts-diff-toggle" title="what this step adds to the one before (green) and takes away (red)"><input type="checkbox"> diff</label>`;
    return `<div class="ts-block ts-card" data-env="${esc(o.env)}" data-line="${o.line}" data-step="1">` +
      head(stepper, title ? `<span class="ts-card-title">${esc(title)}</span>` : '').replace('ts-block-head', 'ts-block-head ts-card-head') +
      steps.map((rs, k) => `<div class="ts-step" data-step="${k + 1}"${k ? ' hidden' : ''}>${body(rs).map((x: Rec) => tsRow(x)).join('')}</div>`).join('') +
      '<div class="ts-step-diff" hidden></div></div>';
  }
  const stepWords = (step: Element) => {
    const c = step.cloneNode(true) as Element;
    c.querySelectorAll('.ts-hidden, .ts-box, .ts-key, .ts-at, .ts-env, .ts-finding').forEach((x) => x.remove());
    return [...c.querySelectorAll('.ts-text')].map((t) => t.textContent!.trim().split(/\s+/).filter(Boolean));
  };
  function stepDiff(before: string[][], after: string[][]) {
    const a = before.flat(), b = after.flat();
    const L: number[][] = Array.from({ length: a.length + 1 }, () => new Array<number>(b.length + 1).fill(0));
    for (let x = a.length - 1; x >= 0; x--) for (let y = b.length - 1; y >= 0; y--) L[x]![y] = a[x] === b[y] ? L[x + 1]![y + 1]! + 1 : Math.max(L[x + 1]![y]!, L[x]![y + 1]!);
    const out: string[] = [];
    let x = 0, y = 0;
    while (x < a.length || y < b.length) {
      if (x < a.length && y < b.length && a[x] === b[y]) { out.push(esc(b[y])); x++; y++; }
      else if (y < b.length && (x >= a.length || L[x]![y + 1]! >= L[x + 1]![y]!)) { out.push(`<ins>${esc(b[y++])}</ins>`); }
      else out.push(`<del>${esc(a[x++])}</del>`);
    }
    const merged = out.join(' ').replace(/<\/ins> <ins>/g, ' ').replace(/<\/del> <del>/g, ' ');
    return `<p class="ts ts-diff"><span class="ts-at"></span><span class="ts-rails" aria-hidden="true"></span><span class="ts-text">${merged || '<span class="muted">no text</span>'}</span></p>`;
  }
  const armsPicked = new Map<string, string>();
  function pickArm(on: string, arm: string) {
    if (arm === 'both') armsPicked.delete(on); else armsPicked.set(on, arm);
    let sheet = document.getElementById('ts-arms') as HTMLStyleElement | null;
    if (!sheet) { sheet = document.createElement('style'); sheet.id = 'ts-arms'; document.head.append(sheet); }
    const q = (s: unknown) => JSON.stringify(String(s));
    sheet.textContent = [...armsPicked].map(([id, a]) => `.typeset .ts-choice[data-on=${q(id)}] > .ts-arm-${a === 'true' ? 'false' : 'true'} { display: none; } ` +
      `.typeset .ts-choice[data-on=${q(id)}] > .ts-arm:is(*, :empty, :not(:empty))::before, .typeset .ts-choice[data-on=${q(id)}] > .ts-arm:is(*, :empty)::after { content: none; } ` +
      `.typeset .ts-choice[data-on=${q(id)}] > .ts-arm { opacity: 1; }`).join('\n');
    document.querySelectorAll<HTMLElement>(`.ts-switch[data-on=${q(on)}] button[data-arm]`).forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.arm === arm)));
  }
  function typesetWire(root: HTMLElement) {
    if (root.dataset.wired) return;
    root.dataset.wired = '1';
    const show = (card: HTMLElement) => {
      const k = +card.dataset.step!, diff = card.querySelector<HTMLInputElement>('.ts-diff-toggle input')?.checked;
      const steps = [...card.querySelectorAll<HTMLElement>(':scope > .ts-step')];
      steps.forEach((s, i) => { s.hidden = diff || i + 1 !== k; });
      card.querySelectorAll<HTMLElement>('.ts-stepper button').forEach((b) => b.setAttribute('aria-pressed', String(+b.dataset.step! === k)));
      const box = card.querySelector<HTMLElement>(':scope > .ts-step-diff')!;
      box.hidden = !diff;
      if (diff) box.innerHTML = stepDiff(k > 1 ? stepWords(steps[k - 2]) : [], stepWords(steps[k - 1]));
    };
    root.addEventListener('click', (e) => {
      const pick = (e.target as Element).closest?.<HTMLElement>('.ts-switch button[data-arm]');
      if (pick) { e.stopPropagation(); pickArm(pick.closest<HTMLElement>('.ts-switch')!.dataset.on!, pick.dataset.arm!); return; }
      const b = (e.target as Element).closest?.('.ts-stepper button');
      if (!b) return;
      e.stopPropagation();
      const card = b.closest<HTMLElement>('.ts-card')!;
      card.dataset.step = (b as HTMLElement).dataset.step;
      show(card);
    });
    root.addEventListener('change', (e) => { const card = (e.target as Element).closest?.('.ts-diff-toggle') && (e.target as Element).closest<HTMLElement>('.ts-card'); if (card) show(card); });
    root.addEventListener('keydown', (e) => {
      const card = (e.target as Element).closest?.<HTMLElement>('.ts-card');
      if (!card || !['ArrowLeft', 'ArrowRight'].includes(e.key) || !(e.target as Element).closest('.ts-stepper')) return;
      const n = card.querySelectorAll(':scope > .ts-step').length;
      card.dataset.step = String(Math.min(n, Math.max(1, +card.dataset.step! + (e.key === 'ArrowRight' ? 1 : -1))));
      show(card);
      card.querySelector<HTMLElement>(`.ts-stepper button[data-step="${card.dataset.step}"]`)?.focus();
    });
  }
  const indented = (b: string) => b.split('\n').every((l) => !l.trim() || /^ {4}/.test(l));
  const table = (b: string) => {
    const rows = b.trim().split('\n').map((l) => l.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim()));
    const right = rows[1]!.map((c) => /:$/.test(c) ? ' class="r"' : '');
    return `<table class="md-table"><thead><tr>${rows[0].map((c, i) => `<th${right[i]}>${inline(c, true)}</th>`).join('')}</tr></thead><tbody>${rows.slice(2).map((r) => `<tr>${r.map((c, i) => `<td${right[i]}>${inline(c, true)}</td>`).join('')}</tr>`).join('')}</tbody></table>`;
  };
  const isTable = (b: string) => /^\s*\|.*\|\s*\n\s*\|?\s*:?-{3,}/.test(b);
  const markdown = (text: string): string => text.split(/^(`{3,})\w*\n([\s\S]*?)^\1\s*$/m).map((part, i) => i % 3 === 1 ? '' : i % 3 ? `<pre><code>${esc(part)}</code></pre>`
    : part.split(/\n{2,}/).filter((b) => b.trim()).map((b) => indented(b) ? `<pre><code>${esc(b.replace(/^ {4}/gm, ''))}</code></pre>`
      : isTable(b) ? table(b)
      : /^#+ /.test(b.trim()) ? `<h4>${inline(b.trim().replace(/^#+ /, ''), true)}</h4>`
        : /^[-*] /.test(b.trim()) ? `<ul>${b.trim().split(/\n(?=[-*] )/).map((li) => `<li>${inline(li.slice(2), true)}</li>`).join('')}</ul>`
          : `<p>${inline(b.trim(), true)}</p>`).join('')).join('');
  const ruleCard = (r: Rec, href = '', own = false) => {
    const refs = (r.references ?? []).map((x: Rec) => `<a href="${esc(x.url)}" target="_blank" rel="noopener">${esc(x.cite)}</a>`).join(', ');
    const engines = (r.engines ?? []).join(', ');
    const badges = [`<code class="num" title="rule number">${esc(r.number ?? '')}</code>`,
      ...(own ? [] : [`<span class="sev sev-${esc(r.severity)}" title="default: ${esc(r.severity)}">default: ${esc(r.severity)}</span>`]),
      `<span class="cat cat-${esc(r.category)}">${esc(r.category)}</span>`,
      ...(engines ? [`<span class="eng" title="only under ${esc(engines)}">${esc(engines)}</span>`] : []),
      ...(r.fixes ?? []).map((f: string) => `<span class="fix fix-${esc(f)}" title="${f === 'safe' ? 'safe: keeps the meaning, --fix applies it' : 'unsafe: may change the meaning, only --unsafe-fixes applies it'}">${f === 'safe' ? 'S' : 'U'}</span>`)];
    if (r.since) badges.push(`<a class="since" title="first release" href="${esc(new URL(`changelog.html#v${String(r.since).replace(/\D/g, '')}`, RULES_URL).href)}">since v${esc(r.since)}</a>`);
    const name = href ? `<a href="${esc(href)}">${esc(r.code)}</a>` : esc(r.code);
    const explained = String(r.explanation ?? '').replace(/\]\(#([\w-]+)\)/g, (_, a) => `](${new URL(`wiki/lints.html#${a}`, RULES_URL).href})`);
    return `<section class="rule rule-tip"><h4>${name}</h4><p class="badges">${badges.join(' ')}</p>` +
      `<p><b>${inline(r.summary ?? r.message ?? '')}</b></p>${markdown(explained)}${refs ? `<p>See ${refs}.</p>` : ''}</section>`;
  };
  const unescape = (s: string) => s.replace(/&(lt|gt|quot|amp);/g, (m, e) => ({ lt: '<', gt: '>', quot: '"', amp: '&' } as Record<string, string>)[e]!);
  const hoverCard = (value: string) => {
    const section = (md: string) => {
      const kinds: Record<string, string> = {};
      const types = Object.fromEntries([...md.matchAll(/^- `⟨(arg\d+)⟩` ([^\n`]+)$/gm)].map((m): [string, string] => [m[1]!, m[2]!]));
      const html = markdown(md).replace(/<code>([^<]*⟨arg\d+⟩[^<]*)<\/code>/g, (m, code: string) => {
        if (/^⟨arg\d+⟩$/.test(code)) return m;
        const u = usage(unescape(code), types);
        Object.assign(kinds, u.kinds);
        return `<code class="usage">${u.html}</code>`;
      });
      return slots(html, kinds).replace(/<p>((?:\s|·|<a [^>]*>[^<]*<\/a>)+)<\/p>/g, '<p class="foot">$1</p>');
    };
    const sections = (md: string) => md.split(/^(?=### )/m).map(section).join('');
    const [main, more] = value.split(/^#### More definitions\n+/m) as [string, string?];
    return sections(main) + (more ? `<details class="more"><summary>More definitions</summary>${sections(more)}</details>` : '');
  };

  const CLAIM_WRAPS: Record<string, [RegExp, string | ((w: string) => string)][]> = (() => {
    const tag = (cls: string, mark: string) => (w: string) => `<span class="claim-tag ${cls}" data-tag="${mark}">${w}</span>`;
    const arm = (cls: string) => `<span class="claim-arm ${cls}" aria-hidden="true">branches</span>`;
    const peek = '<span class="claim-peek" aria-hidden="true"><code>Ti<i class="tk">k</i>Zpingus</code><span>written by the author of SaTeX</span></span>';
    return {
      peek: [[/(<a [^>]*>Ti<i class="tk">k<\/i>Zpingus<\/a>)/, `<span class="claim-host">$1${peek}</span>`]],
      branch: [[/branches/, `<span class="claim-fork">${arm('up')}<span class="claim-base">branches</span>${arm('down')}</span>`]],
      options: [[/options/, '<span class="claim-anchor">options</span>']],
      origin: [[/command/, '<span class="claim-hov claim-anchor">command</span>']],
      diff: [[/yesterday/, tag('claim-ok', '✓')], [/today/, tag('claim-bad', '✗')]],
      ligatures: [[/fi/, '<span class="claim-lig" title="f and i set as one glyph, ﬁ"><span class="lig-f">f</span><span class="lig-i">i</span><span class="lig-fi">ﬁ</span></span>']],
    };
  })();
  self.satexClaimWraps = CLAIM_WRAPS;
  for (const el of document.querySelectorAll('.db-use')) el.innerHTML = usage(el.textContent!).html;
  const findingActions = (d: Rec, editable: boolean): FindingAction[] => [
    ...(editable ? d.fixes ?? [] : []).map((fix: Rec, j: number) =>
      ({ label: `${j ? 'Other fix' : 'Fix'} (${fix.safety})`, title: fix.title, cls: `apply fix-${fix.safety}`, fix })),
    ...(editable ? d.ignores ?? [] : []).map((fix: Rec) =>
      ({ label: fix.command ? 'Ignore in project' : 'Ignore here', title: fix.title, cls: 'ghost ignore', fix })),
    { label: 'Explain rule', title: `What ${d.code} means`, cls: 'ghost why' },
  ];
  const ignoresOf = (offered: Rec[], d: Rec): Rec[] => offered.filter((action) => {
    const [first] = action.diagnostics;
    return (first.data?.rule ?? first.code) === (d.data?.rule ?? d.code) && (!!action.command || first.range.start.line === d.range.start.line);
  }).sort((a, b) => Number(!!a.command) - Number(!!b.command));
  self.satexCards = { findingActions, ignoresOf, retried, sketchSvg, keyTitle, chipList, explain, brief, signature, slots, usage, tex, inline, markdown, ruleCard, placeLink, upstream, csChip, csName, value, esc, notation, withKeys, typesetView, typesetWire, hover: hoverCard, useOf, duration };
  const RULES_URL = new URL('rules.json', document.currentScript?.src ?? location.href);
  // a changelog link names a version only (`#v021`): its section's id goes on with the date
  if (/^#v\d+$/.test(location.hash) && !document.getElementById(location.hash.slice(1))) addEventListener('DOMContentLoaded', () => document.querySelector(`[id^="${location.hash.slice(1)}-"]`)?.scrollIntoView());
  let ruleData: Promise<Record<string, Rec>> | null = null;
  const ruleNamed = async (name: string) => {
    const all: Record<string, Rec> = await (ruleData ??= fetch(RULES_URL).then((r) => r.ok ? r.json() : {}).catch(() => ({})));
    return all[name] ?? Object.values(all).find((r) => r.number === name);
  };
  const ruleLink = (code: string) => new URL(`wiki/lints.html#${encodeURIComponent(code)}`, RULES_URL).href;
  self.satexRule = { named: ruleNamed, link: ruleLink };
  const RULE_NAME = /^(?:[a-z0-9]+(?:-[a-z0-9]+)+|[CXSPA]\d{3})$/;
  document.addEventListener('mouseover', async (e) => {
    const el = (e.target as Element).closest?.('a[href*="lints.html#"], code');
    if (!el || el.closest('.tip, section.rule, .cm-editor')) return;
    const name = el.localName === 'a' ? decodeURIComponent(el.hash.slice(1)) : el.textContent.trim();
    if (!RULE_NAME.test(name)) return;
    const rule = await ruleNamed(name);
    if (rule && el.matches(':hover')) tips.card.show(el, ruleCard(rule, ruleLink(rule.code)));
  });
  const TILE_ICONS: Record<string, string> = {
    widget: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M9 9v11"/>',
    hover: '<path d="M4 4h16v11H9l-5 4z"/><path d="M8 8.5h8M8 11.5h5"/>',
    completion: '<path d="M4 6h10M4 12h16M4 18h7"/><path d="m16 15 3 3-3 3"/>',
    lint: '<path d="M12 3 2 20h20z"/><path d="M12 10v4M12 17h0"/>',
    incremental: '<path d="M20 12a8 8 0 1 1-2.3-5.7"/><path d="M20 4v5h-5"/>',
    build: '<path d="M14.5 6.5a4 4 0 0 0-5.4 5.4L3 18l3 3 6.1-6.1a4 4 0 0 0 5.4-5.4l-2.4 2.4-2.6-.4-.4-2.6z"/>',
    'page actions': '<path d="M5 3l6 15 2-6 6-2z"/><path d="m13 12 6 6"/>',
    refactor: '<path d="M4 7h11l-3-3M20 17H9l3 3"/>',
    typesetting: '<path d="M4 6h16M4 10h16M4 14h16M4 18h9"/>',
  };
  const SITE_ROOT = new URL('.', RULES_URL);
  const INTEGRATIONS: Record<string, string> = { playground: 'Playground', gui: 'gui', vscode: 'VS Code', intellij: 'IntelliJ', lsp: 'Neovim / LSP' };
  const worksIn = (p: Rec) => {
    const w = Object.entries(p.works_in ?? {}).filter(([, l]) => l === 'full' || l === 'partial');
    return w.length ? `<p class="pt-works" title="the editors that render this plugin">works in ${w.map(([k, l]) => `<span class="pt-${l}" title="${l === 'full' ? 'all its features' : 'some of its features'}">${esc(INTEGRATIONS[k] ?? k)}${l === 'partial' ? ' (part)' : ''}</span>`).join('')}</p>` : '';
  };
  const pluginTiles = (data: Rec[], switches: Record<string, any> | null = null) => `<div class="pt-grid">${data.map((c) => `<section class="pt-tile${c.plugins.length > 5 ? ' pt-wide' : ''}" data-category="${esc(c.name)}">` +
    `<header><svg class="pt-icon" viewBox="0 0 24 24" aria-hidden="true">${TILE_ICONS[c.name] ?? '<circle cx="12" cy="12" r="8"/>'}</svg>` +
    `<div><h3>${esc(c.name)}</h3><p>${inline(c.about)}</p></div><span class="pt-count" title="${c.plugins.length} plugins">${c.plugins.length}</span></header>` +
    `<ul>${c.plugins.map((p: Rec) => `<li class="pt-plugin" data-plugin="${esc(p.name)}" data-key="${esc(p.key)}"><div class="pt-head"><a class="pt-name" href="${new URL(p.docs, SITE_ROOT).href}" title="its documentation">${esc(p.name)}</a>` +
      (switches ? switches.control(p) : `<span class="pt-default${p.default ? '' : ' off'}">${p.default ? 'on' : 'off'} by default</span>`) + '</div>' +
      `<p class="pt-about">${inline(p.about)}</p>${worksIn(p)}<p class="pt-meta">${p.features.map((f: string) => `<span>${esc(f)}</span>`).join('')}` +
      `${p.demo ? `<a class="pt-demo" href="${new URL(`play/#${encodeURIComponent(p.demo)}`, SITE_ROOT).href}" title="open ${esc(p.demo)} in the playground">demo: ${esc(p.demo)}</a>` : ''}</p>` +
      `${switches?.more?.(p) ?? ''}</li>`).join('')}</ul></section>`).join('')}</div>`;
  self.satexTiles = pluginTiles;
  self.satexTileIcon = (name: string) => `<svg class="pt-icon" viewBox="0 0 24 24" aria-hidden="true">${TILE_ICONS[name] ?? '<circle cx="12" cy="12" r="8"/>'}</svg>`;
  const tileBoxes = document.querySelectorAll<HTMLElement>('[data-plugin-tiles]');
  if (tileBoxes.length) fetch(new URL('type-plugins.json', SITE_ROOT)).then((r) => r.ok ? r.json() : []).catch(() => []).then((data) => {
    for (const box of tileBoxes) { box.innerHTML = data.length ? pluginTiles(data) : ''; box.hidden = !data.length; }
  });
  document.addEventListener('mouseout', (e) => {
    const el = (e.target as Element).closest?.('a[href*="lints.html#"], code');
    if (el && !el.closest('.tip') && !e.relatedTarget?.closest?.('.tip') && tips.card.el.querySelector('.rule-tip')) tips.card.hide(200);
  });

  const { card } = tips, tip = card.el;
  const paragraphs = (rows: Rec[]) => rows.map((r) => `<p class="ts${r.heading ? ` ts-h ts-${esc(r.heading)}` : ''}${r.footnote ? ' ts-foot' : ''}"${r.line ? ` data-line="${r.line}" data-last="${Math.max(r.line, ...[...(r.marked ?? '').matchAll(/\u0007(\d+)/g)].map((m) => +m[1]))}"` : ''}${typeof r.skip === 'number' && !r.heading ? ` style="--skip: ${Math.max(r.skip, 0)}pt"` : ''}${r.env ? ` data-env="${esc(r.env)}"` : ''}><span class="ts-text">${notation(withKeys(r.marked ?? r.detail ?? '', r.keys, r.fonts, r.align, r.ligatures, r.lines), r.sketches, r.sketch)}</span></p>`).join('')
    || '<p class="muted">It sets no paragraph.</p>';
  const lintCard = (d: Rec) => {
    const diff = d.typo ? (d.edits ?? []).map((e: Rec) => ` <span class="diff"><del>${esc(e.from) || '␣'}</del>→<ins>${esc(e.to) || '∅'}</ins></span>`).join('') : '';
    return `<div class="tip-lint f-${d.severity}"><p><span class="sev sev-${d.severity}">${d.severity}</span> <code>${esc(d.code)}</code> ${inline(d.message)}</p>` +
      (d.fix ? `<p class="tip-fix"><span class="fix fix-${d.applicability}">fix</span> ${inline(d.fix)}${diff}</p>` : '') + '</div>';
  };
  const findingCards = async (ds: Rec[]) => ds.map(lintCard).join('') + (await Promise.all([...new Set<string>(ds.map((d) => d.code))].map(ruleNamed)))
    .filter(Boolean).map((r: Rec) => ruleCard(r, ruleLink(r.code))).join('');
  const record = (data: Rec, name: string, preamble: boolean | null | undefined): Rec | undefined => {
    const all = data.cs[name] ?? [];
    return all.find((r: Rec) => r.when && r.when === (preamble ? 'preamble' : 'document')) ?? all.find((r: Rec) => !r.error) ?? all[0];
  };
  function typesetSync(fig: HTMLElement & { satexView?: Rec }) {
    const side = fig.querySelector<HTMLElement>('.ex-side')!, own = () => [...side.querySelectorAll<HTMLElement>('p.ts[data-line]')];
    const lineOf = (el: Element) => {
      const ln = el.closest?.('.ln');
      if (ln) return +ln.dataset.l;
      const cm = el.closest?.('.cm-line'), view = fig.satexView;
      return cm && view ? view.state.doc.lineAt(view.posAtDOM(cm)).number : null;
    };
    const lineEl = (n: number) => {
      const view = fig.satexView;
      if (!view) return fig.querySelector<HTMLElement>(`.ln[data-l="${n}"]`);
      if (n > view.state.doc.lines) return null;
      const { node } = view.domAtPos(view.state.doc.line(n).from);
      return (node.nodeType === 1 ? node : node.parentElement)?.closest('.cm-line');
    };
    const clear = () => fig.querySelectorAll<HTMLElement>('.ts-current, .ts-src').forEach((x) => x.classList.remove('ts-current', 'ts-src'));
    fig.addEventListener('mouseover', (e) => {
      const p = (e.target as Element).closest?.('p.ts[data-line]');
      clear();
      if (p && side.contains(p)) {
        p.classList.add('ts-current');
        for (let n = +p.dataset.line; n <= +p.dataset.last; n++) lineEl(n)?.classList.add('ts-src');
        return;
      }
      const n = !side.contains(e.target as Node) && lineOf(e.target as Element);
      if (!n) return;
      const ps = own(), held = ps.filter((x) => +x.dataset.line! <= n && n <= +x.dataset.last!);
      const here = held.length ? held : ps.filter((x, i) => +x.dataset.line! <= n && (i + 1 >= ps.length || +ps[i + 1]!.dataset.line! > n));
      here.forEach((x) => x.classList.add('ts-current'));
    });
    fig.addEventListener('mouseleave', clear);
  }
  for (const fig of document.querySelectorAll<HTMLElement>('.example:not(.live), .shot-live')) {
    const data = JSON.parse(fig.querySelector<HTMLElement>('.ex-data')!.textContent);
    fig.querySelector<HTMLElement>('.ex-side')!.innerHTML = paragraphs(data.ts ?? []);
    typesetSync(fig);
    const src = fig.querySelector<HTMLElement>('pre.src')!;
    const lines = [...src.querySelectorAll<HTMLElement>('.ln')];
    const begins = lines.findIndex((l) => l.textContent.includes('\\begin{document}'));
    const preamble = (el: Element | null) => el && begins >= 0 && lines.indexOf(el.closest<HTMLElement>('.ln')!) < begins;
    const lit = (ks: string[], on: boolean) => { for (const k of ks) for (const x of fig.querySelectorAll<HTMLElement>(`[data-lint~="${k}"]`)) x.classList.toggle('lit', on); };
    src.addEventListener('mouseover', async (e) => {
      const el = (e.target as Element).closest('[data-cs], [data-lint]');
      if (!el || tip.dataset.pin) return;
      const ks = el.dataset.lint ? el.dataset.lint.split(' ') : [];
      const cs = el.dataset.cs ? record(data, el.dataset.cs, preamble(el)) : null;
      if (!ks.length && !cs) return card.hide(250);
      lit(ks, true);
      const html = (ks.length ? await findingCards(ks.map((k: string) => data.lints[k])) : '') + (cs ? brief(cs) : '');
      if (!el.matches(':hover')) return;
      card.show(el, html);
      tip.dataset.fig = fig.id;
    });
    src.addEventListener('mouseout', (e) => {
      const el = (e.target as Element).closest('[data-lint]');
      if (el) lit(el.dataset.lint.split(' '), false);
      if (!tip.dataset.pin) card.hide(250);
    });
    const pin = (e: Event) => {
      const a = (e.target as Element).closest('[data-cs]');
      const r = a && (e.currentTarget !== tip || tip.dataset.fig === fig.id) && record(data, a.dataset.cs, preamble(a));
      if (!r) return;
      e.preventDefault();
      card.show(a, explain(r, true));
      tip.dataset.fig = fig.id;
      tip.dataset.pin = '1';
    };
    src.addEventListener('click', pin);
    tip.addEventListener('click', pin);
  }

  const MiB = (n: number) => (n / 2 ** 20).toFixed(1), SEV = ['', 'error', 'warning', 'info', 'info'];
  const NAMED = /\\(?:documentclass|usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}/g;
  const PLAIN = /^%\s*!T[eE]X\s+(?:TS-)?program\s*=\s*tex\b/m;
  interface Eng { manifest: Rec; base: string; ask(msg: Rec): Promise<any>; lsp(method: string, params: Rec, note?: boolean): Promise<any>; have: Set<string>; kernel: string | null; open: Set<string> }
  let engine: Promise<Eng> | null = null, say: (html: string, bad?: boolean) => void = () => {};
  const found = new Map();
  async function boot(): Promise<Eng> {
    say('Loading SaTeX…');
    const at = new URL('play/index.html', location.href);
    const manifest = JSON.parse((await (await fetch(at)).text()).match(/<script id="satex-play" type="application\/json">(.*?)<\/script>/s)![1]!);
    const worker = new Worker(URL.createObjectURL(new Blob([manifest.worker], { type: 'text/javascript' })));
    let line: Promise<any> = Promise.resolve(), id = 0;
    const drop = (why: string) => { worker.terminate(); engine = null; say(`SaTeX stopped: ${esc(why)}`, true); calls.fail(new Error(why)); };
    const calls = self.satexCalls((why) => drop(`the analyzer ${why}`));
    worker.onerror = (e) => { e.preventDefault?.(); drop(e.message || 'the worker stopped'); };
    worker.onmessage = ({ data }) => {
      calls.heard();
      if (data.type === 'progress') {
        const step = ({ unpacking: 'Unpacking SaTeX…' } as Record<string, string>)[data.label];
        return say(`${self.satexProgress.html(data.total ? data.loaded / data.total : null, 'loading SaTeX')} ${step ?? `Loading SaTeX${data.loaded ? `: ${MiB(data.loaded)}${data.total ? ` of ${MiB(data.total)}` : ''} MiB` : '…'}`}`);
      }
      if (data.type === 'lsp' || data.type === 'note') for (const m of data.out) if (m.method === 'textDocument/publishDiagnostics') found.set(m.params.uri, m.params.diagnostics);
      calls.take(data);
    };
    // One message at a time, each answered before the next is sent.
    const ask = (msg: Rec): Promise<any> => (line = line.then(() => calls.ask((req) => worker.postMessage({ ...msg, req }), msg.type)));
    const lsp = async (method: string, params: Rec, note = false) => {
      const n = ++id, r = await ask({ type: 'lsp', message: { jsonrpc: '2.0', method, params, ...(note ? {} : { id: n }) } });
      return r.out.find((m: Rec) => m.id === n)?.result;
    };
    const base = new URL(manifest.root, at).href;
    await ask({ type: 'init', base, manifest });
    return { manifest, base, ask, lsp, have: new Set([manifest.kernels[0].id]), kernel: null, open: new Set() };
  }
  const start = () => (engine ??= boot().catch((e) => { say(`SaTeX did not load: ${esc(e.message)}`, true); engine = null; throw e; }));
  let spoken: Promise<Rec[]> | null = null;
  async function wanted(e: Eng, kernel: Rec, text: string) {
    const files = new Set(self.satexLanguageFiles([text]));
    const languages: Rec[] = files.size && e.manifest.languages ? await (spoken ??= fetch(e.base + e.manifest.languages).then((r) => r.json()).catch(() => { spoken = null; return []; })) : [];
    const byId = new Map<string, Rec>([...e.manifest.packages ?? [], ...languages].map((p: Rec): [string, Rec] => [p.id, p])), picked = new Map<string, Rec>();
    const pick = (id: string) => { const p = byId.get(id); if (p && !picked.has(id) && !e.have.has(id)) { picked.set(id, p); p.needs.forEach((n: string) => pick(id.startsWith('lang/') ? n : `${kernel.id}/${n}`)); } };
    for (const p of languages) if (p.files.some(([f]: [string]) => files.has(f.split('/').pop()!))) pick(p.id);
    for (const m of text.matchAll(NAMED)) for (const n of m[1]!.split(',').map((x) => x.trim())) { pick(`${kernel.id}/${n}`); pick(`${kernel.id}/${n}.cls`); }
    return [...picked.values()];
  }
  async function onKernel(e: Eng, kernel: Rec, name: string) {
    if (e.kernel === kernel.id) return;
    if (!e.have.has(kernel.id)) { say(`Loading the ${esc(kernel.label)} kernel…`); await e.ask({ type: 'bundle', base: e.base, entry: kernel }); e.have.add(kernel.id); }
    e.ask({ type: 'reset', args: [...kernel.args, '-f', name], cwd: '/work' });
    await e.lsp('initialize', { processId: null, rootUri: 'file:///work', capabilities: {} });
    await e.lsp('initialized', {}, true);
    e.kernel = kernel.id;
    e.open.clear();
  }
  async function liveEditor(fig: HTMLElement & { satexView?: Rec }, host: HTMLElement, name: string, first: string, data: Rec | null = null) {
    const out = fig.querySelector<HTMLElement>('.live-ts')!, status = fig.querySelector('.live-status'), uri = `file:///work/${name}`;
    let version = 0, timer: ReturnType<typeof setTimeout> | 0 = 0, view: Rec = null!, underline: (ds: Rec[]) => void = () => {}, ran = false, redraw = () => {}, shown = data ? first : null;
    const tell = (html: string, bad = false) => { status!.innerHTML = html; status!.classList.toggle('live-bad', bad); };
    // Only the newest run may end the busy state: an older one is already replaced.
    async function analyze() {
      const mine = version + 1;
      try { await run(); } catch (e: any) {
        if (mine === version) { fig.classList.remove('busy'); tell(`Analysis failed: ${esc(e?.message ?? String(e))}`, true); }
      }
    }
    async function run() {
      say = tell;
      const mine = ++version, now = view.state.doc.toString(), t0 = performance.now();
      fig.classList.toggle('busy', now !== shown);
      const e = await start();
      const kernel = PLAIN.test(now) ? e.manifest.kernels.find((k: Rec) => k.id === 'plain') : e.manifest.kernels[0];
      const more = await wanted(e, kernel, now);
      if (more.length) { tell(`Loading ${esc(more.map((p: Rec) => p.label).join(', '))}…`); await e.ask({ type: 'bundles', base: e.base, entries: more }); more.forEach((p: Rec) => e.have.add(p.id)); }
      if (mine !== version) return;
      tell('Analyzing…');
      e.ask({ type: 'project', dir: '/work', files: { [name]: new TextEncoder().encode(now) } });
      await onKernel(e, kernel, name);
      if (!e.open.has(uri)) {
        e.open.add(uri);
        await e.lsp('textDocument/didOpen', { textDocument: { uri, languageId: 'latex', version: mine, text: now } }, true);
      } else {
        await e.lsp('textDocument/didChange', { textDocument: { uri, version: mine }, contentChanges: [{ text: now }] }, true);
      }
      await e.lsp('satex/analyze', {}, true);
      if (mine !== version) return;
      const rows = (await e.lsp('satex/typeset', { textDocument: { uri } })) ?? [];
      if (mine !== version) return;
      fig.classList.remove('busy');
      ran = true;
      shown = now;
      out.innerHTML = paragraphs(rows.filter((r: Rec) => r.kind === 'paragraph' && !String(r.path ?? '').startsWith('/texmf')));
      redraw();
      underline(found.get(uri) ?? []);
      tell(`Analyzed in ${duration(performance.now() - t0)}. <a href="play/index.html">The playground</a> has traces, the library and more.`);
    }
    const [{ codemirror: { EditorView, basicSetup }, autocomplete: ac, lint, language, oneDark: { oneDark }, state: st }, tex] = await Promise.all([self.siteCM(), self.siteTex()]);
    const pos = (doc: Rec, p: number) => { const l = doc.lineAt(p); return { line: l.number - 1, character: p - l.from }; };
    const off = (doc: Rec, p: Rec) => Math.min(doc.line(Math.min(p.line + 1, doc.lines)).from + p.character, doc.length);
    async function complete(ctx: Rec) {
      const word = ctx.matchBefore(/\\[A-Za-z@]*/);
      if (!word || !engine) return null;
      const e = (await engine)!, r = await e.lsp('textDocument/completion', { textDocument: { uri }, position: pos(ctx.state.doc, ctx.pos) });
      const items = (Array.isArray(r) ? r : r?.items) ?? [];
      return { from: word.from + 1, options: items.slice(0, 200).map((i: Rec) => ({ label: i.label.replace(/^\\/, ''), detail: i.detail, apply: i.insertText?.replace(/^\\/, '') ?? i.label.replace(/^\\/, '') })) };
    }
    const theme = new st.Compartment();
    view = new EditorView({
      parent: host, doc: first,
      extensions: [basicSetup, language.syntaxHighlighting(tex.highlighter), tex.language, lint.linter(null, { tooltipFilter: () => [] }), lint.lintGutter(), ac.autocompletion({ override: [complete] }), theme.of(dark() ? oneDark : []),
        EditorView.updateListener.of((u: Rec) => { if (u.docChanged) { clearTimeout(timer); timer = setTimeout(analyze, 350); } })],
    });
    new MutationObserver(() => view.dispatch({ effects: theme.reconfigure(dark() ? oneDark : []) })).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    underline = (ds) => view.dispatch(lint.setDiagnostics(view.state, ds.map((d) => {
      const from = off(view.state.doc, d.range.start), to = off(view.state.doc, d.range.end);
      return { from, to: Math.min(Math.max(to, from + 1), view.state.doc.length), severity: SEV[d.severity] || 'info', message: d.message, source: d.data?.rule ?? d.code,
        card: d.card ?? { code: d.data?.rule ?? d.code, message: d.message, severity: SEV[d.severity] || 'info', fix: d.data?.fix, applicability: d.data?.applicability ?? 'unsafe' } };
    })));
    fig.satexView = view;
    if (data) underline(data.lints.map((d: Rec) => ({ card: d, message: d.message, code: d.code, severity: SEV.indexOf(d.severity),
      range: { start: { line: d.start[0], character: d.start[1] }, end: { line: d.end[0], character: d.end[1] } } })));
    const findingsAt = (p: number) => {
      const ds: Rec[] = [];
      lint.forEachDiagnostic(view.state, (d: Rec, from: number, to: number) => { if (from <= p && p <= to) ds.push(d.card); });
      return ds.length ? findingCards(ds) : '';
    };
    const built = (p: number) => {
      const doc = view.state.doc, line = doc.lineAt(p);
      const at = [...line.text.matchAll(/\\(?:[A-Za-z@]+|.)/g)].find((m) => m.index <= p - line.from && p - line.from < m.index + m[0].length);
      const begins = doc.toString().indexOf('\\begin{document}');
      const cs = at && record(data!, at[0], begins >= 0 && p < begins);
      return cs ? brief(cs) : '';
    };
    let hovering: ReturnType<typeof setTimeout> | undefined, hovered: number | null = null;
    const hoverAt = async (p: number, again = false) => {
      let html = await findingsAt(p);
      if (ran || !data) {
        const e = (await engine)!, r = await e.lsp('textDocument/hover', { textDocument: { uri }, position: pos(view.state.doc, p) }).catch(() => null);
        const c = r?.contents, value = typeof c === 'string' ? c : c?.value ?? '';
        html += value ? `<div class="hover">${hoverCard(value)}</div>` : '';
      } else html += built(p);
      const at = view.coordsAtPos(p);
      if (!html || !at || !(again ? card.el.dataset.owner === uri && !card.el.hidden : host.matches(':hover'))) return;
      hovered = p;
      card.show({ left: at.left, top: at.top, right: at.right, bottom: at.bottom }, html);
      card.el.dataset.owner = uri;
      delete tip.dataset.fig;
    };
    host.addEventListener('mousemove', (ev: MouseEvent) => {
      const p = view.posAtCoords({ x: ev.clientX, y: ev.clientY });
      if (p == null || tip.dataset.pin || (!data && !engine)) return;
      clearTimeout(hovering);
      hovering = setTimeout(() => hoverAt(p), ran || !data ? 300 : 120);
    });
    host.addEventListener('mouseleave', () => { clearTimeout(hovering); card.hide(350); });
    const act = async (ev: Event) => {
      const edit = (ev.target as Element).closest?.<HTMLElement>('.cmd-edit'), open = (ev.target as Element).closest?.<HTMLElement>('.sd-open');
      if ((!edit && !open) || card.el.dataset.owner !== uri) return;
      ev.preventDefault();
      if (edit) {
        let range: Rec, text: string;
        try { [, range, text] = JSON.parse(decodeURIComponent(edit.dataset.args!)); } catch { return; }
        const tr = view.state.update({ changes: { from: off(view.state.doc, range.start), to: off(view.state.doc, range.end), insert: text ?? '' } });
        view.dispatch(tr);
        if (hovered == null) return card.hide();
        hovered = tr.changes.mapPos(hovered);
        clearTimeout(timer);
        await analyze();
        return hoverAt(hovered!, true);
      }
      card.hide();
      let at: Rec | null = null;
      try { at = JSON.parse(open!.dataset.position!); } catch {}
      const line = at ? view.state.doc.line(Math.min(at.line + 1, view.state.doc.lines)).text.trim() : '';
      const widget = /\\begin\{(?:table|figure)/.test(line) ? 'float' : /\\includegraphics/.test(line) ? 'image' : /\\begin\{tabular/.test(line) ? 'table' : '';
      location.href = `play/index.html#${encodeURIComponent(name)}${widget ? `&widget=${widget}&at=${encodeURIComponent(line.slice(0, 40))}` : ''}`;
    };
    card.el.addEventListener('click', act);
    let caret: { at: number; line: number; idx: number } | null = null, PE: Rec | null = null;
    const typeIn = Object.assign(document.createElement('textarea'), { className: 'pdf-type-in', spellcheck: false, tabIndex: -1 });
    typeIn.setAttribute('aria-label', 'type into the typeset text');
    out.after(typeIn);
    const nodeAt = (box: Node, i: number): [Text, number] | null => {
      const w = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
      for (let n = w.nextNode() as Text | null; n; n = w.nextNode() as Text | null) { if (i <= n.length) return [n, i]; i -= n.length; }
      return null;
    };
    const boxOf = () => caret && out.querySelector<HTMLElement>(`p.ts[data-line="${caret.line}"] .ts-text`);
    redraw = () => {
      out.querySelector('.pdf-caret')?.remove();
      const box = boxOf();
      if (!caret || !box || !PE) return;
      const w = PE.wordAt(view.state.doc.toString(), caret.at), all = box.textContent ?? '';
      if (w) {
        const into = caret.at - w[0], want = caret.idx - into;
        const near = [...all.matchAll(new RegExp(w[1].replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gu'))].map((m) => m.index!).sort((a, b) => Math.abs(a - want) - Math.abs(b - want))[0];
        if (near != null) caret.idx = near + into;
      }
      const spot = nodeAt(box, Math.min(caret.idx, all.length));
      if (!spot) return;
      const r = document.createRange();
      r.setStart(...spot);
      const rect = r.getClientRects()[0] ?? spot[0].parentElement!.getBoundingClientRect(), base = out.getBoundingClientRect();
      out.insertAdjacentHTML('beforeend', `<span class="pdf-caret" style="left:${rect.left - base.left + out.scrollLeft}px;top:${rect.top - base.top + out.scrollTop}px;height:${rect.height}px"></span>`);
    };
    const typeOff = () => { caret = null; out.querySelector('.pdf-caret')?.remove(); };
    typeIn.addEventListener('blur', typeOff);
    const typeAt = async (x: number, y: number) => {
      const target = document.elementFromPoint(x, y), p = target?.closest<HTMLElement>('p.ts[data-line]'), box = p?.querySelector('.ts-text');
      const hit = document.caretPositionFromPoint?.(x, y) ?? (() => { const r = document.caretRangeFromPoint?.(x, y); return r && { offsetNode: r.startContainer, offset: r.startOffset }; })();
      if (!p || !box || !out.contains(p) || !hit || !box.contains(hit.offsetNode)) return;
      const r = document.createRange();
      r.setStart(box, 0);
      r.setEnd(hit.offsetNode, hit.offset);
      const idx = r.toString().length, words = [...(box.textContent ?? '').matchAll(/[\p{L}\p{N}]+/gu)];
      const w = words.find((m) => m.index! <= idx && idx <= m.index! + m[0].length);
      if (!w) return;
      PE ??= await loadPE().catch(() => null);
      if (!PE) return tell('Typing here did not load: edit the source on the left.', true);
      const text = view.state.doc.toString(), doc = view.state.doc, nth = words.filter((m) => m[0] === w[0] && m.index! < w.index!).length, spots: number[] = [];
      for (let n = +p.dataset.line!; n <= Math.min(+p.dataset.last!, doc.lines); n++) {
        const l = doc.line(n);
        for (const [a, b] of PE.spans(l.text, w[0])) { const why = PE.editable(text, l.from + a, l.from + b, []); if (!why || /math/.test(why)) spots.push(l.from + a); }
      }
      const at = spots[nth] ?? spots[0];
      if (at == null) return tell(`“${esc(w[0])}” is not plain text in the source: edit it on the left.`);
      caret = { at: at + idx - w.index!, line: +p.dataset.line!, idx };
      typeIn.focus({ preventScroll: true });
      view.dispatch({ selection: { anchor: caret.at }, scrollIntoView: true });
      redraw();
    };
    out.addEventListener('click', (e) => typeAt(e.clientX, e.clientY));
    const typeWrite = ([from, to, body, k]: [number, number, string, number], shown: string | null, back = 0) => {
      if (!caret) return;
      view.dispatch({ changes: { from, to, insert: body }, selection: { anchor: from + k }, userEvent: 'input.type' });
      const box = boxOf(), spot = box && nodeAt(box, caret.idx - back);
      if (spot && shown != null && spot[1] + back <= spot[0].length) { spot[0].replaceData(spot[1], back, shown); caret.idx += shown.length - back; }
      caret.at = from + k;
      redraw();
    };
    typeIn.addEventListener('input', () => {
      const s = typeIn.value;
      typeIn.value = '';
      for (const c of s) if (caret && PE) { const t = PE.typed(view.state.doc.toString(), caret.at, c, undefined, true); typeWrite(t, t[2] === c ? c : null); }
    });
    typeIn.addEventListener('keydown', (e) => {
      if (!caret || !PE || e.isComposing) return;
      const text = view.state.doc.toString(), at = caret.at;
      if (e.key === 'Escape') { typeIn.blur(); return; }
      if (e.key === 'Backspace' || e.key === 'Delete') {
        e.preventDefault();
        const [from, to] = PE.erased(text, at, e.key === 'Backspace');
        if (from < to) typeWrite([from, to, '', 0], e.key === 'Backspace' && to - from === 1 && /[\p{L}\p{N} ]/u.test(text[from]!) ? '' : null, e.key === 'Backspace' && to - from === 1 ? 1 : 0);
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const br = e.shiftKey || /math/.test(PE.editable(text, at, at, []) ?? '') ? '\n' : '\n\n';
        typeWrite([at, at, br, br.length], null);
        if (br.length > 1) caret = { at: at + 2, line: view.state.doc.lineAt(at + 2).number, idx: 0 };
      } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        e.preventDefault();
        const d = e.key === 'ArrowLeft' ? -1 : 1;
        caret.at = PE.cluster(text, at, d < 0);
        caret.idx = Math.max(0, caret.idx + d);
        view.dispatch({ selection: { anchor: caret.at } });
        redraw();
      }
    });
    return { view, analyze, typeAt, destroy: () => { clearTimeout(timer); version++; typeIn.remove(); typeOff(); view.destroy(); delete fig.satexView; } };
  }
  for (const fig of document.querySelectorAll<HTMLElement>('.example:not(.live)')) {
    const data = JSON.parse(fig.querySelector<HTMLElement>('.ex-data')!.textContent), pre = fig.querySelector<HTMLElement>('pre.src')!, reset = fig.querySelector<HTMLElement>('.ex-reset');
    if (!reset) continue;
    const note = fig.querySelector<HTMLElement>('.live-status')!.innerHTML, side = fig.querySelector<HTMLElement>('.ex-side')!;
    let live: Awaited<ReturnType<typeof liveEditor>> | null = null;
    const placeOf = (e: MouseEvent) => {
      const caret = document.caretPositionFromPoint?.(e.clientX, e.clientY) ?? (() => { const r = document.caretRangeFromPoint?.(e.clientX, e.clientY); return r && { offsetNode: r.startContainer, offset: r.startOffset }; })();
      const lines = [...pre.querySelectorAll<HTMLElement>('.ln')];
      const ln = caret?.offsetNode?.parentElement?.closest('.ln') ?? lines.find((l) => { const r = l.getBoundingClientRect(); return r.top <= e.clientY && e.clientY < r.bottom; });
      if (!ln) return null;
      const line = +ln.dataset.l - 1, length = data.source.split('\n')[line]?.length ?? 0;
      if (!ln.contains(caret?.offsetNode ?? null)) return { line, col: length };
      const span = document.createRange();
      span.setStart(ln, 0);
      span.setEnd(caret!.offsetNode, caret!.offset);
      return { line, col: Math.min(span.toString().length, length) };
    };
    const slide = (ms: number) => new Promise((done) => setTimeout(done, ms));
    pre.addEventListener('click', async (e: MouseEvent) => {
      if (live || (e.target as Element).closest('[data-cs], [data-lint]') || !data.source) return;
      const place = placeOf(e);
      const host = Object.assign(document.createElement('div'), { className: 'src live-src' });
      Object.assign(host.style, { position: 'absolute', visibility: 'hidden', left: `${pre.offsetLeft}px`, top: `${pre.offsetTop}px`, width: `${pre.offsetWidth}px`, minHeight: `${pre.offsetHeight}px` });
      pre.after(host);
      card.hide();
      live = await liveEditor(fig, host, data.name, data.source, data);
      const gutter = host.querySelector('.cm-gutters')?.offsetWidth ?? 0;
      pre.style.transition = 'padding-left .15s var(--ease)';
      pre.style.paddingLeft = `calc(${getComputedStyle(pre).paddingLeft} + ${gutter}px)`;
      await slide(160);
      host.removeAttribute('style');
      host.style.minHeight = `${pre.offsetHeight}px`;
      (pre as ChildNode).replaceWith(host);
      host.animate([{ opacity: 0 }, { opacity: 1 }], 140);
      reset.hidden = false;
      const doc = live.view.state.doc;
      if (place) live.view.dispatch({ selection: { anchor: doc.line(Math.min(place.line + 1, doc.lines)).from + place.col } });
      live.view.focus();
    });
    fig.querySelector<HTMLElement>('.ex-acts a')!.addEventListener('click', async (e) => {
      const text = live?.view.state.doc.toString();
      if (text == null || text === data.source) return;
      e.preventDefault();
      const base = (e.currentTarget as HTMLAnchorElement).href.split('#')[0];
      const packed = new Uint8Array(await new Response(new Blob([new TextEncoder().encode(JSON.stringify({ x: data.name, f: data.name, p: { [data.name]: text } }))]).stream().pipeThrough(new CompressionStream('deflate-raw'))).arrayBuffer());
      const bits = [...packed].map((b) => String.fromCharCode(b)).join('');
      location.href = `${base}#s=${btoa(bits).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')}`;
    });
    reset.addEventListener('click', () => {
      if (!live) return;
      const host = fig.querySelector<HTMLElement>('.live-src')!;
      live.destroy();
      live = null;
      (host as ChildNode).replaceWith(pre);
      pre.style.paddingLeft = '';
      side.innerHTML = paragraphs(data.ts ?? []);
      fig.querySelector<HTMLElement>('.live-status')!.innerHTML = note;
      reset.hidden = true;
    });
  }
  // A shared link, so the live window never depends on an engine starting inside the landing page.
  const playLink = async (file: string, text: string) => {
    const bytes = new TextEncoder().encode(JSON.stringify({ f: file, t: text }));
    const packed = new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(new CompressionStream('deflate-raw'))).arrayBuffer());
    const b64 = btoa(String.fromCharCode(...packed)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
    return `${new URL('play/index.html', location.href).href}#s=${b64}`;
  };
  for (const fig of document.querySelectorAll<HTMLElement>('.shot-live')) {
    const data = JSON.parse(fig.querySelector<HTMLElement>('.ex-data')!.textContent);
    fig.classList.add('shot-link');
    fig.title = 'Open this example in the playground';
    fig.addEventListener('click', async (e) => {
      if ((e.target as Element).closest('a[href]')) return;
      e.preventDefault();
      location.href = await playLink(fig.dataset.name!, data.source);
    });
  }
  const own = document.querySelector<HTMLElement>('.example.live');
  if (own) {
    typesetSync(own);
    const FIRST = '\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, \\emph{#1}!}\n\\begin{document}\n\\section{Welcome}\n\\greet{world} Pages 10-12 come next.\nSee Section~\\ref{sec:none}.\n\\end{document}\n';
    let live: ReturnType<typeof liveEditor> | null = null;
    const open = async () => { if (!live) { live = liveEditor(own, own.querySelector<HTMLElement>('.live-src')!, 'try.tex', FIRST); (await live).analyze(); } };
    document.getElementById(own.getAttribute('aria-labelledby')!)?.addEventListener('click', open);
  }

  const RANK: Record<string, number> = { error: 0, warning: 1, info: 2, hint: 3 };
  const FACETS: Record<string, string> = { sev: 'severities', cat: 'categories', eng: 'engines', fix: 'quick fixes', from: 'origins' };
  const facet = (row: HTMLElement, k: string): string[] => [...row.querySelectorAll<HTMLElement>('.' + k)].flatMap((e): string[] => k === 'sev' ? [e.title.split(' ').pop()!]
    : k === 'eng' ? e.textContent.split(', ') : k === 'fix' ? [e.className.replace(/.*fix-/, '')] : [e.textContent.split(' ')[0]]);
  const key = (cell?: HTMLElement) => { const sev = cell?.querySelector<HTMLElement>('.sev'); return (sev ? RANK[sev.title.split(' ').pop()!] ?? 9 : '') + (cell?.textContent.trim() ?? ''); };
  const SIZES = [25, 50, 100, 0];
  const remember = (name: string, fallback: any) => { try { return JSON.parse(localStorage.getItem(name) ?? 'null') ?? fallback; } catch { return fallback; } };
  const keep = (name: string, value: unknown) => { try { localStorage.setItem(name, JSON.stringify(value)); } catch {} };
  for (const table of document.querySelectorAll<HTMLTableElement>('main table')) {
    const body = table.tBodies[0]!;
    const rows = [...(body?.rows ?? [])];
    if (rows.length < 20) continue;
    const heads = [...table.tHead!.rows[0]!.cells];
    const names = heads.map((h) => h.textContent.trim());
    const grow = Math.max(names.indexOf('summary'), 0) || heads.length - 1;
    for (const row of [table.tHead!.rows[0]!, ...rows]) row.cells[grow]?.classList.add('fill');
    for (const row of rows) {
      if (row.cells[grow]) row.cells[grow].title = row.cells[grow].textContent.trim();
      for (const cell of row.cells) if (cell.textContent.length > 40) cell.classList.add('say');
    }
    table.classList.add('long');
    const scroll = Object.assign(document.createElement('div'), { className: 'table-scroll' });
    table.before(scroll);
    scroll.append(table);
    const bar = Object.assign(document.createElement('div'), { className: 'filters' });
    const text = Object.assign(document.createElement('input'), { type: 'search', placeholder: `filter ${rows.length} rows…` });
    const selects = Object.entries(FACETS).flatMap(([k, label]) => {
      const values = [...new Set(rows.flatMap((r) => facet(r, k)))].sort();
      if (!values.length) return [];
      const select = document.createElement('select');
      select.innerHTML = `<option value="">all ${label}</option>` + (k === 'sev' || k === 'cat' ? '' : '<option value="—">none</option>') +
        values.map((v) => `<option>${v}</option>`).join('');
      select.dataset.k = k;
      return [select];
    });
    const stored = `satex-table:${location.pathname}:${names.join('|')}`;
    const saved: Record<string, any> = remember(stored, {});
    const menu = Object.assign(document.createElement('details'), { className: 'cols',
      innerHTML: '<summary title="columns" aria-label="columns"><svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true"><path d="M2 3h3v10H2zM6.5 3h3v10h-3zM11 3h3v10h-3z" fill="currentColor"/></svg></summary><div></div>' });
    const toggle = (name: string, on: boolean, set: (on: boolean) => void) => {
      const box = Object.assign(document.createElement('input'), { type: 'checkbox', checked: on });
      box.onchange = () => { set(box.checked); saved[name] = box.checked; keep(stored, saved); };
      const label = document.createElement('label');
      label.append(box, ` ${name}`);
      menu.lastChild!.append(label);
      set(on);
    };
    names.forEach((name, i) => toggle(name, saved[name] ?? !['engine', 'origin'].includes(name), (on: boolean) => { for (const row of table.rows) if (row.cells[i]) row.cells[i].hidden = !on; }));
    const stub = () => [...table.querySelectorAll<HTMLElement>('td.fill')].some((td) => td.scrollWidth > td.clientWidth && td.clientWidth < 14 * 16);
    toggle('wrap text', saved['wrap text'] ?? (table.scrollWidth > scroll.clientWidth || stub()), (on: boolean) => table.classList.toggle('wrap', on));
    menu.onclick = (e: Event) => e.stopPropagation();
    menu.onkeydown = (e: KeyboardEvent) => { if (e.key === 'Escape') { menu.open = false; menu.querySelector('summary')?.focus(); } else e.stopPropagation(); };
    document.addEventListener('click', (e) => { if (!menu.contains(e.target as Node)) menu.open = false; });
    bar.append(menu);
    const pager = Object.assign(document.createElement('div'), { className: 'pager' });
    const size = Object.assign(document.createElement('select'), { title: 'rows per page',
      innerHTML: SIZES.map((n) => `<option value="${n}">${n ? `${n} per page` : 'all rows'}</option>`).join('') });
    size.value = String(saved['page size'] ?? SIZES[0]);
    const [prev, next] = ['‹', '›'].map((t) => Object.assign(document.createElement('button'), { type: 'button', textContent: t }));
    const where = Object.assign(document.createElement('span'), { className: 'muted' });
    pager.append(prev, where, next, size);
    scroll.after(pager);
    bar.append(text, ...selects);
    scroll.before(bar);
    let page = 0;
    const apply = () => {
      const q = text.value.toLowerCase();
      const ok = rows.filter((row) => row.textContent.toLowerCase().includes(q) && selects.every((s) => !s.value ||
        (s.value === '—' ? !facet(row, s.dataset.k!).length : facet(row, s.dataset.k!).includes(s.value))));
      const per = +size.value || ok.length || 1, pages = Math.max(1, Math.ceil(ok.length / per));
      page = Math.min(page, pages - 1);
      const shown = new Set(ok.slice(page * per, (page + 1) * per));
      for (const row of rows) row.hidden = !shown.has(row);
      where.textContent = `${ok.length ? page * per + 1 : 0}–${Math.min((page + 1) * per, ok.length)} of ${ok.length}${ok.length < rows.length ? ` (${rows.length} in all)` : ''}`;
      prev.disabled = page === 0;
      next.disabled = page >= pages - 1;
    };
    bar.oninput = () => { page = 0; apply(); };
    size.onchange = () => { saved['page size'] = +size.value; keep(stored, saved); page = 0; apply(); };
    prev.onclick = () => { page -= 1; apply(); };
    next.onclick = () => { page += 1; apply(); };
    (table as Rec).satexFilter = (k: string, value: string) => {
      const select = selects.find((s) => s.dataset.k === k);
      if (select) select.value = value;
      page = 0;
      apply();
    };
    for (const [i, th] of heads.entries()) {
      th.classList.add('sortable');
      th.tabIndex = 0;
      th.onclick = th.onkeydown = (e: Event) => {
        if ((e as KeyboardEvent).key && (e as KeyboardEvent).key !== 'Enter') return;
        const dir = th.getAttribute('aria-sort') === 'ascending' ? -1 : 1;
        for (const h of heads) h.removeAttribute('aria-sort');
        th.setAttribute('aria-sort', dir > 0 ? 'ascending' : 'descending');
        rows.sort((a, b) => dir * key(a.cells[i]).localeCompare(key(b.cells[i]), undefined, { numeric: true }));
        body.append(...rows);
        apply();
      };
    }
    apply();
  }

  for (const h of document.querySelectorAll<HTMLElement>('main h3[id]')) {
    if (!h.nextElementSibling?.classList.contains('badges')) continue;
    const card = document.createElement('section');
    card.className = 'rule';
    h.before(card);
    let n: Element | null = h;
    do { const next: Element | null = n.nextElementSibling; card.append(n); n = next; } while (n && !/^H[1-3]$/.test(n.tagName));
  }
  for (const h of document.querySelectorAll<HTMLElement>('body.doc main :is(h2, h3)[id]')) {
    const a = Object.assign(document.createElement('a'), { className: 'self', href: `#${h.id}`, textContent: '#', title: 'copy the link to this section' });
    a.onclick = () => { try { navigator.clipboard.writeText(new URL(`#${h.id}`, location.href).href); } catch {} };
    h.append(a);
  }
  const FOLD_SHOWN = 3;
  const folds = [...document.querySelectorAll<HTMLElement>('main .fold')].map((f): { f: HTMLElement; set(open: boolean): void } | null => {
    const items = [...f.querySelectorAll<HTMLElement>(':scope > section.rule, :scope > ul > li')], rest = items.slice(FOLD_SHOWN);
    if (!rest.length) return null;
    const more = Object.assign(document.createElement('button'), { type: 'button', className: 'small fold-more' });
    const set = (open: boolean) => {
      for (const n of rest) n.hidden = !open;
      more.setAttribute('aria-expanded', String(open));
      more.textContent = open ? 'Show fewer' : `Show ${rest.length} more`;
    };
    more.onclick = () => { const open = more.getAttribute('aria-expanded') !== 'true'; set(open); if (!open) f.scrollIntoView({ block: 'nearest' }); };
    f.append(more);
    set(false);
    return { f, set };
  }).filter((g): g is { f: HTMLElement; set(open: boolean): void } => !!g);
  const unfold = () => {
    const t = location.hash ? document.getElementById(decodeURIComponent(location.hash.slice(1))) : null;
    t?.closest('details')?.setAttribute('open', '');
    folds.find((g) => g.f.contains(t) && g.f !== t)?.set(true);
    t?.scrollIntoView();
  };
  addEventListener('hashchange', unfold);
  unfold();

  const knows = [...document.querySelectorAll<HTMLElement>('[data-knows]')];
  const dots = document.querySelector<HTMLElement>('.claim-dots');
  if (knows.length > 1 && dots) {
    const mocks = knows.map((k) => k.querySelector('template')?.innerHTML ?? null), effects = knows.map((k) => k.dataset.effect ?? '');
    const parts = knows.map((k) => [...k.childNodes].filter((n) => n.nodeName !== 'TEMPLATE')
      .map((n) => ({ text: n.textContent ?? '', code: n.nodeName === 'CODE', lint: n.nodeName === 'U', fix: (n as HTMLElement).dataset?.fix ?? null, href: n.nodeName === 'A' ? (n as Element).getAttribute('href') : null })));
    const tikz = (html: string) => html.replace(/Tik(?=Z|$)/g, 'Ti<i class="tk">k</i>');
    const typed = (i: number, n: number, delay?: (k: number) => number) => {
      let left = n, at = 0;
      const soft = (shown: string, from: number) => {
        if (!delay) return tikz(esc(shown));
        return [...shown].map((c, j) => {
          const k = from + j, all = text(i);
          const ch = c === 'k' && all.slice(k - 2, k) === 'Ti' && all[k + 1] === 'Z' ? '<i class="tk">k</i>' : esc(c);
          return `<span class="tw" style="animation-delay:${Math.round(delay(k))}ms">${ch}</span>`;
        }).join('');
      };
      return parts[i].map(({ text, code, lint, fix, href }) => {
        const shown = text.slice(0, Math.max(0, left)), from = at;
        left -= text.length;
        at += text.length;
        if (!shown) return '';
        if (lint) return `<u class="claim-fix"><span>${soft(shown, from)}</span><span>${esc(shown === text ? fix ?? '' : '')}</span></u>`;
        return code ? `<code>${soft(shown, from)}</code>` : href ? `<a href="${esc(href)}">${soft(shown, from)}</a>` : soft(shown, from);
      }).join('');
    };
    const length = (i: number) => parts[i].reduce((sum, p) => sum + p.text.length, 0);
    const line = knows[0];
    knows.slice(1).forEach((k) => k.remove());
    line.classList.add('typing');
    let shown = 0, paused = false, timer: ReturnType<typeof setTimeout> | 0 = 0, frame = 0, fit = () => {};
    dots.innerHTML = knows.map((k, i) => `<button type="button" role="tab" aria-selected="${!i}" aria-label="${parts[i].map((p) => p.text).join('')}"></button>`).join('');
    const text = (i: number) => parts[i]!.map((p) => p.text).join('');
    const STEP = 28, FADE = 260;
    // A negative animation delay starts a letter's fade part way, so a redraw never replays it.
    let sweeping = () => '';
    const follow = (k: number) => {
      const letters = line.querySelectorAll<HTMLElement>('.tw'), at = letters[Math.max(0, k - 1)];
      if (!at) return;
      let caret = line.querySelector<HTMLElement>('.tw-caret');
      if (!caret) { caret = document.createElement('i'); caret.className = 'tw-caret'; line.append(caret); }
      const box = line.getBoundingClientRect(), r = at.getBoundingClientRect();
      caret.style.transform = `translate(${(k ? r.right : r.left) - box.left}px, ${r.top + (r.height - caret.offsetHeight) / 2 - box.top}px)`;
    };
    const run = (i: number, _from: number, then: () => void) => {
      const n = length(i), start = performance.now();
      sweeping = () => typed(i, n, (k) => k * STEP - (performance.now() - start));
      line.innerHTML = sweeping();
      follow(0);
      const tick = (now: number) => {
        if (now - start < (n - 1) * STEP + FADE) { follow(Math.min(n, Math.floor((now - start) / STEP) + 1)); frame = requestAnimationFrame(tick); return; }
        line.innerHTML = typed(i, n);
        sweeping = () => '';
        frame = 0;
        then();
      };
      frame = requestAnimationFrame(tick);
    };
    const erase = (then: () => void) => { line.innerHTML = ''; then(); };
    const own = [...document.querySelectorAll<HTMLElement>('.ex-data')].flatMap((s): Rec[] => { try { const d = JSON.parse(s.textContent!); return (Object.values(d.cs).flat() as Rec[]).filter((r) => r.path === d.name && r.effective && r.effective !== r.name); } catch { return []; } });
    const offered = [...new Map(own.map((r) => [r.name, r])).values()].slice(0, 3);
    const CODES: Record<string, number> = { '\\': 0, '{': 1, '}': 2, '$': 3, '&': 4, '#': 6, '^': 7, '_': 8, ' ': 10, '%': 14 };
    const catcode = (c: string) => CODES[c] ?? (/[A-Za-z@]/.test(c) ? 11 : 12);
    const annotate = () => {
      const mark = (c: string) => `<span class="cc${[11, 12].includes(catcode(c)) ? '' : ' cc-hot'}" title="category ${catcode(c)}">${esc(c)}<sub>${catcode(c)}</sub></span>`;
      const word = (w: string) => `<span class="cc-w">${[...w].map(mark).join('')}</span>`;
      const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
      const texts: Text[] = [];
      while (walker.nextNode()) texts.push(walker.currentNode as Text);
      for (const t of texts.filter((t) => t.parentElement!.tagName === 'CODE')) {
        t.replaceWith!(Object.assign(document.createElement('span'), { innerHTML: word(t.data) }));
      }
      let n = 0;
      for (const c of line.querySelectorAll<HTMLElement>('.cc')) c.style.setProperty('--i', String(n++));
    };
    const STEPS: [string, string[]][] = [['expand', ['\\twice', '{ab}']], ['replace', ['#1', '#1']], ['read', ['a', 'b', 'a', 'b']]];
    const stepper = () => {
      let at = 0;
      const rows = STEPS.map(([step, tokens]) => `<li style="--r:${at}"><span class="st-step">${step}</span>${tokens.map((t) => `<code class="st-tk" style="--i:${at++}">${esc(t)}</code>`).join('')}</li>`).join('');
      return `<ol class="claim-steps" aria-hidden="true"><li class="st-head"><span>satex trace</span><span>#1 = ab</span></li>${rows}</ol>`;
    };
    const HITS = [['ρ', '\\rho'], ['ϱ', '\\varrho'], ['℘', '\\wp']];
    const sketchPad = () => `<a class="claim-draw" href="draw/index.html" tabindex="-1" aria-hidden="true"><svg viewBox="0 0 24 24"><path pathLength="1" d="M8 22V9C8 3 20 3 20 10c0 6-9 6-12 2"/></svg><ol>${HITS.map(([s, c], i) => `<li style="--i:${i}"><span class="dr-sym">${s}</span><code class="dr-cmd">${esc(c)}</code></li>`).join('')}</ol></a>`;
    const RUNS = [['run 1', '+', '\\newlabel{sec:intro}{{1}{2}}', '\\ref{sec:intro} → ??'], ['run 2', ' ', '\\newlabel{sec:intro}{{1}{2}}', '\\ref{sec:intro} → 1'], ['run 3', '=', 'no change', 'two runs suffice']];
    const runCards = () => `<div class="claim-runs" aria-hidden="true">${RUNS.map(([run, mark, text, note], i) => `<div class="rn rn-${mark === '+' ? 'add' : mark === '=' ? 'same' : 'keep'}" style="--i:${i}"><div class="rn-head"><span>main.aux</span><span>after ${run}</span></div><div class="rn-line"><b>${esc(mark)}</b><code>${esc(text)}</code></div><div class="rn-note">${esc(note)}</div></div>`).join('')}</div>`;
    const effect = () => {
      if (effects[shown] === 'runs') { line.insertAdjacentHTML('beforeend', runCards()); return true; }
      if (effects[shown] === 'draw') { line.insertAdjacentHTML('beforeend', sketchPad()); return true; }
      if (effects[shown] === 'stepper') {
        line.insertAdjacentHTML('beforeend', stepper());
        const call = line.querySelector<HTMLElement>(':scope > code'), box = line.lastElementChild as HTMLElement;
        if (call) {
          call.classList.add('claim-call');
          const left = Math.max(0, Math.min(call.offsetLeft, line.clientWidth - box.offsetWidth));
          Object.assign(box.style, { marginLeft: `${left}px`, marginRight: '0' });
          box.style.setProperty('--notch', `${call.offsetLeft + call.offsetWidth / 2 - left}px`);
        }
        return true;
      }
      if (effects[shown] === 'catcodes') { annotate(); return true; }
      const wrapped = !!CLAIM_WRAPS[effects[shown]];
      for (const [re, wrap] of CLAIM_WRAPS[effects[shown]] ?? []) line.innerHTML = line.innerHTML.replace(re, wrap as string);
      const chip = (line.querySelector('.claim-anchor') ?? line.querySelector('code')) as HTMLElement | null;
      const mock = effects[shown] === 'complete' && offered.length
        ? offered.map((r) => `<li><code class="usage">${usage(r.effective, typesOf(r)).html}</code><span>${esc(r.file ?? r.path ?? '')}</span></li>`).join('') : mocks[shown];
      if (!mock || !chip) return wrapped;
      line.insertAdjacentHTML('beforeend', `<ul class="claim-complete${chip.matches('.claim-hov') ? ' claim-card' : ''}${effects[shown] === 'complete' ? '' : ' claim-plain'}" aria-hidden="true">${mock}</ul>`);
      const box = line.lastElementChild as HTMLElement;
      box.style.marginLeft = `${Math.max(0, Math.min(chip.offsetLeft, line.clientWidth - box.offsetWidth))}px`;
      return true;
    };
    const SHOWS_AFTER = 700, HOLD = 3400;
    const fits = () => { for (const u of line.querySelectorAll<HTMLElement>('.claim-fix')) { const [from, to] = [...u.children].map((s) => s.getBoundingClientRect().width); u.style.setProperty('--from', `${from}px`); u.style.setProperty('--to', `${to}px`); } };
    const settle = () => {
      timer = setTimeout(() => {
        fits();
        if (effect() || line.querySelector('.claim-fix')) requestAnimationFrame(() => line.classList.add('shows'));
        fit();
        timer = setTimeout(() => paused || show((shown + 1) % knows.length), effects[shown] === 'runs' ? HOLD + 2200 : HOLD);
      }, SHOWS_AFTER);
    };
    const show = (i: number) => {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      line.classList.remove('shows');
      [...dots.children].forEach((d, j) => d.setAttribute('aria-selected', String(j === i)));
      erase(() => { shown = i; run(i, 0, settle); });
    };
    dots.onclick = (e) => { const b = (e.target as Element).closest('button'); if (b) show([...dots.children].indexOf(b)); };
    const claim = line.closest<HTMLElement>('.claim');
    for (const el of [claim!, dots]) { el.onmouseenter = () => (paused = true); el.onmouseleave = () => { paused = false; if (line.classList.contains('shows')) { clearTimeout(timer); timer = setTimeout(() => paused || show((shown + 1) % knows.length), 1500); } }; }
    // The hero keeps the height of its tallest claim, so that nothing below moves.
    const rot = line.parentElement!, hero = line.closest<HTMLElement>('.hero')!;
    const tall = (h: number) => Math.ceil(Math.max(h, parseFloat(getComputedStyle(line).lineHeight) || 0));
    fit = () => { rot.style.height = `${tall(line.offsetHeight)}px`; };
    // the room follows the line's height as the browser lays it out, never by a read per character
    new ResizeObserver(() => fit()).observe(line);
    const reserve = () => {
      const [was, html] = [shown, line.innerHTML];
      let most = 0;
      for (let i = 0; i < knows.length; i++) { shown = i; line.innerHTML = typed(i, length(i)); effect(); most = Math.max(most, line.offsetHeight); }
      [shown, line.innerHTML] = [was, frame ? sweeping() || html : html];
      if (!hero) return fit();
      hero.classList.remove('glued');
      hero.style.height = '';
      rot.style.transition = 'none';
      rot.style.height = `${tall(most)}px`;
      hero.style.height = `${hero.offsetHeight}px`;
      hero.classList.add('glued');
      fit();
      rot.offsetHeight;
      rot.style.transition = '';
    };
    reserve();
    document.fonts?.ready.then(reserve);
    let resized = 0;
    addEventListener('resize', () => { clearTimeout(resized); resized = setTimeout(reserve, 150); }, { passive: true });
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) { line.innerHTML = typed(0, length(0)); effect(); line.classList.add('shows'); fit(); }
    else { line.innerHTML = ''; timer = setTimeout(() => run(0, 0, settle), 800); }
  }

  const shots = [...document.querySelectorAll<HTMLElement>('.shot')];
  if (shots.length && 'IntersectionObserver' in self && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
    const near = new Set();
    const seen = new IntersectionObserver((entries) => {
      for (const e of entries) {
        if (e.isIntersecting) { e.target.classList.remove('pending'); near.add(e.target); } else near.delete(e.target);
      }
    }, { rootMargin: '0px 0px -8% 0px' });
    for (const s of shots) {
      if (s.getBoundingClientRect().top > innerHeight) s.classList.add('pending');
      seen.observe(s);
    }
    let queued = false;
    const drift = () => {
      queued = false;
      for (const s of near as Set<HTMLElement>) {
        const r = s.getBoundingClientRect(), mid = (r.top + r.height / 2) / innerHeight - .5;
        s.style.setProperty('--lift', `${(Math.max(-1, Math.min(1, mid)) * -4).toFixed(1)}px`);
      }
    };
    const wide = matchMedia('(min-width: 48rem)');
    addEventListener('scroll', () => { if (!queued && wide.matches) { queued = true; requestAnimationFrame(drift); } }, { passive: true });
  }

  for (const row of document.querySelectorAll<HTMLElement>('.cards')) {
    const cards = [...row.querySelectorAll<HTMLElement>(':scope > .shot')], n = cards.length;
    if (n < 3 || matchMedia('(prefers-reduced-motion: reduce)').matches || !matchMedia('(min-width: 48rem)').matches) continue;
    const wrap = Object.assign(document.createElement('div'), { className: 'cards-wrap ring' });
    const nav = (d: string, label: string, arrow: string) => {
      const b = Object.assign(document.createElement('button'), { type: 'button', className: `cards-nav cards-${d}`, textContent: arrow });
      b.setAttribute('aria-label', label);
      return b;
    };
    const prev = nav('prev', 'previous card', '‹'), next = nav('next', 'next card', '›');
    row.before(wrap);
    wrap.append(row, prev, next);
    row.tabIndex = 0;
    const step = 360 / n, FRONT = 1.16;
    let at = 0, goal = 0, raf = 0, front = -1;
    const norm = (d: number) => ((d % 360) + 540) % 360 - 180;
    const draw = () => {
      raf = 0;
      at += (goal - at) * .14;
      if (Math.abs(goal - at) < .05) at = goal;
      const cw = cards[0]!.offsetWidth, radius = Math.min(cw * .82 / Math.sin(step * Math.PI / 180), cw * 2.6);
      row.style.height = `${Math.ceil(Math.max(...cards.map((c) => c.offsetHeight)) * (FRONT + .02))}px`;
      let best = 0, bestCos = -2;
      cards.forEach((c, i) => {
        const a = norm(i * step - at), r = a * Math.PI / 180, cos = Math.cos(r);
        const x = Math.sin(r) * radius, z = (cos - 1) * radius * .55;
        const k = (FRONT * .8 ** Math.min(3, Math.abs(a) / step)).toFixed(3);
        // the front card at rest: a flat transform, rasterized at its scale (a 3D one keeps its first, blurry bitmap)
        c.style.transform = at === goal && Math.abs(a) < .01 ? `translateX(-50%) scale(${k})` : `translate3d(calc(-50% + ${x.toFixed(1)}px), 0, ${z.toFixed(1)}px) rotateY(${(-a * .22).toFixed(2)}deg) scale(${k})`;
        c.style.opacity = Math.max(0, Math.min(1, (cos + .1) / .8)).toFixed(3);
        c.style.setProperty('--title', Math.max(0, (cos - .55) / .45).toFixed(3));
        c.style.zIndex = String(Math.round(cos * 100) + 100);
        c.style.pointerEvents = cos > .2 ? '' : 'none';
        if (cos > bestCos) { bestCos = cos; best = i; }
      });
      if (best !== front) {
        front = best;
        cards.forEach((c, i) => c.classList.toggle('ring-front', i === best));
      }
      // at rest no layer hint: the browser draws the cards again at their scale, crisp
      row.classList.toggle('ring-still', at === goal);
      if (at !== goal) raf = requestAnimationFrame(draw);
    };
    const kick = () => { if (!raf) raf = requestAnimationFrame(draw); };
    const turn = (by: number) => { goal = Math.round((goal + by * step) / step) * step; kick(); };
    const EVERY = 8000, HOLD = 20000;
    let held = 0, hover = false, seen = false;
    const hold = () => { held = performance.now() + HOLD; };
    prev.onclick = () => { hold(); turn(-1); };
    next.onclick = () => { hold(); turn(1); };
    row.addEventListener('keydown', (e) => { if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && e.target === row) { e.preventDefault(); hold(); turn(e.key === 'ArrowLeft' ? -1 : 1); } });
    const face = (i: number) => { hold(); goal += norm(i * step - goal); kick(); };
    cards.forEach((c, i) => c.addEventListener('click', (e) => { if (i !== front) { e.preventDefault(); face(i); } }, true));
    const linked = () => { const i = cards.findIndex((c) => `#${c.id}` === location.hash); if (i >= 0) { face(i); wrap.scrollIntoView(); } };
    addEventListener('hashchange', linked);
    linked();
    let drag: { x: number; from: number; moved: boolean } | null = null;
    row.addEventListener('pointerdown', (e: PointerEvent) => { if (e.button === 0) { hold(); drag = { x: e.clientX, from: goal, moved: false }; } });
    addEventListener('pointermove', (e) => {
      if (!drag) return;
      const dx = e.clientX - drag.x;
      if (Math.abs(dx) > 6) drag.moved = true;
      if (drag.moved) { goal = drag.from - dx / wrap.clientWidth * step * 2.2; at = goal; kick(); }
    });
    addEventListener('pointerup', () => { if (drag?.moved) { turn(0); row.addEventListener('click', (e: Event) => { e.preventDefault(); e.stopPropagation(); }, { capture: true, once: true }); } drag = null; });
    wrap.addEventListener('pointerenter', () => { hover = true; });
    wrap.addEventListener('pointerleave', () => { hover = false; });
    new IntersectionObserver(([e]) => { seen = !!e?.isIntersecting; }, { threshold: .5 }).observe(wrap);
    setInterval(() => { if (seen && !hover && !drag && !document.hidden && !wrap.contains(document.activeElement) && performance.now() >= held) turn(1); }, EVERY);
    const grown = new ResizeObserver(kick);
    grown.observe(wrap);
    cards.forEach((c) => grown.observe(c));
    kick();
  }

  const wins = [...new Set([...document.querySelectorAll<HTMLElement>('video.shot-video[data-src]')].map((v) => v.parentElement))];
  if (wins.length && 'IntersectionObserver' in self) {
    const still = matchMedia('(prefers-reduced-motion: reduce)');
    const seen = new Map<HTMLElement, number>();
    let focus: HTMLElement | null = null, chosen: HTMLElement | null = null;
    const shown = (w: HTMLElement) => [...w.querySelectorAll<HTMLElement>('video.shot-video')].find((v) => v.checkVisibility());
    const load = (v: HTMLVideoElement) => {
      if (v.childElementCount) return;
      v.innerHTML = `<source type="video/webm" src="${v.dataset.src}.webm"><source type="video/mp4" src="${v.dataset.src}.mp4">`;
      v.load();
    };
    // Pause only: a clip out of focus keeps its frame.
    const stop = (w: HTMLElement) => { for (const v of w.querySelectorAll<HTMLVideoElement>('video')) v.pause(); w.closest('.shot')?.classList.remove('shot-focus'); };
    const play = (w: HTMLElement) => {
      const v = shown(w);
      if (!v) return;
      load(v as HTMLVideoElement);
      if (v.ended) v.currentTime = 0;
      v.addEventListener('playing', () => v.classList.add('playing'), { once: true });
      v.play().catch(() => {});
      w.closest('.shot')?.classList.add('shot-focus');
    };
    const pick = () => {
      let best = null, score = .25;
      for (const [w, ratio] of seen) {
        const r = w.getBoundingClientRect(), off = Math.abs((r.top + r.bottom) / 2 - innerHeight / 2) / innerHeight;
        const s = ratio * (1 - Math.min(off, 1));
        if (s > score) [best, score] = [w, s];
      }
      const want = still.matches ? chosen : best;
      if (want === focus) return;
      if (focus) stop(focus);
      focus = want;
      if (focus) play(focus);
    };
    const io = new IntersectionObserver((entries) => {
      for (const e of entries) e.isIntersecting ? seen.set(e.target as HTMLElement, e.intersectionRatio) : seen.delete(e.target as HTMLElement);
      if (chosen && !seen.has(chosen)) chosen = null;
      pick();
    }, { threshold: [0, .25, .5, .75, 1] });
    for (const w of wins as HTMLElement[]) {
      io.observe(w);
      const b = Object.assign(document.createElement('button'), { type: 'button', className: 'shot-play', textContent: '▶' });
      b.setAttribute('aria-label', 'play the animation');
      b.onclick = (e) => { e.preventDefault(); e.stopPropagation(); chosen = chosen === w ? null : w; pick(); b.textContent = chosen === w ? '❚❚' : '▶'; };
      w.append(b);
    }
    let queued = false;
    addEventListener('scroll', () => { if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; pick(); }); } }, { passive: true, capture: true });
    still.addEventListener?.('change', () => { if (focus) stop(focus); focus = chosen = null; pick(); });
    const restart = () => { if (focus) { stop(focus); play(focus); } };
    matchMedia('(prefers-color-scheme: dark)').addEventListener?.('change', restart);
    new MutationObserver(restart).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  }

  const catcodes = document.querySelector('a.brand')?.getAttribute('href')?.replace(/index\.html$/, '') ?? '';
  for (const root of document.querySelectorAll<HTMLElement>('body.doc main')) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: (n: Node) => n.parentElement!.closest('a, pre, code, h1, h2, h3') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT });
    const found: Text[] = [];
    while (walk.nextNode()) if (/\bcategor(?:y|ies) \d/.test((walk.currentNode as Text).data)) found.push(walk.currentNode as Text);
    for (const n of found) {
      const span = document.createElement('span');
      span.innerHTML = esc(n.data).replace(/\b(categor(?:y|ies) )(1[0-5]|\d)\b/g, (m, w, k) => `${w}<a class="catcode" href="${catcodes}wiki/domains.html#catcode-${k}">${k}</a>`);
      (n as ChildNode).replaceWith(...span.childNodes);
    }
  }

  const told = (text: string) => esc(text).replace(/\\[A-Za-z@]+/g, '<code>$&</code>');
  const framed = new Map<string, (n: number) => void>();
  for (const film of document.querySelectorAll<SVGSVGElement>('svg.film')) {
    const steps = [...film.querySelectorAll<SVGElement>('.fm-f')], note = self.satexTip!.note;
    const within = steps.map((s, i) => i > 0 && s.classList.contains('fm-in')), outer = within.map((inner, i) => inner ? within.lastIndexOf(false, i) : i);
    let opened = -1;
    const open = (i: number) => !within[i] || outer[i] === opened;
    const names = (s: SVGElement) => [...s.querySelectorAll<SVGElement>('.fm-stage')].map((g) => g.dataset.say!.replace(/^\d+ /, '')).join(', ');
    const box = Object.assign(document.createElement('div'), { className: 'film-box' });
    const keys = Object.assign(document.createElement('div'), { className: 'film-keys', innerHTML:
      '<button class="ghost" type="button" data-go="back">◀</button><button class="ghost" type="button"></button><button class="ghost film-in" type="button"></button>' +
      '<button class="ghost" type="button" data-go="on">▶</button><div class="film-bar">' +
      steps.map((_, i) => `<button type="button" aria-label="step ${i + 1} of ${steps.length}" title="${esc(`${steps[i]!.dataset.where}: ${names(steps[i]!)}`)}"><i></i></button>`).join('') + '</div><span></span>' });
    box.style.setProperty('--hold', `${film.dataset.hold}s`);
    film.classList.add('still');
    film.before(box);
    box.append(film);
    if (steps.length > 1) box.append(keys);
    const [back, toggle, into, on] = keys.querySelectorAll('button'), parts = [...keys.querySelectorAll<HTMLButtonElement>('.film-bar button')];
    const place = keys.querySelector('span')!;
    let at = 0;
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches, key = Math.min(+(film.dataset.key ?? steps.length - 1), steps.length - 1);
    let playing = false;
    const play = (yes: boolean) => {
      playing = yes;
      box.classList.toggle('paused', !yes);
      toggle!.textContent = yes ? 'Pause' : 'Play';
    };
    const show = (i: number) => {
      at = (i + steps.length) % steps.length;
      if (outer[at] !== opened) opened = -1;
      steps.forEach((s, k) => s.classList.toggle('on', k === at));
      parts.forEach((p, k) => { p.classList.toggle('done', k < at); p.classList.toggle('on', k === at); p.toggleAttribute('aria-current', k === at); p.hidden = !open(k); p.classList.toggle('inner', within[k]!); });
      const main = outer[at]!, count = +steps[main]!.dataset.inside!, inner = within[at + 1] || within[at];
      place.textContent = `${within.slice(0, main + 1).filter((w) => !w).length} / ${within.filter((w) => !w).length}`;
      const kernel = `${count > 9 ? count : 'the'} steps of the kernel and the packages`;
      const [next, prev] = [within[at + 1], within[at - 1]];
      const [onText, onTitle] = within[at] ? (next ? ['Next inside ▶', 'The next step inside this command'] : ['Out ▶', 'Back to the document, its next step'])
        : next && opened !== at ? ['Over ▶', `The next step of the document, passing over ${kernel} inside this one`] : ['Next ▶', 'The next step'];
      const [backText, backTitle] = within[at] ? (prev ? ['◀ Back inside', 'The step before, inside this command'] : ['◀ Out', 'The command of the document this runs in'])
        : ['◀ Back', 'The step before'];
      Object.assign(on!, { textContent: onText, title: `${onTitle} (→)` }); on!.setAttribute('aria-label', onTitle);
      Object.assign(back!, { textContent: backText, title: `${backTitle} (←)` }); back!.setAttribute('aria-label', backTitle);
      into!.hidden = !inner;
      into!.textContent = within[at] ? 'Step out' : 'Step inside';
      into!.title = within[at] ? 'Back to the command of the document (i)' : `${count > 9 ? `This command runs ${count} steps of the kernel and the packages. ` : ''}Show the first of them (i)`;
    };
    let moved = false;
    const step = (i: number) => { moved = true; play(false); show(i); };
    const along = (i: number, by: number) => { do i = (i + by + steps.length) % steps.length; while (!open(i)); return i; };
    back!.onclick = () => step(along(at, -1));
    on!.onclick = () => step(along(at, 1));
    into!.onclick = () => { if (within[at]) { const main = outer[at]!; opened = -1; step(main); } else { opened = at; step(at + 1); } };
    const start = () => { if (calm) step(along(at, 1)); else { if (at === key && !moved) show(0); play(true); } };
    toggle!.onclick = () => (playing ? play(false) : start());
    let over = false;
    box.addEventListener('pointerenter', () => { over = true; }); box.addEventListener('pointerleave', () => { over = false; });
    document.addEventListener('keydown', (e) => {
      if (!(over || box.contains(document.activeElement)) || e.altKey || e.ctrlKey || e.metaKey || (e.target as Element).closest?.('input, textarea, [contenteditable]')) return;
      const go = { ArrowRight: on, ArrowLeft: back, i: into.hidden ? null : into }[e.key];
      if (go) { e.preventDefault(); go.click(); }
    });
    parts.forEach((p, i) => { p.onclick = () => step(i); p.addEventListener('animationend', () => show(along(i, 1))); });
    const partOf = (e: Event) => film.contains(e.target as Node) ? (e.target as Element).closest<SVGElement>('[data-say], use') : null;
    const cardOf = (el: SVGElement) => (el.matches('use') ? film.querySelector<SVGElement>(`${el.getAttribute('href')!} > *`)! : el).dataset;
    const tell = (el: SVGElement) => {
      const { say, what, here, to, stage } = cardOf(el), lit = steps[at]!.dataset.stages!.split(' ');
      const next = stage && !lit.includes(stage) ? steps.findIndex((s, i) => i > at && open(i) && s.dataset.stages!.split(' ').includes(stage)) : -1;
      note.show(el, `<div class="cs-card"><div class="cs-head"><b>${esc(say)}</b></div><p>${told(what!)}</p>${here ? `<p>${told(here)}</p>` : ''}` +
        `<div class="cs-src">${next > 0 ? `Used again in step ${next + 1}. ` : ''}<a href="#${to}">Read more</a></div></div>`);
      return next;
    };
    const look = (el: SVGElement | null) => {
      box.classList.toggle('held', !!el);
      const node = el?.dataset.node;
      film.classList.toggle('fm-focus', !!node);
      const near = new Set(node ? [node] : []);
      for (const edge of steps[at]!.querySelectorAll<SVGElement>('.fm-edge')) {
        const ends = edge.dataset.ends!.split(' '), lit = !!node && ends.includes(node);
        edge.classList.toggle('fm-lit', lit);
        if (lit) ends.forEach((e) => near.add(e));
      }
      for (const v of steps[at]!.querySelectorAll<SVGElement>('.fm-vertex')) v.classList.toggle('fm-near', near.has(v.dataset.node!));
      if (el) tell(el);
    };
    // on the document, after the handler there that closes the note
    document.addEventListener('mouseover', (e) => { const el = partOf(e); if (el || box.classList.contains('held') && !(e.target as Element).closest?.('.tip-note')) look(el); });
    document.addEventListener('focusin', (e) => { const el = partOf(e); if (el) look(el); });
    const press = (e: Event) => {
      const el = partOf(e);
      if (!el) return;
      e.preventDefault();
      const next = tell(el), to = el.dataset.at ? +el.dataset.at : next > 0 ? next : at;
      step(to);
      look(el.dataset.stage ? steps[to]!.querySelector<SVGElement>(`[data-stage="${el.dataset.stage}"]`) ?? el : el.dataset.node ? steps[to]!.querySelector(`[data-node="${el.dataset.node}"]`) : el);
    };
    film.addEventListener('click', (e) => { if (partOf(e)) press(e); else if (!playing && steps.length > 1) start(); });
    const auto = film.dataset.play !== undefined && !calm;
    const rest = () => { if (playing && !auto) { play(false); show(key); } };
    box.addEventListener('pointerleave', () => { if (!box.contains(document.activeElement)) rest(); });
    box.addEventListener('focusout', (e) => { if (!box.contains(e.relatedTarget as Node) && !box.matches(':hover')) rest(); });
    film.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') press(e); });
    film.setAttribute('role', 'group');
    for (const el of film.querySelectorAll('.fm-stage, .fm-vertex')) { el.setAttribute('tabindex', '0'); el.setAttribute('role', 'button'); el.setAttribute('aria-label', `${(el as SVGElement).dataset.say}. ${(el as SVGElement).dataset.what}`); }
    let started = false;
    new IntersectionObserver(([e]) => {
      box.classList.toggle('away', !e!.isIntersecting);
      if (auto && e!.isIntersecting && !started) { started = true; start(); }
    }, { threshold: .4 }).observe(film);
    play(false);
    show(key);
    framed.set(film.id.replace(/^film-/, ''), (n: number) => { step(within.map((w, i) => w ? -1 : i).filter((i) => i >= 0)[n - 1] ?? 0); box.scrollIntoView({ block: 'nearest', behavior: calm ? 'auto' : 'smooth' }); });
  }
  const toFrame = (hash: string) => { const m = /^#([\w-]+)-(\d+)$/.exec(hash), go = m && framed.get(m[1]!); if (go) go(+m[2]!); return !!go; };
  document.addEventListener('click', (e) => { const a = (e.target as Element).closest?.<HTMLAnchorElement>('a[href^="#"]'); if (a && toFrame(a.getAttribute('href')!)) e.preventDefault(); });
  toFrame(location.hash);

  const searchUrl = document.querySelector<HTMLMetaElement>('meta[name="satex-docs"]')?.content;
  if (searchUrl) {
    type Lookup = Awaited<ReturnType<ReturnType<typeof window.satexTexlive.find_>>>;
    type Section = [at: string, page: string, heading: string, text: string];
    const MOST = 30, AROUND = 70, TRY = ['\\label', 'catcode', 'unknown values', 'unused macro', 'VS Code', 'satex.yaml', 'why is this undecided'];
    const docsRoot = searchUrl.replace(/[^/]*$/, '');
    const box = Object.assign(document.createElement('dialog'), { className: 'docs-search', innerHTML:
      '<input type="search" placeholder="Search" aria-label="search" autocomplete="off" spellcheck="false" role="combobox" aria-expanded="true" aria-autocomplete="list" aria-controls="docs-hits">' +
      '<div id="docs-hits" role="listbox" aria-label="results"></div>' });
    box.setAttribute('aria-label', 'search');
    document.body.append(box);
    const input = box.querySelector('input')!, hits = box.querySelector<HTMLElement>('#docs-hits')!;
    let index: Promise<Section[]> | null = null, asked = 0;
    const load = () => index ??= fetch(searchUrl).then((r) => { if (!r.ok) throw new Error(String(r.status)); return r.json(); }).catch((e) => { index = null; throw e; });
    const choose = (to: Element | null | undefined) => {
      if (!to) return;
      for (const a of hits.querySelectorAll('a')) a.setAttribute('aria-selected', String(a === to));
      input.setAttribute('aria-activedescendant', to.id);
      to.scrollIntoView({ block: 'nearest' });
    };
    const marked = (text: string, words: RegExp) => text.split(words).map((t, i) => i % 2 ? `<mark>${esc(t)}</mark>` : esc(t)).join('');
    const anyOf = (words: string[]) => new RegExp(`(${words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'gi');
    const light = (words: string[]) => {
      if (!('highlights' in CSS)) return;
      const ranges: Range[] = [], root = document.querySelector('main');
      const shown = { acceptNode: (n: Node) => n.parentElement?.closest('svg') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT };
      const walk = words.length && root ? document.createTreeWalker(root, NodeFilter.SHOW_TEXT, shown) : null;
      while (walk?.nextNode()) {
        const text = walk.currentNode as Text;
        for (const m of text.data.matchAll(anyOf(words))) { const r = new Range(); r.setStart(text, m.index); r.setEnd(text, m.index + m[0].length); ranges.push(r); }
      }
      CSS.highlights.delete('found');
      if (ranges.length) CSS.highlights.set('found', new Highlight(...ranges));
    };
    const FOUND = 'satex-docs-found';
    try { light(JSON.parse(sessionStorage.getItem(FOUND) ?? '[]')); sessionStorage.removeItem(FOUND); } catch { }
    addEventListener('pointerdown', () => light([]));
    addEventListener('keydown', (e) => { if (e.key === 'Escape') light([]); });
    // whether the reader chose a hit by hand: what arrives later must not move the choice then
    let chosen = false;
    const search = async () => {
      chosen = false;
      const turn = ++asked, words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
      input.removeAttribute('aria-activedescendant');
      if (!words.length) {
        hits.innerHTML = '<p class="docs-try">Try ' + TRY.map((t) => `<button type="button" class="ghost">${esc(t)}</button>`).join(' ') + '</p>';
        return;
      }
      let all: Section[];
      // without the docs' index the database still answers
      let lost = '';
      try { all = await load(); } catch { all = []; lost = '<p>The search index could not be loaded.</p>'; }
      if (turn !== asked) return;
      const found: [number, Section][] = [];
      for (const s of all) {
        const page = s[1].toLowerCase(), heading = s[2].toLowerCase(), text = s[3].toLowerCase();
        let score = 0;
        for (const w of words) {
          const one = (heading.includes(w) ? heading.startsWith(w) ? 12 : 8 : 0) + (page.includes(w) ? s[2] ? 2 : 10 : 0) + (text.includes(w) ? 1 : 0);
          if (!one) { score = 0; break; }
          score += one;
        }
        if (score && text.includes(words.join(' '))) score += 2;
        if (score) found.push([s[0].startsWith('changelog') ? score / 4 : score, s]);
      }
      found.sort((a, b) => b[0] - a[0]);
      const mark = anyOf(words), q = input.value.trim();
      let n = 0;
      const option = (href: string, title: string, small: string, text: string) =>
        `<a role="option" id="docs-hit-${n++}" href="${esc(href)}" aria-selected="false"><b>${title}</b>${small ? `<small>${esc(small)}</small>` : ''}<span>${text}</span></a>`;
      const group = (name: string, l: string[]) => l.length ? `<p class="docs-group">${name}</p>${l.join('')}` : '';
      const sections = (name: string, rule: boolean, most: number) => {
        const l = found.filter(([, s]) => s[0].startsWith('wiki/lint') === rule);
        return group(name, l.slice(0, most).map(([, [at, page, heading, text]]) => {
          const first = Math.max(0, text.search(mark)), from = Math.max(0, first - AROUND);
          const cut = `${from ? '…' : ''}${text.slice(from, first + 2 * AROUND)}${text.length > first + 2 * AROUND ? '…' : ''}`;
          return option(docsRoot + at, marked(heading || page, mark), heading ? page : '', marked(cut, mark));
        })) + (l.length > most ? `<p>${l.length - most} more. Add a word to narrow the search.</p>` : '');
      };
      // the database's name without its kind, ranked by how it is written like what was typed
      const bare = (name: string) => name.replace(/^(?:\\|env:|fn:|key:\/?)/, ''), want = bare(q.replace(/^\\begin\{([^}]*)\}?$/, '$1'));
      const fit = (name: string) => satexCase(bare(name), want), named = (name: string) => bare(name).toLowerCase() === want.toLowerCase();
      const show = (got: Lookup | null, failed = false) => {
        const at = hits.querySelector('a[aria-selected="true"]')?.getAttribute('href');
        n = 0;
        const docs = sections('Docs', false, dbPage ? 5 : MOST) + sections('Lint rules', true, dbPage ? 3 : MOST);
        const to = (hash: string) => `${dbPage!.href.split('#')[0]}#${hash}`;
        const commands = got?.commands.toSorted((a, b) => fit(a.name) - fit(b.name)) ?? [], packages = got?.packages.toSorted((a, b) => fit(a.name) - fit(b.name)) ?? [];
        const names = (title: string, kind: RegExp) => group(title, commands.filter((c) => kind.test(c.name)).map((c) => option(to(`q=${encodeURIComponent(c.name)}`),
          `<code>${marked(c.name.startsWith('\\') ? c.name : c.name.startsWith('env:') ? `\\begin{${bare(c.name)}}` : bare(c.name), mark)}</code>`, '',
          esc(`from ${c.by.slice(0, 4).join(', ')}${c.by.length > 4 ? ` and ${c.by.length - 4} more` : ''}`))));
        const data = names('Commands', /^\\/) + names('Environments', /^env:/) + names('Keys and functions', /^(?:key|fn):/) +
          group('Packages', packages.map((p) => option(to(`p=${encodeURIComponent(p.name)}`), marked(p.name, mark), '', marked(p.short, mark))));
        // a command, or a name the database has as typed, is what was asked for
        const first = q.startsWith('\\') || [...commands, ...packages].some((x) => named(x.name));
        const wait = !dbPage || got ? '' : `<p role="status">${failed ? 'The database could not be loaded.' : 'Looking in the database…'}</p>`;
        hits.innerHTML = (first ? data + docs : docs + data) + lost + wait || '<p>Nothing found.</p>';
        choose((chosen ? [...hits.querySelectorAll('a')].find((a) => a.getAttribute('href') === at) : null) ?? hits.querySelector('a'));
      };
      show(null);
      if (!dbPage) return;
      try {
        const got = await (await database())(q);
        if (turn === asked) show(got);
      } catch { if (turn === asked) show(null, true); }
    };
    const dbPage = document.querySelector<HTMLAnchorElement>('#site-nav a[href$="db/index.html"]');
    let lookup: Promise<ReturnType<typeof window.satexTexlive.find_>> | null = null;
    // the database page's scripts and name lists, fetched at the first search only
    const database = () => lookup ??= (async () => {
      const now = new URL('now.json', dbPage!.href);
      const r = await fetch(now);
      if (!r.ok) throw new Error(String(r.status));
      const { data, scripts }: { data: string; scripts: string[] } = await r.json();
      if (!window.satexTexlive) await Promise.all(scripts.map((src) => new Promise((ok, no) => {
        document.head.append(Object.assign(document.createElement('script'), { src: new URL(`../${src}`, now).href, async: false, onload: ok, onerror: no }));
      })));
      return window.satexTexlive.find_(new URL(data, now).href);
    })().catch((e) => { lookup = null; throw e; });
    const open = () => { if (box.open) return; box.showModal(); input.value ||= document.querySelector<HTMLInputElement>('#tl-search')?.value ?? ''; input.select(); search(); load().catch(() => {}); };
    input.addEventListener('input', search);
    box.addEventListener('keydown', (e) => {
      const at = hits.querySelector<HTMLAnchorElement>('a[aria-selected="true"]');
      if (e.key === 'Enter' && e.target === input && !e.isComposing) { e.preventDefault(); at?.click(); }
      else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        if (e.target === input && (e.key === 'ArrowUp' ? input.selectionStart! > 0 : input.selectionEnd! < input.value.length)) return;
        e.preventDefault(); chosen = true; const as = [...hits.querySelectorAll('a')], i = at ? as.indexOf(at) : -1; choose(as[(i + (e.key === 'ArrowDown' ? 1 : as.length - 1)) % as.length]); }
    });
    hits.addEventListener('click', (e) => {
      const to = (e.target as Element).closest('a'), example = (e.target as Element).closest('.docs-try button');
      if (example) { input.value = example.textContent!; input.focus(); search(); }
      if (!to) return;
      const words = input.value.toLowerCase().split(/\s+/).filter((w) => w.length > 1);
      box.close();
      if (to.pathname === location.pathname) light(words);
      else try { sessionStorage.setItem(FOUND, JSON.stringify(words)); } catch { }
    });
    // delegated: a page adds such a button later (the names index without a hit), with its own query
    document.addEventListener('click', (e) => {
      if (!(e.target as Element).closest?.('[data-docs-search]')) return;
      const typed = document.querySelector<HTMLInputElement>('#ls-search')?.value;
      if (typed) input.value = typed;
      open();
    });
    if (!document.body.classList.contains('play')) document.addEventListener('keydown', (e) => {
      const typing = (e.target as Element).closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"])');
      const slash = e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !typing, k = e.key.toLowerCase() === 'k' && (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey;
      if ((slash || k && !typing) && !document.querySelector('dialog[open]')) { e.preventDefault(); open(); }
    });
  }

  if (matchMedia('(max-width: 52rem)').matches) document.querySelector('.side-pages')?.removeAttribute('open');
  const toc = document.getElementById('toc');
  const heads = [...document.querySelectorAll<HTMLElement>('body.doc main :is(h2, h3)[id]')];
  if (!toc || heads.length < 2) return toc?.remove();
  let group: string | null = null;
  const blocks = heads.map((h) => {
    const g = h.closest('.fold[id]')?.querySelector('.fold-head')?.textContent ?? null;
    const name = g?.split(/\s+[(—-]/)[0] ?? '';
    const open = g && g !== group ? `<div class="grp-block"><span class="grp-row"><a class="grp" href="#category-${esc(name.toLowerCase())}" data-cat="${esc(name)}">${esc(g)}</a><button type="button" class="grp-more" aria-expanded="false" title="list its rules" aria-label="list its rules">▸</button></span><div class="grp-items" hidden>` : '';
    const close = group && g !== group ? '</div></div>' : '';
    group = g;
    const text = [...h.childNodes].filter((n) => !n.classList?.contains('self')).map((n) => n.textContent).join('').trim(), short = text.split(': ')[0];
    return `${close}${open}<a class="${h.localName}" href="#${h.id}" title="${esc(text)}">${esc(short)}</a>`;
  });
  toc.innerHTML = '<b>On this page</b><div class="toc-list">' + blocks.join('') + (group ? '</div></div>' : '') + '</div>';
  toc.addEventListener('click', (e) => {
    const more = (e.target as Element).closest('.grp-more');
    if (more) {
      const items = more.closest('.grp-block')!.querySelector<HTMLElement>('.grp-items')!;
      items.hidden = !items.hidden;
      more.setAttribute('aria-expanded', String(!items.hidden));
      more.textContent = items.hidden ? '▸' : '▾';
      return;
    }
    const grp = (e.target as Element).closest('a.grp');
    document.querySelector('main table.long')?.satexFilter?.('cat', grp?.dataset.cat ?? '');
  });
  const map = document.querySelector<SVGSVGElement>('body.doc main svg.map[data-side]')?.cloneNode(true) as SVGSVGElement | undefined;
  if (map) { map.classList.add('side-map'); toc.prepend(map); document.body.classList.add('has-side-map'); }
  const links = new Map([...toc.querySelectorAll<HTMLElement>('a.h2, a.h3')].map((a, i) => [heads[i], a]));
  const list = toc.querySelector<HTMLElement>('.toc-list')!;
  let last: Element | undefined;
  const mark = () => {
    const first = heads.findLast((h) => h.getBoundingClientRect().top < innerHeight * .3) ?? heads[0]!;
    if (first === last) return;
    last = first;
    for (const a of links.values()) a.classList.remove('on');
    links.get(first)!.classList.add('on');
    const top = first.localName === 'h2' ? first : heads.slice(0, heads.indexOf(first)).findLast((h) => h.localName === 'h2');
    for (const a of map?.querySelectorAll('a') ?? []) a.classList.toggle('on', [`#${first.id}`, `#${top?.id}`].includes(a.getAttribute('href')!));
    let open = false;
    for (const h of heads) {
      if (h.localName === 'h2') open = h === top;
      else links.get(h)!.classList.toggle('open', open);
    }
    const at = links.get(first)!.getBoundingClientRect(), box = list.getBoundingClientRect();
    if (at.top < box.top || at.bottom > box.bottom) list.scrollTop += at.top - box.top - box.height / 3;
  };
  let due = 0;
  addEventListener('scroll', () => { due ||= requestAnimationFrame(() => { due = 0; mark(); }); }, { passive: true });
  mark();
})();

(() => {
  const top = document.querySelector<HTMLElement>('.top[data-season]'), files = top?.dataset.season;
  if (!top || !files) return;
  const [plain, ...guests] = files.split(' ') as [string, ...string[]];
  const body = document.body, play = body.classList.contains('play'), xmas = self.siteChristmas(new Date());
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]>) => Object.assign(document.createElement(tag), props);
  const penguin = el('img', { className: 'pingu', src: plain, alt: '' });
  if (!play) document.querySelector('body > footer')?.append(penguin);

  if (!xmas) return;
  const KEY = 'satex-season';
  const toggle = el('button', { type: 'button', className: 'season-btn', title: 'snow' });
  toggle.setAttribute('aria-label', 'snow and Christmas decorations');
  toggle.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1v14M2 4.5l12 7M2 11.5l12-7M6 2l2 2 2-2M6 14l2-2 2 2"/></svg>';
  let drawn = false;
  const show = (on: boolean) => {
    toggle.setAttribute('aria-pressed', String(on));
    body.classList.toggle('festive', on);
    penguin.src = on ? guests[0]! : plain;
    if (on && !drawn) { drawn = true; decorate(); }
  };
  toggle.onclick = () => {
    const on = !body.classList.contains('festive');
    try { localStorage.setItem(KEY, on ? 'on' : 'off'); } catch {}
    show(on);
  };
  top.querySelector('#theme')?.before(toggle);
  let off = false;
  try { off = localStorage.getItem(KEY) === 'off'; } catch {}
  show(!off);

  function decorate() {
    document.querySelectorAll('.shots > .shot-big').forEach((box, i) => {
      if (i % 3 === 0) box.append(el('img', { className: 'guest', src: guests[i / 3 % guests.length]!, alt: '' }));
    });
    const snow = el('div', { className: `snow${play ? ' strip' : ''}` });
    snow.setAttribute('aria-hidden', 'true');
    const any = (from: number, to: number) => from + Math.random() * (to - from);
    for (let i = 0, n = play ? 8 : 32; i < n; i++) {
      const flake = document.createElement('i'), fall = any(12, 26) / (play ? 4 : 1);
      flake.style.cssText = `left:${any(0, 100)}%;width:${any(2, 5)}px;opacity:${any(.25, .8)};animation-name:snow-${i % 4};`
        + `animation-duration:${fall}s;animation-delay:${-any(0, fall)}s`;
      snow.append(flake);
    }
    body.prepend(snow);
    let away = false;
    // and holds still while a search is typed: each frame of it is work beside the key's
    const pause = () => snow.classList.toggle('paused', away || document.hidden || !!document.activeElement?.matches('input[role=combobox], input[type=search]'));
    for (const e of ['visibilitychange', 'focusin', 'focusout']) document.addEventListener(e, pause);
    new IntersectionObserver(([seen]) => { away = !seen!.isIntersecting; pause(); }).observe(snow);
  }
})();
