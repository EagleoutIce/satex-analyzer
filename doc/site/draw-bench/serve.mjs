// A built site served with the recogniser's source transpiled afresh, and its draw page opened in Chromium.
import { execFileSync } from 'node:child_process';
import { readFile, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { chromium as findChrome } from '../profile.mjs';
import { baseFonts, SANS } from './drawings.mjs';
import { install } from './page.mjs';

const TYPES = {
  html: 'text/html; charset=utf-8',
  js: 'text/javascript',
  json: 'application/json',
  css: 'text/css',
  otf: 'font/otf',
  ttf: 'font/ttf',
  svg: 'image/svg+xml',
  gz: 'application/gzip',
};

/** Serves the site at `site` with `draw` as its recogniser; `edit` changes the transpiled script first. */
export async function serve({ site, draw, edit = (script) => script }) {
  const fonts = baseFonts();
  const flags = ['--loader=ts', '--format=iife', '--log-level=error'];
  const script = edit(
    execFileSync(process.env.ESBUILD ?? 'esbuild', flags, { input: readFileSync(draw) }).toString(),
  );
  const server = createServer((request, response) => {
    let path = decodeURIComponent(new URL(request.url, 'http://x').pathname);
    if (path.endsWith('/')) path += 'index.html';
    response.setHeader('content-type', TYPES[path.split('.').pop()] ?? 'application/octet-stream');
    if (/\/draw-[0-9a-f]+\.js$/.test(path)) return response.end(script);
    const font = fonts.find((f) => path === `/base-font/${f.file}`);
    readFile(font?.path ?? join(site, path), (error, data) => {
      if (error) response.statusCode = 404;
      response.end(data);
    });
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const url = `http://127.0.0.1:${server.address().port}`;
  const modules = process.env.PW ?? join(process.env.HOME, '.local/share/pw/node_modules');
  const { chromium } = await import(join(modules, 'playwright-core/index.mjs'));
  const browser = await chromium.launch({ executablePath: findChrome() });

  const drawPage = readFileSync(join(site, 'draw/index.html'), 'utf8');
  const sans = fonts.find((f) => f.file === SANS);
  const table = {
    base: '../',
    symbols: drawPage.match(/symbols: '([^']+)'/)[1],
    sans: { url: `${url}/base-font/${SANS}`, ranges: sans.ranges },
  };
  /** The standalone draw page, ready; with `workers` matchers rather than the four of a desktop, and the
   * function `before` run ahead of its scripts. */
  async function open(workers, before) {
    const context = await browser.newContext({ viewport: { width: 1231, height: 700 } });
    const page = await context.newPage();
    page.on('pageerror', (e) => console.error(`page: ${e.message}`));
    if (workers) {
      await page.addInitScript(
        (n) => Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => n + 1 }),
        workers,
      );
    }
    if (before) await page.addInitScript(before);
    await page.goto(`${url}/draw/`);
    await page.waitForFunction(() => document.getElementById('draw-list').dataset.full !== undefined);
    await page.evaluate(install, table);
    return page;
  }

  /** Adds to each symbol the centre lines of its glyph in every base font that sets it. */
  async function trace(page, list) {
    for (const symbol of list) {
      const code = symbol.ch.codePointAt(0);
      for (const font of fonts.filter((f) => f.sets(code))) {
        const found = await page.evaluate(([ch, family, at]) => window.bench.strokes(ch, family, at), [
          symbol.ch,
          `base-${font.file}`,
          `${url}/base-font/${font.file}`,
        ]);
        if (found) symbol.forms.push({ id: `font:${font.file}`, ...found });
      }
    }
    return list;
  }

  return { url, open, trace, table, close: () => browser.close().then(() => server.close()) };
}
