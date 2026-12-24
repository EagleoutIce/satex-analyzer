import { strict as assert } from 'node:assert';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { allowed, fetchAllowed } from '../netfetch';

/** A stand-in for `fetch`: each URL's answer, and what was asked. */
function server(answers: Record<string, () => Response>) {
    const asked: string[] = [];
    const get = (async (url: string) => { asked.push(url); return (answers[url] ?? (() => new Response('', { status: 404 })))(); }) as unknown as typeof fetch;
    return { asked, get };
}

test('a view fetches the reference services and no other host', () => {
    for (const url of ['https://doi.org/10.1/x', 'https://dblp.org/search/publ/api?q=a', 'http://127.0.0.1:23119/api/users/0/items']) {
        assert.ok(allowed(url), url);
    }
    for (const url of ['http://doi.org/x', 'https://evil.example/', 'http://127.0.0.1:8765/reset', 'file:///etc/passwd',
        'https://doi.org.evil.example/', 'https://doi.org@evil.example/', 'http://169.254.169.254/', 'nonsense']) {
        assert.ok(!allowed(url), url);
    }
});

test('a redirect is checked like the first address', async () => {
    const s = server({
        'https://doi.org/a': () => new Response('', { status: 302, headers: { location: 'https://api.crossref.org/a' } }),
        'https://api.crossref.org/a': () => new Response('@article{a}', { headers: { 'content-type': 'application/x-bibtex' } }),
        'https://doi.org/b': () => new Response('', { status: 302, headers: { location: 'http://192.168.0.1/' } }),
    });
    assert.deepEqual(await fetchAllowed('https://doi.org/a', undefined, s.get), { status: 200, type: 'application/x-bibtex', text: '@article{a}' });
    await assert.rejects(fetchAllowed('https://doi.org/b', undefined, s.get), /not a reference service/);
    assert.ok(!s.asked.includes('http://192.168.0.1/'));
});

test('an answer past the size limit is dropped', async () => {
    const s = server({ 'https://doi.org/big': () => new Response(new Uint8Array(5 << 20)) });
    await assert.rejects(fetchAllowed('https://doi.org/big', undefined, s.get), /too large/);
});

test('no program or limit is a setting a workspace can set, and scripts need the nonce', () => {
    const properties = JSON.parse(readFileSync('package.json', 'utf8')).contributes.configuration.properties;
    for (const key of ['satex.path', 'satex.server.maxCores', 'satex.server.niceness', 'satex.server.cgroup', 'satex.server.maxMemory']) {
        assert.equal(properties[key].scope, 'machine', key);
    }
    assert.match(readFileSync('src/web.ts', 'utf8'), /script-src 'nonce-\$\{nonce\}';/);
});
