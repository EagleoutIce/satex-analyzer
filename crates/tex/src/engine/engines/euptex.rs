//! e-upTeX: e-pTeX with upTeX's Unicode.

use super::{EPTEX, EngineDef, Format, Props, UPTEX, program};
use crate::engine::Kernel;

pub const EUPTEX: EngineDef = EngineDef {
    name: "euptex",
    title: "e-upTeX",
    programs: &[
        program("uplatex", Kernel::Latex).dvi(),
        program("uplatex-dev", Kernel::Latex).dvi(),
        program("euptex", Kernel::Plain).dvi(),
    ],
    includes: &[&EPTEX, &UPTEX],
    props: Props {
        format: Format { latex_ini: Some("uplatex.ini"), plain_ini: Some("euptex.ini"), ..UPTEX.props.format },
        ..UPTEX.props
    },
    ..EngineDef::EMPTY
};
