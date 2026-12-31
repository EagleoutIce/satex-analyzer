# Playground e2e suite

Browser tests of the playground: typing in the PDF and Typeset views, clicks, math, widgets, completion, double clicks, the footer, the follow mark, page colours, TikZ menus and crash recovery. Each scenario runs in a fresh headless Chromium context against `satex-playground --dev`, which serves `doc/site` from the sources.

The unit tests without a browser live in `doc/site/tests` (`node doc/site/views.test.mjs`). A behavior that a unit test can pin goes there. A scenario here checks what needs the page: the frames drawn, the caret on screen, a build landing, the worker.

## Running

```sh
cargo playground                  # once: builds target/playground/satex-playground and target/site
scripts/e2e.sh quick              # the push check, about 8 min
scripts/e2e.sh full               # every scenario
scripts/e2e.sh perf               # timing bounds as failures
scripts/e2e.sh release            # builds, runs full, stamps the tree for scripts/release.sh
scripts/e2e.sh full --area math,clicks
scripts/e2e.sh full --only caption,bold --repeat 3
```

`scripts/e2e.sh` starts a server on the first free port of 8472–8479, waits until it answers, runs `run.mjs` and stops the server by its PID. Where 12 GiB are free for the job it starts two servers (`E2E_JOBS`), each with a browser of its own, and shares the scenarios out between them, the dearest first by the last run's seconds (`target/e2e/times.json`). On one server a build one page asks for can stop another page's, and only the newest builds are kept. `perf` always uses one. A slot of `lock2.sh` is capped at 9G, which holds one page: `CAP_MEM=14G target/scratch/lock2.sh scripts/e2e.sh quick` runs two. Only the kinds in `run.mjs` `SIDE_BY_SIDE` run beside others, the rest alone afterwards.

A deployment waits for the tier `gate`: every scenario but those that measure speed (`timing`), which the daily run has (`nightly`). It must not make the live site worse (`scripts/ci-gate.py`): it is stopped by a scenario that passes on the live site (its `e2e.json`) and fails on the new one, or by one marked `alive` (the site does not work at all). Anything else red is deployed and turns the run red. A scenario whose verdict rests on generated data names it in `data` (`symbols`, `manuals:PACKAGE`, `database`, checked by `data.mjs`): when it fails with that data gone, that is its first line.

With a server already running, call the runner directly:

```sh
node doc/site/e2e/run.mjs --port 8472 --tier quick
```

| option | meaning |
|---|---|
| `--tier quick\|full\|perf` | which scenarios (`scenarios/index.mjs` `TIERS`), default quick |
| `--only a,b` | these scenarios, whatever the tier |
| `--area a,b` | the scenarios of these areas (file names in `scenarios/`) |
| `--again` | what failed runs once more, alone, at the end: it fails the run only if it fails twice, else it is `FLAKY` and a warning (the Pages workflow) |
| `--shard K/N` | every N-th of the scenarios picked, from the K-th |
| `--repeat N` | N rounds; a scenario that passes in one and fails in another is `FLAKY` |
| `--out DIR` | the run's directory, default `target/e2e/<tier>-<time>/` |
| `--port N[,M…]`, `--url U` | the server, default `http://127.0.0.1:8472/play/`; several ports share the scenarios |

| environment | meaning |
|---|---|
| `CHROME` | the browser binary, else `chromium`, `google-chrome` or rod's download |
| `E2E_SERVER` | the server binary for `scripts/e2e.sh`, default `target/playground/satex-playground` |
| `E2E_SITE` | the built site `scripts/e2e.sh` checks (`smoke.mjs`) and serves, default `target/site` |
| `E2E_JOBS` | how many servers and browsers `scripts/e2e.sh` runs side by side, default 2 where 12 GiB are free for the job, else 1 |
| `E2E_LIMIT_S` | the longest one scenario may take, default 300 in quick, else 1800. At the limit the run names the scenario, ends and exits 1 |
| `E2E_SETTLE=1` | typing scenarios wait for the first run to end before the click |
| `E2E_SITE_SRC` | serve the page's own scripts and style from this `doc/site` (a work copy's), the rest from the server |
| `E2E_WARM_MS` | how long to wait for a fresh server to build its TeX caches, default 30 min |
| `E2E_DUMPFRAMES=1` | typing scenarios write their frames, boxes and words as JSON |

Each run writes `results.md`, `results.json` (with each page error's stack, `pageErrors`, and the first console warnings, `console`), a screenshot per failure and, when the language server stopped, a crash repro (`crash/<scenario>/`: every text sent, the timeline, the worker log) into its own directory. Runs side by side never share a directory or a browser profile.

## Tiers

- `quick`: one scenario for each fault a user reported (`run.mjs` checks it) and a few behaviors no report covers, within about eight minutes.
- `first-visit` (an area, in `quick` but for the search of `\draw` until the package data has it): the gate of a newcomer's visit, `--area first-visit`. The landing page, the playground and the database at 1280 and 390 px, light and dark, from an empty cache. Each step has a time limit (`kinds/first-visit.mjs`), and a visit has no page error, console error, failed request or main-thread task over 200 ms. The command line and the language server have theirs in `tests/it/first_visit.rs`.
- `full`: every scenario. Timing bounds are reported beside a pass but fail nothing.
- `perf`: the typing scenarios whose timing bounds fail there: echo draw p95 ≤ 8 ms, the last key in the source ≤ 200 ms. The book (`book-300-pages`): a key ≤ 100 ms and a frame ≤ 250 ms while it is analyzed, built and scrolled. Machine load moves these, so they are their own tier and never a correctness failure.

## Results

| status | meaning |
|---|---|
| `pass` | every check held |
| `FAIL` | a check failed; the run exits 1 |
| `FLAKY` | passed and failed across `--repeat` rounds; the run exits 1, not with `--again` |
| `known-red` | failed and is listed in `known-red.json`; the run still exits 0 |
| `green-known` | passed but is listed in `known-red.json`: remove the entry |

`known-red.json` is the ledger of reds the suite knows: `{ "name": { "owner": "…", "why": "…", "since": "YYYY-MM-DD", "match": "regex" } }`. `match` names the root's symptom: only failures it matches are known, any other failure of that scenario is a `FAIL`. A red scenario gets an entry with an owner, never a skip. The fix removes the entry in the same patch.

## Layout

| file | what |
|---|---|
| `lib.mjs` | the browser over the DevTools protocol, a page per scenario, the in-page frame sampler and draw recorders |
| `page.mjs` | the drivers' one step vocabulary (also `showcase/capture.mjs`): mouse, keys, drags, uploads as a person makes them; targets, conditions and actions as data |
| `probe.js` | the page side of `page.mjs`, injected before the page's scripts, never shipped: the only thing the page is asked is `satexTest.run(<JSON>)`; words come from one index per build (playground.js `satexPdfWordIndex`) |
| `engine.mjs` | the scenario kinds of the PDF and Typeset views: `type` (default), `click`, `tint`, `ts`, `select`, `col`, `forest`, `shift`, `complete`, `dbl`, `bare` |
| `crash.mjs` | no browser: the crash shapes of `tests/it/crash.rs` on the wasm build under node (`SATEX_CRASH_SHAPES=DIR scripts/t.sh crash::hostile`, then `node doc/site/e2e/crash.mjs target/site/play DIR`). Exit 1 on a stack overflow, an abort or a panic |
| `kinds/*.mjs` | `foot`, `echo`, `paper`, `follow`, `tikz`, `crash`, `user` (a person's actions as a list, invariants after each: scenarios/user.mjs), `big` (a generated book of hundreds of pages: keys while it is analyzed, the build landing, layers and images only near the view, a scroll, a dropped build that frees the server: scenarios/big.mjs), `offline` (every example analyzed and built by the browser's pdfTeX, the compile server blocked: no request leaves the site: scenarios/cold-start.mjs), `swap` (a build's pages replacing the shown ones under the keys, every frame sampled: no page blank, dimmed or made anew, no older build after a newer one, no scroll, no layer gone or dimmed, also across a build that gives no PDF: scenarios/swap.mjs), `layout` (one page of every kind at four widths in both schemes: no sideways scroll, no overlapping text, the items of a row on one centre within 1.5 px, every image drawn: scenarios/layout.mjs), `shown` (words typed in each kind of place: every word the preview shows against the build that lands, by position, a table per scenario in `shown-<name>.md`: scenarios/shown.mjs) |
| `kinds/frames.mjs` | what no frame of a moving page may show (blank, dimmed, two builds on one page, typed text over text), one judge for `swap` and `motion` (a person's edit, the pages sampled every frame: scenarios/motion.mjs) |
| `smoke.mjs` | no browser: the built wasm must find one undefined command. `scripts/e2e.sh` runs it first and runs no scenario when it fails |
| `guard.mjs` | what ends a scenario early: a stopped analyzer, a crashed tab, the limit |
| `scenarios/<area>.mjs` | the scenarios of one area; `sources.mjs` the documents they share |
| `scenarios/index.mjs` | all areas, the tiers, unique names |
| `fixtures/titles/` | title pages of ten classes |
| `run.mjs` | the runner |
| `fuzz/` | the seeded glitch fuzzer of Type mode: `node doc/site/e2e/fuzz/run.mjs --port N --seeds 1-5 [--docs hello,markup] [--views pdf,ts] [--min]` prints each failure's step list (`--replay` replays it); the shrunk lists live in `scenarios/fuzz.mjs` |

A typing scenario names the word to click, where the caret must land in the source, the keys and what must hold after: the source, the final caret, the echo's font and rows, no duplicated or stray echo text, no caret jump without a key. The field list is at the top of `scenarios/sources.mjs` and in each kind's comment.

## Robustness rules

- No code goes to the page: a step names a target (`{ word: 'fast.', fx: .95 }`, `{ sel, starts: 'Insert' }`, `{ src: '\\begin{table}', k: 2 }`), a condition (`'quiet'`, `{ srcMatch }`, `{ word }`) or an action (`{ press }`, `{ replace: [from, to] }`) as data, and `probe.js` answers it. A scenario's word is a word target too (`is('here.')`, `{ word: 'n', after: 'of' }`). A new need is a new verb in `probe.js`, listed in its head comment.
- `p.eval` stays only for the frame sampler's and the measuring kinds' in-page probes not yet moved to `probe.js` (land-02 report lists them by file).

- Wait on readiness, never on time alone: `#play-status[data-done=ready]`, `satexHealth()` (busy, running, due, queued, recovering, as `../quiet.mjs`), a new build's image, a page word. A fixed sleep only lets a frame or a transition pass after such a wait.
- Typing delays come from a seeded generator reset per scenario, so a scenario types the same keys at the same pace whatever ran before it.
- `/__dev/events` is blocked: an edit to the sources by someone else never reloads a running scenario. The sources are still read live, so a run tests the working tree as it is at that moment.
- A fresh browser context per scenario: no caret, cache, edited file or stopped server leaks into the next one.
- Every typing scenario counts what each draw asks of the browser (`info.drawAsked`: layouts forced, places read, texts measured, page images drawn from) and fails when keys wait for a layout or a page image's decoding: counts hold on a loaded machine, milliseconds do not.
- Bounds tolerate load: waits are long (a cold kernel cache takes minutes), timing bounds live in the perf tier.
- Every frame of every scenario checks that no overlay shows over a page whose image is not drawn.
- The `swap` scenarios sample every frame while builds land under typed keys (`kinds/swap.mjs` `judge`); `E2E_DUMPFRAMES=1` writes their frames and a screenshot every 100 ms.
- A stop of the analyzer (`satexCrashes()`) ends the scenario within about a second and is its failure, also when every check held. The `crash` kind, which stops it on purpose, is left out.
- A crashed tab fails its scenario at once ("the tab crashed"). A page takes 3 to 4 GB, and in a job with a memory cap the kernel kills it at the cap.
- A page whose renderer froze answers nothing, and no DevTools command has a time limit: `guard.mjs` limits the scenario as a whole.
- A failure says what was expected, what was seen and where (source offsets with context, client px), with a screenshot.

## Adding a scenario

Put it into the area's file in `scenarios/`, with a `steps` line that says what is clicked and typed and the bug it pins. Run it alone with `--only name --repeat 3`. Add it to `TIERS.quick` only when it guards a behavior a push must not break and it is not flaky. Two scenarios that differ only in the word clicked or the keys typed are one scenario: keep the one closer to the reported bug. Rewrite rules (TikZ options, tables, forest) belong in the unit tests; here one action per menu kind and code path.

## CI

The Pages workflow runs `quick` on every push to main, in four shards (`--shard K/4`) on the site it just built, and deploys only when they are green. A failed shard uploads its results and screenshots.

## Release

`scripts/e2e.sh release` builds the playground from a clean work copy, runs `full` and stamps the tree when it is green (`scripts/e2e-stamp.sh`). `scripts/release.sh` and `scripts/release-tag.sh` refuse a tree without the stamp.

## Reported faults

`tests/reports.yaml` lists every fault a user reported, with the scenarios (`e2e:`) and Rust tests (`it:`) that pin it. For those scenarios `known-red.json` excuses a failure only when its entry has `accepted`, the day the maintainer took that fault, and a `match`. `tests/it/reports.rs` stays red for each such entry until the fault is fixed.
