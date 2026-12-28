//! The file name endings that mean something to TeX or LaTeX, in this one place. No ending tells what a file holds:
//! ask the run how it was loaded, or the file what it says.

use std::fmt::Display;
use std::path::Path;

pub const TEX: &str = "tex";
pub const STY: &str = "sty";
pub const CLS: &str = "cls";
pub const LOADED: [&str; 2] = [STY, CLS];
pub const BATCH: &str = "ins";
pub const DOCSTRIP: [&str; 3] = ["dtx", "fdd", BATCH];

pub fn package_file(name: impl Display) -> String {
    format!("{name}.{STY}")
}

pub fn class_file(name: impl Display) -> String {
    format!("{name}.{CLS}")
}

pub trait Ends {
    fn spelled(&self) -> &str;

    fn package_stem(&self) -> Option<&str> {
        self.spelled().strip_suffix(STY)?.strip_suffix('.')
    }

    fn class_stem(&self) -> Option<&str> {
        self.spelled().strip_suffix(CLS)?.strip_suffix('.')
    }

    fn without_sty(&self) -> &str {
        self.package_stem().unwrap_or(self.spelled())
    }

    fn without_cls(&self) -> &str {
        self.class_stem().unwrap_or(self.spelled())
    }

    fn load_stem(&self) -> &str {
        self.package_stem().or_else(|| self.class_stem()).unwrap_or(self.spelled())
    }

    fn is_package_file(&self) -> bool {
        self.package_stem().is_some()
    }

    fn is_class_file(&self) -> bool {
        self.class_stem().is_some()
    }

    fn is_load_file(&self) -> bool {
        self.is_package_file() || self.is_class_file()
    }
}

impl Ends for str {
    fn spelled(&self) -> &str {
        self
    }
}

impl Ends for Path {
    fn spelled(&self) -> &str {
        self.to_str().unwrap_or_default()
    }
}
