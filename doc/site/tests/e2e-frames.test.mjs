import assert from 'node:assert/strict';
import { test } from './harness.mjs';
import { analyse, overlayFaults } from '../e2e/engine.mjs';
import { judgeFrames, noticed } from '../e2e/kinds/frames.mjs';
import { judge } from '../e2e/kinds/swap.mjs';
import { beside } from '../e2e/kinds/motion.mjs';
import { user } from '../e2e/kinds/user.mjs';

/** 60 frames, 16 ms apart, each made by `make`; `bad(i)` says which ones show the fault. */
const film = (bad, make) => Array.from({ length: 60 }, (_, i) => ({ t: i * 16, ...make(!!bad(i)) }));
const short = (i) => i >= 10 && i < 18, long = (i) => i >= 10 && i < 30, atEnd = (i) => i >= 58;
const blinking = (i) => i >= 10 && i < 40 && i % 4 === 0;

test('a small fault counts once it stays, blinks, or remains at the end', () => {
  const count = (bad) => noticed(film(bad, (b) => ({ b })), (f) => f.b).length;
  assert.equal(count(short), 0);
  assert.equal(count(long), 20);
  assert.equal(count(blinking), 7);
  assert.equal(count(atEnd), 2);
});

test('typed text over other text for a moment passes, staying it fails', () => {
  const run = (bad) => judgeFrames(film(bad, (b) => ({ pages: [], over: b ? ['a-'] : [] })));
  assert.deepEqual(run(short), []);
  assert.equal(run(long).length, 1);
});

test('the echo: a passing double, overlap, overrun or lost caret is not seen, a lasting one is', () => {
  const row = (x, y) => ({ text: 'a', r: [x, y, 50, 12], fonts: [] });
  const run = (bad) => analyse(film(bad, (b) => ({
    keys: 1, imgs: [], caret: b ? null : [0, 0, 1, 12], scroll: 0, at: 0, visible: b ? 'XqXqX' : 'Xq',
    echoes: b ? [row(80, 0), row(80, 5)] : [row(0, 0)],
  })), [], { right: 100 }, null, 'Xq');
  const ok = run(short), bad = run(long);
  assert.deepEqual([ok.dup, ok.overlap, ok.past, ok.flicker], [0, 0, 0, 0]);
  assert.deepEqual([bad.dup, bad.overlap, bad.past, bad.flicker], [1, 7, 30, 20]);
});

test('column chips and stray drawings', () => {
  const run = (bad) => overlayFaults(film(bad, (b) => ({ chips: b ? 0 : 3, ovOp: b ? 0.5 : 1, stray: b ? 2 : 0 })));
  assert.deepEqual(run(short), { chips0: 0, minOv: 1, stray: 0 });
  assert.deepEqual(run((i) => i >= 10 && i < 30), { chips0: 20, minOv: 0.5, stray: 2 });
});

test('tints gone or dimmed over a swap', () => {
  const page = (l) => ({ n: 1, el: 1, gen: 0, drawn: true, op: 1, imgs: 1, layers: { tint: l } });
  const run = (bad, l) => judge(film(bad, (b) => ({ box: 1, scroll: 0, pages: [page(b ? l : [1, 1, 1])] })), {});
  for (const l of [[1, 0, 1], [1, 1, 0.5]]) {
    assert.deepEqual(run(short, l), []);
    assert.equal(run(long, l).length, 1);
  }
});

test('typed text drawn beside its row', () => {
  const run = (bad) => beside(film(bad, (b) => ({ texts: [['Q', [0, b ? 0 : 20, 5, b ? 10 : 30]]] })), 'Q', 15);
  assert.equal(run(short), undefined);
  assert.deepEqual(run(long), [0, 0, 5, 10]);
});

test("a click on a page word goes where the word rests, a quick user's where it was", async () => {
  const click = async (step) => {
    const pressed = [];
    // the pointer on the word moves the page 8 px
    let left = 100;
    const drv = { act: async () => {}, until: async () => true, rest: async () => {}, still: async () => null, text: async () => 't', health: async () => null, word: async () => [left, 0, left + 20, 10, 1, 'w', 1] };
    const p = {
      drv, errors: [], eval: async () => null, shot: async () => {},
      s: async (method, e) => {
        if (method === 'Performance.getMetrics') return { metrics: [{ name: 'TaskDuration', value: 0 }] };
        if (e.type === 'mouseMoved') left = 108;
      },
      mouse: async (x) => { pressed.push(x); },
    };
    const res = await user(p, { name: 'x', do: [{ pdf: 'w', at: 'mid', pause: 1, ...step }] });
    assert.deepEqual(res.fails, []);
    return pressed;
  };
  assert.deepEqual(await click({}), [118]);
  assert.deepEqual(await click({ soon: true }), [110]);
});

test('a blank page is a fault in its first frame, text over text is not', () => {
  const page = { n: 1, drawn: true, op: 1, imgs: 1 };
  const frames = (broken) => film((i) => i === 5, (b) => ({ pages: [page], ...(b && broken) }));
  assert.equal(judgeFrames(frames({ pages: [{ ...page, drawn: false }] })).length, 1);
  assert.equal(judgeFrames(frames({ pages: [{ ...page, op: 0.5 }] })).length, 1);
  assert.deepEqual(judgeFrames(frames({ over: [['-', 'word']] })), []);
});
