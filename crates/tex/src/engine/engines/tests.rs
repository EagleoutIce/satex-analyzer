use super::*;
use crate::engine::builtins::Primitive as P;

/// `ptex -ini` and `eptex -ini` answer alike for the engines with Unicode inside.
#[test]
fn the_ptex_family_has_the_measured_primitives() {
    for (engines, facts) in [([Engine::PTeX, Engine::UpTeX], "uptex"), ([Engine::EPTeX, Engine::EUpTeX], "euptex")] {
        let facts = format!("{}/../../doc/primitive-facts/{facts}.txt", env!("CARGO_MANIFEST_DIR"));
        let facts = crate::util::read_to_string(facts).unwrap();
        for engine in engines {
            let mut ours: Vec<&str> = engine.table().keys().copied().collect();
            // `\relax` was the probe's own mark
            ours.retain(|n| n.chars().all(|c| c.is_ascii_alphabetic()) && *n != "relax");
            let theirs: Vec<&str> = facts.lines().collect();
            let missing: Vec<_> = theirs.iter().filter(|n| !ours.contains(n)).collect();
            ours.retain(|n| !theirs.contains(n));
            assert!(missing.is_empty() && ours.is_empty(), "{engine:?} lacks {missing:?}, has {ours:?} over");
        }
    }
}

#[test]
fn every_primitive_of_every_engine_is_documented() {
    for &engine in Engine::ALL {
        for (name, row) in engine.table() {
            assert!(!row.entry.about.is_empty(), "{engine:?} has no description of {name}");
            assert!(engine.def().manual_of(engine.table(), name).is_some(), "{engine:?} has no manual of {name}");
        }
        assert_eq!(engine.def().name, engine.as_str());
    }
}

const TOY_MANUAL: Manual = Manual::new("The toy manual", "toy");

/// An engine made of ε-TeX, with one primitive and one property of its own.
const TOY: EngineDef = EngineDef {
    name: "toy",
    programs: &[program("toylatex", Kernel::Latex)],
    includes: &[&ETEX],
    primitives: &[primitive("toyprimitive", P::Relax, "Does nothing.")],
    manual: Some(&TOY_MANUAL),
    props: Props {
        format: Format { program: "toylatex", ..ETEX.props.format },
        pdf: Pdf { marks_spaces: true, ..ETEX.props.pdf },
        ..ETEX.props
    },
    ..EngineDef::EMPTY
};

#[test]
fn a_new_engine_is_its_declaration() {
    let table = TOY.table();
    let has = ["toyprimitive", "numexpr", "expandafter", "pdfoutput"].map(|name| table.contains_key(name));
    assert_eq!(has, [true, true, true, false]);
    let manual = |name| TOY.manual_of(&table, name).unwrap().title;
    assert_eq!([manual("toyprimitive"), manual("numexpr")], ["The toy manual", "The eTeX manual"]);
    assert!(TOY.includes(&TEX) && !TOY.includes(&PDFTEX));
    const { assert!(TOY.props.pdf.marks_spaces && TOY.props.lua.is_none()) };
}
