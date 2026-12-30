import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import * as vscode from 'vscode';
import { askWhenTaken, inWord, Offer } from '../completions';

const offer = (more: object): Offer => ({ label: 'sum', ...more }) as Offer;

test('a math command in text replaces the word like every other command', () => {
    const item = offer({ range: new vscode.Range(0, 5, 0, 8), insertText: new vscode.SnippetString('\\(\\sum$0\\)'),
        filterText: '\\sum', data: { wrap: ['\\(', '\\)'] } });
    inWord(item);
    assert.equal((item.range as vscode.Range).start.character, 6);
    assert.equal((item.insertText as vscode.SnippetString).value, 'sum$0\\)');
    assert.deepEqual(item.additionalTextEdits?.map(e => [e.range.start.character, e.newText]), [[5, '\\(']]);
    assert.equal(item.filterText, undefined);
});

test('only an offer with unknown arguments asks for them', () => {
    const command = offer({ kind: vscode.CompletionItemKind.Function, data: { known: false, package: 'p' } });
    askWhenTaken(command);
    assert.deepEqual(command.command?.arguments, ['sum', 'p', true]);
    const known = offer({ data: {} });
    askWhenTaken(known);
    assert.equal(known.command, undefined);
});
