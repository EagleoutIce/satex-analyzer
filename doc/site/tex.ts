// Compile on a static host: tex-worker.js runs pdfTeX, pdf.js shows what it wrote. The answer has the
// shape of the local server's (crates/cli/src/cli/gui/compile.rs), so the PDF pane reads both alike.
// `parseLog` follows crates/cli/src/cli/compile.rs `parse_log`.

export {};
/** The browser TeX's setup: the worker and pdf.js URLs (build.py), and the rest the worker reads. */
interface TexSetup { pdfjs: string; pdfWorker: string; worker: string; [more: string]: unknown }
/** A log line placed: `path:line`, as the local server's `parse_log` gives it. */
interface LogRecord { path: string; line: number | null; severity: 'error' | 'warning'; code: string; message: string }
/** What tex-worker.js answers a build. */
interface TexRun {
  outputs: { name: string; bytes: Uint8Array }[]; job: string; commands: unknown; from: Record<string, number>; asked: string[]; dead: string[]; failed: string[];
  biblatex?: boolean; nopdf?: boolean; ahead?: number;
}
/** A build the site ships (build.py `first_answer`): of exactly `files` (texts by name), what it wrote (name, size) in one blob at `at`. */
interface Shipped { main: string; files: Record<string, string>; at: string; job: string; outputs: [string, number][]; command: string }
/** The pdf.js objects used here. */
interface PdfPage {
  view: number[]; pageNumber: number; getViewport(o: { scale: number }): { width: number; height: number };
  render(o: Rec): { promise: Promise<void> }; getTextContent(o?: Rec): Promise<{ items: Rec[] }>; getStructTree(): Promise<Rec | null>; getAnnotations(o: Rec): Promise<Rec[]>; cleanup(): void;
  getOperatorList(): Promise<{ fnArray: number[]; argsArray: any[] }>;
  commonObjs: { has(id: string): boolean; get(id: string): Rec | undefined };
}
interface PdfDoc {
  numPages: number; getPage(n: number): Promise<PdfPage>; getDestination(name: string): Promise<any[] | null>; getPageIndex(ref: unknown): Promise<number>;
  getPageLabels(): Promise<string[] | null>;
}
interface PdfLib { GlobalWorkerOptions: { workerSrc: string }; OPS: Record<string, number>; getDocument(o: Rec): { promise: Promise<PdfDoc>; destroy(): void }; PDFWorker: new () => unknown }
/** A structure element on a page: its text (the first `TAG_TEXT` characters), its place in bp from the top left.
 * `own`: it holds content itself, not only through its children. */
interface Tag { role: string; text: string; own: boolean; alt?: string; lang?: string; rect: number[] | null; kids: Tag[] }
declare global { interface Window { satexTex: typeof satexTex } }
const satexTex = (() => {
  const DPI = 144, BP_PER_INCH = 72;
  const GUI = '<code class="satex-gui">satex gui</code>';
  const escape = self.satexEsc;
  const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);

  /** The file a log line opens with `(path` and closes with `)`, tracked on a stack. */
  function track(line: string, files: string[]) {
    for (let i = 0; i < line.length; i++) {
      if (line[i] === ')') files.pop();
      else if (line[i] === '(') {
        const name = /^[^\s()]*/.exec(line.slice(i + 1))![0];
        files.push(name.includes('.') && /^[./]|\//.test(name) ? name : '');
        i += name.length;
      }
    }
  }
  /** The log's errors and warnings: `{path, line, severity, code, message}`, the paths the project's where known. */
  function parseLog(log: string, known: Set<string>, main: string) {
    const out: LogRecord[] = [], files: string[] = [], lines = log.split('\n');
    const own = (p?: string) => { const n = (p ?? '').replace(/^\.\//, ''); return known.has(n) ? n : main; };
    const push = (path: string | undefined, line: number | null, error: boolean, message: string) => out.push({ path: own(path), line, severity: error ? 'error' as const : 'warning' as const, code: error ? 'tex-error' : 'tex-warning', message });
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]!, placed = /^(.*?(?:\.tex|\.sty|\.cls|\/[^:]*)):(\d+): (.*)$/.exec(line);
      if (placed && !line.startsWith('(')) {
        let message = placed[3]!;
        // a package error goes on in lines that start with `(package)`
        while (/^\(.*\)/.test(lines[i + 1] ?? '')) message += ` ${lines[++i]!.replace(/^[^)]*\)/, '').trim()}`;
        if (!/^(Emergency stop\.|\s*==> Fatal error)/.test(message)) push(placed[1], +placed[2]!, true, message);
        continue;
      }
      if (/(?:LaTeX|Package \S+|Class \S+) Warning: /.test(line)) {
        let message = line.slice(line.search(/LaTeX|Package |Class /));
        while (/^(\(|  )/.test(lines[i + 1] ?? '')) message += ` ${lines[++i]!.replace(/^\([^)]*\)/, '').trim()}`;
        // the end-of-run summaries repeat what was said where it arose
        if (message.startsWith('LaTeX Warning: There were') || message.includes('Label(s) may have changed')) continue;
        const at = /on input line (\d+)/.exec(message);
        push(files.findLast(Boolean), at ? +at[1]! : null, false, message);
        continue;
      }
      const fatal = line.startsWith('! ') && !out.some((r) => r.severity === 'error') ? line.slice(2) : /^\*\*\* \((.*)\)$/.exec(line)?.[1];
      if (fatal) { push(files.findLast(Boolean), null, true, fatal); continue; }
      if (/^(Over|Under)full \\/.test(line)) { push(files.findLast(Boolean), +(/at lines? (\d+)/.exec(line)?.[1] ?? 0) || null, false, line); continue; }
      track(line, files);
    }
    return out;
  }

  /** A source's name for people: this site, or its host. */
  const hostName = (h: string) => h === location.host ? 'this site' : h;
  const listed = (names: string[]) => names.map((n) => `<code>${escape(n)}</code>`).join(', ');
  /** What a build could not do here, in words, with where it can: the reasons a browser's pdfTeX has. */
  function advice(log: string, run: TexRun, engine?: string) {
    const say: string[] = [], names = [...new Set([...log.matchAll(/File `([^']+)' not found/g)].map((m) => m[1]!))];
    const asked = run.asked.map(hostName).join(', '), dead = run.dead.map(hostName).join(', ');
    if (names.length) say.push(run.asked.length
      ? `The browser's TeX found no ${listed(names)}. It looked in the project, its core tree and the browser's cache, then asked ${escape(asked)}.`
      : `The browser's TeX found no ${listed(names)} in the project, its core tree or the browser's cache. Downloads are off in Settings, under Compile.`);
    // a host down on a probe for a file nobody needs is no news: Commands names it
    if (dead && (names.length || run.nopdf)) say.push(`No answer from ${escape(dead)}${run.failed.length ? `, which may hold ${listed(run.failed)}` : ''}.`);
    if (/requires either XeTeX or|requires XeTeX|requires LuaTeX|LuaTeX or XeTeX/.test(log) || (engine && engine !== 'pdftex' && (!['context', 'plain'].includes(engine) || run.nopdf))) say.push(`The browser's TeX is pdfTeX only${engine && engine !== 'pdftex' ? `, this project runs on ${escape(engine)}` : ''}.`);
    if (/shell-escape|shell escape|write18 enabled/i.test(log) && /Error/.test(log)) say.push('The browser\'s TeX runs no programs: a document that needs shell escape stops or lacks its output.');
    if (run.biblatex) say.push('The bibliography needs biber, which the browser\'s TeX lacks: its citations stay unresolved.');
    return say.length ? `${say.join(' ')} ${GUI} builds with your own TeX and packages.` : '';
  }

  /** pdf.js, once. */
  let pdfjs: Promise<PdfLib> | null = null;
  function pdfLib(tex: TexSetup): Promise<PdfLib> {
    return pdfjs ??= import(tex.pdfjs).then((lib: PdfLib) => {
      lib.GlobalWorkerOptions.workerSrc = tex.pdfWorker;
      return lib;
    });
  }
  const png = (canvas: HTMLCanvasElement) => new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), 'image/png'));
  /** A page as a PNG blob at `DPI`. */
  /** `unseen`: this tab may be in the background, where the display intent waits for animation frames that never come. */
  async function draw(page: PdfPage, unseen = false) {
    const viewport = page.getViewport({ scale: DPI / BP_PER_INCH }), canvas = document.createElement('canvas');
    canvas.width = Math.ceil(viewport.width);
    canvas.height = Math.ceil(viewport.height);
    await page.render({ canvas, canvasContext: canvas.getContext('2d'), viewport, intent: unseen ? 'print' : 'display' }).promise;
    return png(canvas);
  }
  /** A page's raster images as `[l, t, r, d]` in bp from the top left: each image's unit square under the
   * transformation in force where it is painted (forms nest theirs). Dark paper keeps their colours. */
  async function rastersOf(lib: PdfLib, page: PdfPage) {
    const [x0, , , y1] = page.view as [number, number, number, number], { fnArray, argsArray } = await page.getOperatorList(), O = lib.OPS, out: number[][] = [];
    const mul = (a: number[], b: number[]) => [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]];
    let m = [1, 0, 0, 1, 0, 0];
    const stack: number[][] = [];
    fnArray.forEach((fn, i) => {
      const a = argsArray[i];
      if (fn === O.save) stack.push(m);
      else if (fn === O.restore) m = stack.pop() ?? m;
      else if (fn === O.transform) m = mul(m, a);
      else if (fn === O.paintFormXObjectBegin) { stack.push(m); if (a?.[0]) m = mul(m, [...a[0]]); }
      else if (fn === O.paintFormXObjectEnd) m = stack.pop() ?? m;
      else if (fn === O.paintImageXObject || fn === O.paintInlineImageXObject || fn === O.paintImageXObjectRepeat) {
        const xs = [m[4], m[0] + m[4], m[2] + m[4], m[0] + m[2] + m[4]], ys = [m[5], m[1] + m[5], m[3] + m[5], m[1] + m[3] + m[5]];
        out.push([Math.min(...xs) - x0, y1 - Math.max(...ys), Math.max(...xs) - x0, y1 - Math.min(...ys)]);
      }
    });
    return out;
  }
  /** Where each character of a text run starts, and its end, along its baseline. pdf.js gives a run one width, often a
   * whole line: its words are as wide as the run's face (else Computer Modern's) sets them, its spaces (TeX's glue, no
   * glyph of the face) share what is left, all alike as one line's glue is. A character's share alone made every
   * glyph equally wide, and the echo set the line with other widths than the build had. */
  let probe: CanvasRenderingContext2D | null = null;
  function stopsOf(str: string, width: number, size: number, face: string): number[] {
    probe ??= document.createElement('canvas').getContext('2d')!;
    probe.font = `100px "${face}", "Latin Modern Roman", serif`;
    const at: number[] = [0], wide = (t: string) => probe!.measureText(t).width * size / 100;
    const spaces = str.match(/\s/g)?.length ?? 0, words = str.split(/\s/).map(wide), ink = words.reduce((a, b) => a + b, 0);
    let space = spaces ? (width - ink) / spaces : 0;
    // (a face that measures nothing like the run: its characters by their own widths, scaled to it)
    const fits = spaces > 0 && space > 0.1 * size && space < 2 * size;
    const scale = fits ? 1 : width / (wide(str) || 1);
    if (!fits) space = wide(' ') * scale;
    let from = 0, word = 0;
    for (let i = 0; i < str.length; i++) {
      if (/\s/.test(str[i]!)) { from = at[i]! + space; word = i + 1; at.push(from); } else at.push(from + wide(str.slice(word, i + 1)) * scale);
    }
    return at;
  }
  /** A page's words as `pdftotext -bbox` gives them: `[page, x0, y0, x1, y1, text]` in bp from the top left. */
  async function wordsOf(page: PdfPage, number: number) {
    const [x0, , , y1] = page.view as [number, number, number, number], out: (string | number)[][] = [];
    for (const item of (await page.getTextContent()).items) {
      if (!item.str?.trim()) continue;
      const [a, b, c, d, e, f] = item.transform as number[], x = e! - x0, y = y1 - f!, stops = stopsOf(item.str, item.width, Math.hypot(c!, d!), item.fontName);
      // the box stands along the item's baseline and its up direction, so a turned word's box is where its glyphs are
      const along = Math.hypot(a!, b!) || 1, up = Math.hypot(c!, d!) || 1;
      for (const m of item.str.matchAll(/\S+/g)) {
        const s = [stops[m.index]!, stops[m.index + m[0].length]!], t = [-item.height * 0.2, item.height * 0.8];
        const xs = s.flatMap((p) => t.map((q) => x + (a! * p) / along + (c! * q) / up)), ys = s.flatMap((p) => t.map((q) => y - (b! * p) / along - (d! * q) / up));
        out.push([number, Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys), m[0]]);
      }
    }
    return out;
  }
  const TAG_TEXT = 120;
  const around = (a: number[] | null, b: number[] | null) => a && b ? [Math.min(a[0]!, b[0]!), Math.min(a[1]!, b[1]!), Math.max(a[2]!, b[2]!), Math.max(a[3]!, b[3]!)] : a ?? b;
  /** A page's part of the structure tree, null where the page has none. The tree names marked content by id, the
   * text content says what stands in it. */
  async function tagsOf(page: PdfPage): Promise<Tag[] | null> {
    const root = await page.getStructTree();
    if (!root) return null;
    const [x0, , , y1] = page.view as [number, number, number, number], marked = new Map<string, { text: string; rect: number[] | null }>(), open: (string | undefined)[] = [];
    for (const i of (await page.getTextContent({ includeMarkedContent: true })).items) {
      if (i.type === 'endMarkedContent') open.pop();
      else if (i.type) { open.push(i.id); if (i.id && !marked.has(i.id)) marked.set(i.id, { text: '', rect: null }); }
      else {
        // marked content without an id (a span in a paragraph) belongs to the one around it
        const m = marked.get(open.findLast(Boolean) ?? '');
        if (!m) continue;
        m.text += i.str + (i.hasEOL ? ' ' : '');
        const x = i.transform[4] - x0, y = y1 - i.transform[5];
        if (i.str.trim()) m.rect = around(m.rect, [x, y - i.height * 0.8, x + i.width, y + i.height * 0.2]);
      }
    }
    const tag = (n: Rec): Tag => {
      const t: Tag = { role: String(n.role ?? ''), text: '', own: false, alt: n.alt, lang: n.lang, rect: null, kids: [] };
      for (const c of n.children ?? []) {
        const part = c.type ? marked.get(c.id) : tag(c);
        if (c.type) t.own = true; else t.kids.push(part as Tag);
        if (part && t.text.length < TAG_TEXT) t.text += part.text;
        t.rect = around(t.rect, part?.rect ?? null);
      }
      t.text = t.text.replace(/\s+/g, ' ').slice(0, TAG_TEXT);
      // a picture has no text: the file gives its box
      if (n.bbox) t.rect = [n.bbox[0] - x0, y1 - n.bbox[3], n.bbox[2] - x0, y1 - n.bbox[1]];
      return t;
    };
    return tag(root).kids;
  }
  /** A page's links: `{page, rect, uri}` or `{page, rect, to}`, in fractions of their page from the top left. */
  async function linksOf(doc: PdfDoc, page: PdfPage, number: number) {
    const [x0, y0, x1, y1] = page.view as [number, number, number, number], w = x1 - x0, h = y1 - y0, out: Rec[] = [];
    for (const a of await page.getAnnotations({ intent: 'display' })) {
      if (a.subtype !== 'Link' || !a.rect) continue;
      const [l, b, r, t] = a.rect, rect = [(l - x0) / w, (y1 - t) / h, (r - l) / w, (t - b) / h];
      // `url` is set only for a safe scheme, `unsafeUrl` is the address as written
      if (a.url) { out.push({ page: number, rect, uri: a.unsafeUrl ?? a.url }); continue; }
      try {
        const d = typeof a.dest === 'string' ? await doc.getDestination(a.dest) : a.dest;
        if (!d) continue;
        const to = await doc.getPage(await doc.getPageIndex(d[0]) + 1), [vx0, vy0, vx1, vy1] = to.view, kind = d[1]?.name;
        const [x, y] = kind === 'XYZ' ? [d[2], d[3]] : /^Fit(B?H)$/.test(kind ?? '') ? [null, d[2]] : kind === 'FitR' ? [d[2], d[5]] : [null, null];
        out.push({ page: number, rect, to: { page: to.pageNumber, x: ((x ?? vx0) - vx0) / (vx1 - vx0), y: Math.max(0, (vy1 - (y ?? vy1)) / (vy1 - vy0)) } });
      } catch {} // a link to nowhere is no link
    }
    return out;
  }
  /** pdf.js's worker for the pane's PDFs, started once: one per document cost each build its start. */
  let shared: unknown = null;
  /** A built PDF opened for the pane: page sizes and labels at once, each page drawn when asked. `src` is its URL. */
  async function open(tex: TexSetup, src: string) {
    const lib = await pdfLib(tex), task = lib.getDocument({ url: src, isEvalSupported: false, fontExtraProperties: true, worker: shared ??= new lib.PDFWorker() }), doc = await task.promise;
    const sizes: number[][] = [];
    for (let n = 1; n <= doc.numPages; n++) {
      const v = (await doc.getPage(n)).getViewport({ scale: DPI / BP_PER_INCH });
      sizes.push([Math.ceil(v.width), Math.ceil(v.height)]);
    }
    const labels = await doc.getPageLabels().catch(() => null);
    // a closed document (a newer build replaced it) is asked nothing: pdf.js would throw from its torn-down worker port
    let closed = false;
    const page = (n: number) => closed ? Promise.reject(new Error('the PDF was closed')) : doc.getPage(n);
    const rasters = new Map<number, number[][]>();
    return {
      sizes, pagelabels: (labels ?? []).map((label, index) => ({ index, label: { '/P': label } })),
      /** Page `n` as a PNG URL at `DPI`. */
      draw: async (n: number) => { const p = await page(n), blob = await draw(p); rasters.set(n, await rastersOf(lib, p).catch(() => [])); p.cleanup(); return URL.createObjectURL(blob); },
      /** The same for a page shown in another tab (pdfPop). */
      drawUnseen: async (n: number) => URL.createObjectURL(await draw(await page(n), true)),
      /** Page `n`'s raster images (rastersOf), once it was drawn. */
      images: (n: number) => rasters.get(n) ?? [],
      /** Page `n`'s text runs in bp from the top left: baseline `y`, `size`, and `font`, the family pdf.js loaded the
       * embedded font as (in the page's document while this PDF is open): the echo of typed text is set in it. `name`:
       * the font's own name (`CMMI10`, pdf.js's extra font properties), once the page was drawn: typed math is
       * previewed in the page's math faces. */
      async runs(n: number) {
        const p = await page(n), [x0, , , y1] = p.view as [number, number, number, number];
        const name = (f: string) => { try { return p.commonObjs.has(f) ? String(p.commonObjs.get(f)?.name ?? '') : ''; } catch { return ''; } };
        return (await p.getTextContent()).items.filter((i) => i.str?.trim()).map((i) => ({ x: i.transform[4] - x0, y: y1 - i.transform[5], w: i.width, size: Math.hypot(i.transform[2], i.transform[3]), str: i.str, font: i.fontName, name: name(i.fontName) }));
      },
      /** Page `n`'s words alone, for the echo before every page's are read. */
      words: async (n: number) => wordsOf(await page(n), n),
      /** The words and links of every page, as `pdftotext -bbox` and the server's links give them. */
      async text() {
        const wordList: unknown[] = [], linkList: unknown[] = [];
        for (let n = 1; n <= doc.numPages; n++) {
          const p = await page(n);
          wordList.push(...await wordsOf(p, n));
          linkList.push(...await linksOf(doc, p, n));
        }
        return { wordList, linkList };
      },
      /** Page `n`'s structure elements (tagsOf). */
      tags: async (n: number) => tagsOf(await page(n)),
      close: () => { closed = true; return task.destroy(); },
    };
  }

  /** The worker, kept between builds: it holds the engine and what it has fetched. */
  let worker: Worker | null = null, warm = false;
  const MIB = 1048576;
  /** A step the worker said, in words: true when it was one. */
  const said = (data: Rec, tell: (m: string) => void) => {
    if (data.progress) tell(`downloading ${data.progress.label}: ${Math.round(data.progress.loaded / MIB)} of ${Math.round(data.progress.size / MIB)} MiB`);
    else if (data.fetching) tell(`fetching ${data.fetching}`);
    else if (data.phase) tell(data.phase);
    else return false;
    return true;
  };
  /** What the worker owes, and who hears its steps: the last build asked for. */
  let calls: ReturnType<typeof self.satexCalls> | null = null, hear: (m: string) => void = () => {};
  /** The worker goes with what it holds, what it owes ends with `why`: the next build starts another. */
  function drop(why: Error) {
    const c = calls;
    worker?.terminate();
    worker = calls = null;
    warm = false;
    c?.fail(why);
  }
  const crashed = (why: string) => Object.assign(new Error(why), { crash: true });
  /** The worker, its engine downloading and starting while the page still gathers what to build. */
  function boot(tex: TexSetup, tell: (m: string) => void, from: unknown) {
    hear = tell;
    if (worker) return;
    tell('starting the TeX worker');
    // silent, it is dropped and the build ends with that: the same files would silence the next one too
    const w = worker = new Worker(tex.worker), c = calls = self.satexCalls((why) => drop(new Error(`the TeX worker ${why}`)));
    w.onmessage = ({ data }) => { c.heard(); if (!said(data, hear)) c.take(data); };
    w.onerror = (e) => { e.preventDefault?.(); if (worker === w) drop(crashed(e.message || 'the TeX worker stopped')); };
    w.postMessage({ boot: tex, from });
  }
  /** An abort of the engine (a trap, out of memory): its instance takes no more builds. */
  const ABORT = /RuntimeError|Aborted|unreachable|out of memory|memory access out of bounds|stack overflow/i;
  /** A build's answer. A worker that dies or aborts is dropped, the error says `crash`. */
  async function ask(message: Rec, tell: (m: string) => void): Promise<TexRun> {
    boot(message.tex, tell, message.from);
    try {
      const run = await calls!.ask((req) => worker!.postMessage({ ...message, req }), 'build');
      warm = true;
      return run;
    } catch (e) {
      const why = e as Error & { crash?: boolean };
      if (why.crash || !ABORT.test(why.message)) throw why;
      drop(why);
      throw crashed(why.message);
    }
  }

  /** Builds `main` of `files`, asking the sources `from`: `{answer, gz}`, the pane's answer and the SyncTeX data for its worker to parse.
   * `want`: the files the analysis saw it read, fetched side by side before the first run. */
  async function build(tex: TexSetup, files: Record<string, unknown>, main: string, engine: string | undefined, tell: (m: string) => void, from: unknown, want: string[] | Promise<string[]> = []) {
    boot(tex, tell, from);
    const context = engine === 'context';
    const message = { tex, files, main, from, engine, want: [...await want, ...context ? (tex as Rec).context ?? [] : []] };
    // a crashed engine starts again and builds once more
    const run = await ask(message, tell).catch((e) => {
      if (!e.crash) throw e;
      tell('the TeX engine stopped, starting it again');
      return ask(message, tell);
    });
    tell('reading the log');
    return answerOf(run, files, main, engine);
  }
  /** The build the site ships of `main`, for exactly these files: null for any other text. Its pages stand until a build of the page's own. */
  async function shipped(tex: TexSetup, files: Record<string, unknown>, main: string) {
    const s = tex.shipped as Shipped | undefined, names = Object.keys(files);
    if (!s || main !== s.main || names.length !== Object.keys(s.files).length || names.some((n) => files[n] !== s.files[n])) return null;
    const r = await fetch(s.at).catch(() => null);
    if (!r?.ok) return null;
    const got = new Uint8Array(await r.arrayBuffer());
    const all = got[0] === 0x1f && got[1] === 0x8b ? new Uint8Array(await new Response(new Blob([got as BlobPart]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer()) : got;
    let at = 0;
    const outputs = s.outputs.map(([name, size]) => ({ name, bytes: all.slice(at, at += size) }));
    if (at !== all.length) return null;
    const { answer, gz } = answerOf({ outputs, job: s.job, commands: [{ command: s.command, status: 0, ms: 0 }], from: {}, asked: [], dead: [], failed: [] }, files, main);
    return { answer: { ...answer, shipped: true, cached: true }, gz };
  }
  /** The pane's answer and the SyncTeX data of what a run wrote. */
  function answerOf(run: TexRun, files: Record<string, unknown>, main: string, engine?: string) {
    const by: Record<string, Uint8Array> = Object.fromEntries(run.outputs.map((o) => [o.name, o.bytes]));
    const decoded: Record<string, string> = {};
    for (const n of Object.keys(by)) if (/\.(log|blg|ilg)$/.test(n)) decoded[n] = text(by[n]!);
    const log = decoded[`${run.job}.log`] ?? '';
    const dir = main.includes('/') ? main.slice(0, main.lastIndexOf('/') + 1) : '';
    const records = parseLog(log, new Set(Object.keys(files).map((n) => n.startsWith(dir) ? n.slice(dir.length) : n)), main.slice(dir.length)).map((r) => ({ ...r, path: dir + r.path }));
    const blobs: Record<string, string> = {};
    for (const [name, bytes] of Object.entries(by)) blobs[name] = URL.createObjectURL(new Blob([bytes as BlobPart], { type: name.endsWith('.pdf') ? 'application/pdf' : /\.(log|aux|toc|lof|lot|out|bbl|blg|ilg|ind|idx)$/.test(name) ? 'text/plain' : 'application/octet-stream' }));
    const answer = {
      browser: true, ahead: run.ahead, pdf: by[`${run.job}.pdf`] ? `${run.job}.pdf` : null, dpi: DPI, records, logs: decoded, stderr: '',
      blobs,
      commands: run.commands, from: Object.entries(run.from).map(([h, n]) => [hostName(h), n]), asked: run.asked.map(hostName), dead: run.dead.map(hostName), outputs: run.outputs.map((o) => ({ name: o.name, size: o.bytes.length })),
      note: advice(log, { ...run, nopdf: !by[`${run.job}.pdf`] }, engine),
    };
    return { answer, gz: by[`${run.job}.synctex.gz`] ?? null };
  }

  const stop = () => drop(new Error('the build was stopped'));
  /** A PDF's first page as an image URL, for the image dialog. */
  async function firstPage(tex: TexSetup, bytes: Uint8Array) {
    const lib = await pdfLib(tex), task = lib.getDocument({ data: bytes.slice(), isEvalSupported: false });
    const blob = await draw(await (await task.promise).getPage(1));
    task.destroy();
    return URL.createObjectURL(blob);
  }
  /** Whether the engine runs already: a build then skips its download and start. */
  const ready = () => warm;
  /** chaos tests: the worker dies under the build (an error event, as a crash gives). */
  const kill = () => { const w = worker; w?.terminate(); w?.dispatchEvent(new ErrorEvent('error', { message: 'the TeX worker crashed' })); return !!w; };
  return { build, shipped, stop, open, firstPage, parseLog, advice, hostName, ready, kill };
})();
self.satexTex = satexTex;
