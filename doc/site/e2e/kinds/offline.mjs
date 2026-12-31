import { ctx, rest } from '../engine.mjs';

const J = JSON.stringify;

export async function offline(p, sc) {
  const res = { name: sc.name, kind: 'offline', fails: [], perf: [], info: {} };
  const origin = await p.eval('location.origin');
  const outside = [];
  let on = true, at = '';
  ctx.cdp.on('Network.requestWillBeSent', ({ request }) => {
    if (on && !request.url.startsWith(origin) && !/^(data|blob|about|chrome|devtools):/.test(request.url)) outside.push(`${at}: ${request.url}`);
  });
  await p.block(['*/__satex/compile*']);
  await p.reload();
  if (!await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000)) { res.fails.push('the playground did not start again'); return res; }
  const [k, of] = sc.part ?? [1, 1];
  const names = sc.examples ?? (await p.eval(`[...document.querySelectorAll('[data-example]')].map((e) => e.dataset.example)`)).filter((_, i) => i % of === k - 1);
  if (!names.length) { res.fails.push('no example listed'); return res; }
  const d = p.drv, built = [];
  const ms = sc.ms ?? 120000;
  for (const name of names) {
    at = name;
    const t0 = Date.now(), step = (what) => { p.at = `${what} ${name}, example ${names.indexOf(name) + 1} of ${names.length}${built.length ? `, after ${built.map((b) => b.split(' (')[0]).join(', ')}` : ''}`; };
    step('analyzing');
    await p.eval(`document.querySelector('#play-exsect') && (document.querySelector('#play-exsect').open = true); document.querySelector('[data-example=${J(name)}]').click()`);
    const opened = await p.until(`(() => { const h = satexHealth(); return h.example === ${J(name)} && h.shown !== null && !satexStill(); })()`, ms);
    if (!opened) { res.fails.push(`${name}: its findings did not show (${(await d.run({ health: true }))?.status})`); continue; }
    const t1 = Date.now();
    step('building');
    await d.act({ press: { sel: '.side-tabs [data-panel=play-pdf]' } });
    await rest(p);
    await d.until('built', ms);
    await d.act({ mark: 'builds' });
    await d.act({ press: { sel: '#pdf-compile' } });
    await d.until('buildStarted', 30000);
    const none = { sel: '#pdf-status .x-err', starts: 'no PDF' }, ended = await d.until(['built', { any: ['newBuild', none] }], ms);
    const { status, built: pages } = await d.run({ buildState: true });
    if (!pages) res.fails.push(`${name}: ${ended ? 'its build gave no pages' : `its build did not end within ${ms / 1000} s`} (${status})`);
    const said = await p.eval(`document.querySelector('#play-pdf [data-view=commands]')?.textContent ?? ''`);
    const hosts = [...said.matchAll(/newly fetched from ([^.]+)\./g)].map((m) => m[1]).filter((h) => h !== 'this site');
    if (hosts.length) res.fails.push(`${name}: its build fetched files from ${hosts.join(', ')}`);
    built.push(`${name} ${Math.round((Date.now() - t0) / 1000)} s (analysis ${Math.round((t1 - t0) / 1000)} s): ${status}`);
  }
  on = false;
  const hosts = [...new Set(outside.map((u) => new URL(u.slice(u.indexOf(': ') + 2)).host))];
  if (outside.length) res.fails.push(`${outside.length} requests left the site for ${hosts.join(', ')}: ${[...new Set(outside.map((u) => u.replace(/ https?:\/\/[^/]*/, ' ')))].join(' · ')}`);
  res.info.built = built;
  res.shot = await p.shot(`${sc.name}.png`);
  return res;
}

export async function lostFiles(p, sc) {
  const res = { name: sc.name, kind: 'lostFiles', fails: [], perf: [], info: {} };
  const fail = (m) => res.fails.push(m), files = ['*.bin*', '*/bundles/*', '*.gz'];
  const settledOn = (file, ms) => p.until(`(() => { const h = satexHealth(); return h.file === ${J(file)} && !satexStill()
    && !h.listStale && h.list?.[0]?.endsWith(${J('/' + file)}); })()`, ms);
  const listed = () => p.eval(`({ of: satexHealth().list?.[0] ?? '', stale: satexHealth().listStale,
    rows: [...document.querySelectorAll('#lsp-diagnostics li')].map((e) => e.textContent.slice(0, 80)),
    note: document.getElementById('play-lost').textContent, status: document.getElementById('play-status').textContent })`);
  if (!await p.until(`document.querySelector('#play-status')?.dataset.done === 'ready'`, 120000)) {
    fail('the playground did not start');
    return res;
  }
  await p.eval(`(async () => {
    for (const k of await caches.keys()) await caches.delete(k);
    const db = await new Promise((ok) => { indexedDB.open('satex-playground').onsuccess = (e) => ok(e.target.result); });
    const store = db.transaction('bundles', 'readwrite');
    store.objectStore('bundles').clear();
    await new Promise((ok) => { store.oncomplete = ok; });
  })()`);
  await p.s('Network.setCacheDisabled', { cacheDisabled: true });
  await p.until(`!satexHealth().listStale && !satexHealth().running`, 120000);
  await p.block(files);
  await p.eval(`document.querySelector('[data-example=${J(sc.example)}]').click()`);
  await p.until(`/did not load/.test(document.getElementById('play-lost')?.textContent ?? '')`, sc.wait ?? 20000);
  const lost = res.info.lost = await listed();
  if (lost.rows.length && !lost.of.endsWith('/' + sc.example)) fail(`another file's findings stay: ${J(lost.of)}`);
  if (!/did not load/.test(lost.note)) fail(`nothing says the files are missing: ${J(lost)}`);
  await p.shot(`${sc.name}.png`);
  await p.unblock(files);
  if (!await p.eval(`!!document.querySelector('[data-retry-load]')`)) fail('no way offered to load them again');
  else {
    await p.click('[data-retry-load]');
    if (!await settledOn(sc.example, 60000)) fail(`loaded again, no findings of ${sc.example}: ${J(await listed())}`);
  }
  return res;
}
