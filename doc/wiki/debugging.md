<!-- generated from doc/src/wiki/debugging.md.in by satex-doc; do not edit -->

# Debugging a document

SaTeX runs your document the way TeX would, step by step. When a result looks wrong, you can watch that run. Each step is one thing TeX does: a macro expands, a primitive runs, a name gets a meaning, a conditional picks an arm. SaTeX can record every step and show it to you, on the terminal, in the editor or in the playground.

This page shows how to ask for the steps, how to read them, and how the debugger is built inside SaTeX.

## Start with a question

Pick the tool by the question you have.

| Question | Command |
| --- | --- |
| What does `\foo` mean here, and who defined it? | `satex query explain foo --at 42` |
| Which names are visible at this place? | `satex query scope --at 42:7` |
| What does line 12 do, step by step? | `satex trace --lines 12:12` |
| I want to walk through it myself. | `satex trace -i --from 12` |
| What did each top-level command do, in a few lines? | `satex trace --format compact` |
| Why did SaTeX lose track of a value? | `satex trace --state --format json --lines 12:12` |
| Where does the run spend its time? | `satex lint -vvvv` |
| Which gaps and limits did a run hit? | `satex query gaps -f doc.tex --stats` |
| Does a larger limit help? | `--set limits.<name>=<value>` |

`explain`, `scope` and `slice` answer from the finished run, so they cost no extra work. `trace` records each step while the run goes, so it reads the document again with recording on.

## The trace

`satex trace -f main.tex` prints one row per step of your own files. Packages, classes and the kernel stay hidden. `--include-internal` shows them too.

A row has these fields:

- `step` says what kind of step it is: `expand`, `execute`, `define`, `assign`, `condition`, `branch`, `open-group`, `open-file` and so on.
- `name` is the command, `file`, `line` and `col` its place.
- `depth` is how many macro calls the step runs inside. A step at depth 0 stands in your file. A step at depth 2 runs inside a call inside a call.
- `inserts` is the text a macro call puts back into the input.
- `detail` is the rest: the arm a test took, the meaning a name got.
- `sets` is the text the step typeset at its own place. `set_so_far` is the paragraph up to that step.
- `ahead` is the input that comes next.
- `fork` names the arms of undecided conditionals this path took, as `0.1`.

`index` numbers the steps of the whole trace. `--steps 120:120` records only the step that has the number 120 without it, and `--lines`, `--from` and `--to` number none anew. `--include-internal` adds steps, so it numbers them differently. The trace the editor opens on a line starts from a state kept near it, which numbered no step, so its `index` is empty there. `event` counts the rows recorded, wherever the run began.

A trace of a whole thesis has millions of steps, so narrow it down. `--lines FROM:TO` records only those lines and what their calls do. `--from` and `--to` take a position, `--steps` a range of step numbers. `--filter` keeps the rows a [query filter](queries.md) accepts. The [trace query](queries.md#trace) lists every option.

```text
satex trace -f main.tex --lines 10:11
satex trace -f main.tex --filter 'step=define'
satex trace -f main.tex --format json --include-internal --lines 10:10
```

To try a snippet without editing the file, `--inject TEXT --at LINE` reads the text there as if it stood in the file. It sees the definitions in force at that place.

## The stepper

`satex trace -i` opens the stepper. It shows three panes. The document pane lights the current token. The step pane shows the arguments the call took, what it becomes, and the calls it runs inside. The state pane shows the mode, the open groups and conditionals, and the meanings of the names ahead. A dot marks what changed since the step before.

Right steps forward and into a call. `o` steps over a call, `u` out of it. Down goes to the next line. A command such as `\begin{document}` runs thousands of kernel steps. The stepper says how many it skipped, and `i` opens them. The [stepper keys](queries.md#the-stepper) are listed with the trace query.

When the keys come from a pipe, as in a script, the stepper prints the steps one by one instead. Each line of input is one key: Enter for the next step, `o`, `l`, `s LINE`, `c` to run on and `q` to quit. `?` lists the keys.

## The state at each step

`--state` (or `trace_state: true`) gives each step the abstract state it ran in. This is the tool for a result that is too vague. Find the first step where a value turns unknown or where paths stop joining, and you have found the cause. The state lists the live paths and why the waiting ones stay apart, the choices this path took, the mode, the stacks, and every name ahead with its meaning or value. A value shows its type and what is known: exact, an interval, a set, or unknown. [The state at each step](queries.md#the-state-at-each-step) lists every key.

## Verbosity

`-v` to `-vvvv` show the run itself, on stderr, without a trace.

- `-v` names the files read, why a package cache was not used, and one line per build round.
- `-vv` adds a line every 100k tokens, so you see where a long run is.
- `-vvv` adds every expansion, and the checkpoints a build resumes from.
- `-vvvv` adds the hotspots, the source lines that cost the most steps. It also names each call SaTeX summarized or cut, why waiting paths stay apart, and why the run ended. Start here when a document runs slowly.

`--stats` prints one line of resource use, and `--timings` the time of each phase. `SATEX_WHY_APART=1` prints, each time the number of waiting paths reaches a new peak, what keeps those paths from joining.

## In the editor and the playground

In the playground, right-click a command and choose **Trace expansion**. The trace opens as a tree of calls. Right steps forward, Shift+Right steps over a call, Up goes out of it and Left back. A switch shows the package and kernel steps too. With *dev mode* on in the settings, each step shows its domains, the menu offers **Inspect state here**, and the trace exports as JSON or CSV. In VS Code, **Trace Expansion Here** asks for a text, runs `satex trace --inject` at the cursor, and steps through the result with **Trace: Next Step** and **Trace: Previous Step**.

## How it works inside

Debugging is kept out of the analysis on purpose. The core has one hook. Each time the machine takes a step, it calls `Machine::record_with` in `crates/core/src/analysis/machine/record.rs`. With `trace: true` this appends one event to the run's trace: the kind of step, the name, the place, the depth, the input ahead and, in dev mode, the state. With `trace: false` the hook returns at once, so a normal run pays one test per step. The range options decide in the same hook which steps to keep.

Everything else lives in the debugger plugin, `crates/reports/src/queries/debug.rs`. It turns events into records and offers the walks every front end needs.

- `steps` builds the records of the steps you keep, and `Steps::record` builds one. A record joins its event with what the run found out: the text a call inserts, the text a step set, and the registers a name stands for.
- `Fields` reads a record's fields the same way everywhere. A missing field reads empty.
- `calls` lists the calls a step runs inside, `within` the steps one call runs. Both read only `depth`.
- `user_code` says whether a step belongs to your own files.
- `compact` writes the short summary of `--format compact`.

The front ends read only records. `satex trace` prints them. The stepper and the line stepper walk them. `query --request` and the language server's `satex/query` send them to the playground. `satex-doc` turns them into the step-by-step films of [how SaTeX works](how-satex-works.md). So a new front end needs no access to the analysis, and a field added to the record shows up everywhere.
