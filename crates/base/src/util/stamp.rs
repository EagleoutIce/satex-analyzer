use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The coarsest clock a file's time comes from (FAT: two seconds). Within a tick, new content has the old time.
const TICK: Duration = Duration::from_secs(2);

/// A file's size and time when it was looked at: while they stand, so does what was read of it. One taken
/// within a [`TICK`] of the last change says nothing, as a write in the same tick would not show (git's
/// "racily clean" entries). On Unix the time is the inode's change time joined to the file's own: no tool
/// can set it back, unlike `cp -p` or `touch -r`.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    size: u64,
    /// 0: too young to say.
    time: u64,
}

impl Stamp {
    /// Of `path` now, `None` where nothing is.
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

    /// Whether the file stamped `now` is the one `self` was taken of.
    pub fn same(&self, now: &Stamp) -> bool {
        self.time != 0 && (self.size, self.time) == (now.size, now.time)
    }
}

/// When the file was last written or replaced: on Unix the inode's change time.
fn changed(meta: &std::fs::Metadata) -> Option<SystemTime> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(UNIX_EPOCH + Duration::new(meta.ctime().try_into().ok()?, meta.ctime_nsec() as u32))
    }
    #[cfg(not(unix))]
    meta.modified().ok()
}

/// Whether the file at `path` changed since `start`. One from the future (a clock set back) says nothing.
pub fn changed_since(path: &Path, start: std::time::Instant) -> bool {
    let now = SystemTime::now();
    let changed = std::fs::metadata(path).ok().and_then(|meta| changed(&meta));
    changed.and_then(|at| now.duration_since(at).ok()).is_some_and(|age| age <= start.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file's time tells two contents apart only once the clock has moved on since the write.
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
        // (in doubt a file counts as changed: the write lies more than a look at the clock before the start)
        std::thread::sleep(Duration::from_millis(50));
        let start = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!changed_since(&path, start));
        std::fs::write(&path, "two").unwrap();
        assert!(changed_since(&path, start));
        let _ = std::fs::remove_file(&path);
    }
}
