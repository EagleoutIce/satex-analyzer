<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# The semantics SaTeX assumes

What do TeX, ε-TeX and LaTeX2e do with a document, and where does `satex` answer differently? Each
section states the rules `satex` follows, with the place they come from. Where `satex` deliberately departs
from the engines, the text is marked **[abstraction]**.

Sources: [*TeXbook*][texbook] (Knuth, *The TeXbook*, cited by chapter, since it has no
numbered sections), [*tex.web*][tex.web] (Knuth, *TeX: The Program*, cited by module
number), [*TeX by Topic*][tex-by-topic] (Eijkhout), [*etex_man*][etex_man] (the ε-TeX manual), [*clsguide*][clsguide]
and [*usrguide*][usrguide] (LaTeX Project), [*expl3*][expl3] (the interface documentation),
[*texdimens*][texdimens] (Burnol), and [`latex.ltx`][latex.ltx] itself.

---

## 1. Processing model

Given `\def\x{1}\x`, TeX first cuts the characters into the tokens `\def`, `\x`,
`{`, `1`, `}`, `\x`. It stores the definition, then replaces the second `\x` by `1`, and typesets the `1`.
The part that cuts tokens is the **mouth**, the part that replaces macros is the **gullet**, and the part that
stores definitions and builds the page is the **stomach**.
([*TeXbook*][texbook] ch. 7, [*TeX by Topic*][tex-by-topic] ch. 1–2.)

`satex` implements the same three stages. Of typesetting, it
computes what a later command can read: box sizes, line breaks and the page
builder ([how SaTeX works, stage 8](doc/wiki/how-satex-works.md#8-typesetting)).
It places no ink, and what only affects the look of the output is a
no-operation.

A run starts in the interaction mode set by the `interaction` key in
`satex.yaml`. The engine's `-interaction` option sets the same mode. The
default is `nonstopmode`, the mode of unattended builds. In `\batchmode` and `\nonstopmode` a `\read` from
the terminal is a fatal error that ends the job ([tex.web § 484][tw-484]). LaTeX's
prompt for a missing file (`\@missingfileerror`) is such a read.

After an error of TeX's own, SaTeX goes on exactly as tex.web does:

```tex
\iftrue a\fi\fi   % the second \fi is ignored (§ 510)
\count1=a         % missing number: \count1 becomes 0, `a` is typeset (§ 446)
```

* A `\csname` that meets an unexpandable token gets an `\endcsname` inserted, and the token is read again
  ([§ 373][tw-373]).
* An extra `\endcsname`, `\else` or `\fi` is ignored (§§ 510, 1135).
* A missing number is zero (§ 446).
* An argument that runs into a `}` gets `\par` inserted before the brace. The call is then a runaway and is
  dropped (§§ 395–396).

Each is reported as the error TeX prints (`raised-error`, as for `\errmessage`) and counted. The hundredth
error in one paragraph ends the run, as in every TeX mode but errorstopmode ([§ 82][tw-82]). The end of a
paragraph resets the count (§ 1096).

## 2. Category codes

After ``\catcode`\@=11``, `\a@b` is one name, because `@` now counts as a letter. Every character gets one of 16 category codes when it is cut into a token, and keeps it,
even if the table changes before the token is used. ([*TeXbook*][texbook] ch. 7, [tex.web § 232][tw-232].)

* A run without a format starts from INITEX's table: letters 11, `\` 0,
  `%` 14, `^^@` 9, `^^M` 5, space 10, `^^?` 15, every other character 12
  (tab too). A LaTeX format hands the document [`latex.ltx`][latex.ltx]'s table.
  ([tex.web § 232][tw-232].)
* `\catcode` is a **local** assignment: it is undone by the closing brace of
  the group it was made in. ([*TeXbook*][texbook] ch. 20.)
* `^^X`, where `X` has a code below 128, denotes the character whose code
  differs from `X`'s in bit 6. `^^XY` with two lower-case hex digits denotes
  that code directly. Above 127 no substitution happens. ([tex.web § 352][tw-352].)
* `\catcode` through a character number `satex` cannot pin down leaves each
  character it may name at its old category or the new one. The same holds
  for `\lccode`, `\uccode`, `\sfcode`, `\mathcode` and `\delcode`. Where the
  number is not bounded to a short interval, a character of a structural
  category (neither letter nor other) is assumed to keep it
  (`unknown-char-catcode`, `analysis.assume_unknown_char_catcode`). The
  reader splits the path where it meets a character that may be structural,
  one path per category.
* `\makeatletter` sets `@` to category 11, `\makeatother` to 12.
  ([*clsguide*][clsguide] § 2.)
* `\ExplSyntaxOn` sets tab and space to ignored (9), `"` and `|` to other
  (12), `:` and `_` to letter (11), `^` to superscript (7), `~` to space (10),
  and `\endlinechar` to 32. Because 32 is ignored, an end of line contributes
  nothing while expl3 syntax is in force, and a blank line makes no `\par`.
  ([`expl3-code.tex`][expl3-code].)

## 3. The line reader

The file holds `é` as two bytes. `pdftex` reads two characters there, `xetex` and `luatex` read one.
`tex` and `pdftex` are 8-bit. They read a file byte by byte, and a byte past 127 takes its category
from the catcode table like any other character, 12 by default ([tex.web § 232][tw-232]). A two-byte UTF-8 character is two character tokens there. `xetex` and
`luatex` read UTF-8 characters instead. `satex` decides this once, from the
settled engine, and every source its mouth reads is decoded that way. A
column therefore counts bytes under an 8-bit engine and characters under a
Unicode one.

A byte sequence that is no UTF-8 is read by `xetex` by its first byte: one
that is cut short or past U+10FFFF is one replacement character, U+FFFD, an
overlong form its number, a byte of 80 to BF alone that character. `luatex`
stops with "String contains an invalid utf-8 sequence". **[abstraction]**
`satex` reads XeTeX's characters under both and records an `invalid-utf8` gap
for `luatex`, in the document's own file too. No text here holds a surrogate:
it is any text.

**[abstraction]** `\XeTeXinputencoding`, `\XeTeXdefaultencoding` and
`\XeTeXinputnormalization` are not followed. A character they may change, in the
lines not yet read or in a file opened later, is unknown text, with a
`foreign-input` gap.

`^^` before two hex digits or one character is reduced as in
[tex.web § 352][tw-352]. `xetex` takes two to six carets and as many digits
(xetex.web § 352), `luatex` two, four or six. A `^^^^` of `luatex` without its
digits is an error and reads as `^^` and the rest.

TeX strips trailing spaces from each input line ([tex.web § 31][tw-31]) and
appends the character `\endlinechar` (13 by default, category 5)
([tex.web § 360][tw-360]). If `\endlinechar` is outside
0–255 nothing is appended and the line yields no end-of-line token at all.
The last line of a file is a line even without a final newline, and gets the
`\endlinechar` like any other ([tex.web § 31][tw-31]).

Reading is in one of three states: new line `N`, skipping blanks `S` or
middle of line `M`. With the appended character in category 5, state `N`
yields `\par`, `M` a space, `S` nothing. In any other category it is read
like any character of that category: in category 10 (after
`\catcode13=10`, as `\ProvidesFile` does) it is a space token of character
code 32 in state `M` and nothing in `N` or `S`. A comment character discards the rest
of the line and moves to state `N`. State `S` is entered after any control
word, including a one-letter one, and after a control symbol whose character
has category 10 (the control space `\ `, or `\~` under expl3), but after no other
control symbol. ([*TeXbook*][texbook] ch. 8, [tex.web § 303][tw-303], [§§ 343][tw-343]–[354][tw-354], [§ 240][tw-240].)

Blanks after a command name are skipped, and a line end gives a space or a `\par` depending on the state:

```tex
\def\a{x}\a  y   % the blanks after \a are skipped (state S): xy
a

b
```

The end of line `a` is a space. The empty line after it is in state `N` at its
end, so it gives `\par`. A line that holds only a comment gives nothing, since
the comment discards its end too.

A CRLF pair is one line ending. **[abstraction]** TeX proper reads a
file line by line and never sees the line terminator. `satex` reads a
character stream and collapses CRLF so that files written on Windows tokenize
as they would on any other platform.

## 4. Tokens and their equality

The `a` read as a letter and the `a` that `\string` produces (category 12) are different tokens, so
`\ifx` and delimited parameters tell them apart. A token is a control sequence or a pair of a character and a
category code.
Two character tokens are equal when both components agree. Two control
sequence tokens are equal when their names agree. Source position is not part of a
token. ([*TeXbook*][texbook] ch. 7.)

A category-10 character read from the input becomes a space token of character
code 32 whatever the source character was. ([tex.web § 348][tw-348].)

## 5. Meanings

After `\def\b{1}\let\a\b\def\b{2}`, `\a` gives `1` and `\b` gives `2`: `\let` copied what `\b` meant
at that moment. Every control sequence has such a *meaning*: a primitive, a macro, a character
(`\chardef`, or `\let` to a character token), a register, or undefined.
After `\let\a\b` the two are `\ifx`-equal until either is redefined. ([*TeXbook*][texbook] ch. 20.) A copy of a
primitive is that primitive: `\let\e\escapechar` makes `\e=-1` set
`\escapechar`, `\meaning\e` prints `\escapechar`, and `\ifx` tells copies of
two different primitives apart. ([tex.web § 1221][tw-1221], [§ 507][tw-507].)

`\futurelet\a\b\c` assigns the meaning of `\c` to `\a` and leaves both `\b`
and `\c` in the input. ([*TeXbook*][texbook] ch. 20.)

## 6. Macro definition

With `\def\pair#1,#2.{(#2/#1)}`, the call `\pair ab,cd.` gives `(cd/ab)`. The form is
`\def⟨control sequence⟩⟨parameter text⟩{⟨replacement text⟩}`. Here `#1,#2.` is the parameter text and
`(#2/#1)` the replacement text.

* In the parameter text, `#1`…`#9` are parameters, numbered consecutively
  from 1, and any other token is a delimiter the argument list must match
  literally. `#0` is not a parameter.
* A `#` immediately before the `{` that opens the replacement text makes the
  last argument delimited by a begin-group character, and leaves that
  character in the input: `\def\every#1#{\csname every#1\endcsname}`.
  The `{` is a delimiter like any other, so with no parameter before it
  (`\def\m#{\detokenize}`) a call must be followed by `{`, which the call
  consumes and the replacement text puts back. ([*TeXbook*][texbook] ch. 20,
  [tex.web § 476][tw-476].)
* In the replacement text, `#n` is replaced by the *n*th argument and `##`
  stands for a single `#`. ([*TeXbook*][texbook] ch. 20.)
* `\gdef` and `\xdef` are global. `\edef` and `\xdef` expand the replacement
  text at definition time. ([*TeXbook*][texbook] ch. 20.) What `\the` and `\unexpanded`
  contribute to it is stored as it stands: a `#` among those tokens is a
  character, not a parameter. ([tex.web § 478][tw-478].) The replacement text is
  scanned while it is expanded and ends at the `}` that balances the braces
  expansion leaves, so `\edef\a{\iffalse}\fi b}` is `b`. pdfTeX's
  `\expanded` reads its text the same way. ([tex.web § 473][tw-473], [§ 477][tw-477].)
* Assumption (`unknown-name-defines-fresh`): a definition whose name is
  wholly unknown text (`\expandafter\def\csname\x\endcsname` with `\x`
  unknown) makes a new name. It redefines no name that has a meaning and
  no name spelled out elsewhere. A lookup of unknown text stays unknown,
  so it may still find that definition. A name with a known prefix or
  suffix stays one of its family (`Wild`): those names may be defined.
* `\long`, `\outer` and `\protected` are prefixes that apply to the next
  definition. ([*TeXbook*][texbook] ch. 20, [*etex_man*][etex_man] for `\protected`.)

## 7. Argument matching

With `\def\two#1#2{<#1|#2>}`, the call `\two a {bc}d` gives `<a|bc>d`: `#1` is `a`, the space is
skipped, and `#2` is the group without its braces. Reading arguments never expands anything. A parameter
followed by other tokens in the parameter text is *delimited*: its argument is what comes before those tokens
at brace level 0. Where the input is unknown text, `satex` follows every place where the delimiter may begin
([formal model](doc/wiki/formal-semantics.md)).

* An **undelimited** argument is the next token, or, if that token begins a
  group, the whole group with one level of braces removed. Leading spaces are
  skipped. ([*TeXbook*][texbook] ch. 20.)
* Without `\long`, a `\par` token in any argument is a runaway-argument
  error. `\long` permits it. ([*TeXbook*][texbook] ch. 20.)
* A **delimited** argument does *not* skip leading spaces. It runs to the next occurrence of its delimiter at
  brace level 0. If the collected text is wholly enclosed in one pair of
  braces, that pair is removed. ([*TeXbook*][texbook] ch. 20.)

## 8. The gullet

In `\edef\y{\x\def}`, the macro `\x` is replaced by its text while `\def` stays as it is. The commands
the gullet replaces are called expandable: macros, conditionals, `\csname`, `\expandafter`, `\noexpand`,
`\the`, `\number`, `\romannumeral`, `\string`, `\meaning`, `\jobname`,
`\fontname`, `\input`, `\endinput`, and the mark primitives `\topmark`,
`\firstmark`, `\botmark`, `\splitfirstmark`, `\splitbotmark`. ε-TeX adds
`\detokenize`, `\unexpanded`, `\scantokens`, `\unless` and `\eTeXrevision`.
Its mark classes `\topmarks` … `\splitbotmarks` expand too. pdfTeX adds
`\expanded` and its own convert commands (`\pdfstrcmp`, `\pdfescapestring`,
`\pdffilesize`, `\pdfmdfivesum`, `\pdfcreationdate`, `\pdftexrevision`, …).
Everything else is executed by the stomach.
([*TeX by Topic*][tex-by-topic], "Ordinary expansion", [*etex_man*][etex_man] § 3.)

* `\expandafter⟨t1⟩⟨t2⟩` expands `⟨t2⟩` once and then puts `⟨t1⟩` back in
  front of the result.
* `\noexpand⟨t⟩`, when expanded, puts `⟨t⟩` back behind a marker. The next
  read of it treats an expandable `⟨t⟩` as `\relax` (the stomach does nothing
  with it) and `\ifx` gives it a meaning equal to no other token's but
  another `\noexpand`ed expandable token's, so
  `\expandafter\ifx\noexpand\a\a` is false for any macro `\a`, protected or
  not, while two `\noexpand`ed macros compare equal. ([tex.web § 358][tw-358], [§ 367][tw-367], [§ 507][tw-507].)
* `\read⟨n⟩to⟨cs⟩` appends the current `\endlinechar` to each line it
  reads and reads further lines until the braces balance. A read at the end
  of the file gives what `\endlinechar` makes of an empty line (`\par` when
  that character has category 5, nothing when `\endlinechar` is outside
  0–255) and closes the stream, and only then is `\ifeof` true.
  ([tex.web §§ 482][tw-482]–[486][tw-486].)
* `\detokenize` and `\meaning` write a control sequence as the escape
  character and its name, followed by a space when the name has more than one
  character or its one character has category letter *now*, `\_ ` under
  expl3's catcodes, `\_` outside them. An active character prints without
  an escape, the null control sequence as `\csname\endcsname`, and no escape
  is printed when `\escapechar` is no character code of the engine: outside 0–255,
  or 0–0x10FFFF on XeTeX and LuaTeX. ([tex.web § 262][tw-262].)
* `\csname⟨tokens⟩\endcsname` builds a control sequence from the expansion of
  `⟨tokens⟩`, which must be character tokens. Their category codes are
  irrelevant. Only the character codes count. If the name was undefined it
  becomes `\relax`, **locally**, and is thereafter defined, which changes
  later `\ifdefined` and `\@ifundefined` results. ([*TeXbook*][texbook] ch. 7,
  [tex.web § 372][tw-372].) A name built from unknown text is, on a path
  each, a name of its family it may spell or `\relax`. Executing it or
  taking its `\meaning` fixes that meaning for the rest of its path.
* LuaTeX's `\begincsname` builds a name the same way but leaves an undefined
  one undefined and expands to nothing then. `\lastnamedcs` is the name the
  last `\csname`, `\begincsname` or `\ifcsname` built. (*LuaTeX manual*.)
* `\scantokens` writes its text to a pseudo file, a line wherever
  `\newlinechar` stands, and reads it back as a file is read: character by
  character under the category codes in force then, so a catcode change
  inside the text governs the rest of it, even on the same line. ([etex.ch `pseudo_input`][ech-pseudo_input].)
* LuaTeX's `\scantextokens` reads its text as `\scantokens` does, but its last
  line gets no `\endlinechar` and no `\everyeof`. Its end is not the end of
  a file, so a definition or argument goes on past it. (*LuaTeX manual*.)
* A line gets the `\endlinechar` in force when TeX starts reading it, which is
  once the previous line has been used up. ([tex.web § 362][tw-362].)
* Lua runs in one real Lua 5.3 state per run. A `\directlua` chunk, the
  modules it loads and the function a `token.set_lua` command calls run in it.
  What the code prints is read back after it returns. `token.put_next` puts
  tokens back at once. (*LuaTeX manual*, "Lua general", "The token library".)
  * The stock `string`, `table`, `math`, `utf8` and `coroutine` libraries run
    as they are. Library calls that change the document act on the modeled
    machine. Libraries that would write files, read the clock or load binary
    code are not available.
  * A field LuaTeX has always exists. A function SaTeX does not implement stops
    the run when called. A value SaTeX does not know is the unknown value, and
    arithmetic, concatenation and indexing on it stay unknown.
  * A test of an unknown value (`if`, `and`, `==`, `<`, a table key, and
    similar) stops the run. The run is then repeated once per outcome of that
    test, up to a fixed number of runs, so no branch is taken on an unknown
    value. A run also stops at its step or memory limit. **[abstraction]**
  * A chunk or function that stops leaves an unknown token and a `lua-output`
    or `lua-function` gap. Names it may have defined get an unknown meaning.
  * After a run that stopped, a global it may have assigned is unknown rather
    than nil. **[abstraction]**

## 9. Conditionals

`\ifnum\count1>2 big\else small\fi` leaves `big` when `\count1` is 3. The form is
`\if…⟨test⟩⟨true text⟩\else⟨false text⟩\fi`. The branch that is not taken is skipped without expansion, so a
`\def` inside it does not happen. `\ifcase⟨number⟩` selects among `\or`-separated
cases and falls back to `\else`. ([*TeXbook*][texbook] ch. 20.)

While skipping, TeX recognizes conditionals, `\or`, `\else` and `\fi` by
their **meaning**, not their name. After `\let\myif\iftrue`, a skipped `\myif` opens a nested conditional.
After `\def\myif{\iftrue}` it does not, so the next `\fi` ends the outer one. Braces are not tracked while
skipping: grouping and conditional nesting are independent.
([*TeX by Topic*][tex-by-topic], "Incorrect matching".) A file that ends while TeX is
skipping ends the skip with an inserted `\fi` ("Incomplete \if…").
([tex.web § 336][tw-336].)

`\if` and `\ifcat` expand until two unexpandable tokens remain. A control
sequence or active character whose meaning is a character token (`\let\bgroup={`)
counts as that character's code and category, so `\ifcat\bgroup\egroup` is
false. Any other unexpandable control sequence counts as character code 256
for `\if` and category 16 for `\ifcat`, and those compare equal to each
other. A token behind `\noexpand` is not expanded. An active character there
counts as itself only where its meaning expands or is undefined, else by its
meaning: under `\let!=a`, `\if\noexpand!a` is true. ([tex.web § 506][tw-506], [*TeX by Topic*][tex-by-topic].)

A conditional is on the condition stack already while its test is read. A conditional
that the test itself starts and leaves open (`\if e\ifx AB x\else y\fi …`)
sits above it: the next `\else` or `\fi` belongs to the inner one, and when
the outer one skips its false text, the inner `\fi` it passes ends the inner
conditional and an inner `\else` is passed over. ([tex.web § 498][tw-498], [§ 500][tw-500].)
The same holds for the skip of an `\ifcase` to the arm its number selected.
A number built by conditionals that close only after the `\ifcase`
(`\ifcase\ifnum … 1 \else\ifnum … 2 \else 3 \fi\fi 0 …`) is the usual shape,
so the `\fi` the skip meets first is theirs and not the `\ifcase`'s, and an
`\or` of theirs counts for no case.

These tests are decided when the operands are known: `\iftrue`, `\iffalse`, `\ifx`,
`\ifdefined`, `\ifcsname`, `\if`, `\ifcat`, `\ifnum`, `\ifdim`, `\ifodd`.

**Modes.** `\ifvmode`, `\ifhmode`, `\ifmmode`, `\ifinner` follow
the mode ([tex.web §§ 211][tw-211], [1045][tw-1045]–[1200][tw-1200]). A run starts in vertical mode.
Horizontal material (a letter or other character, `\char`, a `\chardef`
character, `\unhbox`, `\vrule`, `\hskip` and the `\hfil` family, `\accent`,
`\discretionary`, `\-`, control space, `\noboundary`, `\valign`, `$`) starts a
paragraph in a vertical mode, inserting `\everypar` and reading the token
again. `\indent` and `\noindent` start one too and are consumed
([tex.web § 1088][tw-1088], [§ 1090][tw-1090]). `\par` ends it. Vertical material (`\vskip`,
`\hrule`, `\unvbox`, `\halign`) in a paragraph first reads a `\par` token. In
restricted horizontal mode it is an error instead ([tex.web § 1095][tw-1095]). `\hbox`, `\vbox`, `\vtop`, `\vcenter`, `\insert`, `\vadjust`,
`\noalign`, the parts of `\discretionary` and `\mathchoice`, `$`, `$$`,
`\eqno` and a `{` in math begin a list of their own in the mode that list
has (with `\everyhbox`, `\everyvbox`, `\everymath`, `\everydisplay`), and
its end restores the modes around it. `\currentgrouptype` reports the group
code.

**[abstraction]** The run keeps the *set* of modes it may be in: paths
that disagree join to their union, a command of unknown meaning may start or
end a paragraph, and a test is decided only when every mode in the set
answers alike. Where the set matters to what a token does (a paragraph start
with a non-empty `\everypar`, vertical material under a redefined `\par`),
the run splits into one path per mode. Alignment cells and rows share one
mode set (restricted horizontal or internal vertical), `\left` may make a
display inner, and the output routine never runs.

**Boxes.** Box registers are tracked by kind ([tex.web §§ 1077][tw-1077]–[1110][tw-1110]): a register is
void until `\setbox` fills it when its box ends (so the box's own text still
sees the old contents), locally or with `\global` globally. `\box` and
`\unhbox`/`\unvbox` empty it in place without a save-stack entry, `\copy`
and the `copy` forms do not. `\lastbox` and `\vsplit` give an unknown box.
`\ifvoid`, `\ifhbox`, `\ifvbox` are decided when the kind is known.
`\wd`, `\ht`, `\dp` are 0 for a void box, the size given by `to` (or 0
without `to`) for a box that received nothing, what `\wd⟨n⟩=` set on a non-void box, and
unknown otherwise (a box with material is typesetting). `\ifeof` follows the
streams.
`\currentiftype` and `\currentifbranch` follow the condition stack.
`\lastnodetype` is −1 until anything may have been put on a list.
([*etex_man*][etex_man] for `\ifdefined`, `\ifcsname`, `\unless`.)

**[abstraction]** When the test is not decidable, `satex` analyzes every arm
and merges the resulting environments: a name defined in one arm becomes
*uncertain* and carries a control dependency on the conditional. This is what
makes `satex query controls` able to say what a package option governs.

## 10. Grouping and the save stack

`\def\x{a}{\def\x{b}}\x` gives `a`. The first local write to a name in a
group saves the old entry, and the group's end puts it back. Two numbers
decide whether a write saves: the level the entry was set at and the current level. Where
`satex` cannot tell either exactly (a loop left groups open, a loop was
summarized), it records that the name may have been saved, and the name is
unknown at the group's end ([formal model](doc/wiki/formal-semantics.md)).

A group is opened by a begin-group *character* (`{`, catcode 1) and closed by
an end-group character (`}`, catcode 2), including a control sequence whose
meaning is such a character, as `\bgroup` and `\egroup` are in plain TeX
(`\let\bgroup={`), by `\begingroup`…`\endgroup`, by a math shift (`$`…`$`
and `$$`…`$$`), by `\left`…`\right`, by a box constructor (`\hbox`, `\vbox`,
`\vtop`, `\vcenter`), by an alignment entry, and by the output routine and
inserts. Each records its kind on the save stack, and a closer of the wrong
kind is an error: `}` ends every group but a `\begingroup`, `$` or `\left`
one, `\endgroup` only a `\begingroup` one.
The first two lines below close what they open, the third mixes the two kinds:

```tex
\bgroup x\egroup        % plain TeX: \let\bgroup={ and \let\egroup=}
\begingroup x\endgroup
\begingroup x}          % error: only \endgroup closes a \begingroup group
```

([tex.web § 269][tw-269] (the group codes,
`cur_group` [§ 271][tw-271]), [§ 1063][tw-1063], [§ 1069][tw-1069], [§ 1085][tw-1085], [§ 1100][tw-1100], [§ 1145][tw-1145], *The TeXbook*, ch. 24.)

Every non-global assignment is undone when the group closes.
`\aftergroup⟨token⟩` keeps the token back and inserts it just after the group
ends, in the order the `\aftergroup`s were given. ([tex.web § 326][tw-326].)

Here `\x` is kept back while it means `b` and runs when it means `a` again:

```tex
\def\x{a}
{\def\x{b}\aftergroup\x}   % \x is restored first, so the inserted \x gives a
```

`\aftergroup` and `\afterassignment` are two commands. A `\let` copy has the
meaning of the command it copies, so it behaves like that command, whatever
its name says. expl3 reaches `\aftergroup` only through copies, as `\tex_aftergroup:D` and
`\group_insert_after:N`. ([tex.web § 265][tw-265].)

`\global` sets the value at the outermost level. The save-stack entries
already pushed for that name are not removed. They are discarded instead of
restored when the group ends, which is why alternating local and global
assignments to one name make the save stack grow. ([tex.web § 279][tw-279], [§ 283][tw-283], [*TeX by Topic*][tex-by-topic], "Save size".)

A local, a global and again a local definition of one name in one group. The global one survives:

```tex
\def\x{0}
{\def\x{1}\gdef\x{2}\def\x{3}}
\x   % 2: the entry saved before \gdef is discarded
```

Some assignments ignore grouping entirely: `\globaldefs` forces every
assignment global when positive and makes `\global` a no-op when negative, and
`\fontdimen`, `\hyphenchar`, `\skewchar`, `\hyphenation`, `\patterns`, the box
dimensions `\ht`/`\dp`/`\wd` and the special quantities `\spacefactor`,
`\prevdepth`, `\prevgraf`, `\deadcycles`, `\insertpenalties`, the `\page…`
dimensions and `\interactionmode` are always global. `\font\x=…` defines `\x`
locally. ([tex.web §§ 1242][tw-1242]–[1253][tw-1253], [*TeX by Topic*][tex-by-topic], "Local and global
assignments".)

`\usepackage` and `\input` do **not** open a group: a package would be unable
to define anything if they did. `\makeatletter` around a package file is a
category code change, which LaTeX undoes explicitly. ([*clsguide*][clsguide] § 2.)

## 11. Base types

`\number\dimexpr 1in\relax` prints `4736286`: TeX holds every length as a whole number of scaled points
(sp). Its internal quantities are ⟨number⟩, ⟨dimen⟩, ⟨glue⟩, ⟨muglue⟩ and
⟨token list⟩. ([*TeXbook*][texbook] ch. 10, [tex.web § 410][tw-410].)

* A scanned dimension is a signed integer of scaled points, `1pt = 65536sp`, with
  magnitude at most 2³⁰ − 1. ([*TeXbook*][texbook] ch. 10.)
* Unit ratios, as exact fractions of a point: `pc` 12⁄1, `in` 7227⁄100,
  `bp` 7227⁄7200, `cm` 7227⁄254, `mm` 7227⁄2540, `dd` 1238⁄1157,
  `cc` 14856⁄1157, `nd` 685⁄642, `nc` 1370⁄107, `sp` 1⁄65536.
* `⟨decimal⟩⟨unit⟩` is `trunc_toward_zero(round_ties_away(65536·decimal) ·
  ratio)`: the decimal is rounded to scaled points first, then the unit
  conversion is truncated. So `0.1pt` is 6554sp and `1in` is 4736286sp.
  ([*texdimens*][texdimens].)
* Glue is a width plus stretch and shrink, each with an order of infinity:
  finite, `fil`, `fill`, `filll`. ([*TeXbook*][texbook] ch. 12.)
* `\numexpr` and `\dimexpr` evaluate `+ - * /` with `*` and `/` binding
  tighter than `+` and `-`, left to right within one precedence level, and
  allow parenthesized subexpressions. Division rounds to nearest, ties away
  from zero. A multiplication immediately followed by a division is one
  scaling operation, not two rounded steps. Operators, parentheses and the
  terminator are looked for in the next non-blank token after expansion, so
  `\def\a{(4-1)}\numexpr 2*\a\relax` is 6. Registers nothing has assigned
  hold zero. One `\relax` may terminate the
  expression and is absorbed. Otherwise it ends at the first token that cannot
  continue it, and that token is not absorbed. An overflow anywhere
  (beyond 2³¹−1, or `\maxdimen` for dimensions and glue) makes the whole
  expression 0 with "Arithmetic overflow". ([*etex_man*][etex_man] § 3.5, [etex.ch `scan_expr`][ech-scan_expr].)
  Precisely ([etex.ch `scan_expr`][ech-scan_expr]): an operand beyond its level's bound (2³¹−1 for
  numbers and for the factor of `*` or `/`, `\maxdimen` for dimensions
  and each glue component) is an error. `+`/`-` is `add_or_sub`, `*`
  `mult_integers` or `nx_plus_y`, `/` `quotient` and `*`…`/` `fract`
  (`x·n/d` rounded, ties away from zero, checked only against the final
  bound, so `\numexpr 65536*32768/2` is 2³⁰). Adding glues of different
  orders keeps the higher one *unnegated*, even for `-`
  (`\glueexpr 1pt plus 2fil - 3pt plus 1fill` is `-2pt plus 1fill`). An
  expression of one glue is not normalized, so `\gluestretchorder` of
  `\glueexpr 0pt plus 0fil` is 1.
* Register arithmetic ([tex.web §§ 105][tw-105]–[106][tw-106], [1236][tw-1236]–[1240][tw-1240]) is on 32-bit
  integers. `\advance` of a count or a dimension has **no** overflow
  check and wraps (`2147483647+1` is −2³¹, a dimension may pass
  `\maxdimen`, up to 2³¹−1sp). Glue widths and amounts wrap alike. Of
  different orders, a zero stretch or shrink first takes order normal, and a
  higher order replaces a nonzero lower one ([tex.web § 1239][tw-1239]). `\multiply` is
  `mult_integers` (bound 2³¹−1) for a count and `nx_plus_y` (bound
  `\maxdimen`) for a dimension and each glue amount, orders kept.
  `\divide` is `x_over_n`, truncating toward zero (−2³¹ ÷ −1 is −2³¹).
  "Arithmetic overflow" (a bound passed, a zero divisor) leaves the
  register unchanged. A glue assigned with all three amounts zero becomes
  the zero glue of order normal (`trap_zero_glue`, [tex.web § 1229][tw-1229]), except a
  `\tabskip` while a preamble is scanned.
* `scan_dimen` ([tex.web §§ 448][tw-448]–[461][tw-461]): the fraction is `round_decimals` of at most 17
  digits. An integer part of 2¹⁴pt or more, or a result of 2³⁰sp or more,
  is "Dimension too large" and `\maxdimen` (with its sign). `true` first
  divides by `\mag` (`xn_over_d`). A `\mag` outside 1–32768 raises "Illegal
  magnification" and is set to 1000 globally. The first `true` unit or shipped
  page fixes `\mag` for the job: a later value is an error and taken back
  ([tex.web § 288][tw-288]). A unit that is an internal dimension (`\dimen0`, `\wd0`),
  `em`, `ex` or pdfTeX's `px` scales by
  `nx_plus_y(n, v, xn_over_d(v, f, 2¹⁶))`, whose overflow is `\maxdimen`
  *before* the sign: `20000\dimen0` with `\dimen0` at −1pt is `+\maxdimen`. `sp`
  ignores the fraction. `fil`, `fill`, `filll` scale no unit. More `l`s
  stay `filll` and raise "Illegal unit of measure (replaced by filll)"
  ([tex.web § 454][tw-454]).
* `em` and `ex` are `\fontdimen6` and `\fontdimen5` of the current font
  ([tex.web § 455][tw-455]), known when its metrics are.
* A number with no digits is 0 ("Missing number, treated as zero",
  [tex.web § 446][tw-446]). A token of unknown meaning where a number is expected
  makes it unknown.

### Fonts

* `\font\cs=⟨file name⟩` with `at ⟨dimen⟩` or `scaled ⟨number⟩` reads the
  name like `\input` does, and the space that ends it is consumed. `at`
  outside (0, 2048pt) becomes 10pt, and `scaled` outside 1–32768 becomes
  1000. A font already loaded with the same name and size (or the same
  request) is shared, so `\ifx` sees one font. LuaTeX shares none, and luaotfload one of the same name and
  request. ([tex.web §§ 526][tw-526], [1257][tw-1257]–[1260][tw-1260].)
* Metrics come from the TFM file, found beside the document or under the
  trees' `fonts/tfm` (through `ls-R`). `\fontdimen`, `\fontcharwd…ic`,
  `\iffontchar` and `\fontname` answer with the numbers the engine
  computes (`store_scaled`, [tex.web § 571][tw-571]). A missing character measures 0.
  `\fontdimen` past the end grows the table only for the font loaded last,
  and the new entries start at zero ([tex.web § 580][tw-580]). Assignments to
  `\fontdimen`, `\hyphenchar` and `\skewchar` are global.
* A font the engine cannot load is `\nullfont`, with the warning
  `font-not-loadable` unless `\suppressfontnotfounderror` is positive.
  When whether it loads is unknown, the font's metrics and parameter count
  are unknown, and an `\ifx` against `\nullfont` is undecided. That happens
  when pdfTeX has only a METAFONT source (mktextfm may build the TFM), and
  when LuaTeX has no TFM (luaotfload's Lua callback may find the font).
* XeTeX (`load_native_font`): a `"quoted"` name is tried first as an
  installed font, then as a TFM file. An unquoted name is tried as a TFM
  file first. An installed font is `[file]` under the trees' `fonts/opentype`
  or `fonts/truetype`, or a family, full name or PostScript name that
  `fc-list` lists, which asks fontconfig as XeTeX does. Of a single `[file]`
  font satex reads the OpenType tables (`crates/tex/src/engine/otf.rs`): the character map
  (`\iffontchar`, `\XeTeXcharglyph`, `\XeTeX{first,last}fontchar`,
  `\XeTeXcountglyphs`), advances (`\fontcharwd`, `.notdef`'s for a missing
  character), `\XeTeXfonttype` 2 unless it has Graphite tables, and the
  eight parameters: slant −tan(italic angle), space, space/2, space/3,
  x-height, the size, space/3, cap height, font units scaled in single
  precision and rounded as XeTeX's `D2Fix`. The design size is not read, so
  it is unknown. A font loaded without `at` therefore has an unknown size, and
  so has the `at` clause that `\fontname` and `\meaning` print. Glyph
  heights, depths, names and layout tables are unknown too. A font that
  fontconfig finds by name is unknown in all of these. A query on such a
  value still reads its operands. For a TFM font those queries answer at
  once and read nothing past the font (`not_native_font_error`).
* LuaTeX's `\fontid` is the font's number, with `\nullfont` as 0 and the
  others numbered in the order they were loaded. `\setfontid` selects a
  font by that number.
* `\Umathcode` and `\Umathchardef` pack family·2²⁴ + class·2²¹ + slot.
  `\Udelcode` packs 2³⁰ + family·2²¹ + slot. `\the\Umathcode` reads 0
  ("try `\Umathcodenum`"). An extended code read through `\mathcode` or
  `\delcode` is 0, as XeTeX 0.999998 reads it.
* The pdfTeX per-character codes start at 1000 for `\efcode`, 1 for
  `\tagcode` and 0 for the rest (`\lpcode`, `\rpcode`, `\knbscode`, …).

## 12. The LaTeX2e layer

What does `satex` record for `\newcounter{fig}`? It runs the real `\newcounter` from the installation's
[`latex.ltx`][latex.ltx], sees that a count register was allocated, and records a counter. The same holds for
`\newcommand`, `\newif`, `\DeclareOption`, `\define@key` and the rest: the kernel, class and package files run
as the engine runs them, apart from the optional user stubs of § 16. Each ends in an ordinary primitive
(`\def`, `\let`, a register allocation), recorded as a `Definition` fact whose `by` names the command the file
called, a user's own wrapper included.

A format is what the installation makes for the engine (`fmtutil.cnf`), not the kernel's file alone. `satex`
starts from that file where the installation has it: `pdflatex.ini`, `xelatex.ini`, `lualatex.ini`, and for
plain TeX `pdfetex.ini`, `xetex.ini`, `luatex.ini`. So a document starts with the page size and PDF version of
`pdftexconfig.tex`, and plain TeX with the languages of `etex.src` and, under XeTeX and LuaTeX, the codes of
Unicode's letters.

A definition's semantic tag is read off what running it left behind, never
off the defining command's spelling:

* **counter** / **length**: a count or skip register was allocated. The
  counter's storage prefix (`\c@` in a stock kernel) is learned once by
  probing `\value` with a made-up name.
* **switch**: the name starts `if` and now means `\iftrue` or `\iffalse`,
  `\newif`'s own effect ([*TeXbook*][texbook] App. B, [`plain.tex`][plain]).
* **environment**: `\⟨x⟩` and `\end⟨x⟩` were defined at the same source
  position, `\newenvironment`'s own effect.
* **option**: a macro was stored as `\ds@⟨option⟩`, the kernel's own
  bookkeeping for a declared option ([*clsguide*][clsguide] § 4.4–4.5). `\ProcessOptions`
  runs the declared options in declaration order against what the package
  and the class were given, `\ProcessOptions*` in the given order instead.
* **key**: a macro was stored under a key-store convention `\define@key`,
  keyval's `\setkeys`, or pgfkeys/l3keys use, `\KV@⟨family⟩@⟨key⟩` (or a
  package's own renamed copy of the same prefix, as enumitem's `enitkv@`
  is) or `\pgfk@⟨path⟩` and its `.@cmd`/`.@def` companions, recognized by
  the convention. The package name plays no part.
* Otherwise, the primitive that made it: `\def` is `macro`, `\let` is
  `alias`, a register allocation is `register`.

Argument signatures are found the same structural way, including for
`\NewDocumentCommand`: every command's signature is *probed* (§ 13). No spec
table is read, because `\def`, ltcmd/xparse's own expansion, and
a package's own `\@ifnextchar`-style hand code all look the same from
outside.

Labels, citations and the other keys a document declares through its
auxiliary files are observed, not looked up. Each line a `\write` hands an
opened file is run in a copy of the kernel state at `\begin{document}`, where
the next run reads the `.aux` back. A key is text the document itself gave the
writing call. A name the line defines from such a key is a declaration of
that key (`\newlabel{k}` defines `\r@k`, `\bibcite{k}` defines `\b@k`). A
body call that reads a name of that shape uses the key. A line that writes a
citation for the program reading the file names a citation. A name ending in
`.bib` is a bibliography. Keys that never pass through a `.aux` file, such as
glossary entries, are declared during the run the same way. The first call
that defines names of a key declares it. No table of `.aux` commands is
consulted.

A definition that is `\protected` in the real kernel is copied, not run,
when it appears in an `\edef` body, `\expanded`, `\message` or `\write`
([*etex_man*][etex_man] § 3.4). Examples are the expl3 definition functions
`\cs_new:Npn`, `\cs_set_eq:NN`, `\cs_generate_variant:Nn`,
`\prg_new_conditional:Npnn`, `\keys_define:nn`, the ltcmd declarations and
the lthooks setters.

## 13. expl3

An expl3 *function* is `\⟨module⟩_⟨description⟩:⟨signature⟩`, or
`\__⟨module⟩_…` when private. A *variable* is
`\⟨scope⟩_⟨module⟩_⟨description⟩_⟨type⟩` and has no colon. The signature gives
the number of arguments: one per letter of `N n c V v o x e f T F`, and an
empty signature means none. A signature containing `p` (a parameter text),
`w` (unspecified) or `D` gives no reliable arity. ([*expl3*][expl3] § 3.2.6, § 4.)

`satex` uses this rule to find the arity of an expl3 function whose
signature gives one, including functions it does not model. For the others
the arity stays unknown.

### Command signatures

For `\newcommand\hl[2][red]{…}`, `explain` reports `O{red} m`: an optional argument with default `red`, then a mandatory one. It
finds this by running the command. A copy of the machine reads `\hl{X}{X}{X}…` and stops at the first `X` that
the main loop takes itself, because `\hl` did not consume it. Here `\hl` consumes one `{X}`.

The copy starts at the end of the run, or at `\begin{document}` for the preamble, and nothing it assigns is
kept. Its input is `⟨p⟩`, what is known to be taken so far, followed by
`{X}{X}…`. `n` is how much of that the command consumes. The run also notes:

- where a parameter text was not matched ([tex.web § 398][tw-398], "doesn't match its
  definition"): required text such as the `x` of `\def\a x#1`, or a delimited
  argument that ran out of input before its delimiter ([§ 338][tw-338]–[339][tw-339]), or the `{` of
  `#{`. This is learned wherever it happens, in the command's own parameter
  text, in a macro it calls in any position, behind `\@ifnextchar` or
  `\futurelet`. Consumption stops there: the argument was not read.
- which characters a probe character, taken by `\let` or `\futurelet`, is
  compared with by `\ifx` (what the command looks for there).
- which keywords and quantities TeX's scanners read at a probe character
  ([The TeXbook][texbook], chapter 24): `to`, `plus`, `=`. ⟨number⟩, ⟨dimen⟩, ⟨glue⟩.

At `⟨p⟩`, in order: a star is taken when `⟨p⟩*…` consumes exactly `n + 1`
and is wanted to the same effect after it (or, where nothing was wanted, the
starred form then wants a delimited argument: `\@ifstar\a\b`). A character
`c` looked for is an optional argument (the probe adds `[P]`, with `P` a
probe character, and the command consumes `n + 3`), a flag (`c`, as ltcmd's
`t`), an embellishment (`c{X}`, `e`) or the opening of a delimited argument
(`cP` followed by the closing the run then wants, `d`/`r`: required when the
call without it raises an error). None of these is taken when it is the very
text the plain call was refused for (`\def\a[#1]`), or when a macro took it as
text of a delimited argument (`\def\a#1#{…}`). Then a keyword tried before
any quantity began there, with the quantity it takes, keywords taking the
same being alternatives (`to|spread`). Then a quantity. Then required text or
a delimited argument wanted right here, and a mandatory argument when `n > 0`.
The default of an optional argument is shown when the macro argument that
held `P` holds text of its own when the bracket is left out, and text no call
can write (ltcmd's `-NoValue-`) is none. The probe is bounded in tokens and
time. Past what it could decide the signature is unknown (`…`). Where it
cannot say at all, a delimited parameter text is what the command reads.

Signatures use xparse's letters, `s`, `m`, `o`, `O{…}`, `t…`,
`d`/`D`/`r`/`R`, `e{…}` and `u{…}` for text up to a delimiter. What xparse has
no letter for is written as follows. Required text is written as itself,
`[kw ⟨quantity⟩]` is a keyword and `⟨quantity⟩` is a quantity. `effective` writes a call. An expl3 name's
signature is only compared with this (`expl3-signature-mismatch`).

### Meanings and their context

`\item` outside a list raises the kernel's error, inside `itemize` it starts a list item:

```tex
\item a                               % "Lonely \item": the kernel's error
\begin{itemize}\item a\end{itemize}   % a list item
```

So one name can mean different things at different places
([Queries, Several definitions](doc/wiki/queries.md#several-definitions)). Every recorded definition carries the environment stack in force where it
was made, `\@currenvir` generalized to however deeply the run had nested.
The stack is tracked the same way as the document's boundary (§ 9), read from the `\begin`/`\end` the run executes, never
from a table of environment names. `explain` groups a name's definitions by
that context: two made in different places with the same replacement text
are one meaning, shown under every context that holds it. Two with different
text are two meanings.

A name never redefined can still differ by context when what it calls does:
the error a real use in the run raised there (found the same way
`raised-error` lint finds one) stands in for the meaning. Without a real
use in that context, the meaning falls back to what probing the command turns
up instead.

## 14. Where `satex` is not exact

In `\ifnum\pdfuniformdeviate 10>4 \def\x{A}\else\def\x{B}\fi`, no analysis can know which `\x` a run
gets. `satex` **over-approximates** there: it takes every outcome the engine could take, so afterwards `\x` is
`A` or `B`. The aim is that nothing real is missed. Tests check the Rust code against the rules above, no proof
does: the [Lean model](semantics/PROOF-STATUS.md) proves a part of the rules and domains, and it does not read
the Rust. Known departures are listed in [mapping.md](semantics/mapping.md).

Where every outcome would be useless (where floats land, positions on the page), a named assumption
(`analysis.assume_*`) decides instead. It is reported where it is made, and the findings after it say they rest
on it ([soundness invariant](doc/wiki/domains.md#soundness-invariant)).

### Undecided choices

The example above splits the run: one path takes each arm. The same happens for every choice `satex` cannot
decide: an undecided conditional (`\ifcase` over an interval included), a
name a join left with several meanings, a set of modes, unknown digits at
`\futurelet`, an unknown character that may be active, or a conditional
crossing a file end.

Past `limits.choices` (8) choices on one path, or past 64 runs of
one command, a choice no longer splits. Both arms
are then skipped to their `\fi`, the assignments their code may make are still applied, and the
arms give unknown text. The run reports the assumption `undecided-condition`.

### Arms inside an expansion

In `\edef\y{\ifnum\x>0 a\else b\fi c}` with unknown `\x`, the two arms meet again before `c`, and `\y` holds
one token that stands for `a` or `b`, then `c`. So in a body read while expanding (`\edef`, `\xdef`,
`\message`, `\write`, `\expanded`), `k` independent tests cost `k` splits, not `2^k` runs, and no arm is
skipped. The arms join at the latest at the body's `}`. The body keeps what both arms assigned. If an arm's
text is not brace balanced, the token stands for unknown text.

A `\csname` joins its arms at `\endcsname` the same way. Elsewhere, such as in a number scan or an argument,
the command is run again from its start with the other arm chosen. With `arm_joins` off, every choice is
made that way, and the arms' environments are merged (§ 9). A name defined
in any arm then exists afterwards and carries the control dependency that
made it.

### Loops

**[abstraction]** `\loop\advance\count1 1 \ifnum\count1<\pdfuniformdeviate 100 \repeat` may run any number of
times. `satex` cannot follow each, so it analyzes the loop to a fixpoint.

A command that branches is a *loop head* while its paths run. A path that comes back to the head at the same
place (below) with nothing read from the source since is one more pass (`\loop … \ifhbox … \repeat`,
pgfmath's `\let\next\pgfmathdivide@@ … \next`). Its state is joined into the head's (the bindings as
under [joins](#joins), the modes united). It goes on only if the join grew the head's state, and then from the
join, which covers every earlier pass. When nothing grows, the head has its fixpoint and the last paths are the
loop's result for every number of passes.

After `limits.widen_after` passes (3), every binding that still grows is **widened**: a set of meanings becomes
an unknown meaning (a switch an undecided switch), the moving bound of an interval goes to the end of TeX's
range, other values become unknown. In the example the bound of `\count1` that still moves is widened instead
of growing by one more. A head still growing after `2 × widen_after` passes is summarized, so every loop ends
within `2 × widen_after + 1` passes.

A head met deeper in its input each time is a recursion. Past `limits.recursion_depth` (100) levels it is
widened and the run reports `recursion-widened`.

### Numbers are intervals

**[abstraction]** After `\count1=\pdfuniformdeviate 10`, `\count1` is a number in `[0, 9]`, so
`\ifnum\count1<10` is decided. A count or dimension whose value is not known is an interval `[lo, hi]` within
TeX's 32-bit range and, when there are at most `limits.value_set` (8) possible values, one of a set of values.

* An unknown count, a box dimension, a node size and a widened number start from the whole 32-bit range, which
  `\advance` can reach.
* An unseen dimen register starts from ±`\maxdimen`: every scan of a dimension clamps there
  ([tex.web § 448][tw-448], [§ 460][tw-460]), and `\the` of one past it prints unknown digits, never a known value.
  Glue amounts of unknown value keep ±`\maxdimen` though `\advance` may pass it. This is an open imprecision.

**Arithmetic.** `\advance`, `\multiply`, `\divide` and every step of `\numexpr` and `\dimexpr` are TeX's exact
operation (§ 11) on every combination of members when there are at most 64 combinations. Otherwise it is the
operation on unbounded integers at the corners of the intervals, with each interval cut at zero (each operation
is monotone in each argument where the sign is constant, truncation and rounding included).

* A corner past the bound is an error. The result is then the in-range results, joined with the unchanged
  register (`\multiply`, `\divide`) or with 0 (an expression, whose error makes the whole result 0). A zero
  divisor in the interval is such an error too. An expression every member of which errs is 0.
* A wrapping `\advance` (or −2³¹ ÷ −1) whose corner may leave 32 bits gives any 32-bit number.
* A `\glueexpr` with an unknown operand is unknown.

**Tests.** `\ifnum`, `\ifdim` and `\ifodd` are decided whenever the intervals (or every pair of members) decide
them. `\ifcase` is decided when the selector's interval lies in one case (all negative is the `\else` text).
Otherwise it splits only into the arms from the lowest to the highest value, and the `\else` text when the value
may be negative or past the last arm. An undecided `\ifnum` or `\ifdim` of a register against a known number
narrows the register on each arm: on the true arm of `\ifdim\wd0>5pt`, the width `\wd0` of box 0 is more
than 5pt.

**Printed numbers.** `\the` or `\number` of an unknown number gives unknown digits. A bounded one (an interval,
or `\pdfuniformdeviate n`, between 0 and `n` with `n` excluded) prints as one token of unknown digits that
carries its bound, its `-` included when it may be negative.

* Scanning the token back keeps the bound, also after a macro passed it on as an argument. So `\number\numexpr`
  and expl3's `\int_eval:n` keep bounds through text.
* `\ifx` of `-`, or of a digit the bound rules out, against it is decided.
* A recursion that divides the number until it is small (`\int_to_Hex:n` over `\int_rand:n`) ends where the
  bound says.
* Two such tokens join to the digits of the smallest interval holding both.

pdfTeX's `\pdflastobj`, `\pdflastannot`, `\pdflastlink`, `\pdflastxform` and
`\pdflastximage` are object numbers in [0, `\maxdimen`], so `\ifabsnum`
of one against `\maxdimen` (expl3's intarray overflow test) is decided.
A brace met by `\csname` after an unknown part of its name ends the
name, which is unknown, and leaves what follows the brace where it is.

### Paths join by program point

pgfmath's parser hands its continuation from macro to macro and tests at each step. Run apart, its paths
would double at each test. So paths wait on a worklist and join where they stand at the same place: the same
input, conditionals, groups and source progress.

* Paths at one place that differ in what a join would lose (mode,
  category codes, `\endlinechar`, a waiting `\afterassignment` token,
  `\openin` streams, waiting `\aftergroup` tokens) are kept apart, at most
  two per place and only inside an expansion. Between two lines of a file
  the statement is over and they join.
* Both arms of a conditional that
  closed the same `\fi` (the same `\if…` at the same depth of the
  conditional stack, [tex.web § 498][tw-498]) join there too, whatever else
  tells them apart, as long as they wait to run the same code. Different waiting `\aftergroup`
  tokens join into one token that holds each list as one of its meanings.
* The save stacks join too: a group end puts back what either path saved
  in it ([tex.web §§ 268][tw-268]–[283][tw-283]).
* The path furthest back in the source and in
  its input runs first, so the others wait where it will reach them. No
  path is dropped: paths that do not meet run on apart until they end. A
  path that reaches `\end` stops.
* Past `limits.paths` (16) waiting paths, two paths that differ only in the text left in their token lists are
  joined. Each list keeps the ending both have in common, and what comes before
  it becomes one token that stands for either text (`paths-widened`).

### Typesetting

Most of typesetting is not modeled: page breaks and many box sizes and list items are unknown, so a test on
them is an undecided choice as above. [Box sizes](#box-sizes) says which are known. `\lastnodetype` after a box
is any of 1–10. After a display it is unknown, where TeX knows 1, 2 or −1, and the list after a display is not
followed. The mode is tracked (§ 9).

### Unknown text

In `\scrollmode`, `\read-1 to\name` waits for the user to type. `satex` cannot know what was typed, so `\name` holds a token of unknown meaning.
The same token stands for a random number's digits, an unknown register or parameter under `\the` or
`\number`, `\string` with an unknown `\escapechar`, a line read from a stream that is not open in `\scrollmode`
or `\errorstopmode`, and the text of an undecided conditional inside an `\edef`. A number scanned from it is
unknown, text built from it (`\detokenize`, `\pdfmdfivesum`) is unknown, and `\ifx` of a macro holding it with
another macro is undecided.

**In a name.** `\csname MT@\name\endcsname` is one control sequence of unknown meaning, known by the text
before and after the unknown part.

* Defining it may define any name with that prefix and suffix, so from then on such a name is not known to be
  undefined. A name outside the prefix stays unaffected: `\MT@inh@…` never defines `\@nil`.
* While no defined name has that prefix and suffix and no such definition was made, the name is undefined
  whatever the unknown part is, so it is `\relax` as TeX makes it (tex.web § 372). expl3's `\cs_new:cpn` on
  such a name therefore finds it free instead of taking its error path.
* Defining unknown text alone as a name leaves no name known to be undefined.

**At a delimiter.** A delimited argument that meets unknown text at brace level 0 may end inside it, and
required text before an argument is taken to begin there. What follows the delimiter is read next as unknown
text of the same kind.

* Only the text before the first delimiter is free of it (tex.web § 392), so the rest may hold it again, or the
  next one (`macro:#2->#3` of a `\meaning`).
* The delimiter can begin in the text only where the text's class allows the delimiter's first token. Where
  the argument read so far ends in the delimiter's first tokens and the text may begin with the rest, one path
  ends the argument before those tokens.
* On the path where the text holds no delimiter, the argument is exactly what was read. A runaway on that path
  (§§ 395–396) refutes it, because of the named assumption "the document compiles". So does a runaway on any
  path that took an arm over unknown text in the same command: the path is dropped while another arm goes on,
  and kept with its error when it is the last. An error whose cause is exact whatever was approximated, a name
  certainly undefined being run (§ 370), refutes a path too.
* A loop taking bounded text apart ends as the text shrinks. One over unbounded text ends at its loop head.

**Unknown digits** taken as one token (an undelimited argument, the token `\futurelet` looks at) are one
digit or `-` (a digit 0 to 9 when the bound excludes negatives), followed by unknown digits that may be none.

* Where `\futurelet` looks at them, the run splits into a path on which it sees one more digit and one on which
  it sees what follows.
* `\csname` of a name with one unknown digit in it is one of the ten names, holding one of their meanings (an
  undefined one `\relax`). `\ifx` of names that hold one of several meanings is decided when every pair of
  meanings decides it alike, and `\let` copies the set.
* `\expandafter` of a name of unknown meaning, and `\edef` expanding it, give unknown text. `\expandafter` of a
  name a join left one of several macros without parameters gives a token that stands for one of their texts.
  Signs that come from such a name whose every text is signs make the number unknown and are read past.

### Box sizes

`\setbox0\hbox{Hi}` has a known width: the two characters' widths from the font's TFM file, plus their kern
if the font has one. A box's size is its list's natural size ([tex.web §§ 649][tw-649], [668][tw-668]) while
every item on the list is known: characters by their TFM metrics with
kerns and `=:` ligatures ([tex.web §§ 1034][tw-1034]–[1040][tw-1040]), interword glue by the space
factor ([§§ 1041][tw-1041]–[1044][tw-1044]), kerns, glue, rules, boxes, and whatsits, marks and
penalties, which add nothing. `\lastskip`, `\lastkern`, `\lastpenalty`,
`\unskip` and relatives read and change the last items ([tex.web §§ 424][tw-424], [1105][tw-1105]).
Math, alignments, paragraphs, other ligatures and
native fonts leave the size unknown. `\ht` and `\dp` of an `\hbox` and `\wd` of a `\vbox` of unknown size
are at least zero ([tex.web §§ 649][tw-649], [668][tw-668]), and a known factor times a
dimension in an interval gives the interval between the scaled bounds.

### Unknown characters and operands

A character of unknown text after `` ` `` has an unknown code, no improper
constant. An operand a widened conditional may have written is unknown,
not missing, and code in its arms leaves unknown text after the value.
The digits of an unknown number (`\the`,
`\number`, `\romannumeral` of an unknown quantity) are unknown text to a
scan and to `\csname`, but a character of category 12 to `\ifx`, `\if`,
`\ifcat`, `\let` and `\futurelet`: `\ifx` against a macro or a
primitive is false, against a character of another category false, and
against one of category 12 undecided. `\if` is undecided unless the other
token is a control sequence.

### A skip that leaves its file

A package macro holds `\iffalse` without its `\fi`, or `satex` got a test wrong in package code. TeX would
skip on into the document. When a skip for a conditional whose `\if…` came from one file reaches another
file's text, the run splits (`conditional-crosses-file`): one path skips on as TeX does, the other ends the
conditional there, as TeX would at that file's end (§ 9). The paths join like the arms of an undecided
conditional, so the document is never silently swallowed. Inside an `\edef` or a scan only the second path
is taken.

### Joins

After `\ifnum\x>0 \let\next\a\else\let\next\b\fi` with unknown `\x`, `\next` means *one of* `\a` and `\b`.

* **[abstraction]** A name keeps up to `limits.meaning_set` (8) meanings. More widen it to an unknown meaning,
  and everything that does not look at the set sees an unknown meaning anyway.
* `\ifdefined` and `\if` are decided when every member decides them alike.
* A register or code assigned on one path only is unknown after the join. A register the paths left with
  different numbers holds their join (above).
* Executing `\next`, or comparing it with `\ifx`, splits the run into a path per meaning, so `\a` and `\b` each
  run on their own path, and `\ifx\next\relax` is false on both.
* A token that stands for one of several texts (a join left it in a body or an input) is, as an operand of
  `\ifx`, that text on a path per text, so the first token of each is compared.
* The paths join like the arms of an undecided conditional, and a dispatch that comes round again is a loop
  head as above.
* After `limits.meaning_splits` (4) such splits on one command's path, or past `limits.choices`, or inside an
  `\edef` or a scan, the name is one of unknown meaning.
* A name that is a switch on every path (`\iftrue`, `\iffalse`, or a switch already joined) is an undecided
  switch after the join. It is still a conditional, so its `\else` and `\fi` match it.
* `\endinput` on a path ends the file for that path.

### File end inside a scan

A file that ends in `\def\x{abc` still defines `\x` as `abc`, because TeX inserts the
`}` ([tex.web §§ 336][tw-336]–[339][tw-339]). The same holds for a `\scantokens` pseudo file:

* A definition or text being scanned is ended by the inserted `}`.
* Skipped conditional text is ended by `\fi`.
* A macro whose arguments are being matched abandons the call.

Each is a `file-ended` warning. Only a scan ends there. Reading outside a scan goes on
in the file that opened this one, so the `\futurelet` of
`\@ifnextchar` sees past the end of an `\input` file, and a `\usepackage`
or `\documentclass` on that file's last line still loads.

`\everyeof` is read first when an `\input` file
or pseudo file ends, so a scan can find its delimiter there (expl3's
`\file_get:nnN`). ([etex.ch `every_eof_loc`][ech-every_eof_loc], eTeX's patch to [tex.web § 362][tw-362].) The token `\noexpand` reads is read with the scanner
normal, so `\everyeof{\noexpand}` still lets a scan run past the end. A
file that `\endinput` ended does not read `\everyeof`.

### `\endinput`

In the line `\endinput\message{still}`, the message is printed: `\endinput` only sets a
flag, and the next file to ask for a line takes it and closes ([tex.web § 362][tw-362]). So the rest
of the line runs and the next line does not, whatever file or token list
the `\endinput` stood in. A file opened before the flag fires takes it
over: `\endinput\input a` ends `a` after one line and reads the outer file
on. The flag is one global in [tex.web][tex.web], and eTeX reads a `\scantokens`
pseudo file with the same code, so `\scantokens{\endinput}` ends the pseudo
file alone. Closing a file closes no group: one that an `\input` file
leaves open stays open in the file that read it, and is an `unbalanced-file`
report at the end of the run. Under an undecided conditional each path ends
its own file.

### Limits

A macro that calls itself without end cannot be analyzed to the end. Three limits therefore give up
completeness instead of over-approximating. Each reports an imprecision diagnostic naming the construct and
the limit, and every finding that depends on that point says so.

* **Recursion** is what the run observes: a macro is recursive when its
  expansion reaches it again. That is a call written in the replacement text
  of a macro whose expansion is under way, or whose expansion just ended
  with that call (a tail call). A name handed in as an argument does not
  count. A redefinition forgets what earlier definitions reached. Only for a
  document macro nothing expanded are the names in its replacement text
  taken as its calls, and findings then say so. `unguarded-recursion` reports
  an observed recursion only when the run could not see it end.
* **Recursion depth** is widened: a macro that re-enters itself deeper than
  `limits.expansion_depth` (512), or is expanded more than
  `limits.site_expansions` (16384) times at one call site (the shape of every TeX loop), stops being unfolded, and
  its result becomes unknown.
* **Budgets** come in two kinds. Sizes a region can grow and give back (the
  expansion stack, held tokens, the save stack) cut that region as the line
  guard below cuts a line, and the run reads on. A full graph stops growing,
  and the analysis goes on. Totals (`limits.steps`, `limits.facts`,
  `limits.memory`, `limits.seconds`) stop the run with a
  `budget-exhausted` diagnostic. As in TeX, running out of capacity stops the run, and so do more than 15 open
  (pseudo) files.

**Termination** does not rest on any of these. `\def\x{\x}\x` must end too, so one guard counts every step:
each token read, each pass of the path driver, each replay. It charges the
steps to the source line being read, paired with the data line `\read`
took last, over all paths.

* A line past `limits.line_steps` (in the body `limits.text_line_steps`) has the
  expansion above it cut and widened, and the line reads on after an unknown
  token. A later overrun skips the rest of the line (`stalled-line-skipped`).
* The run stops only when no input is left to skip to, or after
  `limits.line_overruns` overruns of one line.
* While the kernel is built, the first line past `limits.format_line_steps` ends the build, and the kernel is
  not kept.

So a run takes a bounded number of steps per line read, whatever the input.

Paths are bounded long before the steps are. The undecided
choices each place makes (a conditional, a name of several meanings) are
counted while one source line is read, over all paths and replays. Past
`limits.site_forks` (64) of them the expansion above the line is cut as the
guard cuts it (`site-forks-widened`): what it assigned is unknown, and the line
reads on after an unknown token. A choice inside a value scan is not
counted: its arms join where the scan ends, and they may hold what ends the number.

Every limit except `limits.seconds` counts steps or choices, so its result
does not depend on the machine. `limits.seconds` is the one wall-clock limit:
a run it stops can differ between machines.
If every path is dropped before the input ends, an approximation on the way was wrong, since a real run does
reach the end. The analysis then reads on from the last path, as after a cut, with everything that path
assigned since the paths parted widened (`analysis-ended-early`, an imprecision).
`limits.degrade_at_percent` lowers the precision limits once that share of `limits.steps` is spent. Its default,
100, never does.

`satex query diagnostics` lists every such point in a run, and
`satex lint --filter 'code=analysis-imprecision'` groups them by reason.

## 15. Caches

A second run of a document does not read `xcolor.sty` again: it replays what the first run recorded. That
must give the same answer as reading the file. The Lean model proves it for a replay whose
recorded reads and writes are complete. That the Rust records all
of them is tested, not proven.

* The **kernel cache** holds the meanings and catcodes [`latex.ltx`][latex.ltx] leaves. It
  is keyed on the installation, the engine, the preloaded format and the
  cache key, and rejected when a file it was read from changed.
* Every cache is keyed on a digest of the interpreter's source, comments and
  reporting code left out. No version is bumped by hand. An edit to what a
  cache holds or how it is encoded changes the key, so no build replays
  another's cache. Pruning keeps the newest caches of other keys and bounds the
  rest by size.
* Paths are stored relative to a root tag: `$TEXMF-DIST/…`, `$TEXMF-LOCAL/…`,
  `$PROJECT/…`. A load resolves them against its own roots, so a copied or
  unpacked tree reuses its caches.
* The kernel cache family is named by the release of the kernel itself: the
  year of `\fmtversion` in `latex.ltx`, and the path's year or the file
  stem only when it has none. A tree at any path is named alike.
* `satex cache export ARCHIVE` writes the caches this build can use, and the
  content hashes, into one file keyed by the cache key.
  `satex cache import ARCHIVE` unpacks them into the cache directory.
  An archive of another key or layout is skipped whole, and an entry that
  cannot be used alone is skipped with a line giving the reason.
* A **bundle** (`texmf.bundle`) is a directory laid out like `texmf-dist`
  with such an archive. Its root takes the tag `TEXMF-DIST` when no other
  root has it, else `SATEX-BUNDLE`, so caches built against an installation
  serve it. Alone, it replaces `kpsewhich` and the fallback paths, so a run
  needs no TeX installation.
* A file counts as changed when its content does. Its hash is kept per
  size and modification time, so an unchanged file is read once.

### Package caches

With the cache of `\usepackage{xcolor}` comes its *read set*: every meaning and
register value the package consulted before assigning it. The cache is replayed only where all of them agree.
Hooks, options
and the packages it asks about are ordinary kernel state (`lthooks`,
`\opt@⟨file⟩`, `\ver@⟨file⟩`) and enter the read set like any other name.

* **Class options.** The kernel's `\ProcessOptions` looks
  for each declared option in `\@classoptionslist` (`\in@` over an `\edef`
  copy). So a package that declares options, or maps the list itself, as
  xcolor does, is read again when the class options change. A package that declares
  no options stays served.
* **How much of a value.** A read records only the part it looked at: whether a name is defined, what
  skipping a conditional sees of it, and for `\ifx` of a macro with a
  non-macro only that it is a macro (the comparison is false whatever the
  text).
* **Text copied through.** `\xdef\l{\l,x}`, where `\l` holds characters only and no parameters, appends to
  the old text without looking at it (the kernel's `\@filelist`). The cache records the new text
  with a place for the old one, and a replay puts whatever `\l` holds then into that place. So a different list
  still replays and ends as reading the file would. Any other use of the old text is an ordinary read: a
  conditional, `\meaning`, a match against a delimited parameter, a copy under another name, a second copy, a
  local definition, or the text growing past a limit it met.
* **Segments.** The file is cut at line starts where the interpreter is at
  rest (no open group, argument or expansion beyond the load's own). Each
  segment stores its read set and its effect, and the segments form a tree.
  A run replays the longest prefix of segments whose read sets it agrees on,
  reads the rest of the file and stores that tail as a new branch. A
  segment is rejected when a file it read has changed or a name it looked up
  now resolves elsewhere.
* **Relocation.** The effect is relative to the load. Its call
  site and the call it is read on behalf of (`\begin{document}` for a load
  from a hook) stand for whichever are current where it is replayed. A
  redefinition's reset of what the name calls is replayed with the calls
  that follow it.
* **Registers.** What a package took from `\count10`–`\count19` it takes again from the replaying run's counters,
  and its registers are renumbered to match. **[abstraction]**
  A register number the package keeps as plain text, other than as a printed
  register such as `\count24`, is not renumbered.

## 16. Stubs

To skip what `\includegraphics` does and keep only "it leaves a box", write this in `satex.yaml`:

```yaml
stubs:
  \includegraphics: { args: "som", result: box }
```

The macro is then not run. Its arguments (`som`: a star, an optional and a mandatory one) are read and
recorded, a result is left (a box of unknown size, unknown digits, unknown text or nothing) and the names
in `sets` become unknown. The result is typed: an element of the
[lattice of unknown text](doc/wiki/domains.md#unknown-text), the narrowest one that is sound for the macro.

SaTeX needs no stubs, it runs the real macros. A stub is sound exactly when its summary is. `sets` must list every name the
macro assigns, and `result` must cover what it leaves. There are no stubs by
default. Each use is reported as an `assumption` (`stubbed`), once per name
and run. A stub applies only to the package's own definition. A document that
redefines the name gets its own meaning back.

[texbook]: https://ctan.org/pkg/texbook
[tex.web]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web
[tex-by-topic]: https://ctan.org/pkg/texbytopic
[etex_man]: https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf
[clsguide]: https://ctan.org/pkg/clsguide
[usrguide]: https://ctan.org/pkg/usrguide
[expl3]: https://ctan.org/pkg/expl3
[texdimens]: https://ctan.org/pkg/texdimens
[expl3-code]: https://github.com/latex3/latex3/tree/775c6d959c02152a881cb973d54cdf96e973be04/l3kernel
[plain]: https://ctan.org/pkg/plain
[latex.ltx]: https://github.com/latex3/latex2e/tree/e3b49d649b9d5b8d5abb3142d915f41c64a447a9/base

<!-- tex.web modules. Re-pin with `python3 scripts/tex-web-links.py --update SEMANTICS.md`;
     `--check` (run in CI) fails if these have drifted from the current upstream commit. -->
[tw-31]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L908
[tw-82]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L1875
[tw-105]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2254
[tw-106]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L2272
[tw-211]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4220
[tw-232]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L4811
[tw-240]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5228
[tw-262]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5588
[tw-265]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5652
[tw-268]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5813
[tw-269]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5859
[tw-279]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6010
[tw-283]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6070
[tw-303]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6475
[tw-306]: https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L6608
[tw-326]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7035
[tw-336]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7144
[tw-339]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7202
[tw-347]: https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L7326
[tw-352]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7371
[tw-358]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7503
[tw-360]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7522
[tw-362]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7563
[tw-367]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7681
[tw-372]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7745
[tw-373]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7759
[tw-392]: https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8022
[tw-398]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8133
[tw-424]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8517
[tw-446]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8802
[tw-448]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8829
[tw-460]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9056
[tw-449]: https://github.com/TeX-Live/texlive-source/blob/a553f86ad9f31c0a70b94c0245ab8247ff8b8c56/texk/web2c/tex.web#L8875
[tw-455]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8965
[tw-461]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9064
[tw-473]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9292
[tw-476]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9357
[tw-477]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9381
[tw-478]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9395
[tw-482]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9444
[tw-484]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9485
[tw-486]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9507
[tw-498]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9711
[tw-500]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9742
[tw-506]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9814
[tw-507]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9840
[tw-526]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L10201
[tw-571]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11108
[tw-580]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L11284
[tw-649]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910
[tw-668]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13152
[tw-1034]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114
[tw-1040]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20271
[tw-1041]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20321
[tw-1044]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20372
[tw-1045]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20377
[tw-1063]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20637
[tw-1077]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20915
[tw-1105]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21264
[tw-1110]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21332
[tw-1145]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21755
[tw-1200]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22526
[tw-1221]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22838
[tw-1229]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22996
[tw-1236]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23078
[tw-1240]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23160
[tw-1257]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23346
[tw-1260]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23404
[tw-271]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L5898
[tw-288]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L6129
[tw-338]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7184
[tw-343]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7267
[tw-348]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7345
[tw-354]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7401
[tw-410]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8285
[tw-454]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L8946
[tw-1069]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20735
[tw-1085]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21051
[tw-1088]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21089
[tw-1090]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21102
[tw-1095]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21162
[tw-1100]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21213
[tw-1239]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23143
[tw-1242]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23197
[tw-1253]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23319

<!-- etex.ch identifiers -->
[ech-pseudo_input]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/etexdir/etex.ch#L4654
[ech-scan_expr]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/etexdir/etex.ch#L5006
[ech-every_eof_loc]: https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/etexdir/etex.ch#L442
