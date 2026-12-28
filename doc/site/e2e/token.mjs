import { readFileSync } from 'node:fs';

export function cookie(url) {
  let value = '';
  try { value = readFileSync(new URL('../../../target/playground-token/token', import.meta.url), 'utf8').trim(); } catch { }
  return { name: 'satex-playground', value, url };
}
