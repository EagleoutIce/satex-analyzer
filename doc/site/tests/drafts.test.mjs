import assert from 'node:assert/strict';
import { test } from './harness.mjs';

const D = self.satexDialogs;
const storage = (quota = Infinity) => {
  const m = new Map();
  globalThis.localStorage = {
    getItem: (k) => m.get(k) ?? null, removeItem: (k) => { m.delete(k); }, key: (i) => [...m.keys()][i] ?? null, get length() { return m.size; },
    setItem: (k, v) => { if ([...m].reduce((n, [x, y]) => n + (x === k ? 0 : y.length), v.length) > quota) throw new Error('QuotaExceededError'); m.set(k, String(v)); },
  };
  return m;
};
const tab = (id = '') => { const t = D.drafts('b1'); t.track(id); return t; };

test('an idle tab that closes keeps the other tab\'s drafts', () => {
  storage();
  const a = tab(), b = tab();
  assert.ok(a.save({ 't:a.tex': 'mine' }));
  b.save({});
  assert.equal(a.read().texts['a.tex'], 'mine');
});

test('two tabs editing different files both keep theirs', () => {
  storage();
  const a = tab(), b = tab();
  a.save({ 't:a.tex': 'A' });
  b.save({ 't:b.tex': 'B' });
  a.save({ 't:a.tex': 'A2' });
  assert.deepEqual(a.read().texts, { 'a.tex': 'A2', 'b.tex': 'B' });
});

test('a tab takes what another tab changed, not what it changed itself', () => {
  storage();
  const a = tab(), b = tab();
  a.save({ 't:a.tex': 'A', 't:c.tex': 'C', 'l:ex.tex': ['ex.tex'] });
  b.track('');
  b.save({ 't:a.tex': 'A', 't:c.tex': 'C', 'l:ex.tex': ['ex.tex'], 't:b.tex': 'B' });
  b.save({ 't:a.tex': 'A', 't:b.tex': 'B', 'l:ex.tex': ['ex.tex'] });
  assert.deepEqual(a.take({ 't:a.tex': 'A local', 't:c.tex': 'C', 'l:ex.tex': ['ex.tex'] }), { 't:b.tex': 'B', 't:c.tex': undefined });
  a.save({ 't:a.tex': 'A', 't:b.tex': 'B', 'l:ex.tex': ['ex.tex'] });
  assert.deepEqual(a.read().texts, { 'a.tex': 'A', 'b.tex': 'B' });
});

test('a list edited in place is still seen as changed', () => {
  storage();
  const a = tab(), list = ['ex.tex'];
  a.save({ 'l:ex.tex': list });
  list.push('new.tex');
  a.save({ 'l:ex.tex': list, 't:new.tex': '' });
  assert.deepEqual(a.read().lists['ex.tex'], ['ex.tex', 'new.tex']);
});

test('an upload is kept beside the examples and back after a reload', () => {
  storage();
  const ex = tab(), up = D.drafts('b1');
  ex.save({ 't:a.tex': 'A' });
  up.track('u1', {});
  up.save({ 't:main.tex': 'M', 't:ch.tex': 'C' }, 'main.tex');
  const again = tab('u1');
  assert.deepEqual(again.flat(again.read(), 'u1'), { 't:main.tex': 'M', 't:ch.tex': 'C' });
  assert.equal(again.read().upload.root, 'main.tex');
  assert.equal(again.read().texts['a.tex'], 'A');
  const other = D.drafts('b1');
  other.track('u2', {});
  other.save({ 't:x.tex': 'X' }, 'x.tex');
  again.save({ 't:main.tex': 'M2', 't:ch.tex': 'C' }, 'main.tex');
  assert.deepEqual(again.read().upload.texts, { 'main.tex': 'M2', 'ch.tex': 'C' });
  again.drop('u1');
  assert.equal(again.read().upload, undefined);
});

test('a full storage is reported and marks the kept copy older', () => {
  storage(200);
  const a = tab();
  assert.ok(a.save({ 't:a.tex': 'short' }));
  assert.equal(a.save({ 't:a.tex': 'x'.repeat(500) }), false);
  assert.deepEqual(a.read().stale, ['a.tex']);
  assert.equal(a.read().texts['a.tex'], 'short');
  assert.ok(a.save({ 't:a.tex': 'fits' }));
  assert.equal(a.read().stale, undefined);
});

test('a shared link replaces exactly the edited files it sets otherwise', () => {
  const samples = { 'ex.tex': 'E', 'ch.tex': 'C', 'ap.tex': 'P' }, shipped = ['ex.tex', 'ch.tex', 'ap.tex'];
  const texts = { 'ex.tex': 'E mine', 'ch.tex': 'C mine', 'ap.tex': 'P', 'add.tex': 'mine' };
  const had = [...shipped, 'add.tex'];
  const loss = D.linkLoss(texts, had, shipped, samples, { p: { 'ex.tex': 'E mine', 'ap.tex': 'P theirs' }, l: shipped });
  assert.deepEqual(loss, ['ch.tex', 'add.tex']);
  assert.deepEqual(D.linkLoss(samples, shipped, shipped, samples, { p: { 'ex.tex': 'X' } }), []);
});
