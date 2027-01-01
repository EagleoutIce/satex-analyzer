# Playground e2e suite

Browser tests of the playground, each scenario in a fresh headless Chromium context against `satex-playground --dev`, which serves `doc/site` from the sources. What a unit test can pin goes to `doc/site/tests` (`node doc/site/tests/run.mjs`).

## Run

```sh
cargo playground                                   # once: the server and target/site
scripts/e2e.sh quick|full|perf                     # push check, everything, timing bounds as failures
scripts/e2e.sh full --only caption,bold --repeat 3 # also --area math, --shard K/N, --out DIR
scripts/e2e.sh release --parts 7                   # clean build, full run side by side, stamp for scripts/release.sh
node doc/site/e2e/run.mjs --port 8472 --tier quick # with a server running
```

Environment: `CHROME`, `E2E_SERVER`, `E2E_SITE` (built site), `E2E_SITE_SRC` (a work copy's `doc/site`), `E2E_JOBS` (servers side by side, 2 where 12 GiB are free; one page takes 3 to 4 GB), `E2E_LIMIT_S`, `E2E_WARM_MS`, `E2E_SETTLE=1`, `E2E_DUMPFRAMES=1`. Results (`results.md`, `results.json`, screenshots, crash repros) go to `target/e2e/<tier>-<time>/`.

An uncaught error of the page fails the scenario it happens in, whatever its kind. A scenario red once is red (with `--parts` it runs once more alone, only to say whether the others caused it), and `FLAKY` (`--repeat` rounds that differ) fails the run. `known-red.json` lists known reds (`owner`, `why`, `since`, `match`); the fix removes its entry. A deployment waits for the tier `gate` (`scripts/ci-gate.py`).

## Write a scenario

Add it to the area's file in `scenarios/`, with a `steps` line that says what is done and the bug it pins; run it with `--only name --repeat 3`. It joins `TIERS.quick` only when a push must not break it. Words and elements are targets, waits are conditions, both data for `probe.js`: no code goes to the page. The field lists are at the top of `scenarios/sources.mjs` and in each kind.

Waiting:
- **rest** is one condition (`../quiet.mjs` `still`, plus two equal frames): no run, check, request or PDF build going on, due or queued, no page left to draw, no animation. Every step without `until` ends at it (`step.rest: false` opts out); kinds call `rest(p)` or `still(p)` of `engine.mjs`. A failure names what is still coming.
- **events** while a build runs: `{ mark: 'builds' }`, then `event(p, 'buildStarted' | 'buildLanded' | 'echo')`.
- **time** only where time is what is tested: `quietFor(p, ms, what, condition)` or the step `{ quiet: ms, not: condition }`. It throws without the condition. The rhythm of the input itself (gaps between keys or mouse moves, a press held, a hover dwell) is `pace(ms)`, at most 200 ms.

Not allowed: a `sleep(N)`, `wait: N` or timer of one's own (`tests/e2e-waits.test.mjs` lists the few allowed; poll with `poll`, in the page `satexPoll`), a second run of a failed scenario, a looser check or tolerance, a new known red to get green, a browser of one's own (use `lib.mjs`).

## Files

`run.mjs` runner · `engine.mjs` the PDF and Typeset kinds · `kinds/` the others · `scenarios/` by area, tiers in `index.mjs` · `lib.mjs` browser and page · `page.mjs` steps (also `showcase/`) · `probe.js` their page side · `guard.mjs` hangs and crashes · `smoke.mjs`, `crash.mjs` the wasm without a browser · `fuzz/` glitch fuzzer.
