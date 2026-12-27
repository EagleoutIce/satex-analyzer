// Every scenario, by area (one file each), and the tiers. `quick` holds the behaviors a push must not break, within
// about eight minutes; `full` is every scenario; `perf` the typing scenarios whose timing bounds (echo draw p95, key to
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
import pageEdits from './page-edits.mjs';
import shown from './shown.mjs';
import braces from './braces.mjs';
import reported from './reported.mjs';
import layout from './layout.mjs';
import motion from './motion.mjs';
import texlive from './texlive.mjs';
import pages from './pages.mjs';

const AREAS = { 'typing-pdf': typingPdf, 'titles-footnotes': titles, math, clicks, select, edits, 'tints-typeset': tints, widgets,
  completion, 'double-click': dbl, 'footer-blank': foot, 'echo-paragraphs': newpara, 'follow-highlight': follow,
  'dark-mode': dark, 'tikz-actions': tikz, refactor, 'crash-recovery': crash, editor, fuzz, sync, scratch, 'cold-start': cold, insert, robust, draw, landing, user, big, swap, menus, pf1, pf4, 'typeset-clicks': tsClicks, 'page-edits': pageEdits, generated, braces, reported, shown, layout, motion, texlive, pages };

export const SCENARIOS = Object.entries(AREAS).flatMap(([area, list]) => list.map((sc) => ({ area, ...sc })));

export const TIERS = {
  quick: [
    // one for each fault a user reported (tests/reports.yaml, run.mjs checks it)
    'prose-burst', 'tikz-thesis', 'braces-first-run', 'tab-before-list', 'u-edit-latency-thesis', 'math-sum', 'u-bar-family-samples', 'table-col-insert',
    'pdf-scroll-kept-on-rebuild', 'u-key-bold', 'click-footnote', 'u-no-offers-in-no-argument', 'forest-child', 'forest-child-slow', 'ctx-menus', 'after-macro-pdf',
    'u-ts-wider-column', 'u-editor-echo-after-command', 'u-pdf-ref-where', 'gen-index-term', 'braces-not-loaded', 'u-locate-menu',
    'landing-live-click', 'winter-landing-1280', 'winter-landing-390', 'caption', 'u-pdf-ctrl-left-words', 'u-pdf-finding-fix-hover', 'draw-plus', 'u-pages-after-failure',
    'examples-offline', 'examples-offline-2', 'files-lost', 'cold-first-findings', 'u-tags', 'u-unknown-marked-soon', 'emph', 'table-empty-cell-type', 'edit-type-dbl',
    'u-pdf-finding-mark-word', 'u-insert-forest-tree', 'u-tikz-edit-builds-fast', 'gen-foot-number', 'u-explain-stays', 'ts-show-menu',
    'crash-panic', 'u-tab-enters-a-tab', 'u-pdf-zoom-keeps-place', 'u-lstinline-is-code', 'u-crop-image', 'tab-memory', 'u-root-from-scratch',
    'swap-failed-build', 'u-pdf-abstract-by-maketitle',
    // what no report covers
    'math-display-preview', 'select-backspace', 'col-align', 'newpara-pdf', 'phone-chrome', 'layout'],
  perf: ['prose-burst', 'title-human', 'caption', 'burst-3rows', 'math-burst', 'bold', 'cold-first-findings', 'cold-first-key', 'book-300-pages', 'offers-in-every-state', 'start-document'],
};

const seen = new Set();
for (const sc of SCENARIOS) { if (seen.has(sc.name)) throw new Error(`two scenarios named ${sc.name}`); seen.add(sc.name); }
for (const [tier, names] of Object.entries(TIERS)) for (const n of names) if (!seen.has(n)) throw new Error(`tier ${tier}: no scenario ${n}`);
