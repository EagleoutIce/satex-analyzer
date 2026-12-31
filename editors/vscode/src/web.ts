// One webview page for every widget: the shared scripts of media/ (copied from doc/site by
// `npm run compile`), a nonce'd inline script, VS Code's theme through its CSS variables.
import { randomBytes } from 'crypto';
import * as path from 'path';
import * as vscode from 'vscode';

/** A panel beside the editor; `roots` adds folders its images come from. */
export function panel(context: vscode.ExtensionContext, kind: string, title: string, roots: vscode.Uri[] = []): vscode.WebviewPanel {
    return vscode.window.createWebviewPanel(`satex.${kind}`, title, { viewColumn: vscode.ViewColumn.Beside, preserveFocus: false },
        { enableScripts: true, retainContextWhenHidden: true, localResourceRoots: [vscode.Uri.joinPath(context.extensionUri, 'media'), ...roots] });
}

/** The page: `scripts` of media/ first, then `inline`, which has `vscode` (the webview API) in scope. */
export function page(context: vscode.ExtensionContext, web: vscode.Webview, scripts: string[], inline: string, style = ''): string {
    const nonce = randomBytes(16).toString('hex');
    const src = scripts.map(s => `<script nonce="${nonce}" src="${web.asWebviewUri(vscode.Uri.joinPath(context.extensionUri, 'media', s))}"></script>`).join('');
    return `<!DOCTYPE html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${web.cspSource} data: blob:; style-src ${web.cspSource} 'unsafe-inline'; script-src 'nonce-${nonce}';">
<style>:root { --error: var(--vscode-errorForeground); }
:where(button) { background: var(--vscode-button-secondaryBackground, transparent); color: var(--vscode-button-secondaryForeground, inherit); border: 1px solid var(--vscode-button-border, var(--vscode-panel-border, transparent)); border-radius: 4px; padding: .2rem .5rem; cursor: pointer; }
:where(button:hover) { background: var(--vscode-button-secondaryHoverBackground, transparent); }
body { padding: 1rem; font-family: var(--vscode-font-family); color: var(--vscode-foreground); background: var(--vscode-editor-background); } ${style}</style>
</head><body>${src}<script nonce="${nonce}">const vscode = acquireVsCodeApi();\n${inline}</script></body></html>`;
}

/** Edits as a view or dialog sends them: TextEdits on `uri`, or a WorkspaceEdit's `{changes}`. */
export type Edits = { range: vscode.Range; newText: string }[] | { changes: Record<string, { range: vscode.Range; newText: string }[]> };

/** A package load the root's preamble gets beside an edit of an `\\input` file (crates/editor/src/lsp/snapshot.rs `RootLoad`). */
export interface RootLoad { file: string; line: number; character: number; text: string }

/** The file the run names `file` for `doc`: a relative name is looked up from its folder up to the workspace's. */
export async function locate(doc: vscode.Uri, file: string): Promise<vscode.Uri> {
    if (path.isAbsolute(file)) { return vscode.Uri.file(file); }
    const top = vscode.workspace.getWorkspaceFolder(doc)?.uri.fsPath;
    for (let dir = path.dirname(doc.fsPath); ; dir = path.dirname(dir)) {
        const at = vscode.Uri.file(path.join(dir, file));
        if (await vscode.workspace.fs.stat(at).then(() => true, () => false)) { return at; }
        if (!top || dir === top || dir === path.dirname(dir)) { return vscode.Uri.file(path.join(top ?? path.dirname(doc.fsPath), file)); }
    }
}

/** Applies `edits`, and the root's loads `roots` with them, as one undo step; true once written.
 * With `version`, the document must still be that text: the edits' ranges are of it. */
export async function apply(uri: vscode.Uri, edits: Edits, roots: RootLoad[] = [], version?: number): Promise<boolean> {
    if (version !== undefined && (await vscode.workspace.openTextDocument(uri)).version !== version) {
        void vscode.window.showWarningMessage('SaTeX: the text changed since this widget opened, so nothing was written. Open it again.');
        return false;
    }
    const edit = new vscode.WorkspaceEdit();
    const changes = Array.isArray(edits) ? { [uri.toString()]: edits } : edits.changes;
    for (const r of roots) { edit.insert(await locate(uri, r.file), new vscode.Position(r.line, r.character), r.text); }
    for (const [file, list] of Object.entries(changes)) {
        for (const e of list) {
            edit.replace(vscode.Uri.parse(file), new vscode.Range(e.range.start.line, e.range.start.character, e.range.end.line, e.range.end.character), e.newText);
        }
    }
    return vscode.workspace.applyEdit(edit);
}

/** The document the last hover card belongs to: the only file a card's link may edit. */
let hovered: vscode.Uri | undefined;

/** What the server says instead of lists of our own (`initialize`'s `experimental.satex`): the commands its cards link and each type plugin. */
export interface Registry { commands: string[]; plugins: { name: string; features: string[]; manages?: string }[] }
let registry: Registry = { commands: [], plugins: [] };

/** Takes the registry of a started server's capabilities; none trusts no link and offers no manager. */
export function adopt(capabilities: { experimental?: { satex?: Registry } } | undefined): void {
    registry = capabilities?.experimental?.satex ?? { commands: [], plugins: [] };
}

/** The managers (`satex/view` without a position), each plugin's name and what it lists. */
export const managers = (): [string, string][] => registry.plugins.flatMap(p => p.manages ? [[p.name, p.manages] as [string, string]] : []);

/** `hover` over `document`, its links free to run the commands satex's cards link and no other. */
export function trust(document: vscode.TextDocument, hover: vscode.Hover | null | undefined): void {
    hovered = document.uri;
    for (const c of hover?.contents ?? []) {
        if (c instanceof vscode.MarkdownString) { c.isTrusted = { enabledCommands: [...registry.commands] }; }
    }
}

/** `satex.applyEdit`, a card's link: writes `newText` over `range` of the hovered document, of no other file. */
export async function applyLink(uri: string, range: vscode.Range, newText: string): Promise<boolean> {
    const target = vscode.Uri.parse(uri);
    if (!hovered || target.scheme !== hovered.scheme || target.fsPath !== hovered.fsPath) {
        void vscode.window.showWarningMessage('SaTeX: not written, the link names another file than the one it was shown in.');
        return false;
    }
    return apply(hovered, [{ range, newText }]);
}

/** JSON for an inline script: no `</script>` can end it. */
export const inlineJson = (value: unknown) => JSON.stringify(value).replace(/</g, '\\u003c');

/** Why a command did nothing: no server, else no editor to act on. */
export function offline(noServer: boolean): void {
    void vscode.window.showInformationMessage(noServer ? 'SaTeX: the server is not running, see the output “satex”.' : 'SaTeX: open a LaTeX file first.');
}
