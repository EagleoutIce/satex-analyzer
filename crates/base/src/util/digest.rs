//! A digest of bytes that is the same in every process: what caches and stored texts compare.

use serde::Serialize;

const K: u64 = 0x9e37_79b9_7f4a_7c15;

#[inline]
fn mix(h: u64, word: u64) -> u64 {
    (h ^ word).wrapping_mul(K).rotate_left(29)
}

pub fn bytes_hash(bytes: &[u8]) -> u64 {
    let (chunks, remainder) = bytes.as_chunks::<8>();
    let mut h = (bytes.len() as u64).wrapping_mul(K);
    for &chunk in chunks {
        h = mix(h, u64::from_le_bytes(chunk));
    }
    for &byte in remainder {
        h = mix(h, u64::from(byte) | 0x100);
    }
    h ^ (h >> 31)
}

pub struct Digest(pub u64);

impl Digest {
    pub fn new() -> Digest {
        Digest(0xcbf2_9ce4_8422_2325)
    }
    /// The length is hashed too, so `ab`,`c` differs from `a`,`bc`.
    pub fn write(&mut self, bytes: &[u8]) {
        self.0 = mix(self.0, bytes_hash(bytes));
    }
    #[inline]
    pub fn word(&mut self, word: u64) {
        self.0 = mix(self.0, word);
    }
    pub fn put<T: Serialize + ?Sized>(&mut self, value: &T) {
        // The buffer is taken while in use, as serializing may itself ask for a digest.
        thread_local!(static BUFFER: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) });
        let mut buffer = BUFFER.take();
        buffer.clear();
        let written = postcard::to_extend(value, buffer).unwrap_or_default();
        self.write(&written);
        BUFFER.set(written);
    }
}

impl Default for Digest {
    fn default() -> Self {
        Self::new()
    }
}

pub fn sha512(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha512::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
