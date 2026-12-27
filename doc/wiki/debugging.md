<!-- generated from doc/src/wiki/debugging.md.in by satex-doc; do not edit -->

# Debugging a document

SaTeX runs your document step by step, as TeX would. If a command does something you did not expect, you can watch those steps: a macro expands, a command gets a new meaning, a conditional picks an arm. You can look at them in the terminal, in the editor or in the playground.

## Start with a question

Pick the row that matches what you want to know, then run its command with your own file and line.

| Question | Command |
| --- | --- |
| What does `\foo` mean at line 42, and where was it defined? | `satex query explain foo --at 42 -f main.tex` |
| Which commands can I use at line 42? | `satex query scope --at 42:7 -f main.tex` |
| What does line 12 do, step by step? | `satex trace -f main.tex --lines 12:12` |
| I want to walk through it myself. | `satex trace -f main.tex -i --from 12` |
| What did each command do, in a few lines? | `satex trace -f main.tex --format compact` |
| Why does SaTeX not know a value here? | `satex trace -f main.tex --state --format json --lines 12:12` |
| Which parts could SaTeX not run? | `satex query gaps -f main.tex` |
| Why is the run slow? | `satex lint -f main.tex -vvvv --set cache.document=false` |
| Would a larger limit help? | `satex lint -f main.tex --set limits.<name>=<value>` |

`lint` runs the document as the editor does, and `-vvvv` reports where the work went ([verbosity](#verbosity)). The limits are listed in [configuration](configuration.md).

[`explain` and `scope`](queries.md#explain) look up what SaTeX already found. `trace` records every step, so it reads the document again.

## The trace

A trace shows what your document did, one step after another. Use it when a command does something you cannot explain from the source.

`satex trace -f main.tex` prints one row per step in your own files. It hides what packages, classes and the LaTeX kernel do. `--include-internal` shows that too.

Here is the trace of a `\newcommand` line. The first step expands `\newcommand`, the second is the new definition of `\highlight`:

```text
$ satex trace -f samples/paper.tex --lines 10:11
index  step    name         detail                        file       
34     expand  \newcommand                                paper.tex  @ paper.tex:11:1
35     define  \highlight   \long macro:#1->\textbf {#1}  paper.tex  @ paper.tex:11:13
```

A row has these fields. The table shows only some of them, and `--format json` has all:

| Field | Meaning |
| --- | --- |
| `step` | the kind of step: `expand`, `execute`, `define`, `assign`, `condition`, `branch`, `open-group`, `open-file` and so on |
| `name`, `file`, `line`, `col` | the command and where it stands |
| `depth` | how many macro calls the step is inside: 0 is your file, 1 is inside one call |
| `inserts` | the text that a macro call puts back into the input |
| `detail` | the rest, such as how a test came out or what meaning a name got |
| `sets` | the text the step typeset, and `set_so_far` the paragraph up to here |
| `ahead` | the input that comes next |
| `fork` | SaTeX cannot decide every conditional (`\if…`), for example one that tests a value typed at a prompt. It then follows both arms, and each way through the document is a path. This field names the path of the step: the arm taken at each such conditional, counted from 0, so `0.1` is the first arm of the first and the second arm of the second |

`--format json` also has `index` and `event`. `index` numbers the step within the whole trace, so it stays the same when you keep only some lines. `--include-internal` adds steps and therefore changes it. `event` numbers only the rows that were kept. When the editor traces a single line, it starts from a saved state near that line and not from the beginning, so it leaves `index` empty.

A whole document takes many steps, and a trace keeps at most `limits.trace` (200000) of them, so narrow it down:

```text
satex trace -f main.tex --lines 10:11
satex trace -f main.tex --filter 'step=define'
satex trace -f main.tex --include-internal --lines 10:10
```

`--lines FROM:TO` records only those lines and what their commands do. `--from`, `--to` and `--steps` set other limits, and `--filter` keeps the matching rows. The [trace query](queries.md#trace) lists all options. To try a command without editing the file, use `--inject TEXT --at LINE`: SaTeX reads TEXT at that line as if you had typed it there.

## The stepper

The stepper lets you walk through the run by hand, like a debugger, when a long trace is too much to read at once.

`satex trace -i` opens the stepper. One pane shows your document with the current token highlighted. One shows the step: the arguments of a macro, what it becomes and which calls it is inside. One shows the state: whether TeX is inside a paragraph, between paragraphs or in math (its mode), which groups (`{…}`, environments) and conditionals (`\if…`) are open, and what the next commands mean. A dot marks what changed since the step before.

Right goes forward and into a macro call, `o` skips the call, `u` leaves it and Down goes to the next line. A command such as `\begin{document}` runs thousands of kernel steps. The stepper says how many it skipped, and `i` opens them. See [all keys](queries.md#the-stepper).

If the keys come from a pipe, as in a script, the stepper prints the steps one by one. Each input line is one command: Enter for the next step, `o`, `l`, `s LINE`, `c` to run to the end, `q` to quit and `?` for help.

## The state at each step

Sometimes you need to know what SaTeX knew at a step, not only what it did.

`--state` (or `trace_state: true`) records with every step what SaTeX knew at that moment. Use it when a result is vague, for example when the typeset text says `⟨?⟩`: find the first step where the value becomes unknown. The state also lists the paths SaTeX is following, the conditionals it could not decide, and the meaning or value of every command ahead. A value is exact, a range, a set of possibilities or unknown. [The state at each step](queries.md#the-state-at-each-step) lists every field.

## Verbosity

These switches show how the run itself went: which files it read, how far it got and why it was slow.

`-v` to `-vvvv` report on the run itself, on standard error. No trace is needed.

- `-v` names the files read and prints one line per round. A round is one pass over the document, like one LaTeX run that you repeat until references are stable. SaTeX also saves what each package did, so that later runs need not run it again, and `-v` says why such a saved result was not used.
- `-vv` adds a line every 100k tokens, so you see how far a long run is.
- `-vvv` adds every macro expansion.
- `-vvvv` adds the source lines that cost the most work, the macro calls that SaTeX did not run in full (it summarized them or cut them short), why paths stay apart and why the run ended. Start here if a document is slow. If SaTeX takes the whole result from its cache, it does not run the document and has nothing to report, so add `--set cache.document=false`.

`--stats` prints one line about files, tokens, memory and time. `--timings` prints the time of each phase.

## In the editor and the playground

You can trace a command without a terminal, from the right-click menu.

In the playground, right-click a command and choose **Trace expansion**. The steps open as a tree of macro calls. Right goes to the next step, Shift+Right skips a call, Up leaves it and Left goes back. A switch also shows the steps inside packages and the kernel. With *dev mode* on in the settings, each step shows what SaTeX knew there, the right-click menu offers **Inspect state here**, and the JSON and CSV export include the state.

In VS Code, **Trace Expansion Here** asks for a piece of LaTeX, traces it as if it stood at the cursor and opens the steps in a table. **Trace: Next Step** and **Trace: Previous Step** walk through them.

## For contributors

This is for people who change SaTeX and want to add to what a trace shows.

The machine records one event per step in `Machine::record_with` (`crates/core/src/analysis/machine/record.rs`). With tracing off, it returns at once. `crates/reports/src/queries/debug.rs` turns the events into records. `satex trace`, the stepper, the language server's `satex/query` (used by the playground) and `satex-doc` (the program that builds these wiki pages) read only these records, so a field added to a record is available to all of them. `SATEX_WHY_APART=1` prints, each time more paths wait than ever before, what keeps them from joining.

### Adding a diagnostic

1. Add one line to `codes!` in `crates/tex/src/code.rs`: variant, code, and how far the run got (`Followed`, `Skipped`, `NotRun` or `Lacks`, each with a severity, or `LintOnly` for a rule).
2. Name in `{ … }` only the `Meaning` fields that differ from the defaults. Each field's comment says what it changes.
3. Raise it with `diagnose(Code::…, span, message)` (`diagnose_as` where one site differs in severity), or give it to a lint `Rule` as its `code`.
4. A lint rule also needs its number in `crates/reports/src/data/lint-numbers.txt`.
