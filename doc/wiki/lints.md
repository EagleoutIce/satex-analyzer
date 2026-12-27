<!-- generated from doc/src/wiki/lints.md.in by satex-doc; do not edit -->

<p align="center"><a href="https://eagleoutice.github.io/satex-analyzer/"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/wiki/img/satex-wide.svg" alt="SaTeX: Static Analysis for (La)TeX and Friends" width="600"></a></p>

# Lint rules

`satex lint` checks your document and reports likely mistakes, each with a rule name. It does not only search the source text. It first runs the document: it executes the TeX code from the first line to the last, as LaTeX does, without making a PDF. Where it does not know a value, such as a random number, this one run covers every value that a compile can have. The rules then check what happened in that run, such as which commands were defined and used and which characters were put on the page ([how SaTeX works](how-satex-works.md#11-lints-queries-and-editor-features)).

By default the findings are about your own files. `--all` adds those in the packages and classes they load. Two rules are off unless you remove them from the setting `lint_off`, since there is mostly nothing to fix in what they report. `analysis-imprecision` lists the places where SaTeX had to approximate or stop early. `assertion-proved` lists the [assertions](#assertions) that always hold. SaTeX also chooses settings by the kind of file (its profile). For packages, classes and plain TeX files it turns further rules off, such as `unused-label` ([profiles](configuration.md#profiles)).

- `satex lint --rules` lists all rules.
- `satex lint --explain CODE` explains one rule and how to fix what it reports.
- `lint_off` and `lints.⟨name⟩` in [`satex.yaml`](configuration.md) turn rules off and tune them.
- The [language server](lsp.md) shows the same findings in your editor.
- `satex query diagnostics` ([queries](queries.md#diagnostics)) lists TeX's errors and the places that SaTeX could not follow, apart from the rules.

The [ChkTeX table](../chktex-coverage.md) shows which rule covers which [ChkTeX](https://www.nongnu.org/chktex/) warning. [Primitive coverage](primitive-coverage.md) and [Domains](domains.md) describe how SaTeX gets the facts that the rules check.

Every rule has a number that never changes: a letter for its category and a count, such as `C012`. The letters are `C` correctness, `X` security, `S` style, `P` performance and `A` precision. A precision finding is about SaTeX itself: it could not work something out. The number appears before the rule's name in the text and GitHub output, as the rule id in SARIF and as the diagnostic code in the editor. `--explain`, `lint_off` and the suppression comments accept the number in place of the name.

## Rules

Use this table to find a rule that a finding names, and to see how serious it is and whether SaTeX can fix it.

The table links each rule to its explanation below. The shape before a name shows the severity: ◆ error, ▲ warning, ● info. The colored label shows the category. The engine column is filled when a rule applies only to some TeX programs (engines), such as pdfTeX or LuaTeX. The origin column names the [ChkTeX](../chktex-coverage.md) warnings that a rule covers. The quick fix column shows `S` for a safe fix and `U` for an unsafe one ([quick-fixes](#quick-fixes)).

| no. | code | kind | engine | quick fix | summary | since | origin |
| --- | --- | --- | --- | --- | --- | --- | --- |
| S077 | [`abbreviation-space`](#abbreviation-space) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | abbreviation of two words without a space | 0.2.11 | — |
| S001 | [`accent-on-dotted-letter`](#accent-on-dotted-letter) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | accent on a dotted i or j | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 7">chktex 7</a> |
| C001 | [`already-defined`](#already-defined) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | command already defined | 0.1.0 | — |
| A001 | [`analysis-imprecision`](#analysis-imprecision) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-precision">precision</span> | — | — | analysis had to widen | 0.1.0 | — |
| C044 | [`assertion-proved`](#assertion-proved) | <span class="sev sev-hint" title="default: hint">●</span> <span class="cat cat-correctness">correctness</span> | — | — | assertion always holds | 0.2.0 | — |
| C043 | [`assertion-refuted`](#assertion-refuted) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | assertion fails | 0.2.0 | — |
| A002 | [`assertion-unknown`](#assertion-unknown) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-precision">precision</span> | — | — | assertion not decided | 0.2.0 | — |
| C045 | [`assumption-made`](#assumption-made) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | — | document assumes a condition | 0.2.0 | — |
| C092 | [`at-outside-makeatletter`](#at-outside-makeatletter) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | internal command read as \@ and letters | 0.2.11 | — |
| S059 | [`bare-reference`](#bare-reference) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | reference without a name | 0.2.4 | — |
| C052 | [`bibliography-entry-missing-field`](#bibliography-entry-missing-field) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | cited entry lacks a required field | 0.2.0 | — |
| C002 | [`bibtex-command-under-biblatex`](#bibtex-command-under-biblatex) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | BibTeX command under biblatex | 0.2.0 | — |
| C071 | [`broken-bibliography-crossref`](#broken-bibliography-crossref) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | crossref to no entry, or to an earlier one | 0.2.6 | — |
| C003 | [`build-bibliography-disabled`](#build-bibliography-disabled) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | build never runs BibTeX or biber | 0.1.0 | — |
| S023 | [`build-bibliography-unneeded`](#build-bibliography-unneeded) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | build runs BibTeX without a bibliography | 0.1.0 | — |
| C004 | [`build-command-placeholders`](#build-command-placeholders) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | engine command lacks %S or %O | 0.1.0 | — |
| C005 | [`build-engine-mismatch`](#build-engine-mismatch) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | build uses the wrong engine or output | 0.1.0 | — |
| S024 | [`build-engine-options`](#build-engine-options) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | engine command lacks file:line or SyncTeX | 0.1.0 | — |
| C019 | [`build-missing-custom-dependency`](#build-missing-custom-dependency) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | glossary files have no latexmk rule | 0.1.0 | — |
| C083 | [`build-never-settles`](#build-never-settles) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | reference changes on every run | 0.2.11 | — |
| X008 | [`build-runs-code`](#build-runs-code) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | build file runs code of its own | 0.2.11 | — |
| C006 | [`build-shell-escape-missing`](#build-shell-escape-missing) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | build forbids needed shell escape | 0.1.0 | — |
| X001 | [`build-shell-escape-unneeded`](#build-shell-escape-unneeded) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | build allows unused shell escape | 0.1.0 | — |
| S025 | [`build-unused-custom-dependency`](#build-unused-custom-dependency) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | unused latexmk dependency | 0.1.0 | — |
| C020 | [`catcode-escapes-group`](#catcode-escapes-group) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | category code change outlives its group | 0.1.0 | — |
| C007 | [`caused-library-error`](#caused-library-error) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | package error caused by the document | 0.2.0 | — |
| S053 | [`clones`](#clones) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | repeated block of source | 0.2.0 | — |
| S002 | [`command-terminated-space`](#command-terminated-space) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | space eaten after a command | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 1">chktex 1</a> |
| S080 | [`comment-eats-space`](#comment-eats-space) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | line end lost to a comment | 0.2.11 | — |
| S026 | [`comment-marker`](#comment-marker) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | TODO marker in a comment | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 22">chktex 22</a> |
| S027 | [`computer-modern-in-t1`](#computer-modern-in-t1) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | <span class="eng" title="only under pdftex">pdftex</span> | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | T1 text relies on cm-super | 0.1.0 | — |
| C069 | [`conflicting-bibliography-fields`](#conflicting-bibliography-fields) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | fields that exclude each other | 0.2.6 | — |
| C021 | [`conflicting-color-definition`](#conflicting-color-definition) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | color name defined twice | 0.2.0 | — |
| C094 | [`count-mismatch`](#count-mismatch) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | list has another number of items than its lead-in says | 0.2.11 | — |
| S028 | [`csquotes-available`](#csquotes-available) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | hand-set quotes, csquotes not loaded | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 18">chktex 18</a> |
| S029 | [`dead-definition`](#dead-definition) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | definition replaced before use | 0.1.0 | — |
| C075 | [`dead-link`](#dead-link) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | link whose target is gone | 0.2.8 | — |
| C022 | [`delimiter-not-followed`](#delimiter-not-followed) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | \left or \right before a brace | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 43">chktex 43</a> |
| S003 | [`dimension-times`](#dimension-times) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | x instead of a times sign | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 29">chktex 29</a> |
| S071 | [`doi-in-url-field`](#doi-in-url-field) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | resolver link in `url` where `doi` belongs | 0.2.8 | — |
| S004 | [`double-space`](#double-space) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | double space | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 30, 39">chktex 30, 39</a> |
| S060 | [`doubled-punctuation`](#doubled-punctuation) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | doubled punctuation | 0.2.4 | — |
| C023 | [`duplicate-bibliography-entry`](#duplicate-bibliography-entry) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | key declared twice | 0.1.0 | — |
| C067 | [`duplicate-bibliography-field`](#duplicate-bibliography-field) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | field given twice in one entry | 0.2.6 | — |
| C050 | [`duplicate-bibliography-load`](#duplicate-bibliography-load) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | database loaded twice | 0.2.0 | — |
| C051 | [`duplicate-bibliography-work`](#duplicate-bibliography-work) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | one work under two keys | 0.2.0 | — |
| S030 | [`duplicate-color-value`](#duplicate-color-value) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | two names for one color | 0.2.0 | — |
| C024 | [`duplicate-label`](#duplicate-label) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | label defined twice | 0.1.0 | — |
| S031 | [`duplicate-package`](#duplicate-package) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | package loaded twice | 0.1.0 | — |
| S005 | [`ellipsis-dots`](#ellipsis-dots) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | three periods, not an ellipsis | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 11">chktex 11</a> |
| C025 | [`environment-mismatch`](#environment-mismatch) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | wrong environment closed | 0.1.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 9, 10, 15">chktex 9, 10, 15</a> |
| S054 | [`et-al`](#et-al) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | et al. spelled by hand | 0.2.0 | — |
| C040 | [`expected-load`](#expected-load) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | — | file read after what its code expects | 0.2.0 | — |
| C026 | [`expl-syntax-left-on`](#expl-syntax-left-on) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | ExplSyntaxOn never turned off | 0.1.0 | — |
| C027 | [`expl3-constant-set`](#expl3-constant-set) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | expl3 constant set again | 0.2.0 | — |
| S006 | [`expl3-scope`](#expl3-scope) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | expl3 scope prefix mismatch | 0.2.0 | — |
| C028 | [`expl3-signature-mismatch`](#expl3-signature-mismatch) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | expl3 argument signature mismatch | 0.1.0 | — |
| S007 | [`expl3-type`](#expl3-type) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | expl3 type suffix mismatch | 0.2.0 | — |
| C072 | [`figure-without-description`](#figure-without-description) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | figure without a description | 0.2.8 | — |
| S081 | [`footnote-before-punctuation`](#footnote-before-punctuation) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | footnote mark before a punctuation mark | 0.2.11 | — |
| X003 | [`foreign-read`](#foreign-read) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | reads a file outside the project | 0.2.8 | — |
| C057 | [`graphic-without-alt`](#graphic-without-alt) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | graphic without alternative text | 0.2.5 | — |
| S008 | [`group-local-definition`](#group-local-definition) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | definition lost when its group closes | 0.1.0 | — |
| S079 | [`hand-set-ordinal`](#hand-set-ordinal) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | ordinal ending typed by hand | 0.2.11 | — |
| S032 | [`hand-set-quantity`](#hand-set-quantity) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | hand-set number and unit | 0.2.0 | — |
| S052 | [`hand-written-author`](#hand-written-author) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | author name typed before a citation | 0.2.0 | — |
| S051 | [`hand-written-reference`](#hand-written-reference) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | number typed after a reference name | 0.2.0 | — |
| X007 | [`hidden-characters`](#hidden-characters) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | characters that hide what the text says | 0.2.11 | — |
| S069 | [`ignored-bibliography-field`](#ignored-bibliography-field) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | field the style never reads of this type | 0.2.6 | — |
| C087 | [`ignored-request`](#ignored-request) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | TeX ignores what the document asks for | 0.2.11 | — |
| C029 | [`ignored-verbatim-tail`](#ignored-verbatim-tail) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | text lost after verbatim end | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 31">chktex 31</a> |
| P002 | [`includeonly-available`](#includeonly-available) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | parts built whole | 0.2.0 | — |
| S033 | [`inconsistent-precision`](#inconsistent-precision) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | different decimals in a column | 0.2.0 | — |
| S068 | [`indistinct-colors`](#indistinct-colors) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | colors alike with color blindness | 0.2.5 | — |
| C068 | [`invalid-bibliography-field-value`](#invalid-bibliography-field-value) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | value is not what the field takes | 0.2.6 | — |
| C046 | [`invalid-directive`](#invalid-directive) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | unreadable satex directive | 0.2.0 | — |
| S057 | [`itemize-described`](#itemize-described) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | labelled items in an itemize | 0.2.1 | — |
| S056 | [`itemize-numbered`](#itemize-numbered) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | numbered items in an itemize | 0.2.1 | — |
| S076 | [`long-without-arguments`](#long-without-arguments) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | \long macro with no arguments | 0.2.8 | — |
| S067 | [`low-contrast-color`](#low-contrast-color) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | text color with too little contrast | 0.2.5 | — |
| C089 | [`lua-comment-eats-code`](#lua-comment-eats-code) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | <span class="eng" title="only under luatex">luatex</span> | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | Lua comment that hides the lines after it | 0.2.11 | — |
| C066 | [`malformed-bibliography-entry`](#malformed-bibliography-entry) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | entry breaks the database's grammar | 0.2.6 | — |
| C073 | [`malformed-doi`](#malformed-doi) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | DOI that is no DOI, or not bare | 0.2.8 | — |
| C074 | [`malformed-url`](#malformed-url) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | URL that does not link where it reads | 0.2.8 | — |
| C041 | [`math-mode-mismatch`](#math-mode-mismatch) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | — | math delimiter in the wrong mode | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 49">chktex 49</a> |
| S009 | [`math-operator-name`](#math-operator-name) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | operator name in math italic | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 35">chktex 35</a> |
| S034 | [`math-punctuation`](#math-punctuation) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | punctuation on the wrong side of a formula | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 40">chktex 40</a> |
| C030 | [`math-script-braces`](#math-script-braces) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | script needs braces | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 3, 25">chktex 3, 25</a> |
| S035 | [`math-shift-dollars`](#math-shift-dollars) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | $$ instead of \[ | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 45, 46">chktex 45, 46</a> |
| C008 | [`math-still-open`](#math-still-open) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | math mode left open | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 16">chktex 16</a> |
| C055 | [`metadata-after-class`](#metadata-after-class) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | DocumentMetadata after documentclass | 0.2.5 | — |
| S036 | [`microtype-available`](#microtype-available) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | microtype not loaded | 0.1.0 | — |
| X006 | [`misleading-link`](#misleading-link) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | link that names another host than it opens | 0.2.11 | — |
| C088 | [`missing-anchor`](#missing-anchor) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | link to a place the PDF does not have | 0.2.11 | — |
| C065 | [`missing-bibliography`](#missing-bibliography) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | citations without a bibliography | 0.2.5 | — |
| C086 | [`missing-bibliography-style`](#missing-bibliography-style) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | bibliography without a style | 0.2.5 | — |
| C084 | [`missing-character`](#missing-character) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | character the font does not have | 0.2.11 | — |
| C085 | [`missing-database`](#missing-database) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | bibliography database not found | 0.2.5 | — |
| C031 | [`missing-dependency`](#missing-dependency) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | package missing from the dependency file | 0.1.0 | — |
| C047 | [`missing-end`](#missing-end) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | document has no end | 0.2.0 | — |
| C009 | [`missing-graphic`](#missing-graphic) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | image missing for this output | 0.1.0 | — |
| S010 | [`missing-italic-correction`](#missing-italic-correction) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | missing italic correction | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 6">chktex 6</a> |
| S011 | [`missing-nonbreaking-space`](#missing-nonbreaking-space) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | missing tie before a reference | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 2">chktex 2</a> |
| C063 | [`misspelled-magic-comment`](#misspelled-magic-comment) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | misspelled magic comment | 0.2.5 | — |
| S074 | [`moved-link`](#moved-link) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | link that redirects permanently | 0.2.8 | — |
| C010 | [`new-redefines`](#new-redefines) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | declaration redefines a command | 0.2.0 | — |
| C011 | [`not-defined`](#not-defined) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | renewing an undefined command | 0.1.0 | — |
| S037 | [`numbers-not-aligned`](#numbers-not-aligned) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | numbers not aligned | 0.2.0 | — |
| S078 | [`old-font-command`](#old-font-command) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | font command of LaTeX 2.09 | 0.2.11 | — |
| C082 | [`open-at-end`](#open-at-end) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | group or conditional still open at the end | 0.2.11 | — |
| C012 | [`option-clash`](#option-clash) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | package loaded with clashing options | 0.1.0 | — |
| S038 | [`ot1-font-encoding`](#ot1-font-encoding) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | <span class="eng" title="only under pdftex">pdftex</span> | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | accents built with \accent in OT1 | 0.1.0 | — |
| S063 | [`overfull-box`](#overfull-box) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | hbox too wide for its width | 0.2.5 | — |
| S062 | [`overfull-line`](#overfull-line) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | line wider than the text block | 0.2.5 | — |
| P001 | [`package-after-preamble`](#package-after-preamble) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | package loaded after the preamble | 0.1.0 | — |
| C064 | [`package-call-error`](#package-call-error) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | a package command fails on some call | 0.2.5 | — |
| C061 | [`package-load-order`](#package-load-order) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | package overrides an earlier one | 0.2.5 | — |
| S058 | [`package-successor`](#package-successor) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | package has a successor | 0.2.1 | — |
| S012 | [`parenthesis-spacing`](#parenthesis-spacing) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | parenthesis takes the wrong space | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 36, 37">chktex 36, 37</a> |
| X005 | [`pdf-action`](#pdf-action) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | PDF acts on the reader's machine | 0.2.11 | — |
| C076 | [`pdf-string-drops`](#pdf-string-drops) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | bookmark loses part of a heading | 0.2.10 | — |
| C058 | [`pdfua-without-title`](#pdfua-without-title) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | PDF/UA without a title | 0.2.5 | — |
| P003 | [`preamble-cost`](#preamble-cost) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | slow preamble | 0.1.0 | — |
| A004 | [`preamble-unknown`](#preamble-unknown) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-precision">precision</span> | — | — | file read without the document it belongs to | 0.2.11 | — |
| S039 | [`prefer-cleveref`](#prefer-cleveref) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | hand-written name before a reference | 0.2.0 | — |
| S040 | [`primitive-tex-command`](#primitive-tex-command) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | plain TeX primitive in LaTeX | 0.1.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 41">chktex 41</a> |
| C091 | [`printed-no-value`](#printed-no-value) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | the page shows -NoValue- | 0.2.11 | — |
| S013 | [`quote-direction`](#quote-direction) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | quotation mark points the wrong way | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 32, 33, 34">chktex 32, 33, 34</a> |
| S041 | [`quote-ligature`](#quote-ligature) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | quotes run together | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 23">chktex 23</a> |
| S042 | [`quote-punctuation`](#quote-punctuation) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | punctuation inside the quote | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 38">chktex 38</a> |
| C013 | [`raised-error`](#raised-error) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | TeX error in the document | 0.1.0 | — |
| P004 | [`recursive-macro`](#recursive-macro) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | — | recursive macro | 0.1.0 | — |
| S066 | [`redundant-package-load`](#redundant-package-load) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | package loaded already | 0.2.5 | — |
| S072 | [`redundant-url`](#redundant-url) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | `url` and `doi` printed for one target | 0.2.8 | — |
| C054 | [`reference-name-mismatch`](#reference-name-mismatch) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | name does not match the label | 0.2.4 | — |
| P008 | [`repeated-test`](#repeated-test) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | — | switch tested again inside its own arm | 0.2.11 | — |
| X004 | [`runnable-write`](#runnable-write) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | writes code or outside the project | 0.2.8 | — |
| S061 | [`sentence-capital`](#sentence-capital) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | sentence starts lowercase | 0.2.4 | — |
| S014 | [`sentence-spacing`](#sentence-spacing) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | wrong space after a period | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 12, 13">chktex 12, 13</a> |
| X002 | [`shell-escape`](#shell-escape) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-security">security</span> | — | — | document runs a program | 0.1.0 | — |
| S015 | [`space-before-command`](#space-before-command) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | line may break before a mark | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 24, 42">chktex 24, 42</a> |
| S016 | [`space-before-punctuation`](#space-before-punctuation) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | space before punctuation | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 26">chktex 26</a> |
| S070 | [`spelled-out-macro`](#spelled-out-macro) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | word typed out that a command of the document sets | 0.2.6 | — |
| S017 | [`stray-italic-correction`](#stray-italic-correction) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | stray italic correction | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 5, 28">chktex 5, 28</a> |
| S043 | [`stray-space`](#stray-space) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | space from a line end in a macro | 0.1.0 | — |
| S044 | [`table-rules`](#table-rules) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | vertical rules or hline in a table | 0.2.0 | — |
| S065 | [`tagged-math-without-mathml`](#tagged-math-without-mathml) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | formulas without MathML | 0.2.5 | — |
| C056 | [`tagging-incompatible-package`](#tagging-incompatible-package) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | package incompatible with tagging | 0.2.5 | — |
| S075 | [`tagging-testphase`](#tagging-testphase) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | deprecated testphase of tagging | 0.2.8 | — |
| C060 | [`tagging-unsupported-engine`](#tagging-unsupported-engine) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | <span class="eng" title="only under xetex, tex">xetex, tex</span> | — | engine does not support tagging | 0.2.5 | — |
| C059 | [`tagging-without-language`](#tagging-without-language) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> | tagging without a language | 0.2.5 | — |
| C079 | [`texlive-compat`](#texlive-compat) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | not in every TeX Live release supported | 0.2.11 | — |
| C081 | [`texlive-name-clash`](#texlive-name-clash) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | a name other TeX Live packages define too | 0.2.11 | — |
| C093 | [`text-after-end`](#text-after-end) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | — | text after the document's end | 0.2.11 | — |
| P007 | [`transparent-image`](#transparent-image) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> | — | large PNG with an alpha channel | 0.2.11 | — |
| C032 | [`unbalanced-brackets`](#unbalanced-brackets) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | unbalanced brackets | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 17">chktex 17</a> |
| C033 | [`unbalanced-color-stack`](#unbalanced-color-stack) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> | — | unbalanced color stack | 0.2.0 | — |
| C034 | [`unbalanced-pdf-content`](#unbalanced-pdf-content) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | <span class="eng" title="only under pdftex, luatex, xetex">pdftex, luatex, xetex</span> | — | unclosed PDF literal | 0.1.0 | — |
| S055 | [`uncited-bibliography-entry`](#uncited-bibliography-entry) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | database entry never cited | 0.2.0 | — |
| C053 | [`undefined-bibliography-string`](#undefined-bibliography-string) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | undefined @string constant | 0.2.0 | — |
| C035 | [`undefined-citation`](#undefined-citation) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | citation key not in the bibliography | 0.1.0 | — |
| C014 | [`undefined-color`](#undefined-color) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | color used before it is defined | 0.2.0 | — |
| C015 | [`undefined-control-sequence`](#undefined-control-sequence) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | undefined command | 0.1.0 | — |
| C048 | [`undefined-cref-format`](#undefined-cref-format) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | cleveref has no name for this label | 0.2.0 | — |
| C016 | [`undefined-environment`](#undefined-environment) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | undefined environment | 0.1.0 | — |
| C017 | [`undefined-glossary-entry`](#undefined-glossary-entry) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | glossary entry never declared | 0.1.0 | — |
| C036 | [`undefined-optional-content`](#undefined-optional-content) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | unknown optional content group | 0.1.0 | — |
| C037 | [`undefined-reference`](#undefined-reference) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | reference to an undefined label | 0.1.0 | — |
| C080 | [`unescaped-percent`](#unescaped-percent) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | percent sign starts a comment | 0.2.11 | — |
| C018 | [`unguarded-recursion`](#unguarded-recursion) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-correctness">correctness</span> | — | — | recursion that never stops | 0.1.0 | — |
| C038 | [`uninstalled-package`](#uninstalled-package) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | package not installed | 0.2.0 | — |
| C042 | [`unintended-escape`](#unintended-escape) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | command followed by escaped punctuation | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 21">chktex 21</a> |
| S045 | [`unit-in-cells`](#unit-in-cells) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | unit repeated in every cell | 0.2.0 | — |
| C070 | [`unknown-bibliography-entry-type`](#unknown-bibliography-entry-type) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | entry type the style does not define | 0.2.6 | — |
| C049 | [`unknown-code-language`](#unknown-code-language) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | unknown listings language | 0.2.0 | — |
| C062 | [`unknown-package-name`](#unknown-package-name) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | package name misspelled | 0.2.5 | — |
| S018 | [`unknown-suppress-code`](#unknown-suppress-code) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | suppression names no rule | 0.1.0 | — |
| C077 | [`unnumbered-label`](#unnumbered-label) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | label records no number of its own | 0.2.11 | — |
| S073 | [`unprinted-link`](#unprinted-link) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | entry's `url`, `doi` or `eprint` the style never prints | 0.2.8 | — |
| A003 | [`unread-document`](#unread-document) | <span class="sev sev-error" title="default: error">◆</span> <span class="cat cat-precision">precision</span> | — | — | document not fully read | 0.2.1 | — |
| X009 | [`unread-lua`](#unread-lua) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-security">security</span> | <span class="eng" title="only under luatex">luatex</span> | — | Lua that satex cannot judge | 0.2.11 | — |
| S046 | [`unreferenced-numbered-display`](#unreferenced-numbered-display) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | numbered display never referenced | 0.2.0 | — |
| C039 | [`unresolved-file`](#unresolved-file) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | file not installed | 0.1.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 27">chktex 27</a> |
| S047 | [`unused-bibitem`](#unused-bibitem) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | bibitem never cited | 0.1.0 | — |
| S048 | [`unused-color`](#unused-color) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | — | color never used | 0.2.0 | — |
| S049 | [`unused-definition`](#unused-definition) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | macro never used | 0.1.0 | — |
| P005 | [`unused-dependency`](#unused-dependency) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | unused entry in the dependency file | 0.1.0 | — |
| S050 | [`unused-label`](#unused-label) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | label never referenced | 0.1.0 | — |
| P006 | [`unused-package`](#unused-package) | <span class="sev sev-info" title="default: info">●</span> <span class="cat cat-performance">performance</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | unused package | 0.1.0 | — |
| S019 | [`user-pattern`](#user-pattern) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | — | matches a project pattern | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 20, 44">chktex 20, 44</a> |
| C078 | [`utf8-read-as-bytes`](#utf8-read-as-bytes) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | UTF-8 text read by an 8-bit input encoding | 0.2.11 | — |
| S064 | [`wider-than-line`](#wider-than-line) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | box wider than its lines | 0.2.5 | — |
| C090 | [`write-without-open`](#write-without-open) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-correctness">correctness</span> | — | — | text written to a stream no file is open on | 0.2.11 | — |
| S020 | [`wrong-dash`](#wrong-dash) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | wrong dash length | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 8">chktex 8</a> |
| S021 | [`wrong-quote-character`](#wrong-quote-character) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | wrong character used as a quote | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 18, 19">chktex 18, 19</a> |
| S022 | [`zero-italic-correction`](#zero-italic-correction) | <span class="sev sev-warning" title="default: warning">▲</span> <span class="cat cat-style">style</span> | — | <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> | useless italic correction | 0.2.0 | <a class="from" href="Chktex-Coverage" title="follows chktex warning 4">chktex 4</a> |

SaTeX reports an error only when every compile of the document has it. Compiles can differ. For example, `\ifodd\pdfuniformdeviate2` takes one arm or the other by chance. If SaTeX is not sure, the finding is weaker and says why:

- a warning when the error is in only one arm of a test that SaTeX could not decide,
- a warning when the error holds only under an assumption, something SaTeX had to take for granted,
- an info note when the error comes after a place that SaTeX could not handle, such as a command it does not support or a limit it reached. The note names that place, so you can check it first.

[When a finding is certain](domains.md#when-a-finding-is-certain) has the details.

## What a rule reads

This explains why a rule can see more than a text search does, and when it stays silent.

Rules do not parse your source again. They read what the run produced:

- **The typeset text.** These are the characters put on the page, each with its source position, its font and whether it was set as text, math or code. So a dash that a macro produces is checked like one you typed, and a `-` in math is known to be a minus sign.
- **Lists of names**, such as labels, loaded packages, definitions in order and which files are yours.
- **The details of the run**: definitions, calls, loaded files, errors and, for each use of a command, which definition it got ([definitions and uses](how-satex-works.md#10-definitions-and-uses)).
- **The source files**, only to find the exact text that a fix replaces.

Before a finding is shown, SaTeX does the following:

- It lowers an error to a warning or note when it is not certain. Its fix then becomes unsafe.
- It offers edits only if all of them are in files that SaTeX may change.
- It keeps one finding per rule and source position, even if SaTeX ran that line several times, for example in a loop.
- It hides a `raised-error` (TeX's own error message) where another rule explains the same problem.
- It drops findings in files that the compilation writes itself, and findings after a fatal error, where TeX itself would stop.
- It applies your [suppression comments](#suppressing-findings).

Some findings say that something is missing from the whole document, such as an unused label. These are only certain if SaTeX read everything. If SaTeX stopped early at one of its [limits](configuration.md), or did not read a file, package or class, such a finding becomes a precision finding (letter `A`) without a fix, and it names what was not read.

For contributors: rules report through `Report::add` and its variants, and call `Report::absent` before findings about something missing.

## Early findings

You do not have to wait for the whole run to see the first findings.

Most rules need the whole run. A few can already report before it, from a quick look at your source files. That quick look finds which files `\input`, `\include` and `\subfile` read, which environments such as `verbatim` hold plain text, and what `\label`, `\ref`, `\cite`, `\usepackage` and `\includegraphics` name. It takes for granted that these commands have their standard meaning. `lints.early` in [`satex.yaml`](configuration.md) lists the commands and environments it knows.

The table shows which rules run early and what they need. `text` means that the rule needs only the characters of your files and of the settings files of build tools in the same folder, such as `latexmkrc`. `names` also needs to know which files are read and which environments hold plain text. `keys` also needs the labels, citations, packages and graphics. Findings of `keys` rules can still change, because a macro can create a label or load a package, which only the run sees.

| needs | rules |
| --- | --- |
| text | [`build-command-placeholders`](#build-command-placeholders), [`build-engine-options`](#build-engine-options), [`hidden-characters`](#hidden-characters), [`misspelled-magic-comment`](#misspelled-magic-comment) |
| names | [`clones`](#clones), [`comment-marker`](#comment-marker), [`user-pattern`](#user-pattern) |
| keys | [`duplicate-package`](#duplicate-package), [`missing-graphic`](#missing-graphic), [`unresolved-file`](#unresolved-file) |

An early finding is preliminary. `satex lint` prints it on stderr right away, marked `early` (not with options such as `--all`, `--filter` or `--fix`). The editor shows it before the analysis ends. When the run is done, its findings replace the early ones. An early finding that the run also makes is confirmed. One it does not make is withdrawn: `satex lint` names it on stderr, and the editor removes it. For example, `\iffalse \input{notes} \fi` never reads `notes.tex`, but the quick look follows every `\input`. A `% TODO` comment in `notes.tex` is therefore reported early and then withdrawn. `lints.early.enabled: false` turns early findings off. In the language server they arrive as `satex/settled` with `data.provisional`, and a newly opened file also gets them as diagnostics.

In a long run, the editor and the playground (SaTeX in your browser, on the project's website) also show findings for the lines read so far. A finding that depends on the rest of the document, such as a name that is never used, waits for the end. Performance findings wait until the last run of the compilation. The previous findings stay, marked as preliminary, on the lines not read yet. On the command line, only the early rules report before the end unless you set `stream.command_line: true`. `stream.enabled: false` turns this off everywhere.

After an edit, the editor and the playground run again only the rules that looked at something the edit changed. The other findings stay. With `-vv` (very verbose output), for example `satex lint --watch -vv`, SaTeX also lists the rules that ran again and what had changed for each.

## Errors caused in package code

Some of the hardest LaTeX errors point into a package that you did not write. SaTeX points you back to your own line.

TeX can raise an error inside a package although your own command caused it. `satex lint` then reports it at your command, as `caused-library-error`. The message also names the line in the package, for example `error in expl3-code.tex:24703: Argument has an extra }, caused here`. The place is the last line of your own files that TeX was working on when the error occurred. Your own files are the main file, the files it reads and other files in its folder. Repeated errors at one line are one finding with a count. `query diagnostics` gives this place as `origin`.

SaTeX sometimes has to approximate, for example when a value is unknown. An error that comes up then may not happen in real TeX, so it is only a precision finding. The text output does not list such findings. One line says how many there are, and `--filter category=precision` shows them. Editors do not show them, because they are about SaTeX and not about your document. An error after such a finding may be its consequence, so it is a warning that names the earlier one.

If your document never closes an argument, TeX runs to the end of the file looking for it. This is reported as `raised-error` at the command, for example `File ended while scanning use of \pgfkeys@@set: the argument of \pgfkeys opened here never closes, the file ends inside it`.

## Suppressing findings

When a finding is wrong for your document, or you do something on purpose, a comment hides it.

A comment in your document hides findings. Without rule names it hides all rules, with names or numbers (separated by commas or spaces) only those:

* `% satex-disable-next-line CODE,…` hides findings on the next line.
* `% satex-disable-line CODE,…` at the end of a line hides them on that line.
* `% satex-disable CODE,…` … `% satex-enable CODE,…` hides them in a region.
* `% satex-disable-file CODE,…` hides them in the whole file.

`lint_off` in `satex.yaml` turns a rule off everywhere. Suppressed findings are not listed and `--fix` does not fix them (a switched-off [security finding](#documents-from-other-people) is still mentioned at the top of the output). A comment affects only findings in its own file, and only comments in your own files count. Text inside `verbatim` or `\verb` is not a comment. A name that is not a rule is reported as `unknown-suppress-code`.

`satex lint --style` lists the style rules (letter `S`) that your own files break often, at least `lints.style-prompt.min_findings` times (10 by default). You may be doing this on purpose and want such a rule off. An editor asks you about them ([style prompt](lsp.md), `lints.style-prompt` in `satex.yaml`).

## Documents from other people

Read this before you compile a document that someone else wrote, because compiling it can run programs on your machine.

A LaTeX document can run programs, read your files and write outside its folder. A file next to it can run code as soon as you compile, for example a `latexmkrc`, the configuration file of the build tool latexmk. The security rules (letter `X`) report this, and they are all on by default. `satex lint` itself runs none of what it reports. If a document wants to run a program, reads or writes outside its project or brings a file with code for the compilation, the text output starts with a line such as `this document asks to run 2 programs and reads 1 file outside the project`.

| Rule | What it reports |
|---|---|
| `shell-escape` | The document asks to start a program: with `\write18`, with a file name that begins with `\|` (as in `\input{\|ls}`), or from Lua code. It is an error if your compile settings refuse the program, a warning if they let any program run, and a note if TeX Live lets every document run this one. |
| `foreign-read` | A file outside the project and the TeX installation. The message says when its text is on the page, as anyone who gets the PDF then has it. |
| `runnable-write` | A file is written, moved or removed where that can do harm: outside the project folder, over one of your source files, as a hidden file, or under a name that a tool runs as code, such as `latexmkrc` or `Makefile`. |
| `build-runs-code` | A settings file of a build tool that runs code: a `latexmkrc` that does more than set values, a configuration of the tool arara that brings its own rules, or a `Tectonic.toml` (for the engine Tectonic) that allows every program. |
| `unread-lua` | Lua code that SaTeX does not run: a function that LuaTeX would call later, while typesetting (a callback). Also a call of Lua's `socket` library, which talks to other computers. |
| `pdf-action` | A PDF object that starts a program, runs JavaScript, sends form fields or opens a local path. |
| `misleading-link` | A link whose text is the address of another host. |
| `hidden-characters` | Invisible characters that make an editor show a line in another order than TeX reads it, or make two different names look the same. |

Do not turn on `-shell-escape` for a document you did not read, because it allows every program. The rule `build-shell-escape-missing` names only the programs your document needs.

These rules see what TeX does. They do not see what an external program does once it runs.

A document cannot silently hide a security finding from you. It can try with a [comment](#suppressing-findings), or with `lint_off` or `project.frozen` (files for which only errors that stop the compile are reported) in its own `satex.yaml`. The finding is then not listed, but the lines at the top of the output still say that it exists: `2 security findings are switched off by the document itself`. JSON keeps it with `suppressed` set to `document` or `project`, and SARIF keeps it as a suppressed result. It does not count for the [exit status](#exit-status). What you switch off in your own config, with `--config` or with `--set` is gone without a note.

The project's `satex.yaml` can also keep parts of the document away from SaTeX: with `load` (which files SaTeX reads), `stubs` (descriptions that replace macros) or a low value in `limits` (when SaTeX stops early). If it did, the lines at the top say so: ``the project sets `load.inputs`, so satex left a part of the document out``. In JSON and SARIF this is an `unread-document` note with `suppressed` set to `settings`.

You can trust a folder, to say that its files may run what they ask for. In a trusted folder, `satex compile` runs the files there that tell it how to compile, and its comments and `satex.yaml` can switch security findings off without a word at the top. You trust one folder with `satex compile --trust` or by compiling it in `satex gui` (the playground on your own machine), and every folder with `compile.trust` in your own config.

A `Makefile`, a `build.lua` (the script of the build tool l3build) or a style file of the index program xindy gets no finding, because nothing runs it unless you ask. `satex compile` leaves out such files, and those that `build-runs-code` reports, unless you trust the folder or name the tool. It says which files it left out.

## Exit status

The exit status tells a script or a CI job whether your document passed.

`satex lint` prints its findings and then exits with 1 if they reach the level set by `--fail-on LEVEL` (or `lints.fail-on`), and with 0 otherwise. This is the same for every `--format`.

| level | exits with 1 on |
|---|---|
| `error` (default) | an error. Warnings and an incomplete run still give 0. |
| `warning` | an error or a warning |
| `incomplete` | an error, or a run that did not check everything: TeX stopped for good, a file or package was not read, a limit cut the run short, or SaTeX gave up on a construct. Parts left out by `\includeonly` do not count. |
| `never` | nothing |

A run that did not check everything cannot show that a document is clean, so use `incomplete` if that matters. Suppressed findings never count. When you check documents from other people, also read the first lines of the output or the `suppressed` field. `--watch` does not use these levels: it exits with 1 only if it could not read the document.

## Assertions

You can have SaTeX check your own expectations about a document, such as a page limit.

A comment can state something that should be true, and SaTeX checks it. TeX ignores the comment. SaTeX reads it at that point of the document. Where the document can take more than one arm of a test to get there, SaTeX checks all of them.

```latex
%\satex@assert{\thepage < 5}
%\satex@assume{\value{section} <= 3 and \ifdefined\mymacro}
%\satex@configure{limits.site_forks=8, opaque_conditionals=[ifdraft]}
```

* `\satex@assert{⟨condition⟩}`: Checks a condition on every path that reaches it.
* `\satex@assume{⟨condition⟩}`: Drops the paths where a condition fails.
* `\satex@configure{⟨key⟩=⟨value⟩, …}`: Changes settings of `satex.yaml` until the group ends.
* `\satex@scratch{begin ⟨file⟩:⟨from⟩-⟨to⟩} or {end}`: Marks the lines a scratch document merges back. The run reads past it.

* `⟨condition⟩` is ⟨test⟩s joined by `or` and `and`, `and` binding tighter, each maybe after `not`.
* `⟨test⟩` is ⟨operand⟩ ⟨relation⟩ ⟨operand⟩, or a TeX conditional such as `\ifdefined\x`.
* `⟨operand⟩` is a TeX number (`\value{page}`, `\c@page`, `\numexpr…`), a dimension when one side has a unit (`\wd0 < 3cm`), `\the⟨counter⟩` the counter's value (`\thepage`).
* `⟨relation⟩` is one of `<` `=` `>` `<=` `>=` `!=` `==`.
* `⟨key⟩` is a setting of `satex.yaml`, dotted or written with `/`.
* `⟨value⟩` is what the setting takes, as in `satex.yaml`.

The result of an assertion is one of three findings:

* [`assertion-proved`](#assertion-proved) when the condition is true wherever the run reads it. This rule is off by default. To see it, remove `assertion-proved` from `lint_off`.
* [`assertion-refuted`](#assertion-refuted), an error, when it is false on a way through the document where SaTeX approximated nothing. The message gives the values.
* [`assertion-unknown`](#assertion-unknown) otherwise, with the reason: a value is unknown, SaTeX had to approximate, or the run never reaches the comment.

`\satex@assume` tells SaTeX that the condition holds. Where SaTeX knows that it is false, it stops following that path. Where it does not know, and the condition is a comparison or several joined with `and`, it limits the compared counters and lengths to the values that fit, as inside an `\ifnum`. Other conditions change nothing. If your assumption is wrong, the findings can be wrong. Each use is listed as [`assumption-made`](#assumption-made).

`\satex@configure` changes settings until the current TeX group ends, such as at the next `}` or `\end{…}`. Write keys with dots or with `/`. Settings that are read only at the start of the run stay as they were. A comment can lower a limit but raise it only if you trust the folder (`satex compile --trust`).

`\thepage < 5` compares the page number, also when `\pagenumbering` prints it as roman numerals. Only comments in your own files are read. Comments in packages and in text that a conditional skips are not. A comment that cannot be read is reported as [`invalid-directive`](#invalid-directive).

## Quick-fixes

SaTeX can repair many findings for you, and it says how risky each repair is.

Many findings suggest a fix. Where the change is mechanical, SaTeX can make it, for example remove a `\usepackage` line, one name from `\usepackage{a,b,c}` or a `\label{…}`, or turn `\newcommand` into `\renewcommand`. The output marks these `fix:` or `unsafe fix:`.

* A **safe** fix does not change the words on the page or how they are separated. Only a doubled space may get narrower. Examples are removing a second `\usepackage`, a definition that is replaced before it is used, or changing `\renewcommand` of an undefined command.
* An **unsafe** fix may change the page or what the document means, so check it. Examples are removing a package that may have side effects, removing an unused label or a space before a comma, or turning `\newcommand` into `\renewcommand`.

A safe fix of an error, such as [`missing-end`](#missing-end), writes what TeX itself would insert to go on, or lets a document that stops before its first page compile to the end. A fix for a finding that only some runs have is always unsafe.

`--fix` applies the safe fixes, `--unsafe-fixes` adds the unsafe ones and `--diff` prints the changes instead of writing them. Only your project's files are changed, and none if one of them is read-only. SaTeX applies fixes in rounds, at most eight. In each round it applies fixes that do not overlap and then analyzes the document again. It keeps a round only if every fix removed its finding, there are no more errors than before, nothing new appeared in place of a fixed finding, and a document that reached its end still does. With safe fixes only, the words on the page must also stay the same. Otherwise SaTeX undoes the round and leaves out the fix that caused it, or applies fewer fixes at once, the most severe first, and lists what it did not apply. One error can hide another. At a `\sum` in text, TeX reports an error and switches to math mode to go on, so a `\frac` after it raises no error. It does once the `\sum` is fixed. A fix that uncovers such errors is kept only if later rounds fix them.

The editor and the listing offer fixes without trying them first. A finding that follows from another error offers none. SaTeX also does not suggest loading a package whose command would fail there, or one that defines a command your document defines itself (`\unit` for siunitx).

Some errors that stop LaTeX also get fixes:

- A misspelled package name is corrected (`graphix` to `graphicx`). A name that is not close to any installed package is removed.
- A command that only a package defines (`\toprule`, `\SI`, `\mathbb`) loads that package, and a TikZ arrow tip or shape loads its library.
- A second `\usepackage` with new options moves them to the first one. A load after `\begin{document}` moves into the preamble, and `\DocumentMetadata` moves above `\documentclass`.
- A `\ref` or `\cite` key with a typo is corrected. A duplicate label is renamed, and the references to it stay as they are.
- Citations without a bibliography get `\bibliography` (or biblatex's `\addbibresource`) for the `.bib` files next to the document.

<a href="https://github.com/EagleoutIce/satex-analyzer/blob/main/doc/site/showcase/img/quickfix-light.webm" title="Play the clip"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/quickfix-dark.png"><img src="https://raw.githubusercontent.com/EagleoutIce/satex-analyzer/main/doc/site/showcase/img/quickfix-light.png" alt="Fix an error: the hover card's fix closes an unclosed \textbf and the PDF builds" width="640"></picture></a>

Some findings have more than one possible fix, for example closing an open argument at the end of its line or of its paragraph. `--fix` applies the first. An editor offers the others as separate actions, never as part of "fix all". "Fix all" applies what one round of `--fix` would, and its title gives the count.

`--format json` gives each fix as `applicability` and `edits` (`path`, `start` and `end` counted from 1, `replacement`). `--format sarif` (a JSON format that code review tools read) gives them as `fixes`. `--format lsp` (the messages of the [language server](lsp.md)) gives diagnostics with `quickfix` code actions, the entries of an editor's quick-fix menu. All formats list findings in source order and count columns in characters from 1, also for pdfTeX, which counts bytes. Only the `lsp` format counts columns from 0 in UTF-16 units, as that protocol requires. In these units a few characters, such as emoji, count twice. Files in the document's folder are named relative to it (`sub/part.tex`).

## Watch mode

Keep the linter running while you write, so the findings follow your edits.

`satex lint --watch` lints and then waits until a file it read changes (the document, its inputs, bibliography, local packages or `satex.yaml`), and lints again until Ctrl+C. An edit late in a long document only runs again what comes after it. An edit during a round stops that round and starts the next.

In a terminal, text output replaces the last findings and lists what is new and what is gone, with a status line that names the number of watched files and the round. Other formats write one complete document per round: JSON, SARIF and LSP on one line each, the others ended by a line that holds only the control character form feed (U+000C), so that a program reading the output knows where a document ends. `--output FORMAT=FILE` writes more formats to files, also without `--watch`. Each file is replaced at once and only when its content changed, as in `satex lint --watch --output sarif=lint.sarif --output json=lint.json`. `watch.poll_ms` (100) sets how often, in milliseconds, the files are checked for changes. `watch.settle_ms` (120) sets how long they must stay unchanged before a round starts.

## Adding a rule

This section is for people who want SaTeX to report a mistake that no rule covers yet. A rule lives in the module for its topic under `crates/rules/src/linter/`.

1. Add a `Rule` to that module's `RULES`. A new module also goes into `RULES` in `crates/rules/src/linter/mod.rs`.
2. Add its code to the list in `crates/tex/src/code.rs`, in kebab case. If the rule needs less than the whole run, say so there with `needs`, and it also runs early.
3. Fill in the fields. `code` names that entry, `since` the release, `category` and `severity` place it, and `summary` is one line. `explanation` is what `--explain` and the site print: first the idea, then what the rule checks, then how to fix it. `references` names the sources it follows, such as a [ChkTeX](https://www.nongnu.org/chktex/) warning or a [tex.web](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web) section, and fills the [ChkTeX table](../chktex-coverage.md). `fixes` lists the kinds of fix the rule can produce. `engines` names the engines it applies to, empty for all.
4. Append a line with the next number of the category to `crates/reports/src/data/lint-numbers.txt`. Never remove or reorder lines, so that no number is used twice.
5. Write `run`. Use the typeset text for prose rules and the name lists and run details for definitions and uses. Report with `add`, or with `add_fix` and an `Edits` helper if the repair is mechanical. A debug build fails on a fix kind that `fixes` does not list.
6. Add a test, and a case in which the rule must stay silent. `satex-doc` generates the rule table, the explanation and the [ChkTeX](https://www.nongnu.org/chktex/) table from the rules, so no page lists a rule by hand.

Look for a helper before you write your own search. `crates/reports/src/linter/shared.rs` has helpers for the run's details, `text.rs` the typeset text and `Rewrite`, and `fix.rs` the edit builders such as `delete_load`, `replace_key` and `rename_command`.

## Explanations

Each rule is explained here: what it reports, why that matters and how to fix it. The rules are grouped by category. On the site each group shows its first rules, and a button shows the rest.

<div class="fold" id="category-style">
<h3 class="fold-head"><b>style</b> (81 rules)</h3>

### abbreviation-space

<p class="badges"><code class="num" title="rule number">S077</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**abbreviation of two words without a space**

German writes `z. B.`, `d. h.` and `u. a.` with a space between the words (DIN 5008), and typesetters take a thin one, which does not break: `z.\,B.`. `z.B.` sets none.

The rule reads letters the run set, in the languages of `lints.abbreviation-space.languages`. It asks for a lowercase first letter, so initials (`J.S. Bach`) are left alone.

Fix by writing `\,` after the first period.

### accent-on-dotted-letter

<p class="badges"><code class="num" title="rule number">S001</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 7">chktex 7</a> <span class="since" title="first release">since 0.2.0</span></p>

**accent on a dotted i or j**

An accent is placed over the whole character, so an `i` keeps its dot under it ([The TeXbook, chapter 9](https://ctan.org/pkg/texbook)). `\i` and `\j` are the dotless letters, and math has `\imath` and `\jmath` ([fntguide § 5](https://ctan.org/pkg/fntguide)).

The rule reads the character the `\accent` or `\mathaccent` primitive really took, and how far the argument reaches from the source, so `\^{}i` is left alone. In OT1 `\'i` is a composite for `\'\i` and in T1 the glyph `í`, so neither is reported.

Fix by writing the dotless letter under the accent.

See [chktex 7](https://www.nongnu.org/chktex/), [The TeXbook, chapter 9](https://ctan.org/pkg/texbook), [fntguide § 5](https://ctan.org/pkg/fntguide).

### bare-reference

<p class="badges"><code class="num" title="rule number">S059</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.4</span></p>

**reference without a name**

`see \ref{sec:x}` sets `see 2`: a number, not what it numbers.

A finding needs a `\ref` to a label of a named kind (a sectioning unit, a figure, anything with a `\<counter>name` or cleveref name) with no word, `\S` or section sign before it. Equations in parentheses, items, footnotes and the next `\ref` of a list never count.

The fix writes what the document uses: its own one-argument reference command (as last defined), else `\cref` (`\Cref` opening a sentence), else `\autoref`. Without these it only asks for the name, since any word it wrote itself would change the typeset text.

See [cleveref § 2](https://ctan.org/pkg/cleveref), [hyperref § 4](https://ctan.org/pkg/hyperref).

### build-bibliography-unneeded

<p class="badges"><code class="num" title="rule number">S023</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**build runs BibTeX without a bibliography**

The latexmkrc sets `$bibtex_use`, `$bibtex` or `$biber`, but the document names no bibliography database (`\bibliography`, `\addbibresource`), so the setting never takes effect (latexmk(1), `$bibtex_use`).

Fix by removing the setting.

See [latexmk § $bibtex_use](https://ctan.org/pkg/latexmk).

### build-engine-options

<p class="badges"><code class="num" title="rule number">S024</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**engine command lacks file:line or SyncTeX**

`-file-line-error` makes the engine report `file:line: message` instead of `! message`, which editors and satex's log reading can jump to. `-synctex=1` writes the data that links the PDF back to the source.

Fix by adding them to the command, e.g. `$pdflatex = 'pdflatex -file-line-error -synctex=1 %O %S';`.

See [pdftex § -file-line-error](https://ctan.org/pkg/pdftex), [luatex § -synctex](https://ctan.org/pkg/luatex).

### build-unused-custom-dependency

<p class="badges"><code class="num" title="rule number">S025</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**unused latexmk dependency**

`add_cus_dep(from, to, …)` makes latexmk run a program when a file with the `from` extension is newer than the `to` file it produces (latexmk(1), "CUSTOM DEPENDENCIES"). The document writes no glossary or index, and no file with the `from` extension is in the project, so the rule never runs.

Fix by removing the rule, or keep it if another document of the project needs it.

See [latexmk § CUSTOM DEPENDENCIES](https://ctan.org/pkg/latexmk).

### clones

<p class="badges"><code class="num" title="rule number">S053</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**repeated block of source**

Two figures that differ only in the width, the file, the caption and the label are one macro used twice. Copies drift apart when one is edited and the other is not.

The rule reads the document's own files token by token, as TeX reads them, with comments and spaces dropped. A run of letters and other characters is a value. Blocks that match up to their values are clones, and so are blocks that match after a few inserted or deleted tokens (`lints.clones.similarity`). The finding stands at the first block and names the other places. Its message lists each hole, the places where the blocks differ, with the values there.

A clone shares at least `min_tokens` tokens, and its values take at most `max_value_share` of it, so paragraphs and lists of items are no clones. Library code is never read. Two of the document's macros with the same body are reported too.

A clone is reported only when a macro saves text: the shared characters each further place drops must exceed `parameter_cost` (12) per argument at every call by `min_saved` (20). Two places of a short line with three values are no clone. Fifty characters with one short value are. A clone needing more than `max_parameters` (TeX allows 9) is not reported at all.

Fix by defining one macro with a parameter per hole and using it at every place. It is unsafe: the macro's name is a guess.

### command-terminated-space

<p class="badges"><code class="num" title="rule number">S002</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 1">chktex 1</a> <span class="since" title="first release">since 0.2.0</span></p>

**space eaten after a command**

TeX reads a control word and then discards the spaces after it ([The TeXbook, chapter 3](https://ctan.org/pkg/texbook)), so `\TeX ok` sets `TEXok`.

A space the source has after a control word and the run never turned into glue is one TeX swallowed. The rule reports it only where the command put a character on the page and the next word starts against it, so `\rm text` and `\noindent text` stay silent. So do a letter command (`\O rsta` for Ørsta) and an opening quotation mark (`\glqq Wort`), which belong against the letters after them.

An active character keeps the space after it, unless what it runs reads the space as the gap before an argument. ngerman's shorthand `"` does, so `"Haus" und` sets `Hausünd`. The rule reports such a space too.

Fix by writing `\TeX{} ok`, or `\TeX\ ok` where a space belongs. Where the joined word is meant (`\TeX book` for TeXbook), write `\TeX{}book`: no space is swallowed there, so the rule stays silent and the intent shows.

See [chktex 1](https://www.nongnu.org/chktex/), [The TeXbook, chapter 3](https://ctan.org/pkg/texbook).

### comment-eats-space

<p class="badges"><code class="num" title="rule number">S080</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**line end lost to a comment**

A line end is a space, but a `%` drops the rest of its line, the end included ([The TeXbook, chapter 8](https://ctan.org/pkg/texbook)). With `sentence.% a note` the next line begins right against the period.

The rule reports it where the run set two pieces of prose against each other across the comment: a word and a word when the comment holds text, a mark (`.`, `,`, `;`, `!`, `?`) and a word also when it is empty. An empty `%` between letters joins one word on purpose and is left alone.

Fix by putting a space before the `%`.

See [The TeXbook, chapter 8](https://ctan.org/pkg/texbook).

### comment-marker

<p class="badges"><code class="num" title="rule number">S026</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 22">chktex 22</a> <span class="since" title="first release">since 0.2.0</span></p>

**TODO marker in a comment**

chktex's warning 22 prints every comment it finds, which is noise in a document of any size.

This rule reports only the comments carrying a marker that says the note is unfinished work. The defaults are `TODO`, `FIXME`, `XXX` and `HACK`, matched as whole words and case-sensitively, and `lints.comment-marker` in `satex.yaml` sets its own list. A `%` inside a body the run read verbatim is a character, not a comment.

Fix by doing what the note asks and deleting it.

See [chktex 22](https://www.nongnu.org/chktex/).

### computer-modern-in-t1

<p class="badges"><code class="num" title="rule number">S027</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="eng" title="only under pdftex">pdftex</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**T1 text relies on cm-super**

Computer Modern in T1 is the EC family, which TeX Live ships as scalable Type 1 fonts only through cm-super. Without it the PDF gets bitmap fonts that look blurred on screen. [Latin Modern](https://ctan.org/pkg/lm) is the same design with T1 glyphs of its own.

The rule reads the encoding and the family of every character the document set, so it fires on the characters really set in T1 `cmr`.

Fix by loading `\usepackage{lmodern}`, or by making sure cm-super is installed.

See [lmodern § Latin Modern](https://ctan.org/pkg/lm), [fntguide § 5](https://ctan.org/pkg/fntguide).

### csquotes-available

<p class="badges"><code class="num" title="rule number">S028</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 18">chktex 18</a> <span class="since" title="first release">since 0.2.0</span></p>

**hand-set quotes, csquotes not loaded**

`\enquote{…}` sets the marks the current language wants, nests an inner quotation inside an outer one, and keeps one spelling for the whole document ([csquotes](https://ctan.org/pkg/csquotes) [§ 3.1](https://ctan.org/pkg/csquotes)).

The rule fires where the run set quotation marks itself and csquotes is not loaded. Apostrophes inside a word and primes in math do not count.

Fix by loading `\usepackage{csquotes}` and writing `\enquote{…}`.

See [chktex 18](https://www.nongnu.org/chktex/), [csquotes § 3.1](https://ctan.org/pkg/csquotes).

### dead-definition

<p class="badges"><code class="num" title="rule number">S029</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**definition replaced before use**

The name is defined, and defined again, with no use in between: the first replacement text never reaches the typesetter. Both definitions are made on every path, so this is not a conditional fallback. The first is no `\providecommand`, which yields to a later definition on purpose, and no empty declaration (`\newcommand\x{}` before a `\def\x`, `\tl_new:N`), and both are statements the file reads in order: a definition inside a macro body runs whenever the macro is called, so a default that a key handler or a later call overrides is left alone.

Fix by deleting the first definition, or by checking which one was meant.

### dimension-times

<p class="badges"><code class="num" title="rule number">S003</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 29">chktex 29</a> <span class="since" title="first release">since 0.2.0</span></p>

**x instead of a times sign**

`640x480` sets the letter x between the numbers, and `2x larger` behind one. The sign for a product is `\times`, a binary operator with the spacing of one ([The TeXbook, chapter 16](https://ctan.org/pkg/texbook)).

The rule reads the characters the run set, so it finds a dimension a macro assembled as well as one typed out. It names `\times` where the letter was already in math mode and `$\times$` where it was in text.

Fix by writing the operator.

See [chktex 29](https://www.nongnu.org/chktex/), [The TeXbook, chapter 16](https://ctan.org/pkg/texbook).

### doi-in-url-field

<p class="badges"><code class="num" title="rule number">S071</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.8</span></p>

**resolver link in `url` where `doi` belongs**

An entry whose `url` is a DOI's resolver link (`https://doi.org/10.1000/xyz`) and that has no `doi` prints a URL where the style prints DOIs its own way. Reported only where the style prints `doi` for the entry's type.

The quick fix moves the DOI to a `doi` field. It changes what is printed.

See [biblatex §2.2.2](https://ctan.org/pkg/biblatex).

### double-space

<p class="badges"><code class="num" title="rule number">S004</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 30, 39">chktex 30, 39</a> <span class="since" title="first release">since 0.2.0</span></p>

**double space**

TeX reads a run of spaces as one space token ([The TeXbook, chapter 8](https://ctan.org/pkg/texbook)), so two spaces in the source set one on the page. satex reports only the spaces that really reached it.

Two do when a tie stands beside an ordinary space, as in `Dr.~ Smith`, and when the run appended two glues in a row, as in `a {} b`. That second case is chktex's warning 30, off by default, so it comes as a note.

Fix by deleting the ordinary space.

See [chktex 39](https://www.nongnu.org/chktex/), [chktex 30](https://www.nongnu.org/chktex/), [The TeXbook, chapter 8](https://ctan.org/pkg/texbook).

### doubled-punctuation

<p class="badges"><code class="num" title="rule number">S060</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.4</span></p>

**doubled punctuation**

`etc..` sets two periods where one does both jobs. `,,`, `;;`, `?.`, `!.`, `,.`, `;.` and `:.` are the same slip. A period that a command sets also counts. Three periods (`ellipsis-dots`) and `e.g.,` are fine.

Fix by deleting the extra mark.

### duplicate-color-value

<p class="badges"><code class="num" title="rule number">S030</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**two names for one color**

Two `\definecolor`-family calls, the later one the document's own, store the same model and components under different names. Not wrong, but one name likely means to be the other.

Silent unless the run could read both colors back exactly, and for a `\colorlet` given exactly another color's name: an alias, such as a role named after the color it takes.

See [xcolor § 2.5](https://ctan.org/pkg/xcolor).

### duplicate-package

<p class="badges"><code class="num" title="rule number">S031</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.1.0</span></p>

**package loaded twice**

The second request is ignored by LaTeX. It costs nothing at run time but it hides which load carries the options. A request with options the first did not have is an option clash instead (`option-clash`).

Fix by deleting the later `\usepackage`.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### ellipsis-dots

<p class="badges"><code class="num" title="rule number">S005</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 11">chktex 11</a> <span class="since" title="first release">since 0.2.0</span></p>

**three periods, not an ellipsis**

Three `.` characters are set with the spacing of three periods, which is tighter than an ellipsis ([The TeXbook, chapter 18](https://ctan.org/pkg/texbook)). `\ldots` sets them on the baseline and `\cdots` at the height of a binary operator.

The rule reads the periods that reached the page, so an ellipsis a command produced is already excluded. In math it names `\cdots` between the operators chktex lists.

Fix by writing the command.

See [chktex 11](https://www.nongnu.org/chktex/), [The TeXbook, chapter 18](https://ctan.org/pkg/texbook).

### et-al

<p class="badges"><code class="num" title="rule number">S054</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**et al. spelled by hand**

`et al.` shortens *et alii*. `et` is a whole word, so only `al.` takes a period. `et. al.`, `et.al.`, `et al` and the spelled-out `et alii` or `et alia` read as slips. The fix writes `et al.` and keeps a tie the source had.

A number in brackets typed after it, as in `Smith et al. [3]`, is a citation typed by hand, so it does not follow the bibliography. Write `\cite`, or `\textcite` (biblatex) and `\citet` (natbib), which print the authors too.

Text in math, verbatim or a comment is never read. The space after `al.` is the business of `sentence-spacing`.

See [The LaTeX Companion § 16.3](https://ctan.org/pkg/tlc3-examples).

### expl3-scope

<p class="badges"><code class="num" title="rule number">S006</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**expl3 scope prefix mismatch**

A variable named `\l_…` is local and `\g_…` global ([interface3](https://ctan.org/pkg/l3kernel)). The run set this one the other way: a `\l_` variable by a global function (`\tl_gset:Nn`), or a `\g_` variable by a local one. Declarations (`\…_new:N`) are global for every variable and do not count.

Fix by renaming the variable or using the function of the other scope.

See [interface3 § Naming functions and variables](https://ctan.org/pkg/l3kernel).

### expl3-type

<p class="badges"><code class="num" title="rule number">S007</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**expl3 type suffix mismatch**

A variable's name ends in its type (`_tl`, `_seq`, `_int`, … in [interface3](https://ctan.org/pkg/l3kernel)). The run made or set this one with another module's function, as `\seq_set_split:Nnn` on a `_tl` variable. A string and a comma list are token lists, so token list functions on them are fine.

Fix by renaming the variable or using the functions of its type.

See [interface3 § Naming functions and variables](https://ctan.org/pkg/l3kernel).

### footnote-before-punctuation

<p class="badges"><code class="num" title="rule number">S081</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**footnote mark before a punctuation mark**

In English a footnote's mark stands after the punctuation (The Chicago Manual of Style, 17th ed., 14.26): `word.\footnote{…}`, not `word\footnote{…}.`, which leaves a gap below the raised mark.

The rule follows the commands of `conventions.ties.footnote` and your own macros around one, in the languages of `lints.footnote-before-punctuation.languages` (by `\languagename`). Others have rules of their own: French sets the mark first, German by what the note is about.

Fix by moving the punctuation in front of the command.

### group-local-definition

<p class="badges"><code class="num" title="rule number">S008</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**definition lost when its group closes**

`\def` and `\newcommand` are local. Inside `{…}`, `\begingroup…\endgroup` or an environment, the definition disappears at the closing brace. So does a switch of `\newif`: `\drafttrue` in a group is undone, and a `\ifdraft` after the group reads the old value. A switch is only reported where that happens.

Fix by moving the definition out of the group, or by prefixing it with `\global`.

See [The TeXbook, chapter 5](https://ctan.org/pkg/texbook).

### hand-set-ordinal

<p class="badges"><code class="num" title="rule number">S079</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**ordinal ending typed by hand**

`2nd`, `3rd` and `21st` have the ending typed by hand, so a number that changes keeps the old one (`22th`). `\nth{2}` of [nth](https://ctan.org/pkg/nth) adds the ending that belongs to the number, and one option decides for all of them whether it is raised (`\usepackage[super]{nth}`).

The rule reads the digits and the ending the run set in one word, in the languages of `lints.hand-set-ordinal.languages` (by `\languagename`). Numbers with a separator (`1,000th`), fractions, code and raised endings (`2\textsuperscript{nd}`) are left alone.

Fix by loading `\usepackage{nth}` and writing `\nth{2}`.

### hand-set-quantity

<p class="badges"><code class="num" title="rule number">S032</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**hand-set number and unit**

`2ms` sets the number and the unit as one word, so the line may break between them and the unit is italic in math. The [SI brochure](https://www.bipm.org/en/publications/si-brochure) (9th ed., [§ 5.4.3](https://www.bipm.org/en/publications/si-brochure)) asks for a non-breaking space and an upright unit, and [siunitx](https://ctan.org/pkg/siunitx) does both.

The rule reads what the run typeset: a digit run followed by letters or unit signs (`°C`, `µm`, `m/s²`) with no space token between them, where the unit is one of `conventions.units.symbols`, with or without a prefix, and the document set it itself. A single italic letter in a formula (`$2N$`) is a variable.

Fix by loading `\usepackage{siunitx}` and writing `\qty{⟨number⟩}{⟨unit⟩}`.

See [SI brochure § 5.4.3](https://www.bipm.org/en/publications/si-brochure), [siunitx § \qty](https://ctan.org/pkg/siunitx).

### hand-written-author

<p class="badges"><code class="num" title="rule number">S052</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**author name typed before a citation**

In `Knuth \cite{knuth84}` the name is typed by hand. natbib's `\citet` and biblatex's `\textcite` print the author from the entry and the citation after it, so the two always agree.

A finding needs a citation of one key whose entry, in a database the run read, has that author's last name right before it. `Knuth and Plass` and `Knuth et al.` count, as does a citation in brackets, `Knuth~[\cite{k}]`. It needs natbib or biblatex too: without `\textcite`, `\citet` or `\citeauthor`, there is nothing better to write.

Fix by writing `\textcite{knuth84}`, `\citet{knuth84}` or `\citeauthor{knuth84}~\cite{knuth84}`. These shorten a long author list as the style says (biblatex's `maxcitenames`, natbib's `.bst`).

`Plass et al.` before a citation whose entry starts with another name, or has fewer than three authors, gets a hint without an edit: the name or the key may be the slip.

See [biblatex § 3.9.1](https://ctan.org/pkg/biblatex), [The LaTeX Companion § 16.3](https://ctan.org/pkg/tlc3-examples).

### hand-written-reference

<p class="badges"><code class="num" title="rule number">S051</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**number typed after a reference name**

`see Section 2` stays `2` when a section is added in front of it. `\ref` prints the number the label has in this run, so it never goes stale.

A finding needs a word that names a kind of thing the document labels (a counter's name, its `\<counter>name` text such as `Figure`, a cleveref name, or an abbreviation with a period such as `Eq.`), then a number or a letter typed in the source, as in `Figure 2`, `Eq. (5)` or `Appendix A`. The words come from the run, so babel's names count too. Text in math, verbatim or a comment is never read, and neither is a number `\ref` set.

Where one label of that kind prints that very number, the fix writes `\cref` (`\Cref` after a capital word), and loads cleveref when the document does not. cleveref then prints the word itself. Otherwise the finding asks for a label.

An `\item` of a numbered list counts too, labelled or not, in enumitem's inline lists as well: `see item (b)` or `in step 2`, where one item prints `(b)` or `Step~2`. Its words are the list counter's (`enumi`, its cleveref name `item`) and the word its label format writes (`Step`). The fix puts a `\label` right after that `\item` and refers to it. A number with no word before it, `in 3.)`, is never read.

See [The LaTeX Companion § 2.4](https://ctan.org/pkg/tlc3-examples), [cleveref § 2](https://ctan.org/pkg/cleveref).

### ignored-bibliography-field

<p class="badges"><code class="num" title="rule number">S069</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.6</span></p>

**field the style never reads of this type**

A style reads a fixed set of fields per entry type: what the `.bst`'s function for the type and the functions it calls name, or what biblatex's data model lists for the type. A field the style knows but does not read of this type is left out without a word: the `booktitle` of an `@article`, the `journal` of a `@book`. biber says `Invalid field 'booktitle' for entrytype 'article'` under `--validate-datamodel`. Often the entry has the wrong type.

With BibTeX a field under biblatex's name is not read either (`journaltitle` where the style reads `journal`). A field no part of the style knows (`abstract`, `file`, a reference manager's own) is a note to yourself and not reported.

Fix by deleting the field or by changing the type. The quick fix renames a field to the name the style reads.

See [btxdoc § The entries](https://ctan.org/pkg/bibtex), [biblatex §2.1](https://ctan.org/pkg/biblatex).

### inconsistent-precision

<p class="badges"><code class="num" title="rule number">S033</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**different decimals in a column**

`1.5`, `2.25` and `3` in one column claim three different precisions, and do not line up even at their decimal mark. Give them one precision. An `S` column of [siunitx](https://ctan.org/pkg/siunitx) rounds them with `round-mode = places, round-precision = …`.

See [siunitx § 4.6](https://ctan.org/pkg/siunitx).

### indistinct-colors

<p class="badges"><code class="num" title="rule number">S068</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**colors alike with color blindness**

Two colors the document uses side by side look alike to readers with a color vision deficiency. Side by side means in one environment below the document, such as a figure or a TikZ picture, or as text colors in one paragraph. satex simulates protanopia, deuteranopia and tritanopia with the matrices of Machado, Oliveira and Fernandes (2009). It then measures the distance of the two colors in CIELAB. A pair that differs clearly for normal vision but comes closer than `lints.indistinct-colors.below` under a simulation is reported, with the deficiency named.

The fix suggests a color of the Okabe-Ito palette, which stays apart under all three. It rewrites the document's own `\definecolor` where there is one. Telling the meanings apart by more than color also helps: line styles, marks or labels.

See [WCAG 2.2 § 1.4.1](https://www.w3.org/TR/WCAG22/).

### itemize-described

<p class="badges"><code class="num" title="rule number">S057</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.1</span></p>

**labelled items in an itemize**

An `itemize` whose every `\item[…]` names its item in words is a `description`: that list sets each label in bold and hangs the text after it, where `itemize` squeezes a long label into the space of a bullet. A label counts as words with at least `lints.itemize-described.letters` (4) letters, set or not by a command, and no digit.

### itemize-numbered

<p class="badges"><code class="num" title="rule number">S056</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.1</span></p>

**numbered items in an itemize**

`\item[1.]`, `\item[2.]`, … in an `itemize` count by hand what `enumerate` counts itself: an item added or moved leaves the numbers wrong, and `\label` cannot refer to them. The fix turns the list into an `enumerate` and drops the labels. Labels of another shape (`(a)`, `iii)`) or a count that does not start at 1 keep their look with [enumitem](https://ctan.org/pkg/enumitem)'s `label` and `start` keys, and a count that goes on from the list before with its `resume`. A list that holds another one needs a review: the inner list is then one level less deep and its labels change. A list of fewer items than `lints.itemize-numbered.items` (2) is left alone.

### long-without-arguments

<p class="badges"><code class="num" title="rule number">S076</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.8</span></p>

**\long macro with no arguments**

A macro that takes no arguments gets nothing from `\long`: it only marks the macro, and `\ifx` then finds it unequal to a macro with the same text. `\long\def\a{x}` and `\def\a{x}` differ this way. Before the LaTeX release of November 2025, so do `\newcommand{\a}{x}` and `\newcommand*{\a}{x}`. Newer releases never make such a command `\long`, and then the rule has nothing to report.

The finding reads the definition the run made, in the document's own files. Macros of packages and classes, `\let` copies and commands with an argument specification are not reported.

The fix drops the `\long` before `\def`, or writes `*` after `\newcommand`, `\renewcommand` or `\providecommand`. It needs a review where the run read the macro's meaning (`\ifx`, `\let`, `\meaning`): `\long\def\empty{}` may be there to equal an argument stored with `\long\def`.

See [tex.web § 1211](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22720), [LaTeX News, issue 42, “Ensure that commands without arguments are not \long”](https://www.latex-project.org/news/latex2e-news/).

### low-contrast-color

<p class="badges"><code class="num" title="rule number">S067</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**text color with too little contrast**

Text needs a contrast ratio of at least 4.5:1 against its background to be readable for people with low vision (WCAG 2, success criterion 1.4.3). Large text needs 3:1: from 18pt, or 14pt in bold. The rule reads the color each character was set in, as the run computed it. The background is the page, `\pagecolor`, or the `\colorbox` the character sits in. Text over something satex does not read, such as a TikZ fill or a page background drawn at shipout, is left alone. A color is reported once per background, at its first place, with the number of the others.

The fix darkens or lightens the color in its hue until it reaches the ratio. It rewrites the document's own `\definecolor` where there is one. `lints.low-contrast-color` in `satex.yaml` sets the limits.

See [WCAG 2.2 § 1.4.3](https://www.w3.org/TR/WCAG22/).

### math-operator-name

<p class="badges"><code class="num" title="rule number">S009</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 35">chktex 35</a> <span class="since" title="first release">since 0.2.0</span></p>

**operator name in math italic**

Letters in math mode are set in math italic, one variable per letter, with the spacing of a product ([The TeXbook, chapter 18](https://ctan.org/pkg/texbook)), so `$sin(x)$` sets a product of three variables.

satex decides this from the run, not from a list of names: the name the letters spell has to be a command this document has whose body sets exactly those letters. So a `\DeclareMathOperator` command such as `\argmax` is suggested for its letters, and `\mathrm{sin}` is left alone.

Fix by writing the command.

See [chktex 35](https://www.nongnu.org/chktex/), [The TeXbook, chapter 18](https://ctan.org/pkg/texbook).

### math-punctuation

<p class="badges"><code class="num" title="rule number">S034</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 40">chktex 40</a> <span class="since" title="first release">since 0.2.0</span></p>

**punctuation on the wrong side of a formula**

A formula is part of the sentence around it. Punctuation that ends the sentence goes after the closing delimiter of inline math, and inside a display, where it is set on the display's own line ([The TeXbook, chapter 18](https://ctan.org/pkg/texbook)).

The rule reads the mode, so it treats every display alike, whether it came from `\[`, from `$$` or from an `equation` environment, where chktex follows only `\]` and `$$`.

Fix by moving the punctuation to the other side of the delimiter.

See [chktex 40](https://www.nongnu.org/chktex/), [The TeXbook, chapter 18](https://ctan.org/pkg/texbook).

### math-shift-dollars

<p class="badges"><code class="num" title="rule number">S035</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 45, 46">chktex 45, 46</a> <span class="since" title="first release">since 0.2.0</span></p>

**$$ instead of \[**

`$$ … $$` is plain TeX's display. LaTeX spells it `\[ … \]`, which obeys the `fleqn` and `leqno` class options and the class's `\everydisplay` ([source2e](https://ctan.org/pkg/source2e), ltmath.dtx). Inline `$ … $` sets the same as `\( … \)` and is left alone.

Both spellings put the run in the same mode. satex takes the first character set in math mode, reads the source before it with TeX's tokenizer, and reports the math shift characters standing there, so math an environment opened is left alone.

Fix by writing `\[ … \]`. Where the display starts a paragraph, `\[` sets another first line than `$$`, so the text below moves and the fix needs a review.

See [chktex 45](https://www.nongnu.org/chktex/), [chktex 46](https://www.nongnu.org/chktex/), [source2e § ltmath.dtx](https://ctan.org/pkg/source2e).

### microtype-available

<p class="badges"><code class="num" title="rule number">S036</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**microtype not loaded**

pdfTeX and LuaTeX writing PDF support character protrusion and font expansion ([pdfTeX manual](https://ctan.org/pkg/pdftex), `\pdfprotrudechars` and `\pdfadjustspacing`), which make margins look straighter and let paragraphs break with fewer hyphens and less uneven spacing. microtype turns both on ([microtype manual § 1](https://ctan.org/pkg/microtype)). The rule fires when both are still off at the end of the run and the body set about a page of text in justified paragraphs, so a figure, a standalone picture or ragged slides are left alone. XeTeX only protrudes, and DVI output supports neither, so the rule stays silent there.

Fix by loading `\usepackage{microtype}`.

See [microtype § 1](https://ctan.org/pkg/microtype), [pdftex § \pdfprotrudechars](https://ctan.org/pkg/pdftex).

### missing-italic-correction

<p class="badges"><code class="num" title="rule number">S010</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 6">chktex 6</a> <span class="since" title="first release">since 0.2.0</span></p>

**missing italic correction**

A slanted letter leans over the space after it, and `\/` adds the kern the font asks for ([The TeXbook, chapter 4](https://ctan.org/pkg/texbook)).

satex compares each character's `\f@shape` against the kernel's `\itdefault` and `\sldefault` ([fntguide § 2](https://ctan.org/pkg/fntguide)), and the character's italic correction in its own font says whether the kern is worth having. So `{\it …}`, `\emph{…}` and a shape a package selects are all seen alike, where chktex knows only a list of names.

Fix by writing `\/` after the last slanted character.

See [chktex 6](https://www.nongnu.org/chktex/), [The TeXbook, chapter 4](https://ctan.org/pkg/texbook), [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365).

### missing-nonbreaking-space

<p class="badges"><code class="num" title="rule number">S011</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 2">chktex 2</a> <span class="since" title="first release">since 0.2.0</span></p>

**missing tie before a reference**

A reference should not begin a line on its own, so a tie belongs in front of it. `~` is an interword space TeX may not break at ([The TeXbook, chapter 14](https://ctan.org/pkg/texbook)).

The rule reads the reference and citation sites the run recorded, so it follows a `\ref` inside a macro of yours without a list of names, and it reports only where the space really became glue ([tex.web § 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358)).

Fix by writing `Figure~\ref{fig:one}`.

See [chktex 2](https://www.nongnu.org/chktex/), [The TeXbook, chapter 14](https://ctan.org/pkg/texbook), [tex.web § 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358).

### moved-link

<p class="badges"><code class="num" title="rule number">S074</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.8</span></p>

**link that redirects permanently**

A link whose host answers only with permanent redirects (301, 308) has moved. `http://` that now redirects to `https://` is the common case. Checked with `dead-link`, under the same switch.

The quick fix writes where it leads now. The new place may be a different page than intended, so it is unsafe.

### numbers-not-aligned

<p class="badges"><code class="num" title="rule number">S037</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**numbers not aligned**

A column of numbers is read by comparing them, which works when each digit stands under the digit of the same place: the units under the units, the decimal marks under each other. An `l` or `c` column sets numbers of different lengths ragged, and an `r` column lines up only numbers with as many decimals. [siunitx](https://ctan.org/pkg/siunitx)'s `S` column aligns them at the decimal mark ([siunitx § 4.13](https://ctan.org/pkg/siunitx)). Its header, not a number, goes in braces: `{Time}`.

The rule reads the table's source: a column whose cells below the header are all numbers, as many as `conventions.tables.numbers` says or more, set in a column that does not align them.

See [siunitx § 4.13](https://ctan.org/pkg/siunitx).

### old-font-command

<p class="badges"><code class="num" title="rule number">S078</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.11</span></p>

**font command of LaTeX 2.09**

`{\bf …}` first goes back to the normal font and then takes the one change, so `{\it a {\bf b}}` loses the italics. `\bfseries` and `\textbf` keep them. LaTeX only has the old commands where a class makes them with `\DeclareOldFontCommand`, and some classes have dropped them.

The rule reports the calls in the document's own files, as [l2tabu](https://ctan.org/pkg/l2tabu) asks. A `\bf` the document defines itself is not one.

Fix by writing `\textbf{…}`, or `\mathbf{…}` in math.

See [l2tabu § 2.1.1](https://ctan.org/pkg/l2tabu).

### ot1-font-encoding

<p class="badges"><code class="num" title="rule number">S038</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="eng" title="only under pdftex">pdftex</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**accents built with \accent in OT1**

OT1, LaTeX's default text encoding, has no accented letters: it builds each one with the `\accent` primitive (ot1enc.def, [fntguide § 5](https://ctan.org/pkg/fntguide)). TeX does not hyphenate a word holding an `\accent` ([The TeXbook, appendix H](https://ctan.org/pkg/texbook)), and the PDF's text layer holds an accent and a letter instead of the character.

Every character carries the encoding it was set in, so a document whose default is T1 but which sets one stretch in OT1 is reported for that stretch alone.

Fix by loading `\usepackage[T1]{fontenc}`.

See [source2e § ot1enc.def](https://ctan.org/pkg/source2e), [fntguide § 5](https://ctan.org/pkg/fntguide), [The TeXbook, appendix H](https://ctan.org/pkg/texbook).

### overfull-box

<p class="badges"><code class="num" title="rule number">S063</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.5</span></p>

**hbox too wide for its width**

`\hbox to ⟨width⟩{…}`, and the LaTeX boxes built on it such as `\makebox[⟨width⟩][s]{…}`, pack their material to a given width ([tex.web § 649](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L12910)). Material wider than that, after all its glue shrank, sticks out of the box, and TeX writes `Overfull \hbox (…pt too wide) detected at line …` to the log ([§ 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130)). The rule reports that line's box by the same amount, only where its material and width were known on every visit.

Fix by widening the box, shortening its material, or giving it infinitely shrinkable glue (`\hss`) where sticking out is meant.

See [tex.web § 664](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13104), [tex.web § 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130).

### overfull-line

<p class="badges"><code class="num" title="rule number">S062</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.5</span></p>

**line wider than the text block**

TeX breaks a paragraph into lines and packs each to the line width ([tex.web § 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420)). A line whose natural width still exceeds the width once all its glue has shrunk sticks out into the right margin, and TeX writes `Overfull \hbox (…pt too wide) in paragraph` to the log ([§ 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130)).

satex runs TeX's own line breaker ([§§ 813](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L15997)–[890](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17438)) on the paragraph, so it reports exactly the lines TeX reports, at the user's line that ended the paragraph, by the same amount. It stays silent where any width, font or parameter is not known and where the paragraph may be set differently on another path. Where character protrusion or font expansion (microtype) is on, pdfTeX breaks the lines differently, and satex reports only a part of the paragraph without a breakpoint (a long word of a font that does not hyphenate) that is wider than the line however far its font shrinks and its ends hang into the margins: by at least the amount it names.

Fix the text, not the measure: allow a hyphenation point in the long word (`\-`, or `\hyphenation{…}`), let the paragraph space out (`\begin{sloppypar}` or `\emergencystretch`), or rephrase it. satex never rewrites the text itself.

See [tex.web § 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420), [tex.web § 666](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L13130), [The TeXbook, chapter 14](https://ctan.org/pkg/texbook).

### package-successor

<p class="badges"><code class="num" title="rule number">S058</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.1</span></p>

**package has a successor**

Some packages have a successor with the same commands and more. For example, the LaTeX team recommends `enumitem` over `enumerate`, `amsthm` over `theorem` and `fancyvrb` over `verbatim`. The rule names the successor and what changes. Its fix loads the successor instead, unless the document uses a command that the successor lacks. It stays quiet where the switch would break something: when another package also loads the old one (wrapfig2 refuses to load next to wrapfig), when something other than the old package loads the successor already, or when it is not installed.

The pairs are data, not code: `lints.package-successor.successors` lists each package, its successor and what changes, and a project adds its own or clears the list.

See [LaTeX News, issue 42, “Updating the status of some components”](https://www.latex-project.org/news/latex2e-news/), [l2tabu §§ 2.2 and 2.3](https://ctan.org/pkg/l2tabu).

### parenthesis-spacing

<p class="badges"><code class="num" title="rule number">S012</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 36, 37">chktex 36, 37</a> <span class="since" title="first release">since 0.2.0</span></p>

**parenthesis takes the wrong space**

A parenthesis takes the space of the text around it, never of the text inside it: `text (inside) text`, not `text( inside )text`.

The rule reads the characters the run set, skips math, where `f(x)` is right, and reports a space inside the parentheses only where a real space token became glue. A missing space is the noisier half, because `word(s)` is ordinary English, so those findings come as notes.

Code shown as text is not prose. Every prose rule skips text in math, in verbatim and in the typewriter family (`\ttdefault`, as `\texttt` and `\url` set), and this one applies to a call too: a `(` right after a name, around a list of single words or nothing, as in `plot(x, y)` or `c(1, 2, 3)`. What an undefined command or environment leaves behind is unknown code as well, so every prose rule skips it: the command's arguments and the rest of its statement or line, an environment's body up to its `\end`. So is text that only a path the analysis could not decide sets: it may be code whose reading the analysis lost, as TikZ path text in a macro body.

Fix by moving the space to the other side of the parenthesis.

See [chktex 36](https://www.nongnu.org/chktex/), [chktex 37](https://www.nongnu.org/chktex/).

### prefer-cleveref

<p class="badges"><code class="num" title="rule number">S039</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**hand-written name before a reference**

In `Section~\ref{sec:x}` the word `Section` is typed by hand. If the section becomes an appendix, the word is wrong. cleveref's `\cref` and `\Cref` print the word from the label's counter.

A finding needs a word, or an abbreviation with a period, right before a `\ref`. The word must name the kind of the label: its counter, the counter's `\<counter>name` or a `\crefname` text, singular, plural or a prefix. So `see~\ref{x}` gives no finding, and neither do a label the run never found, `\eqref`, `\pageref` and `(\ref{x})`. `Sections~\ref{a} and~\ref{b}` is one finding.

With cleveref loaded, a finding needs cleveref to print the same word (`Sec.` gives none where it prints `Section`), and the fix writes `\Cref{sec:x}`, or `\cref` after a lowercase word. Without cleveref, the fix also loads it after the last `\usepackage` of the preamble.

Fix by writing `\Cref{sec:x}` and loading cleveref.

See [cleveref § 2](https://ctan.org/pkg/cleveref).

### primitive-tex-command

<p class="badges"><code class="num" title="rule number">S040</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 41">chktex 41</a> <span class="since" title="first release">since 0.1.0</span></p>

**plain TeX primitive in LaTeX**

chktex warning 41 (`You ought to not use primitive TeX in LaTeX code`) flags the primitives in chktexrc's `Primitives` list. satex reports one only where the name still means the primitive, and names the LaTeX command for the same job.

For `\csname` the job is the one the run saw the name formed for (defined, aliased, tested or used), and the suggestion is [etoolbox](https://ctan.org/pkg/etoolbox)'s command for it when the document has it.

Fix by using LaTeX's interface for the same job.

See [chktex 41](https://www.nongnu.org/chktex/), [l2tabu § 1](https://ctan.org/pkg/l2tabu).

### quote-direction

<p class="badges"><code class="num" title="rule number">S013</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 32, 33, 34">chktex 32, 33, 34</a> <span class="since" title="first release">since 0.2.0</span></p>

**quotation mark points the wrong way**

A backtick opens a quotation and an apostrophe closes it ([The TeXbook, chapter 2](https://ctan.org/pkg/texbook)). A mark the other way round sets the wrong glyph, and `` `' `` sets an empty quotation.

satex reads the direction from the characters around the mark in the typeset text. An apostrophe inside a word, an elision such as `'90s`, and a prime in math are left alone, and `` `{}` `` counts as two marks because the group stops the ligature.

Fix by turning the mark the right way round.

See [chktex 32](https://www.nongnu.org/chktex/), [chktex 33](https://www.nongnu.org/chktex/), [chktex 34](https://www.nongnu.org/chktex/), [The TeXbook, chapter 2](https://ctan.org/pkg/texbook).

### quote-ligature

<p class="badges"><code class="num" title="rule number">S041</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 23">chktex 23</a> <span class="since" title="first release">since 0.2.0</span></p>

**quotes run together**

Three backticks in a row set a left double quote followed by a left single quote, glued together ([The TeXbook, chapter 2](https://ctan.org/pkg/texbook)). The reader cannot tell which quotation is the outer one.

satex counts only marks TeX really joined, so a group between two of them already keeps them apart and the rule says nothing.

Fix by putting a thin space `\,` between the double mark and the single one, with the double mark on the outside.

See [chktex 23](https://www.nongnu.org/chktex/), [The TeXbook, chapter 2](https://ctan.org/pkg/texbook).

### quote-punctuation

<p class="badges"><code class="num" title="rule number">S042</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 38">chktex 38</a> <span class="since" title="first release">since 0.2.0</span></p>

**punctuation inside the quote**

Under the logical convention the closing mark comes directly after the quoted words, and punctuation that belongs to the sentence stands outside it. A full stop written before the closing mark puts it inside the quotation, which claims the stop was part of what was quoted. American practice is the other way round, which is why chktex has this check off by default and satex reports it as a suggestion.

Fix by moving the punctuation after the closing mark.

See [chktex 38](https://www.nongnu.org/chktex/).

### redundant-package-load

<p class="badges"><code class="num" title="rule number">S066</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.5</span></p>

**package loaded already**

The class or an earlier package loads this package already, with the options the document asks for. LaTeX ignores the second request. The document's own request twice is `duplicate-package`, and one with new options is `option-clash`.

Fix by deleting the request. Keep it if the document should still work with another class that does not load the package.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### redundant-url

<p class="badges"><code class="num" title="rule number">S072</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.8</span></p>

**`url` and `doi` printed for one target**

An entry with a `doi` and a `url` that is the DOI's resolver link, in any spelling, prints the same link twice where the style prints both. What the style prints comes from the run: biblatex's `doi` and `url` options (global, per type through `\ExecuteBibliographyOptions[type]`, per entry through `options`), or the fields the `.bst`'s function for the type reads.

The quick fix deletes the `url` and its `urldate`. The page then has one link.

See [biblatex §3.1.2.1](https://ctan.org/pkg/biblatex), [btxdoc § The entries](https://ctan.org/pkg/bibtex).

### sentence-capital

<p class="badges"><code class="num" title="rule number">S061</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.4</span></p>

**sentence starts lowercase**

In the languages of `lints.sentence-capital.languages` (by `\languagename`), a sentence starts with a capital. A finding needs `.`, `!` or `?`, a space, then a lowercase word. No sentence ends after a number, an ellipsis or an abbreviation: three letters or less (`etc.`), a period inside (`e.g.`), or listed in `conventions.ties.abbreviations` or `lints.sentence-capital.exceptions` (those go to `sentence-spacing`). A listed word (`iPhone`) or one with a capital inside may start a sentence.

Fix by writing the capital, or `\Cref` for a `\cref`.

### sentence-spacing

<p class="badges"><code class="num" title="rule number">S014</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 12, 13">chktex 12, 13</a> <span class="since" title="first release">since 0.2.0</span></p>

**wrong space after a period**

How wide a space TeX sets follows the space factor of the character before it ([tex.web § 1034](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114)). A period raises it to 3000, which asks for the wider space between sentences, but a period after an uppercase letter leaves it at 1000. Only a factor of 2000 or more widens the space, so text set under `\frenchspacing` is not reported.

So `etc. and` gets a sentence space and `the ABC. Next` a word space, both the wrong way round. The rule reads the characters the run set and reports only where a real space token became glue. A lowercase word counts as the sentence running on only when the source writes it right after the space, in the same line and group, unless the word before the period is a listed abbreviation.

Fix by writing `etc.\ and`, or `the ABC\@. Next`.

See [chktex 12](https://www.nongnu.org/chktex/), [chktex 13](https://www.nongnu.org/chktex/), [tex.web § 1034](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20114).

### space-before-command

<p class="badges"><code class="num" title="rule number">S015</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 24, 42">chktex 24, 42</a> <span class="since" title="first release">since 0.2.0</span></p>

**line may break before a mark**

`\label` records the page its own position falls on, and `\index` and `\footnote` mark the word they stand after ([source2e](https://ctan.org/pkg/source2e), ltxref.dtx). A space in front of one is glue TeX may break the line at, so the mark can land on the next line.

The rule finds the label sites the run recorded, so a `\label` your own macro calls counts too, and reports the space only where the run turned it into glue.

Fix by deleting the space, so the command touches the word.

See [chktex 24](https://www.nongnu.org/chktex/), [chktex 42](https://www.nongnu.org/chktex/), [source2e § ltxref.dtx](https://ctan.org/pkg/source2e).

### space-before-punctuation

<p class="badges"><code class="num" title="rule number">S016</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 26">chktex 26</a> <span class="since" title="first release">since 0.2.0</span></p>

**space before punctuation**

Punctuation belongs against the word it follows. A space in front of a comma or a period is glue, and the reader sees it on the page.

The rule reports only a real space token that became glue in horizontal mode ([tex.web § 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358)). A thin space a language package inserts before `:` comes from that package's own code, which the run keeps out of the text, so French typography is not reported.

A mark the font joins with another one is none: under T1 `,,` sets `„` and `` !` `` sets `¡`.

Fix by deleting the space.

See [chktex 26](https://www.nongnu.org/chktex/), [tex.web § 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358).

### spelled-out-macro

<p class="badges"><code class="num" title="rule number">S070</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.6</span></p>

**word typed out that a command of the document sets**

A name the document keeps in one place, `\newcommand\model{TinyNet}` or a glossary entry `name={cellR}`, should be written through it everywhere. A copy typed out by hand stays behind when the name changes, and a glossary misses the use.

The rule reads the characters the run set. A word whose characters come from the replacement text of one of the document's own macros is that macro's word, when the macro sets that one word and nothing else. The same word typed in the document's prose is reported, once per place, when it looks like a name (`TinyNet`, `cellR`, `CI`): an everyday word a macro holds (`main`) is not. What counts as the same word is a level of the one equivalence ladder every comparison of text uses (`lints.spelled-out-macro.equivalence`): `exact`, `glyphs` (the default: a ligature is its letters, any spaces one space), `case` or `letters`. Words shorter than `min_length` (3) are left alone.

Fix by writing the command there: `\model{}` or `\gls{cellr}`. It is unsafe: the command may set more than its word in another context.

### stray-italic-correction

<p class="badges"><code class="num" title="rule number">S017</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 5, 28">chktex 5, 28</a> <span class="since" title="first release">since 0.2.0</span></p>

**stray italic correction**

`\/` appends a kern as wide as the italic correction of the last character on the current list ([The TeXbook, chapter 4](https://ctan.org/pkg/texbook)). The rule reports two places where that kern does not belong: a second `\/` with nothing typeset in between, which finds a kern rather than a character ([tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365)), and one in front of a period or a comma (chktex 28).

satex reads the characters the document set, so it sees through a closing brace: in `\textit{word\/}.` the next character set is the period.

Fix by deleting the `\/`.

See [chktex 5](https://www.nongnu.org/chktex/), [chktex 28](https://www.nongnu.org/chktex/), [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365).

### stray-space

<p class="badges"><code class="num" title="rule number">S043</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**space from a line end in a macro**

Inside a macro's replacement text, TeX turns the end of a line into a space token unless a control word already skipped it or a `%` swallowed the rest of the line ([tex.web § 347](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7326)).

The finding follows the modes the run read that space in ([§ 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358): a space is glue only in horizontal mode). It says the macro *inserts* a space where every reading was horizontal, and that it *may* where some might have been. Only a space that a character, box or rule follows in its list is reported. The glue that ends a paragraph goes ([§ 816](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16066)), and glue before it only widens the end of the last line. A space that an `\unskip` removes is gone too ([§ 1105](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21264)), as at `\end{center}`.

Fix by writing `%` at the end of that line. That is safe where every use sets another space beside this one: the words stay apart. Elsewhere the space may be the one between two words (`See\spc here`), so the fix needs a review.

See [tex.web § 347](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L7326), [tex.web § 816](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L16066), [tex.web § 1043](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20358).

### table-rules

<p class="badges"><code class="num" title="rule number">S044</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**vertical rules or hline in a table**

[booktabs](https://ctan.org/pkg/booktabs) gives a table three rules of different weights, `\toprule`, `\midrule` and `\bottomrule`, with space around them, and asks for no vertical rules at all ([§ 2](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L131) of its manual): the columns are separated by their space, and `\hline` sets every rule alike and too close to the text. A table of fewer rows than `lints.table-rules.rows` (3) is left alone.

See [booktabs § 2](https://ctan.org/pkg/booktabs).

### tagged-math-without-mathml

<p class="badges"><code class="num" title="rule number">S065</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.5</span></p>

**formulas without MathML**

The tagging code attaches MathML to each formula. It reads it from `<jobname>-mathml.html` or `<jobname>-luamml-mathml.html`. Under LuaLaTeX luamml writes the second one, but only when unicode-math is loaded (latex-lab warns `unicode-math-missing` otherwise). pdfLaTeX cannot write either. The rule fires when the run looked for these files, found none, and wrote none. The formulas are then tagged with their LaTeX source as alternative text, which PDF/UA-2 accepts less well than MathML.

Fix by compiling with LuaLaTeX and loading unicode-math, which lets luamml write the MathML file.

See [latex-lab § latex-lab-math](https://ctan.org/pkg/latex-lab).

### tagging-testphase

<p class="badges"><code class="num" title="rule number">S075</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.8</span></p>

**deprecated testphase of tagging**

`\DocumentMetadata{testphase=phase-III}` once loaded the tagging code in steps. Since the release of 2025-11-01 `\DocumentMetadata` loads all of it, and LaTeX calls the key deprecated. `phase-I`, `phase-II`, `phase-III` and `latest` load nothing more. They only switch tagging on, as `tagging=on` does.

satex asks the run which values loaded something, so an older LaTeX, where the phases still differ, gives no finding. A value that names an experimental module of its own (`testphase={phase-III,tikz}`) stays.

The fix writes `tagging=on`, with the same effect. It is left out where the call sets `tagging` itself.

See [latex-lab § documentmetadata-support](https://ctan.org/pkg/latex-lab).

### uncited-bibliography-entry

<p class="badges"><code class="num" title="rule number">S055</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**database entry never cited**

An entry no `\cite` names is left out of the bibliography. That is what a shared database is for, so this is only a note. `\nocite{*}` cites everything.

Fix by citing the entry, or by deleting it.

See [btxdoc § 2.1](https://ctan.org/pkg/bibtex).

### unit-in-cells

<p class="badges"><code class="num" title="rule number">S045</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**unit repeated in every cell**

A unit repeated in every cell of a column says the same thing on each line and pushes the numbers out of alignment. The [SI brochure](https://www.bipm.org/en/publications/si-brochure) (9th ed., [§ 5.4.1](https://www.bipm.org/en/publications/si-brochure)) heads such a column with the quantity and its unit, as `Time / ms`. With [siunitx](https://ctan.org/pkg/siunitx), `{Time / \unit{ms}}` over an `S` column of bare numbers.

See [SI brochure § 5.4.1](https://www.bipm.org/en/publications/si-brochure), [siunitx § \unit](https://ctan.org/pkg/siunitx).

### unknown-suppress-code

<p class="badges"><code class="num" title="rule number">S018</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**suppression names no rule**

A `satex-disable…`/`satex-enable` magic comment named a code that `satex lint --rules` does not list, most often a typo. It suppresses nothing, since matching a finding's own code is all these comments do.

Fix by correcting the code, or removing it if the rule was renamed or never existed.

### unprinted-link

<p class="badges"><code class="num" title="rule number">S073</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.8</span></p>

**entry's `url`, `doi` or `eprint` the style never prints**

An entry with a `url`, a `doi` or an `eprint` whose style prints none of them loses its link. biblatex prints them only with its `url`, `doi` and `eprint` options on, and a `.bst` only where its function for the type reads the field. `plain.bst` and `unsrt.bst` read none.

Fix by turning the option on, globally, per type or in the entry's `options`, as the finding names. With BibTeX, by a style that prints the field.

See [biblatex §3.1.2.1](https://ctan.org/pkg/biblatex), [btxdoc § The entries](https://ctan.org/pkg/bibtex).

### unreferenced-numbered-display

<p class="badges"><code class="num" title="rule number">S046</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**numbered display never referenced**

`\begin{equation}` and its relatives step a counter and print a number beside the display. The starred forms set the same mathematics and spend no number.

satex decides *numbered* by running the document: `\refstepcounter` redefines `\@currentlabel` ([clsguide § counters](https://ctan.org/pkg/clsguide)), so an environment whose body redefined it stepped a counter. A caption or a list item inside it takes the number instead, and amsmath's `\notag`, `\nonumber` and `\tag` say the display governs itself.

Fix by writing the starred environment and dropping the label that nothing reads.

See [amsmath § 3.1](https://ctan.org/pkg/amsmath).

### unused-bibitem

<p class="badges"><code class="num" title="rule number">S047</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.1.0</span></p>

**bibitem never cited**

A `thebibliography` written by hand lists what it lists, cited or not. A database only contributes what is cited, so its entries are not reported. `\nocite{*}` cites everything.

Fix by citing the entry, or by deleting it.

See [btxdoc § 2.1](https://ctan.org/pkg/bibtex).

### unused-color

<p class="badges"><code class="num" title="rule number">S048</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="since" title="first release">since 0.2.0</span></p>

**color never used**

The document names a color with `\definecolor`, `\providecolor` or `\colorlet` and never reads it back through `\color`, `\textcolor` or a `\colorlet` source.

Silent for a color a package defines: a library may define more colors than any one document uses. So is a name with `@`, which code built and no document text wrote, and xcolor's `.` for the current color.

See [xcolor § 2.5](https://ctan.org/pkg/xcolor).

### unused-definition

<p class="badges"><code class="num" title="rule number">S049</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**macro never used**

Nothing expands this name. A name some other definition of it gives a meaning that is read is used: a default a later call overrides is no unused name, and `dead-definition` covers a definition replaced before any use.

Fix by deleting it, or by checking why nothing calls it yet.

### unused-label

<p class="badges"><code class="num" title="rule number">S050</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**label never referenced**

A `\label` that no `\ref`, `\pageref` or `\cref` in the run reads.

Fix by deleting the `\label`, or by checking the `\ref` that was meant to use it.

### user-pattern

<p class="badges"><code class="num" title="rule number">S019</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 20, 44">chktex 20, 44</a> <span class="since" title="first release">since 0.2.0</span></p>

**matches a project pattern**

chktex keeps two lists of its own in `chktexrc`: `UserWarn`, literal strings to report (warning 20), and `UserWarnRegex`, regular expressions (warning 44).

satex reads both from `lints.user-pattern` in `satex.yaml`, and both are empty by default. A regex is written as [the `regex` crate](https://docs.rs/regex) reads it, and one that does not compile is skipped. A match inside a comment or a verbatim body is not reported.

Fix by writing what the project's own rule asks for, or by removing the pattern from `satex.yaml`.

See [chktex 20](https://www.nongnu.org/chktex/), [chktex 44](https://www.nongnu.org/chktex/).

### wider-than-line

<p class="badges"><code class="num" title="rule number">S064</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**box wider than its lines**

A box or rule set in a paragraph, such as an `\includegraphics`, a `tabular` or a `tikzpicture`, that is wider than the line width (`\linewidth`) cannot fit on any line: it sticks out into the margin however the paragraph breaks ([tex.web § 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420)). The rule reports the call that set it, by how much it passes the line, where its width and the line width were known on every visit.

An `\includegraphics` whose `width=` is the reason gets the fix `width=\linewidth`. It applies only when no other key sets the final width: no `height`, `scale`, `angle`, `bb` or key satex does not know, and no comment. It changes the picture's size, so it is unsafe. Otherwise scale the material down (`\resizebox`, a smaller font), or let it stick out on purpose (`\makebox[\linewidth]{…}`), which TeX does not report.

See [tex.web § 889](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L17420), [graphics § 4.4](https://ctan.org/pkg/graphics).

### wrong-dash

<p class="badges"><code class="num" title="rule number">S020</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 8">chktex 8</a> <span class="since" title="first release">since 0.2.0</span></p>

**wrong dash length**

TeX's text fonts turn `-` into a hyphen, `--` into an en-dash and `---` into an em-dash ([The TeXbook, chapter 2](https://ctan.org/pkg/texbook)).

The rule reads the characters the document set, following chktex's counts: one or three hyphens between letters, two between digits, three between spaces. Two capitalized words also take an en-dash, as in the route `Berlin--Hamburg`. `lints.wrong-dash` in `satex.yaml` changes the counts and its `except` list names spellings to leave alone. A source scan misses that `-{}-` sets two hyphens, the group having broken the ligature, and that every `-` in math is a minus sign. In text a `-` never is: `cooled to -40 degrees` sets a hyphen, `$-40$` the sign.

Fix by writing the run of hyphens the surrounding text calls for.

See [chktex 8](https://www.nongnu.org/chktex/), [The TeXbook, chapter 2](https://ctan.org/pkg/texbook).

### wrong-quote-character

<p class="badges"><code class="num" title="rule number">S021</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 18, 19">chktex 18, 19</a> <span class="since" title="first release">since 0.2.0</span></p>

**wrong character used as a quote**

TeX sets a quotation from two backticks and two apostrophes, which the font's ligature program pairs into the marks ([The TeXbook, chapter 2](https://ctan.org/pkg/texbook)).

What a straight `"` sets depends on the encoding it is set in: OT1 has a right double quote there, T1 and TU the typewriter one. `´` is an acute accent, not the apostrophe `'`. A prime in math is never reported, and these checks are silent where the text is set under a `\languagename` that is not English. There a shorthand `"` that eats the space after it is reported as command-terminated-space.

German and some other languages (`conventions.quotes.low`) open a quotation with „ and close it with the mark that opens an English one. There the two backticks at the start of a word are reported.

Fix by opening with two backticks and closing with two apostrophes, or with `\enquote{…}` from csquotes.

See [chktex 18](https://www.nongnu.org/chktex/), [chktex 19](https://www.nongnu.org/chktex/), [The TeXbook, chapter 2](https://ctan.org/pkg/texbook).

### zero-italic-correction

<p class="badges"><code class="num" title="rule number">S022</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-style">style</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 4">chktex 4</a> <span class="since" title="first release">since 0.2.0</span></p>

**useless italic correction**

`\/` appends a kern as wide as the italic correction the font gives the last character on the current list ([tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365)). Where that correction is zero the `\/` does nothing.

Every character carries the font it was set in ([fntguide § 2](https://ctan.org/pkg/fntguide)), and satex reads the correction out of that font's TFM. That is a measurement, where chktex decides from a list of command names. In math, and after a space, the kern is zero whatever the font.

Fix by deleting the `\/`. It needs a review where the kern stands between two characters the font joins or kerns (`shelf\/ful` keeps `ff` apart).

See [chktex 4](https://www.nongnu.org/chktex/), [tex.web § 1113](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L21365), [The TeXbook, chapter 4](https://ctan.org/pkg/texbook).

</div>

<div class="fold" id="category-correctness">
<h3 class="fold-head"><b>correctness</b> (95 rules)</h3>

### already-defined

<p class="badges"><code class="num" title="rule number">C001</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**command already defined**

`\newcommand` refuses to redefine and raises `Command … already defined`. The finding names the definition it ran into: the package that made it, or its place in the document.

The same definition again is no conflict: `\providecommand` keeps the first, and the fix uses it. A package's command is that package's: `\renewcommand` overrides it where the package uses it too (amsmath's `\text` inside its own math), so another name is often the better fix. Else use `\renewcommand` if the redefinition is intended, or pick another name.

See [source2e § ltdefns.dtx](https://ctan.org/pkg/source2e).

### assertion-proved

<p class="badges"><code class="num" title="rule number">C044</code> <span class="sev sev-hint" title="default: hint">default: hint</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**assertion always holds**

The condition of `%\satex@assert` is true on every path that reads it. The paths cover every run of the document, so the property holds, under the assumptions the run reports.

See [Assertions](#assertions).

### assertion-refuted

<p class="badges"><code class="num" title="rule number">C043</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**assertion fails**

The condition of `%\satex@assert` is false on a path that approximated nothing, so a run of the document reaches it false. The finding names the values the condition read there.

See [Assertions](#assertions).

### assumption-made

<p class="badges"><code class="num" title="rule number">C045</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**document assumes a condition**

`%\satex@assume` drops the paths where its condition is false and narrows the registers it compares on the others. What the run proves after it holds for the runs where the assumption does.

See [Assertions](#assertions).

### at-outside-makeatletter

<p class="badges"><code class="num" title="rule number">C092</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**internal command read as \@ and letters**

In a document `@` is no letter, so `\@title` is the command `\@` followed by the five letters `title`. In a paragraph TeX reports no error and sets the letters.

Reported is a `\@` the run calls whose next letters complete the name of a command. `NASA\@.` is fine.

Fix by putting the line between `\makeatletter` and `\makeatother`, or by moving it into a package.

See [tex.web § 354](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web).

### bibliography-entry-missing-field

<p class="badges"><code class="num" title="rule number">C052</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**cited entry lacks a required field**

The style's data model requires fields per entry type: the `.bst`'s `output.check`s (BibTeX warns `empty journal in knuth84`), or biblatex's mandatory constraints (biber warns under `--validate-datamodel`, and the finding is a note unless the project's `latexmkrc` sets that flag). An empty field counts as missing. A field counts under the name biber gives it (`journal` is `journaltitle`, `school` is `institution`), and a type under the one biber reads it as (`@phdthesis` is a `@thesis`). BibTeX renames nothing.

A `crossref` parent hands its fields down: all of them with BibTeX, what biblatex's inheritance rules say with biber (a `@proceedings`' `title` arrives as `booktitle`, not as `title`). `xref` hands down nothing. Nothing is reported for biber while the document declares a source map or inheritance rules of its own. Only cited entries are checked.

Fix by adding the field.

See [btxdoc § 3.1](https://ctan.org/pkg/bibtex), [biblatex §2.1](https://ctan.org/pkg/biblatex).

### bibtex-command-under-biblatex

<p class="badges"><code class="num" title="rule number">C002</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**BibTeX command under biblatex**

biblatex makes the commands of a BibTeX bibliography raise errors where it has its own: the style is its `style` option, not `\bibliographystyle`, and the databases are named in the preamble with `\addbibresource` and printed with `\printbibliography`, not with `\bibliography` ([biblatex manual, §3.8.1](https://ctan.org/pkg/biblatex) and [§3.8.2](https://ctan.org/pkg/biblatex)). Only a call the run reached and that raised the error is reported.

Fix by deleting `\bibliographystyle` (choose a style with `\usepackage[style=…]{biblatex}`), and by writing `\printbibliography` for `\bibliography` with an `\addbibresource` per database in the preamble.

See [biblatex §3.8](https://ctan.org/pkg/biblatex).

### broken-bibliography-crossref

<p class="badges"><code class="num" title="rule number">C071</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.6</span></p>

**crossref to no entry, or to an earlier one**

`crossref` names the entry a cited one inherits its missing fields from. Where no database declares that key, BibTeX stops with `A bad cross reference` and biber warns `I didn't find a database entry for crossref`: nothing is inherited. BibTeX compares keys without case, biber with it.

BibTeX reads the databases once, in order. A parent that stands before its child and is not cited itself is passed by before the child names it, and BibTeX reports the same bad cross reference. [btxdoc](https://ctan.org/pkg/bibtex) asks for the parent after every entry that refers to it. biber has no such order.

Fix by adding the entry, by correcting the key, or by moving the parent below its children.

See [btxdoc § The entries](https://ctan.org/pkg/bibtex), [biblatex §2.4.1](https://ctan.org/pkg/biblatex).

### build-bibliography-disabled

<p class="badges"><code class="num" title="rule number">C003</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**build never runs BibTeX or biber**

`$bibtex_use = 0` tells latexmk never to run BibTeX or biber (latexmk(1), `$bibtex_use`), so the `.bbl` file the bibliography is read from is never made and every citation stays undefined.

Fix by removing the setting. latexmk's default, 1, runs them whenever the `.bib` files exist.

See [latexmk § $bibtex_use](https://ctan.org/pkg/latexmk).

### build-command-placeholders

<p class="badges"><code class="num" title="rule number">C004</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**engine command lacks %S or %O**

latexmk substitutes `%S` with the source file and `%O` with the options it passes itself (latexmk(1), "FORMAT OF COMMAND SPECIFICATIONS"). A command without `%S` compiles nothing, and one without `%O` loses `-jobname`, `-output-directory` and the options given on latexmk's own command line.

Fix by ending the command with `%O %S`.

See [latexmk § FORMAT OF COMMAND SPECIFICATIONS](https://ctan.org/pkg/latexmk).

### build-engine-mismatch

<p class="badges"><code class="num" title="rule number">C005</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**build uses the wrong engine or output**

latexmk's `$pdf_mode` picks the engine: 1 runs `$pdflatex`, 4 `$lualatex`, 5 `$xelatex`, and 0, 2 and 3 run `$latex` for DVI (latexmk(1), `$pdf_mode`). The document contradicts it when a `% !TeX program` line names another engine, when it uses a primitive only another engine has (`\directlua` is LuaTeX's, `\XeTeXrevision` XeTeX's), or when it sets `\pdfoutput` to the other output than latexmk waits for.

Fix by setting `$pdf_mode` to the engine the document is written for.

See [latexmk § $pdf_mode](https://ctan.org/pkg/latexmk).

### build-missing-custom-dependency

<p class="badges"><code class="num" title="rule number">C019</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**glossary files have no latexmk rule**

latexmk runs BibTeX, biber and makeindex by itself, but a glossary is sorted by a program it does not know about (`makeglossaries`, `makeindex` with a glossary style, `bib2gls`). Without a custom dependency (latexmk(1), "CUSTOM DEPENDENCIES") the glossary files are never made and the glossary stays empty. The glossaries manual gives the rule, e.g.

```text
add_cus_dep('glo', 'gls', 0, 'makeglossaries');
sub makeglossaries { system("makeglossaries '$_[0]'"); }
```

See [latexmk § CUSTOM DEPENDENCIES](https://ctan.org/pkg/latexmk), [glossaries § bib2gls](https://ctan.org/pkg/glossaries).

### build-never-settles

<p class="badges"><code class="num" title="rule number">C083</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**reference changes on every run**

Each run reads the `.aux` file the run before wrote. Where what a reference prints moves the label it names (a `\pageref` whose text decides a page break), a run can write the very file an earlier run wrote. The runs after it then repeat for ever, and the text depends on how many ran: latexmk stops after `$max_repeat` runs and says the build did not settle.

The finding is at each reference that takes turns, with the values it takes. SaTeX runs the build itself and sees the repeated file.

Fix by breaking the cycle: make the decision not depend on the reference's own value, or fix the page break by hand.

See [latexmk § $max_repeat](https://ctan.org/pkg/latexmk).

### build-shell-escape-missing

<p class="badges"><code class="num" title="rule number">C006</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**build forbids needed shell escape**

The document runs a program (`\write18`, a pipe, Lua's `os.execute`) that this build refuses. By default TeX Live runs only the programs of `shell_escape_commands` in `texmf.cnf`. latexmk starts the engine with the command in `$pdflatex`, `$lualatex`, `$xelatex` or `$latex`, whichever `$pdf_mode` selects (latexmk(1), `$pdf_mode`).

Fix by allowing the programs the document needs and no others. TeX reads their list from the environment, so in the latexmkrc:

```text
$ENV{'shell_escape_commands'} = 'gnuplot,repstopdf';
```

`-shell-escape` allows every program: whoever writes a file of the document can then run anything as you. Use it only for a document you trust, when a command needs the shell itself (`a | b`, `a > b`). arara's rules have only that, `shell: yes` ([arara manual, "The official rules"](https://ctan.org/pkg/arara)).

See [latexmk § $pdf_mode](https://ctan.org/pkg/latexmk), [arara § The official rules](https://ctan.org/pkg/arara), [TeX Live manual § shell_escape_commands](https://tug.org/texlive/doc.html).

### catcode-escapes-group

<p class="badges"><code class="num" title="rule number">C020</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**category code change outlives its group**

`\catcode` is local, so a change made inside a group is undone by the closing brace. One still in force at the end of the document was made at the outer level, and everything read after it is tokenized differently. Only a `\catcode` of the document is reported: a package's command that sets one (`\MakeShortVerb`) does what the document asked for.

Fix by wrapping the change in `{…}` or `\begingroup…\endgroup`, or by restoring the old value explicitly. `satex query catcodes` shows the current table.

See [The TeXbook, chapter 5](https://ctan.org/pkg/texbook).

### caused-library-error

<p class="badges"><code class="num" title="rule number">C007</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**package error caused by the document**

An engine error such as `Argument has an extra }` arises inside package code. The cause is the document's own call into that code. The finding sits at that call and names the package line where the error arose. An error a real run surely prints for that line (`Missing number`), and a runaway over the document's own unclosed argument, are `raised-error`'s instead: this rule shows the rest. Each call and error code is one finding, with a count when it repeats.

When satex had to approximate on the way, the error may not be TeX's: it is a precision note, not a finding. An exact error after such a one may be its echo, as TeX's recovery left a state that may not be TeX's. The finding is then a warning that names the earlier error.

See [The TeXbook, chapter 27](https://ctan.org/pkg/texbook).

### conflicting-bibliography-fields

<p class="badges"><code class="num" title="rule number">C069</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.6</span></p>

**fields that exclude each other**

Some fields say the same thing twice, and the reader takes one. A `.bst` checks its pairs itself (`either.or.check`): BibTeX warns `can't use both author and editor fields` for a `@book`, and `can't use both volume and number fields`. biber renames BibTeX's field names to biblatex's (`journal` to `journaltitle`): where an entry gives both, the old name is dropped. A `date` carries the year and the month: biber warns `Overwriting field 'year' with year value from field 'date'` where a `year` or `month` beside it says something else.

The pairs come from the style: the `.bst`'s checks, biblatex's source map.

Fix by keeping one. The quick fix deletes the field biber drops, safely where both say the same.

See [btxdoc § The entries](https://ctan.org/pkg/bibtex), [biblatex §2.2.5](https://ctan.org/pkg/biblatex).

### conflicting-color-definition

<p class="badges"><code class="num" title="rule number">C021</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**color name defined twice**

Two `\definecolor`-family calls store different colors under the same name. Only the last one is ever read back. Silent where the first is a package's: a default the document recolors on purpose.

Fix by giving the second color its own name, or by removing the earlier definition.

See [xcolor § 2.5](https://ctan.org/pkg/xcolor).

### count-mismatch

<p class="badges"><code class="num" title="rule number">C094</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**list has another number of items than its lead-in says**

`There are four reasons:` before a list of three items: an item was added or dropped, and the number in the sentence stayed.

The rule reads the words the run set before the colon that leads into a list, which is any environment with `\item`s. They hold one number word of `lints.count-mismatch.numbers`, with at most `lints.count-mismatch.words` (2) words between it and the colon. A word of `lints.count-mismatch.loose` beside the number leaves the count open (`two of these:`, `at least two reasons:`) or counts something else (`the two methods share:`, `step two:`). Only a list whose every item stands in its source and ran as often as the list is counted.

Fix by correcting the number, or the list.

### dead-link

<p class="badges"><code class="num" title="rule number">C075</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.8</span></p>

**link whose target is gone**

Asks the host of each link the document and its cited entries give, and the DOI resolver of each DOI. A link is dead where the host answers 404 or 410, or no such host exists. A DOI is dead where the resolver does not know it. A link that gives no answer in time, or one that says nothing of it (403, 503), is a note.

Off unless `lints.links.network` is on in the user's own config: a project's config cannot turn it on. Answers are kept for `lints.links.cache_days`. `satex lint` waits `lints.links.wait` seconds for them in all, an editor shows them at its next lint. `concurrency` and `host_interval_ms` bound the requests. Only a link written out in a file of the project is asked for, none that a macro makes, and none at all where the document reads a file outside the project that `foreign-read` reports: a request could carry what it holds.

### delimiter-not-followed

<p class="badges"><code class="num" title="rule number">C022</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 43">chktex 43</a> <span class="since" title="first release">since 0.2.0</span></p>

**\left or \right before a brace**

`\left`, `\right` and `\middle` scan a delimiter: one character with a `\delcode`, or one control sequence made by `\delimiter` ([tex.web § 1161](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22057)). A `{`, a `}` or a `$` is none of those, so TeX reports `Missing delimiter (. inserted)` and sets nothing.

The rule asks what each command means rather than matching its name, so it covers `\middle` and any `\let` alias, which chktex's name list does not.

Fix by writing `\{` and `\}` for brace delimiters, or `\left.` where no delimiter is wanted.

See [chktex 43](https://www.nongnu.org/chktex/), [tex.web § 1161](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L22057).

### duplicate-bibliography-entry

<p class="badges"><code class="num" title="rule number">C023</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**key declared twice**

Two `\bibitem`s with one key make LaTeX warn `Label … multiply defined` and every citation resolves to the later one. Two `.bib` entries with one key make BibTeX stop with `Repeated entry`.

Fix by renaming or deleting one of them.

### duplicate-bibliography-field

<p class="badges"><code class="num" title="rule number">C067</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.6</span></p>

**field given twice in one entry**

An entry that gives a field twice keeps one of the two. BibTeX reads the first and warns `I'm ignoring knuth84's extra "title" field`. biber reads the last and says nothing. A database moved between the two changes what is printed.

Fix by deleting one. The quick fix deletes the copy the chosen backend ignores, so the output stays the same.

### duplicate-bibliography-load

<p class="badges"><code class="num" title="rule number">C050</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**database loaded twice**

A `.bib` file named twice (`\bibliography{a,a}`, `\addbibresource` twice, or `\bibliography` and `\addbibresource` both) is loaded twice. BibTeX stops at the second name (`This database file appears more than once`) or at the second call (`Illegal, another \bibdata command`). biber warns about each duplicate key.

Fix by dropping the second load.

### duplicate-bibliography-work

<p class="badges"><code class="num" title="rule number">C051</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**one work under two keys**

Two entries with the same DOI, or the same title and no different years, are one work under two keys, in one database or in two. Citing both prints it twice in the bibliography.

Fix by merging them: the entry with more fields stays, gains the fields only the other has, and the citations of the other key cite the kept one.

### duplicate-label

<p class="badges"><code class="num" title="rule number">C024</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**label defined twice**

LaTeX warns `Label … multiply defined` and every reference resolves to the later one. Two labels in different arms of one conditional are in no run together and are fine. The finding stands at the innermost command of the document's text that writes the label: the `\begin` inside a `\sbox` argument, not the `\sbox`. Only the kernel's `\newlabel` (and zref's) warn: a name another package writes to the `.aux` file twice, such as a tikzmark, is not checked.

Fix by renaming one of them. The fix renames the later one and no reference: those that resolved to it then resolve to the first, so it needs a check.

See [source2e § ltxref.dtx](https://ctan.org/pkg/source2e).

### environment-mismatch

<p class="badges"><code class="num" title="rule number">C025</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 9, 10, 15">chktex 9, 10, 15</a> <span class="since" title="first release">since 0.1.0</span></p>

**wrong environment closed**

Environments nest like brackets: the name `\end` gives has to match the one `\begin` most recently opened. chktex tracks this as warnings 9 (`'%s' expected, found '%s'`), 10 (`Solo '%s' found`) and 15 (`No match found for '%s'`) for brackets and environments alike. satex only records `\begin`/`\end` occurrences, so this rule covers environments and not generic `{}`, `[]` or `()` nesting.

An error raised inside the environment before the `\end` may have ended it early, through TeX's recovery or the analysis's approximation of its input. The finding is then a note that names that error, as is one the analysis reached on only some of its paths.

LaTeX stops with `\begin{…} on input line … ended by \end{…}`, an error.

Fix by naming the environment that is actually open, or by closing the inner environments first.

See [chktex 9](https://www.nongnu.org/chktex/), [chktex 10](https://www.nongnu.org/chktex/), [chktex 15](https://www.nongnu.org/chktex/), [source2e § ltmiscen.dtx](https://ctan.org/pkg/source2e).

### expected-load

<p class="badges"><code class="num" title="rule number">C040</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**file read after what its code expects**

A package or class read on its own may need what another one defines, as a beamer theme needs beamer's commands. When `load.expect_detect` is on, SaTeX reads the file again after what its own code asks for: a class it tests for or names in an error it raises, the class of a command it tests or runs, or the packages of the commands it runs. Where it runs primitives that only another engine has, SaTeX uses that engine. A second reading counts only when it leaves fewer names undefined or fewer errors. That a class loads the file is no reason to read the file under it. Where several classes fit, the finding lists them.

Fix by naming what the file expects in `load.expect` or `engine`, or by loading it with `\RequirePackage` in the file itself.

### expl-syntax-left-on

<p class="badges"><code class="num" title="rule number">C026</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**ExplSyntaxOn never turned off**

With expl3 syntax on, spaces are ignored and `_` and `:` are letters, so ordinary text stops working.

Fix by adding `\ExplSyntaxOff` after the code that needs it.

See [source2e § ltfiles.dtx](https://ctan.org/pkg/source2e).

### expl3-constant-set

<p class="badges"><code class="num" title="rule number">C027</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**expl3 constant set again**

A `\c_…` variable is a constant ([interface3](https://ctan.org/pkg/l3kernel)): it is made once, by `\…_const:N…` or `\…_new:N`, and never set. The run tried to set this one again: a small integer is no register then, and TeX stops at it.

Fix by making it a variable (`\l_…` or `\g_…`) or by not changing it.

See [interface3 § Naming functions and variables](https://ctan.org/pkg/l3kernel).

### expl3-signature-mismatch

<p class="badges"><code class="num" title="rule number">C028</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**expl3 argument signature mismatch**

An expl3 name carries its signature after the colon ([interface3](https://ctan.org/pkg/expl3), "Naming conventions"): one letter per argument, `N` a single token, `n` a braced group.

What the function really consumes (the calls the run saw, or probe input for one the document defines) takes a different number of arguments, or an optional one or a star, which no expl3 signature has. A `\foo:nn{a}{b}` whose function takes one argument leaves the second for whatever follows.

Fix by renaming the function to the signature it has, or its parameter text.

See [interface3 § 1.1](https://ctan.org/pkg/l3kernel).

### figure-without-description

<p class="badges"><code class="num" title="rule number">C072</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.8</span></p>

**figure without a description**

ACM asks every figure for a description of what it shows, written with acmart's `\Description{…}`, and acmart warns `A possible image without description` at the end of a figure that has none. The rule reports where the run raised that warning, also for a figure without a graphic (a TikZ picture).

Fix by adding `\Description{…}` after the graphic, saying what it shows. Under tagging, also give the graphic `alt={…}`: the description does not reach the tagged PDF.

### graphic-without-alt

<p class="badges"><code class="num" title="rule number">C057</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.5</span></p>

**graphic without alternative text**

With tagging on, every `\includegraphics` becomes a `Figure` structure element, which needs alternative text (PDF/UA, ISO 14289-1 § 7.3). Without `alt=`, tagpdf warns and uses the file name instead, which a screen reader then reads out. A purely decorative graphic is marked `artifact` instead, and `actualtext=` stands for a graphic that shows text.

The rule reports where the run itself raised that warning. Without tagging LaTeX raises none, and neither for a graphic set while tagging is suspended (`\SuspendTagging`, `\tag_stop:`). A `tikzpicture` raises none either: by default latex-lab marks it as an artifact, which a screen reader skips (its text nodes stay tagged). Whether it carries meaning is for the author to say, with `[alt={…}]` or `[actualtext={…}]`. There is no automatic fix: only the author knows what the graphic shows. The image dialog has a field for it. Reported too is a `Figure` element of your own (`\tagstructbegin{tag=Figure}`) that reaches the PDF with neither text.

acmart's `\Description{…}` takes the text and drops it, so it never reaches the tagged PDF. In a figure with a `\Description`, the fix copies its text into `alt={…}`.

See [latex-lab § latex-lab-graphic](https://ctan.org/pkg/latex-lab), [Matterhorn Protocol § 13](https://pdfa.org/resource/the-matterhorn-protocol/).

### ignored-request

<p class="badges"><code class="num" title="rule number">C087</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**TeX ignores what the document asks for**

Some mistakes end in no error. LaTeX or a package only writes a warning, which is easy to miss in the log, and goes on without what was asked:

- `\documentclass[a4,twocolum]{article}`: no class or package reads these options (`Unused global option(s)`). Right is `a4paper,twocolumn`. - `\textbf{\textsc{Keeper}}` in Computer Modern: the font has no bold small caps, and the small caps are lost (`Font shape … undefined`). Latin Modern has none either, TeX Gyre Pagella does. - `\hypersetup{pdfusetitle}`: hyperref reads this option only while it loads. - `\draw (q) -- (a);` where the node `a` stands in another picture: without `remember picture` the line ends at a wrong place (`Returning node center`). - a `.sty` file whose `\ProvidesPackage` names another package.

A warning is reported where its text matches `lints.ignored-request.messages`. The rest of the log is left out: another run removes most of those warnings, or another rule reports them. A font is reported once, and not where the warning changes nothing to see: another code for the same bold (`b` for `bx`), or a symbol taken from another font.

Fix by correcting the option or the name, or by choosing a font that has the shape.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e), [source2e § ltfssbas.dtx](https://ctan.org/pkg/source2e).

### ignored-verbatim-tail

<p class="badges"><code class="num" title="rule number">C029</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 31">chktex 31</a> <span class="since" title="first release">since 0.2.0</span></p>

**text lost after verbatim end**

A verbatim environment that reads its body line by line throws away whatever follows `\end{…}` on the same line. `fancyvrb` does this and the kernel's `verbatim` does not, so chktex reports warning 31 for both.

satex reports only where the text was really lost. It knows which environments the run read verbatim, because opening one changed the category code of `\`, and reports the tail only where the run set none of it.

Fix by moving the text to the next line.

See [chktex 31](https://www.nongnu.org/chktex/).

### invalid-bibliography-field-value

<p class="badges"><code class="num" title="rule number">C068</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.6</span></p>

**value is not what the field takes**

A name list is names joined by `and`, each `First Last`, `Last, First` or `Last, Jr, First`. BibTeX warns `Too many commas in name` at a third comma and `has a comma at the end` at a closing one. An `and` at the start, at the end or twice in a row joins no name: BibTeX prints it as part of a name. biber drops a closing comma and an `and` at an edge, but skips the entry at a third comma, at two in a row and at an `and` between two names: its citations stay undefined, so that is an error. `others` stands for the rest only as the last name.

With biblatex a value must also fit the datatype the data model declares for its field. biber warns about a `date` it cannot read (`2001-05-21`, a `/` range, ISO 8601-2), about a `year` or `month` that is no number (`month = {jan}` in braces is a word, bare it is the month constant), and about an ISBN whose check digit fails. Under `--validate-datamodel` it also rejects an `integer` field that is no number (`volume = {IV}`), an ISSN or ISMN with a wrong check digit and a value outside its field's pattern: these are notes. A value with a macro or braces in it is not judged.

The quick fix drops stray `and`s and closing commas, and unbraces a month constant.

See [btxdoc § The entries](https://ctan.org/pkg/bibtex), [biblatex §2.3](https://ctan.org/pkg/biblatex).

### invalid-directive

<p class="badges"><code class="num" title="rule number">C046</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**unreadable satex directive**

A directive is a comment, so TeX skips it: `%\satex@assert{cond}`, `%\satex@assume{cond}` or `%\satex@configure{key=value, ...}`. A condition compares two TeX numbers (`\thepage < 5`, `\value{section} >= 2`) or two dimensions when one has a unit (`\wd0 <= 3cm`), with `<`, `<=`, `=` or `==`, `!=`, `>=` or `>`. It may also be a TeX conditional such as `\ifdefined\foo`. `and`, `or` and `not` combine tests. In a macro's argument, which TeX reads before the code ahead of it runs, a condition is not decided. `\the<counter>` is the counter's value, however `\pagenumbering` prints it.

See [Assertions](#assertions).

### lua-comment-eats-code

<p class="badges"><code class="num" title="rule number">C089</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="eng" title="only under luatex">luatex</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**Lua comment that hides the lines after it**

TeX reads the argument of `\directlua` first and makes a space of each line end. Lua then gets one line, and a `--` comment runs to the end of the whole chunk:

```latex
\directlua{
  -- the sum
  tex.sprint(3 + 4)
}
```

sets nothing and gives no error. Right is `--[[ the sum ]]`, or a TeX comment with `%`. The `luacode` environment of the luacode package keeps the line ends, and there `--` is fine.

See [luatex § directlua](https://ctan.org/pkg/luatex).

### malformed-bibliography-entry

<p class="badges"><code class="num" title="rule number">C066</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.6</span></p>

**entry breaks the database's grammar**

An entry is `@type{key, name = value, …}`. A value is a number, a constant, `{…}` or `"…"` with balanced braces, or several joined by `#`. Where an entry breaks this (a missing comma, a brace or quote that never closes, a `}` too many inside quotes), BibTeX says `I was expecting a `,' or a `}'` and skips the rest of the entry: the fields after the break are lost, and an unclosed brace swallows the entries that follow. biber stops with a syntax error. biber also wants the comma after the key: `@misc{key}` is an error to it, not to BibTeX.

Every entry of a loaded database is checked, cited or not. The message names the line where the reader gives up, which may be after the slip.

Fix by repairing the entry. The quick fix adds the comma a field lacks before it, and the one after a lone key.

### malformed-doi

<p class="badges"><code class="num" title="rule number">C073</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.8</span></p>

**DOI that is no DOI, or not bare**

A DOI is `10.`, a registrant code of four to nine digits, `/` and a suffix without spaces: `10.1000/xyz123`. A `doi` field and `\doi` take it bare. The style puts the resolver in front: biblatex prints `https://doi.org/` and the field. A field that holds a link (`https://doi.org/10.1000/xyz`), a `doi:` prefix or an escaped slash (`10.1000%2Fxyz`) becomes a link that leads nowhere.

Fix by writing the DOI bare. The quick fix does so, keeping its case: DOIs ignore it. It changes what is printed.

See [biblatex §2.2.2](https://ctan.org/pkg/biblatex).

### malformed-url

<p class="badges"><code class="num" title="rule number">C074</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.8</span></p>

**URL that does not link where it reads**

A link needs a scheme: hyperref makes `www.example.org` a link to a file of that name. It has no spaces, a host after `//`, and a `%` only before two hex digits. A `url` field is verbatim, and so is `\url` without hyperref: a `\_` stays in it as a backslash. Inside another command's argument TeX has read the URL before `\url` sees it: there `%` starts a comment and `#` is a parameter, so they need `\%` and `\#`.

Fix by correcting the URL.

See [hyperref §4.1](https://ctan.org/pkg/hyperref), [biblatex §2.2.2](https://ctan.org/pkg/biblatex).

### math-mode-mismatch

<p class="badges"><code class="num" title="rule number">C041</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 49">chktex 49</a> <span class="since" title="first release">since 0.2.0</span></p>

**math delimiter in the wrong mode**

LaTeX's four math delimiters each test the mode before they act. `\(` and `\[` require that math is off, while `\)` requires inner math and `\]` display math. Where the test fails they call `\@badmath`, which reports `Bad math environment delimiter` ([source2e](https://ctan.org/pkg/source2e), ltmath.dtx).

The rule reads the mode each one really ran in, so it sees a `\(` nested in a `$ … $` and a delimiter reached through a macro, where chktex follows the source and misses both.

Fix by pairing each delimiter with its own partner.

See [chktex 49](https://www.nongnu.org/chktex/), [source2e § ltmath.dtx](https://ctan.org/pkg/source2e).

### math-script-braces

<p class="badges"><code class="num" title="rule number">C030</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 3, 25">chktex 3, 25</a> <span class="since" title="first release">since 0.2.0</span></p>

**script needs braces**

`^` and `_` attach the single next token to the atom before them ([The TeXbook, chapter 16](https://ctan.org/pkg/texbook)). `x^12` sets the exponent 1 and then a 2 of its own size, and `(a+b)^2` puts the exponent on the closing parenthesis alone. That last one is the usual notation and looks as meant, so it is only a note. Letters (`x_ij`) are a note too, as `x_i j` may be meant. `H_2O` and `x^2y` are not reported.

The rule reads the source with TeX's tokenizer where the run really was in math mode, so a `^` under another catcode regime is not one, and `\left( … \right)^2` is one atom the script attaches to.

Fix by putting the script between `{` and `}`. That sets another formula, so the fix is an unsafe one.

See [chktex 3](https://www.nongnu.org/chktex/), [chktex 25](https://www.nongnu.org/chktex/), [The TeXbook, chapter 16](https://ctan.org/pkg/texbook).

### math-still-open

<p class="badges"><code class="num" title="rule number">C008</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 16">chktex 16</a> <span class="since" title="first release">since 0.2.0</span></p>

**math mode left open**

A `$` that is never closed leaves TeX in math mode. The next `\par` makes TeX report `Missing $ inserted` and close the formula itself ([tex.web § 1047](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20410) `insert_dollar_sign`), and everything up to there is set as mathematics.

The rule reports what the interpreter already saw: the `missing-dollar` diagnostic it raised, or, where no `\par` followed, a last character still carrying a math mode (unless a limit stopped the run before the text's end). It reports one finding per paragraph, never both.

Fix by closing the formula.

See [chktex 16](https://www.nongnu.org/chktex/), [tex.web § 1047](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20410).

### metadata-after-class

<p class="badges"><code class="num" title="rule number">C055</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**DocumentMetadata after documentclass**

`\DocumentMetadata` sets up the PDF management and tagging code before anything else is loaded, so it has to be the first command of the document. After `\documentclass` it raises an error, and none of its keys take effect: no tagging, no PDF standard, no language. A second call after a first one before the class is fine: it only sets more keys.

Fix by moving the call above `\documentclass`.

See [latex-lab § documentmetadata-support](https://ctan.org/pkg/latex-lab).

### missing-anchor

<p class="badges"><code class="num" title="rule number">C088</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**link to a place the PDF does not have**

`\hyperlink{atlas}{…}` jumps to the place `\hypertarget{atlas}{…}` names. Without such a place TeX only logs `name{atlas} has been referenced but does not exist` and the link leads to the first page.

The rule compares the name of each link the run made, by `\hyperlink` or by a command of your own, with every place it made, those of headings, equations and frames too. A name that a package builds is left alone. It reports nothing where the document writes the same name as another argument or key value (`label=atlas`), or where the run did not read everything. XeTeX's links are not checked.

Fix by adding the `\hypertarget`, or by correcting the name. A label is linked with `\hyperref[⟨label⟩]{…}`.

See [hyperref § 6](https://ctan.org/pkg/hyperref).

### missing-bibliography

<p class="badges"><code class="num" title="rule number">C065</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**citations without a bibliography**

The document cites, but no `\bibliography`, `\addbibresource` or `thebibliography` says where the entries stand: every citation prints `?`, and BibTeX stops with `I found no \bibdata command`. With biblatex a document can name its databases and lack the `\printbibliography` that prints the list: its citations point at nothing. Styles that cite a work in full (`verbose`) and `\fullcite` need no list.

The quick fix names the `.bib` files beside the main file: with biblatex `\addbibresource` in the preamble and `\printbibliography` at the end, else `\bibliography` at the end, after a `\bibliographystyle` where no class or package chooses one (`bib.style` in `satex.yaml`).

### missing-bibliography-style

<p class="badges"><code class="num" title="rule number">C086</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**bibliography without a style**

`\bibliography` hands the databases to BibTeX, which also wants a style: without `\bibliographystyle`, here or in a package or class, it stops with `I found no \bibstyle command`. biblatex takes its style as an option.

The quick fix writes `\bibliographystyle` (`bib.style` in `satex.yaml`, by default `plain`) before `\bibliography`.

### missing-character

<p class="badges"><code class="num" title="rule number">C084</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**character the font does not have**

A character the current font has no glyph for is dropped: TeX sets nothing, adds no space and only writes `Missing character: There is no ^^c3 in font cmr10!` to the log, where `\tracinglostchars` asks for it ([tex.web § 1036](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20193)). The text then lacks the letter, as `Gre` for `Grüße` written in UTF-8 in plain TeX, whose 8-bit fonts read each byte of a UTF-8 character as a character of its own.

The same holds for the OpenType fonts of XeTeX and LuaTeX: Latin Modern, their default, has no Greek, Hebrew or Chinese letters, and `μέθοδος` leaves a gap.

The rule reads the font's TFM metrics or the character map in the font file. It reports a character only where the font is known and really lacks it. Characters missing one after another in one font, with only spaces between them, are one finding: it names the first and the last place and how many the document wrote. Math fonts, variable fonts and fonts satex cannot find are not checked.

`\nullfont` has no character at all. It is the font in force until one is chosen, so text above `\documentclass` is lost as a whole.

Fix by choosing a font encoding or an input encoding that has the character (`\usepackage[T1]{fontenc}`, `\usepackage[utf8]{inputenc}`), or a font that has it (`\newfontfamily\greekfont{…}` of fontspec, `\babelfont`).

See [tex.web § 1036](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L20193).

### missing-database

<p class="badges"><code class="num" title="rule number">C085</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**bibliography database not found**

`\bibliography` or `\addbibresource` names a `.bib` file that is neither in the project nor in the installation: BibTeX stops with `I couldn't open database file`, biber with `Cannot find`, and its citations print `?`.

BibTeX adds `.bib` to the name. biber opens the name as `\addbibresource` gives it, so `\addbibresource{refs}` does not find `refs.bib`.

Fix by correcting the name, or by adding the file.

### missing-dependency

<p class="badges"><code class="num" title="rule number">C031</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.1.0</span></p>

**package missing from the dependency file**

depp names the TeX Live package of every file a run reads by where it sits in the tree (`tex/⟨format⟩/⟨package⟩/`) and writes them to `DEPENDS.txt`. The project's dependency file lacks one of them, so an installation made from it (a minimal Docker image, a `texlive.withPackages`) cannot build the document.

Fix by adding the package to the dependency file, or by rerunning depp.

### missing-end

<p class="badges"><code class="num" title="rule number">C047</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.0</span></p>

**document has no end**

Every path of the run reads the document to its end without meeting TeX's `\end`: plain TeX's `\bye`, or LaTeX's `\end{document}`. TeX then stops with `*** (job aborted, no legal \end found)` and writes no last page. A file that is no document of its own (a chapter `\input` by another) ends this way by design and is not reported.

Fix by ending the document with `\bye` (plain TeX) or `\end{document}` (LaTeX).

See [The TeXbook, chapter 23](https://ctan.org/pkg/texbook).

### missing-graphic

<p class="badges"><code class="num" title="rule number">C009</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**image missing for this output**

`\includegraphics` names a file that graphicx cannot find, with any extension in `\Gin@extensions`, beside the document or on `\graphicspath`. Which extensions count is the driver's (pdftex.def, dvips.def, xetex.def), so it follows the output.

Fix by adding the file, or by producing the format the driver reads.

See [graphics § 4.4](https://ctan.org/pkg/graphics).

### misspelled-magic-comment

<p class="badges"><code class="num" title="rule number">C063</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**misspelled magic comment**

Editors and satex read `% !TeX program = …`, `% !TeX root = …` and their kin before the run: the engine, the root file, the encoding. A typo in the head or the key (`% !rex program`, `% !TeX progam`) turns the line into a plain comment, so the document builds with another engine or root than you meant.

The rule reports a comment that is one or two letters away from a known head (`magic.prefixes`) or key. Fix by writing the head or key as it should be.

### new-redefines

<p class="badges"><code class="num" title="rule number">C010</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**declaration redefines a command**

A LaTeX `\new…` command declares a fresh name, and some do not check that it is: `\newif\begin` makes `\begin` a conditional (and defines `\gintrue` and `\ginfalse` from what follows its first two letters), `\newcount` and `\newtoks` overwrite whatever the name meant. Every later use of the name then does something else, and the error a run reports is somewhere after it, often far away. Reported where the document's own `\new…` call made the definition of a name its own files spell.

Fix by giving the declaration the name it was meant to have (a conditional's name begins with `if`), or by declaring the argument it lacks.

See [source2e § ltdefns.dtx](https://ctan.org/pkg/source2e).

### not-defined

<p class="badges"><code class="num" title="rule number">C011</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**renewing an undefined command**

`\renewcommand` requires an existing definition and raises `Undefined control sequence`.

Fix with `\newcommand`, or load the package that was supposed to define it. `\RenewDocumentCommand` leaves the name undefined, so its fix needs a review.

See [source2e § ltdefns.dtx](https://ctan.org/pkg/source2e).

### open-at-end

<p class="badges"><code class="num" title="rule number">C082</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**group or conditional still open at the end**

TeX's `\end` meets a group or a conditional that never closed. TeX notes it in the log, `(\end occurred inside a group at level 1)` or `(\end occurred when \iftrue on line 3 was incomplete)`, and ends the job anyway: it is no error, but a `{` or `\begingroup` without its end, or an `\if` without its `\fi`, is likely a mistake. Each finding stands at the text that opened the level, the document's call where a macro opened it. Macro sets that leave a switch open on purpose (WEB's `\ifon`) get the note too.

Fix by closing the group or the conditional before the end.

See [The TeXbook, chapter 23](https://ctan.org/pkg/texbook).

### option-clash

<p class="badges"><code class="num" title="rule number">C012</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**package loaded with clashing options**

LaTeX loads a package once. A second `\usepackage` with options the first one did not have raises `Option clash for package`.

Fix by giving all the options to the first load, or by using `\PassOptionsToPackage` before it.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### package-after-preamble

<p class="badges"><code class="num" title="rule number">P001</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**package loaded after the preamble**

`\usepackage` belongs in the preamble. After `\begin{document}` LaTeX stops with `Can be used only in preamble` and the package cannot set anything up.

Fix by moving the load into the preamble.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### package-call-error

<p class="badges"><code class="num" title="rule number">C064</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.5</span></p>

**a package command fails on some call**

When you analyze a package or class itself, satex calls each command it defines once, the way a static analyzer checks a function: every mandatory argument holds unknown text and optional ones are left out. A TeX error that call raises (an undefined command, a missing number, a runaway argument) is one some document using the package will meet.

The rule reports it at the definition, with TeX's message. Unknown text over-approximates every argument, so the error may need a particular argument: check what the command does with it.

### package-load-order

<p class="badges"><code class="num" title="rule number">C061</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**package overrides an earlier one**

A package loaded later redefines a command an earlier package made, and the document uses that command. The later definition wins, often by accident. The finding names the command and both packages, as the run saw them. A command the document defines itself, or one the later package gives the same meaning again, is none.

Where a run of the document's packages in the other order leaves the earlier version in force, with no new error or warning, the finding says so. The fix then moves the later `\usepackage` above the earlier one. The rule stays quiet where the later package names the earlier one in its own file: it adapts it on purpose, often after `\@ifpackageloaded`.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### pdf-string-drops

<p class="badges"><code class="num" title="rule number">C076</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.10</span></p>

**bookmark loses part of a heading**

hyperref turns a heading, a `\title` or a `pdftitle` into PDF text (the bookmarks, the document's title) with `\pdfstringdef`. It keeps letters and what expands to letters. Math, `\\`, colors, boxes and most other commands have no PDF text: hyperref drops them with `Token not allowed in a PDF string` and the bookmark reads differently from the heading.

satex runs hyperref's own code, so it reports exactly what the build drops, at the heading that holds it.

Fix with `\texorpdfstring{⟨TeX⟩}{⟨plain text⟩}`: the heading typesets the first argument, the bookmark gets the second, e.g. `\section{The \texorpdfstring{$\alpha$}{α} case}`.

### pdfua-without-title

<p class="badges"><code class="num" title="rule number">C058</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.5</span></p>

**PDF/UA without a title**

PDF/UA requires a document title in the XMP metadata (`dc:title`), shown by the viewer in place of the file name. pdfmanagement writes it from the document property `hyperref/pdftitle`. With tagging on, latex-lab's title code fills that property from `\title{…}`. Without it, only `\hypersetup{pdftitle={…}}` does. The run ended with the property empty.

Fix with `\title{…}` under tagging, or `\hypersetup{pdftitle={…}}`, also where the document defines a `\title` of its own.

See [Matterhorn Protocol § 06](https://pdfa.org/resource/the-matterhorn-protocol/), [latex-lab § latex-lab-title](https://ctan.org/pkg/latex-lab).

### printed-no-value

<p class="badges"><code class="num" title="rule number">C091</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**the page shows -NoValue-**

An optional argument of type `o` or `d` that a call leaves out holds the marker `-NoValue-` ([usrguide, "Commands and environments with special arguments"](https://ctan.org/pkg/usrguide)). A command that prints the argument without a test prints the marker. LaTeX says nothing.

Reported is the marker in the typeset text. Typed out, or shown as code, it is meant.

Fix by testing the argument with `\IfNoValueTF{#1}{…}{…}` or by giving it a default: `O{…}` in place of `o`.

See [source2e § ltcmd.dtx](https://ctan.org/pkg/source2e).

### raised-error

<p class="badges"><code class="num" title="rule number">C013</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**TeX error in the document**

Running the document reaches `\errmessage`, which every LaTeX error (`\PackageError`, `\msg_error:nn`, the kernel's own) ends in: a real run stops there. A more specific rule that explains the same error reports it instead. An error reached only on a path satex could not decide, or after it lost track of the mode, is not one a real run need reach, and is not reported. A runaway in package code over an argument the document leaves open is the document's error too: it is shown at the call that opens it.

The common errors come with a fix read off the source. Safe ones write out what TeX's recovery does: a `}` that closes no group is deleted, a `\\` with no line to end, a bare length gets its `pt`, `\csname` its `\endcsname` before the first command that does not expand. The others guess the intent and need a review: an argument that never closes is closed at the end of its line (or of its paragraph, offered too), a math-only token is set as a formula, an `&` past the last column repeats the last column of the table's preamble, an `&` in text becomes `\&`, text before a `\begin{document}` the file lacks gets one, `\item` outside a list gets an `itemize`, a second script of one kind on a nucleus braces the first scripted nucleus (`{x^2}^3`). A package's own order check (`cleveref must be loaded after hyperref`) moves its load there (safe). A `{` still open at `\right` is closed right before it (safe), at `\end` too (a review).

### reference-name-mismatch

<p class="badges"><code class="num" title="rule number">C054</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.4</span></p>

**name does not match the label**

`Subsection~\ref{sec:a}` or `Chapter~\ref{sec:a}` for a section, or `Figure~\ref{tab:b}`, names the wrong kind of thing. The general word for a deeper unit is fine (a subsection is a section), and so is `Appendix` for a section or chapter. Names come from the counter, `\<counter>name` (babel) and cleveref.

Fix by writing the label's own name, or `\Cref`.

See [cleveref § 2](https://ctan.org/pkg/cleveref).

### tagging-incompatible-package

<p class="badges"><code class="num" title="rule number">C056</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.5</span></p>

**package incompatible with tagging**

The LaTeX tagging project keeps a status for each package and class, and TeX Live ships it as `latex-tagging-status.ltx` (what `\DocumentMetadata{check-tagging-status}` reports from). satex runs that file and looks up every file the run loaded. A file marked *currently incompatible* or *no support* breaks the structure tree or the tagged content in ways the run does not report: the PDF may fail validation, or read wrongly in a screen reader.

Fix by replacing the package (the status page names alternatives), or by switching tagging off until it is supported.

See [LaTeX tagging project § tagging-status](https://latex3.github.io/tagging-project/).

### tagging-unsupported-engine

<p class="badges"><code class="num" title="rule number">C060</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="eng" title="only under xetex, tex">xetex, tex</span> <span class="since" title="first release">since 0.2.5</span></p>

**engine does not support tagging**

The tagging code supports pdfLaTeX and LuaLaTeX. Under XeLaTeX (and other DVI-based routes) tagpdf cannot mark interword spaces as real space characters, so text extracted from the PDF runs together, and the structure code is not tested there.

Fix by compiling with LuaLaTeX, which the tagging project recommends, or pdfLaTeX.

See [LaTeX tagging project § usage-instructions](https://latex3.github.io/tagging-project/).

### tagging-without-language

<p class="badges"><code class="num" title="rule number">C059</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-safe" title="safe: the fix keeps the document's meaning, --fix applies it">S</span> <span class="since" title="first release">since 0.2.5</span></p>

**tagging without a language**

A tagged PDF names its natural language in the catalog's `/Lang`, which screen readers use to pick a voice (PDF/UA, ISO 14289-1 § 7.2). `\DocumentMetadata{lang=…}` sets it. Without the key, LaTeX guesses at `\begin{document}` from babel's main language, or `en` without babel, and warns (`lang-missing`). The guess is wrong for a document in another language that does not load babel.

The fix writes the language LaTeX guessed, which changes nothing in the PDF and silences the warning: check that it is the right one.

See [Matterhorn Protocol § 11](https://pdfa.org/resource/the-matterhorn-protocol/), [latex-lab § documentmetadata-support](https://ctan.org/pkg/latex-lab).

### texlive-compat

<p class="badges"><code class="num" title="rule number">C079</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**not in every TeX Live release supported**

The document uses a command, environment, key, package, option, package date or rollback that a TeX Live release in the supported range does not have: `\NewDocumentCommand` needs `xparse` before the LaTeX kernel of 2020-10-01, and `\usepackage{p}[2022/01/01]` fails with every release that ships an older `p`. The range is `texlive: {min: 2020, max: latest}` or `texlive: {years: [2019, 2025]}` in `satex.yaml`, or `lint --texlive 2020..`. Without one the rule is off. `satex query compat` prints the whole table.

The answers come from the TeX Live version database (`satex cache tlver`), which records what each release's files define. A release the database cannot answer for is reported once as unverified, never as fine. The rule skips what the document defines itself, names its text does not spell (a listing's letters, font names), loads the kernel makes for it, and what it uses under a version test such as `\IfFormatAtLeastTF`, which picks the code for each release itself. Of a package or class it also asks the names its text spells in code the run did not execute, such as the body of a command no one calls, and reports those only where one release has the name and another lacks it. Without a database, or without data for a release asked for, it says so. It checks the files the run read: a release that loads a command through other files than this one is outside its view.

Fix by loading the package that provides the command in the older releases, guarding the use with `\IfFormatAtLeastTF`, or raising `texlive.min`.

See [LaTeX News § issues 31–42](https://www.latex-project.org/news/latex2e-news/).

### texlive-name-clash

<p class="badges"><code class="num" title="rule number">C081</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**a name other TeX Live packages define too**

The package or class under analysis defines a name that other files of TeX Live define as well, so a document loading both gets only one of the two meanings. It is an error when one side refuses a defined name: the second `\newcommand\openbox` stops with `Command \openbox already defined`. It is a warning when both overwrite or keep (`\def`, `\providecommand`): the file loaded last wins, silently. The finding names the files most often loaded first. Only names the package makes on its own path, new to the run, count.

The answers come from the TeX Live version database (`satex cache tlver`), over the releases `texlive` selects, else over all it holds. Without a database the rule says so once. A release whose extraction did not settle every file is named: a file the database lacks may define the name too.

Fix by renaming the command with a prefix of the package, or by defining it only where the other package is absent.

### text-after-end

<p class="badges"><code class="num" title="rule number">C093</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**text after the document's end**

`\end{document}` ends the run: LaTeX reads nothing after it and says nothing about it, so a section or a sentence written there is not in the PDF.

Fix by moving the text above `\end{document}`, or by removing it.

### unbalanced-brackets

<p class="badges"><code class="num" title="rule number">C032</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 17">chktex 17</a> <span class="since" title="first release">since 0.2.0</span></p>

**unbalanced brackets**

TeX gives `(`, `)`, `[` and `]` no meaning of their own, but a document uses them for structure, so a count that does not match lost a bracket (chktex 17).

This rule counts the brackets the run really set, so one a macro produced counts and one a macro read as an argument does not. A bracket in math is a delimiter, and one read verbatim is program text. Labels that count on (`1) … 2)`, `a) … b)`) need no opening bracket. The finding points at the first bracket left over.

Fix by adding the bracket that is missing.

See [chktex 17](https://www.nongnu.org/chktex/), [The TeXbook, chapter 2](https://ctan.org/pkg/texbook).

### unbalanced-color-stack

<p class="badges"><code class="num" title="rule number">C033</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> <span class="since" title="first release">since 0.2.0</span></p>

**unbalanced color stack**

`\pdfcolorstack⟨stack⟩ push` and `pop` nest like `q`/`Q` in the page's own content stream ([pdfTeX manual, § 4.19](https://ctan.org/pkg/pdftex)): a viewer that reads the stack back after the page still expects it empty. A stack number the run could not decide is left out, since satex would otherwise be guessing which stack a push or pop belongs to.

Fix by balancing every push with a pop in the same group.

See [pdftex § 4.19](https://ctan.org/pkg/pdftex).

### unbalanced-pdf-content

<p class="badges"><code class="num" title="rule number">C034</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="eng" title="only under pdftex, luatex, xetex">pdftex, luatex, xetex</span> <span class="since" title="first release">since 0.1.0</span></p>

**unclosed PDF literal**

`\pdfliteral` and `\special{pdf:…}` (what ocgx2, ocg-p and pdfbase use to write raw PDF) drop `q`/`Q` and `BMC`/`BDC`/`EMC` straight into the page's content stream. `q`/`Q` save and restore the graphics state: color, line width, the current transform. `BMC`/`BDC`/`EMC` bracket marked content, an optional content group among them. Both have to nest within the page ([PDF 32000, §§ 8.4.2, 14.6](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf)). One left open leaks its state into everything typeset after it. A viewer may also just reject the page.

satex does not break pages into content streams itself, so it checks the order the run executes the literals in.

Fix by closing what is opened in the same group, or by putting the literals that open and close it in one environment.

See [PDF 32000 § 8.4.2](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf), [PDF 32000 § 14.6](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf).

### undefined-bibliography-string

<p class="badges"><code class="num" title="rule number">C053</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**undefined @string constant**

A bare word in a field value is a constant: an `@string` of the databases, or one the style predefines (`jan`). Any other is undefined: BibTeX warns `I don't have a string` and writes nothing for it.

Fix by defining the constant, or by writing the value in braces.

See [btxdoc § 2.1](https://ctan.org/pkg/bibtex).

### undefined-citation

<p class="badges"><code class="num" title="rule number">C035</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**citation key not in the bibliography**

No `\bibitem` and no entry of the `.bib` databases `\bibliography` names declares this key, so LaTeX prints `?` and warns `Citation … undefined`. Citations are observed rather than listed: a citation command writes its key to the `.aux` for the bibliography program (`\citation{⟨key⟩}`) and reads the name the entry defines when the file is read back (`\b@⟨key⟩`). Any line written so is a citation. Without any bibliography every citation is undefined. Nothing is reported while a named database cannot be found, and only a note while a file of the document was not read or a database's name or text is not known.

BibTeX takes `Knot` and `knot` for one key, stops at the second spelling with `Case mismatch error between cite keys` and leaves it undefined.

Fix by adding the entry, or by correcting the key. The quick fix respells a key near a declared one's, else adds a stub entry to the first database, to fill in.

See [source2e § ltbibl.dtx](https://ctan.org/pkg/source2e).

### undefined-color

<p class="badges"><code class="num" title="rule number">C014</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**color used before it is defined**

xcolor reaches every color through `\color@⟨name⟩` ([xcolor § 2.5](https://ctan.org/pkg/xcolor)). A name the run never defined there raises `Undefined color` when xcolor itself looks it up. The rule reads the same lookup the run made: a name a `\color`, `\textcolor` or `\colorlet` reached while nothing had defined it.

Fix by defining the color first, or by correcting its name.

See [xcolor § 2.5](https://ctan.org/pkg/xcolor).

### undefined-control-sequence

<p class="badges"><code class="num" title="rule number">C015</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**undefined command**

The name has no meaning at the point it is used, so a real run would stop with `Undefined control sequence`. When the message says "not on every path", the definition sits in a conditional arm that this use does not depend on.

Fix by loading the package that provides it, defining it before the use, or correcting the spelling.

See [The TeXbook, chapter 27](https://ctan.org/pkg/texbook).

### undefined-cref-format

<p class="badges"><code class="num" title="rule number">C048</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**cleveref has no name for this label**

cleveref prints a reference with the format of the label's type: `\cref` the `cref` one, `\Cref` the `Cref` one, `\crefrange` the range ones. `\crefname` makes them all. cleveref names the common types itself, and a theorem's from its heading, but a counter of the document's own (a `\newcounter` stepped with `\refstepcounter`) has none. The reference then prints `?? 1`, and cleveref warns that the `cref` reference format for label type `task` is undefined.

The finding is that warning, raised by cleveref's own code in the run, at the first reference of each type. Where it was raised on only some paths of the analysis, or after code the run could not follow, it is a hint.

Fix by naming the type after `\usepackage{cleveref}`: `\crefname{task}{task}{tasks}`.

See [cleveref § 8.1.2](https://ctan.org/pkg/cleveref).

### undefined-environment

<p class="badges"><code class="num" title="rule number">C016</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**undefined environment**

`\begin{name}` expands `\name`, and nothing defines it. A real run reports `Environment name undefined`.

Fix by loading the package that provides the environment or by defining it with `\newenvironment{name}{…}{…}`.

See [source2e § ltmiscen.dtx](https://ctan.org/pkg/source2e).

### undefined-glossary-entry

<p class="badges"><code class="num" title="rule number">C017</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**glossary entry never declared**

`\gls` and its relatives name an entry that no `\newglossaryentry`, `\newacronym`, `\acro` or `\DeclareAcronym` declares. A real run stops with `Glossary entry ... has not been defined`.

Fix by declaring the entry, or by correcting the key.

See [glossaries § Defining glossary entries](https://ctan.org/pkg/glossaries).

### undefined-optional-content

<p class="badges"><code class="num" title="rule number">C036</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**unknown optional content group**

`/OC /name BDC` refers to `/name` in the page's `/Properties` resources, which maps it to an optional content group ([PDF 32000, § 8.11.3.2](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf)). A name that no `\pdfpageresources`, `\pdfobj` or `pdf:` object mentions is unknown to the viewer, and the content is shown or hidden at its whim. The rule is silent while the run observed no such resources at all.

Fix by declaring the group, or by correcting the name.

See [PDF 32000 § 8.11.3.2](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf).

### undefined-reference

<p class="badges"><code class="num" title="rule number">C037</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**reference to an undefined label**

No `\label` in the document or its inputs declares this key, so the reference prints `??`. When the run left a project file unread, the label may stand there: the finding is then a precision note.

A key whose only `\label` stands in one arm of a conditional the run could not decide is a possible finding: TeX prints `??` where it takes the other arm.

Fix by adding the `\label`, or by correcting the key: a key near a known label's is offered respelled.

See [source2e § ltxref.dtx](https://ctan.org/pkg/source2e).

### unescaped-percent

<p class="badges"><code class="num" title="rule number">C080</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.11</span></p>

**percent sign starts a comment**

`%` starts a comment, so `The rate rose by 50% in our tests.` sets `The rate rose by 50` and drops the rest of the line without a word from TeX.

The rule reports a `%` right after a digit the run set as text, with more on the line after it, or one that takes the `}` of an argument TeX then never finds the end of (`\footnote{up by 12% over 2019.}`). A `%` after a command, a brace or a space, at the start of a line, or after a number TeX read as a value (`\penalty 100% note`) is a comment as meant.

Fix by writing `\%`.

See [The TeXbook, chapter 7](https://ctan.org/pkg/texbook).

### unguarded-recursion

<p class="badges"><code class="num" title="rule number">C018</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.1.0</span></p>

**recursion that never stops**

The run saw the macro's expansion reach the macro again, could not see the recursion end, and found no conditional (no `\if…`, `\else` or `\fi`) to end it, in any macro of the cycle or in one their replacement texts name. A macro nothing expands is judged by the names its replacement text holds, and it calls a name only where the name stands to be expanded: not inside braces, not as the target of a definition or after `\string`, and not as a quark (`\def\q{\q}`, compared and never expanded). A real run expands until TeX runs out of memory: `TeX capacity exceeded, sorry [main memory size]`.

A loop with a test is reported too, where it comes back to the state it was in: `\loop\ifnum\n<5 \repeat` never changes `\n`. It is an error where TeX surely runs it, and a warning where only some runs do.

Fix by adding the test that stops it, or by removing the self-reference.

### uninstalled-package

<p class="badges"><code class="num" title="rule number">C038</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**package not installed**

The file was not found in any tree the run searched, and the distribution's package manager names a package that ships it. The load is therefore no typo: the package is only missing from this machine, where LaTeX stops at it (an error wherever the whole installation is known). A LaTeX package and the package that carries it often differ in name, so the finding names both.

Fix by running the command the finding gives, or `satex install`, which never runs as part of `lint --fix`. The question is off by default because it reads the package repository: turn on `plugins.packages` in `satex.yaml`. A package that SaTeX downloaded for itself (`texmf.missing`) is always reported, as LaTeX does not see it.

See [TeX Live manual § tlmgr](https://tug.org/texlive/doc.html), [MiKTeX manual § miktex packages](https://docs.miktex.org/manual/).

### unintended-escape

<p class="badges"><code class="num" title="rule number">C042</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 21">chktex 21</a> <span class="since" title="first release">since 0.2.0</span></p>

**command followed by escaped punctuation**

`\TeX\. Right?` does not set `TeX. Right?`. `\.` is the dot accent, so it takes the `R` and sets `TeXṘight?` (chktex 21).

The rule looks for a control word followed with nothing between by `\.`, `\,`, `\;`, `\:`, `\!` or `\?`, where a space and a word follow. It stays quiet in math mode, where `\,` is a thin space, inside a body the run read verbatim, and where the run really did set that mark there.

Fix by removing the backslash.

See [chktex 21](https://www.nongnu.org/chktex/), [The TeXbook, chapter 9](https://ctan.org/pkg/texbook).

### unknown-bibliography-entry-type

<p class="badges"><code class="num" title="rule number">C070</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.6</span></p>

**entry type the style does not define**

A `.bst` defines a function per entry type. For any other type BibTeX warns `entry type for "key" isn't style-file defined` and formats the entry with the style's fallback, if it has one. The standard styles know no `@online`. biblatex's data model declares its types, and biber reads some BibTeX types as one of them (`@phdthesis` as `@thesis`): any other becomes a `@misc`, with a warning under `--validate-datamodel`.

Fix by using a type of the style.

See [btxdoc § Entry types](https://ctan.org/pkg/bibtex), [biblatex §2.1](https://ctan.org/pkg/biblatex).

### unknown-code-language

<p class="badges"><code class="num" title="rule number">C049</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.0</span></p>

**unknown listings language**

listings finds a language through the driver `\lstlang@⟨language⟩$⟨dialect⟩`, which `\lstdefinelanguage` defines and the language files (`\lstlanguagefiles`, `lstlang1.sty` and its siblings) declare. A name none of them defines raises `Couldn't load requested language`, and the listing is typeset without highlighting.

The rule reads the keys whose values the run formed such a driver from (`language=`), and checks every value of those keys against the run's definitions and the declarations of the language files. Where the run did not know the list of language files, the finding is a note.

Fix by correcting the name, or by defining the language with `\lstdefinelanguage`.

### unknown-package-name

<p class="badges"><code class="num" title="rule number">C062</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.5</span></p>

**package name misspelled**

No file of this name is installed, and an installed package has a name a letter or two away. The load is then most likely a typo, and LaTeX stops with `File … not found`: an error wherever the whole installation is known. A name the package manager can install is `uninstalled-package` instead, and a name with no close match stays `unresolved-file`.

Fix by loading the installed package the finding names.

See [source2e § ltclass.dtx](https://ctan.org/pkg/source2e).

### unnumbered-label

<p class="badges"><code class="num" title="rule number">C077</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**label records no number of its own**

`\label` records the number the last numbered thing set (`\@currentlabel`). A `\label` before the `\caption` of its float records what was numbered before the float: the section, or nothing at all. `\ref` then prints the number of the section, or an empty text, and TeX says nothing.

```latex
\begin{figure}
  \label{fig:oven}      % wrong: the number of the section
  \caption{The oven.}
  \label{fig:oven}      % right: the number of the figure
\end{figure}
```

A finding needs a reference that prints the number (`\ref`, `\eqref`, `\cref`). `\pageref` and `\nameref` alone are fine. Then either the number, as `\ref` reads it back on every path, is empty, or it is the one of another counter than the thing the label stands at:

* a float whose `\caption` follows the label * a float, theorem, footnote or a command of your own right before the label, which numbered itself in its own group or with `\stepcounter` * a formula without a number, such as `equation*` * an `\item` without a number, as in `itemize` * a starred heading such as `\section*`, after which `\ref` prints the number of the last `\section`

Both numbers come from the run. Except for a starred heading, a reference that names what the label did record, as in `Section~\ref{x}`, shows that it is meant, so it does not count. Neither does a label whose text the document set itself (`\@currentlabel`).

Fix by moving the `\label` after the command that numbers (`\caption`, `\section`, `\item`), and by `\refstepcounter` in place of `\stepcounter`.

See [source2e § ltxref.dtx](https://ctan.org/pkg/source2e).

### unresolved-file

<p class="badges"><code class="num" title="rule number">C039</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <a class="from" href="Chktex-Coverage" title="follows chktex warning 27">chktex 27</a> <span class="since" title="first release">since 0.1.0</span></p>

**file not installed**

The file was searched for in the document's directory, the configured search paths and the TEXMF trees, and not found. Case mismatches on case-insensitive filesystems are also reported: they work on Windows or macOS but break on Linux. `satex query project` shows which installation was searched. Where every installed file is listed, a class or package not found stops LaTeX (`File … not found`) and the finding is an error. In the playground, which fetches packages as they are named, it stays a warning.

Fix by installing the package, adding its directory to `search_paths` in `satex.yaml`, pointing `texmf.roots` at the right installation, or (for case mismatches) renaming the file to match the requested name. The quick fix deletes the load of a package not installed.

See [chktex 27](https://www.nongnu.org/chktex/).

### utf8-read-as-bytes

<p class="badges"><code class="num" title="rule number">C078</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**UTF-8 text read by an 8-bit input encoding**

pdfTeX reads bytes. Under `inputenc`'s `utf8` the first byte of a UTF-8 character takes the bytes after it as its arguments and sets one character. Under an 8-bit encoding (`latin1`, `cp1252`, ...) each byte is a character of its own, so `ü` written in UTF-8 comes out as `Ã¼`. pdflatex says nothing. Under `utf8` a command that takes text byte by byte, as listings does, splits the character too, and the message names that reader instead.

The rule reads what the run did: a valid UTF-8 sequence in the document's source whose every byte the run expanded as a character of its own, where `utf8` would take the bytes after the first as arguments. It is reported once per file.

Fix by saving the file in the encoding the document declares, or by declaring `\usepackage[utf8]{inputenc}` (the default since LaTeX 2018). In a listing, give each such character with the key `literate`.

See [source2e § utf8ienc.dtx](https://ctan.org/pkg/source2e).

### write-without-open

<p class="badges"><code class="num" title="rule number">C090</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-correctness">correctness</span> <span class="since" title="first release">since 0.2.11</span></p>

**text written to a stream no file is open on**

`\newwrite\notes` only gives a stream its number. Without `\immediate\openout\notes=notes.txt` before it, `\immediate\write\notes{…}` goes to the terminal and the log, and no file has the text ([tex.web § 1370](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L24846)). The same holds after `\closeout`.

Reported is a stream the document allocates itself. `\write-1`, `\write16` and `\typeout` mean the terminal and are fine.

Fix by opening the stream first, or by writing with `\typeout`.

See [tex.web § 1370](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web).

</div>

<div class="fold" id="category-precision">
<h3 class="fold-head"><b>precision</b> (4 rules)</h3>

### analysis-imprecision

<p class="badges"><code class="num" title="rule number">A001</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-precision">precision</span> <span class="since" title="first release">since 0.1.0</span></p>

**analysis had to widen**

Undecided conditionals are analyzed arm by arm, so they are not reported here. This rule reports the two places where the analysis is incomplete instead: a recursion that was widened, and a budget that was reached. Findings that depend on such a point may be incomplete.

There is nothing to fix in the document. Raising the limits in `satex.yaml` or narrowing the analysis with `load.packages: false` can reduce it.

### assertion-unknown

<p class="badges"><code class="num" title="rule number">A002</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-precision">precision</span> <span class="since" title="first release">since 0.2.0</span></p>

**assertion not decided**

The condition of `%\satex@assert` is neither true on every path nor false on an exact one: a value it reads is not known, a path approximated, or no path reads the assertion. `%\satex@assume` can narrow what it reads.

See [Assertions](#assertions).

### preamble-unknown

<p class="badges"><code class="num" title="rule number">A004</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-precision">precision</span> <span class="since" title="first release">since 0.2.11</span></p>

**file read without the document it belongs to**

A chapter has no `\documentclass` of its own, and SaTeX found no document that reads it: none of its folder or the folders above names it, and it has no `% !TeX root` line. SaTeX reads it in the body of a document of the class `load.alone`, or in the preamble where it uses a command LaTeX allows only there, such as `\usepackage`.

What the real preamble loads and defines is then unknown. A command, label or citation this file does not define may come from there, so such a finding is a note.

Fix by naming the document in the first lines, as in `% !TeX root = ../main.tex`.

### unread-document

<p class="badges"><code class="num" title="rule number">A003</code> <span class="sev sev-error" title="default: error">default: error</span> <span class="cat cat-precision">precision</span> <span class="since" title="first release">since 0.2.1</span></p>

**document not fully read**

A file the document's own `\input`, `\include` or `\subfile` names exists but the run never read it, a scan read on past the document's end, or a limit stopped the run before it. Every finding about what that part defines, typesets or references is then missing, and findings that something is never defined or never used may be wrong.

It also names what a rule meant to check and did not: a trial run of a package that a limit stopped, a package command the package check could not call, a rule the clock left out. That rule's findings lack those parts.

There is nothing to fix in the document: this is a gap of the analysis. Raising the limits in `satex.yaml` may close it.

</div>

<div class="fold" id="category-security">
<h3 class="fold-head"><b>security</b> (9 rules)</h3>

### build-runs-code

<p class="badges"><code class="num" title="rule number">X008</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.11</span></p>

**build file runs code of its own**

Some files beside a document look like settings and are code for the build. latexmk runs `latexmkrc` and `.latexmkrc` as Perl as soon as it starts, whatever document it is given. arara runs the rules an `arararc.yaml` of the project points to, and a `Tectonic.toml` can let the document run every program. So building a document you were sent can run a program although its `.tex` files are harmless.

Reported once per file, at the first line that does more than set a value, name a file ending or start a program of TeX's own (`makeglossaries`, `makeindex`). A Makefile, a `build.lua` and an xindy style (`.xdy`) are not reported. Nothing runs them unless you or the document ask for it. `satex compile` runs none of these files unless you trust the folder or name the tool, and says what it left out.

Fix by reading the file before you build, or build without it: `latexmk -norc`.

See [latexmk § CONFIGURATION/INITIALIZATION (RC) FILES](https://ctan.org/pkg/latexmk), [arara § Configuration file](https://ctan.org/pkg/arara).

### build-shell-escape-unneeded

<p class="badges"><code class="num" title="rule number">X001</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.1.0</span></p>

**build allows unused shell escape**

`-shell-escape` lets every package and every `.aux` or `.bbl` line the document reads run any program as you. The document runs none, or only programs TeX Live allows without the option, so it buys nothing and only widens what a hostile input file can do.

Fix by removing `-shell-escape` from the engine command (or `shell: yes` from the arara directive).

See [pdftex § -shell-escape](https://ctan.org/pkg/pdftex).

### foreign-read

<p class="badges"><code class="num" title="rule number">X003</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.8</span></p>

**reads a file outside the project**

TeX reads any file you can read: `openin_any` in `texmf.cnf` is `a`, for all, by default. So `\openin`, `\input` or `\verbatiminput` of a document somebody sent you can put `~/.ssh/config` or `/etc/passwd` into the PDF you send back. The run opened a file that is neither in the project nor in the TeX installation, and whose name is not that of a TeX file, a bibliography, an image or a data table (`lints.foreign-read.kinds`). The document also does not build elsewhere.

The finding says so where the run set the file's text on the page.

Fix by copying the file into the project, or by removing the command. Do not pass on the PDF of a stranger's document with this finding before you have read it. Build documents you do not trust with `openin_any=p`, which keeps TeX in the project.

See [tex.web § 1275](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), [TeX Live manual § openin_any](https://tug.org/texlive/doc.html).

### hidden-characters

<p class="badges"><code class="num" title="rule number">X007</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.11</span></p>

**characters that hide what the text says**

Some Unicode characters are not seen but change what is. A direction override (U+202E) or an embedding that its line never closes makes an editor show the rest of the line in another order than TeX reads it, so a harmless looking line can hold a command. A character without width (U+200B) in a file name or a link makes two names look alike. Embeddings and isolates that are closed on their line, as Arabic and Hebrew text has them, are fine, and so is a character without width in running text.

Fix by deleting the character.

### misleading-link

<p class="badges"><code class="num" title="rule number">X006</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.11</span></p>

**link that names another host than it opens**

The reader sees `www.example.org` and a click opens another host: `\href{https://evil.example/}{www.example.org}`. Reported where the shown text is an address by itself. A subdomain is the same host, and `www.` counts for nothing.

Fix by showing the address the link opens, or a text that is no address.

See [hyperref §4.1](https://ctan.org/pkg/hyperref).

### pdf-action

<p class="badges"><code class="num" title="rule number">X005</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.11</span></p>

**PDF acts on the reader's machine**

A PDF can do more than show pages ([PDF 32000, § 12.6.4](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf)). A launch action starts a program or opens a file with its program, on a click or when the PDF opens. Others run JavaScript, send the fields of a form to an address, read fields from a file, or open a path of the reader's machine. `\href{run:…}`, form buttons, `\pdfobj`, `\pdfcatalog` and `\special` all make them. The run reads the PDF object, so the finding holds whatever command or package made it. An embedded file is reported when programs run it by its ending (`lints.runnable-write.endings`).

Fix by removing what you do not know. A launch of a file the project ships is a note: viewers ask before they open it, and many refuse.

See [PDF 32000 § 12.6.4](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf).

### runnable-write

<p class="badges"><code class="num" title="rule number">X004</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.2.8</span></p>

**writes code or outside the project**

TeX writes files in the project without shell escape, and Lua also moves and removes them. Reported is a document that writes

- a file some program runs as code: `latexmk` runs `.latexmkrc` as Perl, `make` runs a `Makefile`, a shell its scripts. So a document can wait for the next build to run a program. The names and endings are `lints.runnable-write.names` and `lints.runnable-write.endings`. - a file outside the project, or a hidden one, such as `../.bashrc`. - over its own main file, a package or a class of the project.

TeX Live refuses the hidden and outside names (`openout_any=p`), other systems and `-shell-escape` with LuaTeX do not. A name without an ending gets `.tex` from `\openout`, so `\openout\f=Makefile` writes `Makefile.tex`, which nothing runs.

Fix by removing the command, or by shipping the script as a file of the project.

See [tex.web § 1374](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web), [latexmk § CONFIGURATION/INITIALIZATION (RC) FILES](https://ctan.org/pkg/latexmk), [TeX Live manual § openout_any](https://tug.org/texlive/doc.html).

### shell-escape

<p class="badges"><code class="num" title="rule number">X002</code> <span class="sev sev-warning" title="default: warning">default: warning</span> <span class="cat cat-security">security</span> <span class="since" title="first release">since 0.1.0</span></p>

**document runs a program**

A document can hand a command to the shell: by `\write18`, by a file name that starts with `|` (`\input|"cmd"`, `\openin`, `\openout`), and in LuaTeX by `os.execute`, `io.popen` and `os.spawn`. Such a command can do whatever you can do. The engine runs it when it was started with `-shell-escape`, or when the program is one of `shell_escape_commands` in `texmf.cnf`. `shell_escape` in `satex.yaml` says how this build starts it.

The finding is a warning where the build runs any program, an error where the build refuses this one, and a note where TeX Live allows it to every document.

Fix by removing the call, or by allowing this one program as `build-shell-escape-missing` says. Read the command first if you did not write the document.

See [pdftex § -shell-escape](https://ctan.org/pkg/pdftex), [TeX Live manual § shell_escape_commands](https://tug.org/texlive/doc.html).

### unread-lua

<p class="badges"><code class="num" title="rule number">X009</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-security">security</span> <span class="eng" title="only under luatex">luatex</span> <span class="since" title="first release">since 0.2.11</span></p>

**Lua that satex cannot judge**

satex runs the document's Lua to see what it does. Two things it does not see. A function handed to a callback (`luatexbase.add_to_callback`) runs later, when TeX ships a page or ends the run. A call of the `socket` library talks to another machine: a warning, as LuaTeX has that library only with `-shell-escape` (or `--socket`).

Fix by reading the function if you did not write the document.

See [luatex § Callbacks](https://ctan.org/pkg/luatex).

</div>

<div class="fold" id="category-performance">
<h3 class="fold-head"><b>performance</b> (7 rules)</h3>

### includeonly-available

<p class="badges"><code class="num" title="rule number">P002</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.2.0</span></p>

**parts built whole**

`\includeonly` names the parts a build reads. The others keep their page numbers and labels from their `.aux` files ([source2e](https://ctan.org/pkg/source2e), ltfiles.dtx). A draft build of one chapter then skips the rest. The rule fires when the document `\include`s at least two parts, no `\includeonly` is in force, and the body is most of what the build interprets. It also has to set a book's worth of paragraph text, `lints.build-cost.characters` in `satex.yaml`: a shorter document builds whole in seconds.

Fix by listing the parts being written in `\includeonly` while drafting.

See [source2e § ltfiles.dtx](https://ctan.org/pkg/source2e).

### preamble-cost

<p class="badges"><code class="num" title="rule number">P003</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**slow preamble**

The packages the document asks for and the files read before `\begin{document}`, reported when the preamble takes most of the tokens the build interprets and is no small one.

A format holds the preamble already interpreted, so a build that starts from one skips all of it. [mylatexformat](https://ctan.org/pkg/mylatexformat) dumps one from the document's own preamble, and TeX reads a `%&`(format) line before anything else (web2c manual, "Format files").

Fix by dumping the preamble into a format and building with it: with `-fmt=⟨name⟩`, or with `%&⟨name⟩` as the document's first line. A changed preamble needs a new dump.

See [tex.web § 1299](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L23736).

### recursive-macro

<p class="badges"><code class="num" title="rule number">P004</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="since" title="first release">since 0.1.0</span></p>

**recursive macro**

Recursion is normal in TeX, but an unguarded one loops until TeX runs out of memory, and the analysis has to widen at it. Everything the recursion would have defined becomes unknown.

Fix, if the recursion is unintended, by breaking the cycle. Otherwise make sure a conditional terminates it.

### repeated-test

<p class="badges"><code class="num" title="rule number">P008</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="since" title="first release">since 0.2.11</span></p>

**switch tested again inside its own arm**

A switch `\newif` made is tested inside an arm of a test of the same switch, and nothing sets it in between. The inner test always selects the same arm, so the other arm never runs.

Fix by keeping only the arm the inner test selects.

See [tex.web § 498](https://github.com/TeX-Live/texlive-source/blob/a786ab9896278c5f20c8bee97c7b850b88d3f1c9/texk/web2c/tex.web#L9711).

### transparent-image

<p class="badges"><code class="num" title="rule number">P007</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="eng" title="only under pdftex, luatex">pdftex, luatex</span> <span class="since" title="first release">since 0.2.11</span></p>

**large PNG with an alpha channel**

pdfTeX and LuaTeX copy the data of a plain PNG into the PDF as it is. A PNG with an alpha channel or interlacing has to be unpacked, split and compressed again, in every build. That takes about a second per 13 million pixels, and the rule fires from `lints.build-cost.pixels` in `satex.yaml` on.

Fix by saving the image without transparency and interlacing, on the color of the page.

### unused-dependency

<p class="badges"><code class="num" title="rule number">P005</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**unused entry in the dependency file**

Every installation made from the dependency file carries the package, but the run reads nothing from it. It may still be needed for what satex does not read (fonts, hyphenation patterns, Lua libraries, programs), so this is a hint, not a verdict.

Fix, if the package really is unused, by deleting its line.

### unused-package

<p class="badges"><code class="num" title="rule number">P006</code> <span class="sev sev-info" title="default: info">default: info</span> <span class="cat cat-performance">performance</span> <span class="fix fix-unsafe" title="unsafe: the fix may change the meaning, only --unsafe-fixes applies it">U</span> <span class="since" title="first release">since 0.1.0</span></p>

**unused package**

Every name the package defines is unused, and no code outside it reads a setting it made (a class's `\textheight` is read for every page). It may still act through hooks or fonts, so this is a hint, not a verdict.

Fix, if the package really is unused, by deleting the `\usepackage`: it is read on every build.

</div>
