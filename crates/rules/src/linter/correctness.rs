use crate::analysis::facts::{APPROXIMATED, Code, Fault};
use crate::util::ends::Ends as _;
use std::path::{Path, PathBuf};

use crate::analysis::facts::{LoadStatus, MeaningKind, Occurrence};
use crate::analysis::graph::ControlDep;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::engine::tex::{CatcodeTable, FileId, Span, Sym};
use crate::linter::fix::{Applicability, Fix, Pos, Scan};
use crate::linter::shared::{Unsure, arms, own_runaway};
use crate::linter::{Category, Place, Ref, Report, Rule, Severity, Source};
use crate::util::nearest::{closest, meant};
use crate::util::plural;
pub use satex_reports::linter::correctness::*;

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::PackageCallError,
        since: "0.2.5",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "a package command fails on some call",
        explanation: "\
When you analyze a package or class itself, satex calls each command it
defines once, the way a static analyzer checks a function: every mandatory
argument holds unknown text and optional ones are left out.  A TeX error
that call raises (an undefined command, a missing number, a runaway
argument) is one some document using the package will meet.

The rule reports it at the definition, with TeX's message.  Unknown text
over-approximates every argument, so the error may need a particular
argument: check what the command does with it.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: package_call_error,
    },
    Rule {
        code: Code::UndefinedGlossaryEntry,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "glossary entry never declared",
        explanation: "\
`\\gls` and its relatives name an entry that no `\\newglossaryentry`,
`\\newacronym`, `\\acro` or `\\DeclareAcronym` declares.  A real run stops
with `Glossary entry ... has not been defined`.

Fix by declaring the entry, or by correcting the key.",
        references: &[Ref { source: Source::Glossaries, at: "Defining glossary entries" }],
        fixes: &[],
        engines: &[],
        run: undefined_glossary_entry,
    },
    Rule {
        code: Code::ShellEscape,
        since: "0.1.0",
        category: Category::Security,
        severity: Severity::Warning,
        summary: "document runs a program",
        explanation: "\
A document can hand a command to the shell: by `\\write18`, by a file name that starts
with `|` (`\\input|\"cmd\"`, `\\openin`, `\\openout`), and in LuaTeX by `os.execute`,
`io.popen` and `os.spawn`.  Such a command can do whatever you can do.  The
engine runs it when it was started with `-shell-escape`, or when the program is one
of `shell_escape_commands` in `texmf.cnf`.  `shell_escape` in `satex.yaml` says how
this build starts it.

The finding is a warning where the build runs any program, an error where the build
refuses this one, and a note where TeX Live allows it to every document.

Fix by removing the call, or by allowing this one program as
`build-shell-escape-missing` says.  Read the command first if you did not write the
document.",
        references: &[
            Ref { source: Source::Pdftex, at: "-shell-escape" },
            Ref { source: Source::TexLive, at: "shell_escape_commands" },
        ],
        fixes: &[],
        engines: &[],
        run: shell_escape,
    },
    Rule {
        code: Code::MissingGraphic,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "image missing for this output",
        explanation: "\
`\\includegraphics` names a file that graphicx cannot find, with any extension
in `\\Gin@extensions`, beside the document or on `\\graphicspath`.  Which
extensions count is the driver's (pdftex.def, dvips.def, xetex.def), so it
follows the output.

Fix by adding the file, or by producing the format the driver reads.",
        references: &[Ref { source: Source::Graphics, at: "4.4" }],
        fixes: &[],
        engines: &[],
        run: missing_graphic,
    },
    Rule {
        code: Code::Expl3SignatureMismatch,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "expl3 argument signature mismatch",
        explanation: "\
An expl3 name carries its signature after the colon
([interface3](https://ctan.org/pkg/expl3), \"Naming conventions\"): one letter
per argument, `N` a single token, `n` a braced group.

What the function really consumes (the calls the run saw, or probe input
for one the document defines) takes a different number of arguments, or an
optional one or a star, which no expl3 signature has.  A `\\foo:nn{a}{b}` whose
function takes one argument leaves the second for whatever follows.

Fix by renaming the function to the signature it has, or its parameter
text.",
        references: &[Ref { source: Source::Interface3, at: "1.1" }],
        fixes: &[],
        engines: &[],
        run: expl3_signature_mismatch,
    },
    Rule {
        code: Code::UnguardedRecursion,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "recursion that never stops",
        explanation: "\
The run saw the macro's expansion reach the macro again, could not see the
recursion end, and found no conditional (no `\\if…`, `\\else` or `\\fi`) to
end it, in any macro of the cycle or in one their replacement texts name.  A
macro nothing expands is judged by the names its replacement text holds, and
it calls a name only where the name stands to be expanded: not inside braces,
not as the target of a definition or after `\\string`, and not as a quark
(`\\def\\q{\\q}`, compared and never expanded).  A real run expands until
TeX runs out of memory:
`TeX capacity exceeded, sorry [main memory size]`.

A loop with a test is reported too, where it comes back to the state it was in:
`\\loop\\ifnum\\n<5 \\repeat` never changes `\\n`.  It is an error where TeX surely
runs it, and a warning where only some runs do.

Fix by adding the test that stops it, or by removing the self-reference.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: unguarded_recursion,
    },
    Rule {
        code: Code::UndefinedControlSequence,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "undefined command",
        explanation: "\
The name has no meaning at the point it is used, so a real run would stop with
`Undefined control sequence`.  When the message says \"not on every path\", the
definition sits in a conditional arm that this use does not depend on.

Fix by loading the package that provides it, defining it before the use, or
correcting the spelling.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 27" }],
        fixes: &[LOAD_FIX],
        engines: &[],
        run: undefined_control_sequences,
    },
    Rule {
        code: Code::RaisedError,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "TeX error in the document",
        explanation: "\
Running the document reaches `\\errmessage`, which every LaTeX error
(`\\PackageError`, `\\msg_error:nn`, the kernel's own) ends in: a real run
stops there.  A more specific rule that explains the same error reports it
instead.  An error reached only on a path satex could not decide, or after it
lost track of the mode, is not one a real run need reach, and is not reported.
A runaway in package code over an argument the document leaves open is the
document's error too: it is shown at the call that opens it.

The common errors come with a fix read off the source.  Safe ones write out
what TeX's recovery does: a `}` that closes no group is deleted, a `\\\\` with
no line to end, a bare length gets its `pt`, `\\csname` its `\\endcsname`
before the first command that does not expand.  The others guess the intent
and need a review: an argument that never closes is closed at the end of its
line (or of its paragraph, offered too), a math-only token is set as a
formula, an `&` past the last column repeats the last column of the table's
preamble, an `&` in text becomes
`\\&`, text before a `\\begin{document}` the file lacks gets one, `\\item`
outside a list gets an `itemize`, a second script of one kind on a nucleus
braces the first scripted nucleus (`{x^2}^3`).  A package's own order check
(`cleveref must be loaded after hyperref`) moves its load there (safe).  A `{` still open at `\\right`
is closed right before it (safe), at `\\end` too (a review).",
        references: &[],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: raised_errors,
    },
    Rule {
        code: Code::Utf8ReadAsBytes,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "UTF-8 text read by an 8-bit input encoding",
        explanation: "\
pdfTeX reads bytes.  Under `inputenc`'s `utf8` the first byte of a UTF-8
character takes the bytes after it as its arguments and sets one character.
Under an 8-bit encoding (`latin1`, `cp1252`, ...) each byte is a character of
its own, so `ü` written in UTF-8 comes out as `Ã¼`.  pdflatex says nothing.
Under `utf8` a command that takes text byte by byte, as listings does, splits
the character too, and the message names that reader instead.

The rule reads what the run did: a valid UTF-8 sequence in the document's
source whose every byte the run expanded as a character of its own, where
`utf8` would take the bytes after the first as arguments.  It is reported once
per file.

Fix by saving the file in the encoding the document declares, or by declaring
`\\usepackage[utf8]{inputenc}` (the default since LaTeX 2018).  In a listing,
give each such character with the key `literate`.",
        references: &[Ref { source: Source::Source2e, at: "utf8ienc.dtx" }],
        fixes: &[],
        engines: &[],
        run: utf8_read_as_bytes,
    },
    Rule {
        code: Code::PrintedNoValue,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "the page shows -NoValue-",
        explanation: "\
An optional argument of type `o` or `d` that a call leaves out holds the marker
`-NoValue-` (usrguide, \"Commands and environments with special arguments\").  A
command that prints the argument without a test prints the marker.  LaTeX says nothing.

Reported is the marker in the typeset text.  Typed out, or shown as code, it is meant.

Fix by testing the argument with `\\IfNoValueTF{#1}{…}{…}` or by giving it a default:
`O{…}` in place of `o`.",
        references: &[Ref { source: Source::Source2e, at: "ltcmd.dtx" }],
        fixes: &[],
        engines: &[],
        run: printed_no_value,
    },
    Rule {
        code: Code::AtOutsideMakeatletter,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "internal command read as \\@ and letters",
        explanation: "\
In a document `@` is no letter, so `\\@title` is the command `\\@` followed by the five
letters `title`.  In a paragraph TeX reports no error and sets the letters.

Reported is a `\\@` the run calls whose next letters complete the name of a command.
`NASA\\@.` is fine.

Fix by putting the line between `\\makeatletter` and `\\makeatother`, or by moving it into a
package.",
        references: &[Ref { source: Source::TeXWeb, at: "§ 354" }],
        fixes: &[],
        engines: &[],
        run: at_outside_makeatletter,
    },
    Rule {
        code: Code::MissingCharacter,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "character the font does not have",
        explanation: "\
A character the current font has no glyph for is dropped: TeX sets nothing, adds no
space and only writes `Missing character: There is no ^^c3 in font cmr10!` to
the log, where `\\tracinglostchars` asks for it (tex.web § 1036).  The text then
lacks the letter, as `Gre` for `Grüße` written in UTF-8 in plain TeX, whose
8-bit fonts read each byte of a UTF-8 character as a character of its own.

The same holds for the OpenType fonts of XeTeX and LuaTeX: Latin Modern, their
default, has no Greek, Hebrew or Chinese letters, and `μέθοδος` leaves a gap.

The rule reads the font's TFM metrics or the character map in the font file.  It
reports a character only where the font is known and really lacks it.  Characters
missing one after another in one font, with only spaces between them, are one
finding: it names the first and the last place and how many the document wrote.
Math fonts, variable fonts and fonts satex cannot find are not checked.

`\\nullfont` has no character at all.  It is the font in force until one is chosen,
so text above `\\documentclass` is lost as a whole.

Fix by choosing a font encoding or an input encoding that has the character
(`\\usepackage[T1]{fontenc}`, `\\usepackage[utf8]{inputenc}`), or a font that has it
(`\\newfontfamily\\greekfont{…}` of fontspec, `\\babelfont`).",
        references: &[Ref { source: Source::TeXWeb, at: "1036" }],
        fixes: &[],
        engines: &[],
        run: missing_character,
    },
    Rule {
        code: Code::MissingEnd,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "document has no end",
        explanation: "\
Every path of the run reads the document to its end without meeting TeX's
`\\end`: plain TeX's `\\bye`, or LaTeX's `\\end{document}`.  TeX then stops
with `*** (job aborted, no legal \\end found)` and writes no last page.  A file
that is no document of its own (a chapter `\\input` by another) ends this way
by design and is not reported.

Fix by ending the document with `\\bye` (plain TeX) or `\\end{document}` (LaTeX).",
        references: &[Ref { source: Source::TeXbook, at: "chapter 23" }],
        fixes: &[END_FIX],
        engines: &[],
        run: missing_end,
    },
    Rule {
        code: Code::OpenAtEnd,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "group or conditional still open at the end",
        explanation: "\
TeX's `\\end` meets a group or a conditional that never closed.  TeX notes it
in the log, `(\\end occurred inside a group at level 1)` or `(\\end occurred
when \\iftrue on line 3 was incomplete)`, and ends the job anyway: it is no
error, but a `{` or `\\begingroup` without its end, or an `\\if` without its
`\\fi`, is likely a mistake.  Each finding stands at the text that opened the
level, the document's call where a macro opened it.  Macro sets that leave a switch open on purpose
(WEB's `\\ifon`) get the note too.

Fix by closing the group or the conditional before the end.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 23" }],
        fixes: &[],
        engines: &[],
        run: open_at_end,
    },
    Rule {
        code: Code::CausedLibraryError,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "package error caused by the document",
        explanation: "\
An engine error such as `Argument has an extra }` arises inside package code.
The cause is the document's own call into that code.  The finding sits at
that call and names the package line where the error arose.  An error a real
run surely prints for that line (`Missing number`), and a runaway over the
document's own unclosed argument, are `raised-error`'s instead: this rule
shows the rest.  Each call and error code is one finding, with a count when
it repeats.

When satex had to approximate on the way, the error may not be TeX's: it is
a precision note, not a finding.  An exact error after such a one may be its
echo, as TeX's recovery left a state that may not be TeX's.  The finding is
then a warning that names the earlier error.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 27" }],
        fixes: &[],
        engines: &[],
        run: caused_library_errors,
    },
    Rule {
        code: Code::UndefinedEnvironment,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "undefined environment",
        explanation: "\
`\\begin{name}` expands `\\name`, and nothing defines it.  A real run reports
`Environment name undefined`.

Fix by loading the package that provides the environment or by defining it with
`\\newenvironment{name}{…}{…}`.",
        references: &[Ref { source: Source::Source2e, at: "ltmiscen.dtx" }],
        fixes: &[LOAD_FIX],
        engines: &[],
        run: undefined_environments,
    },
    Rule {
        code: Code::UnresolvedFile,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "file not installed",
        explanation: "\
The file was searched for in the document's directory, the configured search
paths and the TEXMF trees, and not found. Case mismatches on case-insensitive
filesystems are also reported: they work on Windows or macOS but break on Linux.
`satex query project` shows which installation was searched.
Where every installed file is listed, a class or package not found stops
LaTeX (`File … not found`) and the finding is an error. In the playground,
which fetches packages as they are named, it stays a warning.

Fix by installing the package, adding its directory to `search_paths` in
`satex.yaml`, pointing `texmf.roots` at the right installation, or
(for case mismatches) renaming the file to match the requested name. The
quick fix deletes the load of a package not installed.",
        references: &[Ref { source: Source::Chktex, at: "27" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unresolved_files,
    },
    Rule {
        code: Code::OptionClash,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "package loaded with clashing options",
        explanation: "\
LaTeX loads a package once.  A second `\\usepackage` with options the first one
did not have raises `Option clash for package`.

Fix by giving all the options to the first load, or by using
`\\PassOptionsToPackage` before it.",
        references: &[Ref { source: Source::Source2e, at: "ltclass.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: option_clash,
    },
    Rule {
        code: Code::AlreadyDefined,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "command already defined",
        explanation: "\
`\\newcommand` refuses to redefine and raises `Command … already defined`.
The finding names the definition it ran into: the package that made it, or
its place in the document.

The same definition again is no conflict: `\\providecommand` keeps the first,
and the fix uses it.  A package's command is that package's: `\\renewcommand`
overrides it where the package uses it too (amsmath's `\\text` inside its own
math), so another name is often the better fix.  Else use `\\renewcommand` if
the redefinition is intended, or pick another name.",
        references: &[Ref { source: Source::Source2e, at: "ltdefns.dtx" }],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: already_defined,
    },
    Rule {
        code: Code::NewRedefines,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "declaration redefines a command",
        explanation: "\
A LaTeX `\\new…` command declares a fresh name, and some do not check that it
is: `\\newif\\begin` makes `\\begin` a conditional (and defines `\\gintrue`
and `\\ginfalse` from what follows its first two letters), `\\newcount` and
`\\newtoks` overwrite whatever the name meant.  Every later use of the name then
does something else, and the error a run reports is somewhere after it, often
far away.  Reported where the document's own `\\new…` call made the
definition of a name its own files spell.

Fix by giving the declaration the name it was meant to have (a conditional's
name begins with `if`), or by declaring the argument it lacks.",
        references: &[Ref { source: Source::Source2e, at: "ltdefns.dtx" }],
        fixes: &[],
        engines: &[],
        run: new_redefines,
    },
    Rule {
        code: Code::NotDefined,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "renewing an undefined command",
        explanation: "\
`\\renewcommand` requires an existing definition and raises
`Undefined control sequence`.

Fix with `\\newcommand`, or load the package that was supposed to define it.
`\\RenewDocumentCommand` leaves the name undefined, so its fix needs a review.",
        references: &[Ref { source: Source::Source2e, at: "ltdefns.dtx" }],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: not_defined,
    },
    Rule {
        code: Code::UndefinedReference,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "reference to an undefined label",
        explanation: "\
No `\\label` in the document or its inputs declares this key, so the reference
prints `??`.  When the run left a project file unread, the label may stand
there: the finding is then a precision note.

A key whose only `\\label` stands in one arm of a conditional the run could not
decide is a possible finding: TeX prints `??` where it takes the other arm.

Fix by adding the `\\label`, or by correcting the key: a key near a known
label's is offered respelled.",
        references: &[Ref { source: Source::Source2e, at: "ltxref.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: undefined_reference,
    },
    Rule {
        code: Code::DuplicateLabel,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "label defined twice",
        explanation: "\
LaTeX warns `Label … multiply defined` and every reference resolves to the
later one.  Two labels in different arms of one conditional are in no run
together and are fine.  The finding stands at the innermost command of the document's
text that writes the label: the `\\begin` inside a `\\sbox` argument, not the
`\\sbox`. Only the kernel's `\\newlabel` (and zref's) warn: a name another
package writes to the `.aux` file twice, such as a tikzmark, is not checked.

Fix by renaming one of them. The fix renames the earlier one and no reference:
every reference still resolves to the later label and prints the same. It needs
a check, since a reference may have meant the earlier one.",
        references: &[Ref { source: Source::Source2e, at: "ltxref.dtx" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: duplicate_label,
    },
    Rule {
        code: Code::CatcodeEscapesGroup,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "category code change outlives its group",
        explanation: "\
`\\catcode` is local, so a change made inside a group is undone by the closing
brace.  One still in force at the end of the document was made at the outer
level, and everything read after it is tokenized differently.  Only a
`\\catcode` of the document is reported: a package's command that sets one
(`\\MakeShortVerb`) does what the document asked for.

Fix by wrapping the change in `{…}` or `\\begingroup…\\endgroup`, or by restoring
the old value explicitly.  `satex query catcodes` shows the current table.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 5" }],
        fixes: &[],
        engines: &[],
        run: catcode_escapes_group,
    },
    Rule {
        code: Code::TextAfterEnd,
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "text after the document's end",
        explanation: "\
`\\end{document}` ends the run: LaTeX reads nothing after it and says nothing about it,
so a section or a sentence written there is not in the PDF.

Fix by moving the text above `\\end{document}`, or by removing it.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: text_after_end,
    },
    Rule {
        code: Code::EnvironmentMismatch,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "wrong environment closed",
        explanation: "\
Environments nest like brackets: the name `\\end` gives has to match the one
`\\begin` most recently opened.  chktex tracks this as warnings 9 (`'%s'
expected, found '%s'`), 10 (`Solo '%s' found`) and 15 (`No match found for
'%s'`) for brackets and environments alike.  satex only records `\\begin`/`\\end`
occurrences, so this rule covers environments and not generic `{}`, `[]` or
`()` nesting.

An error raised inside the environment before the `\\end` may have ended it
early, through TeX's recovery or the analysis's approximation of its input.
The finding is then a note that names that error, as is one the analysis
reached on only some of its paths.

LaTeX stops with `\\begin{…} on input line … ended by \\end{…}`, an error.

Fix by naming the environment that is actually open, or by closing the inner
environments first.",
        references: &[
            Ref { source: Source::Chktex, at: "9" },
            Ref { source: Source::Chktex, at: "10" },
            Ref { source: Source::Chktex, at: "15" },
            Ref { source: Source::Source2e, at: "ltmiscen.dtx" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: environment_mismatch,
    },
    Rule {
        code: Code::ExplSyntaxLeftOn,
        since: "0.1.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "ExplSyntaxOn never turned off",
        explanation: "\
With expl3 syntax on, spaces are ignored and `_` and `:` are letters, so
ordinary text stops working.

Fix by adding `\\ExplSyntaxOff` after the code that needs it.",
        references: &[Ref { source: Source::Source2e, at: "ltfiles.dtx" }],
        fixes: &[],
        engines: &[],
        run: expl_syntax_left_on,
    },
];

fn unguarded_recursion(report: &mut Report) {
    use crate::engine::tex::Tok;

    let analysis = report.analysis();
    let recursive: std::collections::BTreeMap<Sym, (bool, &[Sym])> =
        report.index().recursion().iter().map(|r| (r.name, (r.observed, &r.cycle[..]))).collect();
    let prim = |token: &crate::engine::tex::Token| token.cs().and_then(|cs| analysis.env.meaning(cs).prim());
    let cut = |d: &&crate::analysis::facts::Diagnostic| {
        matches!(d.code, Code::RecursionWidened | Code::EndlessLoop | Code::LimitReached)
    };
    let sites: crate::fixed::HashSet<crate::engine::tex::Span> =
        analysis.facts.diagnostics.iter().filter(cut).map(|d| d.span).collect();
    let limits: crate::fixed::HashSet<crate::engine::tex::Span> =
        analysis.facts.diagnostics.iter().filter(|d| d.code == Code::LimitReached).map(|d| d.span).collect();
    let widened: crate::fixed::HashMap<Sym, Span> =
        analysis.facts.expansions.iter().filter(|e| sites.contains(&e.span)).map(|e| (e.name, e.span)).collect();
    let mut testing = crate::fixed::HashMap::default();
    let mut told: Vec<Span> = Vec::new();
    for def in &analysis.facts.defs {
        let Some(&(observed, cycle)) = recursive.get(&def.name) else { continue };
        if observed && !widened.contains_key(&def.name) {
            continue;
        }
        let Some(mac) = &def.mac else { continue };
        // A test that ends the cycle may sit in another macro of it (hyperref's `\HyPsd@DoConvert`) or in a text
        // that calls the name (`\@protected@testopt`). If the run did not see the end, only the cycle's own text
        // counts.
        let guarded = match observed {
            true => mac.replacement_text.iter().any(|t| prim(t).is_some_and(is_test)),
            false => cycle.iter().any(|&name| reaches_test(analysis, name, &mut testing)),
        };
        if guarded {
            continue;
        }
        let text = &mac.replacement_text;
        let mut reached: Vec<Sym> = called(analysis, text, cycle);
        let mut at = 0;
        while let Some(&next) = reached.get(at).filter(|&&next| next != def.name) {
            let text = analysis.env.meaning(next).as_macro().map(|m| m.replacement_text.rc());
            for further in text.iter().flat_map(|t| called(analysis, t, cycle)) {
                if !reached.contains(&further) {
                    reached.push(further);
                }
            }
            at += 1;
        }
        let own = |t: &crate::engine::tex::Token| t.tok == Tok::Cs(def.name);
        let space = |t: &crate::engine::tex::Token| matches!(t.tok, Tok::Chr(_, crate::engine::tex::Catcode::Space));
        let quark = text.iter().all(|t| own(t) || space(t)) && held_elsewhere(analysis, def.name);
        if !observed && (at == reached.len() || quark) {
            continue;
        }
        told.extend(widened.get(&def.name));
        let name = report.cs(def.name);
        let (severity, message) = if observed {
            (Severity::Error, format!("{name} reaches itself with no conditional to stop it"))
        } else {
            (
                Severity::Warning,
                format!("{name} names itself in its replacement text with no conditional to stop it (never expanded)"),
            )
        };
        // Report the loop where it runs, not where it is defined. A limit that cut this text is still certain, as no
        // conditional in the texts could end the loop.
        let limited = text.iter().map(|t| t.span).find(|s| limits.contains(s));
        match widened.get(&def.name).filter(|_| limited.is_none()).and_then(|site| report.index().unsure(*site)) {
            Some(unsure) => report.add_doubted(def.span, &name, message, unsure),
            None => {
                let at = limited.unwrap_or(def.span);
                report.add_as(severity, at, &name, message, Some("add the test that ends the recursion".into()))
            }
        }
    }
    for d in analysis.facts.diagnostics.iter().filter(|d| d.code == Code::EndlessLoop && !told.contains(&d.span)) {
        let severity = match d.severity {
            crate::analysis::facts::Severity::Warning => Severity::Error,
            crate::analysis::facts::Severity::Info => Severity::Warning,
            _ => continue,
        };
        let at = d.origin.unwrap_or_else(|| crate::linter::shared::requested_at(analysis, report.text(), d.span).0);
        report.add_as(severity, at, "", d.message.clone(), None);
    }
}

/// Not inside braces or after a primitive that takes the name itself (`\let`, `\string`).
fn called(
    analysis: &crate::analysis::machine::Analysis,
    text: &[crate::engine::tex::Token],
    cycle: &[Sym],
) -> Vec<Sym> {
    use crate::engine::tex::{Catcode, Tok};
    let prim = |token: &crate::engine::tex::Token| token.cs().and_then(|cs| analysis.env.meaning(cs).prim());
    let (mut depth, mut out) = (0usize, Vec::new());
    for (i, token) in text.iter().enumerate() {
        match token.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => depth = depth.saturating_sub(1),
            Tok::Cs(name)
                if depth == 0
                    && cycle.contains(&name)
                    && !i.checked_sub(1).and_then(|before| prim(&text[before])).is_some_and(takes_name) =>
            {
                out.push(name);
            }
            _ => {}
        }
    }
    out
}

/// A primitive that takes the following name as a name, not a call: a definition's target (tex.web § 1215),
/// or the argument of `\string`, `\meaning`, `\noexpand` (§§ 358, 468).
fn takes_name(p: crate::engine::builtins::Primitive) -> bool {
    use crate::engine::builtins::{Primitive, TextOf};
    let printed = matches!(p, Primitive::Text(TextOf::String | TextOf::Meaning));
    printed || matches!(p, Primitive::Def { .. } | Primitive::Let { .. } | Primitive::NoExpand)
}

fn held_elsewhere(analysis: &crate::analysis::machine::Analysis, name: Sym) -> bool {
    use crate::engine::tex::{ParamItem, Tok};
    let holds = |m: &crate::engine::tex::MacroDef| {
        m.replacement_text.iter().any(|t| t.cs() == Some(name))
            || m.parameter_text.items.iter().any(|item| matches!(item, ParamItem::Lit(Tok::Cs(cs)) if *cs == name))
    };
    analysis.facts.defs.iter().any(|d| d.name != name && d.mac.as_deref().is_some_and(holds))
}

/// A primitive of a conditional (tex.web § 487).
fn is_test(p: crate::engine::builtins::Primitive) -> bool {
    use crate::engine::builtins::Primitive;
    matches!(p, Primitive::If(_) | Primitive::Else | Primitive::Fi | Primitive::Unless)
}

fn reaches_test(
    analysis: &crate::analysis::machine::Analysis,
    name: Sym,
    known: &mut crate::fixed::HashMap<Sym, bool>,
) -> bool {
    if let Some(&answer) = known.get(&name) {
        return answer;
    }
    let (mut seen, mut work) = (crate::fixed::HashSet::default(), vec![name]);
    let mut answer = false;
    while let Some(next) = work.pop().filter(|_| !answer) {
        let meaning = analysis.env.meaning(next);
        answer = meaning.prim().is_some_and(is_test);
        let text = meaning.as_macro().map(|m| m.replacement_text.rc());
        work.extend(text.iter().flat_map(|t| t.iter()).filter_map(|t| t.cs()).filter(|&cs| seen.insert(cs)));
    }
    known.insert(name, answer);
    answer
}

const PREAMBLE_MAY: &str = ": the document that reads this file may load or define it";

fn undefined_control_sequences(report: &mut Report) {
    let uses = &report.analysis.facts.expansions;
    let unread = (report.analysis.facts.diagnostics.iter())
        .find(|d| {
            d.severity == crate::analysis::facts::Severity::Unsupported
                && matches!(
                    d.code,
                    Code::UnresolvedInput | Code::UnresolvedPackage | Code::UnresolvedClass | Code::NoFormat
                )
        })
        .map(|d| (d.uses, report.place(d.origin.unwrap_or(d.span))));
    let fragment = report.analysis.preamble_unknown().is_some();
    let mut known: Option<Vec<String>> = None;
    let mut elsewheres: crate::fixed::HashMap<Sym, Option<String>> = crate::fixed::HashMap::default();
    let mut found = Vec::new();
    let mut nearest: crate::fixed::HashMap<Sym, Option<(String, bool)>> = crate::fixed::HashMap::default();
    let local: crate::fixed::HashSet<Sym> =
        report.analysis.facts.defs.iter().filter(|d| !d.global).map(|d| d.name).collect();
    for (met, expansion) in uses.iter().enumerate() {
        if !expansion.meaning.undefined() || !report.wanted(expansion.span) {
            continue;
        }
        let name = report.cs(expansion.name);
        if fragment {
            report.add_imprecision(expansion.span, &name, format!("`{name}` is not defined here{PREAMBLE_MAY}"));
            continue;
        }
        let raw = report.analysis.interner.name(expansion.name);
        // Certain only if no undecided conditional or parted path encloses it.
        let certain = expansion.meaning == MeaningKind::Undefined && expansion.cds.is_empty();
        let math = expansion.mode.test(crate::engine::mode::Modes::ANY_MATH) == Some(true);
        if certain
            && !math
            && let Some(whole) = expl3_name(report, expansion.span)
        {
            let message = format!("`{whole}` is read as `{name}` here, which is undefined: `_` and `:` are no letters");
            let help = "put the code between `\\ExplSyntaxOn` and `\\ExplSyntaxOff`";
            report.add_as(Severity::Error, expansion.span, &name, message, Some(help.into()));
            continue;
        }
        let elsewhere = match certain && local.contains(&expansion.name) {
            true => (elsewheres.entry(expansion.name))
                .or_insert_with(|| defined_elsewhere(report.analysis, expansion.name))
                .clone(),
            false => None,
        };
        // the missing file is the finding, what it would define are its echoes
        if certain
            && elsewhere.is_none()
            && let Some((_, at)) = unread.as_ref().filter(|(asked, _)| *asked <= met)
        {
            let message = format!("`{name}` is undefined unless the file missing at {at} defines it");
            report.add_imprecision(expansion.span, &name, message);
            continue;
        }
        if expansion.meaning == MeaningKind::UndefinedApproximated {
            report.add_imprecision(expansion.span, &name, format!("`{name}` may be undefined (approximated)"));
            continue;
        }
        let (severity, message) = if !certain {
            (Severity::Warning, format!("`{name}` may be undefined"))
        } else if let Some(inside) = &elsewhere {
            (Severity::Error, format!("`{name}` is undefined here: it is defined only {inside}"))
        } else {
            (Severity::Error, format!("`{name}` is undefined"))
        };
        found.push((expansion, name, raw, elsewhere, severity, message));
    }
    let mut lacking: Vec<(Sym, &str, Span)> = Vec::new();
    for &(e, _, raw, ref elsewhere, severity, _) in &found {
        if severity == Severity::Error && elsewhere.is_none() && !lacking.iter().any(|l| l.0 == e.name) {
            lacking.push((e.name, raw, e.span));
        }
    }
    let fixes = load_fixes_of(report, lacking.iter().map(|&(_, raw, at)| (raw, at)).collect());
    let fixes: crate::fixed::HashMap<Sym, Option<Vec<Fix>>> = lacking.iter().map(|l| l.0).zip(fixes).collect();
    for (expansion, name, raw, elsewhere, severity, message) in found {
        let unknown = || format!("define `{name}` or load the package that provides it");
        let loads = match severity == Severity::Error && elsewhere.is_none() {
            true => fixes.get(&expansion.name).cloned().unwrap_or_default(),
            false => Some(Vec::new()),
        };
        let Some(loads) = loads else {
            report.add_as(severity, expansion.span, &name, message, Some(unknown()));
            continue;
        };
        match loads.is_empty() {
            false => report.add_fixes_as(severity, expansion.span, &name, message, loads),
            true => {
                // Suggest a spelling only for names of four letters or more, and where the document spells the name: shorter ones are one letter from too many others (`\ref` from `\def`).
                let near = (severity == Severity::Error
                    && raw.chars().count() >= 4
                    && report.index().own(expansion.span.file)
                    && super::shared::providing_package(report.analysis, raw).is_none())
                .then(|| {
                    let known = known.get_or_insert_with(|| scope_names(report.analysis));
                    let near = || meant(raw, known).map(|(n, sure)| (n.to_string(), sure));
                    nearest.entry(expansion.name).or_insert_with(near).clone()
                });
                let help = match near.flatten() {
                    _ if elsewhere.is_some() => format!("use `{name}` where it is defined"),
                    Some((other, sure)) => {
                        let edits = sure.then(|| report.edits().rename_command(expansion.span, raw, &other)).flatten();
                        let fix = Fix::new(format!("did you mean `\\{other}`?"), LOAD_FIX, edits);
                        report.add_fix_as(severity, expansion.span, &name, message, fix);
                        continue;
                    }
                    None => unknown(),
                };
                report.add_as(severity, expansion.span, &name, message, Some(help))
            }
        }
    }
}

fn expl3_name(report: &Report, at: Span) -> Option<String> {
    let (_, text) = report.edits().text(at.file)?;
    let line = text.columns(at.line);
    let letter = |c: &char| c.is_ascii_alphabetic() || matches!(c, '_' | ':' | '@');
    let col = (at.col as usize).checked_sub(1)?;
    let start = line.get(..=col)?.iter().rposition(|c| !letter(c)).filter(|&i| line[i] == '\\')?;
    let word: String = line[start + 1..].iter().take_while(|c| letter(c)).collect();
    let analysis = report.analysis;
    let defined = || analysis.interner.lookup(&word).is_some_and(|sym| analysis.env.is_defined(sym));
    (word.contains('_') && (word.contains(':') || defined())).then(|| format!("\\{word}"))
}

const LOAD_FIX: Applicability = Applicability::Unsafe;

fn load_fixes_of(report: &Report, names: Vec<(&str, Span)>) -> Vec<Option<Vec<Fix>>> {
    let ask = |&(name, at): &(&str, Span)| _ = load_fixes(report, name, at);
    // A package that loads is asked for the use next, which one load answers too.
    let call = |&(name, at): &_| call_at(report, name, at).or_else(|| uses(report, name, at).into_iter().next());
    super::shared::ahead(report.analysis, &names, ask, call);
    let fixes = |(name, at)| {
        let left = super::shared::left();
        let fixes = load_fixes(report, name, at);
        (super::shared::left() == left).then_some(fixes)
    };
    names.into_iter().map(fixes).collect()
}

fn call_at(report: &Report, name: &str, at: Span) -> Option<String> {
    call_with_arguments(&report.edits().text(at.file)?.1, at, name).filter(|w| w.1).map(|w| w.0)
}

fn load_fixes(report: &Report, name: &str, at: crate::engine::tex::Span) -> Vec<Fix> {
    let written = report.edits().text(at.file).and_then(|(_, text)| call_with_arguments(&text, at, name));
    let call = written.as_ref().filter(|w| w.1).map(|w| w.0.clone());
    let uses = uses(report, name, at);
    let mut packages = super::shared::packages_for(report.analysis, name, call.as_deref(), &uses);
    // A use without arguments that fails under every package stands in the wrong place (`\toprule` outside a table).
    // One with arguments shows that another command is meant.
    // One in an environment that is missing too is not tried alone: the name may exist only there.
    let alone = format!("\\{name}");
    if packages.is_empty() && uses.iter().any(|u| u.trim_matches('$') == alone) {
        packages = super::shared::packages_for(report.analysis, name, None, &[]);
    }
    let fix = |p: String| {
        let edits = report.edits().ensure_package(&p)?;
        Some(Fix::new(format!("load `{p}`, which defines it"), LOAD_FIX, Some(edits)))
    };
    packages.into_iter().filter_map(fix).collect()
}

/// The document's use of `name` at `at`, as texts to try a package with: inside the environments around it, and
/// alone. Commands of the document that it holds are stubbed.
fn uses(report: &Report, name: &str, at: Span) -> Vec<String> {
    let analysis = report.analysis;
    let Some((_, text)) = report.edits().text(at.file) else { return Vec::new() };
    let offset = |span: Span| text.offset(crate::text::Pos::of(span));
    let Some(from) = offset(at).and_then(|at| text.body().get(at..)) else { return Vec::new() };
    let math = analysis.facts.expansions.iter().find(|e| e.span == at).map(|e| e.mode);
    let math = math.and_then(|m| m.test(crate::engine::mode::Modes::ANY_MATH)) == Some(true);
    let begin = format!("\\begin{{{name}}}");
    let mut own = Vec::new();
    if let Some(rest) = from.strip_prefix(&begin) {
        let Some((after, _)) = after_arguments(rest) else { return Vec::new() };
        let head = &from[..from.len() - after.len()];
        // As written, if it is short: a list needs its items.
        let end = format!("\\end{{{name}}}");
        let written = from.find(&end).map(|i| &from[..i + end.len()]).filter(|w| w.lines().count() <= 30);
        own.extend(written.map(str::to_string));
        own.push(format!("{head}\nx\n{end}"));
        if math {
            own = own.iter().map(|u| format!("${u}$")).collect();
        }
    } else if let Some((call, _)) = call_with_arguments(&text, at, name) {
        // In the argument of another missing command, the name may exist only there (`\\meter` in `\\SI`).
        let around = analysis.facts.expansions.iter().filter(|e| {
            e.meaning.undefined() && e.span.file == at.file && e.span.line == at.line && e.span.col < at.col
        });
        let around = around.filter_map(|e| {
            let (outer, _) = call_with_arguments(&text, e.span, analysis.interner.name(e.name))?;
            (offset(e.span)? + outer.len() > offset(at)?).then_some((e.span.col, outer))
        });
        let call = around.min_by_key(|o| o.0).map_or(call, |o| o.1);
        // The rest of the line too: `\tikz\draw … ;` has no braces to end it.
        let line = from.lines().next().filter(|_| !math && !call.ends_with(['}', ']'])).map(str::to_string);
        own.push(if math { format!("${call}$") } else { call });
        own.extend(line);
    }
    let (mut open, mut close, mut missing) = (String::new(), String::new(), false);
    let before = &text.body()[..text.body().len() - from.len()];
    for (i, begin) in before.match_indices("\\begin{") {
        let Some((key, rest)) = before[i + begin.len()..].split_once('}') else { continue };
        let commented = before[..i].rsplit('\n').next().is_some_and(|line| line.contains('%'));
        if key == "document" || commented || rest.contains(&format!("\\end{{{key}}}")) {
            continue;
        }
        if let Some((after, _)) = after_arguments(rest) {
            open += &before[i..before.len() - after.len()];
            open += "\n";
            close.insert_str(0, &format!("\n\\end{{{key}}}"));
            missing |= analysis.interner.lookup(key).is_none_or(|s| !analysis.env.is_defined(s));
        }
    }
    let mut uses = Vec::new();
    if !open.is_empty() {
        // The environment around gives the mode itself.
        uses.extend(own.iter().map(|u| format!("{open}{}{close}", u.trim_matches('$'))));
    }
    // Inside an environment that is missing too, the name may exist only there (`\\node` in `tikzpicture`).
    if !missing {
        uses.extend(own);
    }
    let stubs = |u: String| {
        let words = u.split('\\').skip(1).map(|w| w.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or(""));
        let mine = |w: &&str| {
            let sym = analysis.interner.lookup(w);
            *w != name
                && sym.is_some_and(|s| {
                    analysis
                        .facts
                        .defs
                        .iter()
                        .any(|d| d.name == s && d.package.is_none() && analysis.project_file(d.span.file))
                })
        };
        let stubs: std::collections::BTreeSet<&str> = words.filter(mine).collect();
        let stubs: String = stubs.iter().map(|w| format!("\\providecommand\\{w}{{}}")).collect();
        stubs + &u
    };
    uses.into_iter().map(stubs).collect()
}

fn call_with_arguments(text: &crate::text::Text, at: crate::engine::tex::Span, name: &str) -> Option<(String, bool)> {
    let call = text.body().get(text.offset(crate::text::Pos::of(at))?..)?.lines().next()?;
    let rest = call.strip_prefix('\\')?.strip_prefix(name)?;
    let (rest, option) = after_arguments(rest)?;
    Some((call[..call.len() - rest.len()].to_string(), option))
}

/// What follows a star and the arguments `rest` starts with, and whether one is optional.
fn after_arguments(mut rest: &str) -> Option<(&str, bool)> {
    rest = rest.strip_prefix('*').unwrap_or(rest);
    let mut option = false;
    while let Some(open @ ('[' | '{')) = rest.chars().next() {
        let (mut depth, mut escaped) = (0, false);
        let end = rest.char_indices().find(|&(_, c)| {
            match c {
                _ if escaped => (),
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => (),
            }
            escaped = c == '\\' && !escaped;
            depth == 0 && !escaped && c == if open == '[' { ']' } else { '}' }
        })?;
        option |= open == '[';
        rest = &rest[end.0 + 1..];
    }
    Some((rest, option))
}

fn defined_elsewhere(analysis: &crate::analysis::machine::Analysis, name: crate::engine::tex::Sym) -> Option<String> {
    let defined = |m: &MeaningKind| !m.undefined();
    let sites: Vec<crate::engine::tex::Span> = (analysis.facts.expansions.iter())
        .filter(|e| e.name == name && defined(&e.meaning))
        .map(|e| e.span)
        .chain(std::iter::once(crate::queries::query::defined_at(analysis, name)))
        .collect();
    let envs = crate::queries::query::environments(analysis);
    let around = |at: &crate::engine::tex::Span| {
        envs.iter().rfind(|(f, t, _)| f.file == at.file && (f.line, f.col) <= (at.line, at.col) && at.line <= t.line)
    };
    if let Some((f, _, env)) = sites.iter().find_map(around) {
        return Some(format!("inside `{env}` (line {})", f.line));
    }
    let begin = crate::linter::shared::document_start(analysis);
    let level = |at: crate::engine::tex::Span| match begin.is_some_and(|b| b.file == at.file && at < b) {
        true => 0,
        false => analysis.document_depth.unwrap_or(0),
    };
    let spelled =
        || analysis.facts.defs.iter().filter(|d| d.name == name && d.spelled && analysis.project_file(d.span.file));
    match spelled().find(|d| !d.global && d.depth > level(d.span)) {
        Some(d) => Some(format!("in a group at line {}", d.span.line)),
        None => spelled().next().map(|d| format!("later, at line {}", d.span.line)),
    }
}

fn scope_names(analysis: &crate::analysis::machine::Analysis) -> Vec<String> {
    crate::queries::query::scope_names(analysis)
        .into_iter()
        .filter(|n| n.chars().count() > 1 && !n.contains(' '))
        .collect()
}

const END_FIX: Applicability = Applicability::Safe;

fn ended_by(message: &str) -> Option<(String, String)> {
    let name = |open| between(message, open, "}").map(str::to_string);
    message.contains(" ended by ").then(|| Some((name("\\begin{")?, name("\\end{")?)))?
}

fn utf8_read_as_bytes(report: &mut Report) {
    let analysis = report.analysis();
    if analysis.plugins.engine.encoding() != crate::project::config::Encoding::Bytes {
        return;
    }
    let byte_of = |name| analysis.interner.name(name).strip_prefix(crate::engine::tex::ACTIVE);
    let itself = |t: &crate::engine::tex::Token, byte: &str| match t.tok {
        crate::engine::tex::Tok::Chr(c, crate::engine::tex::Catcode::Active) => byte.chars().eq([c]),
        _ => t.cs().and_then(byte_of) == Some(byte),
    };
    let handed_on: crate::fixed::HashSet<&str> = (analysis.facts.defs.iter())
        .filter_map(|d| Some((byte_of(d.name)?, d.mac.as_ref()?)))
        .filter(|(byte, mac)| mac.replacement_text.iter().any(|t| itself(t, byte)))
        .map(|(byte, _)| byte)
        .collect();
    let active =
        |e: &&crate::analysis::facts::Expansion| byte_of(e.name).is_some_and(|c| c.len() > 1 && !handed_on.contains(c));
    let expanded: crate::fixed::HashSet<Span> =
        analysis.facts.expansions.iter().filter(active).map(|e| e.span).collect();
    let mut lines: crate::fixed::HashMap<crate::engine::tex::FileId, Option<Vec<Vec<u8>>>> = Default::default();
    let mut found: Vec<(Span, String)> = Vec::new();
    let mut spans: Vec<Span> = expanded.iter().copied().filter(|s| analysis.project_file(s.file)).collect();
    spans.sort_by_key(|s| (s.file, s.line, s.col));
    for span in spans {
        if found.iter().any(|(f, _)| f.file == span.file) {
            continue;
        }
        let file = lines.entry(span.file).or_insert_with(|| {
            let bytes = crate::project::overlay::peek_bytes(std::path::Path::new(analysis.file_name(span.file)));
            Some(bytes.ok()?.split(|&b| b == b'\n').map(<[u8]>::to_vec).collect())
        });
        let line = file.as_ref().and_then(|l| l.get(span.line.checked_sub(1)? as usize));
        let rest = line.and_then(|l| l.get(span.col.checked_sub(1)? as usize..)).unwrap_or_default();
        let len = match rest.first() {
            Some(0xC2..=0xDF) => 2,
            Some(0xE0..=0xEF) => 3,
            Some(0xF0..=0xF4) => 4,
            _ => continue,
        };
        let Some(Ok(written)) = rest.get(..len).map(std::str::from_utf8) else { continue };
        if (1..len as u32).all(|k| expanded.contains(&Span { col: span.col + k, ..span })) {
            found.push((span, written.to_string()));
        }
    }
    // `utf8` complains of a byte that comes alone (utf8.def), an 8-bit encoding never does: then the code reading
    // this text (listings) hands the bytes on one by one
    let alone: crate::fixed::HashSet<(crate::engine::tex::FileId, u32)> =
        crate::linter::shared::said(analysis, "Invalid UTF-8 byte").map(|(o, ..)| (o.span.file, o.span.line)).collect();
    for (span, written) in found {
        let n = written.len();
        let (reader, hint) = match alone.contains(&(span.file, span.line)) {
            true => (
                "what reads this text takes",
                Some(format!("declare the character to that reader, with listings by `literate={{{written}}}{{…}}1`")),
            ),
            false => ("the input encoding in force reads", None),
        };
        report.add(
            span,
            "",
            format!("`{written}` is written in UTF-8, but {reader} its {n} bytes as {n} characters"),
            hint,
        );
    }
}

/// TeX's notes at `\end` (tex.web § 1335), where the document asked for the code that opened the level.
fn open_at_end(report: &mut Report) {
    let analysis = report.analysis();
    let facts = &analysis.facts;
    let begun = |at: Span| {
        let begins = facts.occurrences.iter().filter(move |o| o.kind == OccKind::BeginEnvironment && o.span == at);
        begins.map(|o| format!("\\begin{{{}}} on input line ", o.key))
    };
    let errors: Vec<_> = facts.occurrences.iter().filter(|o| crate::linter::shared::is_error(analysis, o)).collect();
    let told = |at: Span| {
        begun(at).any(|b| errors.iter().any(|o| o.key.contains(&b) && o.key.contains(" ended by ")))
            || errors
                .iter()
                .any(|o| o.key.starts_with("Extra }, or forgotten") && o.span.file == at.file && o.span > at)
    };
    let runaway = !facts.job_ended && facts.diagnostics.iter().any(|d| d.code == Code::RunawayArgument);
    let end = report.edits().text(analysis.main_file).and_then(|(_, text)| {
        let (_, line) = text.body().lines().zip(1u32..).filter(|(l, _)| !l.trim().is_empty()).last()?;
        Some(Span::new(analysis.main_file, line, 1))
    });
    let mut seen = crate::fixed::HashSet::default();
    for d in facts.diagnostics.iter().filter(|d| d.code == Code::OpenAtEnd && exact(d)) {
        if !seen.insert(d.span) || told(d.span) || runaway && begun(d.span).next().is_some() {
            continue;
        }
        let (span, via) = crate::linter::shared::requested_at(analysis, report.text(), d.span);
        if let Some(end) = end {
            report.about(vec![report.at(end)]);
        }
        let message = via.map_or_else(|| d.message.clone(), |via| format!("reading {via}: {}", d.message));
        match runaway {
            true => {
                let message = format!("{message}: the unclosed argument may hold what closes it");
                report.add_as(Severity::Info, span, "", message, None);
            }
            false => report.add(span, "", message, None),
        }
    }
}

fn printed_no_value(report: &mut Report) {
    let analysis = report.analysis;
    let Some(marker) = crate::linter::shared::macro_text(analysis, "c_novalue_tl") else { return };
    let required = |o: &crate::analysis::facts::Occurrence| {
        o.key.contains("Required argument missing") && crate::linter::shared::is_error(analysis, o)
    };
    if analysis.facts.occurrences.iter().any(required) {
        return;
    }
    let view = report.text();
    let mut seen = std::collections::BTreeSet::new();
    let mut places = Vec::new();
    let (chars, folded) = (view.chars().to_ascii_lowercase(), marker.to_ascii_lowercase());
    for (byte, _) in chars.match_indices(&folded) {
        let (start, end) = (view.at(byte), view.at(byte) + marker.len());
        let column = |i: usize| view.span(i).map(|s| (s.file, s.line, s.col));
        let typed = view.is_ours(start) && column(start) != column(start + 1);
        if typed || view.code(start) || !view.on_page(start) || !view.certain(start) {
            continue;
        }
        let near = (0..4).flat_map(|k| [start.checked_sub(k), Some(end + k)]).flatten();
        let body = near.filter_map(|i| view.span(i)).find(|at| report.index().bodies().contains(at));
        let read = analysis.facts.text.site.get(start).copied();
        let call = || {
            let calls = analysis.facts.expansions.iter().map(|e| e.span);
            let before = |at: &Span| read.is_some_and(|r| at.file == r.file && at.before(r.line, r.col));
            calls.filter(before).max_by_key(|at| (at.line, at.col))
        };
        let place = body.or_else(call).or(read);
        if let Some(span) = place.filter(|&span| seen.insert(span)) {
            places.push(span);
        }
    }
    for span in places {
        let message =
            format!("the page shows `{marker}`: an optional argument was left out and printed without a test");
        let help = "test it with `\\IfNoValueTF`, or give it a default (`O{…}` in place of `o`)".to_string();
        report.add(span, &marker, message, Some(help));
    }
}

/// `\@title` where `@` is no letter (tex.web § 354): `\@`, and letters that end the name of a command.
fn at_outside_makeatletter(report: &mut Report) {
    let analysis = report.analysis();
    let Some(at) = analysis.interner.lookup("@") else { return };
    let mut seen = std::collections::BTreeSet::new();
    for call in analysis.facts.expansions.iter().filter(|c| c.name == at) {
        if !analysis.project_file(call.span.file) || !seen.insert(call.span) {
            continue;
        }
        let Some((_, text)) = report.edits().text(call.span.file) else { continue };
        let Some(rest) = text.offset(Pos::new(call.span.line, call.span.col)).map(|at| &text.body()[at..]) else {
            continue;
        };
        let Some(tail) = rest.strip_prefix("\\@") else { continue };
        let letters = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len();
        let name = &rest[1..2 + letters];
        let known = analysis.interner.lookup(name).is_some_and(|sym| analysis.env.defined_unread(sym));
        if letters == 0 || !known {
            continue;
        }
        let message = format!("`\\{name}` is read as `\\@` and the letters `{}`, as `@` is no letter here", &name[1..]);
        let help = "put the line between `\\makeatletter` and `\\makeatother`".to_string();
        report.add(call.span, &format!("\\{name}"), message, Some(help));
    }
}

struct Lost {
    first: Span,
    last: Span,
    font: Option<u16>,
    state: u16,
    here: u32,
    codes: Vec<u32>,
    shown: String,
}

fn missing_character(report: &mut Report) {
    const SHOWN: usize = 24;
    let analysis = report.analysis();
    let (text, states) = (&analysis.facts.text, &analysis.font_states);
    let mut stretches: Vec<Lost> = Vec::new();
    let mut seen = crate::fixed::HashSet::default();
    for &(here, span, code, state) in text.lost.iter().filter(|l| analysis.project_file(l.1.file)) {
        // Row 0 is the state before the first selection, unless the rows ran out.
        let known = state != 0 || states.len() < usize::from(u16::MAX);
        let font = states.get(usize::from(state)).filter(|_| known).map(|s| s.font);
        let between = |l: &Lost| (l.here..here).map(|i| text.chars.get(i as usize));
        let goes_on = |l: &&mut Lost| {
            l.font == font && l.first.file == span.file && between(l).all(|c| c.is_some_and(char::is_whitespace))
        };
        let new = seen.insert((span, code, font));
        let stretch = match stretches.last_mut().filter(goes_on) {
            Some(l) => l,
            None if new => {
                let (codes, shown) = Default::default();
                stretches.push(Lost { first: span, last: span, font, state, here, codes, shown });
                stretches.last_mut().expect("just pushed")
            }
            None => continue,
        };
        if new {
            if stretch.here != here && !stretch.shown.is_empty() {
                stretch.shown.push(' ');
            }
            match char::from_u32(code).filter(|c| code > 0xff || c.is_ascii_graphic()) {
                _ if stretch.codes.len() == SHOWN => stretch.shown.push('…'),
                _ if stretch.codes.len() > SHOWN => {}
                Some(c) => stretch.shown.push(c),
                None => stretch.shown.push_str(&format!("^^{code:02x}")),
            }
            stretch.codes.push(code);
            stretch.last = stretch.last.max(span);
        }
        stretch.here = here;
    }
    for Lost { first, last, font, state, codes, shown, .. } in stretches {
        let count = codes.len();
        let which = match count {
            1 => "the character here is".to_string(),
            _ => format!("the {count} characters from here to {} are", report.place(last)),
        };
        if count > 1 {
            report.about(vec![Place { note: Some("the last of them".into()), ..report.at(last) }]);
        }
        if font == Some(0) {
            let chosen = !states[usize::from(state)].encoding.is_empty();
            let (why, help) = match analysis.plugins.kernel {
                kernel if chosen || kernel.is_plain_family() => {
                    ("`\\nullfont`, the font here, has no characters", None)
                }
                crate::plugins::Kernel::Latex => {
                    ("no font is chosen yet", Some("`\\documentclass` chooses one: text goes behind it, into the body"))
                }
                _ => ("no font is chosen yet", Some("load one with `\\font` and select it")),
            };
            report.add_absent("chosen", first, "", format!("{why}: {which} not set"), help.map(str::to_string));
            continue;
        }
        let name = font.and_then(|f| analysis.fonts.get(&u32::from(f))).map_or("in force", |f| &f.name);
        let name = name.strip_prefix('[').and_then(|f| f.split(']').next()).unwrap_or(name);
        let message = match codes[..] {
            [code] => {
                let seen =
                    char::from_u32(code).filter(|c| !c.is_control()).map_or(String::new(), |c| format!(" ({c})"));
                let code = if code > 0xff { format!("U+{code:04X}") } else { format!("^^{code:02x}") };
                format!("the font {name} has no character {code}{seen}: nothing is set")
            }
            _ => format!("the font {name} has no characters `{shown}`: {which} not set"),
        };
        report.add(first, "", message, None);
    }
}

fn text_after_end(report: &mut Report) {
    let analysis = report.analysis();
    let ends = analysis.facts.occurrences.iter();
    let ends = ends.filter(|o| o.kind == OccKind::EndEnvironment && o.key == "document" && o.certain);
    let found = ends.filter(|o| report.index().own(o.span.file)).find_map(|o| {
        let (_, text) = report.edits().text(o.span.file)?;
        let mut scan = Scan::at(&text, Pos::new(o.span.line, o.span.col), CatcodeTable::latex())?;
        let head = scan.advance()?;
        (scan.name(&head)? == "end").then_some(())?;
        let name = scan.group()?;
        (text.slice(name.inner_start, name.inner_end)? == "document").then_some(())?;
        let end = name.end;
        let rest = crate::engine::source::unix_ends(&text.body()[text.offset(end)?..]);
        let mut lines = rest.split('\n').zip(end.line..);
        lines.find_map(|(line, n)| {
            // a NUL is a character TeX ignores
            let before = line.len() - line.trim_start_matches(|c: char| c.is_whitespace() || c == '\0').len();
            let rest = &line[before..];
            let col = Pos::new(n, if n == end.line { end.col } else { 1 }).past(&line[..before]).col;
            (!rest.is_empty() && !rest.starts_with('%')).then(|| Span::new(o.span.file, n, col))
        })
    });
    if let Some(span) = found {
        let message = "LaTeX reads nothing after `\\end{document}`: this text is not in the document".into();
        report.add(span, "", message, Some("move it above `\\end{document}`, or remove it".into()));
    }
}

fn left_open(report: &Report) -> Option<Vec<super::Place>> {
    let analysis = report.analysis();
    let mut open: Vec<&crate::analysis::facts::Occurrence> = Vec::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.span.file == analysis.main_file) {
        match o.kind {
            OccKind::BeginEnvironment => open.push(o),
            OccKind::EndEnvironment => open.truncate(open.iter().rposition(|b| b.key == o.key).unwrap_or(open.len())),
            _ => {}
        }
    }
    let last = open.pop().filter(|o| o.key != "document")?;
    let mut places = vec![report.at(last.span).noted("this environment is never closed")];
    let (_, text) = report.edits().text(last.span.file)?;
    let ends = text.body().lines().zip(1..).skip(last.span.line as usize);
    let near = ends.flat_map(|(line, n)| line.match_indices("\\end{").map(move |(at, m)| (line, n, at, at + m.len())));
    let found = near
        .filter_map(|(line, n, at, name)| {
            Some((line[name..].split_once('}')?.0, n, Pos::new(n, 1).past(&line[..at]).col))
        })
        .find(|(name, ..)| closest(name, std::slice::from_ref(&last.key)).is_some());
    if let Some((_, line, col)) = found {
        let at = Span { line, col, ..last.span };
        places.push(report.at(at).noted("this `\\end` has another name"));
    }
    Some(places)
}

fn missing_end(report: &mut Report) {
    let analysis = report.analysis();
    let found: Vec<(Span, String, bool)> = (analysis.facts.diagnostics.iter())
        .filter(|d| d.code == Code::MissingEnd)
        .map(|d| (d.span, d.message.clone(), d.severity == crate::analysis::facts::Severity::Warning))
        .collect();
    let batch = analysis.literate == Some(crate::project::literate::Literate::Ins);
    let ending = match analysis.plugins.kernel == crate::plugins::Kernel::Latex {
        _ if batch => "\\endbatchfile",
        true => "\\end{document}",
        false => "\\bye",
    };
    let endings = || crate::linter::shared::messages(analysis, ended_by).map(|(.., ended)| ended);
    let misspelled =
        endings().find(|(open, found)| open == "document" && closest(found, std::slice::from_ref(open)).is_some());
    let taken = endings().any(|(_, found)| found == "document");
    for (span, message, exact) in found {
        if let Some((open, found)) = misspelled.as_ref().filter(|_| exact) {
            report.add(span, ending, message, Some(format!("`\\end{{{found}}}` misspells `\\end{{{open}}}`")));
            continue;
        }
        let written = || {
            let text = report.edits().sources.get(analysis.file_name(span.file));
            text.is_some_and(|t| crate::linter::shared::uncommented(t.body()).contains(ending))
        };
        let swallowed = analysis.facts.diagnostics.iter().any(|d| d.code == Code::RunawayArgument)
            || analysis.facts.occurrences.iter().any(|o| o.key.contains("File ended while scanning"));
        if (!exact || taken || swallowed) && written() {
            continue;
        }
        let ends = |t: &crate::text::Text| crate::linter::shared::uncommented(t.body()).trim_end().ends_with(ending);
        // Nothing is appended to a file whose beginning is missing: it would end what never began.
        let begun = |t: &crate::text::Text| match ending == "\\end{document}" {
            true => crate::linter::shared::document_start(analysis).is_some(),
            false => !crate::linter::shared::uncommented(t.body()).trim().is_empty(),
        };
        let edits = report
            .edits()
            .text(span.file)
            .filter(|(_, t)| begun(t) && !ends(t))
            .map(|(path, text)| vec![crate::linter::fix::append(path, &text, &format!("{ending}\n"))]);
        let fix = |applicability| Fix::new(format!("append `{ending}`"), applicability, edits);
        let code = report.edits().text(span.file).and_then(|(_, text)| {
            let body = text.body();
            let lines = body.lines().map(crate::engine::tex::uncommented).enumerate();
            let (i, line) = lines.filter(|(_, l)| !l.trim().is_empty()).last()?;
            Some(Span { line: i as u32 + 1, col: crate::engine::source::columns(line.trim_end()) as u32 + 1, ..span })
        });
        let span = code.filter(|c| c.line < span.line).unwrap_or(span);
        if exact && let Some(places) = left_open(report) {
            report.about(places);
        }
        match exact {
            true => report.add_fix(span, ending, message, fix(END_FIX)),
            false => report.add_fix_as(
                crate::linter::Severity::Info,
                span,
                ending,
                format!("{message}{APPROXIMATED}"),
                fix(Applicability::Unsafe),
            ),
        }
    }
}

/// The last line in TeX's form of an error, `! …`, that the call of occurrence `i` wrote to the terminal.
fn typed_error(analysis: &crate::analysis::machine::Analysis, i: usize) -> Option<&str> {
    let o = analysis.facts.occurrences.iter().nth(i)?;
    let before = analysis.facts.occurrences.iter().take(i);
    let same = before.filter(|p| p.kind == OccKind::Message && p.certain && (p.span == o.span || p.call == o.call));
    same.flat_map(|p| p.key.lines()).filter_map(|line| line.strip_prefix("! ")).next_back()
}

fn raised_errors(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    let mut seen = crate::fixed::HashSet::default();
    let own: Vec<_> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| exact(d))
        .filter_map(|d| Some((d, own_runaway(analysis, d)?)))
        .collect();
    for (i, o) in analysis.facts.occurrences.iter().enumerate() {
        let library_maybe = !o.certain && !view.document(o.span.file);
        if !crate::linter::shared::is_error(analysis, o) || library_maybe || !seen.insert((o.span, o.key.as_str())) {
            continue;
        }
        // (what TeX says from the runaway on: that error itself and what its recovery reads)
        let told = |d: &crate::analysis::facts::Diagnostic| d.after <= i || o.key.starts_with(&d.message);
        if own.iter().any(|(d, (at, _))| at.file == o.span.file && at.line == o.span.line && told(d)) {
            continue;
        }
        if o.key == crate::analysis::machine::TERMINAL_READ {
            let before = analysis.facts.occurrences.iter().take(i);
            let said = before.filter(|p| crate::linter::shared::is_error(analysis, p)).last();
            if said.is_some_and(|p| p.call == o.call && p.call.is_some() && (p.certain || !o.certain)) {
                continue;
            }
        }
        // listings and others type their error and then ask for another file name
        let typed = (o.key == crate::analysis::machine::TERMINAL_READ).then(|| typed_error(analysis, i)).flatten();
        // the text of a `.bib` field errs where the field stands
        if let Some(at) = std::iter::once(&o.span).chain(&o.written).find_map(|s| report.bib_field(*s)) {
            let text = o.key.split("\n\n").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
            let (severity, why) = match crate::linter::shared::doubt(analysis, i) {
                _ if !o.certain => (Severity::Warning, Unsure::Undecided.note()),
                Some(cause) => (cause.severity(), cause.note()),
                None => (Severity::Error, String::new()),
            };
            report.add_at(severity, &at, &[], "", format!("{text}{why}"), None);
            continue;
        }
        let (mut span, mut via) = crate::linter::shared::requested_at(analysis, view, o.span);
        if !view.document(span.file) {
            let package = o.package.map(|p| analysis.interner.name(p));
            let load = analysis.facts.loads.iter().find(|l| l.kind.is_package() && Some(l.name.as_str()) == package);
            let asked =
                load.map(|l| (l, crate::linter::shared::requested_at(analysis, view, l.call.unwrap_or(l.span))));
            if let Some((load, (at, by))) = asked.filter(|(_, (at, _))| view.document(at.file)) {
                (span, via) = (at, by.or(Some(&load.name)));
            }
        }
        let readings = || analysis.facts.loads.iter().filter(|l| l.file == Some(o.span.file)).nth(1);
        if let Some(last) = o.expanded.filter(|s| via.is_some() && view.document(s.file) && readings().is_some()) {
            span = report.index().in_body(o).map_or(last, |_| span);
        }
        let headline = typed.unwrap_or_else(|| o.key.split("\n\n").next().unwrap_or_default());
        let from = headline.split_once(" Error:").and_then(|(by, _)| {
            let mut words = by.rsplit(' ');
            let name = words.next()?;
            matches!(words.next()?, "Package" | "Class").then(|| format!("({name})"))
        });
        let text = headline.split_whitespace().filter(|w| Some(*w) != from.as_deref()).collect::<Vec<_>>().join(" ");
        let message = match via {
            Some(name) => format!("reading {name}: {text}"),
            None => text,
        };
        let pgf = ["Package pgf", "Package tikz"].iter().any(|p| headline.starts_with(p));
        let named = quoted(&message).filter(|_| pgf).map(|q| q.rsplit('/').next().unwrap_or(q).to_string());
        let library = named.as_deref().and_then(|n| crate::linter::shared::providing_library(analysis, n));
        let causes = causes(report, o, headline, span);
        report.about(causes);
        // On only some paths the error is possible, not certain. After a certain error an undecided path is no
        // evidence, so it is a note.
        if !o.certain {
            // behind an approximation the paths part because of it, not because of the document
            if let Some(gap) = analysis.facts.diagnostics.iter().find(|d| d.after <= i && d.approximates()) {
                let at = report.place(gap.origin.unwrap_or(gap.span));
                let note = format!(" (possibly, after the approximation at {at}: {})", gap.code);
                report.add_imprecision(span, "", format!("{message}{note}"));
                continue;
            }
            let mut before = analysis.facts.occurrences.iter().take(i);
            let (severity, why) = match before.find(|p| p.certain && crate::linter::shared::is_error(analysis, p)) {
                Some(p) => (Severity::Info, format!(" (possibly, after the error at {})", report.place(p.span))),
                None => (Severity::Warning, Unsure::Undecided.note()),
            };
            report.add_as(severity, span, "", format!("{message}{why}"), None);
            continue;
        }
        match (crate::linter::shared::doubt(analysis, i), library) {
            (Some(cause), _) => report.add_doubted(span, "", message, &cause),
            (None, Some(load)) => {
                let begin = crate::linter::shared::document_start(analysis);
                let edits = library_fix(&report.edits(), &load)
                    .or_else(|| report.edits().insert_before(begin.unwrap_or(span), &load));
                let key = quoted(&message).is_some_and(|q| q.contains('/'));
                let applicability = if key { Applicability::Unsafe } else { Applicability::Safe };
                let fix = Fix::new(format!("add `{load}`, which declares it"), applicability, edits);
                report.add_fix(span, "", format!("{message} `{load}` declares it"), fix);
            }
            (None, None) => {
                let mut fixes = match view.lost_at(span) || expl3_name(report, span).is_some() {
                    true => Vec::new(),
                    false => super::repair::repairs(&report.edits(), span, &message),
                };
                fixes.extend(super::packages::order_fix(report, headline));
                report.add_fixes(span, "", message, fixes);
            }
        }
    }
    for d in analysis.facts.diagnostics.iter().filter(|d| d.code == Code::InvalidUtf8 && exact(d)) {
        report.add_as(Severity::Warning, d.span, "", d.message.clone(), None);
    }
    for (_, (span, message)) in own {
        let fixes = super::repair::repairs(&report.edits(), span, &message);
        report.add_fixes(span, "", message, fixes);
    }
}

fn causes(report: &Report, o: &crate::analysis::facts::Occurrence, headline: &str, at: Span) -> Vec<super::Place> {
    let analysis = report.analysis();
    let index = report.index();
    let closes = ["Extra }, or forgotten", " inserted before "].iter().any(|s| headline.contains(s));
    let written = |at: &Span| match closes && !index.bodies().contains(at) {
        true => "the open group or formula began here",
        false => "the text was written here",
    };
    let paragraphs = &analysis.facts.text.par_starts;
    let note = |at: &Span| match paragraphs.iter().any(|p| p.1 == *at) {
        true => "the paragraph began here",
        false => written(at),
    };
    let mut places: Vec<(Span, &str)> = o.written.iter().map(|w| (*w, note(w))).collect();
    places.extend(index.in_body(o).map(|s| (s, "the command stands here")));
    let names =
        headline.split_whitespace().filter_map(|w| w.trim_matches(['`', '\'', '.', ':', ',']).strip_prefix('\\'));
    let defined = names.filter_map(|n| analysis.interner.lookup(n)).filter_map(|sym| {
        let defs = analysis.facts.defs.iter().rev();
        defs.filter(|d| d.name == sym && d.mac.is_some()).map(|d| d.span).find(|s| index.own(s.file))
    });
    places.extend(defined.map(|s| (s, "it is defined here")));
    let around = |name: &str, q: &str| {
        name.rsplit_once(q).is_some_and(|(before, after)| {
            !before.is_empty()
                && !before.ends_with(char::is_alphanumeric)
                && (after.is_empty() || after.starts_with('/'))
        })
    };
    let kept = single_quoted(headline).and_then(|q| {
        let mut defs = analysis.facts.defs.iter().rev().filter(|d| d.mac.is_some() && index.own(d.span.file));
        defs.find(|d| around(analysis.interner.name(d.name), q)).map(|d| d.span)
    });
    places.extend(kept.map(|s| (s, "it is defined here")));
    let loads = || analysis.facts.loads.iter().filter(|l| l.kind.is_package() && index.own(l.span.file));
    if index.document_start() == Some(at) || loads().any(|l| l.span == at) {
        let words: Vec<&str> = headline.split(|c: char| !c.is_alphanumeric() && !"-_".contains(c)).collect();
        places.extend(
            loads().filter(|l| words.contains(&l.name.as_str())).map(|l| (l.span, "the package is loaded here")),
        );
    }
    let mut lines = vec![(at.file, at.line)];
    places.retain(|(s, _)| {
        let new = !lines.contains(&(s.file, s.line));
        lines.push((s.file, s.line));
        new
    });
    places.into_iter().map(|(s, note)| report.at(s).noted(note)).collect()
}

fn quoted(message: &str) -> Option<&str> {
    let (_, rest) = message.split_once('\'')?;
    rest.split_once('\'').map(|(q, _)| q).filter(|q| !q.is_empty())
}

fn single_quoted(message: &str) -> Option<&str> {
    quoted(message).filter(|q| !q.contains(' '))
}

fn exact(d: &crate::analysis::facts::Diagnostic) -> bool {
    d.severity == crate::analysis::facts::Severity::Warning
}

fn caused_library_errors(report: &mut Report) {
    let analysis = report.analysis();
    let view = report.text();
    type Row<'a> =
        (&'a crate::analysis::facts::Diagnostic, crate::engine::tex::Span, u32, Option<crate::engine::tex::Span>);
    let mut rows: Vec<Row> = Vec::new();
    // TeX's recovery from an error that may not be TeX's leaves a state
    // that may not be TeX's either: every error after it may be its echo.
    let mut doubt = None;
    for d in &analysis.facts.diagnostics {
        let before = doubt;
        if d.severity == crate::analysis::facts::Severity::Unsupported {
            doubt = doubt.or(Some(d.origin.unwrap_or(d.span)));
        }
        if !matches!(d.code.meaning().fault, Fault::Tex(_)) {
            continue;
        }
        let Some(origin) = d.origin else { continue };
        let own = exact(d) && own_runaway(analysis, d).is_some();
        if own || view.document(d.span.file) || !view.document(origin.file) {
            continue;
        }
        let printed = match d.code.meaning().fault {
            Fault::Tex(text) => text,
            _ => None,
        };
        let printed = printed.unwrap_or(&d.message);
        let raised = |o: &crate::analysis::facts::Occurrence| {
            o.certain && o.span.file == origin.file && o.span.line == origin.line && o.key.starts_with(printed)
        };
        if analysis.facts.occurrences.iter().any(|o| raised(o) && crate::linter::shared::is_error(analysis, o)) {
            continue;
        }
        let same = |(e, o, _, _): &&mut Row| e.code == d.code && o.file == origin.file && o.line == origin.line;
        match rows.iter_mut().find(same) {
            Some(row) => row.2 += d.count,
            None => rows.push((d, origin, d.count, before)),
        }
    }
    for (d, origin, count, before) in rows {
        let times = if count > 1 { format!(" ({count} times)") } else { String::new() };
        let at = format!("{}:{}", analysis.short_name(d.span.file), d.span.line);
        let mut message = format!("error in {at}: {}, caused here{times}", d.message);
        let exact = exact(d);
        match before {
            _ if !exact => message.push_str(APPROXIMATED),
            Some(first) => message
                .push_str(&format!(" (may follow from the analysis gap at {}: check that first)", report.place(first))),
            None => {}
        }
        match before {
            _ if !exact => report.add_imprecision(origin, d.code.as_str(), message),
            None => report.add_as(Severity::Error, origin, d.code.as_str(), message, None),
            Some(_) => report.add_as(Severity::Warning, origin, d.code.as_str(), message, None),
        }
    }
}

fn undefined_environments(report: &mut Report) {
    let found = kernel_errors(report, |text| Some(crate::linter::verbatim::undefined_environment(text)?.to_string()));
    if report.analysis.preamble_unknown().is_some() {
        for (span, name, _) in found {
            report.add_imprecision(span, &name, format!("the environment `{name}` is not defined here{PREAMBLE_MAY}"));
        }
        return;
    }
    let sure = found.iter().filter(|f| f.2.is_none()).map(|(span, name, _)| (name.as_str(), *span)).collect();
    let mut fixes = load_fixes_of(report, sure).into_iter();
    for (span, name, doubt) in found {
        let message = format!("LaTeX Error: Environment {name} undefined");
        if let Some(cause) = doubt {
            report.add_doubted(span, &name, message, &cause);
            continue;
        }
        let near = || {
            let names = scope_names(report.analysis);
            let set: crate::fixed::HashSet<&str> = names.iter().map(String::as_str).collect();
            let envs: Vec<String> =
                names.iter().filter(|n| **n != name && set.contains(format!("end{n}").as_str())).cloned().collect();
            let (other, sure) = meant(&name, &envs)?;
            let edits = sure.then(|| report.edits().replace_argument(span, &name, other)).flatten();
            Some(Fix::new(format!("did you mean `{other}`?"), Applicability::Unsafe, edits))
        };
        let Some(loads) = fixes.next().unwrap_or_default() else {
            report.add(span, &name, message, None);
            continue;
        };
        if !loads.is_empty() {
            report.add_fixes(span, &name, message, loads);
            continue;
        }
        let unwritten = !name.is_ascii()
            && report.edits().text(span.file).is_some_and(|(_, t)| !t.line(span.line).contains(name.as_str()));
        match near() {
            _ if unwritten => report.add(span, &name, message, Some("retype this line".to_string())),
            Some(fix) => report.add_fix(span, &name, message, fix),
            None => report.add(span, &name, message, Some(format!("`\\newenvironment{{{name}}}{{…}}{{…}}`"))),
        }
    }
}

fn not_found(name: &str, package: bool, distribution: &str) -> (String, String) {
    let ways = if package { "install it" } else { "create it, correct the name" };
    let place = if package { "" } else { "beside the document or " };
    (
        format!("`{name}` is not {place}in this installation ({distribution})"),
        format!("`{name}`: {ways}, or add its directory to search_paths"),
    )
}

fn unresolved_files(report: &mut Report) {
    let distribution = report.analysis.distribution.describe();
    let empty = report.analysis.distribution.indexed == 0;
    let absent = super::packages::absent(report);
    let analysis = report.analysis();
    let named = |text: &str| Some(text.strip_prefix("No file ")?.strip_suffix('.')?.trim().to_string());
    let absent_file = |text: &str| between(text, "LaTeX Error: File `", "' not found").map(str::to_string);
    let told: crate::fixed::HashSet<String> =
        crate::linter::shared::messages(analysis, |text| absent_file(text).or_else(|| named(text)))
            .map(|(.., name)| name)
            .collect();
    // Without a format no undefined name can be told, so this is said once, where the document begins. A document of
    // primitives only needs none.
    let asks = || analysis.facts.expansions.iter().any(|e| e.meaning.undefined());
    if let Some(none) = analysis.facts.diagnostics.iter().find(|d| d.code == Code::NoFormat).filter(|_| asks()) {
        let at = Span::new(analysis.main_file, 1, 1);
        let fix = "install TeX Live or MiKTeX, or set texmf.roots or texlive.root in satex.yaml";
        let message = format!("no TeX installation found: {}", none.message);
        report.add_lifted(none.span, Severity::Error, at, "latex.ltx", message, Some(fix.into()));
    }
    for load in &analysis.facts.loads {
        let file = crate::plugins::packages::file_of(&load.name, load.kind).unwrap_or_else(|| load.name.clone());
        let respelled = || load.status == LoadStatus::NotFound && super::packages::respelled(report, &file).is_some();
        // The kernel's own words are reported below.
        let twice = load.status == LoadStatus::NotFound && told.contains(&file);
        let elsewhere = || crate::plugins::packages::installable_load(analysis, load) || respelled();
        if twice || load.name.is_empty() || super::packages::may_not_load(report, &file) || elsewhere() {
            continue;
        }
        let message = match load.status {
            LoadStatus::NotFound if empty => format!(
                "{} `{}` is not beside the document, and no TeX installation was found",
                load.kind.as_str(),
                load.name
            ),
            LoadStatus::NotFound => {
                let (message, _) = not_found(&load.name, load.kind.is_package(), &distribution);
                // TeX asks for another name, and stops where it cannot ask (tex.web § 530)
                let stops = if load.kind == LoadKind::Input { ": TeX stops at it" } else { "" };
                format!("{} {message}{stops}", load.kind.as_str())
            }
            LoadStatus::Unreadable => format!("`{}` was found but could not be read", load.name),
            LoadStatus::CaseMismatch { on_disk } => {
                let on_disk_name = report.analysis.interner.name(on_disk);
                format!(
                    "exists as `{on_disk_name}` but was asked for as `{}`: works here, breaks on case-sensitive systems",
                    load.name
                )
            }
            _ => continue,
        };
        let fix = if empty {
            Some("set texmf.roots or texlive.root in satex.yaml".to_string())
        } else if let LoadStatus::CaseMismatch { on_disk } = load.status {
            let on_disk_name = report.analysis.interner.name(on_disk);
            Some(format!("rename `{on_disk_name}` to match the requested name `{}`", load.name))
        } else {
            Some(not_found(&load.name, load.kind.is_package(), &distribution).1)
        };
        let stops = load.kind.is_package() || load.kind == LoadKind::Input;
        let severity = if load.status == LoadStatus::NotFound && stops { absent } else { report.rule.severity };
        missing_file(report, severity, load.span, &load.name, message, fix);
    }
    let missing = kernel_errors(report, |text| {
        text.contains("Default extension").then_some(())?;
        absent_file(text)
    });
    let theirs = crate::plugins::packages::unresolved(analysis);
    for (span, name, _) in missing {
        let elsewhere = || {
            crate::plugins::packages::installable(analysis, &name).is_some()
                || super::packages::respelled(report, &name).is_some()
        };
        if super::packages::may_not_load(report, &name) || theirs.iter().any(|m| m.file == name) && elsewhere() {
            continue;
        }
        let package = name.is_load_file();
        let (message, hint) = not_found(&name, package, &distribution);
        missing_file(report, absent, span, &name, message, Some(hint));
    }
    // `\include` and `\verbatiminput` only say "No file" (latex.ltx `\@input@`). Files the build writes (`.aux`,
    // `.toc`) are rightly missing in a first run.
    let stem = |file: &str| file.rsplit_once('.').map(|(stem, _)| stem.to_string());
    let built = |name: &String| {
        let made = |file: &str| file == name || !name.ends_with(".tex") && stem(file) == stem(name);
        analysis.written.iter().any(|(file, _)| made(file))
    };
    let skipped = kernel_errors(report, |text| named(text).filter(|name| !built(name)));
    let spelled: crate::fixed::HashSet<(Span, String)> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Message)
        .filter_map(|o| Some((o, named(&o.key)?)))
        .filter(|(o, name)| {
            let mut arguments =
                [Some(o.span), o.expanded].into_iter().flatten().filter_map(|at| report.edits().argument(at));
            arguments.any(|written| match (written.find('#'), written.rfind('#')) {
                (Some(from), Some(to)) => {
                    let after = written[to + 1..].trim_start_matches(|c: char| c.is_ascii_digit());
                    from + after.len() > 0 && name.starts_with(&written[..from]) && name.ends_with(after)
                }
                _ => *name == written,
            })
        })
        .map(|(o, name)| (o.span, name))
        .collect();
    for (span, name, unsure) in skipped {
        if !name.ends_with(".tex") && !spelled.contains(&(span, name.clone())) {
            continue;
        }
        let (message, hint) = not_found(&name, false, &distribution);
        let message = format!("{message}: LaTeX goes on without it");
        match unsure {
            Some(cause) => report.add_doubted(span, &name, message, &cause),
            None => missing_file(report, report.rule.severity, span, &name, message, Some(hint)),
        }
    }
}

fn missing_file(
    report: &mut Report,
    severity: Severity,
    span: Span,
    name: &str,
    message: String,
    hint: Option<String>,
) {
    let analysis = report.analysis;
    let fact = span;
    let (span, via) = crate::linter::shared::requested_at(analysis, report.text(), span);
    // the asking file may be over already
    let via = via.or_else(|| super::packages::package_asking_for(report, name));
    let package = name.is_package_file() || !name.contains('.');
    let stops = if severity == Severity::Error && package { ", and LaTeX stops here" } else { "" };
    let message = via.map_or_else(|| message.clone(), |via| format!("reading {via}: {message}{stops}"));
    let edits = report.edits();
    let loads = |(_, _, scan, cs): (_, _, crate::linter::fix::Scan, _)| {
        let name = scan.name(&cs).and_then(|n| analysis.interner.lookup(n));
        name.is_some_and(|n| crate::linter::shared::requests_packages(analysis, n))
    };
    let request = via.is_none() && edits.command(span).is_some_and(loads);
    let delete =
        (severity == Severity::Error && package && request).then(|| edits.delete_load_at(span, name)).flatten();
    match (delete, hint) {
        (Some(edits), Some(hint)) => {
            let fix = Fix::new(format!("{hint}, or delete the load"), Applicability::Unsafe, Some(edits));
            report.add_fix_as(severity, span, name, message, fix)
        }
        (_, hint) => report.add_lifted(fact, severity, span, name, message, hint),
    }
}

fn option_clash(report: &mut Report) {
    for (load, options, at, first_load) in report.index().reloads() {
        let extra: Vec<&str> = load.options.iter().filter(|o| !options.contains(o)).map(String::as_str).collect();
        if extra.is_empty() {
            continue;
        }
        let edits = first_load.and_then(|first| report.edits().add_options(first, &extra));
        report.add_fix(
            load.span,
            &load.name,
            format!("{} was first loaded at {} without {}", load.name, report.place(at), extra.join(", ")),
            Fix::new(
                format!("move the options to the first `\\usepackage{{{}}}`", load.name),
                Applicability::Unsafe,
                edits,
            ),
        );
    }
}

fn new_redefines(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let mut calls: Vec<(crate::engine::env::NodeId, Span, crate::engine::tex::Sym)> = analysis
        .facts
        .expansions
        .iter()
        .filter(|e| index.own(e.span.file))
        .filter_map(|e| Some((e.node?, e.span, e.name)))
        .collect();
    calls.sort_by_key(|c| c.0);
    let mut seen = std::collections::BTreeSet::new();
    let made: Vec<&crate::analysis::facts::Definition> =
        analysis.facts.defs.iter().filter(|d| d.redefines && d.spelled && d.certain).collect();
    let mut of_name: crate::fixed::HashMap<crate::engine::tex::Sym, Vec<&crate::analysis::facts::Definition>> =
        made.iter().map(|d| (d.name, Vec::new())).collect();
    for d in &analysis.facts.defs {
        if let Some(all) = of_name.get_mut(&d.name) {
            all.push(d);
        }
    }
    let same_name = |def: &crate::analysis::facts::Definition| of_name[&def.name].iter().copied();
    // A replayed and re-run declaration meets only its own earlier definition: nothing is lost.
    let rerun = |def: &crate::analysis::facts::Definition| {
        same_name(def).any(|d| d.node <= def.node && d.span == def.span && !std::ptr::eq(d, def))
    };
    for def in made.iter().copied().filter(|d| !rerun(d)) {
        let Some(&(_, span, call)) = calls.get(calls.partition_point(|c| c.0 <= def.node).wrapping_sub(1)) else {
            continue;
        };
        let command = analysis.interner.name(call);
        let inside = def.via.map(|v| analysis.interner.name(v)).is_some_and(|v| v == command || v == "e@alloc");
        // A register or switch declared again as one of its kind loses nothing but a register or a
        // truth value: by the same command, or as what the run tags alike (`\newif` on iftex's `\ifpdf`).
        let before = same_name(def).filter(|d| d.node < def.node).max_by_key(|d| d.node);
        let alike = |d: &crate::analysis::facts::Definition| d.by == def.by || !d.tag.is_empty() && d.tag == def.tag;
        let same_kind = before.is_some_and(|d| alike(d) && d.mac.is_none() && def.mac.is_none());
        if !command.starts_with("new") || !inside || same_kind || !seen.insert((span, def.name)) {
            continue;
        }
        let name = analysis.interner.name(def.name);
        report.add(span, name, format!("`\\{command}` redefines `\\{name}`, which already had a meaning"), None);
    }
}

fn already_defined(report: &mut Report) {
    let refused = kernel_errors(report, |text| command_said(text, " already defined"));
    let analysis = report.analysis();
    let kernel = refused.into_iter().filter(|(_, name, _)| !name.contains('\u{2}'));
    let kernel = kernel.map(|(span, name, doubt)| (span, name.clone(), format!("{name} is already defined"), doubt));
    let diagnosed = (analysis.facts.diagnostics.iter().filter(|d| d.code == Code::AlreadyDefined)).map(|d| {
        let name = d.message.split('`').nth(1).unwrap_or_default().to_string();
        (d.span, name, d.message.clone(), crate::linter::shared::doubt(analysis, d.after))
    });
    let refused: Vec<_> = kernel.chain(diagnosed).collect();
    for (span, name, message, doubt) in refused {
        if let Some(cause) = doubt {
            report.add_doubted(span, &name, message, &cause);
            continue;
        }
        let (message, fix) = refusal(report, span, &name, message);
        report.add_fix(span, &name, message, fix);
    }
}

fn refusal(report: &Report, span: Span, name: &str, message: String) -> (String, Fix) {
    let analysis = report.analysis();
    let sym = analysis.interner.lookup(name.trim_start_matches('\\'));
    let before = sym.and_then(|sym| {
        (analysis.facts.defs.iter())
            .filter(|d| d.name == sym && d.mac.is_some())
            .filter(|d| (d.span.file, d.span.line) != (span.file, span.line) || d.span.col < span.col)
            .max_by_key(|d| d.node)
    });
    let Some(before) = before else {
        if sym.is_none_or(|s| matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined)) {
            return (
                message,
                Fix::new("pick another name, LaTeX does not let this one be defined", Applicability::Unsafe, None),
            );
        }
        let (command, edits) = renamed(report, span, "new", "renew");
        return (message, Fix::new(format!("use `{command}{{{name}}}` instead"), Applicability::Unsafe, edits));
    };
    let file = analysis.files.get(before.span.file as usize).map_or("?", |f| f.short.as_str());
    let place = format!("{file}:{}", before.span.line);
    let owner = before.package.map(|p| analysis.interner.name(p).to_string());
    let message = match &owner {
        Some(package) => format!("{message} by {package} ({place})"),
        None => format!("{message} at {place}"),
    };
    let same = before.mac.as_ref().zip(new_definition(report, span)).is_some_and(|(m, (arity, body))| {
        let old = crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner);
        let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        usize::from(m.arity()) == arity && bare(&old) == bare(&body)
    });
    if same {
        let (command, edits) = renamed(report, span, "new", "provide");
        return (
            message,
            Fix::new(format!("the definition is the same: use `{command}{{{name}}}`"), Applicability::Safe, edits),
        );
    }
    let (command, edits) = renamed(report, span, "new", "renew");
    let message = match &owner {
        Some(package) => {
            format!("{message}. Pick another name, or renew it, which changes it where {package} uses it too")
        }
        None => format!("{message}. Pick another name, or renew it if the redefinition is intended"),
    };
    (message, Fix::new(format!("use `{command}{{{name}}}`"), Applicability::Unsafe, edits))
}

fn new_definition(report: &Report, span: Span) -> Option<(usize, String)> {
    let (_, text) = report.edits().text(span.file)?;
    let mut scan = crate::linter::fix::Scan::at(
        &text,
        crate::linter::fix::Pos::new(span.line, span.col),
        crate::engine::tex::CatcodeTable::latex(),
    )?;
    scan.advance()?;
    scan.star();
    scan.argument()?;
    let arity = scan.optional().map_or(Some(0), |g| text.slice(g.inner_start, g.inner_end)?.trim().parse().ok())?;
    if arity > 0 {
        scan.optional();
    }
    let body = scan.group()?;
    Some((arity, text.slice(body.inner_start, body.inner_end)?.to_string()))
}

fn renamed(report: &Report, span: Span, from: &str, to: &str) -> (String, Option<Vec<crate::linter::fix::Edit>>) {
    let edits = report.edits();
    let edits = edits.command_name(span).and_then(|name| {
        let renamed = edits.counterpart(&name, from, to)?;
        edits.rename_command(span, &name, &renamed)
    });
    let command = edits.as_ref().and_then(|e| e.first()).map(|e| e.replacement.clone());
    (command.unwrap_or_else(|| format!("\\{to}command")), edits)
}

fn command_said(text: &str, says: &str) -> Option<String> {
    text.match_indices("Command ").find_map(|(at, open)| {
        let name = &text[at + open.len()..];
        let name = &name[..name.find(says)?];
        let name = name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')).unwrap_or(name);
        name.starts_with('\\').then(|| name.to_string())
    })
}

fn not_defined(report: &mut Report) {
    let missing = kernel_errors(report, |text| command_said(text, " undefined"));
    for (span, name, doubt) in missing {
        if let Some(cause) = doubt {
            report.add_doubted(span, &name, format!("{name} is not defined here"), &cause);
            continue;
        }
        let (command, edits) = renamed(report, span, "renew", "new");
        let sym = report.analysis.interner.lookup(name.trim_start_matches('\\'));
        let made = report
            .analysis
            .facts
            .defs
            .iter()
            .any(|d| Some(d.name) == sym && (d.span.file, d.span.line) == (span.file, span.line));
        let applicability = if made { Applicability::Safe } else { Applicability::Unsafe };
        report.add_fix(
            span,
            &name,
            format!("{name} is not defined here"),
            Fix::new(format!("use `{command}{{{name}}}` instead"), applicability, edits),
        );
    }
}

fn erring_command(report: &Report, o: &Occurrence, name: &str) -> Span {
    let at = report.index().stored(o).unwrap_or(o.span);
    let command = o.site.or(o.call).map(|c| c.1).filter(|c| c.file == at.file && c.before(at.line, at.col));
    let names = report.edits().command_name(at).is_some_and(|n| name.strip_prefix('\\') == Some(&n));
    command.filter(|_| names).unwrap_or(at)
}

pub(super) fn kernel_errors(
    report: &Report,
    parse: impl Fn(&str) -> Option<String>,
) -> Vec<(Span, String, Option<Unsure>)> {
    let analysis = report.analysis();
    let mut seen = crate::fixed::HashSet::default();
    crate::linter::shared::messages(analysis, parse)
        .map(|(i, o, name)| (i, erring_command(report, o, &name), name))
        .filter(|(_, span, name)| seen.insert((*span, name.clone())))
        .map(|(i, span, name)| (span, name, crate::linter::shared::doubt(analysis, i)))
        .collect()
}

fn undefined_reference(report: &mut Report) {
    let known = report.index().labels();
    let missing: Vec<(Span, Option<String>, String)> = report
        .analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Ref && !known.contains_key(o.key.as_str()))
        .map(|o| {
            let (span, via) = report.site(o);
            (span, via, o.key.clone())
        })
        .collect();
    let keys: Vec<String> = known.keys().map(|k| k.to_string()).collect();
    let mut sites: Vec<(Span, Option<String>, Vec<String>)> = Vec::new();
    let mut at: crate::fixed::HashMap<Span, usize> = Default::default();
    for (span, via, key) in missing {
        if key == "[" {
            let message = "the label read here is `[`: the command takes no optional argument".to_string();
            report.add(span, &key, message, Some("drop the `[…]` before the label".to_string()));
            continue;
        }
        if key.trim().is_empty() {
            report.add(span, key.trim(), "the reference names no label".to_string(), None);
            continue;
        }
        match at.get(&span).map(|&i| &mut sites[i].2) {
            Some(keys) if !keys.contains(&key) => keys.push(key),
            Some(_) => {}
            None => {
                at.insert(span, sites.len());
                sites.push((span, via, vec![key]));
            }
        }
    }
    report.absent("defined");
    for (span, via, keys_here) in sites {
        let [key] = keys_here.as_slice() else {
            let named: Vec<String> = keys_here.iter().map(|k| format!("`{k}`")).collect();
            let message = format!("labels {} are undefined{}", named.join(" and "), via.unwrap_or_default());
            let hint = Some("add a `\\label` for each where it belongs".to_string());
            report.add(span, &keys_here[0], message, hint);
            continue;
        };
        let message = format!("label `{key}` is undefined{}{}", blank_in(key), via.unwrap_or_default());
        let fix = respell_fix(report, span, key, &keys);
        match fix {
            Some(fix) => report.add_fix(span, key, message, fix),
            None => report.add(span, key, message, Some(format!("add `\\label{{{key}}}` where it belongs"))),
        }
    }
    reference_past_one_arm(report);
}

pub(crate) fn blank_in(key: &str) -> &'static str {
    if key.trim() == key { "" } else { " (the blank is part of the key)" }
}

pub(crate) fn respell_fix(report: &Report, span: Span, key: &str, known: &[String]) -> Option<Fix> {
    let blank = known.iter().map(String::as_str).find(|k| k.trim() == key.trim());
    let (near, sure) = blank.map(|k| (k, true)).or_else(|| meant(key, known)).filter(|(near, _)| *near != key)?;
    let edits = if sure { Some(report.edits().replace_item(span, key, near)?) } else { None };
    Some(Fix::new(format!("did you mean `{near}`?"), Applicability::Unsafe, edits))
}

fn reference_past_one_arm(report: &mut Report) {
    let analysis = report.analysis();
    let occurrences = &analysis.facts.occurrences;
    let mut common: crate::fixed::HashMap<&str, Vec<ControlDep>> = Default::default();
    for o in occurrences.iter().filter(|o| o.kind == OccKind::Label) {
        let arms = arms(analysis, o);
        let all = common.entry(o.key.as_str()).or_insert_with(|| arms.to_vec());
        all.retain(|c| arms.contains(c));
    }
    let mut seen: crate::fixed::HashSet<(Span, &str)> = Default::default();
    for o in occurrences.iter().filter(|o| o.kind == OccKind::Ref) {
        let Some(common) = common.get(o.key.as_str()).filter(|c| !c.is_empty()) else { continue };
        let here = arms(analysis, o);
        let mut others = common.iter().filter(|c| !here.contains(c)).filter_map(|c| analysis.graph.vertex(c.on));
        let Some(on) = others.find(|v| report.index().own(v.span.file)) else { continue };
        let (span, via) = report.site(o);
        if seen.insert((span, o.key.as_str())) {
            let (test, at, via) = (report.cs(on.name), report.place(on.span), via.unwrap_or_default());
            let message = format!(
                "the label `{}` is only in one arm of `{test}` at {at}{via}, so the reference may be undefined",
                o.key
            );
            report.add_doubted(span, &o.key, message, &Unsure::Undecided);
        }
    }
}

/// A label defined again: its key, where first, and where just before.
type Repeat = (String, Span, Span);

fn duplicate_label(report: &mut Report) {
    let first = report.index().labels();
    let analysis = report.analysis();
    let mut before: crate::fixed::HashMap<&str, Vec<&Occurrence>> = Default::default();
    let mut repeats: Vec<(Span, String, Span, Span)> = Vec::new();
    for o in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label) {
        let earlier = before.entry(o.key.as_str()).or_default();
        let meets = |f: &&&Occurrence| ControlDep::meet(arms(analysis, f), arms(analysis, o));
        let f = earlier.iter().find(meets).copied();
        let previous = earlier.iter().rfind(meets).copied();
        earlier.push(o);
        let Some(f) = f.filter(|_| crate::linter::shared::referable(o)) else { continue };
        let at = report.site(f).0;
        let span = match report.site(o).0 {
            span if span == at && o.expanded != f.expanded => o.expanded.unwrap_or(span),
            span => span,
        };
        if at != span {
            repeats.push((span, o.key.clone(), at, previous.map_or(at, |p| report.site(p).0)));
        }
    }
    let mut sites: Vec<(Span, Vec<Repeat>)> = Vec::new();
    for (span, key, at, previous) in repeats {
        match sites.iter_mut().find(|s| s.0 == span) {
            Some(site) if !site.1.iter().any(|(k, ..)| *k == key) => site.1.push((key, at, previous)),
            Some(_) => {}
            None => sites.push((span, vec![(key, at, previous)])),
        }
    }
    let mut taken: crate::fixed::HashSet<String> = Default::default();
    for (span, labels) in sites {
        let each: Vec<String> =
            labels.iter().map(|(key, at, _)| format!("`{key}` is already defined at {}", report.place(*at))).collect();
        let message = format!("label {}", each.join(", and "));
        let renamed = match labels.as_slice() {
            [(key, _, previous)] => (2..)
                .map(|n| format!("{key}-{n}"))
                .find(|k| !first.contains_key(k.as_str()) && !taken.contains(k))
                .and_then(|fresh| {
                    let edits = report.edits().replace_item(*previous, key, &fresh)?;
                    let how = format!(
                        "rename the one at {} to `{fresh}`: references to `{key}` still resolve to this one",
                        report.place(*previous)
                    );
                    taken.insert(fresh);
                    Some(Fix::new(how, Applicability::Unsafe, Some(edits)))
                }),
            _ => None,
        };
        match renamed {
            Some(fix) => report.add_fix(span, &labels[0].0, message, fix),
            None => report.add(span, &labels[0].0, message, Some("rename one of the two labels".into())),
        }
    }
}

fn catcode_escapes_group(report: &mut Report) {
    if report.analysis.plugins.kernel.source().is_none() {
        return;
    }
    let base = crate::analysis::machine::FormatInfo::table(report.analysis.format.as_ref());
    let changed = report.analysis.catcodes.diff(&base);
    let analysis = report.analysis;
    let assigns = |sym| analysis.env.meaning(sym).prim() == Some(crate::engine::builtins::Primitive::CatcodeAssign);
    let typed: crate::fixed::HashSet<Span> =
        analysis.facts.expansions.iter().filter(|x| assigns(x.name)).map(|x| x.span).collect();
    let set: Vec<_> = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Catcode).collect();
    for (character, code) in changed {
        if character == '@' {
            continue;
        }
        // Only a `\catcode` in the document's text is its slip: what a package's command sets (`\MakeShortVerb`,
        // `\setmathfont`) the document asked for. One made in a group that never ends has no row at all.
        let slip = set.iter().rev().filter(|o| o.key.starts_with(character)).find(|o| {
            typed.contains(&o.expanded.unwrap_or(o.span)) && o.detail.as_ref().is_some_and(|d| *d == code.to_string())
        });
        let Some(at) = slip.map(|o| o.span) else { continue };
        if !written_after(report, character, at) {
            continue;
        }
        report.add_at_end(
            "restored",
            at,
            &character.to_string(),
            format!("{} still has category code {code} at the end of the document", character_name(character)),
            Some("restore it, or make the change inside {…}".to_string()),
        );
    }
}

fn character_name(c: char) -> String {
    match c {
        ' ' => "the space character".to_string(),
        '\r' => "the end-of-line character `^^M`".to_string(),
        c if c.is_ascii_control() => format!("the control character `^^{}`", char::from(c as u8 ^ 0x40)),
        c if c.is_whitespace() => format!("the character U+{:04X}", u32::from(c)),
        c => format!("`{c}`"),
    }
}

fn written_after(report: &Report, character: char, at: Span) -> bool {
    let files = report.analysis.files.iter().enumerate();
    files.filter(|(id, _)| crate::engine::tex::FileId::try_from(*id).is_ok_and(|id| report.index().own(id))).any(
        |(id, file)| {
            let Some(text) = crate::project::overlay::peek(std::path::Path::new(&file.path)) else { return false };
            let same = id == usize::from(at.file);
            text.lines().zip(1u32..).any(|(line, n)| match same && n <= at.line {
                true => n == at.line && line.matches(character).nth(1).is_some(),
                false => line.contains(character),
            })
        },
    )
}

fn expl_syntax_left_on(report: &mut Report) {
    use crate::engine::tex::Catcode::{Ignored, Letter};
    let cats = &report.analysis.catcodes;
    let on = cats.get('_') == Letter && cats.get(':') == Letter && cats.get(' ') == Ignored;
    if !on {
        return;
    }
    let analysis = report.analysis();
    let letter = (Letter as u8).to_string();
    let made = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Catcode && o.key == "_");
    let made: Vec<Span> = made.filter(|o| o.detail.as_deref() == Some(&letter)).map(|o| o.span).collect();
    let reads = |at: &Span| analysis.facts.loads.iter().any(|l| l.span == *at || l.call == Some(*at));
    let on = made.iter().rev().find(|at| report.index().own(at.file) && !reads(at)).or(made.last()).copied();
    let start = Span { file: analysis.main_file, line: 1, col: 1 };
    let (at, via) = crate::linter::shared::requested_at(analysis, report.text(), on.unwrap_or(start));
    let via = via.map_or_else(String::new, |via| format!("reading {via}: "));
    report.add_at_end(
        "switched off",
        at,
        "\\ExplSyntaxOn",
        format!("{via}expl3 syntax is still in force at the end of the document"),
        Some("add `\\ExplSyntaxOff`".into()),
    );
}

fn missing_graphic(report: &mut Report) {
    let mut seen = crate::fixed::HashSet::default();
    let file = |text: &str| super::shared::missing_file(text).map(str::to_string);
    let missing: Vec<(Span, String)> = super::shared::messages(report.analysis, file)
        .filter(|(_, o, _)| !o.key.contains("Default extension"))
        .map(|(_, o, name)| (o.span, name))
        .filter(|found| seen.insert(found.clone()))
        .collect();
    for (span, name) in missing {
        // epstopdf writes `<base>-eps-converted-to.pdf` while compiling, from
        // `<base>.eps`, so the converted file is missing only until then.
        if let Some(base) = name.strip_suffix("-eps-converted-to.pdf") {
            let edits = report.edits();
            let dirs = [span.file, report.analysis.main_file].into_iter().filter_map(|file| {
                edits.text(file).and_then(|(path, _)| std::path::Path::new(&path).parent().map(|p| p.to_path_buf()))
            });
            if dirs.into_iter().any(|dir| {
                let eps = format!("{base}.eps");
                [dir.join(&eps), eps.into()].iter().any(|p| crate::project::overlay::is_file(p))
            }) {
                continue;
            }
        }
        let fix = match graphics_dir(report, &name) {
            Some(dir) => format!("`{name}` is in `{dir}`: add `\\graphicspath{{{{{dir}}}}}`"),
            None => "correct the name or add the file".to_string(),
        };
        let message = format!("image `{name}` not found: no file of that name in any format the graphics driver reads");
        report.add(span, &name, message, Some(fix));
    }
}

fn graphics_dir(report: &Report, name: &str) -> Option<String> {
    let analysis = report.analysis;
    let tried = crate::linter::shared::macro_text(analysis, "Gin@extensions").unwrap_or_default();
    let names: Vec<String> =
        std::iter::once(name.to_string()).chain(tried.split(',').map(|e| format!("{name}{}", e.trim()))).collect();
    let main = analysis.files.get(usize::from(analysis.main_file))?;
    let base = crate::project::paths::dir_of(std::path::Path::new(&main.path));
    let base = std::fs::canonicalize(&base).unwrap_or(base);
    let named = |p: &std::path::Path| {
        p.file_name().and_then(|f| f.to_str()).is_some_and(|f| names.iter().any(|n| n.ends_with(f)))
    };
    crate::plugins::discovery::files_where(&base, &analysis.settings, named).into_iter().find_map(|path| {
        let path = std::fs::canonicalize(path).ok()?;
        let rel = path.strip_prefix(&base).ok()?.to_str()?.replace('\\', "/");
        let hit = names.iter().find(|n| rel.ends_with(&format!("/{n}")))?;
        let dir = &rel[..rel.len() - hit.len()];
        (!dir.is_empty()).then(|| dir.to_string())
    })
}

/// `None` (nothing to ask) differs from an empty list.
pub(super) fn restricted_commands(locator: &Path) -> Option<&'static [String]> {
    static ASKED: std::sync::Mutex<Vec<(PathBuf, &'static [String])>> = std::sync::Mutex::new(Vec::new());
    let mut asked = crate::util::lock(&ASKED);
    let known = asked.iter().find(|(at, _)| at == locator).map(|(_, commands)| *commands);
    let commands = known.unwrap_or_else(|| {
        let commands: &'static [String] = shell_escape_commands(locator).leak();
        asked.push((locator.to_path_buf(), commands));
        commands
    });
    (!commands.is_empty()).then_some(commands)
}

fn shell_escape_commands(locator: &Path) -> Vec<String> {
    std::process::Command::new(locator)
        .args(["-var-value", "shell_escape_commands"])
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .map(|text| text.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect())
        .unwrap_or_default()
}

fn channel(detail: Option<&str>) -> String {
    match detail {
        Some("|") => "a pipe (`|`)".into(),
        Some(lua) if lua.contains('.') => format!("Lua's `{lua}`"),
        _ => "`\\write18`".into(),
    }
}

fn shell_escape(report: &mut Report) {
    use crate::project::config::ShellEscape;
    let analysis = report.analysis;
    let mode = analysis.plugins.shell_escape();
    let mut seen = std::collections::HashSet::new();
    for occurrence in analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::ShellEscape) {
        let (span, via) = report.site(occurrence);
        // a file the document writes itself, or an installed package, runs it where the document reads that file
        let (span, read) = match report.index().own(span.file) {
            true => (span, None),
            false => crate::linter::shared::requested_at(analysis, report.text(), span),
        };
        let via = read.map(|file| format!(" (reading {file})")).or(via);
        if !seen.insert((span, &occurrence.key)) {
            continue;
        }
        let program = occurrence.key.split_whitespace().next().unwrap_or_default().to_string();
        let (how, via) = (channel(occurrence.detail.as_deref()), via.unwrap_or_default());
        let runs = format!("`{program}` runs through {how}{via}");
        let check = || Some(format!("check what `{}` does before you allow it", shortened(&occurrence.key)));
        let allowed = |program| super::build::restricted(analysis).map(|allowed| allowed.contains(program));
        let (severity, message, help) = match mode {
            ShellEscape::None => {
                (Severity::Error, format!("`{program}` cannot run{via}: this build has no shell escape"), check())
            }
            ShellEscape::Restricted => match allowed(&program) {
                Some(false) => (
                    Severity::Error,
                    format!("`{program}` is not one of the programs a restricted build runs{via}"),
                    check(),
                ),
                Some(true) => (Severity::Info, runs, None),
                None => (
                    Severity::Warning,
                    format!("{runs}, and no kpathsea program was found to read shell_escape_commands from"),
                    None,
                ),
            },
            ShellEscape::Full => match allowed(&program) {
                Some(true) => (Severity::Info, runs, None),
                _ => (Severity::Warning, format!("{runs}: this build allows every program"), check()),
            },
        };
        report.add_as(severity, span, &program, message, help);
    }
}

pub(super) fn shortened(command: &str) -> String {
    const SHOWN: usize = 60;
    match command.char_indices().nth(SHOWN) {
        Some((at, _)) => format!("{}…", &command[..at]),
        None => command.to_string(),
    }
}

fn named_at(report: &Report, o: &crate::analysis::facts::Occurrence, command: &str, name: &str) -> Option<Span> {
    let call = o.call.map_or(o.span, |c| c.1);
    let head: Vec<char> = format!("\\{command}{{").chars().collect();
    let whole: Vec<char> = format!("\\{command}{{{name}}}").chars().collect();
    o.written.iter().filter(|w| w.file == call.file && **w > call).find_map(|w| {
        let (_, text) = report.edits().text(w.file)?;
        let from = (w.col as usize).checked_sub(1 + head.len())?;
        let line = text.columns(w.line);
        (line.get(from..from + whole.len())? == whole).then_some(Span { col: from as u32 + 1, ..*w })
    })
}

fn spells(report: &Report, at: Span, command: &str, name: &str) -> bool {
    let whole: Vec<char> = format!("\\{command}{{{name}}}").chars().collect();
    let line = report.edits().text(at.file).map(|(_, text)| text.columns(at.line));
    let from = (at.col as usize).checked_sub(1);
    from.zip(line).is_some_and(|(from, line)| line.get(from..from + whole.len()) == Some(&whole[..]))
}

fn reading(analysis: &crate::analysis::machine::Analysis, mut file: FileId, outer: FileId) -> bool {
    for _ in 0..=analysis.facts.loads.len() {
        if file == outer {
            return true;
        }
        let Some(load) = analysis.facts.loads.iter().find(|l| l.file == Some(file)) else { break };
        file = load.span.file;
    }
    false
}

fn environment_mismatch(report: &mut Report) {
    let facts = &report.analysis.facts;
    let mismatches: Vec<(Span, String, String, String, bool, usize)> =
        crate::linter::shared::messages(report.analysis, ended_by)
            .map(|(i, o, (open, found))| (o.span, open, found, o.key.clone(), o.certain, i))
            .collect();
    let engine = |code: Code| matches!(code.meaning().fault, Fault::Tex(_));
    let raised = |o: &crate::analysis::facts::Occurrence| {
        crate::linter::shared::is_error(report.analysis, o) && !o.key.contains(" ended by ")
    };
    let errors: Vec<(usize, Span)> = (facts.diagnostics.iter().filter(|d| engine(d.code)))
        .filter_map(|d| Some((d.after, d.origin?)))
        .chain(facts.occurrences.iter().enumerate().filter(|(_, o)| raised(o)).map(|(at, o)| (at, o.span)))
        .collect();
    let begin = |open: &str, end: Span| {
        let begins = facts.occurrences.iter().filter(|o| o.kind == OccKind::BeginEnvironment && o.key == open);
        begins.filter(|o| o.span.file == end.file && o.span < end).map(|o| o.span).max()
    };
    // An error raised after the `\end` is no consequence, except in a body taken whole, which errs at its `\begin`.
    let cascade = |open: &str, end: Span, i: usize| {
        let begin = begin(open, end)?;
        errors.iter().filter(|(at, e)| *at <= i && begin < *e && *e < end).map(|(_, e)| *e).min()
    };
    let place = |o: &crate::analysis::facts::Occurrence| o.site.map_or(o.span, |s| s.1);
    let opened = |i: usize| {
        let (mut open, mut closed): (Vec<usize>, Vec<(usize, usize)>) = Default::default();
        for (at, o) in facts.occurrences.iter().enumerate().take(i) {
            match o.kind {
                OccKind::BeginEnvironment => open.push(at),
                OccKind::EndEnvironment => {
                    let of = open.iter().rposition(|b| facts.occurrences[*b].key == o.key);
                    closed.extend(of.map(|of| (open.remove(of), at)));
                }
                _ => {}
            }
        }
        (open, closed)
    };
    let ended_later = |report: &Report, name: &str, open: usize, end: Span| {
        let uses = &facts.expansions;
        let Some(here) = uses.iter().position(|e| e.span == end) else { return false };
        let ran = |command: &str| {
            let sym = report.analysis.interner.lookup(command);
            let named = uses.iter().skip(here + 1).filter(|e| Some(e.name) == sym);
            named.filter(|e| spells(report, e.span, command, name)).count()
        };
        ran("end") >= ran("begin") + open
    };
    let whole = |open: &str, at: Span| {
        facts.occurrences.iter().any(|o| o.kind == OccKind::BeginEnvironment && o.key == open && o.span == at)
    };
    for (span, open, found, message, certain, i) in mismatches {
        let message = message.split("\n\n").next().unwrap_or_default().to_string();
        let end = named_at(report, &facts.occurrences[i], "end", &found).unwrap_or(span);
        // In the same file, or the one still open around it, which may be in a file read before.
        let still_open = || {
            let innermost = opened(i).0.into_iter().rev().map(|b| &facts.occurrences[b]).find(|b| b.key == open);
            innermost.map(|b| b.span)
        };
        let begin =
            named_at(report, &facts.occurrences[i], "begin", &open).or_else(|| begin(&open, span)).or_else(still_open);
        let begin = begin.filter(|b| (b.file, b.line) != (span.file, span.line));
        report.about(begin.map(|b| report.at(b).noted("begun here")).into_iter().collect());
        let cause = cascade(&open, span, i)
            .map(|at| Unsure::AfterError(format!("the error at {}", report.place(at))))
            .or_else(|| crate::linter::shared::doubt(report.analysis(), i));
        if let Some(cause) = cause {
            report.add_doubted(span, &found, message, &cause);
            continue;
        }
        if !certain {
            let message = format!("{message}{}", Unsure::Undecided.note());
            report.add_as(Severity::Info, span, &found, message, None);
            continue;
        }
        if whole(&open, span) {
            let help = format!("close `\\begin{{{open}}}` before `\\end{{{found}}}`");
            report.add(span, &found, message, Some(help));
            continue;
        }
        // `\@currenvir` starts as `document`, so an `\end` in the preamble is "ended by" a document never begun: it
        // closes nothing, and TeX says `Extra \endgroup`.
        let (stack, closed) = opened(i);
        let of = |at: usize| &facts.occurrences[at];
        let innermost = |name: &str| stack.iter().copied().rfind(|b| of(*b).key == name && of(*b).span != of(i).span);
        let (began, around) = (innermost(&open), innermost(&found));
        let last = found == "document";
        let stray = || {
            let edits = report.edits().delete_command(end, &found);
            Fix::new(format!("delete this `\\end{{{found}}}`"), Applicability::Unsafe, edits)
        };
        if began.is_none() && !last {
            let message = format!("{message}: `\\end{{{found}}}` closes nothing that is open");
            let fix = stray();
            report.add_fix(span, &found, message, fix);
            continue;
        }
        let same = |b: usize| began.is_some_and(|began| place(of(b)) == place(of(began)));
        if around.is_some_and(same) {
            report.add(span, &found, message, None);
            continue;
        }
        let open = stack.iter().copied().find(|b| same(*b)).map_or(open, |b| of(b).key.clone());
        let many = stack.iter().filter(|b| of(**b).key == open).count();
        if ended_later(report, &open, many.max(1), end) {
            if around.is_some() || last {
                let help = format!("`\\end{{{open}}}` comes later: end the inner environment first");
                report.add(span, &found, message, Some(help));
            } else {
                let fix = stray();
                report.add_fix(span, &found, format!("{message}: `\\end{{{open}}}` comes later"), fix);
            }
            continue;
        }
        // `found` is still open around `open` (always so for `document`), so close `open` first. Renaming would
        // leave `found` unclosed.
        let closing = format!("\\end{{{open}}}");
        let taken = closed.iter().find(|(b, e)| {
            began.is_some_and(|began| *b > began) && same(*b) && spells(report, place(of(*e)), "end", &of(*e).key)
        });
        if let Some((at, inner)) = taken.map(|(_, e)| (place(of(*e)), of(*e).key.clone()))
            && let Some(edits) = report.edits().replace_argument(at, &inner, &open)
        {
            let title = format!("write `\\end{{{open}}}` for the `\\end{{{inner}}}` at {}", report.place(at));
            report.add_fix(span, &found, message, Fix::new(title, Applicability::Unsafe, Some(edits)));
            continue;
        }
        let (title, edits) = match around.is_some() || last {
            true => match began.map(|b| of(b).span).filter(|b| !reading(report.analysis, span.file, b.file)) {
                Some(b) => (
                    format!("close `\\begin{{{open}}}` at the end of {}", report.analysis.short_name(b.file)),
                    (report.edits().text(b.file))
                        .map(|(path, t)| vec![super::fix::append(path, &t, &format!("{closing}\n"))]),
                ),
                None => {
                    (format!("close `\\begin{{{open}}}` before this line"), report.edits().insert_before(end, &closing))
                }
            },
            false => {
                let title = match closest(&found, std::slice::from_ref(&open)) {
                    Some(_) => format!("did you mean `\\end{{{open}}}`?"),
                    None => format!("write `\\end{{{open}}}`"),
                };
                (title, report.edits().replace_argument(end, &found, &open))
            }
        };
        report.add_fix(span, &found, message, Fix::new(title, Applicability::Unsafe, edits));
    }
}

fn undefined_glossary_entry(report: &mut Report) {
    report.absent("declared");
    let analysis = report.analysis;
    let mut seen = crate::fixed::HashSet::default();
    let forms =
        [("Glossary entry `", "' has not been defined"), ("requested acronym `", "'"), ("Acronym ", " is not defined")];
    for (before, after) in forms {
        for (o, rest, unsure) in crate::linter::shared::said(analysis, before) {
            let Some((key, _)) = rest.split_once(after) else { continue };
            if !seen.insert((o.span, key.to_string())) {
                continue;
            }
            let message = format!("no entry `{key}` is declared");
            match unsure {
                Some(cause) => report.add_doubted(o.span, key, message, &cause),
                None => {
                    let fix = format!("declare it with `\\newglossaryentry{{{key}}}`");
                    report.add(o.span, key, message, Some(fix));
                }
            }
        }
    }
}

/// No trial calls: each copies the whole run and packages define hundreds of functions.
fn expl3_signature_mismatch(report: &mut Report) {
    let analysis = report.analysis();
    let mut seen = vec![false; analysis.facts.defs.iter().map(|d| d.name.0 as usize + 1).max().unwrap_or(0)];
    let mut found = Vec::new();
    for def in analysis.facts.defs.iter().rev() {
        let Some(mac) = &def.mac else { continue };
        if std::mem::replace(&mut seen[def.name.0 as usize], true) {
            continue;
        }
        let name = analysis.interner.name(def.name);
        let Some(declared) = crate::engine::tex::expl3_arity(name) else { continue };
        // A library's functions are for the check of that package. A name a package builds for the document (mathtools'
        // `\MT_delim_abs_nostar:`) is not the document's.
        if !def.spelled || !analysis.project_file(def.span.file) {
            continue;
        }
        let current = analysis.env.meaning(def.name);
        if !current.as_macro().is_some_and(|m| m.same_as(mac)) {
            continue;
        }
        let branches = name.chars().rev().take_while(|c| matches!(c, 'T' | 'F')).count();
        let least = (declared as usize).saturating_sub(branches);
        let Some(takes) = crate::analysis::probe::told(analysis, def.name).map(usize::from) else { continue };
        if (least..=declared as usize).contains(&takes) || takes > declared as usize && mac.arity() == declared {
            continue;
        }
        let takes = plural(takes, "argument");
        let name = analysis.interner.cs(def.name);
        let line = report.edits().text(def.span.file).map(|(_, text)| text.line(def.span.line).to_string());
        let named = line.as_deref().and_then(|line| {
            let from = crate::engine::source::byte_of_col(line, def.span.col);
            Some(crate::engine::source::columns(&line[..from + line[from..].find(&name)?]) as u32 + 1)
        });
        let message = format!("`{name}` names {} but takes {takes}", plural(declared as usize, "argument"));
        found.push((Span { col: named.unwrap_or(def.span.col), ..def.span }, name, message));
    }
    for (span, name, message) in found {
        report.add(span, &name, message, None);
    }
}

fn package_call_error(report: &mut Report) {
    use crate::project::config::Profile;
    let analysis = report.analysis;
    if !matches!(analysis.settings.profile, Some(Profile::Package | Profile::Class)) {
        return;
    }
    let mut seen = std::collections::BTreeSet::new();
    let defs: Vec<(Sym, Span)> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.span.file == analysis.main_file && d.mac.is_some() && seen.insert(d.name))
        .map(|d| (d.name, d.span))
        .collect();
    let ended = |&(sym, _): &(Sym, Span)| {
        let last = analysis.facts.defs.iter().rev().find(|d| d.name == sym).and_then(|d| d.mac.as_ref());
        analysis.env.meaning(sym).as_macro().zip(last).is_some_and(|(m, d)| m.same_as(d))
    };
    let defs: Vec<(Sym, Span)> = defs.into_iter().filter(ended).collect();
    for (sym, error) in crate::analysis::probe::call_faults(analysis, &defs) {
        let Some(&(_, span)) = defs.iter().find(|d| d.0 == sym) else { continue };
        let name = analysis.interner.cs(sym);
        let error = error.lines().next().unwrap_or_default().to_string();
        report.add(span, &name, format!("`{name}` called on unknown arguments raises: {error}"), None);
    }
}

fn library_fix(edits: &super::fix::Edits, load: &str) -> Option<Vec<super::fix::Edit>> {
    let (cmd, lib) = crate::linter::shared::load_parts(load)?;
    edits.load(cmd, &[lib], "")
}
