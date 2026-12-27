//! Every code satex gives a diagnostic or a lint rule, each with what it means to satex. To add one, write one line into the
//! list below: name, code, [`Reach`] and severity, then the [`Meaning`] fields that differ from [`Meaning::PLAIN`].

named_enum! {
    /// How sure the interpreter is about what it saw, carried by [`Diagnostic::severity`](crate::analysis::facts::Diagnostic::severity).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
    pub enum Severity {
        Info => "info",
        Warning => "warning",
        /// The analysis widened here. Widening and undecided conditionals keep satex sound; they are not failures.
        Imprecision => "imprecision",
        /// A construct satex cannot follow yet (an unknown primitive, a scan past its end, a missed budget).
        /// What follows may be wrong.
        Unsupported => "unsupported",
        /// An assumption the run made where it could not follow every run (a loop ends, a file closes its groups).
        /// Sound if it holds.
        Assumption => "assumption",
    }
}

/// How far the run got where the code is raised.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// A lint rule's code: the run raises no row of it.
    LintOnly,
    /// It followed the code.
    Followed,
    /// It did not follow some code: what that writes is unknown.
    Skipped,
    /// TeX runs text the run knows nothing of, so it did not follow all of the document.
    NotRun,
    /// It lacks a part of the document: a file it did not read or find, or the preamble.
    Lacks,
}

/// What a row of severity assumption leaves for later findings to claim.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trust {
    /// The assumption stands in for state the run lacks: what follows is not certain.
    Standin,
    /// The path is approximated until it is the only one, but later findings do not rest on the row.
    Carried,
    /// A premise the user is taken to meet: later findings are certain.
    Premise,
    /// A premise about the whole document: the path is exact, yet every finding holds only if the document agrees.
    Condition,
}

/// Whether meeting the row again and again gives its path up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    /// Where its severity is a gap or an assumption.
    BySeverity,
    /// At any severity.
    Cuts,
    /// Never: the run raises it to end a path, or a path always gets past it.
    Never,
}

/// Whether the engine itself faults here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    No,
    /// TeX's error with tex.web's recovery, and what TeX prints where the message does not name its subject.
    Tex(Option<&'static str>),
    /// An error of the engine in satex's words.
    Error,
    /// A stop or complaint of the engine reported as a warning.
    Warning,
}

/// The facts a lint rule reads, cheapest first. A rule below `Run` runs early, on a sketch of the document; its findings stand whatever later passes find.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Needs {
    /// The files' characters and the build files beside them.
    Text,
    /// The text, and the standard meaning of the few names `lints.early` lists: which files the
    /// document inputs and which bodies are verbatim.
    Names,
    /// Also the labels, citations, loads and graphics it names, by the same standard meanings. A later pass can
    /// still change these.
    Keys,
    /// The whole run.
    Run,
}

impl Needs {
    pub fn as_str(self) -> &'static str {
        match self {
            Needs::Text => "text",
            Needs::Names => "names",
            Needs::Keys => "keys",
            Needs::Run => "run",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Meaning {
    pub reach: Reach,
    /// What a raised row says unless its site says otherwise; `None` for a rule's code, whose rule says it.
    pub severity: Option<Severity>,
    pub trust: Trust,
    pub repeat: Repeat,
    pub fault: Fault,
    /// Its recovery drops or inserts brackets (§§ 395-396, 1069, 510, 1135): the code after reads text it never meant to.
    pub breaks: bool,
    /// An unsupported or assumed row of it widens the run.
    pub widens: bool,
    pub needs: Needs,
    /// The finding is made of its own place: no later text and no further run takes it back.
    pub placed: bool,
    /// The rule passes on what TeX says: two messages at one place are two findings.
    pub told: bool,
    /// The rule's errors stop a compile.
    pub stops: bool,
    /// What the code would have defined is missing from the run.
    pub left_out: bool,
    /// The verdict of a `\satex@` directive.
    pub directive: bool,
    /// A lint rule of its own reports the rows.
    pub own_rule: bool,
    /// The rule whose finding at a related place includes this rule's.
    pub covered_by: Option<Code>,
}

impl Meaning {
    const PLAIN: Meaning = Meaning {
        reach: Reach::LintOnly,
        severity: None,
        trust: Trust::Standin,
        repeat: Repeat::BySeverity,
        fault: Fault::No,
        breaks: false,
        widens: false,
        needs: Needs::Run,
        placed: false,
        told: false,
        stops: false,
        left_out: false,
        directive: false,
        own_rule: false,
        covered_by: None,
    };
}

macro_rules! codes {
    ($($v:ident = $s:literal: $run:ident $($severity:ident)? $({ $($f:ident: $e:expr),* $(,)? })?,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Code {
            $($v,)*
        }

        impl Code {
            pub const ALL: &[Code] = &[$(Code::$v),*];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Code::$v => $s,)*
                }
            }

            pub const fn meaning(self) -> Meaning {
                match self {
                    $(Code::$v => Meaning {
                        reach: Reach::$run,
                        $(severity: Some(Severity::$severity),)?
                        $($($f: $e,)*)?
                        ..Meaning::PLAIN
                    },)*
                }
            }
        }

        impl std::str::FromStr for Code {
            type Err = ();

            fn from_str(s: &str) -> Result<Code, ()> {
                match s {
                    $($s => Ok(Code::$v),)*
                    _ => Err(()),
                }
            }
        }
    };
}

impl Code {
    /// The severity of a code the run raises.
    pub fn severity(self) -> Severity {
        self.meaning().severity.expect("a raised code")
    }
}

// A raised code declares a severity, a lint-only one none.
const _: () = {
    let mut i = 0;
    while i < Code::ALL.len() {
        let meaning = Code::ALL[i].meaning();
        assert!(matches!(meaning.reach, Reach::LintOnly) == meaning.severity.is_none());
        i += 1;
    }
};

/// As the code's string: output sorted by code stays sorted by name.
impl Ord for Code {
    fn cmp(&self, other: &Code) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl PartialOrd for Code {
    fn partial_cmp(&self, other: &Code) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl serde::Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for Code {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Code, D::Error> {
        let s: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(d)?;
        s.parse().map_err(|()| serde::de::Error::custom(format_args!("unknown code `{s}`")))
    }
}

/// A name from outside (a record, a config, a comment) against a code.
macro_rules! named {
    ($($t:ty),*) => {$(
        impl PartialEq<Code> for $t {
            fn eq(&self, code: &Code) -> bool {
                *self == *code.as_str()
            }
        }
    )*};
}
named!(str, String, serde_json::Value);

impl PartialEq<Code> for &str {
    fn eq(&self, code: &Code) -> bool {
        *self == code.as_str()
    }
}

codes! {
    AbbreviationSpace = "abbreviation-space": LintOnly { placed: true },
    AccentOnDottedLetter = "accent-on-dotted-letter": LintOnly,
    AlreadyDefined = "already-defined": LintOnly { stops: true, own_rule: true },
    AnalysisEndedEarly = "analysis-ended-early": Followed Unsupported,
    AnalysisImprecision = "analysis-imprecision": LintOnly,
    ArgumentEndsInUnknown = "argument-ends-in-unknown": Followed Imprecision { repeat: Repeat::Cuts, widens: true },
    ArgumentNestingWidened = "argument-nesting-widened": Followed Unsupported,
    ArithmeticOverflow = "arithmetic-overflow": Followed Warning { fault: Fault::Error },
    AssertFails = "assert-fails": Followed Info { directive: true, own_rule: true },
    AssertHolds = "assert-holds": Followed Info { directive: true, own_rule: true },
    AssertOpen = "assert-open": Followed Info { directive: true, own_rule: true },
    AssertionProved = "assertion-proved": LintOnly,
    AssertionRefuted = "assertion-refuted": LintOnly,
    AssertionUnknown = "assertion-unknown": LintOnly,
    Assumed = "assumed": Followed Info { directive: true, own_rule: true },
    AssumedCompiles = "assumed-compiles": Followed Assumption { trust: Trust::Premise },
    AssumptionMade = "assumption-made": LintOnly,
    AtOutsideMakeatletter = "at-outside-makeatletter": LintOnly,
    BadDirection = "bad-direction": Followed Warning { fault: Fault::Warning },
    BadRegisterCode = "bad-register-code": Followed Warning { fault: Fault::Error },
    BareReference = "bare-reference": LintOnly,
    BibUnreadable = "bib-unreadable": Followed Warning,
    BibliographyEntryMissingField = "bibliography-entry-missing-field": LintOnly,
    BibtexCommandUnderBiblatex = "bibtex-command-under-biblatex": LintOnly,
    BodyCrossesFile = "body-crosses-file": Followed Unsupported,
    BrokenBibliographyCrossref = "broken-bibliography-crossref": LintOnly,
    BudgetExhausted = "budget-exhausted": Followed Unsupported { repeat: Repeat::Never },
    Build = "build": LintOnly,
    BuildBibliographyDisabled = "build-bibliography-disabled": LintOnly,
    BuildBibliographyUnneeded = "build-bibliography-unneeded": LintOnly,
    BuildCommandPlaceholders = "build-command-placeholders": LintOnly { needs: Needs::Text },
    BuildEngineMismatch = "build-engine-mismatch": LintOnly,
    BuildEngineOptions = "build-engine-options": LintOnly { needs: Needs::Text },
    BuildMissingCustomDependency = "build-missing-custom-dependency": LintOnly,
    BuildNeverSettles = "build-never-settles": LintOnly,
    BuildRunsCode = "build-runs-code": LintOnly,
    BuildShellEscapeMissing = "build-shell-escape-missing": LintOnly,
    BuildShellEscapeUnneeded = "build-shell-escape-unneeded": LintOnly,
    BuildUnsettled = "build-unsettled": Followed Imprecision,
    BuildUnusedCustomDependency = "build-unused-custom-dependency": LintOnly,
    BuildWidened = "build-widened": Followed Imprecision,
    CallLearnedEffect = "call-learned-effect": Skipped Assumption,
    CallSummarized = "call-summarized": Skipped Imprecision,
    CapacityExceeded = "capacity-exceeded": Followed Warning { fault: Fault::Error },
    CatcodeEscapesGroup = "catcode-escapes-group": LintOnly,
    CatcodeTable = "catcode-table": Followed Imprecision,
    CausedLibraryError = "caused-library-error": LintOnly { stops: true },
    ClockAssumed = "clock-assumed": Followed Assumption { trust: Trust::Premise },
    Clones = "clones": LintOnly { needs: Needs::Names },
    CommandTerminatedSpace = "command-terminated-space": LintOnly { placed: true },
    CommandUnknown = "command-unknown": Followed Unsupported,
    CommentEatsSpace = "comment-eats-space": LintOnly,
    CommentMarker = "comment-marker": LintOnly { needs: Needs::Names },
    ComputerModernInT1 = "computer-modern-in-t1": LintOnly,
    ConditionalCrossesFile = "conditional-crosses-file": Followed Imprecision,
    ConflictingBibliographyFields = "conflicting-bibliography-fields": LintOnly,
    ConflictingColorDefinition = "conflicting-color-definition": LintOnly,
    ContextKernel = "context-kernel": Followed Unsupported,
    CountMismatch = "count-mismatch": LintOnly,
    CsquotesAvailable = "csquotes-available": LintOnly,
    DeadDefinition = "dead-definition": LintOnly,
    DeadLink = "dead-link": LintOnly,
    DelimiterNotFollowed = "delimiter-not-followed": LintOnly,
    DigitsReadAsOneToken = "digits-read-as-one-token": Followed Assumption { trust: Trust::Carried },
    DigitsReadLongest = "digits-read-longest": Followed Assumption,
    DimensionTimes = "dimension-times": LintOnly,
    DimensionTooLarge = "dimension-too-large": Followed Warning { fault: Fault::Error },
    DirectiveInvalid = "directive-invalid": Followed Info { directive: true, own_rule: true },
    DirectiveSkipped = "directive-skipped": Followed Info { directive: true, own_rule: true },
    DisplayHalfClosed = "display-half-closed": Followed Warning {
        fault: Fault::Tex(Some("Display math should end with $$")),
    },
    DoiInUrlField = "doi-in-url-field": LintOnly,
    DoubleScript = "double-script": Followed Warning { fault: Fault::Tex(None) },
    DoubleSpace = "double-space": LintOnly { placed: true },
    DoubledPunctuation = "doubled-punctuation": LintOnly { placed: true },
    DuplicateBibliographyEntry = "duplicate-bibliography-entry": LintOnly,
    DuplicateBibliographyField = "duplicate-bibliography-field": LintOnly,
    DuplicateBibliographyLoad = "duplicate-bibliography-load": LintOnly,
    DuplicateBibliographyWork = "duplicate-bibliography-work": LintOnly,
    DuplicateColorValue = "duplicate-color-value": LintOnly,
    DuplicateLabel = "duplicate-label": LintOnly,
    DuplicatePackage = "duplicate-package": LintOnly { needs: Needs::Keys },
    EllipsisDots = "ellipsis-dots": LintOnly { placed: true },
    EndinputWithoutFile = "endinput-without-file": Followed Unsupported,
    EndlessLoop = "endless-loop": Followed Info { fault: Fault::Warning },
    EnvironmentMismatch = "environment-mismatch": LintOnly { stops: true, own_rule: true },
    EtAl = "et-al": LintOnly,
    ExpansionTooLarge = "expansion-too-large": Followed Unsupported,
    ExpectedLoad = "expected-load": Followed Assumption { trust: Trust::Premise },
    ExplSyntaxLeftOn = "expl-syntax-left-on": LintOnly,
    Expl3ConstantSet = "expl3-constant-set": LintOnly,
    Expl3Scope = "expl3-scope": LintOnly,
    Expl3SignatureMismatch = "expl3-signature-mismatch": LintOnly,
    Expl3Type = "expl3-type": LintOnly,
    ExtraAlignmentTab = "extra-alignment-tab": Followed Warning {
        fault: Fault::Tex(Some("Extra alignment tab has been changed to \\cr")),
    },
    ExtraElse = "extra-else": Followed Warning { fault: Fault::Tex(None), breaks: true },
    ExtraEndcsname = "extra-endcsname": Followed Warning { fault: Fault::Tex(Some("Extra \\endcsname")), breaks: true },
    ExtraFi = "extra-fi": Followed Warning { fault: Fault::Tex(Some("Extra \\fi")), breaks: true },
    ExtraRightBrace = "extra-right-brace": Followed Warning { fault: Fault::Tex(None), breaks: true },
    ExtraSharp = "extra-sharp": Followed Warning { fault: Fault::Tex(Some("Only one # is allowed per tab")) },
    FaultContained = "fault-contained": Skipped Imprecision { left_out: true },
    FigureWithoutDescription = "figure-without-description": LintOnly,
    FileEnded = "file-ended": Followed Warning { fault: Fault::Error },
    FileNotRead = "file-not-read": Lacks Unsupported,
    FontNotLoadable = "font-not-loadable": Followed Warning { fault: Fault::Error },
    FootnoteBeforePunctuation = "footnote-before-punctuation": LintOnly,
    ForbiddenOuter = "forbidden-outer": Followed Warning { fault: Fault::Error },
    ForcedPageBreaks = "forced-page-breaks": Followed Assumption { trust: Trust::Premise },
    ForeignInput = "foreign-input": Followed Imprecision,
    ForeignRead = "foreign-read": LintOnly,
    FormatIncomplete = "format-incomplete": Followed Unsupported,
    FormatTruncated = "format-truncated": Followed Unsupported,
    GraphicWithoutAlt = "graphic-without-alt": LintOnly,
    GroupLocalDefinition = "group-local-definition": LintOnly,
    HandSetOrdinal = "hand-set-ordinal": LintOnly,
    HandSetQuantity = "hand-set-quantity": LintOnly,
    HandWrittenAuthor = "hand-written-author": LintOnly,
    HandWrittenReference = "hand-written-reference": LintOnly,
    HiddenCharacters = "hidden-characters": LintOnly { needs: Needs::Text },
    IgnoredBibliographyField = "ignored-bibliography-field": LintOnly,
    IgnoredRequest = "ignored-request": LintOnly { told: true },
    IgnoredVerbatimTail = "ignored-verbatim-tail": LintOnly,
    IllegalInMode = "illegal-in-mode": Followed Warning { fault: Fault::Error },
    IllegalParameterNumber = "illegal-parameter-number": Followed Warning { fault: Fault::Tex(None) },
    IllegalUnit = "illegal-unit": Followed Warning { fault: Fault::Tex(None) },
    IncludeonlyAvailable = "includeonly-available": LintOnly,
    IncompatibleGlue = "incompatible-glue": Followed Warning { fault: Fault::Error },
    InconsistentPrecision = "inconsistent-precision": LintOnly,
    IndistinctColors = "indistinct-colors": LintOnly,
    InfiniteShrinkage = "infinite-shrinkage": Followed Warning { fault: Fault::Error },
    InternalError = "internal-error": Followed Unsupported,
    InvalidBibliographyFieldValue = "invalid-bibliography-field-value": LintOnly,
    InvalidCode = "invalid-code": Followed Warning { fault: Fault::Error },
    InvalidDirective = "invalid-directive": LintOnly,
    InvalidUtf8 = "invalid-utf8": Followed Warning,
    ItemizeDescribed = "itemize-described": LintOnly,
    ItemizeNumbered = "itemize-numbered": LintOnly,
    JoinedCodeMayDefine = "joined-code-may-define": Skipped Imprecision,
    KernelAssumed = "kernel-assumed": Followed Assumption { trust: Trust::Premise },
    KernelFileMissing = "kernel-file-missing": Followed Unsupported,
    KernelNotCached = "kernel-not-cached": Followed Unsupported,
    LimitReached = "limit-reached": Followed Unsupported { repeat: Repeat::Never, left_out: true },
    LineBudgetCut = "line-budget-cut": Followed Unsupported { repeat: Repeat::Never, left_out: true },
    LongWithoutArguments = "long-without-arguments": LintOnly,
    LowContrastColor = "low-contrast-color": LintOnly,
    LuaCommentEatsCode = "lua-comment-eats-code": LintOnly,
    LuaDirectory = "lua-directory": Followed Imprecision,
    LuaFunction = "lua-function": Followed Imprecision,
    LuaOutput = "lua-output": Followed Imprecision,
    MacroParameterCharacter = "macro-parameter-character": Followed Warning { fault: Fault::Tex(None) },
    MalformedBibliographyEntry = "malformed-bibliography-entry": LintOnly,
    MalformedDoi = "malformed-doi": LintOnly,
    MalformedUrl = "malformed-url": LintOnly,
    MathModeMismatch = "math-mode-mismatch": LintOnly,
    MathOperandUndecided = "math-operand-undecided": Followed Imprecision,
    MathOperatorName = "math-operator-name": LintOnly,
    MathPunctuation = "math-punctuation": LintOnly,
    MathScriptBraces = "math-script-braces": LintOnly,
    MathShiftDollars = "math-shift-dollars": LintOnly { placed: true },
    MathStillOpen = "math-still-open": LintOnly { stops: true },
    MessageOutputOnly = "message-output-only": Followed Assumption,
    MetadataAfterClass = "metadata-after-class": LintOnly,
    MicrotypeAvailable = "microtype-available": LintOnly,
    MisleadingLink = "misleading-link": LintOnly,
    MismatchedGroup = "mismatched-group": Followed Warning { fault: Fault::Error },
    MisnumberedParameter = "misnumbered-parameter": Followed Warning { fault: Fault::Error },
    MisplacedLimits = "misplaced-limits": Followed Warning {
        fault: Fault::Tex(Some("Limit controls must follow a math operator")),
    },
    MisplacedTab = "misplaced-tab": Followed Warning { fault: Fault::Tex(Some("Misplaced alignment tab character &")) },
    MissingAnchor = "missing-anchor": LintOnly,
    MissingBibliography = "missing-bibliography": LintOnly,
    MissingBibliographyStyle = "missing-bibliography-style": LintOnly,
    MissingBox = "missing-box": Followed Warning { fault: Fault::Error },
    MissingCharacter = "missing-character": LintOnly,
    MissingCs = "missing-cs": Followed Warning { fault: Fault::Tex(None) },
    MissingDatabase = "missing-database": LintOnly,
    MissingDelimiter = "missing-delimiter": Followed Warning { fault: Fault::Error },
    MissingDependency = "missing-dependency": LintOnly,
    MissingDollar = "missing-dollar": Followed Warning,
    MissingEnd = "missing-end": Followed Warning { stops: true },
    MissingEndcsname = "missing-endcsname": Followed Warning { fault: Fault::Tex(Some("Missing \\endcsname inserted")) },
    MissingFilePrompt = "missing-file-prompt": Followed Unsupported,
    MissingGraphic = "missing-graphic": LintOnly { needs: Needs::Keys },
    MissingItalicCorrection = "missing-italic-correction": LintOnly,
    MissingLeftBrace = "missing-left-brace": Followed Warning { fault: Fault::Error },
    MissingNonbreakingSpace = "missing-nonbreaking-space": LintOnly,
    MissingNumber = "missing-number": Followed Warning { fault: Fault::Tex(Some("Missing number, treated as zero")) },
    MissingParen = "missing-paren": Followed Warning { fault: Fault::Error },
    MissingSharp = "missing-sharp": Followed Warning { fault: Fault::Tex(Some("Missing # inserted in alignment preamble")) },
    MisspelledMagicComment = "misspelled-magic-comment": LintOnly { needs: Needs::Text },
    MisusedCommand = "misused-command": Followed Warning { fault: Fault::Error },
    MovedLink = "moved-link": LintOnly,
    NestingWidened = "nesting-widened": Followed Unsupported,
    NewRedefines = "new-redefines": LintOnly { stops: true },
    NoFormat = "no-format": Followed Warning,
    NotDefined = "not-defined": LintOnly { stops: true },
    NumberTooBig = "number-too-big": Followed Warning { fault: Fault::Error },
    NumbersNotAligned = "numbers-not-aligned": LintOnly,
    OldFontCommand = "old-font-command": LintOnly { placed: true },
    OneOfReadAsOneToken = "one-of-read-as-one-token": Followed Assumption,
    OpenAlignment = "open-alignment": Followed Unsupported,
    OpenAtEnd = "open-at-end": Followed Warning { fault: Fault::Warning },
    OptionClash = "option-clash": LintOnly { stops: true },
    Ot1FontEncoding = "ot1-font-encoding": LintOnly,
    OutputLoop = "output-loop": Followed Imprecision,
    OverfullBox = "overfull-box": LintOnly,
    OverfullLine = "overfull-line": LintOnly,
    PackageAfterPreamble = "package-after-preamble": LintOnly,
    PackageCallError = "package-call-error": LintOnly,
    PackageLoadOrder = "package-load-order": LintOnly,
    PackageSuccessor = "package-successor": LintOnly,
    PageBreaksCut = "page-breaks-cut": Followed Imprecision,
    PageOneArm = "page-one-arm": Followed Assumption { trust: Trust::Premise },
    ParAssumedToEndParagraph = "par-assumed-to-end-paragraph": Followed Assumption,
    ParenthesisSpacing = "parenthesis-spacing": LintOnly,
    PathsJoinedAt = "paths-joined-at": Followed Imprecision,
    PathsWidened = "paths-widened": Followed Imprecision,
    PdfAction = "pdf-action": LintOnly,
    PdfStringDrops = "pdf-string-drops": LintOnly,
    PdfuaWithoutTitle = "pdfua-without-title": LintOnly,
    PositionAssumed = "position-assumed": Followed Assumption { trust: Trust::Premise },
    PreambleCost = "preamble-cost": LintOnly,
    PreambleUnknown = "preamble-unknown": Lacks Assumption { trust: Trust::Condition },
    PrecisionDegraded = "precision-degraded": Followed Imprecision,
    PreferCleveref = "prefer-cleveref": LintOnly,
    PreloadTruncated = "preload-truncated": Followed Unsupported,
    PreloadUnreadable = "preload-unreadable": Followed Warning,
    PrimitiveTexCommand = "primitive-tex-command": LintOnly { placed: true },
    PrintedNoValue = "printed-no-value": LintOnly,
    ProductAssumed = "product-assumed": Followed Assumption,
    ProductNotMade = "product-not-made": Followed Unsupported,
    QuoteDirection = "quote-direction": LintOnly,
    QuoteLigature = "quote-ligature": LintOnly,
    QuotePunctuation = "quote-punctuation": LintOnly,
    RaisedError = "raised-error": LintOnly { told: true, stops: true },
    RandomAssumed = "random-assumed": Followed Assumption { trust: Trust::Premise },
    ReadOnlyParameter = "read-only-parameter": Followed Info,
    RecursionWidened = "recursion-widened": Skipped Imprecision,
    RecursiveMacro = "recursive-macro": LintOnly,
    RedundantPackageLoad = "redundant-package-load": LintOnly,
    RedundantUrl = "redundant-url": LintOnly,
    ReferenceNameMismatch = "reference-name-mismatch": LintOnly,
    RegionCatcodes = "region-catcodes": Followed Assumption { repeat: Repeat::Never },
    RegionGroups = "region-groups": Followed Assumption { repeat: Repeat::Never },
    RegionSkipped = "region-skipped": Skipped Imprecision { repeat: Repeat::Never, left_out: true },
    RegionWrites = "region-writes": Followed Assumption { repeat: Repeat::Never },
    RepeatedFailure = "repeated-failure": Followed Unsupported { repeat: Repeat::Never, widens: true },
    RepeatedTest = "repeated-test": LintOnly,
    RestOrNextArgument = "rest-or-next-argument": Followed Assumption,
    RunawayArgument = "runaway-argument": Followed Warning { fault: Fault::Tex(None), breaks: true },
    RunnableWrite = "runnable-write": LintOnly,
    ScanCutAtResync = "scan-cut-at-resync": Followed Imprecision,
    ScriptOutsideMath = "script-outside-math": Followed Warning { fault: Fault::Tex(Some("Missing $ inserted")) },
    SentenceCapital = "sentence-capital": LintOnly,
    SentenceSpacing = "sentence-spacing": LintOnly { placed: true },
    ShellEscape = "shell-escape": LintOnly,
    SiteForksWidened = "site-forks-widened": Skipped Imprecision,
    SpaceBeforeCommand = "space-before-command": LintOnly,
    SpaceBeforePunctuation = "space-before-punctuation": LintOnly { placed: true },
    SpelledOutMacro = "spelled-out-macro": LintOnly,
    StalledLineSkipped = "stalled-line-skipped": Followed Warning { left_out: true },
    StrayItalicCorrection = "stray-italic-correction": LintOnly,
    StraySpace = "stray-space": LintOnly,
    Stubbed = "stubbed": Followed Assumption { trust: Trust::Premise },
    TableRules = "table-rules": LintOnly,
    TaggedMathWithoutMathml = "tagged-math-without-mathml": LintOnly,
    TaggingIncompatiblePackage = "tagging-incompatible-package": LintOnly,
    TaggingTestphase = "tagging-testphase": LintOnly,
    TaggingUnsupportedEngine = "tagging-unsupported-engine": LintOnly,
    TaggingWithoutLanguage = "tagging-without-language": LintOnly,
    TerminalRead = "terminal-read": Followed Imprecision,
    TerminalReadFatal = "terminal-read-fatal": Followed Warning { fault: Fault::Error },
    TexError = "tex-error": LintOnly,
    TexWarning = "tex-warning": LintOnly,
    TexliveCompat = "texlive-compat": LintOnly,
    TexliveNameClash = "texlive-name-clash": LintOnly,
    TextAfterEnd = "text-after-end": LintOnly,
    TooManyBraces = "too-many-braces": Followed Warning { fault: Fault::Tex(Some("Too many }'s")), breaks: true },
    TooManyErrors = "too-many-errors": Followed Warning,
    TraceTruncated = "trace-truncated": Followed Unsupported,
    TransparentImage = "transparent-image": LintOnly,
    UnbalancedBrackets = "unbalanced-brackets": LintOnly,
    UnbalancedColorStack = "unbalanced-color-stack": LintOnly,
    UnbalancedConditional = "unbalanced-conditional": Followed Assumption { widens: true },
    UnbalancedFile = "unbalanced-file": Followed Assumption { widens: true },
    UnbalancedGroup = "unbalanced-group": Followed Unsupported { widens: true },
    UnbalancedPath = "unbalanced-path": Followed Assumption { repeat: Repeat::Never },
    UnbalancedPdfContent = "unbalanced-pdf-content": LintOnly,
    UnbalancedWrite = "unbalanced-write": Followed Warning { fault: Fault::Tex(None) },
    UncitedBibliographyEntry = "uncited-bibliography-entry": LintOnly,
    UndecidedCondition = "undecided-condition": Skipped Assumption,
    UndecidedKeyword = "undecided-keyword": Followed Assumption,
    UndecidedKind = "undecided-kind": Skipped Assumption,
    UndecidedLoop = "undecided-loop": Followed Imprecision,
    UndecidedNumber = "undecided-number": Skipped Assumption,
    UndefinedBibliographyString = "undefined-bibliography-string": LintOnly,
    UndefinedCitation = "undefined-citation": LintOnly,
    UndefinedColor = "undefined-color": LintOnly,
    UndefinedControlSequence = "undefined-control-sequence": LintOnly { stops: true },
    UndefinedCrefFormat = "undefined-cref-format": LintOnly,
    UndefinedEnvironment = "undefined-environment": LintOnly { stops: true, own_rule: true },
    UndefinedGlossaryEntry = "undefined-glossary-entry": LintOnly,
    UndefinedOptionalContent = "undefined-optional-content": LintOnly,
    UndefinedReference = "undefined-reference": LintOnly,
    UnescapedPercent = "unescaped-percent": LintOnly,
    UnexpandedName = "unexpanded-name": Followed Unsupported,
    UnforkedArgumentEnd = "unforked-argument-end": Followed Imprecision,
    UnguardedRecursion = "unguarded-recursion": LintOnly { stops: true },
    UninstalledPackage = "uninstalled-package": LintOnly,
    UnintendedEscape = "unintended-escape": LintOnly,
    UnitInCells = "unit-in-cells": LintOnly,
    UnjoinedLookahead = "unjoined-lookahead": Followed Unsupported,
    UnknownBibliographyEntryType = "unknown-bibliography-entry-type": LintOnly,
    UnknownCatcode = "unknown-catcode": Followed Imprecision,
    UnknownCharCatcode = "unknown-char-catcode": Followed Assumption,
    UnknownCharCode = "unknown-char-code": Followed Imprecision,
    UnknownCodeLanguage = "unknown-code-language": LintOnly,
    UnknownFont = "unknown-font": Followed Imprecision,
    UnknownGlobaldefs = "unknown-globaldefs": Followed Imprecision,
    UnknownKind = "unknown-kind": Followed Assumption,
    UnknownLanguageCode = "unknown-language-code": Followed Imprecision,
    UnknownLetcharcode = "unknown-letcharcode": Followed Imprecision,
    UnknownName = "unknown-name": Followed Imprecision,
    UnknownNameBrace = "unknown-name-brace": Followed Assumption,
    UnknownNameDefinesFresh = "unknown-name-defines-fresh": Followed Assumption,
    UnknownOutputMode = "unknown-output-mode": Followed Imprecision,
    UnknownPackageName = "unknown-package-name": LintOnly,
    UnknownParshape = "unknown-parshape": Followed Unsupported,
    UnknownPenalties = "unknown-penalties": Followed Unsupported,
    UnknownSuppressCode = "unknown-suppress-code": LintOnly,
    UnknownTextRun = "unknown-text-run": NotRun Assumption { repeat: Repeat::Never },
    UnknownTokenList = "unknown-token-list": NotRun Assumption,
    UnknownWriteStream = "unknown-write-stream": Followed Imprecision,
    UnnumberedLabel = "unnumbered-label": LintOnly,
    UnprintedLink = "unprinted-link": LintOnly,
    UnreachableFile = "unreachable-file": LintOnly,
    UnreadDocument = "unread-document": LintOnly,
    UnreadLua = "unread-lua": LintOnly,
    UnreferencedNumberedDisplay = "unreferenced-numbered-display": LintOnly,
    UnresolvedClass = "unresolved-class": Lacks Unsupported,
    UnresolvedFile = "unresolved-file": LintOnly { needs: Needs::Keys },
    UnresolvedInput = "unresolved-input": Lacks Unsupported,
    UnresolvedPackage = "unresolved-package": Lacks Unsupported,
    UnterminatedConditional = "unterminated-conditional": Followed Unsupported { widens: true },
    UnterminatedDefinition = "unterminated-definition": Followed Unsupported,
    UnusedBibitem = "unused-bibitem": LintOnly,
    UnusedColor = "unused-color": LintOnly,
    UnusedDefinition = "unused-definition": LintOnly,
    UnusedDependency = "unused-dependency": LintOnly,
    UnusedLabel = "unused-label": LintOnly { covered_by: Some(Code::UnreferencedNumberedDisplay) },
    UnusedPackage = "unused-package": LintOnly,
    UserPattern = "user-pattern": LintOnly { needs: Needs::Names },
    Utf8ReadAsBytes = "utf8-read-as-bytes": LintOnly,
    VariableKindShape = "variable-kind-shape": Followed Assumption,
    WiderThanLine = "wider-than-line": LintOnly,
    WriteWithoutOpen = "write-without-open": LintOnly,
    WrongDash = "wrong-dash": LintOnly { placed: true },
    WrongMode = "wrong-mode": Followed Warning { fault: Fault::Error },
    WrongQuoteCharacter = "wrong-quote-character": LintOnly { placed: true },
    ZeroItalicCorrection = "zero-italic-correction": LintOnly,
}
#[cfg(test)]
mod tests {
    use super::Code;

    /// Where a code's word names something else: a status, a kind, a subcommand, a config key or a record's origin.
    const OTHERWISE: &[(&str, &[&str])] = &[
        ("shell-escape", &["tex/src/engine/builtins"]),
        (
            "clones",
            &[
                "cli/src/cli/mod.rs",
                "cli/src/cli/clones.rs",
                "reports/src/queries/query.rs",
                "tex/src/project/config.rs",
                "src/main.rs",
            ],
        ),
        (
            "build",
            &[
                "cli/src",
                "editor/src/lsp",
                "reports/src",
                "tex/src/plugins/discovery",
                "core/src/caches",
                "docs/src",
                "src/bin",
            ],
        ),
    ];

    #[test]
    fn a_code_is_written_as_a_string_only_in_its_declaration() {
        let literal = regex::Regex::new(r#""([a-z0-9]+(?:-[a-z0-9]+)*)""#).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut folders = vec![root.join("crates"), root.join("src")];
        let mut found = Vec::new();
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
                let shown = path.display().to_string().replace('\\', "/");
                if path.is_dir() {
                    folders.extend((!path.ends_with("tests") && !path.ends_with("target")).then_some(path));
                } else if shown.ends_with(".rs") && !path.ends_with("code.rs") && !path.ends_with("tests.rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let product = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
                    let elsewhere = |w: &str| {
                        OTHERWISE.iter().any(|(word, at)| *word == w && at.iter().any(|at| shown.contains(at)))
                    };
                    for (at, line) in product.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                        let words = literal.captures_iter(line).map(|c| c.get(1).unwrap().as_str());
                        let codes = words.filter(|w| w.parse::<Code>().is_ok() && !elsewhere(w));
                        found.extend(codes.map(|w| format!("{shown}:{}: \"{w}\"", at + 1)));
                    }
                }
            }
        }
        assert!(found.is_empty(), "write `Code::…`, not the code's string:\n{}", found.join("\n"));
    }
}
