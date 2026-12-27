//! The editor's side of [`store`](super::store): what a run lacked is asked about once a session, downloaded beside
//! the server, and the documents run again with it.

use std::sync::{Arc, Mutex};

use crossbeam_channel::Sender;
use lsp_server::{Notification, Request};

use super::store::{Store, answered};
use crate::project::config::{Config, Consent};

/// The engine's word of files a run lacked: `{files}`, each once a session.
pub(super) const NOTE: &str = "satex/missing";
/// The id of the question.
pub(super) const ID: &str = "satex-missing";

pub(super) struct Missing {
    cfg: Arc<Config>,
    choice: Consent,
    /// What waits for the answer, the next note or a server that did not answer.
    files: Arc<Mutex<Vec<String>>>,
    asked: bool,
}

impl Missing {
    pub(super) fn new(cfg: &Config) -> Missing {
        Missing {
            choice: cfg.texmf.missing,
            files: Arc::default(),
            asked: crate::caches::background::opted_out(|name| std::env::var_os(name)),
            cfg: Arc::new(cfg.clone()),
        }
    }

    /// Takes the files of a [`NOTE`]: the question to send, the first time one is due.
    pub(super) fn lacked(&mut self, note: &Notification, then: Then) -> Option<Request> {
        let files = note.params["files"].as_array().into_iter().flatten();
        crate::util::lock(&self.files).extend(files.filter_map(|f| Some(f.as_str()?.to_string())));
        match self.choice {
            Consent::No => None,
            Consent::Yes => {
                self.download(then);
                None
            }
            Consent::Ask if self.asked => None,
            Consent::Ask => {
                self.asked = true;
                let message = Store::new(&self.cfg)?.question(&crate::util::lock(&self.files));
                Some(super::question(ID, &message, &["Yes", "Never", "Not now"]))
            }
        }
    }

    /// The answer, kept in the user's config. A dismissed question is asked again in the next session.
    pub(super) fn answered(&mut self, title: Option<&str>, then: Then) {
        self.choice = match title {
            Some("Yes") => Consent::Yes,
            Some("Never") => Consent::No,
            _ => return,
        };
        if let Err(why) = answered(self.choice, crate::project::config::global_config_file().as_deref()) {
            (then.say)(&why);
        }
        if self.choice == Consent::Yes {
            self.download(then);
        }
    }

    /// Downloads what waits, one download at a time. What did not come waits for the next note.
    fn download(&mut self, then: Then) {
        let (cfg, files) = (self.cfg.clone(), self.files.clone());
        std::thread::spawn(move || {
            static ONE: Mutex<()> = Mutex::new(());
            let _one = crate::util::lock(&ONE);
            let Some(store) = Store::new(&cfg) else { return };
            let wanted = std::mem::take(&mut *crate::util::lock(&files));
            let brought = store.bring(&wanted, &mut |text| (then.say)(text));
            crate::util::lock(&files).extend(brought.lacking);
            if brought.arrived {
                let _ = then.arrived.send(super::EngineMsg::Files);
            }
        });
    }
}

/// Who hears of a download.
pub(super) struct Then {
    /// A line for the person.
    pub(super) say: Box<dyn Fn(&str) + Send>,
    /// The engine, told that files changed.
    pub(super) arrived: Sender<super::EngineMsg>,
}
