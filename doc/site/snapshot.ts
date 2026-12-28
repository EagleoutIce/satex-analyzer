export {};
declare global {
  interface SnapKey { key: string; value: string | null }
  interface SnapArg { open: string; inner: unknown; text: string; keys?: SnapKey[]; bare?: string[] }
  interface SnapNode {
    kind: string; name: string; star: boolean; args: SnapArg[]; range: unknown; text: string; at?: unknown; line?: boolean; drop?: boolean;
    package?: { name: string; options: string } | null; body?: string; [field: string]: unknown;
  }
  interface SnapCtx {
    print(payload: unknown): Promise<{ edits?: unknown; notes?: string[]; error?: string; texts?: string[] } | undefined>;
    apply(edits: unknown, kept?: unknown): void;
  }
  interface Window {
    satexMade: {
      stamp<T>(answer: T, texts: Map<string, string>): T; of(part: unknown): Map<string, string> | undefined;
      fits(edits: unknown, target: string, now: string | undefined): boolean; unmoved(part: unknown, target: string, now: string | undefined): boolean;
    };
    satexSnapshot: {
      list(node: SnapNode): SnapKey[] | null; get(node: SnapNode, key: string): string | null | undefined;
      set<N extends { args: SnapArg[] }>(node: N, key: string, value?: string | null): N;
      setKeys<N extends { args: SnapArg[] }>(node: N, drop: string[], keys: [string, string | null][]): N;
      text(node: SnapNode, open: string, i?: number): string | undefined;
      keys(open: string, kv?: [string, string | null][]): SnapArg;
      arg(open: string, t: string): SnapArg;
      call(name: string, args: SnapArg[], at: unknown, package_?: { name: string; options: string } | null): SnapNode;
      drop<N extends object>(node: N): N & { drop: true }; same(a: unknown, b: unknown): boolean;
      span(range: unknown, text: string, body: string): SnapNode;
      fill(form: { nodes: SnapNode[]; fills: [string, number, number | null, string | null][] }, vals: Record<string, string>): SnapNode[];
      write(ctx: SnapCtx, nodes: SnapNode[], say: (m: string) => void, kept?: unknown): Promise<void>;
    };
  }
}
(() => {
  const list = (node: { args: SnapArg[] }) => node.args.find((a) => a.keys)?.keys ?? null;
  const get = (node: SnapNode, key: string) => list(node)?.find((k) => k.key === key)?.value;
  function set<N extends { args: SnapArg[] }>(node: N, key: string, value: string | null = null): N {
    const keys = list(node)!, k = keys.find((x) => x.key === key);
    if (k) k.value = value; else keys.push({ key, value });
    return node;
  }
  function setKeys<N extends { args: SnapArg[] }>(node: N, drop: string[], keys: [string, string | null][]): N {
    const keep = new Set(keys.map(([k]) => k)), l = list(node)!;
    l.splice(0, l.length, ...l.filter((k) => !drop.includes(k.key) || keep.has(k.key)));
    for (const [k, v] of keys) set(node, k, v === '' ? null : v);
    return node;
  }
  const text = (node: SnapNode, open: string, i = 0) => node.args.filter((a) => a.open === open)[i]?.text;
  const keys = (open: string, kv: [string, string | null][] = []): SnapArg => ({ open, inner: null, keys: kv.map(([key, value]) => ({ key, value: value === '' ? null : value })), text: '' });
  const arg = (open: string, t: string): SnapArg => ({ open, inner: null, text: t });
  const call = (name: string, args: SnapArg[], at: unknown, package_: { name: string; options: string } | null = null): SnapNode => ({ kind: 'call', name, star: false, args, range: null, text: '', at, line: true, drop: false, package: package_ });
  const drop = <N extends object>(node: N) => ({ ...node, drop: true as const });
  const span = (range: unknown, text: string, body: string): SnapNode => ({ kind: 'text', name: '', star: false, args: [], range, text, body } as SnapNode);
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  function fill({ nodes, fills }: { nodes: SnapNode[]; fills: [string, number, number | null, string | null][] }, vals: Record<string, string>): SnapNode[] {
    const out = structuredClone(nodes);
    for (const [f, n, a, k] of fills) {
      const v = vals[f] ?? '', node = out[n];
      if (a == null) node.body = v;
      else if (k == null) node.args[a].text = v;
      else if (v.trim()) set({ args: [node.args[a]] }, k, v);
      else node.args[a].keys = node.args[a].keys!.filter((x) => x.key !== k);
    }
    // a new call whose fields were all left empty is not written: `\\title{}` would say there is a title
    const filled = new Set(fills.map(([, n]) => n));
    return out.filter((n, i) => !filled.has(i) || n.range || n.body || n.args.some((x) => x.keys ? x.keys.length : x.text?.trim()));
  }
  const open = (t: string) => { let d = 0; for (const [c] of t.replace(/\\[^]|%[^\n]*/g, '').matchAll(/[{}]/g)) if ((d += c === '{' ? 1 : -1) < 0) return true; return d !== 0; };
  const unbalanced = (nodes: SnapNode[]) => nodes.filter((n) => !n.drop && !open(n.text ?? ''))
    .flatMap((n) => [...(n.args ?? []).flatMap((a) => a.keys ? a.keys.map((k) => k.value == null ? k.key : `${k.key}=${k.value}`) : [a.text ?? '']), n.body ?? '']).find(open);
  const write = async (ctx: SnapCtx, nodes: SnapNode[], say: (m: string) => void, kept?: unknown) => {
    const bad = unbalanced(nodes);
    if (bad != null) return say(`not written: the braces { } do not match in ${bad.length > 60 ? `${bad.slice(0, 58)}…` : bad}`);
    return print(ctx, nodes, say, kept);
  };
  const print = (ctx: SnapCtx, nodes: SnapNode[], say: (m: string) => void, kept?: unknown) => ctx.print(nodes).catch((e: Error): { edits?: unknown; notes?: string[] } => ({ notes: [String(e?.message ?? e)] }))
    .then((r) => {
      const wrote = !!(r?.edits as unknown[] | undefined)?.length, notes = (r?.notes ?? []).join('; ');
      if (wrote) ctx.apply(r!.edits, kept);
      if (notes || !wrote) say(notes || 'no changes');
    });
  self.satexMark = (text: string, query: string) => {
    const e = (t: string) => t.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`), ws = query.trim().split(/\s+/).filter(Boolean).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    return ws.length ? text.split(new RegExp(`(${ws.join('|')})`, 'i')).map((t, i) => i % 2 ? `<mark>${e(t)}</mark>` : e(t)).join('') : e(text);
  };
  // A server answer's positions are of the texts the server had when asked. Every part of the answer is stamped with
  // them; the first stamp stays (a kept answer is handed out again).
  const made = new WeakMap<object, Map<string, string>>();
  function stamp<T>(answer: T, texts: Map<string, string>): T {
    if (answer && typeof answer === 'object' && !made.has(answer)) {
      made.set(answer, texts);
      for (const part of Object.values(answer)) stamp(part, texts);
    }
    return answer;
  }
  const of = (part: unknown) => part && typeof part === 'object' ? made.get(part) : undefined;
  function fits(edits: unknown, target: string, now: string | undefined) {
    const then = of(edits)?.get(target);
    if (then === undefined || now === undefined) return true;
    let end = 0;
    for (const { range: { end: p } } of edits as { range: { end: { line: number; character: number } } }[]) {
      let at = 0;
      for (let l = 0; l < p.line && at < then.length; l++) at = then.indexOf('\n', at) + 1 || then.length;
      end = Math.max(end, Math.min(at + p.character, then.length));
    }
    const eol = then.indexOf('\n', end);
    return eol < 0 ? then === now : now.startsWith(then.slice(0, eol + 1));
  }
  const unmoved = (part: unknown, target: string, now: string | undefined) => (of(part)?.get(target) ?? now) === now;
  self.satexMade = { stamp, of, fits, unmoved };
  self.satexSnapshot = { list, get, set, setKeys, text, keys, arg, call, drop, span, same, fill, write };
})();
