//! The file name endings that mean something to TeX or LaTeX, in this one place. No ending tells what a file holds:
//! ask the run how it was loaded, or the file what it says.

use std::fmt::Display;
use std::path::Path;

/// What kpathsea's `tex` format adds to a name (kpathsea manual, "Supported file formats").
pub const TEX: &str = "tex";
/// The kernel's `\@pkgextension` (ltclass.dtx).
pub const STY: &str = "sty";
/// The kernel's `\@clsextension` (ltclass.dtx).
pub const CLS: &str = "cls";
/// The endings of the files the kernel loads by name.
pub const LOADED: [&str; 2] = [STY, CLS];
/// The ending of a docstrip batch file.
pub const BATCH: &str = "ins";
/// docstrip's documented sources and its batch files (docstrip.dtx).
pub const DOCSTRIP: [&str; 3] = ["dtx", "fdd", BATCH];

/// The file `\usepackage{name}` reads.
pub fn package_file(name: impl Display) -> String {
    format!("{name}.{STY}")
}

/// The file `\documentclass{name}` reads.
pub fn class_file(name: impl Display) -> String {
    format!("{name}.{CLS}")
}

/// A file name read by the ending the kernel gave it, for a file no load record speaks of.
pub trait Ends {
    /// The name as text, empty where it is none.
    fn spelled(&self) -> &str;

    /// The name `\usepackage` loads this file by.
    fn package_stem(&self) -> Option<&str> {
        self.spelled().strip_suffix(STY)?.strip_suffix('.')
    }

    /// The name `\documentclass` loads this file by.
    fn class_stem(&self) -> Option<&str> {
        self.spelled().strip_suffix(CLS)?.strip_suffix('.')
    }

    fn without_sty(&self) -> &str {
        self.package_stem().unwrap_or(self.spelled())
    }

    fn without_cls(&self) -> &str {
        self.class_stem().unwrap_or(self.spelled())
    }

    /// Without the ending of a package or class.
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
