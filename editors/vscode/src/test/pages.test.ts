import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as vscode from 'vscode';
import { openDialog } from '../dialogs';
import { library } from '../library';
import { settings } from '../settings';
import * as registry from '../registry.json';
import { entry, lightBulb, openView } from '../views';
import { adopt, applyLink, managers, trust } from '../web';
import { doc, seen } from './vscode-stub';

/* eslint-disable @typescript-eslint/no-explicit-any */
const context = { extensionUri: (vscode.Uri as any).file('/ext') } as any;
/** The page's inline script parses. */
const parses = (html: string) => new Function(html.split('<script nonce="')!.pop()!.replace(/^[^>]*>/, '').replace(/<\/script>[\s\S]*$/, ''));
const client = (answer: (method: string, params: any) => unknown) => ({ sendRequest: async (m: string, p: any) => answer(m, p) }) as any;

test('the library lists the names in force, environments once, and inserts a usage', async () => {
    const records = [{ name: '\\section', effective: '\\section{⟨title⟩}' }, { name: '\\itemize' }, { name: '\\enditemize' }];
    await library(context, client((m, p) => [{ records: p.arguments[0].queries[0].type === 'scope' ? records : [{ name: 'foo', usage: '\\foo', package_file: 'x/foo.sty' }] }]));
    parses(seen.html.at(-1)!);
    await seen.handler!({ all: false });
    const rows = seen.posts.at(-1).rows;
    assert.deepEqual(rows.map((r: any) => r.insert), ['\\section{title}', '\\begin{itemize}\n  \n\\end{itemize}', '\\foo']);
    await seen.handler!({ insert: '\\section{title}' });
    assert.deepEqual(seen.edits.at(-1), ['/p/main.tex', '\\section{title}']);
});

test('the settings write a key of satex.yaml in place and read it back', async () => {
    seen.files.set('/p/satex.yaml', '# mine\nlimits:\n  seconds: 30\n');
    await settings(context);
    parses(seen.html.at(-1)!);
    await seen.handler!({ ready: true });
    const keys = seen.posts.at(-1).keys;
    assert.equal(keys.find((k: any) => k.key === 'limits.seconds').value, '30');
    await seen.handler!({ key: 'limits.seconds', value: '60' });
    assert.equal(seen.files.get('/p/satex.yaml'), '# mine\nlimits:\n  seconds: 60\n');
    assert.equal(seen.posts.at(-1).keys.find((k: any) => k.key === 'limits.seconds').value, '60');
});

test('a view renders its markdown through the editor and applies its edits', async () => {
    const view = { plugin: 'color', title: 'color', sections: [{ kind: 'text', markdown: '**red**' }] };
    await openView(context, client(() => [view]), 'file:///p/main.tex', { line: 0, character: 0 }, 'color');
    const html = seen.html.at(-1)!;
    parses(html);
    assert.ok(html.includes('"**red**":"\\u003cp>**red**\\u003c/p>"'), html);
    await seen.handler!({ edits: [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } }, newText: 'x' }] });
    assert.deepEqual(seen.edits.at(-1), ['/p/main.tex', 'x']);
});

/**
 * Intuition: `satex/view` takes one parameter object. Bug pinned: an absent cancellation token was passed on as `undefined`,
 * the client sent `[params, null]`, the server refused it, and no view, manager or lens of one opened.
 */
test('a view is asked for with its parameters alone', async () => {
    const sent: unknown[][] = [];
    const asks = { sendRequest: async (...all: unknown[]) => { sent.push(all); return []; } } as any;
    await openView(context, asks, 'file:///p/main.tex', { line: 0, character: 0 }, 'color');
    assert.deepEqual(sent.map(all => all.length), [2, 2]);
});

/**
 * Intuition: a widget's edits are ranges of the text it opened over. Bug pinned: typing above an
 * open widget and pressing Apply wrote at the old ranges and corrupted the document.
 */
test('a widget whose document changed writes nothing', async () => {
    const view = { plugin: 'color', title: 'color', sections: [] };
    await openView(context, client(() => [view]), 'file:///p/main.tex', { line: 0, character: 0 }, 'color');
    const before = seen.edits.length;
    doc.version++;
    await seen.handler!({ edits: [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } }, newText: 'x' }] });
    assert.equal(seen.edits.length, before);
    assert.match(seen.messages.at(-1) ?? '', /text changed/);
});

/**
 * Intuition: a dialog asked while the server is busy or gone must say so. Bug pinned: "Open
 * widget" and the dialog commands awaited the server's answer and, when the request failed,
 * stopped on an unhandled rejection: the command did nothing, without a word.
 */
test('a dialog whose request fails says the server did not answer', async () => {
    const failing = { sendRequest: async () => { throw new Error('busy'); } } as any;
    await openDialog(context, failing, { uri: 'file:///p/main.tex', position: { line: 0, character: 0 } });
    assert.match(seen.messages.at(-1) ?? '', /did not answer/);
});

/**
 * Intuition: a failed request is not an empty answer. Bug pinned: with the server busy or gone,
 * a view said "no view here" and the library listed "0 of 0", and neither named the reason.
 */
test('a view and the library say when the server did not answer', async () => {
    const failing = { sendRequest: async () => { throw new Error('busy'); } } as any;
    await openView(context, failing, 'file:///p/main.tex', { line: 0, character: 0 }, 'color');
    assert.match(seen.messages.at(-1) ?? '', /did not answer/);
    seen.messages.length = 0;
    await library(context, failing);
    await seen.handler!({ all: false });
    assert.match(seen.messages.at(-1) ?? '', /did not answer/);
});

/**
 * Intuition: a card's link writes into the document the card is shown over. Hole pinned: the
 * command wrote into any file its argument named, so a link a document's text smuggled into a
 * card could change a file elsewhere on the disk. A path through `..` is another file too.
 */
test('a hover link edits the hovered document and no other file', async () => {
    const at = { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } } as any;
    const card = new (vscode.MarkdownString as any)('[1 cm](command:satex.applyEdit)');
    adopt({ experimental: { satex: registry } });
    trust({ uri: vscode.Uri.file('/p/main.tex') } as any, { contents: [card] } as any);
    assert.ok(card.isTrusted.enabledCommands.includes('satex.applyEdit'));
    const before = seen.edits.length;
    for (const other of ['file:///home/me/.bashrc', 'file:///p/../home/me/.bashrc', 'file:///p/other.tex']) {
        assert.equal(await applyLink(other, at, 'x'), false);
    }
    assert.equal(seen.edits.length, before);
    assert.equal(await applyLink('file:///p/main.tex', at, '1cm'), true);
    assert.deepEqual(seen.edits.at(-1), ['/p/main.tex', '1cm']);
});

/**
 * Intuition: every command a card links must be one the card may run, else the link does nothing.
 * Bug pinned: the managers' and the history's links (`satex.openView`) were not among them. The
 * server builds every link from the commands it sends (crates/editor/src/lsp/registry.rs), so the card trusts
 * exactly those, and nothing before a server said which.
 */
test('a card may run every command the server links in a hover', () => {
    const card = () => new (vscode.MarkdownString as any)('');
    const shown = (c: any) => { trust({ uri: vscode.Uri.file('/p/main.tex') } as any, { contents: [c] } as any); return c.isTrusted.enabledCommands; };
    adopt(undefined);
    assert.deepEqual(shown(card()), []);
    adopt({ experimental: { satex: registry } });
    assert.deepEqual(shown(card()), registry.commands);
    assert.ok(registry.commands.length >= 3, 'the registry lists the cards\' commands');
});

/** Intuition: the managers offered are the plugins that have one. Bug pinned: the accessibility manager was in no list. */
test('every manager of the server is offered', () => {
    adopt({ experimental: { satex: registry } });
    const managed = registry.plugins.filter(p => p.features.includes('manage')).map(p => p.name);
    assert.ok(managed.length > 0, 'the registry names the managers');
    assert.deepEqual(managers().map(([name]) => name), managed);
    assert.ok(managers().every(([, label]) => label.length > 0));
});

/** Intuition: an entry reads as one command. Bug pinned: "Open Edit colour brand…", "Open Compile only frame 3…". */
test('an entry names its action once', () => {
    const of = (plugin: string, title: string) => entry({ plugin, title, sections: [] });
    assert.equal(of('color', 'Edit colour brand'), 'Edit colour brand…');
    assert.equal(of('forest', 'New tree'), 'New tree…');
    assert.equal(of('frame', 'Compile only frame 3'), 'Compile only frame 3…');
    assert.equal(of('history', 'Definition history of \\foo'), 'Definition history of \\foo…');
    assert.equal(of('page', 'Page layout'), 'Edit page layout…');
});

/**
 * Intuition: a widget edits a chapter and the package it needs is loaded in the root. Bug pinned:
 * the server's `roots` were dropped, so the edit left a document that does not build.
 */
test("an edit of an input file writes the root's package load too", async () => {
    seen.files.set('/p/root.tex', '');
    const view = { plugin: 'forest', title: 'New tree', sections: [] };
    const root = { file: 'root.tex', line: 1, character: 0, text: '\\usepackage{forest}\n' };
    await openView(context, client(m => m === 'satex/view' ? [view] : { edits: [], roots: [root] }), 'file:///p/main.tex', { line: 0, character: 0 }, 'forest');
    await seen.handler!({ print: [{}], id: 1 });
    const at = { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
    await seen.handler!({ edits: [{ range: at, newText: 'tree' }] });
    assert.deepEqual(seen.edits.slice(-2), [['/p/root.tex', '\\usepackage{forest}\n'], ['/p/main.tex', 'tree']]);
    // a later print without loads writes none
    await seen.handler!({ print: [{}], id: 2 });
});

/** Intuition: a use listed in a manager opens, shows its line, and a new term lands at the cursor. Bug pinned: all three did nothing. */
test("a view's places open, its uses show their line, its insert writes", async () => {
    seen.files.set('/p/ch.tex', 'one\n\\index{graph}\n');
    const view = { plugin: 'index', title: 'Index terms', sections: [{ kind: 'records', items: [{ sites: [{ file: 'ch.tex', line: 2 }] }] }] };
    await openView(context, client(() => [view]), 'file:///p/main.tex', { line: 0, character: 0 }, 'index');
    parses(seen.html.at(-1)!);
    assert.ok(seen.html.at(-1)!.includes('"ch.tex:2":"\\\\index{graph}"'));
    await seen.handler!({ open: { file: 'ch.tex', line: 2 } });
    assert.deepEqual(seen.shown.at(-1), ['/p/ch.tex', 1]);
    await seen.handler!({ insert: '\\index{x}' });
    assert.match(seen.messages.at(-1)!, /open the file/);
    (vscode.window.visibleTextEditors as any).push(vscode.window.activeTextEditor);
    await seen.handler!({ insert: '\\index{x}' });
    assert.deepEqual(seen.edits.at(-1), ['/p/main.tex', '\\index{x}']);
    const before = seen.disposed;
    await seen.handler!({ close: true });
    assert.equal(seen.disposed, before + 1);
});

/** Intuition: one way into a view. Bug pinned: a command's light bulb listed its definition history twice,
 * and while the server was busy the satex/view request held back every other action. */
test('the light bulb lists a view once and keeps the other actions', async () => {
    const opens = (title: string, plugin: string) => ({ title, command: { title, command: 'satex.openView', arguments: ['u', {}, plugin] } });
    const own = [opens('Definition history…', 'history'), opens('Manage index…', 'index'), { title: 'Fix', edit: {} }] as any;
    const at = client(() => [{ plugin: 'history', title: 'Definition history of \\foo', sections: [] }]);
    const titles = async (c: any, languageId: string) => (await lightBulb(c, { uri: 'u', languageId } as any, {} as any, own)).map(a => a.title);
    assert.deepEqual(await titles(at, 'latex'), ['Manage index…', 'Fix', 'Definition history of \\foo…']);
    // no view in a .bib file or without a server: the server's actions as they are
    // a server that never answers must not hold the other actions
    const silent = { sendRequest: () => new Promise(() => undefined) } as any;
    const got = (await lightBulb(silent, { uri: 'u', languageId: 'latex' } as any, {} as any, own, undefined, undefined, 20)).map(a => a.title);
    assert.deepEqual(got, own.map((a: any) => a.title));
    for (const got of [await titles(at, 'bibtex'), await titles(undefined, 'latex')]) { assert.deepEqual(got, own.map((a: any) => a.title)); }
});
