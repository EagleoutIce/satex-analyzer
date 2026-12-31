# Command line

```sh
satex lint -f main.tex     # check a document
satex lint                 # check every root document in this folder
satex --help               # all commands
satex lint --help          # the flags of one command
```

What the commands print is described under [lint rules](lints.md) and [queries](queries.md).

## Which document is read

- `-f FILE` names it, `-f -` reads stdin.
- Without `-f`, every root document in the current directory and below. If there is none, what you pipe in.
- With several roots, `json`, `sarif`, `csv`, `markdown` and `lsp` output needs `-f`, because each holds one document. `explain` and `scope` then pick the smallest LaTeX document and say so.
- `--no-packages` and `--no-classes` leave out the document's packages or class.
- `--inject TEXT --at LINE` acts as if TEXT stood at that line, without changing the file. Use it to ask what a command would do there.

## Settings

Later sources win: built-in defaults, your global config, each `satex.yaml` from the root folder down to the document's folder, `--config FILE`, `--set PATH=VALUE`. `--no-config` ignores all files. `satex --version` lists the files in effect. [Configuration](configuration.md) lists every setting.

## Output

Results go to stdout, progress and notes to stderr, so you can pipe the results. `--format` chooses the form, and a command that cannot print one names those it can. When an answer is empty, stderr says why.

To see where time goes, add `--stats` or `--timings`. To see what the run does, add `-v` (files read) up to `-vvvv` (most expensive lines), see [debugging](debugging.md#verbosity).

## Exit codes

- `0`: the command ran. `lint` found nothing at or above `--fail-on`.
- `1`: `lint` found something at `--fail-on` (default `error`), the command could not run, a build failed, or `--output` could not be written.
- `2`: the command line is wrong.
- A query that finds nothing by a name you asked for, `explain` included, says so and ends with `0`.

## Building the PDF

`satex compile -f main.tex` builds the way your project says (`% arara:` lines, `Tectonic.toml`, `latexmkrc`), else with SaTeX's own build. `--system` picks one, such as `latexmk`. On a terminal it shows the passes, the log, the errors with their `file:line` and the files written. It names the program that ran, the `satex.yaml` files that apply and each log it read. `-v` shows the whole command and `satex query config` every changed setting. `--watch` keeps building (key `o` opens the log), `--view` opens the PDF, `--view-log` the log, and `--incremental` reruns TeX only while the auxiliary files change. Piped, it prints plain `satex: label: text` lines.

A `latexmkrc` and `% arara:` lines are programs of the project. They run only after you pass `--trust`, which is remembered for the folder.

| Key | Action |
| --- | --- |
| `Tab`, `1`-`4` | choose a pane |
| `j` `k`, arrows | scroll |
| `Enter` | open the selected `file:line` in your editor |
| `r` | rebuild |
| `?` | all keys |
| `q` | quit |

## Shell completion

```sh
satex completions install         # every shell you use
satex completions install zsh     # one shell
```

Tab then completes commands, query names (`satex query <Tab>`) and settings (`satex --set <Tab>`). To set it up yourself, add `source <(satex completions bash)` to `~/.bashrc`, or the `zsh` line to `~/.zshrc` after `compinit`. For fish:

```sh
satex completions fish > ~/.config/fish/completions/satex.fish
```

`elvish` and `powershell` work too.

## The playground on your machine

```sh
satex gui            # the project in this folder
satex gui thesis/    # or in another one
```

This opens the browser playground on your files. Edits are saved as you type. Unlike the web playground, it uses your installed packages and your TeX for the PDF, and it reads your `satex.yaml`. The PDF is built in a copy of the project, so no build files land in your folder. The analysis runs natively, which is faster than in the browser. The first build of a folder waits for your click on *Compile*, because a `latexmkrc` can run programs. The server only answers your own machine, and only with the secret in the printed address. `--no-open` just prints the address, `--port N` picks the port (8800 by default).

In the playground, *Draw* finds a symbol from your sketch, and Insert > Pictures > Draw a figure turns sketched boxes and arrows into TikZ.

## New projects

```sh
satex new --list              # the templates
satex new paper -t ID         # a project from a template in paper/
satex new paper --from URL    # a copy of another project
```

Files that exist are kept unless you pass `--force`. Nothing from a downloaded archive is run.

## Installing packages

`satex install -f main.tex` installs the packages your document loads that are missing. It asks first and never uses root on its own. `--dry-run` only prints the commands, `--usermode` installs into your own TEXMF tree.

## Cache archives

`satex cache export ARCHIVE` writes the caches into one file and `satex cache import ARCHIVE` reads it, for example on a CI machine. `satex cache build` prepares them ahead of a run ([caches](configuration.md#format-and-package-caches)).

## Package updates

```sh
satex query updates -f main.tex --set updates.fetch=true --set updates.changes=true
```

This lists which packages your document loads are `outdated`, `current` or `unknown`, and with `updates.changes` which commands, environments and options the new release `added`, `removed` or `changed`. Without `updates.fetch: true` nothing is downloaded and a package without a recent record is `unknown`.

## Shared code between packages

For maintainers of packages: `satex query clones` finds code copied between them.

```sh
satex query clones mypackage/ --installed               # what mypackage shares with installed packages
satex query clones mypackage.sty --against other/       # one file against one folder
satex query clones --installed                          # everything installed against everything
```

It reports identical files, copied blocks with file and lines, and pairs and families of packages that share much. `--within` also looks for copies inside one package, `--min-tokens` sets the smallest copy.
