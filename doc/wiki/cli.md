# Command line

This page is for what every `satex` command shares: input, configuration, output and exit codes. It also covers shell completion and the local playground. `satex --help` and `satex COMMAND --help` list the flags. [Lint rules](lints.md) and [queries](queries.md) describe what the commands print. The [configuration page](configuration.md) describes `satex.yaml`.

## Rules every command shares

Every `satex` command follows the same rules for its input, its configuration and its output. A command differs only where its job does: `lint` shows early findings, `satex cache` reads no document.

### Input

- `-f FILE` names the document. `-f -` reads it from stdin, as do `-f /dev/stdin`, `<(…)` and a named pipe: such a document stands in the current directory. Without a command, `-f` is a usage error.
- Without `-f`, each root document in the current directory is analyzed in turn, and stdin is left unread, as in ruff. An open pipe from an editor or CI never holds the run.
- Without `-f` and with no root document there, a document piped in is read. An empty stdin (`</dev/null`) counts as nothing piped.
- A format of lines that each stand alone (`text`, `compact`, `github`, `texlog`) runs every root in turn. The others (`json`, `sarif`, `csv`, `markdown`, `lsp`) hold one document, so with several roots name one with `-f`. Files no root reads are named on stderr.
- `explain` and `scope` with no root, or several, analyze the smallest LaTeX document instead and say so on stderr.
- A stdin that is read and stays open and silent for two seconds gets one note on stderr.
- `satex cache` and its subcommands never read stdin or a project's document. `-f` still names one for `satex cache`.
- `query --request -` reads the request from stdin.
- `--no-packages` analyzes the document and the kernel without its packages, and `--no-classes` without its class.
- `--inject TEXT --at [FILE:]LINE[:COL]` reads TEXT at that place as if it stood in the file, so every command sees what it does in the document's state there. The file on disk is not changed.

### Configuration

Every command reads the same layers: built-in defaults, the global config, each `satex.yaml` from the filesystem root down to the document's directory (the current one without `-f`), `--config FILE`, then `--set PATH=VALUE`. `--no-config` drops every file. `--profile` picks the defaults ([profiles](configuration.md#profiles)). `satex --version` lists the files in effect. A file that does not read is named once, by its full path. `satex gui` hands its config flags to every run it starts. `--max-steps N`, `--max-memory SIZE` and `--threads N` set the [limits](configuration.md#configurable-limits-for-the-analysis) for one run. `satex completions` reads no config, since nothing it prints depends on one.

### Output

- Results go to stdout. Progress, notes, early findings and the one-line package cache summary go to stderr.
- `--format` names what a command prints. A command given a format it cannot print stops with an error that names the ones it can. `satex cache` and its subcommands print text or json. `completions`, `lsp` and `gui` print text only.
- Progress shows only in text format, on a terminal.
- Names link to their source position on terminals that support it. `--links` and `--no-links` override the detection.
- `--stats` prints the resource accounting (time, memory, counts, hottest steps, paths) and `--timings` the time of each phase, both to stderr. `--stats-json` prints both as one JSON object to stderr.
- `-v` reports the files read, `-vv` every 100k tokens, `-vvv` every expansion and `-vvvv` every hotspot line. [Debugging](debugging.md) says when each helps. `-v` also prints one line per round of the build ([how SaTeX works, stage 9](how-satex-works.md#9-files-and-repeated-runs)).
- `--color auto|always|never` decides when the output is colored.
- A note on why an answer is empty goes to stderr in every format, so stdout stays what a program reads.
- Every command that analyzes a document says on stderr how many package caches it reused or built.
- The first-start question about background caches comes only when stdin, stdout and stderr are terminals. `satex cache`, `lsp`, `gui` and `completions` never ask in a terminal (the language server asks once in the editor instead). `install`, `query` and `trace -i` read the terminal themselves, so they do not ask either.

### Exit codes

- `0`: the command ran. For `lint`, nothing over the threshold `--fail-on` or `lints.fail-on` names was found.
- `1`: `lint` found what `--fail-on` (default `error`) fails on, the command could not run, a `compile` build failed, or a file asked for with `--output` could not be written, is one the document reads, or was named twice. The message on stderr is `satex: MESSAGE`, on a terminal `error MESSAGE`.
- `2`: the command line did not parse.

In CI, the [GitHub Action](ci.md) fails the step with `fail-on`.

## The build view of `satex compile`

`satex compile` builds the PDF with the build system `compile.system` names. `--system NAME` picks another one: `latexmk`, `arara`, `tectonic`, `make`, `l3build`, `engine` or `satex`. A `latexmkrc`, `% arara:` directives and xindy styles are programs of the project: they run only with `--trust`, which is remembered for the folder, and with `compile.trust: true` in your own config. Without it SaTeX builds the document itself and says what it left out. `--system make`, `l3build` and `arara` ask for the project's own build. `--incremental` (`-i`) is `--system satex`, which reruns the engine only while the auxiliary files change. `--view` opens the PDF in `compile.viewer` after the build.

Off a terminal `compile` prints `satex: label: text` lines, which scripts read. On a capable terminal (stderr is one, `TERM` is not `dumb`, `CI` is unset, at least 60x16) it opens a full-screen view for the build and closes it with the build. `--tui` and `--watch` keep it until `q`. `--no-tui` gives labelled lines and one progress line per pass instead. A build that wrote its PDF says `satex: wrote: m.pdf (3 pages)`, a failed one says no such line.

The view has four panes. **Passes** shows a gauge per pass (time, files, pages, bytes against the last build of the same document) and the tools run. **Log** is the engine's output and follows its end. **Diagnostics** lists errors, then warnings, as `file:line code message`. **Files** lists what the engine wrote. A wide terminal shows all four, a tall one stacks them, a short one shows the focused pane.

The bars estimate from the last build of the document, which `.satex-build` keeps (files opened, pages shipped, bytes printed, seconds per pass). The pass shows `pass k/n` of the passes that build ran, its share, an eta and the whole build's share. A first build has no estimate, so the bars show a moving block and plain counts.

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

The look follows the terminal: Unicode or ASCII glyphs, 16, 256 or true colour, or none. `NO_COLOR` turns colour off and `CLICOLOR_FORCE` forces it. OSC 8 links on file names and `file:line` are on where the terminal supports them, and `FORCE_HYPERLINK` forces them. The labelled-line mode links file names the same way. Off a terminal there are no escape codes.

## Shell completion

`satex completions install` sets completion up for each shell it finds installed or in use (bash, zsh or fish). `satex completions install zsh` sets up one shell. It adds one line to the shell's startup file (`$ZDOTDIR/.zshrc` for zsh when `ZDOTDIR` is set), and running it again changes nothing.

`satex completions <shell>` prints the script for the shell to read. On a terminal it prints the line that loads it instead. The shell can be `bash`, `zsh`, `fish`, `elvish` or `powershell`.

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

`satex gui` prints the address and opens it in the default browser. `--no-open` only prints it. `--port N` picks the port, 8800 by default, or the next free one above it. `--port 0` lets the system pick a free port.
The terminal names the document each run analyzes. The language server's messages go to `gui/PORT-PID.log` in the cache directory (`SATEX_CACHE`, `cache.dir`), one file per instance, the last few kept. `-v` prints them in the terminal instead.
A build runs what the project's files say (a `latexmkrc` is a program). So the first build of a folder waits for your click on Compile, automatic builds too. The folder is remembered.
The server listens on 127.0.0.1 only. The address carries a random token, and the server answers only a browser that has it. Other users and other web sites cannot reach the project.
A file that is not UTF-8 is never overwritten, and a file with `\r\n` line ends keeps them.

In both playgrounds, Draw finds a symbol from your sketch, and Insert > Pictures > Draw a figure (also Figure in the Draw dialog) opens the figure editor with the pen: sketch boxes, circles, lines and arrows by hand, key `D`.

A release has the pages built in, also from `cargo install`. Links to the documentation open the web site. `--site DIR` serves another built site.

## New projects

`satex new DIR -t ID` makes a project from a provider template. `--list` names the templates. `--from URL|PATH` copies another project's files instead. The class comes from the TeX installation, or from its provider into the cache. A run then reads the new main file and reports the class and its version, unless `--no-check` is given. Files that exist are kept unless `--force` is given. `-o sigconf,review` sets the class options instead of the template's. Nothing in an archive runs.

## Installing packages

`satex install -f main.tex` installs the packages the document loads that this machine lacks. `satex install PACKAGE...` installs the named packages instead. It asks first and never elevates. `--yes` skips the question, `--dry-run` prints the commands and runs none, and `--usermode` installs into your own TEXMF tree. `lint --fix` never installs.

## Cache archives

`satex cache export ARCHIVE` writes the valid caches of the cache directory into one archive. `--only NAME` keeps only the caches that hold that package or class, and `--without NAME` leaves them out. Both can be repeated. `satex cache import ARCHIVE...` unpacks archives into the cache directory, in order. A cache that this build cannot use is skipped with a line saying why. `satex cache build` prepares caches ahead of a run ([format and package caches](configuration.md#format-and-package-caches)).

## Package updates

`satex query updates -f main.tex` lists each package and class the document loads with its status. `outdated` means the index knows a newer release. `current` means the installed one is the newest. `unknown` means satex cannot tell.

The installed version is what the file's `\ProvidesPackage` set when it ran. The newest comes from `updates.index`, by default CTAN's JSON API. Network access is off by default (`updates.fetch: false`). Without a fresh record a package is `unknown`, never `current`. Records are cached in the cache directory under `updates` for `updates.refresh_days`.

With `updates.changes: true` satex also gets the newest release of each outdated package from `updates.archives` and unpacks it under the cache. It then runs a document that loads the package once with each release. The columns `added`, `removed` and `changed` name the commands (`\x`), environments (`{x}`) and options (`[x]`) whose meaning differs. A command changed when its arity, prefixes or body differ. Internal names are only counted. A release that ships only `.dtx` sources is reported in `note`.

```sh
satex query updates -f main.tex --set updates.fetch=true --set updates.changes=true
```

## Shared code between packages

`satex query clones` finds code that stands in more than one package. It is made for people who keep a package archive or prepare an upload. It reads the files as TeX's mouth does and runs none of them.

```sh
satex query clones --installed                          # every installed package against every other
satex query clones mypackage/ --installed               # what mypackage copies from them
satex query clones mypackage.sty --against other/       # one file against one folder
satex query clones --installed --package beamer         # what beamer shares with others
```

A path is a package folder, a file, a TEXMF tree or a folder of packages. In a tree the package is the one TeX Live's database names, else the folder below the format's (`tex/latex/⟨package⟩`).

The report has four parts, each largest first.

- `files in several packages`: the same bytes, or the same but for comments, spaces, line ends and encoding.
- `copied blocks`: code and definitions that stand in several packages, with package, file and lines. The percentage is the part of the smaller file. Names, values and tokens that changed are counted. A name only counts as renamed when the file defines it.
- `packages by what they share`: each pair, with the part of the smaller package.
- `families`: packages that share at least `package_clones.family_share` of the larger one.

Sizes are tokens, for a block those that are equal in both places. A command, a brace and a run of text are one token each. `--min-tokens` sets the least a copy must hold. `--all` lists every row, and `--format json` gives them as records with a `kind`: `file`, `block`, `packages`, `family` and one `summary`.

Copies within one package need `--within`. A `.dtx` is left out when a file docstrip wrote from it is there. Tables of data, such as character lists, are left out: few of their token windows differ in more than names and values (`package_clones.min_variety`). Font definitions (`*.fd`) are not read by default (`clones.files`). The last lines of the report count what was left out, and the token windows so common that not every pair of files was compared (`clones.partners`).

Each file's hashes are kept in the cache directory under `clones`, so the next run only reads what changed and what matches.

## Command tree as JSON

`satex completions json` prints the subcommands, flags, value names, possible values, query names and config keys as JSON. It is hidden from `--help`.
