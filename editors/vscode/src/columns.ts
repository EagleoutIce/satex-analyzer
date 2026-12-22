// Pure helpers (no `vscode` import) for what the CLI is told: files on disk and columns.
import * as path from 'path';

/** Only a `file:` document has a path satex can read; `untitled:` and virtual ones do not. */
export const onDisk = (uri: { scheme: string }): boolean => uri.scheme === 'file';

/** The 1-based code point column satex counts, for a 0-based UTF-16 `character` of `lineText`. */
export const codePointColumn = (lineText: string, character: number): number => Array.from(lineText.slice(0, character)).length + 1;

/** The 0-based UTF-16 `character`, for a 1-based code point column satex reports. Without the line text, the column as is. */
export function utf16Character(lineText: string | undefined, column: number): number {
    const col = Math.max(0, column - 1);
    return lineText === undefined ? col : Array.from(lineText).slice(0, col).join('').length;
}

/** `satex.rootFile` made absolute: against the workspace folder, else the active document's folder, never the host's cwd. */
export function resolveRoot(configured: string | undefined, folder: string | undefined, docPath: string): string {
    return configured ? path.resolve(folder ?? path.dirname(docPath), configured) : docPath;
}
