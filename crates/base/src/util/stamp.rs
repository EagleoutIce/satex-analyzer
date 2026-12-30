use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TICK: Duration = Duration::from_secs(2);

/// A stamp taken within a [`TICK`] of the last change proves nothing, as a second write in that tick would not show.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    size: u64,
    time: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        Stamp::at(&std::fs::metadata(path).ok()?, SystemTime::now())
    }

    fn at(meta: &std::fs::Metadata, now: SystemTime) -> Option<Stamp> {
        let own = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64;
        let changed = changed(meta)?;
        let time = own.rotate_left(32) ^ changed.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64;
        let settled = now.duration_since(changed).is_ok_and(|age| age > TICK);
        Some(Stamp { size: meta.len(), time: if settled { time | 1 } else { 0 } })
    }

    pub fn same(&self, now: &Stamp) -> bool {
        self.time != 0 && (self.size, self.time) == (now.size, now.time)
    }
}

fn changed(meta: &std::fs::Metadata) -> Option<SystemTime> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(UNIX_EPOCH + Duration::new(meta.ctime().try_into().ok()?, meta.ctime_nsec() as u32))
    }
    #[cfg(not(unix))]
    meta.modified().ok()
}

pub fn changed_since(path: &Path, start: std::time::Instant) -> bool {
    let changed = std::fs::metadata(path).ok().and_then(|meta| changed(&meta));
    // Both clocks are read at one moment: a pause between them makes a file written before the start look newer.
    let read = || {
        let (before, now) = (std::time::Instant::now(), SystemTime::now());
        let after = std::time::Instant::now();
        (after - before, now, after)
    };
    let Some((_, now, at)) = (0..8).map(|_| read()).min_by_key(|r| r.0) else { return true };
    changed.and_then(|c| now.duration_since(c).ok()).is_some_and(|age| age <= at.saturating_duration_since(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file's time tells two contents apart only once the clock has moved on since the write.
    /// Bug pinned: two saves of one size within a tick (one second on some file systems) looked alike, and
    /// the server kept the first one's text for the rest of the session.
    #[test]
    fn a_stamp_taken_right_after_a_write_vouches_for_nothing() {
        let dir = crate::util::TestDir::new("stamp");
        let path = dir.join("file");
        std::fs::write(&path, "one").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let after = |seconds| Stamp::at(&meta, SystemTime::now() + Duration::from_secs(seconds)).unwrap();
        assert!(after(10).same(&after(20)));
        assert!(!after(0).same(&after(0)) && !after(0).same(&after(10)) && !after(10).same(&after(0)));
        std::thread::sleep(Duration::from_millis(50));
        let start = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!changed_since(&path, start));
        std::fs::write(&path, "two").unwrap();
        assert!(changed_since(&path, start));
    }
}
