// Small pure helpers of the commands that run the satex binary. No `vscode` import: unit tests load it.
import * as path from 'path';

/** A file's findings as `satex compile --format lsp` writes them. */
export interface BuildFile { uri: string; diagnostics: unknown[] }

/** The findings `stdout` holds, or undefined when it is no findings list (the build did not run). */
export function parseBuild(stdout: string): BuildFile[] | undefined {
    try {
        const files: unknown = JSON.parse(stdout);
        return Array.isArray(files) ? files as BuildFile[] : undefined;
    } catch { return undefined; }
}

/** Whether `file` is `dir` or below it: the files a build or trace of the project in `dir` reads. */
export function within(dir: string, file: string): boolean {
    const rel = path.relative(dir, file);
    return !rel.startsWith('..') && !path.isAbsolute(rel);
}
