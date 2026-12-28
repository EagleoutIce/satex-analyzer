// The test drawings: which symbols, their plain forms (by hand, and the centre lines of glyphs in fonts the page does
// not match against), split by plain form into `tune` and `held`, each perturbed by seed.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { SYMBOLS } from '../e2e/fixtures/draw-everyday.mjs';
import { FORMS } from './forms.mjs';
import { perturb, rng } from './hand.mjs';

/** The font without serifs among them, by which look-alikes are judged. */
export const SANS = 'FiraMath-Regular.otf';
/** Math fonts of TeX Live the page does not set its symbols in (that is Latin Modern). */
const FONTS = [
  'STIXTwoMath-Regular.otf',
  'Asana-Math.otf',
  'LibertinusMath-Regular.otf',
  SANS,
  'texgyrepagella-math.otf',
  'Garamond-Math.otf',
];
const MATH_CLASSES = new Set(['alpha', 'bin', 'rel', 'op', 'ord', 'open', 'close', 'fence', 'math']);
export const OWNER = JSON.parse(readFileSync(new URL('owner-alpha.json', import.meta.url), 'utf8'));

export const hash = (text) => {
  let h = 2166136261;
  for (const c of text) h = Math.imul(h ^ c.codePointAt(0), 16777619) >>> 0;
  return h;
};

/** The installed base fonts with the code points each sets. */
export const baseFonts = () =>
  FONTS.map((file) => {
    const path = execFileSync('kpsewhich', [file]).toString().trim();
    const ranges = execFileSync('fc-query', ['--format=%{charset}', path]).toString().split(' ')
      .map((r) => r.split('-').map((x) => parseInt(x, 16)));
    return { file, path, ranges, sets: (code) => ranges.some(([low, high = low]) => code >= low && code <= high) };
  });

/** Unicode's blocks Arrows, Supplemental Arrows-A and Supplemental Arrows-B, which have no property of their own. */
const ARROW = /^[\u{2190}-\u{21ff}\u{27f0}-\u{27ff}\u{2900}-\u{297f}]$/u;
/** A character of an ASCII keyboard with ink. */
const TYPED = /^[!-~]$/;
export const category = (ch, cls) => {
  // the math alphabets' letters are Greek only in their plain form
  if (/^\p{Script=Greek}$/u.test(ch.normalize('NFKC'))) return 'greek';
  if (/^[0-9]$/.test(ch)) return 'digit';
  if (/^[A-Za-z]$/.test(ch)) return 'letter';
  if (ARROW.test(ch)) return 'arrow';
  if (['open', 'close', 'fence'].includes(cls) || '()[]{}|'.includes(ch)) return 'delimiter';
  if (cls === 'rel') return 'relation';
  if (cls === 'bin' || cls === 'op') return 'operator';
  return TYPED.test(ch) ? 'typed' : 'other';
};

/** The kernel's symbols a hand may draw, by character: `{ch, cls, forms}`, `forms` the hand-written ones. */
export function symbols(rows) {
  const kernel = rows.filter(([, , , , , pkg, bitmap]) => pkg === 'kernel' && bitmap == null);
  const named = new Map();
  for (const [code, name, cls] of [...kernel, ...rows.filter((r) => r[6] == null)]) {
    if (!named.has(name)) named.set(name, { code, cls });
  }
  const out = new Map();
  const add = (code, cls) => {
    const ch = String.fromCodePoint(code);
    if (!out.has(ch)) out.set(ch, { ch, cls, forms: [] });
    return out.get(ch);
  };
  for (const [code, name, cls] of kernel) {
    const typed = cls === 'text' && name.length === 1;
    if (MATH_CLASSES.has(cls) || typed) add(code, cls);
  }
  const hand = (commands, id, strokes) => {
    const found = commands.map((c) => named.get(c) ?? named.get(`\\${c}`)).find(Boolean);
    if (found) add(found.code, found.cls).forms.push({ id, strokes });
  };
  FORMS.forEach((f, k) => hand(f.commands, `hand:${f.name}:${k}`, f.strokes));
  SYMBOLS.forEach(([name, commands, strokes]) => hand(commands, `everyday:${name}`, strokes));
  return [...out.values()];
}

/** Each symbol's plain forms, dealt in turn to `tune` and `held`, in an order fixed by their names alone. */
export const split = (symbol, forms) => {
  const ordered = forms.slice().sort((a, b) => hash(symbol.ch + a.id) - hash(symbol.ch + b.id));
  return { tune: ordered.filter((_, k) => k % 2 === 0), held: ordered.filter((_, k) => k % 2 === 1) };
};

/** `variants` drawings of each symbol in each of `sets`, and `owner` of the owner's alpha; another `seed`, other drawings. */
export function drawings(all, { sets, variants, owner, seed = '' }) {
  const out = [];
  for (const set of sets.filter((s) => s !== 'owner')) {
    for (const symbol of all) {
      const forms = split(symbol, symbol.forms)[set];
      for (let k = 0; forms.length && k < variants; k++) {
        const form = forms[k % forms.length];
        const random = rng(hash(`${seed}${set}/${symbol.ch}/${k}`));
        const drawn = perturb(form.strokes, random, { dot: form.dot });
        out.push({ set, ch: symbol.ch, cls: symbol.cls, form: form.id, k, ...drawn });
      }
    }
  }
  if (sets.includes('owner')) {
    for (let k = 0; k <= owner; k++) {
      // the first is the stroke exactly as drawn
      const drawn = k ? perturb([OWNER], rng(hash(`${seed}owner/${k}`))) : { strokes: [OWNER], did: [] };
      out.push({ set: k ? 'owner' : 'owner-exact', ch: '𝛼', cls: 'alpha', form: 'owner', k, ...drawn });
    }
  }
  return out;
}
