export {};
interface Mod {
  FS: Rec; HEAPU8: Uint8Array; callMain(args: string[]): number; kpse_remote_register(name: string, format: number, bytes: Uint8Array): void;
  kpse_remote_clear(): void; _flush_streams?(): void; PATH: Rec; ENV: Rec;
}
interface Dumped { key: string; reads: [string, string | null][]; fmt: string | null; log: string }
interface Instance { m: Mod; out: { lines: string[] }; keep: Cache | null | undefined; header: Uint8Array; core: Set<string>; asked?: string; last?: { main: string; inputs: string[] }; dumped?: Dumped }
interface Command { command: string; status: number; ms: number; tried?: boolean }
const TEXMF = '/texlive/texmf-dist', PROJECT = '/home/web_user/project_dir';
const FMT = `${TEXMF}/texmf-var/web2c/pdftex/pdflatex.fmt`;
const DUMPS = '/home/web_user/formats';
/** The engine's memory up to here holds its static state: restored between runs. BusyTeX's own value. */
const HEADER = 2 ** 26;
const OWN = /\.(aux|toc|lof|lot|out|bbl|blg|idx|ind|ilg|nav|snm|vrb|bcf|xdv|gls|glo|glsdefs|acn|acr|ist|nlo|nls|fls|run\.xml|tdo|thm|loa|lol|synctex(\.gz)?)$/;
const PASSES = 4;
const KEEP = 'satex-tex-files';
/** The address the engine asks and the keeping's keys: never fetched, ask() answers. */
const ANSWERED = 'https://tex.invalid/';
const post = (m: Rec, transfer: Transferable[] = []) => self.postMessage(m, transfer);
const bytesOf = async (r: Response) => new Uint8Array(await r.arrayBuffer());

const gunzip = (data: Uint8Array) => bytesOf(new Response(new Blob([data as BlobPart]).stream().pipeThrough(new DecompressionStream('gzip'))));

let got = new Map<string, { bytes: Uint8Array; host: string }>(), failed = new Set<string>(), dead = new Set<string>(), stems = new Set<string>();
let sources: string[] = [], timeout = 0;
// Kept between visits, because each known miss would cost a round trip per source and build again.
let absent = new Set<string>(), missed = new Set<string>();
const ABSENT = `${ANSWERED}absent/`, ABSENT_MS = 7 * 24 * 3600e3;
let lacking = new Set<string>();
/** Lookups for the document's own files stay here: nothing to find, and their names are the document's. Nor are TeX Live's gaps asked for. */
const askable = (name: string) => !OWN.test(name) && (!stems.has(name.replace(/\.[^.]*$/, '')) || wanted.has(name)) && !lacking.has(name);
/** What the build is known to read: asked for though it is named like the document (`context.mkii` beside `context.tex`). */
let wanted = new Set<string>();
const hostOf = (pattern: string) => new URL(pattern.split('{')[0]).host;
// A 404 goes on to the next source. A host that fails is left out for the rest of the build.
function ask(format: string, name: string): [number, ArrayBuffer | null] {
  if (!askable(name) || lacking.has(`${name}.${EXT[format]}`)) return [404, null];
  const key = `${format}/${encodeURIComponent(name)}`;
  if (absent.has(key)) return [404, null];
  let clean = true;
  for (const pattern of sources) {
    const host = hostOf(pattern);
    if (dead.has(host)) { clean = false; continue; }
    post({ fetching: `${name} from ${host}` });
    try {
      const x = new Native();
      const file = pattern.includes('{format}') || name.includes('.') || !EXT[format] ? name : `${name}.${EXT[format]}`;
      x.open('GET', pattern.replace('{format}', format).replace('{name}', encodeURIComponent(file)), false);
      x.timeout = timeout;
      x.responseType = 'arraybuffer';
      x.send();
      if (x.status === 200 && x.response?.byteLength) {
        got.set(`${format}/${encodeURIComponent(name)}`, { bytes: new Uint8Array(x.response!.slice(0)), host });
        held.add(`${format}/${name}`);
        return [200, x.response];
      }
      if (x.status === 404) continue;
    } catch {}
    dead.add(host);
    clean = false;
  }
  // nothing asked (downloads off) proves nothing absent: only a 404 from every source is remembered
  if (!clean) failed.add(name); else if (sources.length) missed.add(key);
  // not a 404 after a failure: the engine remembers a 404 as absent
  return [clean ? 404 : 503, null];
}
const FORMATS: Record<string, number> = { tfm: 3, bib: 6, bst: 7, map: 11, tex: 26, pfb: 32, vf: 33, ist: 35, enc: 44 };
const formatOf = (name: string) => FORMATS[name.split('.').pop()!] ?? 26;
/** The extension of a format: pdfTeX asks for a virtual font without its `.vf`, `\input hyphen` without its `.tex`. */
const EXT: Record<string, string> = Object.fromEntries(Object.entries(FORMATS).map(([e, n]) => [n, e]));
const held = new Set<string>();
function hold(m: Mod, format: number, name: string, bytes: Uint8Array, host?: string) {
  m.kpse_remote_register(name, format, bytes);
  held.add(`${format}/${name}`);
  if (host) got.set(`${format}/${encodeURIComponent(name)}`, { bytes, host });
}
const PARALLEL = 16;
const MAP = 'texmf-var/fonts/map/pdftex/updmap/pdftex.map';
let map: Map<string, string[]> | undefined;
async function prefetch({ m, core }: Instance, names: string[]) {
  const fonts = names.filter((n) => n.endsWith('.tfm')).map((n) => n.slice(0, -4));
  if (fonts.length) {
    map ??= new Map((m.FS.readFile(`${TEXMF}/${MAP}`, { encoding: 'utf8' }) as string).split('\n')
      .map((l) => [l.split(/\s/, 1)[0]!, [...l.matchAll(/<+\[?([\w.-]+\.(?:pfb|enc))/g)].map((x) => x[1]!)] as [string, string[]]));
    names = [...names, ...fonts.flatMap((f) => [`${f}.vf`, ...map!.get(f) ?? []])];
  }
  const todo = [...new Set(names)].filter((n) => askable(n) && !core.has(n) && !held.has(`${formatOf(n)}/${n}`) && !absent.has(`${formatOf(n)}/${encodeURIComponent(n)}`));
  if (!todo.length) return;
  let done = 0, bytes = 0;
  const say = () => post({ phase: `fetching ${todo.length} TeX files at once: ${done} of ${todo.length}, ${(bytes / 1048576).toFixed(1)} MiB` });
  say();
  const one = async (name: string) => {
    const format = formatOf(name), key = `${format}/${encodeURIComponent(name)}`;
    for (const pattern of sources) {
      const host = hostOf(pattern);
      if (dead.has(host)) return;
      try {
        const r = await fetch(pattern.replace('{format}', String(format)).replace('{name}', encodeURIComponent(name)), { signal: AbortSignal.timeout(timeout) });
        if (r.ok) {
          const data = await bytesOf(r);
          if (!data.length) return;
          hold(m, format, name, data, host);
          const ext = EXT[format];
          if (name.endsWith(`.${ext}`)) hold(m, format, name.slice(0, -ext!.length - 1), data, host);
          bytes += data.length;
          return;
        }
        if (r.status !== 404) return;
      } catch { return; }
    }
    missed.add(key); absent.add(key);
  };
  const queue = [...todo];
  await Promise.all(Array.from({ length: PARALLEL }, async () => { for (let n; (n = queue.shift());) { await one(n); done++; say(); } }));
}
const Native = self.XMLHttpRequest as unknown as new () => { open(m: string, url: string, async: boolean): void; timeout: number; responseType: string; send(): void; status: number; response: ArrayBuffer | null };
// the engine's one kind of request (kpse_remote.js): its address says which file, ask() says where from
// @ts-expect-error: only what the engine uses
self.XMLHttpRequest = class {
  status = 0; response: ArrayBuffer | null = null; timeout = 0; responseType = ''; url = '';
  open(_: string, url: string) { this.url = url; }
  send() {
    const [format, name] = this.url.split('/').slice(-2) as [string, string];
    [this.status, this.response] = ask(format, decodeURIComponent(name));
  }
};

async function start(tex: Rec): Promise<Instance> {
  importScripts(tex.engine);
  const total = tex.wasmSize + tex.coreSize, seen: Record<string, number> = {};
  const part = async (url: string) => {
    const r = await fetch(url), chunks: Uint8Array[] = [];
    if (!r.ok) throw new Error(`${url}: ${r.status}`);
    for (const reader = r.body!.getReader(); ;) {
      const { done, value } = await reader.read();
      if (done) return new Uint8Array(await new Blob(chunks as BlobPart[]).arrayBuffer());
      chunks.push(value);
      seen[url] = (seen[url] ?? 0) + value.length;
      post({ progress: { label: 'the TeX engine', loaded: seen[tex.wasm]! + (seen[tex.core] ?? 0) || 0, size: total } });
    }
  };
  const [wasmBytes, coreBytes] = await Promise.all([part(tex.wasm), part(tex.core)]);
  post({ phase: 'compiling the TeX engine' });
  const wasm = await WebAssembly.compile(wasmBytes);
  post({ phase: `unpacking ${tex.files.length} files of the TeX tree` });
  const core = coreBytes[0] === 0x1f && coreBytes[1] === 0x8b ? await gunzip(coreBytes) : coreBytes;
  const out = { lines: [] as string[] };
  const Module: Rec = {
    thisProgram: '/bin/busytex', noInitialRun: true,
    preRun: [() => {
      Object.assign(Module.ENV, { TEXMFDIST: TEXMF, TEXMFVAR: `${TEXMF}/texmf-var`, TEXMFCACHE: `${TEXMF}/texmf-var`, TEXMFCNF: `${TEXMF}/web2c`, TEXLIVE_REMOTE_ENDPOINT: ANSWERED, max_print_line: '10000' });
      Module.FS.mkdir(PROJECT);
    }],
    instantiateWasm(imports: WebAssembly.Imports, done: (i: WebAssembly.Instance, m: WebAssembly.Module) => void) {
      WebAssembly.instantiate(wasm, imports).then((instance) => done(instance, wasm));
      return {};
    },
    print: (t: string) => out.lines.push(t),
    printErr: (t: string) => out.lines.push(t),
  };
  const m: Mod = await self.busytex(Module);
  m.FS.mkdirTree('/bin');
  m.FS.writeFile('/bin/busytex', '');
  let at = 0;
  for (const [path, size] of tex.files) {
    m.FS.mkdirTree(path.slice(0, path.lastIndexOf('/')));
    m.FS.writeFile(path, core.subarray(at, at += size), { canOwn: true });
  }
  const keep = await globalThis.caches?.open(KEEP).catch(() => null);
  for (const request of await keep?.keys() ?? []) {
    const [format, name] = request.url.split('/').slice(-2) as [string, string];
    if (request.url.startsWith(ABSENT)) {
      const r = await keep!.match(request);
      if (r?.headers.get('x-sources') === encodeURIComponent(sources.join('\n')) && Date.now() - +(r.headers.get('x-at') ?? 0) < ABSENT_MS) absent.add(`${format}/${name}`);
      else keep!.delete(request).catch(() => {});
      continue;
    }
    hold(m, +format, decodeURIComponent(name), await bytesOf((await keep!.match(request))!));
  }
  const words = new Uint32Array(m.HEAPU8.buffer, 0, HEADER / 4);
  let end = words.length;
  while (end && !words[end - 1]) end--;
  return { m, out, keep, header: m.HEAPU8.slice(0, 4 * end), core: new Set(tex.files.map(([p]: [string]) => p.slice(p.lastIndexOf('/') + 1))) };
}

function run({ m, out, header }: Instance, args: string[], commands: Command[]) {
  const open = new Set(m.FS.streams.filter(Boolean).map((s: Rec) => s.fd)), began = performance.now();
  out.lines.length = 0;
  let status: number;
  try { status = m.callMain([...args]); } catch (e) { status = (e as Rec)?.status ?? 1; if ((e as Rec)?.name !== 'ExitStatus') out.lines.push(String(e)); }
  try { m._flush_streams?.(); } catch {}
  for (const s of m.FS.streams) if (s && !open.has(s.fd)) m.FS.close(s);
  m.HEAPU8.fill(0);
  m.HEAPU8.set(header);
  commands.push({ command: args.join(' '), status, ms: Math.round(performance.now() - began) });
  return status;
}

async function build(instance: Instance, files: Record<string, Uint8Array | string>, main: string, want: string[], engine?: string) {
  let last = performance.now();
  const { m } = instance, { FS, PATH } = m;
  const asked = sources.join('\n');
  if (asked !== instance.asked || dead.size) m.kpse_remote_clear();
  if (instance.asked !== undefined && asked !== instance.asked) absent.clear();
  instance.asked = asked;
  missed = new Set();
  const ours = new Set(Object.keys(files).map((n) => n.split('/').pop()!));
  want = want.filter((n) => !ours.has(n) && !/[<>]/.test(n));
  wanted = new Set(want);
  got = new Map(); failed = new Set(); dead = new Set();
  stems = new Set(Object.keys(files).map((n) => n.split('/').pop()!.replace(/\.[^.]*$/, '')));
  if (sources.length) await prefetch(instance, ['mylatexformat.ltx', ...want]);
  // As latexmk would, keep the directory only for a rebuild of the same main file.
  const seeded = instance.last?.main === main;
  if (seeded) {
    for (const name of instance.last!.inputs) if (!(name in files)) try { FS.unlink(PATH.join(PROJECT, name)); } catch {}
  } else {
    if (FS.analyzePath(PROJECT).object?.mount?.mountpoint === PROJECT) FS.unmount(PROJECT);
    FS.mount(FS.filesystems.MEMFS, {}, PROJECT);
  }
  instance.last = undefined;
  for (const [name, data] of Object.entries(files)) {
    const path = PATH.join(PROJECT, name);
    FS.mkdirTree(PATH.dirname(path));
    FS.writeFile(path, data);
  }
  const dir = PATH.join(PROJECT, PATH.dirname(main)), file = PATH.basename(main), job = file.replace(/\.tex$/, '');
  FS.chdir(dir);
  const read = (name: string, binary = false) => FS.analyzePath(PATH.join(dir, name)).exists ? FS.readFile(PATH.join(dir, name), { encoding: binary ? 'binary' : 'utf8' }) : binary ? null : '';
  for (const n of [`${job}.pdf`, `${job}.synctex.gz`, `${job}.log`]) if (FS.analyzePath(PATH.join(dir, n)).exists) FS.unlink(PATH.join(dir, n));
  const own = (at = dir): string[] => (FS.readdir(at) as string[]).filter((n) => n !== '.' && n !== '..').sort().flatMap((n) => {
    const full = PATH.join(at, n);
    if (FS.isDir(FS.stat(full).mode)) return own(full);
    return OWN.test(n) && !/\.(blg|ilg|synctex(\.gz)?)$/.test(n) ? [`${full}\n${FS.readFile(full, { encoding: 'utf8' })}`] : [];
  });
  const commands: Command[] = [];
  let status = 0;
  const context = engine === 'context' ? initFormat(instance, dir, commands, 'ConTeXt', 'cont-en', ['cont-en.mkii']) : null;
  const plain = engine === 'plain' ? initFormat(instance, dir, commands, 'plain TeX', 'plain', ['\\input plain \\dump']) : null;
  const fmt = context || plain ? null : preamble(instance, files, main, dir, file, job, commands);
  const tex = (draft: boolean) => status = run(instance, context || plain
    ? ['pdftex', '-synctex=1', '--no-shell-escape', '-interaction=nonstopmode', '-file-line-error', `-jobname=${job}`, '--fmt', (context ?? plain)!, `${context ? '\\setupoutput[pdftex]' : '\\pdfoutput=1 '}\\input ${file} `]
    : ['pdflatex', ...draft ? ['-draftmode'] : ['-synctex=1'], '--no-shell-escape', '-interaction=nonstopmode', '-file-line-error', '--fmt', fmt?.fmt ?? FMT, file], commands);
  const passes = context || plain ? 1 : PASSES;
  let was = seeded ? own().join('\0') : null, biblatex = false;
  for (let pass = 1; pass <= passes; pass++) {
    post({ phase: context ? 'ConTeXt MkII on pdfTeX' : plain ? 'plain TeX on pdfTeX' : `pdfTeX, pass ${pass}${pass === 1 && !seeded ? ' (writes the .aux, no PDF)' : ''}` });
    last = performance.now();
    tex(pass === 1 && !seeded);
    if (pass === 1) {
      if (/\\bibdata\{/.test(read(`${job}.aux`))) { post({ phase: 'BibTeX' }); run(instance, ['bibtex8', '--8bit', `${job}.aux`], commands); }
      biblatex = !!read(`${job}.bcf`);
      if (read(`${job}.idx`).trim()) { post({ phase: 'makeindex' }); run(instance, ['makeindex', `${job}.idx`], commands); }
    }
    const now = own().join('\0'), log = read(`${job}.log`);
    if (now === was && !/Rerun to get|Label\(s\) may have changed/.test(log)) break;
    was = now;
  }
  if (fmt) FS.writeFile(PATH.join(dir, `${job}.log`), fmt.log + read(`${job}.log`));
  // Only a clean run seeds the next one: an error may leave a broken `.aux`.
  if (!status && read(`${job}.pdf`, true)) instance.last = { main, inputs: Object.keys(files) };
  const outputs: { name: string; bytes: Uint8Array }[] = [], inputs = new Set(Object.keys(files).map((n) => PATH.join(PROJECT, n)));
  const walk = (at: string) => {
    for (const name of FS.readdir(at)) {
      if (name === '.' || name === '..') continue;
      const full = PATH.join(at, name);
      if (FS.isDir(FS.stat(full).mode)) walk(full);
      else if (!inputs.has(full)) outputs.push({ name: full.slice(dir.length + 1), bytes: FS.readFile(full) });
    }
  };
  walk(dir);
  if (instance.keep) for (const [key, { bytes }] of got) instance.keep.put(ANSWERED + key, new Response(bytes as BodyInit)).catch(() => {});
  const said = { 'x-sources': encodeURIComponent(sources.join('\n')), 'x-at': String(Date.now()) };
  if (instance.keep) for (const key of missed) { absent.add(key); instance.keep.put(ABSENT + key, new Response('', { headers: said })).catch(() => {}); }
  const from: Record<string, number> = {};
  for (const { host } of got.values()) from[host] = (from[host] ?? 0) + 1;
  return { job, last, outputs, commands, biblatex, from, asked: [...new Set(sources.map(hostOf))], dead: [...dead], failed: [...failed] };
}

function initFormat(instance: Instance, dir: string, commands: Command[], label: string, name: string, input: string[]) {
  const { FS, PATH } = instance.m, fmt = PATH.join(DUMPS, `${name}.fmt`);
  if (!FS.analyzePath(fmt).exists) {
    FS.mkdirTree(DUMPS);
    post({ phase: `building the ${label} format (pdfTeX -ini), once` });
    run(instance, ['pdftex', '-ini', '-etex', '-interaction=nonstopmode', `-output-directory=${DUMPS}`, `-jobname=${name}`, ...input], commands);
    FS.chdir(dir);
  }
  return fmt;
}

// Returns null if the dump fails or reports an error, so that the runs read the preamble themselves and report it.
function preamble(instance: Instance, files: Record<string, Uint8Array | string>, main: string, dir: string, file: string, job: string, commands: Command[]) {
  const { FS, PATH } = instance.m;
  const source = typeof files[main] === 'string' ? files[main] : new TextDecoder().decode(files[main]), at = source.indexOf('\\begin{document}');
  if (at < 0 || source.startsWith('%&')) return null;
  const content = (path: string): string | null => FS.analyzePath(path).exists ? new TextDecoder('latin1').decode(FS.readFile(path)) : null;
  const key = [main, source.slice(0, at), ...Object.keys(files).sort()].join('\0'), was = instance.dumped;
  if (was?.key !== key || was.reads.some(([path, text]) => content(path) !== text)) {
    FS.mkdirTree(DUMPS);
    const log = PATH.join(DUMPS, `${job}.log`), fls = PATH.join(DUMPS, `${job}.fls`), fmt = PATH.join(DUMPS, `${job}.fmt`);
    for (const f of [log, fls, fmt]) if (FS.analyzePath(f).exists) FS.unlink(f);
    post({ phase: 'building the format of the preamble (pdfTeX -ini)' });
    const status = run(instance, ['pdftex', '-ini', '-recorder', '--no-shell-escape', '-interaction=nonstopmode', '-file-line-error', `-output-directory=${DUMPS}`, `-jobname=${job}`, `&${FMT.replace(/\.fmt$/, '')}`, 'mylatexformat.ltx', file], commands);
    const said = FS.analyzePath(log).exists ? FS.readFile(log, { encoding: 'utf8' }) as string : '';
    const recorded = FS.analyzePath(fls).exists ? (FS.readFile(fls, { encoding: 'utf8' }) as string).split('\n').filter((l) => l.startsWith('INPUT ')).map((l) => l.slice(6)) : Object.keys(files).map((n) => PATH.join(PROJECT, n));
    const own = PATH.join(dir, file), read = new Set(recorded.map((n) => n.startsWith('/') ? PATH.normalize(n) : PATH.join(dir, n)));
    const reads = [...read].filter((n) => n.startsWith(`${PROJECT}/`) && n !== own).map((n): [string, string | null] => [n, content(n)]);
    const usable = !status && FS.analyzePath(fmt).exists && !/^(! |\S+:\d+: )/m.test(said);
    if (!usable) commands.at(-1)!.tried = true;
    instance.dumped = { key, reads, fmt: usable ? fmt : null, log: said };
    FS.chdir(dir);
  }
  return instance.dumped!.fmt ? instance.dumped as Dumped & { fmt: string } : null;
}

let booting: Promise<Instance> | null = null;
self.onmessage = async ({ data: { req, tex, files, main, from, want = [], engine, boot } }) => {
  if (boot) { sources = from; timeout = boot.timeoutMs; booting ??= start(boot); booting.catch(() => {}); return; }
  try {
    const asked = performance.now();
    sources = from;
    timeout = tex.timeoutMs;
    lacking = new Set(tex.absent ?? []);
    const instance = await (booting ??= start(tex));
    const { last, ...answer } = await build(instance, files, main, want, engine);
    post({ ...answer, ahead: Math.round(last - asked), heap: instance.m.HEAPU8.length, req }, answer.outputs.map((o) => o.bytes.buffer));
  } catch (e) {
    post({ type: 'error', req, message: String((e as Error)?.message ?? e) });
  }
};
