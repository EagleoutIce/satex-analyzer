# The package database

Two commands from a clone, in any order and again at any time. They need `cargo build --release --bin satex`, a TeX
Live, Python 3.12 and, for the page, `esbuild` and `pdftocairo`; what is missing they say in one sentence.

```sh
python3 scripts/texdb.py collect   # asks satex about the installed TeX Live; goes on where it was stopped
python3 scripts/texdb.py serve     # http://127.0.0.1:8030/db/, which follows the collection
python3 scripts/test_texdb_e2e.py  # both on six small packages, in two minutes, with node and Chromium
```

`collect` leaves other work its room: one satex at a time unless `--jobs` says more, more than one only while the load
is low, none without free memory and disk. `target/texdb/status.txt` says how far it is, what failed and why. Useful:
`--first pgf,book.cls`, `--packages geometry`, `--tree 2025=/usr/local/texlive/2025` for each release to compare,
`--help` for the rest. `.github/workflows/texdb.yml` runs the same program twice a day.

Every run of satex has the same few environment variables, none of them yours, and no texmf tree beside the release's.
`serve` fetches the package lists of CTAN and MiKTeX. With `--offline` in a fresh clone it says "no CTAN list" and
leaves out the packages that only CTAN has.

# The package pack, schema 2

What satex found out about the packages of TeX Live, CTAN and `scripts/packages-extra.txt`. `scripts/texdb.py pack`
writes it, the site is built from it, and a program that has no TeX installed can read it alone. All text is UTF-8, all
JSON has sorted keys. A `.xz` file holds one JSON value.

**What TeX code does is satex's word alone.** Every fact about a package's code comes from a record of a satex run. The
scripts open a TeX file for its digest only. The names of files, revisions and dependencies are those of TeX Live's
package list, the descriptions those of CTAN's catalogue, both by the packages' authors.

**Unknown and none are different.** A field that is absent or `null` was not found out. An empty list, `""` or `0` was:
there is none. A run that a limit of time ended is never a fact, its package is named under `open`.

## Files

- `meta.json`: `schema`; `satex`, the programs that made the records, as `VERSION (COMMIT)`; `steps`, the limit of a
  run; `releases` `{year: {clock, kernel, list}}`: the date every run took for today, the date of its LaTeX, a digest
  of its package list
- `pages-NN.json.xz`: `pages` `{package of TeX Live: page}` and `ctan` `{package only CTAN has: page}`, dealt over 16
  files by name
- `containers.json.xz`: `release`; `packages` `{name: [revision, bytes, SHA-512]}` of the container
  `archive/NAME.rREVISION.tar.xz` in `tlnet`; `files` `{file name: package, or several}` for TeX and BibTeX files. The
  newest release changes daily: a sum fits its revision only
- `catalogue.json.xz`: CTAN's catalogue: `packages` `{key: record}` and `people` `{id: name}`
- `tlpdb-NN.xz`: `texlive.tlpdb`, the package list of a TeX Live release, for when its servers do not answer
- `news.json.xz`: The last check of CTAN and TeX Live, `null` before the first: `checked`, its date; `events` `[{date,
  at, what, name, before}]` of three months, `at` `ctan` or `texlive`, `what` `new`, `updated`, `renamed` (it was
  `before`) or `withdrawn`; `failed` `{at: {package: why}}`, those that keep an older record and are run again;
  `ctan`, `texlive`, `modified`, `through`: what the next check compares with; `satex`,
  the state of its sources; `parts` `{part: {missing, stale, died, ran, satex}}`, a part being a release, `ctan` or
  `extra`: the runs that have no record yet, `null` where a job did not end, the records of another satex, how often in
  a row a job did not end, the day and the satex of the last run. The next night goes on by it
- `rest.json.xz`: `git`, the packages from elsewhere with their page; `kernel`, the names LaTeX has before any
  package; `dates` `{year: LaTeX's date}`; `open` `{year: {package: {run: why}}}`, the runs without a result
- `timing.json.xz`: What depends on the machine of the collection: `machine`, `ms`, `costs`, `days` `{pages, ctan,
  git: {package: [day of the last run or null, seconds]}}`, days since 1970. No fact about a package

## A page

- `tl` (year): The release the facts are of
- `main`, `files` (text, list): The file its runs begin with, and those it reads of its own, below `texmf-dist/`
- `revs`, `versions`, `dates` (`{year: …}`): Its revision in TeX Live, its version and date by its own word
- `cmds` (list): Commands and environments a document may use, see below
- `changed` (list): Commands of LaTeX or of another package that it sets anew, in the same form
- `options`, `keys` (list): What the package takes in `tl`, without the rules: `n` name, `kind`, `type`, `default`, `choices`, `sets`. All of
  them
- `own` (`{file: {ident, loads, engines, versions, works, ran, tls}}`): The same of each style and class by itself
- `models` (`{file: {models, in, open, use}}`): What `satex query feature-model` says of each style and class: `models`
  `[rows]`, each once; `in` `{year: its place in models}`; `open` `{year: why there is no whole model}`, never the same
  as no options, which is a model without rows; `use` `[preamble, name]`, how a document loads a file that extends a package. A row has the fields of the query, below `texmf-dist/`, without the
  empty ones: `effects` is left out where it is `exact`, and `alternatives` are the others of its `group`
- `loads` (list): `[package, class or file, name, who loads it, date, state]`, the state `read`, `missing`, or
  `undecided` where satex could not tell whether the load is made
- `uses` (`{file: option}`): The styles and classes its own files load, with the option that does, `""` for none
- `engines` (`{program: state}`): What satex says of its main file under each program it was loaded in, see below
- `analyzed` (map): What the facts come from: `by` the SaTeX, `version` and `rev` of the package, `of` the release,
  CTAN's date or the tag, `now` the newer revision that `of` ships, `why` a run is missing
- `works` (`{year: ok or MESSAGE}`): Whether it loads, in pdfLaTeX or in the first of `runsin`: its main file, in a
  release where that one was not run the main one of those that were
- `runsin`, `shell` (list, true): The programs it loads in where pdfLaTeX is none, and that it needs `-shell-escape`
- `tls` (`{year: {to, gone, sig, new}}`): What changed up to the release `to`
- `ran` (list): The releases it was run in
- `lint`, `lintAll` (list, number): `[severity, rule, file, line, message]`, the first hundred, and how many there are.
  Absent where no lint ran to its end, or where satex did not say which findings hold on every path
- `unchecked` (list): What no run has found out yet: `signatures`, `lint`
- `unexplained` (number): Commands whose arguments are not known yet

## A command

- `n`, `k`: The name with its `\`, or `env:NAME` for an environment on the site, and what it is: `macro`, `environment`, `register`, `primitive`
- `args`: Its arguments, a letter each: `m` in braces, `o` in brackets, `s` a star, `l` up to a brace, `d…`, `r…`,
  `e…` as xparse has them. `""`: it takes none. As in `satex query explain`
- `sig`, `use`: The same with defaults as xparse writes it, and a call to show. `use` is `""` for one that takes
  nothing
- `f`, `l`: The index in `files`, and the line it is defined in
- `doc`, `man`: The manual's words, and 1 where a manual describes it
- `maybe`: 1: satex is not certain of the arguments
- `fx`: Names it defines
- `fam` (list): The key families its optional or key argument reads, as `query options` finds them: its options are the
  `keys` `FAMILY/NAME`, of this page or of one it loads. Absent: none found, or not asked yet
- `in` (list): Where the command stands, absent if everywhere: environment names, and `\name` for the argument of a
  command. Only the innermost ones. The site's search has the same by name in `in/`: `{name: {row: places}}`
- `also` (list): Places where the command means something else. `again`: 1: the name exists elsewhere with another
  meaning, the row is the one in `in`
- `untried` (number, of a page): Commands whose argument was not tried as a place

## What satex says of an engine

A program that is absent was not analyzed: of an older release those after the first that loads the file, and those of
Japanese for a LaTeX file that no other loads. A file for plain TeX is asked in `tex`, `pdftex`, `xetex`, `luatex`,
`ptex`, `uptex` and `euptex`.

- `ok`: It loads
- `fails: MESSAGE (FILE, line N)`: It raises this error, and loads in another program
- `error: MESSAGE (FILE, line N)`: It raises this error, and was found to load in none
- `open: REASON`: The run was cut off, or its error may come of what satex could not follow

The number in `meta.json` goes up when a field changes its meaning or goes away, not when one is added.

## What the check compares

`texdb.py check` compares with the last pack name by name (`scripts/pkgdb/gone.py`). Each package, command, key,
option, manual sentence, date and engine that is gone while what it was read from is unchanged fails the job and is
listed in its log. A field that nothing has any more also keeps the pack from being published.
