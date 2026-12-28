<!-- generated from doc/src/wiki/debugging.md.in by satex-doc; do not edit -->

# Debugging a document

To see what line 12 does, one step per row:

```sh
satex trace -f main.tex --lines 12:12
```

The editor and the playground [show the same steps](#in-the-editor-and-the-playground).

## Start with a question

| Question | Command |
| --- | --- |
| What does `\foo` mean at line 42, and where was it defined? | `satex query explain foo --at 42 -f main.tex` |
| Which commands can I use at line 42? | `satex query scope --at 42:7 -f main.tex` |
| I want to walk through line 12 and on. | `satex trace -f main.tex -i --from 12` |
| What did each command do, in a few lines? | `satex trace -f main.tex --format compact` |
| Why does SaTeX not know a value here? | `satex trace -f main.tex --state --format json --lines 12:12` |
| Which parts could SaTeX not run? | `satex query gaps -f main.tex` |
| Why is the run slow? | `satex lint -f main.tex -vvvv --set cache.document=false` |
| Would a larger limit help? | `satex lint -f main.tex --set limits.<name>=<value>` ([limits](configuration.md#configurable-limits-for-the-analysis)) |

## The trace

Here `\newcommand` is expanded and then defines `\highlight`:

```text
$ satex trace -f samples/paper.tex --lines 10:11
index  step    name         detail                        file       
34     expand  \newcommand                                paper.tex  @ paper.tex:11:1
35     define  \highlight   \long macro:#1->\textbf {#1}  paper.tex  @ paper.tex:11:13
```

Only your own files are shown. `--include-internal` adds the steps in packages and LaTeX itself. `--filter 'step=define'` keeps only definitions ([all options](queries.md#trace)).

`--format json` adds more per step: `depth` (how many macro calls it is inside), `inserts` (the text a macro puts into the input), `sets` (the text typeset) and `fork`. A `fork` of `0.1` means: SaTeX could not decide two conditionals, and this step is on the first arm of the first and the second arm of the second.

## The stepper

`satex trace -i` steps through the run like a debugger. It shows your document with the current token, what the command turns into and which groups, conditionals and definitions are in force.

Right goes forward, `o` skips over a call, `u` leaves it, Down goes to the next line, `?` shows [all keys](queries.md#the-stepper). If the keys come from a pipe, it reads one command per line instead.

## The state at each step

If the typeset text shows `⟨?⟩`, SaTeX does not know a value. Run with `--state` and find the first step where it becomes unknown. Each step then lists the meaning and value of the names ahead and the conditionals SaTeX could not decide ([all fields](queries.md#the-state-at-each-step)).

## Verbosity

- `-v` names the files read, and why a saved package result was not reused.
- `-vv` adds a line every 100k tokens.
- `-vvv` adds every macro expansion.
- `-vvvv` adds the source lines that cost the most. Start here if a document is slow. Add `--set cache.document=false`, else a cached result has nothing to report.

`--stats` prints files, tokens, memory and time, `--timings` the time of each phase.

## In the editor and the playground

In the playground, right-click a command and choose **Trace expansion**. A tree of macro calls opens: Right steps, Shift+Right skips a call, Up leaves it, Left goes back. With *dev mode* on in the settings, **Inspect state here** also shows what SaTeX knew.

In VS Code, **Trace Expansion Here** traces the command at the cursor. `Alt+]` and `Alt+[` move between steps.

## For contributors

`Machine::record_with` (`crates/core/src/analysis/machine/record.rs`) records one event per step, and `crates/reports/src/queries/debug.rs` turns them into the rows that all views read. `SATEX_WHY_APART=1` prints what keeps paths from joining.

### Adding a diagnostic

1. Add one line to `codes!` in `crates/tex/src/code.rs`: variant, code, and how far the run got (`Followed`, `Skipped`, `NotRun`, `Lacks` or `LintOnly`).
2. Set in `{ … }` only the `Meaning` fields that differ from the defaults.
3. Raise it with `diagnose(Code::…, span, message)`, or give it to a lint `Rule` as its `code`.
4. A lint rule also needs its number in `crates/reports/src/data/lint-numbers.txt`.
