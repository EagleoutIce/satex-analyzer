// What the client changes in the server's offers: VS Code scores an item from where its edit starts.
import * as vscode from 'vscode';

export type Offer = vscode.CompletionItem & { data?: { known?: boolean; package?: string; wrap?: [string, string] } };

/** A math command offered in text replaces its `\` too, so VS Code would rank it above every command that starts
 * after the `\`. It replaces the word like them, and the math opens before the `\` as an edit beside it. */
export function inWord(item: Offer): void {
    const [open] = item.data?.wrap ?? [], range = item.range, text = item.insertText;
    if (!open || !range || !(text instanceof vscode.SnippetString) || !text.value.startsWith(`${open}\\`)) { return; }
    const whole = 'start' in range ? range : range.replacing, at = whole.start, word = at.translate(0, 1);
    item.range = new vscode.Range(word, whole.end);
    item.insertText = new vscode.SnippetString(text.value.slice(open.length + 1));
    item.additionalTextEdits = [...item.additionalTextEdits ?? [], vscode.TextEdit.insert(at, open)];
    item.filterText = undefined;
}

/** An offer whose arguments no run has said yet asks for them once taken. */
export function askWhenTaken(item: Offer): void {
    if (item.data?.known !== false) { return; }
    const name = typeof item.label === 'string' ? item.label : item.label.label;
    item.command = { title: 'arguments', command: 'satex.fillArguments',
        arguments: [name, item.data.package ?? null, item.kind === vscode.CompletionItemKind.Function] };
}
