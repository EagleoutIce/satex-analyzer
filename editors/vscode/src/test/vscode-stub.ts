// A sliver of the `vscode` API: enough to build the widget pages and drive their messages in node.
/* eslint-disable @typescript-eslint/no-explicit-any */
export class Uri {
    constructor(readonly fsPath: string) {}
    get path() { return this.fsPath; }
    get scheme() { return 'file'; }
    static file(p: string) { return new Uri(p); }
    static parse(s: string) { return new Uri(s.replace(/^file:\/\//, '')); }
    static joinPath(u: Uri, ...parts: string[]) { return new Uri([u.fsPath, ...parts].join('/')); }
    toString() { return `file://${this.fsPath}`; }
}
export class Position { constructor(readonly line: number, readonly character: number) {} translate(l = 0, c = 0) { return new Position(this.line + l, this.character + c); } }
export class SnippetString { constructor(readonly value: string) {} }
export class TextEdit { constructor(readonly range: unknown, readonly newText: string) {} static insert(at: Position, text: string) { return new TextEdit(new Range(at, at), text); } }
export enum CompletionItemKind { Function = 2, Module = 8 }
export class Range {
    readonly start: Position; readonly end: Position;
    constructor(a: number | Position, b: number | Position, c = 0, d = 0) {
        [this.start, this.end] = typeof a === 'number' ? [new Position(a, b as number), new Position(c, d)] : [a, b as Position];
    }
}
export class MarkdownString { isTrusted: unknown; constructor(readonly value: string) {} }
export class CodeAction { command?: unknown; constructor(readonly title: string, readonly kind: unknown) {} }
export const CodeActionKind = { RefactorRewrite: 'refactor.rewrite' };
export enum ViewColumn { Beside = -2, One = 1 }
/** What the test sees: pages, posts, edits, files. */
export const seen = { html: [] as string[], posts: [] as any[], edits: [] as [string, string][], files: new Map<string, string>(), handler: undefined as undefined | ((m: any) => Promise<void>), messages: [] as string[], shown: [] as [string, number][], disposed: 0 };
export class WorkspaceEdit {
    readonly list: [string, string][] = [];
    replace(uri: Uri, _r: unknown, text: string) { this.list.push([uri.fsPath, text]); }
    insert(uri: Uri, _p: unknown, text: string) { this.list.push([uri.fsPath, text]); }
    createFile() { /* the insert writes it */ }
}
const webview = { cspSource: 'csp', asWebviewUri: (u: Uri) => u, postMessage: async (m: unknown) => { seen.posts.push(m); return true; },
    onDidReceiveMessage: (h: (m: any) => Promise<void>) => { seen.handler = h; },
    set html(h: string) { seen.html.push(h); } };
export const doc = { uri: Uri.file('/p/main.tex'), version: 1, getText: () => '' };
export const window = {
    activeTextEditor: { document: doc, selection: Object.assign(new Range(0, 0, 0, 0), { active: new Position(0, 0) }) },
    visibleTextEditors: [] as unknown[],
    createWebviewPanel: () => ({ webview, onDidDispose: () => ({ dispose: () => undefined }), dispose: () => { seen.disposed++; } }),
    showTextDocument: async (u: Uri, o: { selection: Range }) => { seen.shown.push([u.fsPath, o.selection.start.line]); },
    showWarningMessage: async (m: string) => { seen.messages.push(m); return undefined; },
    showInformationMessage: async (m: string) => { seen.messages.push(m); return undefined; },
};
export const commands = { executeCommand: async (_c: string, md: string) => `<p>${md}</p>` };
export const workspace = {
    asRelativePath: (u: Uri) => u.fsPath.replace(/^\/p\//, ''),
    getWorkspaceFolder: (u: Uri) => (u.fsPath.startsWith('/p/') ? { uri: Uri.file('/p') } : undefined),
    workspaceFolders: [{ uri: Uri.file('/p') }],
    fs: {
        stat: async (u: Uri) => { if (!seen.files.has(u.fsPath)) { throw new Error('none'); } },
        // the extension's own files from media/, as `npm run compile` made them
        readFile: async (u: Uri) => Buffer.from(seen.files.get(u.fsPath) ?? (await import('fs')).readFileSync(u.fsPath.replace(/^.*\/media\//, 'media/'), 'utf8')),
    },
    openTextDocument: async (u: Uri) => {
        if (u.fsPath === doc.uri.fsPath) { return doc; }
        if (!seen.files.has(u.fsPath)) { throw new Error('none'); }
        return { getText: () => seen.files.get(u.fsPath), lineCount: 1, validateRange: (r: Range) => r, save: async () => true };
    },
    applyEdit: async (e: WorkspaceEdit) => { for (const [f, t] of e.list) { seen.edits.push([f, t]); seen.files.set(f, t); } return true; },
};
