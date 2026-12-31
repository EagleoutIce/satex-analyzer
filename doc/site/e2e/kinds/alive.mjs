// Does the site work at all: the analyzer answers in the playground (the runner waited for its start) and every page of
// the site loads with content. A red one here deploys nothing (scripts/ci-gate.py).
import { sleep } from '../lib.mjs';

const PAGES = ['', 'draw/', 'search/', 'db/', 'bench/', 'changelog.html'];

export async function alive(p, sc) {
  const res = { name: sc.name, fails: [], perf: [], info: {} }, root = new URL('../', await p.eval('location.href'));
  if (!await p.until(`document.querySelectorAll('#lsp-diagnostics li').length > 0`, 120000)) res.fails.push('play/: the analyzer showed no finding');
  for (const page of PAGES) {
    await p.s('Page.navigate', { url: new URL(page, root).href });
    const shown = `location.pathname === ${JSON.stringify(new URL(page, root).pathname)} && document.readyState === 'complete' && (document.querySelector('main, body')?.innerText.trim().length ?? 0) > 0`;
    // (asked again where the navigation dropped the question)
    let ok = false;
    for (const end = Date.now() + 60000; !ok && Date.now() < end;) ok = await p.until(shown, 1000).catch(() => sleep(50));
    if (!ok) res.fails.push(`${page || 'index.html'}: the page does not load`);
  }
  return res;
}
