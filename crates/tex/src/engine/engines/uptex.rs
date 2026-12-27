//! upTeX: pTeX with Unicode inside (ptex-guide-en.pdf § 8.1).

use super::{Dump, EngineDef, Format, PTEX, Props, program};
use crate::engine::Kernel;
use crate::text::Encoding;

pub const UPTEX: EngineDef = EngineDef {
    name: "uptex",
    title: "upTeX",
    programs: &[program("uptex", Kernel::Plain).dvi()],
    includes: &[&PTEX],
    props: Props {
        encoding: Encoding::Uptex,
        format: Format {
            program: "uplatex",
            bundle: "euptex",
            plain_ini: Some("uptex.ini"),
            dump: Dump { ini: "euptex", format: "uplatex" },
            ..PTEX.props.format
        },
        ..PTEX.props
    },
    ..EngineDef::EMPTY
};
