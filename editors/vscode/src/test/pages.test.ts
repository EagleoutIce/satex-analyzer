import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as vscode from 'vscode';
import { openDialog } from '../dialogs';
import { library } from '../library';
import { settings } from '../settings';
import { openView } from '../views';
import { applyLink, trust } from '../web';
import { seen } from './vscode-stub';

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
 * Intuition: a card's link writes into the document the card is shown over. Hole pinned: the
 * command wrote into any file its argument named, so a link a document's text smuggled into a
 * card could change a file elsewhere on the disk. A path through `..` is another file too.
 */
test('a hover link edits the hovered document and no other file', async () => {
    const at = { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } } as any;
    const card = new (vscode.MarkdownString as any)('[1 cm](command:satex.applyEdit)');
    trust({ uri: vscode.Uri.file('/p/main.tex') } as any, { contents: [card] } as any);
    assert.deepEqual(card.isTrusted, { enabledCommands: ['satex.openDialog', 'satex.applyEdit'] });
    const before = seen.edits.length;
    for (const other of ['file:///home/me/.bashrc', 'file:///p/../home/me/.bashrc', 'file:///p/other.tex']) {
        assert.equal(await applyLink(other, at, 'x'), false);
    }
    assert.equal(seen.edits.length, before);
    assert.equal(await applyLink('file:///p/main.tex', at, '1cm'), true);
    assert.deepEqual(seen.edits.at(-1), ['/p/main.tex', '1cm']);
});
