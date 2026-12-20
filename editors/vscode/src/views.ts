import * as vscode from 'vscode';
import { LanguageClient } from 'vscode-languageclient/node';
import { apply, Edits, inlineJson, locate, offline, page, panel, RootLoad } from './web';

/** A type plugin's view as `satex/view` returns it (src/lsp/plugins); `media/views.js` renders it. */
export interface View { plugin: string; title: string; sections: unknown[] }

/** The verb before a view's title in its entry, as the playground's (playground.js `VIEW_VERB`); `Edit` without one. */
const VERB: Record<string, string> = { color: 'Pick', units: 'Convert', environment: '', tikz: '', history: '' };

/** The views at a position, from the server; without a position, `plugin`'s manager. Rejects when the server does not answer. */
export async function views(client: LanguageClient, doc: vscode.TextDocument, at?: vscode.Position, plugin?: string, token?: vscode.CancellationToken): Promise<View[]> {
    const params = at ? { textDocument: { uri: doc.uri.toString() }, position: { line: at.line, character: at.character } } : { textDocument: { uri: doc.uri.toString() }, plugin };
    return (await client.sendRequest<View[]>('satex/view', params, token)) ?? [];
}

/** A view's entry title: "Convert 2cm…"; a title that names its action ("Edit colour brand", "New tree") stands as it is. */
export const entry = (view: View) => {
    const verb = /^(Edit|New|Compile)\b/.test(view.title) ? '' : VERB[view.plugin] ?? 'Edit';
    return `${verb} ${verb ? view.title.replace(/^\p{Lu}(?!\p{Lu})/u, c => c.toLowerCase()) : view.title}…`.trim();
};

/**
 * The light bulb: the server's actions and an entry per view at the cursor, VS Code's way into the dialogs. An action
 * of the server that only opens one of these views ("Definition history…") gives way to the view's own entry.
 */
export async function lightBulb(client: LanguageClient | undefined, doc: vscode.TextDocument, at: vscode.Position,
    own: Thenable<(vscode.Command | vscode.CodeAction)[] | null | undefined> | (vscode.Command | vscode.CodeAction)[] | null | undefined,
    token?: vscode.CancellationToken, only?: { value: string }, waitMs = 300): Promise<(vscode.Command | vscode.CodeAction)[]> {
    const tex = client && ['latex', 'tex'].includes(doc.languageId) && only?.value !== 'quickfix';
    // a busy server must not hold the server's own actions: the views join only if they come in time
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<View[]>(done => { timer = setTimeout(() => done([]), waitMs); });
    const [actions, found] = await Promise.all([own, tex ? Promise.race([views(client, doc, at, undefined, token).catch(() => []), late]) : []]);
    clearTimeout(timer);
    const opens = (a: vscode.Command | vscode.CodeAction): unknown => {
        const c = typeof a.command === 'string' ? a as vscode.Command : a.command;
        return c?.command === 'satex.openView' && !('edit' in a && a.edit) ? c.arguments?.[2] : undefined;
    };
    return [...(actions ?? []).filter(a => !found.some(v => v.plugin === opens(a))), ...found.map(view => {
        const a = new vscode.CodeAction(entry(view), vscode.CodeActionKind.RefactorRewrite);
        a.command = { title: a.title, command: 'satex.openView', arguments: [doc.uri, at, view.plugin] };
        return a;
    })];
}

/** Every `markdown` string of a view, rendered by VS Code's own Markdown (`ctx.markdown` is synchronous). */
async function rendered(view: unknown): Promise<Record<string, string>> {
    const all = new Set<string>();
    const walk = (v: unknown): void => {
        if (Array.isArray(v)) { v.forEach(walk); } else if (v && typeof v === 'object') {
            for (const [k, x] of Object.entries(v)) { if (k === 'markdown' && typeof x === 'string') { all.add(x); } else { walk(x); } }
        }
    };
    walk(view);
    const html = await Promise.all([...all].map(md => vscode.commands.executeCommand<string>('markdown.api.render', md).then(h => h, () => '')));
    return Object.fromEntries([...all].map((md, i) => [md, html[i]]));
}

/** The source line of every place a view lists (`{file, line}`), by `file:line`: the uses lists show it. */
async function lines(uri: vscode.Uri, view: unknown): Promise<Record<string, string>> {
    const at = new Map<string, Set<number>>();
    const walk = (v: unknown): void => {
        if (Array.isArray(v)) { v.forEach(walk); return; }
        if (!v || typeof v !== 'object') { return; }
        const { file, line } = v as { file?: unknown; line?: unknown };
        if (typeof file === 'string' && typeof line === 'number') { at.set(file, (at.get(file) ?? new Set()).add(line)); }
        Object.values(v).forEach(walk);
    };
    walk(view);
    const out: Record<string, string> = {};
    await Promise.all([...at].map(async ([file, all]) => {
        const text = await locate(uri, file).then(u => vscode.workspace.openTextDocument(u)).then(d => d.getText().split(/\r?\n/), () => []);
        for (const l of all) { out[`${file}:${l}`] = text[l - 1] ?? ''; }
    }));
    return out;
}

/** Opens `file` at `line` (from 1) in the first column, beside the widget. */
async function goTo(uri: vscode.Uri, file: string, line: number): Promise<void> {
    const at = new vscode.Position(Math.max(0, line - 1), 0);
    await vscode.window.showTextDocument(await locate(uri, file), { viewColumn: vscode.ViewColumn.One, selection: new vscode.Range(at, at) });
}

/** Opens the view of `plugin` (else the first) at `at` in a webview beside the editor. */
export async function openView(context: vscode.ExtensionContext, client: LanguageClient | undefined, uri?: vscode.Uri | string, at?: vscode.Position | { line: number; character: number }, plugin?: string, manage = false): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    // a code lens from the server passes its arguments as JSON
    const doc = uri ? await vscode.workspace.openTextDocument(typeof uri === 'string' ? vscode.Uri.parse(uri) : uri) : editor?.document;
    const pos = manage ? undefined : at ? new vscode.Position(at.line, at.character) : editor?.selection.active;
    if (!client || !doc || (!pos && !manage)) { return offline(!client); }
    // of the text the server is asked about: typing while it answers counts as a change
    const version = doc.version;
    let view: View | undefined;
    try {
        const all = await views(client, doc, pos, plugin);
        // a command's lens has no view of its own at the cursor: the plugin's manager
        view = all.find(v => v.plugin === plugin) ?? (plugin ? (await views(client, doc, undefined, plugin))[0] : all[0]);
    } catch {
        void vscode.window.showInformationMessage('satex: the server did not answer; try again once the analysis ends.');
        return;
    }
    if (!view) { void vscode.window.showInformationMessage('satex: no view here'); return; }
    const p = panel(context, 'view', view.title);
    p.webview.html = page(context, p.webview, ['lengths.js', 'snapshot.js', 'sketch.js', 'strokes.js', 'views.js', 'dialogs.js', 'bib.js'], `
const view = ${inlineJson(view)}, md = ${inlineJson(await rendered(view))}, text = ${inlineJson(doc.getText())}, lines = ${inlineJson(await lines(doc.uri, view))};
const title = Object.assign(document.createElement('h3'), { textContent: view.title }), box = document.createElement('div');
document.body.append(title, box);
const pending = new Map(); let next = 0;
addEventListener('message', (e) => { pending.get(e.data.id)?.(e.data); });
const print = (nodes) => new Promise((done, fail) => { const id = ++next; pending.set(id, (m) => { pending.delete(id); m.error ? fail(new Error(m.error)) : done(m.result); }); vscode.postMessage({ print: nodes, id }); });
// a manager's network request (DOI, dblp, Zotero): the extension host fetches, without the webview's limits
const fetchVia = (url, accept) => new Promise((done, fail) => { const id = ++next; pending.set(id, (m) => { pending.delete(id); m.error ? fail(new Error(m.error)) : done(m.result); }); vscode.postMessage({ fetch: { url, accept }, id }); });
// a place opens in the editor; captured, so it is sent before the view closes itself
addEventListener('click', (e) => { const a = e.target.closest?.('a.place'); if (a) { e.preventDefault(); vscode.postMessage({ open: { file: a.dataset.path, line: +a.dataset.line } }); } }, true);
satexViews.render(view, box, { apply: (edits) => vscode.postMessage({ edits }), insert: (t) => vscode.postMessage({ insert: t }), close: () => vscode.postMessage({ close: true }),
  text: () => text, snippet: (file, line) => lines[file + ':' + line], print, fetch: fetchVia, markdown: (s) => md[s] || s.replace(/[&<>]/g, (c) => '&#' + c.charCodeAt(0) + ';') });`,
    'h3 { margin: 0 0 .8rem; } .tv { max-width: 60rem; }');
    // the root's loads of the last snapshots printed: written with them
    let roots: RootLoad[] = [];
    // a view's edited snapshots, printed by the server (src/lsp/snapshot.rs)
    p.webview.onDidReceiveMessage(async (m: { edits?: Edits; insert?: string; open?: { file: string; line: number }; close?: boolean; print?: unknown[]; fetch?: { url: string; accept?: string }; id?: number }) => {
        if (m.fetch) {
            const reply = await fetch(m.fetch.url, { headers: m.fetch.accept ? { Accept: m.fetch.accept } : {} })
                .then(async r => ({ result: { status: r.status, type: r.headers.get('content-type') ?? '', text: await r.text() } }), (e: Error) => ({ error: e.message }));
            void p.webview.postMessage({ id: m.id, ...reply });
        } else if (m.print) {
            const reply = await client.sendRequest<{ roots?: RootLoad[] } | null>('satex/dialogApply', { textDocument: { uri: doc.uri.toString() }, kind: 'snapshot', nodes: m.print })
                .then(result => ({ result }), (e: Error) => ({ error: e.message }));
            roots = 'result' in reply ? reply.result?.roots ?? [] : [];
            void p.webview.postMessage({ id: m.id, ...reply });
        } else if (m.open) {
            await goTo(doc.uri, m.open.file, m.open.line).then(undefined, () => vscode.window.showWarningMessage(`SaTeX: ${m.open!.file} does not open.`));
        } else if (m.insert !== undefined) {
            // the webview has the focus: the cursor is the one its document's editor kept
            const into = vscode.window.visibleTextEditors.find(e => e.document.uri.toString() === doc.uri.toString());
            if (!into) { void vscode.window.showInformationMessage('SaTeX: open the file to insert into first.'); return; }
            const at = into.selection.active;
            if (await apply(doc.uri, [{ range: new vscode.Range(at, at), newText: m.insert }])) { p.dispose(); }
        } else if (m.close) { p.dispose();
        } else if (m.edits && await apply(doc.uri, m.edits, roots, version)) { p.dispose(); }
    });
}

/** The managers (`satex/view` without a position, each plugin with the `manage` feature) and what each lists. */
export const MANAGERS: Record<string, string> = { glossary: 'glossary', bibliography: 'bibliography', index: 'index', theorem: 'theorem-like environments', tagging: 'accessibility', information: 'document information' };

export async function manage(context: vscode.ExtensionContext, client: LanguageClient | undefined, pick?: string): Promise<void> {
    pick ??= (await vscode.window.showQuickPick(Object.entries(MANAGERS).map(([plugin, label]) => ({ label, plugin })), { placeHolder: 'Manage' }))?.plugin;
    if (pick) { await openView(context, client, undefined, undefined, pick, true); }
}
