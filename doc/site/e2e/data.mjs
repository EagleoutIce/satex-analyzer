// The generated data a scenario's verdict rests on (`data` in scenarios/: `kind` or `kind:what`), read from a site as
// its pages read it. A check says what is missing, else nothing. A new kind of data is one more entry here.
import { gunzipSync } from 'node:zlib';

const DATA = {
  async symbols(get) {
    const [, at] = /"symbols": ?"([^"]+)"/.exec(await get('play/index.html')) ?? [];
    if (!at) return 'play/index.html names no symbol table';
    const { rows = [], categories = [] } = JSON.parse(await get(at));
    if (!rows.length || !categories.length) return `${categories.length} symbol categories and ${rows.length} symbols in ${at}: the Comprehensive Symbol List was not read`;
  },
  async manuals(get, pkg) {
    const listed = (await get('play/index.html')).match(/[\w.-]+\.satex-docs(?=")/g) ?? [];
    if (!listed.length || pkg && !listed.includes(`${pkg}.satex-docs`)) return `${listed.length} manual files (.satex-docs) listed in play/index.html${pkg ? `, none of ${pkg}` : ''}`;
  },
  async database(get) {
    const at = JSON.parse(await get('db/now.json')).data;
    const index = JSON.parse(await get(`db/data/${JSON.parse(await get(`db/${at}`)).one['index.json']}.bin`));
    if (!index.packages?.length) return `0 packages in the database (db/${at})`;
  },
};

/** What is missing of `wanted` data in the site at `root` (a URL ending in `/`), as texts; none where all is there. */
export async function missing(wanted, root, headers = {}) {
  const get = async (path) => {
    // (a query of its own: no cache answers for the file as it was before a deployment)
    const r = await fetch(new URL(`${path}?at=${Date.now()}`, root), { headers, signal: AbortSignal.timeout(300000) });
    if (!r.ok) throw new Error(`${path}: HTTP ${r.status}`);
    const b = Buffer.from(await r.arrayBuffer());
    return String(b[0] === 0x1f && b[1] === 0x8b ? gunzipSync(b) : b);
  };
  const said = await Promise.all(wanted.map(async (w) => {
    const [kind, what] = w.split(':');
    if (!DATA[kind]) throw new Error(`no kind of data: ${kind}`);
    try { return await DATA[kind](get, what); } catch (e) { return `${kind} cannot be read: ${e.message}`; }
  }));
  return said.filter(Boolean);
}
