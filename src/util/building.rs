//! The signs of life of a build others wait for.

/// The build locks this process holds.
pub(crate) static HELD: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A build goes on: the runs waiting for it see its lock file touched, once a second at most.
pub(crate) fn still_building() {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut last = crate::util::lock(&LAST);
    if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1)) {
        return;
    }
    *last = Some(std::time::Instant::now());
    for path in crate::util::lock(&HELD).iter() {
        if let Ok(file) = crate::util::open_rw(path, false) {
            let _ = file.set_modified(std::time::SystemTime::now());
        }
    }
}
