use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The coarsest clock a file's time comes from (FAT: two seconds). Within a tick, new content has the old time.
const TICK: Duration = Duration::from_secs(2);

/// A file's size and time when it was looked at: while they stand, so does what was read of it. One taken
/// within a [`TICK`] of the last change says nothing, as a write in the same tick would not show (git's
/// "racily clean" entries). On Unix the time is the inode's change time joined to the file's own: no tool
/// can set it back, unlike `cp -p` or `touch -r`.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Stamp {
    size: u64,
    /// 0: too young to say.
    time: u64,
}

impl Stamp {
    /// Of `path` now, `None` where nothing is.
    pub(crate) fn of(path: &Path) -> Option<Stamp> {
        Stamp::at(&std::fs::metadata(path).ok()?, SystemTime::now())
    }

    fn at(meta: &std::fs::Metadata, now: SystemTime) -> Option<Stamp> {
        let since = |t: SystemTime| t.duration_since(UNIX_EPOCH).ok();
        let own = since(meta.modified().ok()?)?;
        #[cfg(unix)]
        let (changed, time) = {
            use std::os::unix::fs::MetadataExt;
            let changed = Duration::new(meta.ctime().try_into().ok()?, meta.ctime_nsec() as u32);
            (changed, (own.as_nanos() as u64).rotate_left(32) ^ changed.as_nanos() as u64)
        };
        #[cfg(not(unix))]
        let (changed, time) = (own, own.as_nanos() as u64);
        let settled = since(now)?.checked_sub(changed).is_some_and(|age| age > TICK);
        Some(Stamp { size: meta.len(), time: if settled { time | 1 } else { 0 } })
    }

    /// Whether the file stamped `now` is the one `self` was taken of.
    pub(crate) fn same(&self, now: &Stamp) -> bool {
        self.time != 0 && (self.size, self.time) == (now.size, now.time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: a file's time tells two contents apart only once the clock has moved on since the write.
    /// Bug pinned: two saves of one size within a tick (one second on some file systems) looked alike, and
    /// the server kept the first one's text for the rest of the session.
    #[test]
    fn a_stamp_taken_right_after_a_write_vouches_for_nothing() {
        let path = std::env::temp_dir().join(format!("satex-stamp-{}", std::process::id()));
        std::fs::write(&path, "one").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let after = |seconds| Stamp::at(&meta, SystemTime::now() + Duration::from_secs(seconds)).unwrap();
        assert!(after(10).same(&after(20)));
        assert!(!after(0).same(&after(0)) && !after(0).same(&after(10)) && !after(10).same(&after(0)));
        let _ = std::fs::remove_file(&path);
    }
}
