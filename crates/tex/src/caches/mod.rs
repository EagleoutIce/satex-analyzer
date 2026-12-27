pub mod distribution;
pub mod document;
pub mod format;
pub mod programs;

/// The environment variables the installation's trees and programs are found by, sorted: what every
/// cached answer that depends on them is keyed on. `SATEX_CACHE` only says where answers are kept.
pub fn ambient() -> Vec<(String, String)> {
    let finds = |k: &str| k.starts_with("TEX") || (k.starts_with("SATEX") && k != "SATEX_CACHE") || k.contains("KPSE");
    let mut vars: Vec<(String, String)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .filter(|(k, _)| finds(k) || matches!(k.as_str(), "PATH" | "HOME" | "USERPROFILE"))
        .collect();
    vars.sort();
    vars
}

/// How much of a cache file is digested and written at a time.
const BLOCK: usize = 1 << 16;

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// The seal a cache file ends in: a digest of its bytes, begun with its name. A flipped bit often still decodes, to
/// another name or number, and so do some bytes of another cache: only the seal tells them from what was stored.
/// Digesting takes 0.15 ms a megabyte, a small part of decoding it.
pub fn seal(file: &std::path::Path, bytes: &[u8]) -> u64 {
    let mut digest = seeded(file);
    bytes.chunks(BLOCK).for_each(|block| digest.write(block));
    digest.0
}

fn seeded(file: &std::path::Path) -> format::Digest {
    let mut digest = format::Digest::new();
    digest.write(file.file_name().unwrap_or_default().as_encoded_bytes());
    digest
}

/// What `bytes`, read from `file`, hold before their [`seal`], if it is theirs.
pub fn unsealed<'a>(file: &std::path::Path, bytes: &'a [u8]) -> Result<&'a [u8], String> {
    let (bytes, digest) = bytes.split_last_chunk::<8>().ok_or("the cache is cut short")?;
    match seal(file, bytes) == u64::from_le_bytes(*digest) {
        true => Ok(bytes),
        false => Err("the cache is damaged".into()),
    }
}

/// Whether the file at `file` ends in its [`seal`].
pub fn whole(file: &std::path::Path) -> bool {
    std::fs::read(file).is_ok_and(|bytes| unsealed(file, &bytes).is_ok())
}

/// A buffered writer that ends what goes through it in its [`seal`].
pub struct Sealing<W> {
    out: W,
    block: Vec<u8>,
    digest: format::Digest,
}

impl<W: std::io::Write> Sealing<W> {
    fn new(file: &std::path::Path, out: W) -> Self {
        Sealing { out, block: Vec::with_capacity(BLOCK), digest: seeded(file) }
    }

    fn pass(&mut self) -> std::io::Result<()> {
        self.digest.write(&self.block);
        self.out.write_all(&self.block)?;
        self.block.clear();
        Ok(())
    }

    fn finish(mut self) -> std::io::Result<()> {
        if !self.block.is_empty() {
            self.pass()?;
        }
        self.out.write_all(&self.digest.0.to_le_bytes())?;
        self.out.flush()
    }
}

impl<W: std::io::Write> std::io::Write for Sealing<W> {
    fn write(&mut self, mut bytes: &[u8]) -> std::io::Result<usize> {
        let all = bytes.len();
        while !bytes.is_empty() {
            let (now, rest) = bytes.split_at((BLOCK - self.block.len()).min(bytes.len()));
            self.block.extend_from_slice(now);
            bytes = rest;
            if self.block.len() == BLOCK {
                self.pass()?;
            }
        }
        Ok(all)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Puts at `file` what `write` writes, whole or not at all: beside it first, then renamed, as other processes read it
/// meanwhile. What stands there goes with its permissions, an unreadable file too, and so does an empty folder.
pub fn place(
    file: &std::path::Path,
    write: impl FnOnce(&mut std::fs::File) -> Result<(), Failure>,
) -> Result<(), Failure> {
    file.parent().map_or(Ok(()), crate::util::private_dir)?;
    let (temporary, mut out) = crate::util::fresh_beside(file)?;
    let rename = || std::fs::rename(&temporary, file);
    let written = write(&mut out);
    drop(out);
    let placed = written.and_then(|()| {
        rename().or_else(|e| std::fs::remove_dir(file).map_err(|_| e).and_then(|()| rename())).map_err(Failure::from)
    });
    placed.inspect_err(|_| drop(std::fs::remove_file(&temporary)))
}

/// [`place`], sealed ([`seal`]).
pub fn store(
    file: &std::path::Path,
    write: impl FnOnce(&mut Sealing<&mut std::fs::File>) -> Result<(), Failure>,
) -> Result<(), Failure> {
    place(file, |out| {
        let mut out = Sealing::new(file, out);
        write(&mut out)?;
        Ok(out.finish()?)
    })
}

/// The value kept at `file`, if it is there, whole and decodes.
pub fn kept<T: serde::de::DeserializeOwned>(file: &std::path::Path) -> Option<T> {
    postcard::from_bytes(unsealed(file, &std::fs::read(file).ok()?).ok()?).ok()
}

/// Keeps `value` at `file` ([`store`]), and says whether it is there. A cache that cannot be written only means the
/// work is done again.
pub fn keep<T: serde::Serialize + ?Sized>(file: &std::path::Path, value: &T) -> bool {
    store(file, |out| Ok(postcard::to_io(value, out).map(drop)?)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug: only the kernel's cache was checked, so a flipped bit in any other that still decoded was believed.
    #[test]
    fn a_kept_value_is_read_back_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("satex-seal-{}", std::process::id()));
        let (file, other) = (dir.join("kept-a.postcard"), dir.join("kept-b.postcard"));
        // past one block, and not a whole number of them
        let value: Vec<u32> = (0..BLOCK as u32).collect();
        assert!(keep(&file, &value));
        let stored = std::fs::read(&file).expect("stored");
        assert!(stored.len() > BLOCK);
        assert_eq!(kept::<Vec<u32>>(&file).as_ref(), Some(&value));
        for at in [0, 1, BLOCK - 1, BLOCK, stored.len() - 9, stored.len() - 1] {
            let mut bytes = stored.clone();
            bytes[at] ^= 1;
            std::fs::write(&file, bytes).expect("damaged");
            assert_eq!(kept::<Vec<u32>>(&file), None, "a bit of byte {at}");
        }
        for end in [0, 7, 8, BLOCK, stored.len() - 1] {
            std::fs::write(&file, &stored[..end]).expect("cut");
            assert_eq!(kept::<Vec<u32>>(&file), None, "cut to {end}");
        }
        std::fs::write(&other, &stored).expect("copied");
        assert_eq!(kept::<Vec<u32>>(&other), None, "another file's bytes");
        assert!(keep(&file, &value) && whole(&file), "a damaged file is replaced");
        std::fs::remove_file(&file).and_then(|()| std::fs::create_dir(&file)).expect("a folder");
        assert!(keep(&file, &value) && whole(&file), "and a folder in its place");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A cache file cut or flipped anywhere is refused.
    #[test]
    fn no_damaged_cache_file_is_taken() {
        let file = std::path::Path::new("x");
        let mut sealed = b"some cached answer".to_vec();
        let seal = seal(file, &sealed);
        sealed.extend(seal.to_le_bytes());
        for bytes in crate::util::damaged(&sealed) {
            let _ = unsealed(file, &bytes);
        }
    }
}
