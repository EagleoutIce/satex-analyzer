//! When one more process may start beside those that run, so that together they fit the machine's memory.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Bytes the system can still give. Enough where it does not say.
pub fn spare_memory() -> u64 {
    let kb = |text: String| {
        text.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix(" kB")?.parse().ok())
    };
    std::fs::read_to_string("/proc/meminfo").ok().and_then(kb).map_or(u64::MAX, |kb: u64| kb << 10)
}

/// Runs side by side, oldest first. None starts beside another with less than `needs` bytes free, and with less than
/// half of that free the newest gives way. The oldest always goes on, so the work ends.
pub struct Room<S = fn() -> u64> {
    needs: u64,
    spare: S,
    running: Mutex<(u64, Vec<u64>)>,
    left: Condvar,
}

impl Room {
    pub fn new(needs: u64) -> Self {
        Room::with(needs, spare_memory)
    }
}

impl<S: Fn() -> u64> Room<S> {
    pub fn with(needs: u64, spare: S) -> Self {
        Room { needs, spare, running: Mutex::default(), left: Condvar::new() }
    }

    /// Returns once the calling thread's run may start.
    pub fn start(&self) -> Turn<'_, S> {
        let mut running = super::lock(&self.running);
        while !running.1.is_empty() && (self.spare)() < self.needs {
            running = self.left.wait_timeout(running, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
        }
        running.0 += 1;
        let id = running.0;
        running.1.push(id);
        Turn { room: self, id }
    }
}

/// One run, until dropped.
pub struct Turn<'r, S: Fn() -> u64 = fn() -> u64> {
    room: &'r Room<S>,
    id: u64,
}

impl<S: Fn() -> u64> Turn<'_, S> {
    /// Whether this run has to end, to be made again later.
    pub fn gives_way(&self) -> bool {
        let newest_of_many = {
            let running = super::lock(&self.room.running);
            running.1.len() > 1 && running.1.last() == Some(&self.id)
        };
        newest_of_many && (self.room.spare)() < self.room.needs / 2
    }
}

impl<S: Fn() -> u64> Drop for Turn<'_, S> {
    fn drop(&mut self) {
        super::lock(&self.room.running).1.retain(|&id| id != self.id);
        self.room.left.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    #[test]
    fn short_of_memory_the_newest_run_gives_way_and_the_oldest_goes_on() {
        let free = AtomicU64::new(100);
        let room = Room::with(40, || free.load(SeqCst));
        let (old, new) = (room.start(), room.start());
        assert!(!old.gives_way() && !new.gives_way());
        free.store(10, SeqCst);
        assert!(!old.gives_way() && new.gives_way());
        drop(new);
        assert!(!old.gives_way());
    }

    #[test]
    fn a_run_waits_for_memory_only_beside_another() {
        let room = Room::with(40, || 0);
        let first = room.start();
        let begun = AtomicU64::new(0);
        std::thread::scope(|s| {
            s.spawn(|| {
                let _second = room.start();
                begun.store(1, SeqCst);
            });
            assert_eq!(begun.load(SeqCst), 0);
            drop(first);
        });
        assert_eq!(begun.load(SeqCst), 1);
    }
}
