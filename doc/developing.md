# Developing satex

Building, testing, debugging and documenting satex itself.
For using satex, see the [README](../README.md). For contribution guidelines (hooks, commit messages), see [CONTRIBUTING](../CONTRIBUTING.md).
For what satex computes and why, see [SEMANTICS](../SEMANTICS.md) and the [domains](wiki/domains.md) page.

## Setup

You need a Rust toolchain and a TeX distribution (TeX Live or MiKTeX). Most
tests analyze real LaTeX documents and skip themselves when `latex.ltx` cannot
be found. Check that `kpsewhich latex.ltx` prints a path.

Run once per clone:

```sh
scripts/setup-hooks.sh
```

## The code

This section is the map. [How SaTeX works](wiki/how-satex-works.md) explains what the run does. Here you learn where the code lives.

### The layers

SaTeX runs a document once and keeps the result in one value, an `Analysis`. Everything else only reads it.
So the code has four layers, from bottom to top:

| layer | directories | job |
| --- | --- | --- |
| settings and the world | `src/project`, `src/plugins`, `src/caches`, `src/knowledge`, `src/tlver`, `src/util` | `Config` (all of `satex.yaml`), the files on disk, detected defaults (the plugins: provider, platform, engine, output), stored runs, facts about TeX and TeX Live |
| the run | `src/engine`, `src/analysis` | the interpreter. It ends in an `Analysis`: the graph, the facts, the typeset text |
| readers of the run | `src/linter`, `src/queries`, `src/lsp` | lint rules, queries, the editor features. They never change the run |
| frontends | `src/cli`, `src/main.rs`, `src/bin` | commands, output formats, the server for the playground |

`src/engine` and `src/analysis` are one layer in two directories. `Machine` is the interpreter, defined in `src/analysis/machine*`.
`src/engine` holds its `impl Machine` blocks for primitives (`exec.rs`, `commands.rs`, `linebreak.rs`) and the concrete TeX objects (`tex.rs`: tokens, meanings, `Interner`). Expect them to name each other.
`src/analysis/graph.rs` is the dependency graph, `facts.rs` is what the run saw, `roles.rs` is the type of each command argument, and `budget.rs` bounds every run.

Two kinds of "plugin" exist, and they are unrelated.
`src/plugins` are environment plugins: what surrounds the document. `Plugins::resolve` picks them from `satex.yaml` and the document, and they sit in `analysis.plugins`.
`src/lsp/plugins` are type plugins: editor features triggered by the type of the lattice at the cursor ([types](wiki/types.md), [writing one](wiki/writing-type-plugins.md)).

The other directories:

- `src/oracle` and `src/bin/satex-oracle.rs` compare SaTeX with real `pdftex` runs.
- `src/bin/satex-doc` generates the documentation, `satex-playground` serves the site, `satex-vscode` builds the extension. `cargo playground` and `cargo vscode` are aliases for the last two.
- `tests/it` are the integration tests, `semantics/lean` the Lean model, `editors/` the VS Code and IntelliJ plugins, `doc/site` the website and playground, `vendor/` Lua.

### The data flow of one run

`satex lint -f doc.tex` does this:

1. `src/main.rs` parses the arguments (`src/cli/mod.rs` defines `Command`) and loads `Config` from every `satex.yaml` (`src/project/config.rs`).
2. `Machine::analyze` (`src/analysis/machine/start.rs`) asks the document cache (`src/caches/document.rs`). On a hit it returns the stored `Analysis` and executes nothing.
3. On a miss `Plugins::resolve` picks the plugins. Then `Machine::build` runs the document, once per round until the `.aux` files settle (`limits.build_runs`).
4. Each round loads the kernel format from `src/caches/format.rs`, or builds it from `latex.ltx` on the first run. Packages load from their own caches.
5. The machine reads tokens (`mouth`, `gullet`), expands macros and executes primitives (`src/engine/exec.rs`). Every step adds to the graph and the facts. An undecided test forks the path, and the arms join again at the `\fi`.
6. The `Analysis` comes back. `linter::lint` (`src/linter/mod.rs`) runs every `Rule` over it and returns `Record`s. A query does the same through `queries::query::run`.
7. `src/cli/render.rs` prints the records as text, JSON, CSV or for an editor.

`satex lsp` is the same path behind a different front. One engine thread owns the `Machine` state, which is not `Send`. Each edit marks the document dirty, and after `lsp.debounce_ms` of quiet the thread analyzes it again and answers hover, completion and code actions from the new `Analysis`.
`src/lsp` calls `cli::query::answer_request`, so a request the editor sends is the same JSON a `satex query --request` file holds.

As a library, `satex::analyze(source, path, &Config)` gives the `Analysis`, `satex::linter::lint(&analysis)` its findings. The example is in `src/lib.rs`.

### Where to add a feature

| you want | you add | notes |
| --- | --- | --- |
| a lint rule | a `Rule` in a `RULES` list under `src/linter`, and the list in `linter::all()` | the rule carries its code, category, explanation and fix. The lint table in the wiki is generated from it |
| a query | a variant of `Query` and an arm in `queries::query::run` (`src/queries/query.rs`), and an entry in `Query::ALL` | it returns `Record`s, so every output format works |
| a primitive | its `Primitive` in `src/engine/builtins.rs`, its effect in `exec.rs` or `commands.rs` | read exactly the operands TeX reads. `doc/primitive-facts.md` lists what the real engines register |
| an editor feature for a type | a `TypePlugin` in `src/lsp/plugins`, added to `PLUGINS` | one plugin, all editors |
| an environment default | a module in `src/plugins`, a field in `Plugins` and a setting in `Config` | detection first, `satex.yaml` overrides |
| a setting | a field in `Config` (`src/project/config.rs`) | its doc comment feeds the configuration page, and `satex-doc` writes `satex.schema.json` |
| a command | a variant of `Command` in `src/cli/mod.rs` and an arm in `src/main.rs` | keep logic in a reader, not in the command |

Every change to an abstract domain or a join also updates `doc/src/wiki/domains.md.in`. A bug gets an MWE test first (see Regression tests).

## Build profiles

| profile | command | use it for | rebuild after an edit |
| --- | --- | --- | --- |
| `fast` | `cargo build --profile fast` | experiments, local test runs | seconds |
| `ci` | `cargo build --profile ci` | what CI tests with | about a minute |
| `release` | `cargo build --release` | the shipped binary, timing | minutes (thin LTO, one codegen unit) |

`fast` is optimized like `release` but without link-time optimization, 32 codegen units, and incremental builds.
The binary is at `target/fast/satex`. Analysis runs about as fast as `release`, so measurements remain meaningful.
Use `release` only when a few percent matters.

`scripts/pgo.sh` builds the release binary with a profile of its own runs over `benches/docs.txt` (profile-guided optimization).
Its stack frames are larger, so raise the stack limit first: `ulimit -s 262144`.

Give parallel work its own target directory (`--target-dir target/<name>`) so running tests don't block builds and builds don't wait for each other's locks.

## Tests

```sh
cargo test --profile fast                            # everything
cargo test --profile fast --test it -- semantics::    # one module
cargo test --profile fast --test it -- latex::cloud   # tests whose name contains "cloud"
```

### Tiers

`scripts/test-tier.sh` builds once and runs the suite in tiers chosen by measured seconds:

| tier | runs | use it |
| --- | --- | --- |
| `changed` | the tests `tests/changed-map.txt` maps `git diff HEAD` and untracked files to (`tests/it/<m>.rs` to `<m>::`), last failures first, cheap before dear; a `src/` path without a rule adds `quick` | after every edit |
| `quick` | tests under 1 s, the cheapest test of every module, tests not measured yet | when nothing maps, or a broad check |
| `fast` | all but `tests/slow.txt` and `tests/known-red.txt`, plus the unit tests | before a commit |
| `slow` | `tests/slow.txt` | before a push |
| `reds` | each known red alone, says which turned green | after a root fix |
| `measure` | fast and slow with timings, rewrites `tests/times.txt` and `tests/slow.txt` | when tests were added or got slower |

```sh
scripts/test-tier.sh changed              # the edit loop: what the diff touches
FAIL_FAST=1 scripts/test-tier.sh changed  # stop after the first batch with a failure
scripts/test-tier.sh quick                # a broad cheap check
scripts/test-tier.sh fast latex:: join::  # only tests whose name contains a filter
scripts/test-tier.sh fast -- --nocapture  # libtest arguments after --
```

A filter that names no test fails, in `scripts/t.sh` too.
The tests run in parallel shards, `SHARDS` processes of `THREADS` threads, balanced by `tests/times.txt`.
Run the tier script itself outside a slot, or it runs all shards in its own.
All shards share the suite's caches in `target/scratch/test-cache`, so the kernel and every package are built once.
A shard killed by the OOM killer reruns its unfinished tests, then one at a time, and names what still does not finish.
`scripts/precommit.sh` runs `fast` and then `slow`.
Per edit run `changed`, before a commit `fast`, and for everything `scripts/regress.sh` (the full suite, `cargo test --profile fast --test it` alone also works).
Every tier run records its failures in `target/scratch/last-failed.txt`, and the next run starts with those tests.
`FAIL_FAST=1` (always with `changed`) runs the rest in a cheap and then a dear batch and stops after the first batch that fails.
Each failure is named on stderr the moment a shard reports it, with the seconds since the start.
With `FAIL_FAST=1` the first failure also stops the running batch, and that test is rerun alone so its message is printed.
Only `fast` builds the unit tests. The other tiers do not run them, and compiling the library a second time as a test crate doubles the rebuild after an edit.
After an interpreter change the first test that needs the kernel rebuilds it, which takes about a minute. The tests that do not need it run meanwhile.
Add a rule to `tests/changed-map.txt` when a `src/` directory has a smaller set of modules that covers it.
`scripts/t.sh` without arguments runs the integration tests of `fast` in one process, `TIER=all` adds the slow tests and `TIER=full` the known reds too (some run for hours).

A test that runs a list of documents one after the other splits into parts with `parts!` (`tests/it/main.rs`): `name::part_0` to `part_7` each take every eighth document and run side by side.
A filter by the old name still selects all parts.
A wall-clock bound in a test (a hang detector, a latency bound, a wait for another process) goes through `support::under_load` or `support::poll`, which stretch it by the machine's load per core.
A count of tries or a fixed bound fails on a loaded machine.

Integration tests live in `tests/it/<area>.rs`, one module per area, collected by `tests/it/main.rs` into a single `it` binary.
`cargo test` links one test binary and libtest schedules every test across all cores instead of running one binary per module sequentially.
CI splits the run into shards by module (`scripts/ci-test.sh`) to keep any one job under its time limit.

`compliance_matrix` fails on purpose while its ledger of known divergences
from TeX has entries. CI reports it without blocking.

### Regression tests

Every bug gets a minimal example (MWE) as a test in the module that covers its area.
Use `tests/it/latex.rs` for documents loading packages, `tests/it/semantics.rs` for primitives, `tests/it/counterexamples.rs` for soundness.
Keep examples anonymous: generic text, the `article` class, no names or paths from the original document.
`broken_gaps` and `document_gaps` in `tests/it/latex.rs` collect gaps a test can assert are absent.

### Older TeX Live

CI runs the suite on the current TeX Live and on TeX Live 2022 and 2019.
`tests/texlive.yaml` lists the local installations by year, and `TEXLIVE=<year>` runs against one: `TEXLIVE=2019 scripts/t.sh xref::` puts its binaries first on `PATH`.
`TEXLIVE` also takes an installation directory. `scripts/test-tier.sh` and `scripts/ci-test.sh` accept it too.
The same file lists tests that do not run on a TeX Live older than a given year, each with the feature that installation lacks.
A test that satex gets wrong on an old TeX Live is a bug. It stays red and is not listed there.

### One command for CI

`scripts/regress.sh` runs what CI runs: the 8 shards, `lib`, the quick modules and compliance, each through the known-red gate of `scripts/ci-test.sh`.

```sh
scripts/regress.sh                      # full, the source of truth
scripts/regress.sh --changed            # only the modules tests/changed-map.txt maps the changed files to
scripts/regress.sh budgets:: latex::x   # just these test filters
scripts/regress.sh --record             # full, then rewrite the two baselines
# options: --profile P (default ci)  --target-dir D  --jobs J  --shards N  --base REF
```

It prints the passed count, the known red tests, NEW failures, known reds that pass now, and exits 1 on a new failure. Two baselines catch what the known-red list hides:

- `tests/green-baseline.txt` lists tests that passed in the last recorded full run. A known-red test in it is reported as a REGRESSION, and so is a listing of one in `tests/known-red.txt`. Fix such a test and do not list it.
- `tests/steps-baseline.txt` holds the analysis steps of the document and budget tests (`documents::<id>/<main>`, `budgets::<name>`). A test whose steps grew over 20% is flagged as a warning. Tests append their count to `$SATEX_STEPS_LOG` through `support::record_steps`.

Record the baselines from a green full run when a change lowers steps or fixes tests on purpose. A path in `src/` that `tests/changed-map.txt` has no rule for runs the full mode.

### Memory

The test binary counts its allocations like `satex` does, and every test
config sets `limits.memory` and the hard ceiling (see `tests/it/support.rs`), so a
runaway test stops or aborts itself below the cgroup cap instead of taking the
machine's memory. For experiments, run
heavy commands in a capped cgroup that sits above satex's own limit:

```sh
systemd-run --user --scope -q -p MemoryMax=10G -p MemorySwapMax=0 cargo test --profile fast --test it
```

## Caches

The first run interprets the LaTeX kernel and stores it as a format in the cache directory.
Every package gets its own cache. Both are tied to the satex build, so the first run after a rebuild takes 20–30 seconds longer.
satex shows a progress bar to the terminal while the cache builds.

`SATEX_CACHE=<dir>` points a run at another cache directory, for example an
empty one to measure a cold start.

## Debugging an analysis

Collect evidence before changing code: which construct, path, and limit.

| question | command |
| --- | --- |
| Which gaps and limits did a run hit? | `satex query gaps -f doc.tex --stats` |
| Every diagnostic, machine-readable | `satex query diagnostics -f doc.tex --format json` |
| What happens step by step? | `satex -f doc.tex --format csv trace --include-internal` |
| Only some lines or steps | `satex trace --lines 10:20` or `--steps 1000:2000` |
| Why are paths kept apart, which loops keep growing? | `satex -vvvv query gaps -f doc.tex` |
| What does a macro look like to satex? | `satex explain <name> -f doc.tex` |
| Does a larger limit help? | `--set limits.<name>=<value>` |

`-v` flags stack, and each level adds to the one before. They print to stderr and never change the result.

| flag | adds |
| --- | --- |
| `-v` | files read, why a cache was or was not used, the build rounds |
| `-vv` | a progress line every 100000 tokens with the file, line and open macros, and the time of each phase |
| `-vvv` | a progress line every 1000 tokens, and why two runs or two states did not meet (checkpoints, caches) |
| `-vvvv` | the most detailed: cut and summarized calls, widenings, how many paths are live and where, the lines that take the most steps, and with `--stats` every line's cost |

`SATEX_WHY_APART=1` prints, each time the number of waiting paths reaches a new peak, what keeps those paths from joining. `--state` gives the same reasons per step.

A step in a trace carries a depth, so `satex trace --format json` and `jq` answer most questions without the stepper. The [stepper](wiki/queries.md#the-stepper) is the same data on a terminal.

To shrink a failing document, remove half and check if the gap stays, then repeat.
A package-level bug usually shrinks to a few lines, which become the regression test.

Keep traces and scratch files in `target/scratch/` (git ignores `target/`) and delete large traces when done.
Don't use `/tmp`: traces reach hundreds of megabytes.

Don't use `git stash`, `git checkout`, or `git reset` to compare with an older state.
Use a separate worktree instead:

```sh
git worktree add target/scratch/base HEAD
```

## Plugins

SaTeX has four plugin mechanisms. None has a shared trait. Each is a list of entries in one module, so a new plugin is one more line.

| Mechanism | What it does | Where | Add one by |
| --- | --- | --- | --- |
| Environment | Decides the provider, platform, engine, kernel, output, build system, tools and preloaded format before the document is read | `src/plugins/mod.rs`, `Plugins::resolve` (line 209) and the `read_*` methods | a module under `src/plugins/`, a `Kind` and a `Plugins` field, a `plugins.<name>` switch in `PluginSwitches` (`src/project/config.rs`) |
| Package augmentation | Lets one package veto or reword a lint finding | `src/plugins/augment/mod.rs`, `MODULES` (line 37) | a file with a `Module { package, review }` |
| Typesetting | Answers one language server request from the run's end state | `src/plugins/typeset/mod.rs`, `PLUGINS` (line 35) | a `Plugin { name, request, enabled, answer }` and a switch in `TypesetSwitches` |
| Doc convention | Mines a package's manual for what its commands do | `src/plugins/docs/mod.rs`, trait `DocPlugin` (line 62), `PLUGINS` (line 70) | a type that implements `mine` or `link` |

Editor plugins are a fifth, separate mechanism with a trait of its own: see [writing an editor plugin](wiki/writing-type-plugins.md).

An environment plugin runs once per run. `Plugins::resolve` takes configuration first, then build files, then the machine. The source is read afterwards (`Machine::read_plugins`, `src/analysis/machine/drive.rs:157`): build files per file, magic comments, shell escape, kernel. `Plugins::sources` records what decided each value, and `satex query plugins` prints it. A plugin switched off under `plugins:` in `satex.yaml` keeps its default and never reads the document.

## Documentation

Wiki pages in `doc/wiki/` and parts of the README are generated from templates in `doc/src/` and from the code (lint table, `limits` table, primitive coverage).

```sh
cargo run --profile fast --features doc --bin satex-doc              # regenerate
cargo run --profile fast --features doc --bin satex-doc -- --check   # CI: is everything current?
```

`satex-doc` runs the `satex` binary beside it.
`cargo run` builds only `satex-doc`, so `satex-doc` compares the source id both were built from and rebuilds a stale `satex` first.
Run outside cargo, or with `SATEX_DOC_BIN`, it refuses a stale binary instead.

Citations of TeX's sources name a section, as in `tex.web § 366`. Links point to a fixed upstream commit and line so they keep working when upstream changes.

```sh
satex-doc --refresh-citations   # resolve every citation against the current upstream
satex-doc --check-citations     # fail if a citation moved or no longer resolves
```

CI also checks every link in the documentation with
[lychee](https://lychee.cli.rs) (configured in `lychee.toml`).

Write the documentation in American English, in short sentences.

### The site and the playground

`.github/workflows/pages.yml` builds the site from scratch on every push to `main`.
`doc/site/build.py` does the work. It reads only the tree:

- The pages are the README, `SEMANTICS.md`, `doc/chktex-coverage.md`, this file and `doc/wiki/*.md`, rendered by pandoc into `doc/site/template.html`.
  The side navigation is `doc/wiki/_Sidebar.md`. The version comes from `Cargo.toml`.
- The logo is `doc/logo/logo.tex`, typeset and converted with `pdftocairo`, its white page removed. Page 3 is the wordmark.
  Pages 4 and 5 are the tagline's lines. The landing page sets them beside the wordmark, as page 2 does, and animates them. Page 6 is the plain name for the header and the favicon.
  In dark mode a CSS filter inverts the logo's lightness and keeps its hues.
- `doc/site/examples/*.tex` are the landing page's examples. `examples/commands.txt` names the command of each one that does not run `lint`.
  The build runs it with the native `satex` and shows the output as it is. The examples are also the playground's first files.
  `site.ts` colors them with the editor's tokenizer, CodeMirror's stex mode.
- `site.ts` holds the light/dark toggle (kept in `localStorage`) and the running table of contents of every page.
- The playground runs the `satex` binary itself, built for `wasm32-unknown-emscripten`.
  Emscripten compiles the vendored Lua. `.cargo/config.toml` holds the link flags.
- Its TeX files are what `satex query files` reports for each sample in `samples/`, once per kernel (pdfTeX, XeTeX, LuaTeX, plain TeX), copied into a `texmf.bundle`.
  The samples are then linted against that bundle alone with each kernel, and `satex cache export` packs the caches each one built.
  Built against the installation, the package caches would not serve the bundle: their key names the roots.
- pdfTeX's files, its caches and the samples are one gzip file. Each other kernel is a gzip file of what it adds, fetched when it is chosen.
  Every asset name carries its content hash, so browsers cache it for good.
- Further packages are a gzip file each: those `doc/site/packages.txt` names, then `cache.index.common` of satex.yaml.
  The build runs satex on a document loading each one, once per kernel, and keeps the files that kernel's download lacks.
  The playground fetches a package when a finding or a run says it is not in this installation, then starts over.
- Compile in the browser runs BusyTeX's pdfTeX on the core of TeX Live's basic tree. `play/texfiles` holds the pdfTeX files of the offered packages and every file an example's build reads: the build runs each example twice with the installation's pdfLaTeX and reads kpathsea's trace (`compile_reads`).
  It also holds the virtual font of every metric there, and the font map gains the installation's lines the release lacks.
  The page asks the site first, then TeXlyre's package server. What the trace looked up and TeX Live lacks (`tex.absent`, a metric's missing `.vf` too) is asked of nobody.
- The page also carries data from satex itself: `satex query --list`, the rules with their explanations (`satex lint --rules`, `satex lint --explain`),
  and `satex completions json` (the command tree, the config keys and the rule codes) for the argument line's completion.

In the browser, `doc/site/worker.ts` fetches the wasm and the bundle and imports the caches once.
Every run is a fresh instance over an in-memory file system, as a process would be.
The language server is one more instance that stays alive. Under Emscripten `satex lsp` has no threads and no stdio.
It sets up the engine and returns, and `src/lsp/wasm.rs` exports `satex_lsp`, which takes one JSON-RPC message and returns the replies.
`doc/site/playground.js` sends the edits, debounced, and asks for completion, hover, code actions and rename. The editor is CodeMirror 6, vendored as `doc/site/codemirror.js`.
The command line is the one way to act. `lint`, `explain`, `query` and the rest are runs. `rename` and `fix` are language server edits applied in the editor.
Plain `lint` runs only on Enter: the findings panel already shows the language server's.
F2, the context menu and Ctrl+click rename, explain and go to a definition. Alt+click shows the place in the PDF. A definition in a bundle file opens read-only.
The project's files are a tree left of the editor, the open ones are tabs, the command line and its output sit under the editor, the analysis is on the right.
A project is an example (`examples/projects.txt` names the files it reads besides itself) or an upload. One file is its root. Runs and the language server start there, so an `\input` file is analyzed with it.
The tree adds, renames and deletes files and makes another file the root. A rename also renames the `\input`, `\include` and `\bibliography` arguments that name the file.
Uploaded files join the open project. A folder or a zip is unpacked in the page and goes to `/work/upload`. A permalink is the project's changed files, the root, the open file, the arguments, the kernel and the selection, deflated into the URL's hash.
`doc/site/playground.yaml` is the satex.yaml of those runs.

`satex gui [DIR]` serves the same page on a project of the user's machine. Its server is `src/cli/gui`, which `cargo playground` shares: the static files, the compile endpoint and the page's manifest.
The manifest gets `local`, and `worker.ts` then runs `LocalEngine` instead of the wasm. It reads and saves the project's files through the server and sends each message to a native `satex lsp --lines` (`src/lsp/batch.rs`, the code `satex_lsp` runs too).
A newer text stops the run under way through `/__satex/lsp/cancel`, as the shared counter does for the wasm. `satex/analyze` names the file shown (`first`): it runs before the other documents with newer texts. A run's findings stream out when it ends, before the message's other runs. `satex gui --dev` serves `play.html`, the scripts and the styles from `doc/site`, so a page edit needs no site build.

`cargo playground` does all of it and serves the result at `http://127.0.0.1:8000/play/` (`--port`, `--out`). `--build-only` builds everything, then exits with the build's status, and leaves a running server alone. It builds with the incremental `playground` profile, so a rebuild after an edit takes seconds. `--release` builds what the published site ships. The last build serves at once while a new one builds. The new build replaces it in two steps. First it skips the slow steps (package caches, hover cards, manuals, the examples' results, showcase captures), which keep their last results (`build.py --fast`). Then it builds everything. The site's memos are keyed on their inputs: the analysis cache key, the reporting code for query output, and the language server for lint findings. A newer `cargo playground` stops the build under way and takes over the port.
To build and test it step by step you need the native and the wasm build, the
[Emscripten SDK](https://emscripten.org/docs/getting_started/downloads.html) (the version in the workflow), pandoc and pdftocairo:

```sh
cargo build --release
cargo build --release --target wasm32-unknown-emscripten --bin satex
python3 doc/site/build.py --satex target/release/satex --wasm target/wasm32-unknown-emscripten/release --out site-out
python3 -m http.server -d site-out 8000 &
node doc/site/test.mjs http://localhost:8000/   # lints every sample through the served playground, then asks the language server
```

Both builds must use the same profile: a cache is keyed on the build that wrote it.

The landing page's showcase images come from a served playground.
`doc/site/showcase/shots.json` lists each widget: its example, the steps that open it, the crop and the caption.
`node doc/site/showcase/capture.mjs http://127.0.0.1:8000/` takes each one in light and dark and writes AVIF, WebP and PNG to `doc/site/showcase/img`.
Entries marked `"server": true` (the PDF, the log and the landing page's typing demo) need the compile server of `cargo playground`. The site build starts `satex-playground --dev` on its output for them when that binary stands beside `--satex`. Else it keeps their last images: run `ONLY=pdf,runaway,typing node doc/site/showcase/capture.mjs http://127.0.0.1:8000/` while `cargo playground` serves.
Each entry gets `budget` ms (90 s by default, `shots.json`) for its steps, and a build runs two captures at a time.
It needs Chromium, ImageMagick, `avifenc` and `pngquant`.
`build.py` copies the images and sizes each one in the page.

The playground has two test suites. `node doc/site/views.test.mjs` runs the unit tests in `doc/site/tests` in seconds, with no browser.
`scripts/e2e.sh quick` runs the browser scenarios of `doc/site/e2e` against a dev server of its own on a port of 8472–8479, in about five minutes (`full` runs every scenario, `perf` the timing bounds).
Run both before a push that touches `doc/site`. The e2e suite is not in the pre-push hook or CI: it needs `cargo playground`'s build and its compile server. `doc/site/e2e/README.md` has the details and `doc/site/e2e/known-red.json` the known reds.

## Regression checks

Two local safeguards keep fixed problems from returning.

`tests/it/budgets.rs` holds step budgets for the kernel build and for documents that were once slow. Steps are tokens, never seconds. Each test fails at 20% above the value measured when the problem was fixed. When a change lowers a count on purpose, lower the constant too.

`scripts/regress-docs.sh` checks real documents. It reads a list of `.tex`, `.sty` or `.cls` paths from `${SATEX_REGRESS:-~/.config/satex/regress.list}`, one per line, with `#` comments. It runs `satex query diagnostics` and `satex lint` on each document, one at a time, under `systemd-run` with a 10G memory limit. It needs `jq` and a built `satex` (`SATEX` overrides the default `target/guard/fast/satex`).

```sh
scripts/regress-docs.sh --update   # record the baseline (regress.baseline, next to the list)
scripts/regress-docs.sh            # compare with it
```

The script prints every deterioration and exits non-zero. It reports a document that is newly incomplete (`budget-exhausted`, `stalled-loop`, `limit-reached`), a new diagnostic code or a higher count, a time more than 50% above the baseline, and a new lint finding or a higher count.

## Benchmarks

`scripts/bench.py` is the entry point for `satex lint` timings. `python3 scripts/bench.py --build` builds the release binary, runs the documents of `benches/docs.txt` under every kernel, and writes the entry for the current version to `doc/site/bench/data.json`. Entries of other versions stay.

Compare two binaries with `--ab`. It runs both on the documents of `benches/ab.txt`, or on the documents you name:

```sh
python3 scripts/bench.py --ab OLD NEW
python3 scripts/bench.py --ab OLD NEW --scenario edit gen:bigbuild-8   # rebuild after one edit
python3 scripts/bench.py --ab NEW NEW --args-new "--set cache.files=true"
```

A speedup counts only when the findings, steps, build runs and pages of both binaries agree. The verdict is the median of the paired CPU-time ratios with a 95 % bootstrap interval and a sign test. Wall time is shown but never compared. Fewer than six pairs cannot show a change.

- `--scenario build` measures a whole build with warm package caches. `edit` measures a rebuild after one changed comment line. `cold` empties the cache before every run.
- `gen:bigbuild-N` generates a document of N chapters with TikZ, biblatex, microtype, cleveref and varioref.
- `python3 scripts/bench_compile.py` compares `satex compile` with latexmk and the plain engine. It measures a cold build, a rebuild without changes and a rebuild after one changed word.

## Analysis internals

These notes explain behaviour a contributor must keep. The user-facing rules are in [SEMANTICS](../SEMANTICS.md).

- **Lua runtime.** A `\directlua` chunk runs in one Lua 5.3 state. The engine's Lua libraries are effects on the machine, and the rest of the standard library runs as stock Lua. A value SaTeX does not know is an unknown value. A truth test of it, a comparison, or passing it to the engine stops the run. A run that stopped at such a test runs again once per outcome, at most `lua.outcomes` times.
- **Keys from written files.** Each line a `\write` hands an opened file runs in a copy of the kernel state at `\begin{document}`. A line that defines `\r@k` or `\b@k` declares the key `k`. A `\citation` or `\bibcite` names a citation, and a `.bib` name is a bibliography. A key declared by a call in the document's own files (for example `\newglossaryentry{k}`) is declared the same way during the run.
- **Cache key.** Every cache is keyed on `cache_key` in `src/caches/format.rs`, a digest of the interpreter's source with comments and reporting code left out. An edit to what a cache holds changes the key, so no build reuses another build's cache. `satex cache export` and `satex cache import` move caches between machines.
- **Cache paths.** Stored paths are relative to a root tag (`$TEXMF-DIST`, `$TEXMF-LOCAL`, `$PROJECT`). A copied tree therefore reuses its caches.
- **TikZ split depth.** The split depth stays shallow on purpose. Deeper splits run pgfmath's parser over more unknown text and report more than a real run would.
