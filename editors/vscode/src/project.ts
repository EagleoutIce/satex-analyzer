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

/** The lines of `satex/caches` for a reader: the caches first, then the run's size, its limits and slowest files.
 * The per-line and per-rule counts are for the playground's charts. */
export function cacheRows(lines: string[]): string[] {
    const rows = lines.filter(l => !/^(heat|line|rule) /.test(l)).map(l => {
        const slow = /^slow (\d+) (\d+) (.*)$/.exec(l);
        return slow ? `slow file ${path.basename(slow[3])}: ${(Number(slow[1]) / 1000).toFixed(2)} s, ${slow[2]} % of the time` : l.replace(/^limit /, 'limit reached: ');
    });
    const cache = (l: string) => l.startsWith('cache ');
    return [...rows.filter(cache), ...rows.filter(l => !cache(l))];
}

/** Whether `file` is `dir` or below it: the files a build or trace of the project in `dir` reads. */
export function within(dir: string, file: string): boolean {
    const rel = path.relative(dir, file);
    return !rel.startsWith('..') && !path.isAbsolute(rel);
}
