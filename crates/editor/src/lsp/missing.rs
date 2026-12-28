use std::sync::{Arc, Mutex};

use crossbeam_channel::Sender;
use lsp_server::{Notification, Request};

use super::store::{Store, answered};
use crate::project::config::{Config, Consent};

pub(super) const NOTE: &str = "satex/missing";
pub(super) const ID: &str = "satex-missing";

pub(super) struct Missing {
    cfg: Arc<Config>,
    choice: Consent,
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

pub(super) struct Then {
    pub(super) say: Box<dyn Fn(&str) + Send>,
    pub(super) arrived: Sender<super::EngineMsg>,
}
