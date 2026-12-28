// The worker's answers in shared memory (worker.ts `answerInto`, site.ts `satexAnswers`): keys keep the page from its
// messages, not from these.
import assert from 'node:assert/strict';
import { loadModule } from '../load.mjs';
import { test } from './harness.mjs';

const { answerInto } = loadModule('./worker.js');
const COUNTS = 8, RING = 64;

test('answers come once each, in order', () => {
  const box = new SharedArrayBuffer(COUNTS + RING);
  assert.deepEqual(self.satexAnswers(box), []);
  assert.ok(answerInto(box, '{"id":1}') && answerInto(box, '{"id":2,"result":"größer"}'));
  assert.deepEqual(self.satexAnswers(box), [{ id: 1 }, { id: 2, result: 'größer' }]);
  assert.deepEqual(self.satexAnswers(box), []);
});

test('an answer without room is refused, one read makes room', () => {
  const box = new SharedArrayBuffer(COUNTS + RING), long = JSON.stringify('x'.repeat(RING / 2));
  assert.ok(answerInto(box, long));
  assert.ok(!answerInto(box, long));
  assert.equal(self.satexAnswers(box).length, 1);
  assert.ok(answerInto(box, long), 'round the end of the ring');
  assert.deepEqual(self.satexAnswers(box), ['x'.repeat(RING / 2)]);
});

test('the byte counts may wrap round', () => {
  const box = new SharedArrayBuffer(COUNTS + RING), end = 2 ** 31 - 3;
  new Int32Array(box, 0, 2).fill(end);
  assert.ok(answerInto(box, '{"id":7}'));
  assert.deepEqual(self.satexAnswers(box), [{ id: 7 }]);
});
