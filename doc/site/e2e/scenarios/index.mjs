// Every scenario, by area (one file each), and the tiers. `quick` holds the behaviors a push must not break, within
// about five minutes; `full` is every scenario; `perf` the typing scenarios whose timing bounds (echo draw p95, key to
// source) count as failures there. A name is unique across areas.
import typingPdf from './typing-pdf.mjs';
import titles from './titles-footnotes.mjs';
import math from './math.mjs';
import clicks from './clicks.mjs';
import select from './select.mjs';
import edits from './edits.mjs';
import tints from './tints-typeset.mjs';
import widgets from './widgets.mjs';
import completion from './completion.mjs';
import dbl from './double-click.mjs';
import foot from './footer-blank.mjs';
import newpara from './echo-paragraphs.mjs';
import follow from './follow-highlight.mjs';
import dark from './dark-mode.mjs';
import tikz from './tikz-actions.mjs';
import refactor from './refactor.mjs';
import crash from './crash-recovery.mjs';
import editor from './editor.mjs';
import fuzz from './fuzz.mjs';
import sync from './sync.mjs';
import scratch from './scratch.mjs';
import cold from './cold-start.mjs';
import insert from './insert.mjs';
import robust from './robust.mjs';
import draw from './draw.mjs';
import landing from './landing.mjs';
import user from './user.mjs';
import big from './big.mjs';
import generated from './generated.mjs';
import swap from './swap.mjs';
import menus from './menus.mjs';
import pf1 from './pf1.mjs';
import pf4 from './pf4.mjs';
import tsClicks from './typeset-clicks.mjs';
import shown from './shown.mjs';
import braces from './braces.mjs';
import reported from './reported.mjs';
import layout from './layout.mjs';

const AREAS = { 'typing-pdf': typingPdf, 'titles-footnotes': titles, math, clicks, select, edits, 'tints-typeset': tints, widgets,
  completion, 'double-click': dbl, 'footer-blank': foot, 'echo-paragraphs': newpara, 'follow-highlight': follow,
  'dark-mode': dark, 'tikz-actions': tikz, refactor, 'crash-recovery': crash, editor, fuzz, sync, scratch, 'cold-start': cold, insert, robust, draw, landing, user, big, swap, menus, pf1, pf4, 'typeset-clicks': tsClicks, generated, braces, reported, shown, layout };

export const SCENARIOS = Object.entries(AREAS).flatMap(([area, list]) => list.map((sc) => ({ area, ...sc })));

export const TIERS = {
  quick: ['title-human', 'draw-plus', 'prose-burst', 'caption', 'pagebreak', 'fz-thanks-mark', 'click-footnote', 'click-macro-start',
    'math-display-preview', 'select-backspace', 'tint-bang', 'tint-hello', 'col-align', 'forest-child', 'tc-src-ref', 'dbl-pdf-tikz',
    'plain-before-number', 'click-date-thesis', 'newpara-pdf', 'newpara-ts', 'after-macro-pdf', 'gutter-marker', 'close-untouched-page', 'close-edited-x', 'tab-memory', 'chrome-mouse', 'phone-chrome',
    'fz-ts-display-typed-once', 'fz-pdf-display-typed', 'fz-land-after-call', 'fz-ts-macro-text-caret', 'fz-pdf-tint-listing',
    ...edits.map((sc) => sc.name), ...braces.map((sc) => sc.name), 'u-usepackage-braces', 'u-blinddocument-bare', 'u-unknown-marked-soon', 'layout'],
  perf: ['prose-burst', 'title-human', 'caption', 'burst-3rows', 'math-burst', 'bold', 'cold-first-findings', 'cold-first-key', 'book-300-pages', 'offers-in-every-state', 'start-document'],
};

const seen = new Set();
for (const sc of SCENARIOS) { if (seen.has(sc.name)) throw new Error(`two scenarios named ${sc.name}`); seen.add(sc.name); }
for (const [tier, names] of Object.entries(TIERS)) for (const n of names) if (!seen.has(n)) throw new Error(`tier ${tier}: no scenario ${n}`);
