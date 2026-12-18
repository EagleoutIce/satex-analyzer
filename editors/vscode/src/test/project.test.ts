import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { parseBuild, within } from '../project';

/**
 * Intuition: an empty list means "no findings", so output that is no list must not become one.
 * Bug pinned: a build that crashed printed no JSON and the editor showed a clean Problems view.
 */
test('build output that is no findings list is told apart from an empty list', () => {
    assert.deepEqual(parseBuild('[]'), []);
    assert.equal(parseBuild(''), undefined);
    assert.equal(parseBuild('error: no such flag'), undefined);
    assert.equal(parseBuild('{"a":1}'), undefined);
});

/**
 * Intuition: a build reads the project's files only. Bug pinned: saving before a run must not
 * write other dirty files of the window behind the user's back.
 */
test('only files of the project directory count as its files', () => {
    assert.ok(within('/p', '/p/main.tex') && within('/p', '/p/sec/a.tex') && within('/p', '/p'));
    assert.ok(!within('/p', '/q/a.tex') && !within('/p', '/p/../q/a.tex') && !within('/p', '/pp/a.tex'));
});
