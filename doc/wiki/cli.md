# Command line

This page is for what every `satex` command shares: input, configuration, output and exit codes. It also covers shell completion and the local playground. `satex --help` and `satex COMMAND --help` list the flags. [Lint rules](lints.md) and [queries](queries.md) describe what the commands print. The [configuration page](configuration.md) describes `satex.yaml`.

## Rules every command shares

Every `satex` command follows the same rules for its input, its configuration and its output. A command differs only where its job does: `lint` shows early findings, `satex cache` reads no document.

### Input

- `-f FILE` names the document. `-f -` reads it from stdin.
- Without `-f`, a document piped in is read. An empty stdin (`</dev/null`, as cron, CI and editors start a program) counts as nothing piped.
- With nothing piped, each root document in the current directory is analyzed in turn. A format for programs (`json`, `sarif`, `github`) holds one document, so with several roots name one with `-f`. Files no root reads are named on stderr.
- `explain` and `scope` with no root, or several, analyze the smallest LaTeX document instead and say so on stderr.
- A stdin that stays open and silent for two seconds gets one note on stderr. satex never waits unexplained.
- `satex cache` and its subcommands never read stdin or a project's document. `-f` still names one for `satex cache`.
- `query --request -` reads the request from stdin.

### Configuration

Every command reads the same layers: built-in defaults, the global config, each `satex.yaml` from the filesystem root down to the document's directory (the current one without `-f`), `--config FILE`, then `--set PATH=VALUE`. `--no-config` drops every file. `--profile` picks the defaults ([profiles](configuration.md#profiles)). `satex --version` lists the files in effect. A file that does not read is named once, by its full path. `satex gui` hands its config flags to every run it starts. `satex completions` reads no config, since nothing it prints depends on one.

### Output

- Results go to stdout. Progress, notes, early findings and the one-line package cache summary go to stderr.
- `--format` names what a command prints. A command given a format it cannot print stops with an error that names the ones it can. `satex cache` and its subcommands print text or json. `completions`, `lsp` and `gui` print text only.
- Progress shows only in text format, on a terminal.
- A note on why an answer is empty goes to stderr in every format, so stdout stays what a program reads.
- Every command that analyzes a document says on stderr how many package caches it reused or built.
- The first-start question about background caches comes only when stdin, stdout and stderr are terminals. `satex cache`, `lsp`, `gui` and `completions` never ask. `install`, `query` and `trace -i` read the terminal themselves, so they do not ask either.

### Exit codes

- `0`: the command ran. Findings, and a failed `compile`, still exit 0.
- `1`: the command could not run, or a file asked for with `--output` could not be written, is one the document reads, or was named twice. The message on stderr is `satex: MESSAGE`, on a terminal `error MESSAGE`.
- `2`: the command line did not parse.

## The build view of `satex compile`

Off a terminal `compile` prints `satex: label: text` lines, which scripts read. On a capable terminal (stderr is one, `TERM` is not `dumb`, `CI` is unset, at least 60x16) it opens a full-screen view for the build and closes it with the build. `--tui` and `--watch` keep it until `q`. `--no-tui` gives labelled lines and one progress line per pass instead.

The view has four panes. **Passes** shows a gauge per pass (time, files, pages, bytes against the last build of the same document) and the tools run. **Log** is the engine's output and follows its end. **Diagnostics** lists errors, then warnings, as `file:line code message`. **Files** lists what the engine wrote. A wide terminal shows all four, a tall one stacks them, a short one shows the focused pane.

The bars estimate from the last build of the document, which `.satex-build` keeps (files opened, pages shipped, bytes printed, seconds per pass). The pass shows `pass k/n` of the passes that build ran, its share, an eta and the whole build's share. A first build has no estimate: a moving block and counts.

| Key | Action |
| --- | --- |
| `Tab`, `Shift-Tab`, `1`-`4` | focus a pane |
| `j` `k`, arrows, mouse wheel | scroll, or move the diagnostics' selection |
| `PgUp`, `PgDn` | a page |
| `Home`, `End` | top, bottom (`End` follows the log again) |
| `Enter` | open the selected `file:line` in `$VISUAL` or `$EDITOR`, else print it when the view closes |
| `r` | rebuild |
| `?` | key help |
| `q`, `Esc` | quit |
| `Ctrl-C` | stop the build |

The look follows the terminal, as the `supports-unicode`, `supports-color` and `supports-hyperlinks` crates read it: Unicode glyphs or ASCII, 16/256/true colour or none (`NO_COLOR`, `CLICOLOR_FORCE`), and OSC 8 links on file names and `file:line` (`FORCE_HYPERLINK` forces them). The labelled-line mode links file names the same way. Off a terminal there are no escape codes.

## Shell completion

`satex completions install` sets completion up for the current shell (bash, zsh or fish). It adds one line to the shell's startup file (`$ZDOTDIR/.zshrc` for zsh when `ZDOTDIR` is set), and running it again changes nothing.

`satex completions <shell>` prints a completion script to stdout. The shell can be `bash`, `zsh`, `fish`, `elvish` or `powershell`.

The script asks `satex` for completions each time you press Tab. So the lists are always those of the installed version:

- `satex query <Tab>` lists the query names, the same as `satex query --list`.
- `satex --set <Tab>` lists the keys of `satex.yaml`, as dotted paths such as `limits.steps=`.
- Flags, subcommands and fixed values complete as usual. Files complete as files.

### bash

Add this line to `~/.bashrc`:

```sh
source <(satex completions bash)
```

### zsh

Add this line to `~/.zshrc`, after `compinit`:

```sh
source <(satex completions zsh)
```

### fish

```sh
satex completions fish > ~/.config/fish/completions/satex.fish
```

## The playground on your machine

`satex gui [DIR]` opens the browser playground on the project in `DIR`, the current directory by default. A file names the root document, its folder the project.
Without a file the root is the document `satex` itself would start from in `DIR`.
Only the file shown and the files it reads are analyzed, the file shown first. Another document of the folder runs once you open it.
It differs from the web playground in four ways:

- The project's files are the files in `DIR`. Hidden and git-ignored files are left out. Edits are saved to the files as you type.
- The TeX packages are those installed on your computer, found by kpathsea. Nothing is downloaded.
- The language server is the native `satex`, not the WebAssembly build. It is faster and reads the project's `satex.yaml`. The config flags given to `satex gui` (`--set`, `--config`, …) reach it too.
- Compile builds the PDF with your TeX, in a copy of the project under the cache directory. The web playground's Compile runs pdfTeX in the browser, with TeX Live files fetched on demand.

`satex gui` prints the address and opens it in the default browser. `--no-open` only prints it. `--port N` picks the port, 8800 by default, or the next free one above it.
The terminal names the document each run analyzes. The language server's messages go to `gui/PORT-PID.log` in the cache directory (`SATEX_CACHE`, `cache.dir`), one file per instance, the last few kept. `-v` prints them in the terminal instead.
A build runs what the project's files say (a `latexmkrc` is a program). So the first build of a folder waits for your click on Compile, automatic builds too. The folder is remembered.
The server listens on 127.0.0.1 only. The address carries a random token, and the server answers only a browser that has it. Other users and other web sites cannot reach the project.
A file that is not UTF-8 is never overwritten, and a file with `\r\n` line ends keeps them.

A release has the pages built in, also from `cargo install`. Links to the documentation open the web site. `--site DIR` serves another built site. A checkout of satex has no pages until `cargo playground` builds them in `target/site`, which `satex gui` finds by itself.

## Package updates

`satex updates main.tex` lists each package and class the document loads with its status. `outdated` means the index knows a newer release. `current` means the installed one is the newest. `unknown` means satex cannot tell.

The installed version is what the file's `\ProvidesPackage` set when it ran. The newest comes from `updates.index`, by default CTAN's JSON API. Network access is off by default (`updates.fetch: false`). Without a fresh record a package is `unknown`, never `current`. Records are cached in the cache directory under `updates` for `updates.refresh_days`.

With `updates.changes: true` satex also gets the newest release of each outdated package from `updates.archives` and unpacks it under the cache. It then runs a document that loads the package once with each release. The columns `added`, `removed` and `changed` name the commands (`\x`), environments (`{x}`) and options (`[x]`) whose meaning differs. A command changed when its arity, prefixes or body differ. Internal names are only counted. A release that ships only `.dtx` sources is reported in `note`.

```sh
satex updates main.tex --set updates.fetch=true --set updates.changes=true
```

## Code packages share

`satex clones` finds code that stands in more than one package. It is made for people who keep a package archive or prepare an upload. It reads the files as TeX's mouth does and runs none of them.

```sh
satex clones --installed                          # every installed package against every other
satex clones mypackage/ --installed               # what mypackage copies from them
satex clones mypackage.sty --against other/       # one file against one folder
satex clones --installed --package beamer         # what beamer shares with others
```

A path is a package folder, a file, a TEXMF tree or a folder of packages. In a tree the package is the one TeX Live's database names, else the folder below the format's (`tex/latex/⟨package⟩`).

The report has four parts, each largest first.

- `files in several packages`: the same bytes, or the same but for comments, spaces, line ends and encoding.
- `copied blocks`: code and definitions that stand in several packages, with package, file and lines. The percentage is the part of the smaller file. Names, values and tokens that changed are counted. A name only counts as renamed when the file defines it.
- `packages by what they share`: each pair, with the part of the smaller package.
- `families`: packages that share at least `clones.family_share` of the larger one.

Sizes are tokens, for a block those that are equal in both places. A command, a brace and a run of text are one token each. `--min-tokens` sets the least a copy must hold. `--all` lists every row, and `--format json` gives them as records with a `kind`: `file`, `block`, `packages`, `family` and one `summary`.

Copies within one package need `--within`. A `.dtx` is left out when a file docstrip wrote from it is there. Tables of data, such as character lists, are left out: few of their token windows differ in more than names and values (`clones.min_variety`). Font definitions (`*.fd`) are not read by default (`clones.files`). The last lines count what was left out, and the windows so common that not every two files were compared (`clones.partners`).

Each file's hashes are kept in the cache directory under `clones`, so the next run only reads what changed and what matches.

## Command tree as JSON

`satex completions json` prints the subcommands, flags, value names, possible values, query names and config keys as JSON. It is hidden from `--help`. Tools such as the web playground use it.

## Benchmarks

`scripts/bench.py` is the one entry point for `satex lint` timings. `python3 scripts/bench.py --build` builds the release binary, runs the documents of `benches/docs.txt` under every kernel and writes the entry for the current version to `doc/site/bench/data.json`. Entries of other versions stay. `cargo playground` then serves the Benchmarks page from that file, and shows a hint while it is missing. `cargo bench --bench analysis` runs the Criterion micro-benchmarks. CI appends an entry on each release.

`python3 scripts/bench.py --ab OLD NEW` compares two binaries on the documents of `benches/ab.txt`, or on the documents given.

```sh
python3 scripts/bench.py --ab target/base/satex target/fast/satex            # the A/B corpus, 9 pairs each
python3 scripts/bench.py --ab OLD NEW --pairs 15 benches/docs/thesis/main.tex
python3 scripts/bench.py --ab OLD NEW --scenario edit gen:bigbuild-8         # rebuilds after an edit
python3 scripts/bench.py --ab NEW NEW --args-new "--set cache.files=true"    # one binary, two settings
```

A benchmark never reports a speedup that is a change of behaviour or noise:

- **Identity.** Every run yields its findings as a set, its steps, build runs and pages, and whether it reached the end. All runs of one binary must agree, with cold caches and with warm ones. The old binary is the reference of the new one. Other findings, pages or end fail the comparison, and the findings only one binary has are listed. Other steps or runs fail too, unless `--allow steps,runs` says the change means them.
- **Metric.** Steps are the same on every machine, allocations nearly (`--stats-json` gives both). Time is CPU seconds, user plus system, of the process and its children. Wall time is shown, never compared. Where Linux allows (`perf_event_open`), the user-space instructions are counted too. They repeat to about 0.01 %, so a small change shows there first. The verdict stays with the CPU time.
- **Pairs.** Each pair starts both binaries together, so both see the same load. The order swaps every pair. `--serial` runs them one after the other.
- **Verdict.** The change is the median of the paired CPU ratios, with its 95 % bootstrap interval and a sign test. It is "no significant change" unless the interval excludes 0 and the sign test has p < 0.05. A real change under `--min-effect` (1 %) is named so and counts as none. Fewer than six pairs can never show a change.
- **Caches.** Each binary has its own cache folder under `--work`, named by the binary's hash, and its own copy of the document. `SATEX_NO_SETUP` keeps the background cache build off. Both caches of a comparison have the same past, the documents run with them in order. Otherwise both start empty (`--fresh` forces it): a cache serves a document differently after other documents used it. A binary runs unmeasured until two runs in a row report the same cache use and the same steps served from caches (`--prime`, at most 8). A measured run that is served other steps fails: the caches still moved.
- **Load.** A run starts while the 1-minute load is at most `--max-load` (3/4 of the cores). Above it `--on-load` waits (`--load-wait`, 120 s, then goes on with a warning), warns or refuses.

`--scenario` names what is measured. `build` is the whole build from nothing with warm package caches (`cache.document=false`). `edit` is the rebuild after one comment line changed, from the files the last build left. `cold` empties the cache folder before every run.

The table per document shows CPU seconds, instructions, wall seconds, steps, runs, pages, allocations, peak memory and findings, then the phases (`discovery`, `format`, `document`, `hooks`, `lint`), the package caches reused and rebuilt, and the call memo. All runs go to a JSON file under `--work`.

`gen:bigbuild-N` is a generated document with the shape of a big build: N chapters in files, TikZ figures, biblatex, microtype, cleveref and varioref, three and more runs. `--local` adds the documents of `benches/local.txt`. Git ignores that file: private documents are listed there and nowhere else.

`python3 scripts/bench_compile.py` compares `satex compile --system satex` with latexmk and the plain engine on the documents of `benches/compile.txt` and, with `--big article-200,book-1000`, on generated ones. It measures a cold build, a rebuild with nothing changed and a rebuild after one changed word. For each it records the median wall time of N runs and its spread, CPU time, peak memory and engine passes. It also checks that each PDF has latexmk's page count and text. The clock is pinned for every tool. The entry goes to `doc/site/bench/compile.json`; the module docstring says which caches each scenario has.
