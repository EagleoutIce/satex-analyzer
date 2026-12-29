interface Entry { bundle: string; label: string; size: number; id: string; files: [string, number][]; unlisted?: boolean }
interface Store {
  load(space: string): Promise<[string, Uint8Array][]>; put(space: string, entries: [string, Uint8Array][]): Promise<unknown>; remove(space: string, paths: string[]): Promise<unknown>;
  bundle?(name: string): Promise<Uint8Array | null>; keepBundle?(name: string, data: Uint8Array): Promise<unknown>; unbundle?(name: string): Promise<unknown>;
  pruneBundles?(keep: Set<string>): Promise<unknown>;
}
interface Mod {
  FS: Rec; ENV: Rec; callMain(args: string[]): number; booted: Map<string, string>; stringToNewUTF8(s: string): number; UTF8ToString(p: number): string;
  _satex_lsp(p: number): number; _free(p: number): void;
  memory: WebAssembly.Memory;
}
interface RunResult { lines: [string, string][]; status: number | string; ms: number }
interface Engine {
  init(base?: string, manifest?: Rec, given?: Rec): Promise<Rec>; run(args: string[], edits?: Record<string, any>, cwd?: string): Promise<RunResult>;
  lsp(message: Rec, cancelled?: () => boolean, waits?: () => boolean): Promise<Rec[]>; reset(args?: string[], cwd?: string): unknown;
  bundle(base: string, entry: Entry, given?: Uint8Array | null, fetching?: Promise<Uint8Array>): Promise<unknown>;
  bundles(base: string, entries: Entry[], given?: (Uint8Array | undefined)[]): Promise<unknown>;
  heap(): number;
  project(dir: string, given: Record<string, any>, replace?: boolean, removed?: string[], refused?: Record<string, string>): unknown;
  read(path: string): Promise<{ path: string; data: Uint8Array | null }> | { path: string; data: Uint8Array | null };
  caches(): { path: string; size: number }[]; uncache(paths: string[]): Promise<unknown>;
}
/** The page's mailbox (a SharedArrayBuffer: sent and taken counts, a length, then the bytes): a cheap request
 * written while a run keeps this thread, read at the run's pauses (crates/editor/src/lsp/wasm.rs `mail`). */
let mailBuf: SharedArrayBuffer | null = null;
/** Appends `line` to the page's answer box (a SharedArrayBuffer: the bytes ever written and ever read, then a ring of
 * lines, site.ts `satexAnswers`). False when it lacks the room. */
function answerInto(box: SharedArrayBuffer, line: string): boolean {
  const counts = new Int32Array(box, 0, 2), ring = new Uint8Array(box, 8), bytes = new TextEncoder().encode(`${line}\n`);
  const from = Atomics.load(counts, 0), waiting = (from - Atomics.load(counts, 1)) | 0;
  if (bytes.length > ring.length - waiting) return false;
  bytes.forEach((byte, i) => { ring[((from + i) >>> 0) % ring.length] = byte; });
  Atomics.add(counts, 0, bytes.length);
  return true;
}
/** Where a mailed request's answer goes: into the page's answer box, else to the page as a `mail` message. */
let mailReply: (json: string) => void = () => {};
const mailWaits = () => { const h = mailBuf && new Int32Array(mailBuf, 0, 4); return !!h && Atomics.load(h, 0) !== Atomics.load(h, 1); };
function mailTake(): string | null {
  if (!mailWaits()) return null;
  const h = new Int32Array(mailBuf!, 0, 4), n = Atomics.load(h, 2), bytes = new Uint8Array(n);
  bytes.set(new Uint8Array(mailBuf!, 16, n));
  Atomics.store(h, 1, Atomics.load(h, 0));
  return new TextDecoder().decode(bytes);
}
let chaosArmed = '';
function chaosAbort(lines: [string, string][]) {
  const oom = chaosArmed === 'oom';
  chaosArmed = '';
  lines.push(['err', oom ? 'memory allocation of 2147483648 bytes failed' : "panicked at crates/core/src/analysis/budget.rs: attempt to add with overflow"]);
  return new WebAssembly.RuntimeError(oom ? 'Aborted(OOM)' : 'unreachable');
}
function chaos(how: string) {
  if (how === 'exit') self.close();
  else if (how === 'hang') for (;;);
  else if (how === 'uncaught') setTimeout(() => { throw new Error('chaos: an uncaught error'); });
  else chaosArmed = how;
}
function SatexEngine(createSatex: (o: Rec) => Promise<Mod>, progress: (label: string, loaded: number, total: number) => void = () => {}, store: Store | null = null, status: (s: any) => void = () => {}, note: (m: any) => void = () => {}): Engine {
  const STALL_MS = 30000, RETRIES = 4, BACKOFF_MS = 1000, PARALLEL = 4;
  const files = new Map<string, Uint8Array>();
  // Kept across boots, so that a new instance's stamps do not see an unchanged file as new.
  const times = new Map<string, number>();
  // Strictly increasing, so two versions of one path never share a stamp.
  let clock = 0;
  const now = () => (clock = Math.max(clock + 1, Date.now()));
  let wasm: WebAssembly.Module | null = null;
  let space = '';
  const kept = new Map<string, Uint8Array>();
  let saving: Promise<unknown> = Promise.resolve();
  const cached = (path: string) => path.startsWith('/cache/') && !path.endsWith('.lock');
  async function keep() {
    if (!store) return;
    const fresh = [...files].filter(([path, data]) => cached(path) && kept.get(path) !== data);
    for (const [path, data] of fresh) kept.set(path, data);
    // in the background: a reply never waits on IndexedDB
    if (fresh.length) saving = saving.then(() => store!.put(space, fresh)).catch(() => {});
  }

  // `total` comes from the manifest: with compression the transfer length is not the body's.
  async function fetched(url: string, label: string, total: number) {
    const stop = new AbortController();
    let stall: ReturnType<typeof setTimeout> | 0 = 0;
    const watch = () => { clearTimeout(stall || undefined); stall = setTimeout(() => stop.abort(new Error(`${label}: no data for ${STALL_MS / 1000} s`)), STALL_MS); };
    watch();
    const response = await fetch(url, { signal: stop.signal }).catch((e: unknown) => globalThis.caches?.match(url).then((kept) => kept ?? Promise.reject(e)))
      .catch((e) => { clearTimeout(stall || undefined); throw e; });
    if (!response.ok) { clearTimeout(stall || undefined); throw new Error(`${url}: ${response.status}`); }
    if (!response.body) { clearTimeout(stall || undefined); return response; }
    const size = total || Number(response.headers.get('Content-Length')) || 0;
    let loaded = 0;
    progress(label, 0, size);
    const count = async (body: ReadableStreamDefaultReader<Uint8Array>) => {
      for (let part; !(part = await body.read()).done;) { watch(); loaded += part.value.byteLength; progress(label, loaded, size); }
    };
    count(response.clone().body!.getReader()).catch(() => {}).finally(() => clearTimeout(stall || undefined));
    return response;
  }

  async function bytes(url: string | Uint8Array, label = String(url), total = 0): Promise<Uint8Array> {
    if (url instanceof Uint8Array) return url;
    return new Uint8Array(await (await fetched(url, label, total)).arrayBuffer());
  }

  // Stored only after the check, so a half-written bundle is never kept.
  async function obtain(base: string, entry: Entry, given?: Uint8Array | null): Promise<Uint8Array> {
    if (given) return checked(entry, given);
    const kept = await store?.bundle?.(entry.bundle).catch(() => null);
    if (kept) {
      const blob = await checked(entry, kept).catch(() => null);
      if (blob) { progress(entry.label, blob.length, blob.length); return blob; }
      store!.unbundle?.(entry.bundle).catch(() => {});
    }
    for (let attempt = 1; ; attempt++) {
      try {
        const data = await slot(() => bytes(base + entry.bundle, entry.label, entry.size)), blob = await checked(entry, data);
        store?.keepBundle?.(entry.bundle, data).catch(() => {});
        return blob;
      } catch (e) {
        if (attempt >= RETRIES || /: 404$/.test((e as Error).message)) throw e;
        await new Promise((r) => setTimeout(r, BACKOFF_MS * 2 ** (attempt - 1)));
      }
    }
  }
  let open_ = 0;
  const queue: (() => void)[] = [];
  async function slot<T>(f: () => Promise<T>): Promise<T> {
    if (open_ >= PARALLEL) await new Promise<void>((r) => queue.push(r));
    open_++;
    try { return await f(); } finally { open_--; queue.shift()?.(); }
  }
  async function checked(entry: Entry, data: Uint8Array): Promise<Uint8Array> {
    const digest = entry.bundle.match(/-([0-9a-f]{12})\.[\w.]+$/)?.[1];
    if (digest && data[0] === 0x1f && data[1] === 0x8b && globalThis.crypto?.subtle) {
      const hash = [...new Uint8Array(await crypto.subtle.digest('SHA-256', data as BufferSource))].slice(0, 6).map((b) => b.toString(16).padStart(2, '0')).join('');
      if (hash !== digest) throw new Error(`${entry.label}: damaged download (digest ${hash}, not ${digest})`);
    }
    const blob = await gunzip(data), size = entry.files.reduce((n, [, z]) => n + z, 0);
    if (blob.length !== size) throw new Error(`${entry.label}: damaged download (${blob.length} of ${size} bytes)`);
    return blob;
  }

  async function gunzip(data: Uint8Array): Promise<Uint8Array> {
    if (data[0] !== 0x1f || data[1] !== 0x8b) return data;
    const stream = new Blob([data as BlobPart]).stream().pipeThrough(new DecompressionStream('gzip'));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }

  async function compile(url: string | Uint8Array, total: number): Promise<WebAssembly.Module> {
    if (url instanceof Uint8Array) return WebAssembly.compile(url as BufferSource);
    try {
      return await WebAssembly.compileStreaming(fetched(url as string, 'satex', total));
    } catch {
      return WebAssembly.compile((await bytes(url, 'satex', total)) as BufferSource);
    }
  }

  // Instances share the bytes to save memory, so a write must copy them first.
  const sharing = new WeakMap<Rec, Rec>();
  function share(FS: Rec, node: Rec) {
    if (!sharing.has(FS)) {
      const ops = node.stream_ops;
      sharing.set(FS, { ...ops, write(stream: Rec, ...a: unknown[]) {
        const n = stream.node;
        if (n.contents === n.own && !a[4]) n.contents = n.own.slice();
        return ops.write(stream, ...a);
      } });
    }
    node.own = node.contents;
    node.stream_ops = sharing.get(FS);
  }
  function place(FS: Rec, path: string, data: any, t?: number) {
    FS.mkdirTree(path.slice(0, path.lastIndexOf('/')) || '/');
    FS.writeFile(path, data, { canOwn: true });
    const node = FS.lookupPath(path).node;
    share(FS, node);
    // ctime too: satex's stamps read it (crates/core/src/caches/format.rs `stamp`)
    if (t) FS.doSetAttr(null, node, { atime: t, mtime: t, ctime: t });
  }
  function taken(FS: Rec, path: string): Uint8Array {
    const node = FS.lookupPath(path).node;
    if (node.contents.length !== node.usedBytes) node.contents = node.contents.slice(0, node.usedBytes);
    share(FS, node);
    return node.contents;
  }

  function walk(FS: Rec, dir: string, into: Map<string, Uint8Array>, booted = new Map<string, string>()) {
    for (const name of FS.readdir(dir)) {
      if (name === '.' || name === '..') continue;
      const path = `${dir}/${name}`, st = FS.stat(path);
      if (FS.isDir(st.mode)) walk(FS, path, into, booted);
      else if (cached(path) && booted.get(path) !== stamp(st)) { into.set(path, taken(FS, path)); times.set(path, (clock = Math.max(clock, +st.mtime))); booted.set(path, stamp(st)); }
    }
  }
  const stamp = (st: Rec) => `${+st.mtime}|${st.size}`;

  async function boot(lines: [string, string][], edits: Record<string, any> = {}, cwd = '/work', onStatus?: (json: string) => void, onNote?: (json: string) => void): Promise<Mod> {
    let memory: WebAssembly.Memory;
    const module = await createSatex({
      onStatus,
      onNote,
      cancelled: () => stale() ? 1 : waited() ? 2 : 0,
      mail: mailTake,
      onMail: (json: string) => mailReply(json),
      instantiateWasm(imports: WebAssembly.Imports, done: (i: WebAssembly.Instance, m: WebAssembly.Module) => void) {
        WebAssembly.instantiate(wasm!, imports).then((instance) => {
          memory = Object.values(instance.exports).find((x) => x instanceof WebAssembly.Memory)!;
          done(instance, wasm!);
        });
        return {};
      },
      print: (text: string) => lines.push(['out', text]),
      printErr: (text: string) => lines.push(['err', text]),
      preRun: [(m: Mod) => { m.ENV.SATEX_CACHE = '/cache'; m.ENV.HOME = '/home'; }],
      quit: (_status: number, toThrow: unknown) => { throw toThrow; },
    });
    for (const [path, data] of [...files, ...Object.entries(edits)] as [string, Uint8Array][]) {
      place(module.FS, path, data, path in edits ? now() : times.get(path));
    }
    module.FS.mkdirTree('/cache');
    module.FS.chdir(cwd);
    module.booted = new Map();
    module.memory = memory!;
    for (const path of files.keys()) if (cached(path)) module.booted.set(path, stamp(module.FS.stat(path)));
    return module;
  }

  async function run(args: string[], edits: Record<string, any> = {}, cwd = '/work'): Promise<RunResult> {
    const lines: [string, string][] = [];
    const started = performance.now();
    const module = await boot(lines, edits, cwd);
    let status: number | string;
    try {
      status = module.callMain(args);
    } catch (e) {
      if (e && (e as Rec).name === 'ExitStatus') status = (e as Rec).status;
      else { lines.push(['err', `satex stopped: ${e}`]); status = 'aborted'; }
    }
    walk(module.FS, '/cache', files, module.booted);
    await keep();
    return { lines, status, ms: Math.round(performance.now() - started) };
  }

  let server: Mod | null = null, serverArgs: string[] = [], serverCwd = '/work', serverLines: [string, string][] = [], logged = 0;
  let stale = () => false;
  let waited = () => false;
  function reset(args: string[] = [], cwd = '/work') { server = null; serverArgs = args; serverCwd = cwd; }
  async function lsp(message: Rec, cancelled: () => boolean = () => false, waits: () => boolean = () => false): Promise<Rec[]> {
    if (!server) {
      const onStatus = (json: string) => status(JSON.parse(json));
      serverLines = []; logged = 0;
      const onNote = (json: string) => note(JSON.parse(json));
      const fresh = await boot(serverLines, {}, serverCwd, onStatus, onNote);
      fresh.callMain([...serverArgs, 'lsp']); // returns with the runtime alive, see crates/editor/src/lsp/wasm.rs
      server = fresh;
    }
    const running = server, text = running.stringToNewUTF8(JSON.stringify(message));
    let out: Rec[];
    [stale, waited] = [cancelled, waits];
    try {
      if (chaosArmed) throw chaosAbort(serverLines);
      out = JSON.parse(running.UTF8ToString(running._satex_lsp(text)));
    } catch (e) {
      (e as Error).message += serverLines.filter((l) => l[0] === 'err').slice(-12).map((l) => `\n${l[1]}`).join('');
      server = null;
      throw e;
    } finally {
      stale = waited = () => false;
      try { running._free(text); } catch {}
    }
    if (serverLines.length > logged) note({ jsonrpc: '2.0', method: 'satex/log', params: serverLines.slice(logged).map(([, t]) => t) });
    if (serverLines.length > 64) serverLines.splice(0, serverLines.length - 8);
    logged = serverLines.length;
    if (message.method === 'satex/keep' || out.some((m) => m.method === 'textDocument/publishDiagnostics')) {
      walk(server!.FS, '/cache', files, server!.booted);
      await keep();
    }
    return out;
  }

  function unpack(entry: Entry, blob: Uint8Array) {
    progress('unpacking', 0, 0);
    let offset = 0;
    let t = 0;
    for (const c of entry.bundle) t = (t * 31 + c.charCodeAt(0)) % 1e9;
    for (const [path, size] of entry.files) {
      if (!(cached(path) && files.has(path))) {
        const data = blob.slice(offset, offset + size); // a view would keep the whole bundle for good
        files.set(path, data);
        // A stamp older than any `now()` gives.
        times.set(path, 1e11 + t);
        if (cached(path)) kept.set(path, data);
      }
      offset += size;
    }
    const paths = entry.files.map(([path]) => path);
    live(entry.unlisted ? [...paths, ...list(paths)] : paths);
  }
  /** satex finds in the bundle's tree what its `ls-R` names: a set the first download does not list adds its files.
   * Returns the database's path when it changed. */
  function list(paths: string[]): string[] {
    const root = '/texmf.bundle/', database = `${root}ls-R`, was = files.get(database);
    if (!was) return [];
    const more = paths.filter((p) => p.startsWith(root)).map((p) => `./${p.slice(root.length, p.lastIndexOf('/'))}:\n${p.slice(p.lastIndexOf('/') + 1)}\n\n`);
    files.set(database, new TextEncoder().encode(new TextDecoder().decode(was) + more.join('')));
    times.set(database, now());
    return [database];
  }
  const bundle = async (base: string, entry: Entry, given?: Uint8Array | null, fetching = obtain(base, entry, given)) => unpack(entry, await fetching);

  // Join the tree only when all are in: a message handled in between would analyze a package without its dependencies and can run out of stack or memory.
  async function bundles(base: string, entries: Entry[], given: (Uint8Array | undefined)[] = []) {
    const [, ...blobs] = await Promise.all([up, ...entries.map((entry, i) => obtain(base, entry, given[i]))]);
    for (const entry of entries) unpack(entry, blobs.shift() as Uint8Array);
  }

  // A running server sees the new files too, so a checkpoint that found one absent is not reused.
  function live(paths: string[]) {
    if (!server) return;
    for (const path of paths) {
      if (!files.has(path)) continue;
      try {
        place(server.FS, path, files.get(path)!, times.get(path));
        if (cached(path)) server.booted.set(path, stamp(server.FS.stat(path)));
      } catch {}
    }
  }

  function project(dir: string, given: Record<string, any>, replace = false, removed: string[] = []) {
    const live = (f: (fs: Rec) => void) => { if (server) try { f(server.FS); } catch {} };
    if (replace) for (const path of [...files.keys()]) if (path.startsWith(dir + '/')) files.delete(path);
    for (const name of removed) { files.delete(`${dir}/${name}`); live((fs) => fs.unlink(`${dir}/${name}`)); }
    for (const [name, data] of Object.entries(given)) {
      const path = `${dir}/${name}`;
      files.set(path, data);
      times.set(path, now());
      live((fs) => { fs.mkdirTree(path.slice(0, path.lastIndexOf('/'))); fs.writeFile(path, data); });
    }
  }

  function read(path: string) {
    const name = path.split('/').pop();
    const found = files.has(path) ? path : [...files.keys()].find((p) => p.endsWith(`/${name}`));
    return { path: found ?? path, data: found ? files.get(found)!.slice() : null };
  }

  const caches = () => [...files].filter(([path]) => cached(path)).map(([path, data]) => ({ path, size: data.length }));
  async function uncache(paths: string[]) {
    for (const path of paths) {
      files.delete(path);
      kept.delete(path);
      if (server) try { server.FS.unlink(path); } catch {}
    }
    saving = saving.then(() => store?.remove(space, paths)).catch(() => {});
  }

  let up: Promise<unknown> = Promise.resolve();
  const init = (base: string, manifest: Rec, given: Rec = {}) => (up = begin(base, manifest, given)) as Promise<Rec>;
  async function begin(base: string, manifest: Rec, given: Rec) {
    space = manifest.wasm;
    const loading = store?.load(space).catch(() => null);
    const kept_ = await Promise.race([loading, new Promise<'late'>((r) => setTimeout(() => r('late'), 3000))]);
    if (kept_ === 'late') status({ text: 'the browser cache is busy (another tab?): starting without it' });
    for (const [path, data] of (kept_ === 'late' ? null : kept_) ?? []) { files.set(path, data); kept.set(path, data); times.set(path, now()); }
    const entry = manifest.kernels[0];
    const fetching = obtain(base, entry, given.bundle);
    fetching.catch(() => {});
    store?.pruneBundles?.(new Set([...manifest.kernels, ...manifest.packages ?? []].map((e: Entry) => e.bundle))).catch(() => {});
    wasm = await compile(given.wasm ?? base + manifest.wasm, manifest.wasmSize);
    await bundle(base, entry, null, fetching);
    return {};
  }

  const heap = () => server?.memory.buffer.byteLength ?? 0;
  return { init, run, lsp, reset, bundle, bundles, project, read, caches, uncache, heap };
}

/**
 * The engine under `satex gui` (crates/cli/src/cli/gui/mod.rs): SatexEngine's calls, answered by the local server
 * on this machine's files, TeX installation and native language server. Nothing is downloaded.
 * @param {string} base the site's URL
 * @param {(status: any) => void} [status]
 * @param {(url: string) => any} [hold] keeps a connection open while this engine lives (an EventSource)
 * @param {(message: any) => void} [note] a notification of a run that ended while the message's others go on
 */
function LocalEngine(base: string, status: (s: any) => void = () => {}, hold: (url: string) => unknown = (url) => new EventSource(url), note: (m: any) => void = () => {}) {
  const session = Math.random().toString(36).slice(2);
  const url = (path: string, query: Record<string, string> = {}) => `${base}__satex/${path}?${new URLSearchParams(query)}`;
  async function call(path: string, init: RequestInit = {}, query: Record<string, string> = {}) {
    const r = await fetch(url(path, query), init);
    if (!r.ok) throw new Error(`${path}: ${r.status}`);
    return r;
  }
  const post = (path: string, body: unknown, query: Record<string, string> = {}) => call(path, { method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body) }, query);
  let dir = '', held: unknown = null;
  let turn: Promise<unknown> = Promise.resolve();
  return {
    async init() {
      const local = await (await call('local')).json();
      dir = local.dir;
      return { local };
    },
    async run(args: string[], edits: Record<string, any> = {}, cwd = dir) {
      for (const [path, text] of Object.entries(edits)) await call('file', { method: 'PUT', body: text }, { path }).catch(() => {});
      return (await post('run', { args, cwd })).json();
    },
    // A message waits here, not at the server, where each would hold one of the browser's six connections.
    async lsp(message: Rec, cancelled: () => boolean = () => false) {
      held ??= hold(url('session', { s: session }));
      const watch = setInterval(() => { if (cancelled()) { clearInterval(watch); post('lsp/cancel', '', { s: session }).catch(() => {}); } }, 50);
      const before = turn;
      let done = () => {};
      turn = new Promise<void>((ok) => { done = ok; });
      try {
        await before;
        const r = await post('lsp', message, { s: session });
        const reader = r.body!.pipeThrough(new TextDecoderStream()).getReader();
        for (let rest = ''; ;) {
          const { done: ended, value } = await reader.read();
          if (ended) break;
          const lines = (rest + value).split('\n');
          rest = lines.pop()!;
          for (const line of lines.filter(Boolean)) {
            const m = JSON.parse(line);
            if (Array.isArray(m)) return m;
            if (m.error) throw new Error(m.error);
            if (m.method === 'satex/status') status(m.params); else note(m);
          }
        }
        throw new Error('the language server stopped');
      } finally { clearInterval(watch); done(); }
    },
    reset: (args: string[] = [], cwd = dir) => post('lsp/reset', { args, cwd }, { s: session }),
    bundle: async () => {},
    bundles: async () => {},
    /** Saves edits to the project's files. A whole project (`replace`) is the folder as the page read it, so it is not
        written back. */
    async project(at: string, given: Record<string, any>, replace = false, removed: string[] = [], refused: Record<string, string> = {}) {
      for (const name of removed) await call('file', { method: 'DELETE' }, { path: `${at}/${name}` }).catch(() => {});
      const changed: Record<string, string> = {};
      if (!replace) for (const [name, data] of Object.entries(given)) {
        const r = await fetch(url('file', { path: `${at}/${name}` }), { method: 'PUT', body: data }).catch(() => null);
        if (r?.status === 409) changed[name] = await r.text();
        else if (!r?.ok) refused[name] = (r?.status === 422 && await r.text()) || (r ? `error ${r.status}` : 'satex gui does not answer');
      }
      return changed;
    },
    heap: () => 0,
    async read(path: string) {
      const r = await call('file', {}, { path }).catch(() => null);
      return { path, data: r ? new Uint8Array(await r.arrayBuffer()) : null };
    },
    caches: () => [],
    uncache: async () => {},
  };
}

// A read-only question that a newer text overtakes is answered null, so that it never delays that text's analysis.
const readOnly = (m: Rec) => m.id !== undefined && (/^textDocument\/(completion|hover|codeLens|documentColor|inlayHint|codeAction|documentSymbol|documentHighlight|documentLink|foldingRange|signatureHelp)$|^satex\/(typeset|written|caches)$/.test(m.method)
  || (m.method === 'workspace/executeCommand' && m.params?.command === 'satex/query'));

// Not a bare `module`: esbuild would then wrap the file as CommonJS.
const cjs: { exports: any } | undefined = (globalThis as Rec).module;
if (typeof cjs === 'object' && cjs.exports) {
  cjs.exports = SatexEngine;
  cjs.exports.LocalEngine = LocalEngine;
  cjs.exports.readOnly = readOnly;
  cjs.exports.answerInto = answerInto;
} else if (typeof importScripts === 'function') {
  let engine: Engine | null = null;
  const CAP = 150 * 2 ** 20;
  const idb = (): Store => {
    const opened = new Promise<IDBDatabase>((resolve, reject) => {
      const r = indexedDB.open('satex-playground', 3);
      r.onupgradeneeded = () => { for (const n of ['cache', 'used', 'bundles']) if (!r.result.objectStoreNames.contains(n)) r.result.createObjectStore(n); };
      r.onsuccess = () => { r.result.onversionchange = () => r.result.close(); resolve(r.result); };
      r.onblocked = () => reject(new Error('the cache store is held by another tab'));
      r.onerror = () => reject(r.error);
    });
    const tx = async <T,>(mode: IDBTransactionMode, f: (...s: IDBObjectStore[]) => T, names = ['cache', 'used']): Promise<T> => {
      const t = (await opened).transaction(names, mode), out = f(...names.map((n) => t.objectStore(n)));
      return new Promise<T>((resolve, reject) => { t.oncomplete = () => resolve(out); t.onerror = t.onabort = () => reject(t.error); });
    };
    const bundles = <T,>(mode: IDBTransactionMode, f: (b: IDBObjectStore) => T) => tx(mode, f as (...s: IDBObjectStore[]) => T, ['bundles']);
    return {
      async load(space: string) {
        const range = IDBKeyRange.bound([space], [space, []]);
        const [keys, values, used] = (await tx('readonly', (st, u) => [st!.getAllKeys(range), st!.getAll(range), u!.getAll(range)])) as [IDBRequest<IDBValidKey[]>, IDBRequest<any[]>, IDBRequest<any[]>];
        const found = keys.result.map((k, i): [string, Uint8Array, number] => [(k as IDBValidKey[])[1] as string, values.result[i], used.result[i] ?? 0]);
        let total = found.reduce((n, [, d]) => n + (d?.byteLength ?? 0), 0);
        const evict = [...found].sort((a, b) => a[2] - b[2]).filter(([, d]) => total > CAP && (total -= d?.byteLength ?? 0) >= 0).map(([p]) => p);
        tx('readwrite', (st, u) => {
          for (const store of [st!, u!]) {
            store.delete(IDBKeyRange.upperBound([space], true));
            store.delete(IDBKeyRange.lowerBound([space, []], true));
            for (const p of evict) store.delete([space, p]);
          }
        }).catch(() => {});
        return found.filter(([p]) => !evict.includes(p)).map(([p, d]) => [p, d]);
      },
      put: (space: string, entries: [string, Uint8Array][]) => tx('readwrite', (s, u) => { for (const [path, data] of entries) { s!.put(data, [space, path]); u!.put(Date.now(), [space, path]); } }),
      remove: (space: string, paths: string[]) => tx('readwrite', (s, u) => { for (const path of paths) { s!.delete([space, path]); u!.delete([space, path]); } }),
      bundle: async (name: string) => (await bundles('readonly', (b) => b.get(name))).result ?? null,
      keepBundle: (name: string, data: Uint8Array) => bundles('readwrite', (b) => b.put(data, name)),
      unbundle: (name: string) => bundles('readwrite', (b) => b.delete(name)),
      pruneBundles: async (keep: Set<string>) => {
        const names = (await bundles('readonly', (b) => b.getAllKeys())).result as string[];
        // the languages' sets are in a list of their own, which the manifest does not name one by one
        const old = names.filter((n) => !keep.has(n) && !n.startsWith('play/lang/'));
        if (old.length) await bundles('readwrite', (b) => { for (const n of old) b.delete(n); });
      },
    };
  };
  // One message at a time, else two `lsp` messages after a `reset` would each start a server.
  let serial = Promise.resolve(), begun = Promise.resolve();
  let cancelFlag: Int32Array | null = null;
  let local = false;
  let texts = 0, shown: unknown = null;
  let took = 0;
  const waits = () => !!cancelFlag && Atomics.load(cancelFlag, 1) > took;
  self.onmessage = ({ data }: { data: Rec }) => {
    const m = data.type === 'lsp' ? data.message : {};
    if (/^textDocument\/did(Open|Change)$/.test(m.method) || (m.method === 'satex/analyze' && m.params?.first !== shown)) texts++;
    if (m.method === 'satex/analyze') shown = m.params?.first ?? shown;
    data.texts = texts;
    if (data.type === 'init') serial = begun = handle(data);
    else if (data.type === 'bundles') handle(data);
    else if (data.type === 'bundle' || data.type === 'mail') begun.then(() => handle(data));
    else serial = serial.then(turn).then(() => handle(data));
  };
  const turn = () => new Promise<void>((done) => { const c = new MessageChannel(); c.port1.onmessage = () => done(); c.port2.postMessage(0); });
  // Count texts only: the shared cancel counter also moves for a widget's request, which must still be answered.
  const outdated = (data: Rec) => data.texts !== texts;
  const handle = async (data: Rec): Promise<void> => {
    const answer = (m: Rec, transfer: Transferable[] = []) => self.postMessage({ ...m, req: data.req }, { transfer });
    const download = /^bundles?$/.test(data.type);
    if (!download && !/^(mail|chaos)$/.test(data.type)) took++;
    try {
      if (data.type === 'init') {
        const given = data.given ?? {};
        cancelFlag = data.cancel ?? null;
        mailBuf = data.mail ?? null;
        const answers: SharedArrayBuffer | null = data.answers ?? null;
        mailReply = (json) => self.postMessage({ type: 'mail', out: answers && answerInto(answers, json) ? [] : [JSON.parse(json)] });
        local = !!data.manifest.local;
        if (local) {
          engine = LocalEngine(data.base, (s) => self.postMessage({ type: 'status', ...s }), undefined, (m) => self.postMessage({ type: 'note', out: [m] }));
          answer({ type: 'ready', ...(await engine!.init()) });
          return;
        }
        importScripts(given.js ? URL.createObjectURL(new Blob([given.js], { type: 'text/javascript' })) : data.base + data.manifest.js);
        let last = 0, phase = '';
        engine = SatexEngine(self.createSatex, (label, loaded, total) => {
          const now = performance.now();
          if (label === phase && now - last < 100 && loaded < total) return;
          [last, phase] = [now, label];
          self.postMessage({ type: 'progress', label, loaded, total });
        }, typeof indexedDB === 'object' ? idb() : null, (s) => self.postMessage({ type: 'status', ...s }), (m) => self.postMessage({ type: 'note', out: [m] }));
        answer({ type: 'ready', ...(await engine!.init(data.base, data.manifest, given)) });
      } else if (data.type === 'mail') {
        // Sent as a message of its own this ran the edited text as a whole, which no key could stop.
        if (!engine || !mailWaits()) return;
        if (!local) return void await engine.lsp({ jsonrpc: '2.0', method: 'satex/mail' });
        const sent = cancelFlag && Atomics.load(cancelFlag, 0);
        self.postMessage({ type: 'mail', out: await engine.lsp(JSON.parse(mailTake()!), () => sent !== null && Atomics.load(cancelFlag!, 0) > sent) });
      } else if (data.type === 'bundle') {
        await engine!.bundle(data.base, data.entry, data.given);
        answer({ type: 'bundle', id: data.entry.id });
      } else if (data.type === 'bundles') {
        await engine!.bundles(data.base, data.entries, data.given);
        answer({ type: 'bundle', ids: data.entries.map((e: Entry) => e.id) });
      } else if (data.type === 'project') {
        const refused: Record<string, string> = {};
        const changed = (await engine!.project(data.dir, data.files ?? {}, data.replace, data.removed, refused)) as Record<string, string> | undefined;
        if (Object.keys(refused).length) self.postMessage({ type: 'unsaved', files: refused });
        if (changed && Object.keys(changed).length) self.postMessage({ type: 'changed', files: changed });
        answer({ type: 'done' });
      } else if (data.type === 'read') {
        const file = await engine!.read(data.path);
        answer({ type: 'file', ...file }, file.data ? [file.data.buffer] : []);
      } else if (data.type === 'reset') {
        await engine!.reset(data.args, data.cwd);
        answer({ type: 'done' });
      } else if (data.type === 'run') {
        const encode = (t: string) => new TextEncoder().encode(t);
        const edits = Object.fromEntries(Object.entries(data.edits).map(([path, text]) => [path, encode(text as string)]));
        answer({ type: 'result', ...(await engine!.run(data.args, edits, data.cwd)) });
      } else if (data.type === 'chaos') {
        chaos(data.how);
      } else if (data.type === 'caches') {
        answer({ type: 'caches', entries: engine!.caches() });
      } else if (data.type === 'uncache') {
        await engine!.uncache(data.paths);
        answer({ type: 'caches', entries: engine!.caches() });
      } else if (data.type === 'lsp' && outdated(data) && readOnly(data.message)) {
        answer({ type: 'lsp', out: [{ jsonrpc: '2.0', id: data.message.id, result: null, dropped: true }] });
      } else if (data.type === 'lsp') {
        const flag = cancelFlag, sent = data.sent;
        const newer = () => !!flag && sent != null && Atomics.load(flag, 0) > sent;
        const out = await engine!.lsp(data.message, newer, waits);
        if (readOnly(data.message) && newer()) for (const m of out) if (m.id === data.message.id && m.result === null) m.dropped = true;
        answer({ type: 'lsp', out, heap: engine!.heap() });
      } else throw new Error(`no message is called ${data.type}`);
    } catch (e) {
      answer({ type: 'error', of: data.type, message: e instanceof Error ? `${e.message}\n${e.stack}` : String(e) });
    } finally { if (download) took++; }
  };
}
