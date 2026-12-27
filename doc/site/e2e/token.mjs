// The secret of this checkout's playground server (src/bin/satex-playground.rs `secret`): the browser holds it as a
// cookie, which the Compile button's requests need.
import { readFileSync } from 'node:fs';

export function cookie(url) {
  let value = '';
  try { value = readFileSync(new URL('../../../target/playground-token/token', import.meta.url), 'utf8').trim(); } catch { /* a server without one */ }
  return { name: 'satex-playground', value, url };
}
