# Recorded by scripts/record-demo.sh, which gives it a neutral folder ($SATEX_DEMO) and the satex to show.
Output doc/demo.gif
# the text of every screen, which record-demo.sh checks
Output doc/demo.txt

Require satex
Require vim

Set Shell "bash"
# 119 columns by 36 rows: every table fits
Set FontSize 22
Set Width 1700
Set Height 1000
Set Padding 16
Set TypingSpeed 31ms
Set Theme "Catppuccin Mocha"
Set WaitTimeout 600s

# Prewarm: the first run fills the package cache, so every shown run is warm
Hide
Type "export HOME=$SATEX_DEMO PATH=$SATEX_BIN:$PATH && cd samples && satex completions install >/dev/null"
Enter
Type `satex() { local c=$1; shift; command satex $c --color always "$@"; }`
Enter
Type `for c in summary lint; do satex $c -f paper.tex >/dev/null 2>&1; done; satex query definitions -f paper.tex >/dev/null 2>&1; satex query controls -f paper.tex '\ifdraft' >/dev/null 2>&1; satex trace -f paper.tex --lines 77:77 >/dev/null 2>&1; echo DO''NE`
Enter
Wait+Screen /DONE/
Type "clear"
Enter
Show

Type "# SaTeX supports various build systems, engines, and more!"
Enter
Type "satex --version | head -28"
Enter
Sleep 5s

# Type "clear"
# Enter
# Type "# Provide general document overviews "
# Enter
# Type "satex query summary -f paper.tex --stats | head -20"
# Enter
# Sleep 4.5s

Type "clear"
Enter
Type "# Expansion-Sensitive Linting"
Enter
Type "satex lint -f paper.tex --filter 'code~unused'"
Enter
Sleep 5.5s

Type "clear"
Enter
Type "# Inspection of macros"
Enter
Type "satex query explain -f paper.tex '\norm'"
Enter
Sleep 1.5s
Type "# These are also sensitive to the document position"
Enter
Type "satex query explain -f paper.tex '\usepackage' --at document"
Enter
Sleep 6s

# Type "# Inspect all parts affected by a toggle"
# Enter
# Type "satex slice -f paper.tex '\ifdraft' --forward | head -24"
# Enter
# Sleep 3.5s
Type "clear"
Enter
Type "# Extract a figure/table/... with everything it requires to compile standalone"
Enter
Type "satex slice --at 45-48 -f paper.tex | tail -n 30"
Enter
Sleep 5.5s

Type "clear"
Enter
Type "# See what a switch governs"
Enter
Type "satex query controls -f paper.tex '\ifdraft'"
Enter
Sleep 4.5s

Type "# List the switches the project defines"
Enter
Type "satex query definitions -f paper.tex --filter 'tag=switch and origin=document'"
Enter
Sleep 3.5s
Type "# Only the main names: no \drafttrue or \draftfalse next to \ifdraft"
Enter
Type `satex query definitions -f paper.tex --filter "tag=switch and origin=document and part_of=''"`
Enter
Sleep 4s
# Type "# List all (non-@) macros a package provides"
# Enter
# Type "satex query definitions -f paper.tex --filter 'package=mypackage and file~mypackage and not name~@'"
# Enter
# Sleep 5.5s

Type "clear"
Enter
Type "# Trace macro expansions interactively"
Enter
Type "satex trace -f paper.tex --lines 77:77 --interactive"
Enter
Wait+Screen /q quit/
Sleep 1.5s
Enter
Sleep .75s
Enter
Sleep 2.5s
Type "q"
Sleep .5s

Type "clear"
Enter
Type "# Use SaTeX in your editor"
Enter
Sleep 1s
Type "vim -n -u ../doc/demo/vimrc paper.tex"
Enter
# the server has analyzed once its signs stand in the margin
Wait+Screen /I>/
Sleep 2.5s
Type "/norm"
Enter
Sleep .25s
Type "K"
Sleep 2s
Type ":LspDiag show"
Enter
Sleep 2.5s
Type ":lclose"
Sleep .25s
Enter
Type "gg/WeirdMore"
Enter
Sleep 1s
Type ":LspRename"
Enter
Sleep 1s
Ctrl+U
Type "SuperWeird"
Sleep 1.5s
Enter
Sleep 3s
Type "gg"
Type "O"
Type `\highl`
Sleep 3s
Escape
Type ":qa!"
Enter
Type "# Thank you for watching!"
Enter
Sleep 1s
Hide
Type "rm -f .*.sw? *~"
Enter
Show
