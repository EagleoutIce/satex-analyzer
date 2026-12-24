// What a view may fetch through the extension host (doc/site/bib.ts): the reference services it names,
// over https, and Zotero on this machine. No `vscode` import: unit tests load it.

const HOSTS = new Set(['api.crossref.org', 'data.crossref.org', 'data.datacite.org', 'dblp.org', 'doi.org',
    'api.github.com', 'raw.githubusercontent.com', 'en.wikipedia.org']);
const MAX_BYTES = 4 << 20;
const MAX_REDIRECTS = 5;

export function allowed(url: string): boolean {
    let u: URL;
    try { u = new URL(url); } catch { return false; }
    return (u.protocol === 'https:' && !u.port && HOSTS.has(u.hostname)) || (u.protocol === 'http:' && u.hostname === '127.0.0.1' && u.port === '23119');
}

export interface Fetched { status: number; type: string; text: string }

/** `url` if the view may ask it, each redirect checked the same way, its body at most `MAX_BYTES`. */
export async function fetchAllowed(url: string, accept?: string, get: typeof fetch = fetch): Promise<Fetched> {
    for (let hop = 0; hop <= MAX_REDIRECTS; hop++) {
        if (!allowed(url)) { throw new Error(`not fetched: ${url} is not a reference service`); }
        const r = await get(url, { headers: accept ? { Accept: accept } : {}, redirect: 'manual', signal: AbortSignal.timeout(30_000) });
        const to = r.status >= 300 && r.status < 400 && r.headers.get('location');
        if (to) { url = new URL(to, url).href; continue; }
        const chunks: Uint8Array[] = [];
        let size = 0;
        for await (const chunk of (r.body ?? []) as AsyncIterable<Uint8Array>) {
            if ((size += chunk.length) > MAX_BYTES) { throw new Error('not fetched: the answer is too large'); }
            chunks.push(chunk);
        }
        return { status: r.status, type: r.headers.get('content-type') ?? '', text: Buffer.concat(chunks).toString('utf8') };
    }
    throw new Error('not fetched: too many redirects');
}
