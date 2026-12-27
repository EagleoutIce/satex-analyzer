// style.css keeps every hex value in its colour block, and the colours text is set in are readable in both themes.
import { test } from './harness.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../style.css', import.meta.url), 'utf8');
const [block, rest] = css.split('/* end of colours */');
// Art, not meaning: the sky of the theme switch.
const art = /#theme\b|^\s*background: radial-gradient\(\.4rem/;

test('style.css has no hex colour outside its colour block', () => {
  assert.ok(rest, 'the block lost its end mark');
  const found = rest.split('\n').filter((l) => !art.test(l) && /#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b/.test(l));
  assert.deepEqual(found, []);
});

const vars = Object.fromEntries([...block.matchAll(/(--[\w-]+):\s*(light-dark\([^()]*\)|var\([^()]*\)|#[0-9a-fA-F]+)/g)].map((m) => [m[1], m[2]]));
const value = (name, dark) => {
  const v = vars[name];
  assert.ok(v, name);
  if (v.startsWith('var(')) return value(v.slice(4, -1), dark);
  return v.startsWith('light-dark') ? v.slice(11, -1).split(',')[dark ? 1 : 0].trim() : v;
};
const luminance = (hex) => {
  const h = hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join('') : hex.slice(1);
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255).map((c) => (c <= .04045 ? c / 12.92 : ((c + .055) / 1.055) ** 2.4));
  return .2126 * r + .7152 * g + .0722 * b;
};
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + .05) / (lo + .05);
};

test('text colours reach 4.5:1 in light and dark', () => {
  const text = ['fg', 'muted', 'accent', 'error', 'warning', 'info', 'success', 'imprecise', 'c6', 'syn-key', 'syn-str', 'syn-num', 'syn-alias'];
  const pairs = text.flatMap((t) => ['bg', 'panel', 'sunk'].map((g) => [t, g]));
  pairs.push(['accent-fg', 'accent'], ['fg', 'tl-found']);
  // labels on the white page and its filled controls
  for (const c of ['pg-error', 'pg-warning', 'pg-info', 'pg-success', 'pg-neutral', 'pg-handle', 'pg-cut']) pairs.push(['on-fill', c], [c, 'paper']);
  for (const c of ['envs', 'figures', 'geometry', 'bad', 'under', 'math', 'macros', 'tags']) pairs.push(['ly-chip-ink', `ly-${c}`]);
  const low = [];
  for (const dark of [false, true]) {
    for (const [a, b] of pairs) {
      const r = contrast(value(`--${a}`, dark), value(`--${b}`, dark));
      if (r < 4.5) low.push(`${dark ? 'dark' : 'light'} --${a} on --${b}: ${r.toFixed(2)}`);
    }
  }
  assert.deepEqual(low, []);
});

test('the kinds of the Database keep 4.5:1 on their own tint', () => {
  const kinds = [...css.matchAll(/\.tl-k-\w+ \{ --k: var\((--[\w-]+)\)/g)].map((m) => m[1]), share = Number(/\.tl-tag\.tl-q \{[^}]*background: color-mix\(in srgb, var\(--k\) (\d+)%, var\(--panel\)/.exec(css)[1]) / 100;
  assert.ok(kinds.length >= 9, String(kinds));
  const rgb = (h) => (h.length === 4 ? [...h.slice(1)].map((c) => c + c) : h.slice(1).match(/../g)).map((c) => parseInt(c, 16));
  const low = [];
  for (const dark of [false, true]) for (const k of [...kinds, '--muted']) {
    const [ink, panel] = [value(k, dark), value('--panel', dark)], tint = `#${rgb(ink).map((c, i) => Math.round(c * share + rgb(panel)[i] * (1 - share)).toString(16).padStart(2, '0')).join('')}`;
    if (contrast(ink, tint) < 4.5) low.push(`${dark ? 'dark' : 'light'} ${k}: ${contrast(ink, tint).toFixed(2)}`);
  }
  assert.deepEqual(low, []);
});
