//! TeX's own algorithms run again, from the run's end state, on text the last run did not set, for the playground's
//! echo of typed text.

pub mod commands;
pub mod fontat;
pub mod hyphenate;
pub mod linebreak;
pub mod lines;
pub mod mathwidths;

use crate::analysis::machine::Analysis;
use crate::engine::builtins::CodeTable;
use crate::engine::hyph::HyphTables;
use crate::engine::linebreak::Tables;
use crate::engine::tfm::Metrics;
use crate::engine::value::{Glue, Scaled, Value};
use crate::project::config::TypesetSwitches;
use serde_json::Value as Json;
use std::rc::Rc;

pub struct Plugin {
    pub name: &'static str,
    pub request: &'static str,
    pub about: &'static str,
    pub enabled: fn(&TypesetSwitches) -> bool,
    pub answer: fn(&mut Facts, &str, &Json) -> Json,
}

pub const PLUGINS: [Plugin; 5] = [
    Plugin {
        name: "hyphenate",
        request: "satex/hyphenate",
        about: "where a word may take a hyphen: the run's patterns, exceptions, hyphen mins and `\\lccode`s",
        enabled: |s| s.hyphenate,
        answer: |facts, _, params| {
            let words: Vec<String> = serde_json::from_value(params["words"].clone()).unwrap_or_default();
            serde_json::to_value(hyphenate::points(facts, &words)).unwrap_or_default()
        },
    },
    Plugin {
        name: "linebreak",
        request: "satex/break",
        about: "TeX's line breaking of a paragraph's words: the run's font metrics and parameters",
        enabled: |s| s.linebreak,
        answer: linebreak::answer,
    },
    Plugin {
        name: "mathwidths",
        request: "satex/mathwidths",
        about: "math symbols as the run's math fonts set them: their math codes, family fonts and metrics",
        enabled: |s| s.mathwidths,
        answer: |facts, _, params| mathwidths::answer(facts, params),
    },
    Plugin {
        name: "commands",
        request: "satex/commandText",
        about: "what a control word typesets alone: its characters, kerns and raised or lowered boxes",
        enabled: |s| s.commands,
        answer: |facts, _, params| commands::answer(facts, params),
    },
    Plugin {
        name: "fonts",
        request: "satex/fontAt",
        about: "the font the run set text in at a place: its family, series and shape among the defaults",
        enabled: |s| s.fonts,
        answer: fontat::answer,
    },
];

pub fn answer(analysis: &Analysis, method: &str, path: &str, params: &Json) -> Json {
    let on = |p: &&Plugin| p.request == method && (p.enabled)(&analysis.settings.plugins.typeset);
    PLUGINS.iter().find(on).map_or(Json::Null, |p| (p.answer)(&mut Facts::of(analysis), path, params))
}

pub struct Facts<'a> {
    pub analysis: &'a Analysis,
    fonts: Fonts<'a>,
    tables: Option<Option<HyphTables>>,
}

impl<'a> Facts<'a> {
    pub fn of(analysis: &'a Analysis) -> Facts<'a> {
        Facts { analysis, fonts: Fonts::of(analysis), tables: None }
    }

    fn value(&self, name: &str) -> Option<Value> {
        let a = self.analysis;
        a.interner.lookup(name).filter(|&s| a.env.get(s).is_some()).map(|s| a.env.value(s))
    }

    pub(crate) fn engine_value(&self, key: &str) -> Option<Value> {
        self.value(&format!("{}{key}", crate::engine::commands::ENGINE))
    }

    /// tex.web § 240
    pub fn int(&self, name: &str) -> Option<i64> {
        self.value(name).map_or(Some(0), |v| v.as_int())
    }

    pub fn glue(&self, name: &str) -> Option<Glue> {
        match self.value(name) {
            None => Some(Glue::default()),
            Some(Value::Glue(g)) => Some(g),
            Some(_) => None,
        }
    }

    pub fn dimen(&self, name: &str) -> Option<Scaled> {
        self.value(name).map_or(Some(0), |v| v.as_dimen())
    }

    pub fn code(&self, table: CodeTable, c: char) -> Option<i64> {
        let code = crate::engine::exec::CODE;
        if self.value(&format!("{code}{}{code}any", table.as_str())).is_some() {
            return None;
        }
        match self.value(&format!("{code}{}{c}", table.as_str())) {
            Some(v) => v.as_int(),
            None => Some(table.default_for(c)),
        }
    }

    /// tex.web § 547
    pub fn font_dimen(&mut self, font: u32, k: usize) -> Option<Scaled> {
        if let Some(v) = self.engine_value(&format!("font{font}.p{k}")) {
            return v.as_dimen();
        }
        let (m, z) = self.metrics(font)?;
        m.param(k, z)
    }
}

impl Facts<'_> {
    fn metrics(&mut self, font: u32) -> Option<(Rc<Metrics>, Scaled)> {
        self.fonts.metrics(u16::try_from(font).ok()?)
    }
}

impl Tables for Facts<'_> {
    fn lower(&mut self, c: u32) -> Option<i64> {
        self.code(CodeTable::Lower, char::from_u32(c)?)
    }

    fn hyphen_char(&mut self, font: u32) -> Option<i64> {
        self.engine_value(&format!("font{font}.hyphenchar"))?.as_int()
    }

    fn shapes(&mut self, font: u32) -> Option<crate::engine::linebreak::Shapes> {
        let (m, z) = self.metrics(font)?;
        Some(crate::engine::linebreak::Shapes::Tfm(m, z))
    }

    fn patterns(&mut self) -> Option<HyphTables> {
        if self.tables.is_none() {
            let language = match self.value("language") {
                Some(Value::Unknown) => None,
                v => Some(v.and_then(|v| v.as_int()).filter(|l| (1..=255).contains(l)).unwrap_or(0)),
            }
            .filter(|_| self.engine_value("hyph.lost").is_none());
            let text = |key: &str| match self.engine_value(key) {
                Some(Value::Chars(t)) => Some(t),
                Some(_) => None,
                None => Some("".into()),
            };
            let tables = language.and_then(|l| {
                let p = crate::engine::hyph::parse_patterns(&text(&format!("patterns.{l}"))?, 0);
                Some((Rc::new(p), crate::engine::hyph::parse_exceptions(&text(&format!("hyphenation.{l}"))?)))
            });
            self.tables = Some(tables);
        }
        self.tables.clone().flatten()
    }

    fn mins(&mut self) -> Option<(usize, usize)> {
        let min = |name: &str| self.int(name).map(|v| v.clamp(1, 63) as usize);
        min("lefthyphenmin").zip(min("righthyphenmin"))
    }
}

pub struct Fonts<'a> {
    analysis: &'a Analysis,
    base: std::path::PathBuf,
    read: crate::fixed::HashMap<u16, Option<(Rc<Metrics>, Scaled)>>,
}

impl<'a> Fonts<'a> {
    pub fn of(analysis: &'a Analysis) -> Fonts<'a> {
        let base = crate::project::paths::dir_of(analysis.main_path());
        Fonts { analysis, base, read: Default::default() }
    }

    pub fn metrics(&mut self, font: u16) -> Option<(Rc<Metrics>, Scaled)> {
        let (analysis, base) = (self.analysis, &self.base);
        self.read
            .entry(font)
            .or_insert_with(|| {
                let used = analysis.fonts.get(&u32::from(font)).filter(|u| !u.native)?;
                let path = crate::engine::tfm::locate(base, &analysis.distribution.roots, &used.name, "tfm")?;
                Some((crate::engine::tfm::load(&path)?, used.size))
            })
            .clone()
    }

    /// tex.web § 1113
    pub fn italic(&mut self, state: &crate::analysis::facts::FontState, c: char) -> Option<Scaled> {
        let (metrics, size) = self.metrics(state.font)?;
        Some(metrics.char_box(c as u32, size)?.italic)
    }

    pub fn joins(&mut self, state: &crate::analysis::facts::FontState, a: char, b: char) -> bool {
        self.metrics(state.font).is_none_or(|(m, size)| m.lig_kern(a as u32, b as u32, size).is_some())
    }

    pub fn name(&self, state: &crate::analysis::facts::FontState) -> String {
        match self.analysis.fonts.get(&u32::from(state.font)) {
            Some(used) => format!("{} ({})", state.nfss(), used.name),
            None => state.nfss(),
        }
    }
}
