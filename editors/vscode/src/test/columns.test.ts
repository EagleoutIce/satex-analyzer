import { test } from 'node:test';
import * as assert from 'node:assert/strict';
import { codePointColumn, onDisk, resolveRoot, utf16Character } from '../columns';

/** satex counts code points, VS Code UTF-16 units: an astral char before the token shifted the injection by one. */
test('columns convert between UTF-16 and code points', () => {
    const line = '𝔸\\foo';
    assert.equal(codePointColumn(line, 2), 2);
    assert.equal(utf16Character(line, 2), 2);
    assert.equal(utf16Character(line, 3), 3);
    assert.equal(codePointColumn('ab', 1), 2);
    assert.equal(utf16Character(undefined, 3), 2);
});

/** An `Untitled-1` document has no file: passing it to the CLI gave "trace failed" with no hint to save. */
test('only file: documents are on disk', () => {
    assert.equal(onDisk({ scheme: 'file' }), true);
    assert.equal(onDisk({ scheme: 'untitled' }), false);
});

/** A relative `satex.rootFile` without a workspace folder resolved against the extension host's cwd. */
test('a relative root file resolves beside the document without a workspace folder', () => {
    assert.equal(resolveRoot('main.tex', undefined, '/d/sub/x.tex'), '/d/sub/main.tex');
    assert.equal(resolveRoot('main.tex', '/w', '/d/sub/x.tex'), '/w/main.tex');
    assert.equal(resolveRoot('', '/w', '/d/x.tex'), '/d/x.tex');
});
