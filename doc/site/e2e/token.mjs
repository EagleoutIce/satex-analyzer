import { existsSync, readFileSync } from 'node:fs';

/** The run asked for the browser's own TeX: no token goes to the server. */
export const browserTeX = process.env.E2E_TEX === 'browser';

// Without its token the server does not compile, and the page takes the browser's TeX.
export function cookie(url) {
  let value = '';
  const file = new URL('../../../target/playground-token/token', import.meta.url);
  if (!browserTeX) {
    if (existsSync(file)) value = readFileSync(file, 'utf8').trim();
    if (!value) throw new Error(`no token in ${file.pathname}. E2E_TEX=browser takes the browser's TeX.`);
  }
  return { name: 'satex-playground', value, url };
}
