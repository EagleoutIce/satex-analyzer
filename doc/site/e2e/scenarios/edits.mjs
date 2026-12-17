import { MARKUP, is } from './sources.mjs';

// The basic edits on the PDF page (user 2026-12-17: a double-clicked word typed over vanished and every later edit
// stuck): each way of selecting, then a key, a paste or a deletion; then one more key and a source edit at the same
// place, which must stick (no PDF edit replayed over them). Body text, a heading, a footnote, a bold word.
const span = (word, nth = 0) => (t) => { let a = -1; for (let i = 0; i <= nth; i++) a = t.indexOf(word, a + 1); return [a, a + word.length]; };
const S = { kind: 'select', source: MARKUP, example: 'hello.tex' };
// the user's sentence: a body paragraph with a footnote mark after a comma
const PROSE = '\\documentclass{article}\n\\begin{document}\n\\section{Introduction}\nMost data scientists are domain experts without training in software engineering or any formal program,\\footnote{A study says so.} and they write code daily.\n\nA second paragraph closes the page.\n\\end{document}\n';
const P = { kind: 'select', source: PROSE, example: 'hello.tex', type: true };
export default [
  { ...P, name: 'edit-type-dbl', how: 'dbl', from: is('domain'), to: is('domain'), span: span('domain'), keys: ['f', 'i', 'e', 'l', 'd'], gone: ['domain'],
    steps: 'a paragraph with a footnote mark, Type mode on; double-click "domain"; type field: the word becomes field (user 2026-12-17)' },
  { ...P, name: 'edit-type-dbl-mark', how: 'dbl', from: is('formal'), to: is('formal'), span: span('formal'), keys: ['b', 'a', 's', 'i', 'c'], gone: ['formal'],
    steps: 'Type mode on; double-click "formal" before the footnote-marked word; type basic' },
  { ...P, name: 'edit-type-drag', from: is('write'), to: is('code'), span: (t) => { const a = t.indexOf('write code'); return [a, a + 10]; }, keys: ['r', 'u', 'n'], gone: ['write'],
    steps: 'Type mode on; drag over "write code"; type run' },
  { ...P, name: 'edit-type-shift', how: 'shift', shift: 6, from: is('second'), to: is('second'), span: span('second'), keys: ['o', 'n', 'e'], gone: ['second'],
    steps: 'Type mode on; click before "second", Shift+→ six times; type one: the word becomes one' },
  { ...S, name: 'edit-dbl-type', how: 'dbl', from: is('second'), to: is('second'), span: span('second'), keys: ['Z', 'Y'], gone: ['second'],
    steps: 'a small doc; double-click "second" in the second paragraph; type ZY: the word becomes ZY; Q after it lands; a source edit there sticks' },
  { ...S, name: 'edit-dbl-heading', how: 'dbl', from: is('Heading'), to: is('Heading'), span: span('Heading'), keys: ['T'], gone: ['Heading'],
    steps: 'double-click "Heading" in the section title; type T: the title word becomes T' },
  { ...S, name: 'edit-dbl-footnote', how: 'dbl', from: is('footnote'), to: is('footnote'), span: span('footnote', 1), keys: ['n'], gone: [],
    steps: 'double-click "footnote" in the footnote text; type n: the footnote word becomes n' },
  { ...S, name: 'edit-dbl-bold', how: 'dbl', from: is('bold'), to: is('bold'), span: span('bold'), keys: ['B'], gone: [],
    steps: 'double-click "bold" inside \\textbf; type B: the word becomes B inside the bold' },
  { ...S, name: 'edit-dbl-backspace', how: 'dbl', from: is('plain'), to: is('plain'), span: span('plain'), keys: ['Backspace'], gone: [],
    steps: 'double-click "plain" in the second paragraph; Backspace: the word goes' },
  { ...S, name: 'edit-dbl-delete', how: 'dbl', from: is('follows'), to: is('follows'), span: span('follows'), keys: ['Delete'], gone: ['follows'],
    steps: 'double-click "follows"; Delete: the word goes' },
  { ...S, name: 'edit-dbl-paste', how: 'dbl', from: is('second'), to: is('second'), span: span('second'), paste: 'pasted', gone: ['second'],
    steps: 'double-click "second"; paste "pasted": the word becomes pasted' },
  { ...S, name: 'edit-triple-type', how: 'triple', from: is('More'), to: is('More'), span: (t) => { const a = t.indexOf('More plain'); return [a, t.indexOf('paragraph.', a) + 10]; }, keys: ['X'], gone: ['follows'],
    steps: 'triple-click the second paragraph; type X: the paragraph becomes X' },
  { ...S, name: 'edit-drag-type', from: is('plain'), to: is('text'), span: (t) => { const a = t.indexOf('plain text'); return [a, a + 10]; }, keys: ['K'], gone: [],
    steps: 'drag over "plain text" in the second paragraph; type K' },
];
