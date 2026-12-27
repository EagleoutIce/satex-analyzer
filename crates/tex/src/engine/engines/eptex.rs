//! ε-pTeX (eptexdoc): pTeX with ε-TeX's extensions and some of pdfTeX's.

use super::{
    ETEX, EngineDef, Entry, Format, LUATEX, Manual, PDFTEX, PTEX, Props, Taken, XETEX, primitive, program, take,
};
use crate::engine::Kernel;
use crate::engine::builtins::{LastItem, Primitive as P, PtexNumber};

pub(super) const MANUAL: Manual = Manual::new("The e-pTeX manual", "eptexdoc");

pub const EPTEX: EngineDef = EngineDef {
    name: "eptex",
    title: "e-pTeX",
    // pLaTeX needs ε-TeX's extensions, so its programs run the engine that has them.
    programs: &[
        program("platex", Kernel::Latex).dvi(),
        program("platex-dev", Kernel::Latex).dvi(),
        program("eptex", Kernel::Plain).dvi(),
    ],
    includes: &[&PTEX, &ETEX],
    primitives: PRIMITIVES,
    takes: &[
        take(
            &PDFTEX,
            &[
                "pdfelapsedtime",
                "pdfrandomseed",
                "pdfshellescape",
                "pdfresettimer",
                "pdfsetrandomseed",
                "pdfstrcmp",
                "pdffilesize",
                "pdffilemoddate",
                "pdffiledump",
                "pdfmdfivesum",
                "pdfuniformdeviate",
                "pdfnormaldeviate",
                "pdfcreationdate",
                "pdfprimitive",
                "ifpdfprimitive",
                "ifincsname",
                "pdfpageheight",
                "pdfpagewidth",
                "pdflastxpos",
                "pdflastypos",
                "pdfsavepos",
            ],
        ),
        Taken { from: &PDFTEX, names: &["ignoreprimitiveerror"], manual: Some(&MANUAL) },
        Taken {
            from: &LUATEX,
            names: &["suppresslongerror", "suppressmathparerror", "suppressoutererror"],
            manual: Some(&MANUAL),
        },
        take(&XETEX, &["Uchar", "Ucharcat"]),
    ],
    props: Props {
        dvi: true,
        format: Format { latex_ini: Some("platex.ini"), plain_ini: Some("eptex.ini"), ..PTEX.props.format },
        ..PTEX.props
    },
    ..EngineDef::EMPTY
};

const PRIMITIVES: &[Entry] = &[
    primitive(
        "currentspacingmode",
        P::LastItem(LastItem::Ptex(PtexNumber::Untracked)),
        "Whether glue goes between kanji.",
    ),
    primitive(
        "currentxspacingmode",
        P::LastItem(LastItem::Ptex(PtexNumber::Untracked)),
        "Whether glue goes between kanji and Latin text.",
    ),
    primitive(
        "lastnodechar",
        P::LastItem(LastItem::Ptex(PtexNumber::Untracked)),
        "Code of the last character on the list.",
    ),
    primitive(
        "lastnodesubtype",
        P::LastItem(LastItem::Ptex(PtexNumber::Untracked)),
        "Subtype of the last item on the list.",
    ),
    primitive(
        "currentcjktoken",
        P::LastItem(LastItem::Ptex(PtexNumber::CjkToken)),
        "How characters past ASCII are read: by \\kcatcode (0), as bytes (1) or as kanji (2).",
    ),
    primitive("lastnodefont", P::FontDef, "Font of the last character on the list."),
    primitive("readpapersizespecial", P::IntegerParameter, "Whether \\special{papersize=...} sets the paper size."),
];
