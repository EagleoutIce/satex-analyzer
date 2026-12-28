//! Hash collections with fixed keys: iteration order is the same every run. With the std's
//! random keys, about one run in eight took other paths.

#[derive(Default, Clone, Copy)]
pub struct NameHash;

pub struct NameHasher(u64);

impl std::hash::BuildHasher for NameHash {
    type Hasher = NameHasher;
    fn build_hasher(&self) -> NameHasher {
        NameHasher(0)
    }
}

impl std::hash::Hasher for NameHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for &c in chunks {
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(c)).wrapping_mul(K);
        }
        let mut tail = 0u64;
        for &b in remainder {
            tail = tail << 8 | u64::from(b);
        }
        self.0 = (self.0.rotate_left(5) ^ tail).wrapping_mul(K);
    }
    fn write_u64(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u16(&mut self, w: u16) {
        self.write_u64(u64::from(w));
    }
    fn write_u8(&mut self, w: u8) {
        self.write_u64(u64::from(w));
    }
    fn write_u32(&mut self, w: u32) {
        self.write_u64(u64::from(w));
    }
    fn write_usize(&mut self, w: usize) {
        self.write_u64(w as u64);
    }
    fn write_isize(&mut self, w: isize) {
        self.write_u64(w as u64);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}

pub type Hasher = NameHash;
pub type HashMap<K, V> = std::collections::HashMap<K, V, Hasher>;
pub type HashSet<K> = std::collections::HashSet<K, Hasher>;
/// Only for tables looked up or sorted before iterating.
pub type LookupMap<K, V> = std::collections::HashMap<K, V, NameHash>;
pub type LookupSet<K> = std::collections::HashSet<K, NameHash>;
pub type SharedMap<K, V> = rpds::HashTrieMap<K, V, archery::RcK, NameHash>;

/// A map that clones share, for per-site tables. Writes go to a front table, which freezes into a shared layer when
/// full or settled. Layers of similar size merge ([`SPREAD`]). Newer layers win.
pub struct HotMap<K, V> {
    layers: Vec<std::rc::Rc<LookupMap<K, V>>>,
    hot: LookupMap<K, V>,
    renewed: usize,
}

const HOT: usize = 1 << 16;
const SPREAD: usize = 8;

impl<K: Eq + std::hash::Hash + Clone, V: Clone> HotMap<K, V> {
    pub fn get(&self, key: &K) -> Option<&V> {
        self.hot.get(key).or_else(|| self.layers.iter().rev().find_map(|l| l.get(key)))
    }

    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        if self.hot.len() >= HOT {
            self.settle();
        }
        match self.hot.entry(key.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => Some(e.into_mut()),
            std::collections::hash_map::Entry::Vacant(e) => {
                Some(e.insert(self.layers.iter().rev().find_map(|l| l.get(key))?.clone()))
            }
        }
    }

    pub fn get_or_insert_with(&mut self, key: &K, make: impl FnOnce() -> V) -> &mut V {
        if self.hot.len() >= HOT {
            self.settle();
        }
        match self.hot.entry(key.clone()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(self.layers.iter().rev().find_map(|l| l.get(key)).cloned().unwrap_or_else(make))
            }
        }
    }

    pub fn insert_mut(&mut self, key: K, value: V) {
        self.insert_get(key, value);
    }

    pub fn insert_get(&mut self, key: K, value: V) -> &mut V {
        if self.hot.len() >= HOT {
            self.settle();
        }
        match self.hot.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                e.insert(value);
                e.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(e) => e.insert(value),
        }
    }

    pub fn remove(&mut self, key: &K) {
        self.hot.remove(key);
        for layer in &mut self.layers {
            if layer.contains_key(key) {
                std::rc::Rc::make_mut(layer).remove(key);
            }
        }
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.get(key).is_some()
    }

    pub fn differing(&self, other: &Self) -> Vec<K>
    where
        V: PartialEq,
    {
        let shared = self.layers.iter().zip(&other.layers).take_while(|(a, b)| std::rc::Rc::ptr_eq(a, b)).count();
        let keys = |m: &'_ Self| -> LookupSet<K> {
            let own = m.layers[shared..].iter().flat_map(|l| l.keys()).chain(m.hot.keys());
            own.filter(|k| self.get(k) != other.get(k)).cloned().collect()
        };
        keys(self).union(&keys(other)).cloned().collect()
    }

    pub fn settle(&mut self) {
        if self.hot.is_empty() {
            return;
        }
        let full = std::mem::take(&mut self.hot);
        self.hot.reserve(full.len());
        self.layers.push(std::rc::Rc::new(full));
        while let [.., older, newer] = self.layers.as_slice()
            && older.len() <= SPREAD * newer.len()
        {
            let newer = self.layers.pop().expect("two layers");
            let older = self.layers.pop().expect("two layers");
            self.renewed = self.renewed.min(self.layers.len());
            count_shared::<_, (K, V)>(&older, older.len());
            let mut merged = std::rc::Rc::unwrap_or_clone(older);
            merged.reserve(newer.len());
            match std::rc::Rc::try_unwrap(newer) {
                Ok(newer) => merged.extend(newer),
                Err(newer) => merged.extend(newer.iter().map(|(k, v)| (k.clone(), v.clone()))),
            }
            self.layers.push(std::rc::Rc::new(merged));
        }
    }

    /// Always pass the same `f`: only entries written since the last call are visited.
    pub fn renew(&mut self, f: impl Fn(&mut V)) {
        let mut written: LookupMap<K, V> = Default::default();
        for layer in self.layers.drain(self.renewed..) {
            let layer = std::rc::Rc::unwrap_or_clone(layer);
            match written.is_empty() {
                true => written = layer,
                false => written.extend(layer),
            }
        }
        match written.is_empty() {
            true => written = std::mem::take(&mut self.hot),
            false => written.extend(self.hot.drain()),
        }
        written.values_mut().for_each(f);
        self.hot = written;
        self.settle();
        self.renewed = self.layers.len();
    }

    pub fn size(&self) -> usize {
        self.iter().count()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        let tables = std::iter::once(&self.hot).chain(self.layers.iter().rev().map(|l| &**l));
        tables.enumerate().flat_map(move |(i, table)| {
            table.iter().filter(move |(k, _)| {
                !(i > 0 && self.hot.contains_key(k))
                    && !self.layers.iter().rev().take(i.saturating_sub(1)).any(|l| l.contains_key(k))
            })
        })
    }
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> Clone for HotMap<K, V> {
    fn clone(&self) -> Self {
        let hot = if self.hot.is_empty() { LookupMap::default() } else { self.hot.clone() };
        HotMap { layers: self.layers.clone(), hot, renewed: self.renewed }
    }
}

impl<K: Eq + std::hash::Hash, V> Default for HotMap<K, V> {
    fn default() -> Self {
        HotMap { layers: Vec::new(), hot: Default::default(), renewed: 0 }
    }
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone> FromIterator<(K, V)> for HotMap<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let layer: LookupMap<K, V> = entries.into_iter().collect();
        HotMap {
            layers: if layer.is_empty() { Vec::new() } else { vec![std::rc::Rc::new(layer)] },
            hot: Default::default(),
            renewed: 0,
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone, V: Clone + PartialEq> PartialEq for HotMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.size() == other.size() && self.iter().all(|(k, v)| other.get(k) == Some(v))
    }
}

impl<K: Eq + std::hash::Hash + Clone + serde::Serialize + 'static, V: Clone + serde::Serialize + 'static>
    serde::Serialize for HotMap<K, V>
{
    /// Sorted by key hash, as cache files are compared by bytes and layers must not change them.
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use std::hash::BuildHasher;
        if shared::states() {
            return (shared::all::Of(&self.layers), &self.hot).serialize(s);
        }
        let mut all: Vec<(u64, &K, &V)> = match (self.layers.as_slice(), self.hot.is_empty()) {
            ([], _) => self.hot.iter().map(|(k, v)| (Hasher::default().hash_one(k), k, v)).collect(),
            ([one], true) => one.iter().map(|(k, v)| (Hasher::default().hash_one(k), k, v)).collect(),
            _ => self.iter().map(|(k, v)| (Hasher::default().hash_one(k), k, v)).collect(),
        };
        all.sort_unstable_by_key(|e| e.0);
        s.collect_map(all.into_iter().map(|(_, k, v)| (k, v)))
    }
}

impl<
    'de,
    K: Eq + std::hash::Hash + Clone + serde::Deserialize<'de> + 'static,
    V: Clone + serde::Deserialize<'de> + 'static,
> serde::Deserialize<'de> for HotMap<K, V>
{
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if shared::states() {
            let (shared::all::Read(layers), hot) = serde::Deserialize::deserialize(d)?;
            return Ok(HotMap { layers, hot, renewed: 0 });
        }
        let layer: LookupMap<K, V> = serde::Deserialize::deserialize(d)?;
        Ok(std::iter::empty().chain(layer).collect())
    }
}

#[cfg(test)]
mod hot_map_tests {
    use super::HotMap;

    #[test]
    fn layers_read_as_one_map() {
        let mut map: HotMap<u32, u32> = HotMap::default();
        let mut model = std::collections::HashMap::new();
        let mut saved: Vec<(HotMap<u32, u32>, std::collections::HashMap<u32, u32>)> = Vec::new();
        let mut x: u64 = 7;
        for step in 0..60_000u32 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let key = ((x >> 33) % 5_000) as u32;
            match (x >> 20) % 16 {
                0 => map.settle(),
                1 => {
                    map.remove(&key);
                    model.remove(&key);
                }
                2 => {
                    if let Some(v) = map.get_mut(&key) {
                        *v += 1;
                        *model.get_mut(&key).expect("model has it") += 1;
                    }
                }
                3 if step % 997 == 0 => saved.push((map.clone(), model.clone())),
                4 => {
                    *map.get_or_insert_with(&key, || step) += 1;
                    *model.entry(key).or_insert(step) += 1;
                }
                _ => {
                    map.insert_mut(key, step);
                    model.insert(key, step);
                }
            }
            assert_eq!(map.get(&key), model.get(&key), "step {step}");
        }
        for (old, want) in saved.iter().chain([&(map, model)]) {
            assert_eq!(old.size(), want.len());
            assert!(want.iter().all(|(k, v)| old.get(k) == Some(v)));
            assert!(old.iter().all(|(k, v)| want.get(k) == Some(v)));
        }
    }

    #[test]
    fn renewing_reaches_every_entry_and_looks_only_at_new_ones() {
        let mut map: HotMap<u32, u32> = HotMap::default();
        let looked = std::cell::Cell::new(0);
        let renew = |map: &mut HotMap<u32, u32>| {
            looked.set(0);
            map.renew(|v| {
                looked.set(looked.get() + 1);
                *v -= *v % 10;
            });
            looked.get()
        };
        let (old, new) = (1_000u32, 10u32);
        for round in 0..20u32 {
            (0..old).step_by(1 + round as usize).for_each(|k| map.insert_mut(k, k * 10 + 1));
            map.settle();
            *map.get_mut(&0).expect("inserted") += 2;
            map.remove(&1);
            let before = map.clone();
            let (entries, seen) = (map.size(), renew(&mut map));
            assert!(seen <= entries + 1, "round {round}: {seen} of {entries}");
            assert!(before.get(&0).is_some_and(|v| v % 10 == 3));
            assert!(map.iter().all(|(k, v)| *v == k * 10), "round {round}");
            assert_eq!(map.size(), entries);
            (old..old + new).for_each(|k| map.insert_mut(k + round * new, 1));
            assert!(renew(&mut map) == new as usize, "only the new ones");
            (old..old + new).for_each(|k| map.insert_mut(k + round * new, (k + round * new) * 10));
        }
    }

    #[test]
    fn insert_get_gives_the_entry_it_wrote() {
        let mut map: HotMap<u32, u32> = HotMap::default();
        *map.insert_get(1, 10) += 1;
        assert_eq!(map.get(&1), Some(&11));
        *map.insert_get(1, 20) += 1;
        assert_eq!(map.get(&1), Some(&21));
        map.settle();
        *map.insert_get(1, 30) += 1;
        assert_eq!((map.get(&1), map.size()), (Some(&31), 1));
    }

    #[test]
    fn settled_room_stays_with_the_map() {
        let mut map: HotMap<u32, u32> = HotMap::default();
        (0..super::HOT as u32 + 1).for_each(|k| map.insert_mut(k, k));
        assert!(map.hot.capacity() >= super::HOT, "the front table keeps its size");
        map.settle();
        let copy = map.clone();
        assert_eq!(copy.hot.capacity(), 0, "a copy holds no spare room");
        assert_eq!((copy.size(), map.size()), (super::HOT + 1, super::HOT + 1));
    }
}

#[cfg(test)]
mod chunked_tests {
    #[test]
    fn later_chunks_are_made_whole() {
        const CHUNK: usize = super::Chunked::<u64>::CHUNK;
        let mut list: super::Chunked<u64> = super::Chunked::default();
        list.push(1);
        assert!(list.0[0].capacity() < CHUNK, "the first chunk grows as needed");
        (1..=CHUNK as u64).for_each(|i| list.push(i));
        assert_eq!(list.0[1].capacity(), CHUNK);
        assert_eq!((list.len(), list[CHUNK]), (CHUNK + 1, CHUNK as u64));
    }
}

#[derive(Default, Debug)]
pub struct Mutex<T>(pub std::sync::Mutex<T>);

impl<T: Clone> Clone for Mutex<T> {
    fn clone(&self) -> Self {
        Mutex(std::sync::Mutex::new(crate::util::lock(&self.0).clone()))
    }
}

/// Copies share chunks until one is written, as a checkpoint copies every binding.
#[derive(Clone, Debug)]
pub struct Chunked<T>(Vec<std::rc::Rc<Vec<T>>>, usize, std::marker::PhantomData<T>);

impl<T> Chunked<T> {
    /// Small on purpose: the first write after a copy copies the whole chunk.
    pub const CHUNK: usize = {
        let size = if std::mem::size_of::<T>() == 0 { 1 } else { std::mem::size_of::<T>() };
        let n = (CHUNK_BYTES / size).next_power_of_two();
        if n < 8 { 8 } else { n }
    };
}

thread_local! {
    static COPIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn copied() -> usize {
    COPIED.get()
}

fn count_shared<L, T>(list: &std::rc::Rc<L>, n: usize) {
    if std::rc::Rc::strong_count(list) > 1 {
        // Wraps, so only differences of two readings mean anything.
        COPIED.set(COPIED.get().wrapping_add(n * std::mem::size_of::<T>()));
    }
}

fn own<T: Clone>(chunk: &mut std::rc::Rc<Vec<T>>) -> &mut Vec<T> {
    count_shared::<_, T>(chunk, chunk.len());
    std::rc::Rc::make_mut(chunk)
}

const CHUNK_BYTES: usize = 4096;

impl<T: 'static> Chunked<T> {
    fn shared<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        T: serde::Serialize,
    {
        serde::Serialize::serialize(&(shared::all::Of(&self.0[..self.1.div_ceil(Self::CHUNK)]), self.1), s)
    }

    fn read_shared<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error>
    where
        T: serde::Deserialize<'de>,
    {
        let (shared::all::Read(chunks), n) = serde::Deserialize::deserialize(d)?;
        Ok(Chunked(chunks, n, std::marker::PhantomData))
    }
}

impl<T: serde::Serialize + 'static> serde::Serialize for Chunked<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.shared(s)
    }
}

impl<'de, T: serde::Deserialize<'de> + 'static> serde::Deserialize<'de> for Chunked<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::read_shared(d)
    }
}

pub type Str = &'static str;

pub mod leaked {
    pub fn serialize<S: serde::Serializer>(t: &&'static str, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(t)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
        let t: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(d)?;
        Ok(crate::util::leak(&t))
    }
}

pub mod leaked_first {
    pub fn serialize<S: serde::Serializer, K: serde::Serialize>(
        v: &Option<(super::Str, K)>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(v, s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>, K: serde::Deserialize<'de>>(
        d: D,
    ) -> Result<Option<(super::Str, K)>, D::Error> {
        let v: Option<(String, K)> = serde::Deserialize::deserialize(d)?;
        Ok(v.map(|(t, k)| (crate::util::leak(&t), k)))
    }
}

pub fn seq<S: serde::Serializer, T: serde::Serialize>(
    items: impl IntoIterator<Item = T>,
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_seq(items.into_iter().collect::<Vec<_>>())
}

pub mod leaked_map {
    use serde::{Deserialize, Serialize};
    pub fn serialize<S: serde::Serializer, K: Serialize, V: Serialize>(
        v: &super::HashMap<(super::Str, K), V>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        super::seq(v, s)
    }
    pub fn deserialize<
        'de,
        D: serde::Deserializer<'de>,
        K: Deserialize<'de> + Eq + std::hash::Hash,
        V: Deserialize<'de>,
    >(
        d: D,
    ) -> Result<super::HashMap<(super::Str, K), V>, D::Error> {
        let v: Vec<((String, K), V)> = Deserialize::deserialize(d)?;
        Ok(v.into_iter().map(|((t, k), v)| ((crate::util::leak(&t), k), v)).collect())
    }
}

pub mod leaked_pairs {
    pub fn serialize<S: serde::Serializer, K: serde::Serialize>(
        v: &[(K, super::Str)],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(v, s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>, K: serde::Deserialize<'de>>(
        d: D,
    ) -> Result<Vec<(K, super::Str)>, D::Error> {
        let v: Vec<(K, String)> = serde::Deserialize::deserialize(d)?;
        Ok(v.into_iter().map(|(k, t)| (k, crate::util::leak(&t))).collect())
    }
}

pub mod datetime {
    type Raw = Option<(i128, i32)>;
    pub fn serialize<S: serde::Serializer>(t: &Option<time::OffsetDateTime>, s: S) -> Result<S::Ok, S::Error> {
        let raw: Raw = t.map(|t| (t.unix_timestamp_nanos(), t.offset().whole_seconds()));
        serde::Serialize::serialize(&raw, s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<time::OffsetDateTime>, D::Error> {
        let raw: Raw = serde::Deserialize::deserialize(d)?;
        raw.map(|(nanos, offset)| {
            let at = time::OffsetDateTime::from_unix_timestamp_nanos(nanos).map_err(serde::de::Error::custom)?;
            let offset = time::UtcOffset::from_whole_seconds(offset).map_err(serde::de::Error::custom)?;
            Ok(at.to_offset(offset))
        })
        .transpose()
    }
}

pub mod json {
    pub fn serialize<S: serde::Serializer, T: serde::Serialize>(t: &T, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&serde_json::to_string(t).map_err(serde::ser::Error::custom)?)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<T, D::Error> {
        let text: std::borrow::Cow<'de, str> = serde::Deserialize::deserialize(d)?;
        serde_json::from_str(&text).map_err(serde::de::Error::custom)
    }
}

pub mod shared {
    use serde::de::DeserializeOwned;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    #[derive(Clone)]
    pub enum Kept {
        Rc(Rc<dyn Any>),
    }

    pub trait Ptr: Clone {
        fn addr(&self) -> usize;
        fn keep(&self) -> Kept;
        fn kept(k: &Kept) -> Option<Self>;
        fn others(k: &Kept) -> usize;
    }

    pub trait Put: Ptr {
        fn put<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error>;
    }

    pub trait Take<'de>: Ptr {
        fn take<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error>;
    }

    pub trait Listed: Serialize + DeserializeOwned + 'static {
        fn write<S: Serializer>(list: &[Self], s: S) -> Result<S::Ok, S::Error> {
            list.serialize(s)
        }
        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Rc<[Self]>, D::Error> {
            Vec::deserialize(d).map(Rc::from)
        }
    }

    pub trait Counted: Serialize + DeserializeOwned + 'static {}
    impl<T: Counted> Listed for (T, u32) {}
    pub trait InLists: Serialize + DeserializeOwned + 'static {}
    impl<T: InLists> Listed for Vec<T> {}
    impl Listed for char {}

    impl<T: Listed> Put for Rc<[T]> {
        fn put<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            T::write(self, s)
        }
    }

    impl<'de, T: Listed> Take<'de> for Rc<[T]> {
        fn take<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            T::read(d)
        }
    }

    impl<T: Serialize + 'static> Put for Rc<T> {
        fn put<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            (**self).serialize(s)
        }
    }

    impl<'de, T: Deserialize<'de> + 'static> Take<'de> for Rc<T> {
        fn take<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            T::deserialize(d).map(Rc::new)
        }
    }

    impl<T: 'static> Ptr for Rc<[T]> {
        fn addr(&self) -> usize {
            Rc::as_ptr(self) as *const () as usize
        }
        fn keep(&self) -> Kept {
            Kept::Rc(Rc::new(self.clone()))
        }
        fn kept(k: &Kept) -> Option<Self> {
            match k {
                Kept::Rc(rc) => rc.downcast_ref::<Self>().cloned(),
            }
        }
        fn others(k: &Kept) -> usize {
            match k {
                Kept::Rc(rc) => rc.downcast_ref::<Self>().map_or(0, |p| Rc::strong_count(p) - 1),
            }
        }
    }

    impl<T: 'static> Ptr for Rc<T> {
        fn addr(&self) -> usize {
            Rc::as_ptr(self) as usize
        }
        fn keep(&self) -> Kept {
            Kept::Rc(self.clone())
        }
        fn kept(k: &Kept) -> Option<Self> {
            match k {
                Kept::Rc(rc) => rc.clone().downcast().ok(),
            }
        }
        fn others(k: &Kept) -> usize {
            match k {
                Kept::Rc(rc) => Rc::strong_count(rc) - 1,
            }
        }
    }

    #[derive(Default)]
    struct Table {
        ids: super::LookupMap<usize, u32>,
        all: Vec<Kept>,
        others: Vec<fn(&Kept) -> usize>,
        names: Option<Box<dyn Any>>,
        read: Option<Box<dyn Any>>,
        states: bool,
        moved: Vec<bool>,
        held: Option<Rc<Table>>,
        done: Option<Rc<Done>>,
    }

    /// A later value holding the same pointer gets the same one back.
    #[derive(Default)]
    pub struct Done {
        ids: super::LookupMap<usize, u32>,
        all: Vec<Pair>,
        swept: usize,
    }

    type Pair = (Kept, Option<Kept>, fn(&Kept) -> usize);

    impl Done {
        fn at(&self, addr: usize) -> Option<(u32, bool)> {
            self.ids.get(&addr).map(|&i| (i, self.all[i as usize].1.is_some()))
        }

        fn sweep(&mut self) {
            if self.all.len() <= 2 * self.swept {
                return;
            }
            let mut left = vec![None; self.all.len()];
            let mut kept = Vec::new();
            for (i, pair) in std::mem::take(&mut self.all).into_iter().enumerate() {
                if pair.2(&pair.0) > 0 {
                    left[i] = Some(kept.len() as u32);
                    kept.push(pair);
                }
            }
            self.ids.retain(|_, i| left[*i as usize].map(|at| *i = at).is_some());
            (self.swept, self.all) = (kept.len(), kept);
        }
    }

    impl Table {
        fn whole(&self, at: usize) -> Option<u32> {
            self.ids.get(&at).copied().filter(|&id| !self.moved[id as usize])
        }
    }

    thread_local! {
        static TABLE: RefCell<Option<Table>> = const { RefCell::new(None) };
        static MOVES: Cell<u64> = const { Cell::new(0) };
        static PLACES: Cell<u64> = const { Cell::new(0) };
    }

    fn within<R>(table: Table, f: impl FnOnce() -> R) -> (R, Table) {
        let (result, table) = crate::util::slot::within(&TABLE, Some(table), f);
        (result, table.unwrap_or_default())
    }

    pub fn with<R>(f: impl FnOnce() -> R) -> R {
        within(Table::default(), f).0
    }

    /// A writer must call this when it writes something else for a value than it is.
    pub fn moved() {
        PLACES.set(PLACES.get() + 1);
        holds_moved();
    }

    fn holds_moved() {
        MOVES.set(MOVES.get() + 1);
    }

    pub fn places() -> u64 {
        PLACES.get()
    }

    /// A pointer to what no writer changed reads back as the same pointer. `None` if a writer fails.
    pub fn rewritten<T: Serialize + DeserializeOwned>(v: &T) -> Option<T> {
        rewritten_after(v, &mut Done::default())
    }

    pub fn rewritten_after<T: Serialize + DeserializeOwned>(v: &T, done: &mut Done) -> Option<T> {
        done.sweep();
        let before = Rc::new(std::mem::take(done));
        let states = |held| Table { states: true, held, done: Some(before.clone()), ..Table::default() };
        let size = postcard::ser_flavors::Size::default();
        let (met, mut first) = within(states(None), || postcard::serialize_with_flavor(v, size));
        met.ok()?;
        first.done = None;
        let first = Rc::new(first);
        let (bytes, mut written) = within(states(Some(first.clone())), || postcard::to_allocvec(v));
        let bytes = bytes.ok()?;
        let (back, mut read) = within(states(Some(first.clone())), || postcard::from_bytes(&bytes).ok());
        let back = back?;
        (written.done, read.done) = (None, None);
        *done = Rc::into_inner(before).expect("held by the tables alone");
        let whole =
            first.ids.iter().filter(|(_, id)| !first.moved[**id as usize]).map(|(at, id)| (at, id, &*first, None));
        let moved = written.ids.iter().map(|(at, id)| (at, id, &written, Some(&read)));
        for (&at, &id, table, read) in whole.chain(moved) {
            let id = id as usize;
            done.ids.insert(at, done.all.len() as u32);
            done.all.push((table.all[id].clone(), read.map(|r| r.all[id].clone()), table.others[id]));
        }
        Some(back)
    }

    /// Shared chunks and layers are written once, so the bytes depend on how each state was built.
    pub fn with_states<R>(f: impl FnOnce() -> R) -> R {
        within(Table { states: true, ..Table::default() }, f).0
    }

    pub fn shares() -> bool {
        TABLE.with_borrow(Option::is_some)
    }

    pub fn states() -> bool {
        TABLE.with_borrow(|t| t.as_ref().is_some_and(|t| t.states))
    }

    struct Inner<P>(P);

    impl<P: Put> Serialize for Inner<&P> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            self.0.put(s)
        }
    }

    impl<'de, P: Take<'de>> Deserialize<'de> for Inner<P> {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            P::take(d).map(Inner)
        }
    }

    #[derive(Serialize)]
    enum Out<T> {
        New(T),
        Seen(u32),
        Held(u32),
        Done(u32),
    }

    #[derive(Deserialize)]
    enum In<T> {
        New(T),
        Seen(u32),
        /// Valid only between two steps of [`rewritten`], never store it.
        Held(u32),
        Done(u32),
    }

    pub fn last_names<N: Clone + 'static>(names: &N) -> Option<N> {
        TABLE.with_borrow_mut(|t| {
            let last = t.as_mut()?.names.replace(Box::new(names.clone()))?;
            last.downcast().ok().map(|last| *last)
        })
    }

    pub fn last_read<T: Clone + 'static>() -> Option<T> {
        TABLE.with_borrow(|t| t.as_ref()?.read.as_ref()?.downcast_ref().cloned())
    }

    pub fn read_last<T: 'static>(value: T) {
        TABLE.with_borrow_mut(|t| t.as_mut().map(|t| t.read = Some(Box::new(value))));
    }

    pub fn serialize<S: Serializer, P: Put>(p: &P, s: S) -> Result<S::Ok, S::Error> {
        let at = p.addr().rotate_right(4);
        let known = TABLE.with_borrow(|t| {
            t.as_ref().map(|t| {
                if let Some((id, moves)) = t.done.as_ref().and_then(|d| d.at(at)) {
                    if moves {
                        holds_moved();
                    }
                    return Some(Out::Done(id));
                }
                match (t.held.as_ref().and_then(|h| h.whole(at)), t.ids.get(&at)) {
                    (Some(id), _) => Some(Out::<Inner<&P>>::Held(id)),
                    (None, Some(&id)) => {
                        if t.moved[id as usize] {
                            holds_moved();
                        }
                        Some(Out::Seen(id))
                    }
                    (None, None) => None,
                }
            })
        });
        match known {
            None => p.put(s),
            Some(Some(out)) => out.serialize(s),
            Some(None) => {
                let before = MOVES.get();
                let out = Out::New(Inner(p)).serialize(s)?;
                TABLE.with_borrow_mut(|t| {
                    let t = t.as_mut().expect("the table it was not found in");
                    t.ids.insert(at, t.all.len() as u32);
                    t.all.push(p.keep());
                    t.others.push(P::others);
                    t.moved.push(MOVES.get() != before);
                });
                Ok(out)
            }
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>, P: Take<'de>>(d: D) -> Result<P, D::Error> {
        if TABLE.with_borrow(Option::is_none) {
            return P::take(d);
        }
        match In::<Inner<P>>::deserialize(d)? {
            In::New(Inner(p)) => {
                TABLE.with_borrow_mut(|t| t.as_mut().map(|t| t.all.push(p.keep())));
                Ok(p)
            }
            In::Seen(id) => TABLE
                .with_borrow(|t| t.as_ref().and_then(|t| t.all.get(id as usize).and_then(P::kept)))
                .ok_or_else(|| serde::de::Error::custom("a shared value out of order")),
            In::Held(id) => TABLE
                .with_borrow(|t| t.as_ref()?.held.as_ref()?.all.get(id as usize).and_then(P::kept))
                .ok_or_else(|| serde::de::Error::custom("a kept value out of place")),
            In::Done(id) => TABLE
                .with_borrow(|t| {
                    t.as_ref()?.done.as_ref()?.all.get(id as usize).and_then(|p| P::kept(p.1.as_ref().unwrap_or(&p.0)))
                })
                .ok_or_else(|| serde::de::Error::custom("a rewritten value out of place")),
        }
    }

    struct Item<P>(P);

    impl<P: Put> Serialize for Item<&P> {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            serialize(self.0, s)
        }
    }

    impl<'de, P: Take<'de>> Deserialize<'de> for Item<P> {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            deserialize(d).map(Item)
        }
    }

    pub mod opt {
        use super::{Item, Put, Take};
        use serde::{Deserialize, Serialize};

        pub fn serialize<S: serde::Serializer, P: Put>(v: &Option<P>, s: S) -> Result<S::Ok, S::Error> {
            v.as_ref().map(Item).serialize(s)
        }

        pub fn deserialize<'de, D: serde::Deserializer<'de>, P: Take<'de>>(d: D) -> Result<Option<P>, D::Error> {
            Ok(Option::<Item<P>>::deserialize(d)?.map(|i| i.0))
        }
    }

    pub mod all {
        use super::{Item, Put, Take};
        use serde::{Deserialize, Serialize};

        pub struct Of<'a, P>(pub &'a [P]);

        impl<P: Put> Serialize for Of<'_, P> {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_seq(self.0.iter().map(Item))
            }
        }

        pub struct Read<P>(pub Vec<P>);

        impl<'de, P: Take<'de>> Deserialize<'de> for Read<P> {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(Read(Vec::<Item<P>>::deserialize(d)?.into_iter().map(|i| i.0).collect()))
            }
        }

        pub fn serialize<S: serde::Serializer, P: Put>(v: &[P], s: S) -> Result<S::Ok, S::Error> {
            Of(v).serialize(s)
        }

        pub fn deserialize<'de, D: serde::Deserializer<'de>, P: Take<'de>>(d: D) -> Result<Vec<P>, D::Error> {
            Ok(Read::deserialize(d)?.0)
        }
    }

    pub mod in_states {
        use serde::{Deserialize, Serialize};

        pub fn serialize<S: serde::Serializer, T: Serialize>(v: &T, s: S) -> Result<S::Ok, S::Error> {
            super::states().then_some(v).serialize(s)
        }

        pub fn deserialize<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(
            d: D,
        ) -> Result<T, D::Error> {
            Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
        }
    }

    pub mod lists {
        use super::{Put, Take, all};
        use serde::{Deserialize, Serialize};
        type Map<K, P> = crate::fixed::LookupMap<K, Vec<P>>;

        pub fn serialize<S: serde::Serializer, K: Serialize, P: Put>(v: &Map<K, P>, s: S) -> Result<S::Ok, S::Error> {
            s.collect_map(v.iter().map(|(k, list)| (k, all::Of(list))))
        }

        pub fn deserialize<'de, D, K, P>(d: D) -> Result<Map<K, P>, D::Error>
        where
            D: serde::Deserializer<'de>,
            K: Deserialize<'de> + Eq + std::hash::Hash,
            P: Take<'de>,
        {
            let read: crate::fixed::LookupMap<K, all::Read<P>> = Deserialize::deserialize(d)?;
            Ok(read.into_iter().map(|(k, list)| (k, list.0)).collect())
        }
    }
}

pub mod array {
    pub fn serialize<S: serde::Serializer, T: serde::Serialize, const N: usize>(
        a: &[T; N],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&a[..], s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de>, const N: usize>(
        d: D,
    ) -> Result<[T; N], D::Error> {
        let v: Vec<T> = serde::Deserialize::deserialize(d)?;
        v.try_into().map_err(|_| serde::de::Error::custom("array length"))
    }
}

impl<T> Default for Chunked<T> {
    fn default() -> Self {
        Chunked(Vec::new(), 0, std::marker::PhantomData)
    }
}

impl<T: Clone> Chunked<T> {
    pub fn shares_chunk(&self, other: &Self, chunk: usize) -> bool {
        std::rc::Rc::ptr_eq(&self.0[chunk], &other.0[chunk])
    }

    pub fn filled(n: usize, value: T) -> Self {
        let mut out = Chunked::default();
        out.resize(n, value);
        out
    }

    pub fn len(&self) -> usize {
        self.1
    }

    pub fn alike(&self, other: &Self, eq: impl Fn(&T, &T) -> bool) -> bool {
        self.1 == other.1
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(a, b)| std::rc::Rc::ptr_eq(a, b) || a.iter().zip(b.iter()).all(|(x, y)| eq(x, y)))
    }

    pub fn differing(&self, other: &Self, eq: impl Fn(Option<&T>, Option<&T>) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        for c in 0..self.0.len().max(other.0.len()) {
            let (a, b) = (self.0.get(c), other.0.get(c));
            if matches!((a, b), (Some(a), Some(b)) if std::rc::Rc::ptr_eq(a, b)) {
                continue;
            }
            let chunk = (0..Self::CHUNK).filter(|&i| !eq(a.and_then(|x| x.get(i)), b.and_then(|x| x.get(i))));
            out.extend(chunk.map(|i| c * Self::CHUNK + i));
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.1 == 0
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        (i < self.1).then(|| &self.0[i / Self::CHUNK][i % Self::CHUNK])
    }

    pub fn partition_point(&self, mut pred: impl FnMut(&T) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if pred(&self[mid]) { lo = mid + 1 } else { hi = mid }
        }
        lo
    }

    pub fn resize(&mut self, n: usize, value: T) {
        while self.1 < n {
            if !self.room() {
                self.0.push(std::rc::Rc::new(Vec::with_capacity(Self::CHUNK)));
            }
            let last = own(self.0.last_mut().expect("pushed"));
            let more = (Self::CHUNK - last.len()).min(n - self.1);
            last.resize(last.len() + more, value.clone());
            self.1 += more;
        }
    }

    pub fn iter(&self) -> Iter<'_, T> {
        self.iter_from(0)
    }

    pub fn last(&self) -> Option<&T> {
        self.1.checked_sub(1).map(|i| &self[i])
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        (i < self.1).then(|| &mut self[i])
    }

    fn room(&self) -> bool {
        self.0.len() * Self::CHUNK > self.1
    }

    pub fn push(&mut self, value: T) {
        if !self.room() {
            self.0.push(std::rc::Rc::new(Vec::with_capacity(if self.1 == 0 { 0 } else { Self::CHUNK })));
        }
        own(self.0.last_mut().expect("pushed")).push(value);
        self.1 += 1;
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.1 == 0 {
            return None;
        }
        let last = own(self.0.last_mut()?);
        let value = last.pop();
        if last.is_empty() && self.0.len() > 1 {
            self.0.pop();
        }
        self.1 -= 1;
        value
    }

    pub fn truncate(&mut self, n: usize) {
        if n >= self.1 {
            return;
        }
        if n == 0 {
            return self.clear();
        }
        self.0.truncate(n.div_ceil(Self::CHUNK));
        let keep = n - n.saturating_sub(1) / Self::CHUNK * Self::CHUNK;
        if let Some(last) = self.0.last_mut().filter(|c| c.len() > keep) {
            own(last).truncate(keep);
        }
        self.1 = n;
    }

    pub fn swap(&mut self, a: usize, b: usize) {
        if a != b {
            let y = self[b].clone();
            let x = std::mem::replace(&mut self[a], y);
            self[b] = x;
        }
    }

    pub fn clear(&mut self) {
        self.0.truncate(1);
        match self.0.first_mut().and_then(std::rc::Rc::get_mut) {
            Some(first) => first.clear(),
            None => self.0.clear(),
        }
        self.1 = 0;
    }

    pub fn starts_with(&self, prefix: &Self) -> bool
    where
        T: PartialEq,
    {
        let whole = prefix.1 / Self::CHUNK;
        prefix.1 <= self.1
            && self.0.iter().zip(&prefix.0[..whole]).all(|(a, b)| std::rc::Rc::ptr_eq(a, b) || **a == **b)
            && self.iter_from(whole * Self::CHUNK).zip(prefix.iter_from(whole * Self::CHUNK)).all(|(a, b)| a == b)
    }

    pub fn followed_by(&self, other: &Self, k: usize) -> Self {
        let mut out = self.clone();
        out.extend(other.iter_from(k).cloned());
        out
    }

    pub fn iter_from(&self, from: usize) -> Iter<'_, T> {
        Iter(self, from.min(self.1)..self.1)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.iter_mut_from(0)
    }

    pub fn over(&mut self, from: usize, n: usize, mut write: impl FnMut(&mut [T])) {
        let (mut at, end) = (from, (from + n).min(self.1));
        while at < end {
            let upto = end.min((at / Self::CHUNK + 1) * Self::CHUNK);
            let chunk = own(&mut self.0[at / Self::CHUNK]);
            write(&mut chunk[at % Self::CHUNK..upto - at / Self::CHUNK * Self::CHUNK]);
            at = upto;
        }
    }

    pub fn iter_mut_from(&mut self, from: usize) -> impl Iterator<Item = &mut T> {
        let chunks = self.0.get_mut(from / Self::CHUNK..).unwrap_or_default();
        chunks.iter_mut().flat_map(|c| own(c).iter_mut()).skip(from % Self::CHUNK)
    }
}

impl<T: PartialEq + Clone> PartialEq for Chunked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.1 == other.1 && self.0.iter().zip(&other.0).all(|(a, b)| std::rc::Rc::ptr_eq(a, b) || **a == **b)
    }
}

impl<T: Clone> FromIterator<T> for Chunked<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let mut out = Chunked::default();
        out.extend(items);
        out
    }
}

impl<T: Clone> Extend<T> for Chunked<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        for x in items {
            self.push(x);
        }
    }
}

impl<T: Clone> From<Vec<T>> for Chunked<T> {
    fn from(v: Vec<T>) -> Self {
        v.into_iter().collect()
    }
}

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Letters(pub Chunked<char>);

impl Letters {
    pub fn push(&mut self, c: char) {
        self.0.push(c);
    }

    pub fn chars(&self) -> std::iter::Copied<Iter<'_, char>> {
        self.0.iter().copied()
    }

    pub fn get(&self, i: usize) -> Option<char> {
        self.0.get(i).copied()
    }

    pub fn ends_with(&self, c: char) -> bool {
        self.0.last() == Some(&c)
    }

    pub fn contains(&self, c: char) -> bool {
        self.chars().any(|x| x == c)
    }
}

impl std::fmt::Debug for Letters {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.chars().collect::<String>(), f)
    }
}

#[derive(Clone)]
pub struct Iter<'a, T>(&'a Chunked<T>, std::ops::Range<usize>);

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        self.1.next().map(|i| &self.0.0[i / Chunked::<T>::CHUNK][i % Chunked::<T>::CHUNK])
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.1.size_hint()
    }
    fn nth(&mut self, n: usize) -> Option<&'a T> {
        self.1.nth(n).map(|i| &self.0.0[i / Chunked::<T>::CHUNK][i % Chunked::<T>::CHUNK])
    }
}

impl<T> DoubleEndedIterator for Iter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.1.next_back().map(|i| &self.0.0[i / Chunked::<T>::CHUNK][i % Chunked::<T>::CHUNK])
    }
}

impl<T> ExactSizeIterator for Iter<'_, T> {}

impl<'a, T: Clone> IntoIterator for &'a Chunked<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}

#[cfg(test)]
#[test]
fn hot_map_is_the_trie_it_fronts() {
    let (mut hot, mut plain): (HotMap<u32, u64>, SharedMap<u32, u64>) = Default::default();
    let mut copies = Vec::new();
    for i in 0..3 * HOT as u64 + 7 {
        let key = (i.wrapping_mul(2_654_435_761) % (HOT as u64 + 300)) as u32;
        match i % 5 {
            0 => {
                hot.insert_mut(key, i);
                plain.insert_mut(key, i);
            }
            1 => {
                if let Some(v) = hot.get_mut(&key) {
                    *v += 1;
                }
                if let Some(v) = plain.get_mut(&key) {
                    *v += 1;
                }
            }
            2 if i % 7919 == 2 => {
                copies.push((hot.clone(), plain.clone()));
                hot.settle();
            }
            _ => assert_eq!(hot.get(&key), plain.get(&key), "lookup {key}"),
        }
    }
    copies.push((hot, plain));
    for (hot, plain) in &copies {
        assert_eq!(hot.size(), plain.size());
        assert_eq!(hot.iter().count(), plain.size(), "each entry once");
        assert!(hot.iter().all(|(k, v)| plain.get(k) == Some(v)));
        assert!(*hot == hot.iter().map(|(k, v)| (*k, *v)).collect::<HotMap<_, _>>());
        let one: HotMap<u32, u64> = plain.iter().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(postcard::to_allocvec(hot).expect("encodes"), postcard::to_allocvec(&one).expect("encodes"));
        let back: HotMap<u32, u64> =
            postcard::from_bytes(&postcard::to_allocvec(hot).expect("encodes")).expect("decodes");
        assert!(back == *hot);
    }
}

#[cfg(test)]
#[test]
fn chunked_is_a_vec_that_copies_share() {
    const CHUNK: usize = Chunked::<usize>::CHUNK;
    let n = 3 * CHUNK + 5;
    let (mut c, mut v): (Chunked<usize>, Vec<usize>) = (Chunked::default(), Vec::new());
    for i in 0..n {
        c.push(i);
        v.push(i);
    }
    let copy = c.clone();
    for cut in [n - 1, 2 * CHUNK + 1, 2 * CHUNK, CHUNK - 1, 0] {
        c.truncate(cut);
        v.truncate(cut);
        assert!(c.iter().eq(v.iter()) && c.len() == v.len(), "truncate {cut}");
    }
    assert!(copy.iter().copied().eq(0..n), "the copy keeps every element");
    let mut c = copy.clone();
    c[CHUNK + 1] = 0;
    assert!(std::rc::Rc::ptr_eq(&c.0[0], &copy.0[0]) && !std::rc::Rc::ptr_eq(&c.0[1], &copy.0[1]));
    assert_eq!(c.pop(), Some(n - 1));
    assert_eq!(c.iter_from(n - 3).copied().collect::<Vec<_>>(), vec![n - 3, n - 2]);
    assert_eq!(c.iter().rev().len(), n - 1);
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Flat(#[serde(with = "flat")] Chunked<usize>);
    let plain: Vec<usize> = copy.iter().copied().collect();
    let bytes = postcard::to_allocvec(&Flat(copy)).expect("encodes");
    assert_eq!(bytes, postcard::to_allocvec(&plain).expect("encodes"));
    let back: Flat = postcard::from_bytes(&bytes).expect("decodes");
    assert!(back.0.iter().eq(plain.iter()));
}

#[cfg(test)]
#[test]
fn run_states_write_what_they_share_once() {
    use std::rc::Rc;
    #[derive(serde::Serialize, serde::Deserialize)]
    struct State(
        #[serde(with = "flat")] Chunked<u32>,
        #[serde(with = "flat")] Chunked<u32>,
        HotMap<u32, u32>,
        #[serde(with = "shared::opt")] Option<Rc<String>>,
    );
    const CHUNK: usize = Chunked::<u32>::CHUNK;
    let n = 4 * CHUNK as u32;
    let mut map: HotMap<u32, u32> = HotMap::default();
    (0..n).for_each(|i| map.insert_mut(i, i));
    map.settle();
    let text = Some(Rc::new("shared".repeat(CHUNK)));
    let first = State((0..n).collect(), (0..n).collect(), map, text);
    let mut second = State(first.0.clone(), first.1.clone(), first.2.clone(), first.3.clone());
    second.0.push(n);
    second.1.push(n);
    second.2.insert_mut(n, n);
    let one = shared::with_states(|| postcard::to_allocvec(&vec![&first])).expect("encodes").len();
    let both = shared::with_states(|| postcard::to_allocvec(&vec![&first, &second])).expect("encodes");
    assert!(both.len() < one + one / 2, "the copy is written whole: {} after {one}", both.len());
    let back: Vec<State> = shared::with_states(|| postcard::from_bytes(&both)).expect("decodes");
    for (read, wrote) in back.iter().zip([&first, &second]) {
        assert!(read.0.iter().eq(wrote.0.iter()) && read.1.iter().eq(wrote.1.iter()));
        assert!(read.2 == wrote.2 && read.3 == wrote.3);
    }
    assert!(Rc::ptr_eq(&back[0].0.0[0], &back[1].0.0[0]) && back[0].0.0.len() < back[1].0.0.len());
    assert!(Rc::ptr_eq(&back[0].1.0[0], &back[1].1.0[0]));
    assert!(Rc::ptr_eq(&back[0].2.layers[0], &back[1].2.layers[0]));
    assert!(Rc::ptr_eq(back[0].3.as_ref().expect("read"), back[1].3.as_ref().expect("read")));
    #[derive(serde::Serialize)]
    struct Flat<'a>(#[serde(with = "flat")] &'a Chunked<u32>);
    let plain: Vec<u32> = first.0.iter().copied().collect();
    let in_table = shared::with(|| postcard::to_allocvec(&Flat(&first.0))).expect("encodes");
    assert_eq!(in_table, postcard::to_allocvec(&plain).expect("encodes"));
}

#[cfg(test)]
#[test]
fn a_write_after_a_copy_copies_a_few_kilobytes() {
    fn copied_for<T: Clone + Default>() -> usize {
        let n = 16 * Chunked::<T>::CHUNK;
        let first: Chunked<T> = (0..n).map(|_| T::default()).collect();
        let mut second = first.clone();
        let before = copied();
        for _ in 0..2 {
            (0..n).step_by(4 * Chunked::<T>::CHUNK).for_each(|i| second[i] = T::default());
        }
        let own = first.0.iter().zip(&second.0).filter(|(a, b)| !std::rc::Rc::ptr_eq(a, b));
        let bytes = own.map(|(_, b)| b.len() * std::mem::size_of::<T>()).sum::<usize>();
        assert_eq!(copied() - before, bytes, "what a copy costs is counted");
        bytes / 4
    }
    let one = [copied_for::<u8>(), copied_for::<u64>(), copied_for::<[u64; 20]>(), copied_for::<Option<Box<u64>>>()];
    assert!(one.iter().all(|&bytes| bytes <= 8192), "{one:?} bytes copied for one write");
}

#[cfg(test)]
#[test]
fn chunked_truncate_keeps_untouched_chunks_shared() {
    const CHUNK: usize = Chunked::<u32>::CHUNK;
    let mut c: Chunked<u32> = (0..2 * CHUNK as u32).collect();
    let copy = c.clone();
    c.truncate(CHUNK);
    c.truncate(5 * CHUNK);
    assert!(std::rc::Rc::ptr_eq(&c.0[0], &copy.0[0]), "a full chunk kept whole stays shared");
    assert_eq!(c.len(), CHUNK);
    assert!(c.iter_from(CHUNK - 2).copied().eq([CHUNK as u32 - 2, CHUNK as u32 - 1]));
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Log(#[serde(with = "flat::cell")] std::cell::RefCell<Chunked<(u32, u64)>>);
    let log = Log(std::cell::RefCell::new((0..CHUNK as u32 + 3).map(|i| (i, 2 * i as u64)).collect()));
    let plain: Vec<(u32, u64)> = log.0.borrow().iter().copied().collect();
    let bytes = postcard::to_allocvec(&log).expect("encodes");
    assert_eq!(bytes, postcard::to_allocvec(&plain).expect("encodes"));
    let back: Log = postcard::from_bytes(&bytes).expect("decodes");
    assert!(back.0.borrow().iter().eq(plain.iter()));
}

#[cfg(test)]
#[test]
fn chunked_clear_keeps_an_unshared_chunk_unseen() {
    let mut c: Chunked<u32> = (0..3).collect();
    let first = std::rc::Rc::as_ptr(&c.0[0]);
    c.clear();
    c.push(7);
    assert_eq!(std::rc::Rc::as_ptr(&c.0[0]), first, "the chunk is reused");
    assert_eq!((c.pop(), c.pop(), c.len(), c.0.len()), (Some(7), None, 0, 1));
    let empty = Chunked::<u32>::default();
    assert!(c == empty && c.alike(&empty, |a, b| a == b) && c.differing(&empty, |a, b| a == b).is_empty());
    assert_eq!(postcard::to_allocvec(&c).expect("encodes"), postcard::to_allocvec(&empty).expect("encodes"));
    c.extend([1, 2]);
    let copy = c.clone();
    c.truncate(0);
    assert!((c.0.is_empty(), copy.iter().copied().eq([1, 2])) == (true, true), "a shared chunk is let go");
}

pub mod flat {
    use super::{Chunked, shared};

    pub fn serialize<S, T>(v: &Chunked<T>, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
        T: serde::Serialize + Clone + 'static,
    {
        if shared::states() { v.shared(s) } else { super::seq(v.iter(), s) }
    }

    pub fn deserialize<'de, D, T>(d: D) -> Result<Chunked<T>, D::Error>
    where
        D: serde::Deserializer<'de>,
        T: serde::Deserialize<'de> + Clone + 'static,
    {
        if shared::states() {
            return Chunked::read_shared(d);
        }
        struct Seq<T>(std::marker::PhantomData<T>);
        impl<'de, T: serde::Deserialize<'de> + Clone> serde::de::Visitor<'de> for Seq<T> {
            type Value = Chunked<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a sequence")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Chunked::default();
                while let Some(x) = seq.next_element()? {
                    out.push(x);
                }
                Ok(out)
            }
        }
        d.deserialize_seq(Seq(std::marker::PhantomData))
    }

    pub mod cell {
        use std::cell::RefCell;
        pub fn serialize<S: serde::Serializer, T: serde::Serialize + Clone + 'static>(
            v: &RefCell<super::super::Chunked<T>>,
            s: S,
        ) -> Result<S::Ok, S::Error> {
            super::serialize(&v.borrow(), s)
        }
        pub fn deserialize<'de, D: serde::Deserializer<'de>, T: serde::Deserialize<'de> + Clone + 'static>(
            d: D,
        ) -> Result<RefCell<super::super::Chunked<T>>, D::Error> {
            super::deserialize(d).map(RefCell::new)
        }
    }
}

impl<T> std::ops::Index<usize> for Chunked<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        assert!(i < self.1, "index {i} past {}", self.1);
        &self.0[i / Self::CHUNK][i % Self::CHUNK]
    }
}

impl<T: Clone> std::ops::IndexMut<usize> for Chunked<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        assert!(i < self.1, "index {i} past {}", self.1);
        &mut own(&mut self.0[i / Self::CHUNK])[i % Self::CHUNK]
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(from = "Chunked<u64>", into = "Chunked<u64>")]
pub struct Stamps {
    all: Chunked<u64>,
    /// At least the chunk's largest stamp: a restore may lower a stamp but never this bound.
    newest: Vec<u64>,
}

impl From<Chunked<u64>> for Stamps {
    fn from(all: Chunked<u64>) -> Self {
        let newest = all.0.iter().map(|c| c.iter().copied().max().unwrap_or(0)).collect();
        Stamps { all, newest }
    }
}

impl From<Stamps> for Chunked<u64> {
    fn from(s: Stamps) -> Self {
        s.all
    }
}

impl Stamps {
    const CHUNK: usize = Chunked::<u64>::CHUNK;

    pub fn filled(n: usize, stamp: u64) -> Self {
        let all = Chunked::filled(n, stamp);
        Stamps { newest: vec![stamp; all.0.len()], all }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn get(&self, i: usize) -> Option<&u64> {
        self.all.get(i)
    }

    pub fn resize(&mut self, n: usize) {
        self.all.resize(n, 0);
        self.newest.resize(self.all.0.len(), 0);
    }

    pub fn set(&mut self, i: usize, stamp: u64) -> u64 {
        let newest = &mut self.newest[i / Self::CHUNK];
        *newest = (*newest).max(stamp);
        std::mem::replace(&mut self.all[i], stamp)
    }

    pub fn after(&self, mark: u64) -> impl Iterator<Item = usize> + '_ {
        self.all.0.iter().zip(&self.newest).enumerate().filter(move |&(_, (_, &n))| n > mark).flat_map(
            move |(c, (chunk, _))| {
                chunk.iter().enumerate().filter(move |&(_, &at)| at > mark).map(move |(i, _)| c * Self::CHUNK + i)
            },
        )
    }
}

impl std::ops::Index<usize> for Stamps {
    type Output = u64;
    fn index(&self, i: usize) -> &u64 {
        &self.all[i]
    }
}

impl<T> std::ops::Deref for Mutex<T> {
    type Target = std::sync::Mutex<T>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(test)]
mod stamps_tests {
    use crate::fixed::{Chunked, Stamps};

    #[test]
    fn after_finds_what_a_full_scan_finds() {
        let mut stamps = Stamps::filled(3000, 0);
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut clock = 0;
        for round in 0..4000 {
            if round == 2000 {
                stamps.resize(5000);
            }
            let i = (next() % stamps.len() as u64) as usize;
            if next() % 4 == 0 {
                let old = stamps[i];
                stamps.set(i, old / 2);
            } else {
                clock += 1;
                stamps.set(i, clock);
            }
            if round % 97 == 0 {
                let back: Stamps = postcard::from_bytes(&postcard::to_stdvec(&stamps).unwrap()).unwrap();
                for s in [&stamps, &back] {
                    for mark in [0, clock / 3, clock.saturating_sub(5), clock] {
                        let scan: Vec<usize> = (0..s.len()).filter(|&i| s[i] > mark).collect();
                        assert_eq!(s.after(mark).collect::<Vec<_>>(), scan, "mark {mark}");
                    }
                }
                let plain: Chunked<u64> = stamps.clone().into();
                assert_eq!(postcard::to_stdvec(&plain).unwrap(), postcard::to_stdvec(&stamps).unwrap());
            }
        }
    }
}
