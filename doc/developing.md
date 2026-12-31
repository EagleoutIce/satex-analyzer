# Developing SaTeX

How do you build, test and change SaTeX? This page goes in that order.
[CONTRIBUTING](../CONTRIBUTING.md) has the rules for hooks and commit messages, the [README](../README.md) how to use SaTeX.

## Setup

You need a Rust toolchain (1.95 or newer) and a TeX distribution (TeX Live or MiKTeX). Most
tests analyze real LaTeX documents, so check that `kpsewhich latex.ltx` prints a path. Without it, plain
`cargo test` skips those tests, and the test scripts below fail them.

Once per clone, point git at the hooks in `.githooks`:

```sh
scripts/setup-hooks.sh
```

`commit-msg` checks the message, `pre-commit` the staged files, and `pre-push` formatting and clippy, and for
`main` that `scripts/ci-local.sh` passed.

## Build profiles

The profile decides how long you wait after an edit and how fast the program runs.

| profile | command | use it for | rebuild after an edit |
| --- | --- | --- | --- |
| `fast` | `cargo build --profile fast` | experiments, local test runs | seconds |
| `edit` | `cargo build --profile edit` | the `changed` test tier: `fast` without any link-time optimization | a sixth of the CPU time of `fast` |
| `ci` | `cargo build --profile ci` | what CI tests with | about a minute |
| `release` | `cargo build --release` | the shipped binary, timing | minutes (thin LTO, one codegen unit) |

`fast` is optimized like `release` but without link-time optimization across crates, with 256 codegen units, and incremental.
The binary is at `target/fast/satex`. Use `release` when you measure time.

`scripts/pgo.sh` builds the release binary with a profile of its own runs over `benches/docs.txt` (profile-guided optimization).
Its stack frames are larger, so raise the stack limit first: `ulimit -s 262144`.

Give parallel work its own target directory (`--target-dir target/<name>`) so running tests don't block builds and builds don't wait for each other's locks.
Or use a git worktree: its first `scripts/t.sh` copies the `target/edit` that another worktree built last, so only the files that differ compile.
For that, `bwrap` shows each worktree to the build and the tests as `target/worktree` of the main checkout. `ONE_PATH=0` turns this off.
`BUILD_ONLY=it scripts/t.sh` only builds, `target/edit/satex` too. A plain `cargo build --profile edit` there works, but compiles changed crates in full.

## Tests

After an edit, run the tests that your diff touches. Before a commit run `fast`, before a push `slow` too:

```sh
scripts/test-tier.sh changed              # after an edit
FAIL_FAST=1 scripts/test-tier.sh changed  # stop at the first failing batch
scripts/precommit.sh                      # fast, then slow
scripts/test-tier.sh fast latex:: join::  # only tests whose name contains latex:: or join::
scripts/test-tier.sh fast -- --nocapture  # libtest arguments after --
```

A filter that names no test fails. Plain `cargo test` also works, but runs the slow tests and the known reds
with everything else, which takes hours:

```sh
cargo test --profile fast --test it -- semantics::    # one module
cargo test --profile fast --test it -- latex::cloud   # tests whose name contains "cloud"
```

Before a push to `main` run `scripts/ci-local.sh`. It tests your last commit in CI's Linux image, with CI's TeX
Live and build profile. A pass holds until a file the Rust jobs read changes.

### Tiers

`scripts/test-tier.sh TIER` builds once and runs the tests of one tier, chosen by their measured seconds:

| tier | runs | use it |
| --- | --- | --- |
| `smoke` | like `quick`, but only measured tests under 0.3 s | the shortest check |
| `changed` | the tests that most likely notice your change, the likeliest per second first. It gives a first verdict after a minute of tests, goes on, and says how many it left out | after every edit |
| `coverage` | the `fast` tests one by one, and records which functions each runs, for `changed` | now and then, for hours |
| `quick` | tests under 1 s, the cheapest test of every module, tests not measured yet | a broad cheap check |
| `fast` | all but `tests/slow.txt` and `tests/known-red.txt`, plus the unit tests | before a commit |
| `slow` | `tests/slow.txt` | before a push |
| `reds` | each known red alone, and says which turned green | after a root fix |
| `measure` | `fast` and `slow` with timings, rewrites `tests/times.txt` and `tests/slow.txt` | after tests were added or got slower |

* Only `fast` builds the unit tests.
* The tests run in `SHARDS` processes of `THREADS` threads each, balanced by `tests/times.txt`. They share the
  caches in `target/scratch/test-cache`, so the kernel and every package are built once. After an interpreter
  change the first test that needs the kernel rebuilds it, which takes about a minute.
* A shard that the OOM killer stops reruns its unfinished tests, then one at a time, and names what still does
  not finish.
* Failures are printed as they happen and recorded in `target/scratch/last-failed.txt`. The next run starts
  with those tests.
* `FAIL_FAST=1` runs cheap tests first and stops after the first batch that fails.
  The failing test is rerun alone so that its message is printed.
* `scripts/t.sh` runs the `fast` integration tests in one process. `TIER=all` adds the slow tests, `TIER=full`
  also the known reds.
* `changed` ranks by git history, the words of the change and recorded coverage (`scripts/likely.py`). It is no gate.
  `tests/changed-map.txt` adds tests for files that these know nothing about, such as `Cargo.toml`.

### Regression tests

Every fixed bug gets a minimal example (MWE) as a test in the module that covers its area.
Use `tests/it/latex.rs` for documents loading packages, `tests/it/semantics.rs` for primitives, `tests/it/counterexamples.rs` for soundness.
Keep examples anonymous: generic text, the `article` class, no names or paths from the original document.
`broken_gaps` and `document_gaps` in `tests/it/latex.rs` collect gaps a test can assert are absent.

The integration tests are one module per area, `tests/it/<area>.rs`, collected by `tests/it/main.rs` into one
binary, `it`, so libtest schedules all tests across all cores. CI splits that binary into shards
(`scripts/ci-test.sh`).

* A test that runs a list of documents can split into eight with `parts!` (`tests/it/main.rs`): `name::part_0`
  to `part_7` each take every eighth document and run side by side. A filter by `name` selects all of them.
* A wall-clock bound (a hang detector, a latency bound, a wait for another process) goes through
  `support::under_load` or `support::poll`, which stretch it by the machine's load per core. A fixed bound
  fails on a loaded machine.

`compliance_matrix` puts every primitive in every context, and every kind of writer before every kind of
reader, and compares with what the engines answered. The cases are the lines of `tests/compliance/*.txt`, the
answers are stored in `tests/compliance/answers`, so a run needs no TeX. After you change the cases, ask the
installed engines again:

```sh
SATEX_COMPLIANCE=record scripts/t.sh the_stored_answers_are_the_engines
```

`SATEX_COMPLIANCE_ALL=1` prints every disagreement instead of three of each kind.

### Older TeX Live

CI runs the suite on TeX Live 2025 on every push, and on TeX Live 2022 and 2019 for a release or a manual run (`gh workflow run ci.yml`).
`tests/texlive.yaml` lists local installations by year. `TEXLIVE=2019 scripts/t.sh xref::` puts that
installation's binaries first on `PATH`. `TEXLIVE` also takes an installation directory, and
`scripts/test-tier.sh` and `scripts/ci-test.sh` accept it too.

The same file lists the tests that do not run on an older TeX Live, each with the feature that installation
lacks. A test that SaTeX gets wrong on an old TeX Live is a bug: it stays red and is not listed there.

### Memory

A mistake in the interpreter can use up all memory. Every test config sets `limits.memory` and the hard
ceiling (`tests/it/support.rs`), so a runaway test stops itself. For experiments, also run heavy commands in a
capped cgroup:

```sh
systemd-run --user --scope -q -p MemoryMax=10G -p MemorySwapMax=0 cargo test --profile fast --test it
```

## The code

Where is the code you want to change? [How SaTeX works](wiki/how-satex-works.md) explains what a run does.

### The layers

SaTeX runs a document once and keeps the result in one value, an `Analysis`. Everything else only reads it.
So the code is split into crates, and each uses only those below it. [The crates](wiki/how-satex-works.md#the-crates) shows how they build on each other and what an edit in each rebuilds. Their modules:

| crate | modules | job |
| --- | --- | --- |
| `crates/base` | `util`, `fixed` | helpers and collections that know nothing of TeX |
| `crates/tex` | the lower half of the modules below | what TeX works with: tokens, values, the environment, fonts, the graph and facts of a run, `Config`, installed files |
| `crates/core` | `project`, `plugins`, `caches`, `knowledge`, `tlver` | the files on disk, detected defaults (the plugins: engine, build tool, kernel, format), caches |
| | `engine`, `analysis` | the interpreter. It ends in an `Analysis`: the graph, the facts, the typeset text |
| `crates/reports` | `queries`, `linter` | the queries, and what a lint rule, its fix and its report are. They never change the run |
| `crates/rules` | `linter` | the lint rules, a file per subject. `linter::install` gives them to the process |
| `crates/editor` | `lsp` | the language server and the editor features |
| `crates/cli` | `cli` | the commands and their output. Without the feature `lsp` they build without the editor crate |
| the program (`src`) | `main.rs`, `bin` | puts the crates together, the server for the playground |
| `crates/oracle`, `crates/docs` | | for developers: the comparison with real TeX runs, and `satex-doc` |

`tests/it/interfaces.txt` lists every module a crate uses of those below it. A new line there is a decision, so ask first whether the code belongs further down.
`cargo test --workspace --lib` runs the unit tests of all crates. Plain `cargo test --lib` runs only those of the program.

`crates/core/src/engine` and `crates/core/src/analysis` are one layer in two directories. `Machine` is the interpreter, defined in `crates/core/src/analysis/machine*`.
`crates/core/src/engine` holds its `impl Machine` blocks for primitives (`exec.rs`, `commands.rs`, `linebreak.rs`) and the concrete TeX objects (`tex.rs`: tokens, meanings, `Interner`). Expect them to name each other.
`crates/tex/src/analysis/graph.rs` is the dependency graph, `facts.rs` is what the run saw, `roles.rs` is the type of each command argument, and `budget.rs` bounds every run.

Two kinds of "plugin" exist, and they are unrelated.
`crates/core/src/plugins` are environment plugins: what surrounds the document. `Plugins::resolve` picks them from `satex.yaml` and the document, and the analysis keeps them in its `plugins` field.
`crates/editor/src/lsp/plugins` are type plugins: editor features triggered by the type of the lattice at the cursor ([types](wiki/types.md), [writing one](wiki/writing-type-plugins.md)).

The other directories:

- `crates/oracle` and `crates/oracle/src/bin/satex-oracle.rs` compare SaTeX with real `pdftex` runs.
- `crates/docs` generates the documentation, `satex-playground` serves the site, `satex-vscode` builds the extension. `cargo playground` and `cargo vscode` are aliases for the last two.
- `tests/it` are the integration tests, `semantics/lean` the Lean model, `editors/` the VS Code and IntelliJ plugins, `doc/site` the website and playground, `crates/tex/vendor/` Lua.

### The data flow of one run

`satex lint -f doc.tex` does this:

1. `src/main.rs` parses the arguments (`crates/cli/src/cli/mod.rs` defines `Command`) and loads `Config` from every `satex.yaml` (`crates/tex/src/project/config.rs`).
2. `Machine::analyze` (`crates/core/src/analysis/machine/start.rs`) asks the document cache (`crates/core/src/caches/document.rs`). On a hit it returns the stored `Analysis` and executes nothing.
3. On a miss `Plugins::resolve` picks the plugins. Then `Machine::build` runs the document, once per round until the `.aux` files settle (`limits.build_runs`).
4. Each round loads the kernel format from `crates/core/src/caches/format.rs`, or builds it from `latex.ltx` on the first run. Packages load from their own caches.
5. The machine reads tokens (`mouth`, `gullet`), expands macros and executes primitives (`crates/core/src/engine/exec.rs`). Every step adds to the graph and the facts. An undecided test forks the path, and the arms join again at the `\fi`.
6. The `Analysis` comes back. `linter::lint` (`crates/reports/src/linter/mod.rs`) runs every `Rule` over it and returns `Record`s. A query does the same through `queries::query::run`.
7. `crates/cli/src/cli/render.rs` prints the records as text, JSON, CSV or for an editor.

`satex lsp` is the same path behind a different front. One engine thread owns the `Machine` state, which is not `Send`. Each edit marks the document dirty, and after `lsp.debounce_ms` of quiet the thread analyzes it again and answers hover, completion and code actions from the new `Analysis`.
`crates/editor/src/lsp` calls `lsp::request::answer_request`, so a request the editor sends is the same JSON a `satex query --request` file holds.

As a library, `satex::analyze(source, path, &Config)` gives the `Analysis`, `satex::linter::lint(&analysis)` its findings. The example is in `src/lib.rs`.

### Where to add a feature

| you want | you add | notes |
| --- | --- | --- |
| a lint rule | a `Rule` in a `RULES` list under `crates/rules/src/linter`, and a new list in `linter::RULES` there | the rule carries its code, category, explanation and fix. The lint table in the wiki is generated from it |
| a query | a variant of `Query` and an arm in `queries::query::run` (`crates/reports/src/queries/query.rs`), and an entry in `Query::ALL` | it returns `Record`s, so every output format works |
| a primitive | its entry in `crates/tex/src/engine/engines` and its `Primitive` in `engine/builtins`, its effect in `exec.rs` or `commands.rs` | read exactly the operands TeX reads. `doc/primitive-facts.md` lists what the real engines register |
| an editor feature for a type | a `TypePlugin` in `crates/editor/src/lsp/plugins`, added to `PLUGINS` | one plugin, all editors |
| an environment default | a module in `crates/core/src/plugins`, a field in `Plugins` and a setting in `Config` | detection first, `satex.yaml` overrides |
| a setting | a field in `Config` (`crates/tex/src/project/config.rs`) | its doc comment feeds the configuration page, and `satex-doc` writes `satex.schema.json` |
| a command | a variant of `Command` in `crates/cli/src/cli/mod.rs` and an arm in `src/main.rs` | keep logic in a reader, not in the command |

Every change to an abstract domain or a join also updates `doc/src/wiki/domains.md.in`. A bug gets an MWE test first (see Regression tests).

## Caches

The first run interprets the LaTeX kernel and stores the result (the format) in the cache directory, and every
package gets its own cache. Both are tied to the SaTeX build, so the first run after a rebuild makes them
again. `SATEX_CACHE=<dir>` points a run at another cache directory, for example an empty one to measure a cold
start.

## Debugging an analysis

When SaTeX gives a wrong or vague result, or stops early, first find the construct, path and limit that cause it. [Debugging a document](wiki/debugging.md) lists the commands and the `-v` levels. For a run that hits a limit, start with `satex query gaps -f doc.tex --stats`, and check whether a larger limit helps with `--set limits.<name>=<value>`.

Each step in a trace carries a depth, so `satex trace --format json` and `jq` answer most questions without the stepper. The [stepper](wiki/queries.md#the-stepper) is the same data on a terminal.

To shrink a failing document, remove half of it, check that the gap stays, and repeat.
A package-level bug usually shrinks to a few lines, which become the regression test.

Keep traces and scratch files in `target/scratch/` (git ignores `target/`) and delete large traces when done.
Don't use `/tmp`: traces reach hundreds of megabytes.

Don't use `git stash`, `git checkout`, or `git reset` to compare with an older state.
Use a separate worktree instead:

```sh
git worktree add target/scratch/base HEAD
```

## Plugins

These four mechanisms add behavior without touching the interpreter. Each is a list of entries in one module, so a new plugin is one more line.

| Mechanism | What it does | Where | Add one by |
| --- | --- | --- | --- |
| Environment | Decides the provider, platform, engine, kernel, output, build system, tools and preloaded format before the document is read | `crates/core/src/plugins/mod.rs`, `Plugins::resolve` and the `read_*` methods | a module under `crates/core/src/plugins/`, a `Kind` and a `Plugins` field, a `plugins.<name>` switch in `PluginSwitches` (`crates/tex/src/project/config.rs`) |
| Package augmentation | Lets one package veto or reword a lint finding | `crates/core/src/plugins/augment/mod.rs`, `MODULES` | a file with a `Module { package, review }` |
| Typesetting | Answers one language server request from the run's end state | `crates/core/src/plugins/typeset/mod.rs`, `PLUGINS` | a `Plugin { name, request, enabled, answer }` and a switch in `TypesetSwitches` |
| Doc convention | Mines a package's manual for what its commands do | `crates/tex/src/plugins/docs/mod.rs`, trait `DocPlugin`, `PLUGINS` | a type that implements `mine` or `link` |

Editor plugins are a fifth, separate mechanism with a trait of its own: see [writing an editor plugin](wiki/writing-type-plugins.md).

An environment plugin runs once per run. `Plugins::resolve` takes configuration first, then build files, then the machine. The source is read afterwards (`Machine::read_plugins`, `crates/core/src/analysis/machine/drive.rs`): build files per file, magic comments, shell escape, kernel. `Plugins::sources` records what decided each value, and `satex query plugins` prints it. A plugin switched off under `plugins:` in `satex.yaml` keeps its default and never reads the document.

## Documentation

Wiki pages in `doc/wiki/` and parts of the README are generated from templates in `doc/src/` and from the code (lint table, `limits` table, primitive coverage). Edit the template, not a file that starts with "generated from".

```sh
cargo run --profile fast -p satex-docs              # regenerate
cargo run --profile fast -p satex-docs -- --check   # CI: is everything current?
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

`cargo playground` builds the site and serves it at `http://127.0.0.1:8000/play/` (`--port`, `--out`). Open the address it prints: its token, kept in `target/playground-token`, lets the page build. Output that is no terminal leaves the token out. `--build-only` builds everything, then exits with the build's status, and leaves a running server alone. It builds with the incremental `playground` profile, so a rebuild after an edit takes seconds. `--release` builds what the published site ships.

The last build serves at once while a new one builds. The new build replaces it twice: first with the slow steps (package caches, hover cards, manuals, the examples' results, showcase captures) taken from the last build (`build.py --fast`), then complete. The site's memos are keyed on their inputs: the analysis cache key, the reporting code for query output, and the language server for lint findings. A newer `cargo playground` stops the build under way and takes over the port.
To build and test it step by step you need the native and the wasm build, the
[Emscripten SDK](https://emscripten.org/docs/getting_started/downloads.html) (the version in the workflow), pandoc and pdftocairo:

Both Rust builds must use the same profile, since a cache is keyed on the build that wrote it.

```sh
cargo build --release -p satex-analyzer -p satex-docs
cargo build --release --target wasm32-unknown-emscripten --bin satex
python3 doc/site/build.py --satex target/release/satex --wasm target/wasm32-unknown-emscripten/release --out site-out
python3 -m http.server -d site-out 8000 &
node doc/site/test.mjs http://localhost:8000/   # lints every sample through the served playground, then asks the language server
```

The site needs a web server. `doc/site/build.py --from-disk` also writes what a copy opened straight from disk loads.

The playground has two test suites. `node doc/site/views.test.mjs` runs the unit tests in `doc/site/tests` in seconds, with no browser.
`scripts/e2e.sh quick` runs the browser scenarios of `doc/site/e2e` against a dev server of its own on a port of 8472–8479 (`full` runs every scenario, `perf` the timing bounds).
Run both before a push that touches `doc/site`. The Pages workflow runs `quick` on a push to main and deploys nothing while a scenario is red. A release needs `scripts/e2e.sh release` (`doc/releasing.md`).
A fault that a user reports gets an entry in `tests/reports.yaml` with the scenario or test that acts as the user did. `tests/it/reports.rs` fails for an entry without one, and no known-red list excuses it. `doc/site/e2e/README.md` has the details and `doc/site/e2e/known-red.json` the known reds.

#### What the build does

`.github/workflows/pages.yml` builds the site from scratch on every push to `main`.
`doc/site/build.py` does the work. It reads only the tree:

- The pages are the README, `SEMANTICS.md`, `doc/chktex-coverage.md`, this file and `doc/wiki/*.md`, rendered by pandoc into `doc/site/template.html`.
  The side navigation is `doc/wiki/_Sidebar.md`. The version comes from `Cargo.toml`.
- The logo is `doc/logo/logo.tex`, typeset and converted with `pdftocairo`, its white page removed. Page 3 is the wordmark.
  After a change, make the three pictures in `doc/wiki/img` anew from its first three pages: `pdftocairo -svg -f 1 -l 1 logo.pdf ../wiki/img/satex.svg`, and the same for `satex-wide.svg` (2) and `satex-wordmark.svg` (3).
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
- pdfTeX's files, its format and the samples are one gzip file, its package caches another. Each other kernel is a gzip file of what it adds, fetched when it is chosen.
  The build unpacks the exported archives, so a bundle holds the cache files as the page's engine reads them.
- The build opens each LaTeX example in the page's own engine (`doc/site/visit.mjs`, `visits` in `build.py`) and ships the states its run kept and the verdicts of the small runs beside it, a gzip file per example.
  A first visit then runs no step, and an edit resumes from the last state before it. The start document's file loads with the page.
  Every asset name carries its content hash, so browsers cache it for good.
- Further packages are a gzip file each: those `doc/site/packages.txt` names, then `cache.index.common` of satex.yaml.
  The build runs satex on a document loading each one, once per kernel, and keeps the files that kernel's download lacks.
  The playground fetches a package when a finding or a run says it is not in this installation, then starts over.
- Compile in the browser runs BusyTeX's pdfTeX on the core of TeX Live's basic tree. `play/texfiles` holds the pdfTeX files of the offered packages and every file an example's build reads: the build runs each example twice with the installation's pdfLaTeX and reads kpathsea's trace (`compile_reads`).
  It also holds the virtual font of every metric there, and the font map gains the installation's lines the release lacks.
  The page asks the site first, then TeXlyre's package server. What the trace looked up and TeX Live lacks (`tex.absent`, a metric's missing `.vf` too) is asked of nobody.
- The page also carries data from satex itself: `satex query --list`, the rules with their explanations (`satex lint --rules`, `satex lint --explain`),
  and `satex completions json` (the command tree, the config keys and the rule codes) for the argument line's completion.

In the browser, `doc/site/worker.ts` fetches the wasm and the bundle and unpacks it, caches included.
Every run is a fresh instance over an in-memory file system, as a process would be.
The language server is one more instance that stays alive. Under Emscripten `satex lsp` has no threads and no stdio.
It sets up the engine and returns, and `crates/editor/src/lsp/wasm.rs` exports `satex_lsp`, which takes one JSON-RPC message and returns the replies.
`doc/site/playground.js` sends the edits, debounced, and asks for completion, hover, code actions and rename. The editor is CodeMirror 6, vendored as `doc/site/codemirror.js`.
The command line is the one way to act. `lint`, `explain`, `query` and the rest are runs. `rename` and `fix` are language server edits applied in the editor.
Plain `lint` runs only on Enter: the findings panel already shows the language server's.
F2, the context menu and Ctrl+click rename, explain and go to a definition. Alt+click shows the place in the PDF. A definition in a bundle file opens read-only.
The project's files are a tree left of the editor, the open ones are tabs, the command line and its output sit under the editor, the analysis is on the right.
A project is an example (`examples/projects.txt` names the files it reads besides itself) or an upload. One file is its root. Runs and the language server start there, so an `\input` file is analyzed with it.
The tree adds, renames and deletes files and makes another file the root. A rename also renames the `\input`, `\include` and `\bibliography` arguments that name the file.
Uploaded files join the open project. A folder or a zip is unpacked in the page and goes to `/work/upload`. A permalink is the project's changed files, the root, the open file, the arguments, the kernel and the selection, deflated into the URL's hash.
`doc/site/playground.yaml` is the satex.yaml of those runs.

`satex gui [DIR]` serves the same page on a project of the user's machine. Its server is `crates/cli/src/cli/gui`, which `cargo playground` shares: the static files, the compile endpoint and the page's manifest.
The manifest gets `local`, and `worker.ts` then runs `LocalEngine` instead of the wasm. It reads and saves the project's files through the server and sends each message to a native `satex lsp --lines` (`crates/editor/src/lsp/batch.rs`, the code `satex_lsp` runs too).
A newer text stops the run under way through `/__satex/lsp/cancel`, as the shared counter does for the wasm. `satex/analyze` names the file shown (`first`): it runs before the other documents with newer texts. A run's findings stream out when it ends, before the message's other runs. `satex gui --dev` serves `play.html`, the scripts and the styles from `doc/site`, so a page edit needs no site build.

The landing page's showcase images come from a served playground.
`doc/site/showcase/shots.json` lists each widget: its example, the steps that open it, the crop and the caption.
`node doc/site/showcase/capture.mjs http://127.0.0.1:8000/` takes each one in light and dark and writes AVIF, WebP and PNG to `doc/site/showcase/img`.
Entries marked `"server": true` (the PDF, the log and the landing page's typing demo) need the compile server of `cargo playground`. The site build starts `satex-playground --dev` on its output for them when that binary stands beside `--satex`. Else it keeps their last images: run `ONLY=pdf,runaway,typing node doc/site/showcase/capture.mjs http://127.0.0.1:8000/` while `cargo playground` serves.
Each entry gets `budget` ms (90 s by default, `shots.json`) for its steps, and a build runs two captures at a time.
It needs Chromium, ImageMagick, `avifenc`, `pngquant` and `optipng`.
Images in git are as small as they get without loss: run `optipng -o5 -strip all` on a PNG added by hand.
`build.py` copies the images and sizes each one in the page.

## Regression checks

Tests check small examples. Two local checks watch speed and real documents.

`tests/it/budgets.rs` holds step budgets for the kernel build and for documents that were once slow. Steps are tokens, never seconds. Each test fails at 20% above the value measured when the problem was fixed. When a change lowers a count on purpose, lower the constant too.

`scripts/regress-docs.sh` checks real documents. It reads a list of `.tex`, `.sty` or `.cls` paths from `${SATEX_REGRESS:-~/.config/satex/regress.list}`, one per line, with `#` comments. It runs `satex query diagnostics` and `satex lint` on each document, three at a time (`SATEX_JOBS`), under `systemd-run` with a 10G memory limit. It needs `jq` and a built `satex` (`SATEX` overrides the default `target/guard/fast/satex`).

```sh
scripts/regress-docs.sh --update   # record the baseline (regress.baseline, next to the list)
scripts/regress-docs.sh            # compare with it
```

The script prints every deterioration and exits non-zero. It reports a document that is newly incomplete (`budget-exhausted`, `stalled-loop`, `limit-reached`), a new diagnostic code or a higher count, a time or peak memory more than 50% above the baseline, and a new lint finding or a higher count.

## Benchmarks

Measure before you claim that a change makes SaTeX faster. `scripts/bench.py` times `satex lint`. `python3 scripts/bench.py --build` builds the release binary, runs the documents of `benches/docs.txt` under every kernel, and writes the entry for the current version to `doc/site/bench/data.json`. Entries of other versions stay.

Compare two binaries with `--ab`. It runs both on the documents of `benches/ab.txt`, or on the documents you name:

```sh
python3 scripts/bench.py --ab OLD NEW
python3 scripts/bench.py --ab OLD NEW --scenario edit gen:bigbuild-8   # rebuild after one edit
python3 scripts/bench.py --ab NEW NEW --args-new "--set cache.files=true"
```

A speedup counts only when the findings, steps, build runs and pages of both binaries agree. The verdict is the median of the paired CPU-time ratios with a 95% bootstrap interval and a sign test. Wall time is shown but never compared. Fewer than six pairs cannot show a change.

- `--scenario build` measures a whole build with warm package caches. `edit` measures a rebuild after one changed comment line. `cold` empties the cache before every run.
- `gen:bigbuild-N` generates a document of N chapters with TikZ, biblatex, microtype, cleveref and varioref.
- `python3 scripts/bench_compile.py` compares `satex compile` with latexmk and the plain engine. It measures a cold build, a rebuild without changes and a rebuild after one changed word.

## Analysis internals

Keep these rules when you change the interpreter or the caches: they are easy to break by accident. What SaTeX computes is in [SEMANTICS](../SEMANTICS.md) and the [domains](wiki/domains.md) page.

- **Lua runtime.** A `\directlua` chunk runs in one Lua 5.3 state. The engine's Lua libraries are effects on the machine, and the rest of the standard library runs as stock Lua. A value SaTeX does not know is an unknown value. A truth test of it, a comparison, or passing it to the engine stops the run. A run that stopped at such a test runs again once per outcome, at most `lua.outcomes` times. A package cache keeps each run's text and the answers its library calls got. Serving the package runs that Lua again under those answers, and a run that asks another call or gets another outcome refuses the cache. Every library function that reads something outside Lua (a file, the environment, `fmtutil.cnf`) must note it as a read of the load or end the recording (`spoil_recording`). The vendored Lua walks string keys and sorts in one fixed order for this (`crates/tex/vendor/lua/SATEX.patch`).
- **Keys from written files.** Each line a `\write` hands an opened file runs in a copy of the kernel state at `\begin{document}`. A line that defines `\r@k` or `\b@k` declares the key `k`. A `\citation` or `\bibcite` names a citation, and a `.bib` name is a bibliography. A key declared by a call in the document's own files (for example `\newglossaryentry{k}`) is declared the same way during the run.
- **Cache key.** Every cache is keyed on `cache_key` in `crates/core/src/caches/format.rs`, a digest of the interpreter's source with comments and reporting code left out. An edit to what a cache holds changes the key, so no build reuses another build's cache. `satex cache export` and `satex cache import` move caches between machines.
- **Cache paths.** Stored paths are relative to a root tag (`$TEXMF-DIST`, `$TEXMF-LOCAL`, `$PROJECT`). A copied tree therefore reuses its caches.
- **TikZ split depth.** The split depth stays shallow on purpose. Deeper splits run pgfmath's parser over more unknown text and report more than a real run would.
