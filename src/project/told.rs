//! Answers a run keeps, with what they stand on: parts of the run ([`crate::util::seen`]) and files.

use std::sync::OnceLock;

use crate::fixed::HashSet;
use crate::project::overlay::{self, Read};
use crate::util::seen::{self, Parts};

/// An answer the run keeps for whoever asks again. That one reads what was read to make it.
pub struct Told<T>(OnceLock<(T, Made)>);

/// What was read to make an answer.
#[derive(Clone)]
struct Made {
    parts: Parts,
    missed: HashSet<Box<str>>,
    disk: Vec<Read>,
}

impl<T> Default for Told<T> {
    fn default() -> Self {
        Told(OnceLock::new())
    }
}

impl<T: Clone> Clone for Told<T> {
    fn clone(&self) -> Self {
        Told(self.0.clone())
    }
}

impl<T> Told<T> {
    pub fn get(&self) -> Option<&T> {
        let (answer, made) = self.0.get()?;
        seen::note(made.parts);
        made.missed.iter().for_each(|name| seen::missed(name));
        overlay::logged_again(&made.disk);
        Some(answer)
    }

    /// The answer, `make`'s the first time. `make` runs with the cell free, so it may ask for it.
    pub fn get_or_init(&self, make: impl FnOnce() -> T) -> &T {
        if self.0.get().is_none() {
            let ((answer, disk), parts, missed) = seen::apart(|| overlay::held(make));
            let _ = self.0.set((answer, Made { parts, missed, disk }));
        }
        self.get().expect("made above")
    }

    /// Takes over `prior`'s answer, for a run alike in what made it.
    pub fn take(&self, prior: &Self)
    where
        T: Clone,
    {
        if let Some(told) = prior.0.get() {
            let _ = self.0.set(told.clone());
        }
    }
}
