use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub type NameId = u32;

/// String interner backed by a single byte arena.
///
/// Each intern() call returns an id into `offsets`. Equal strings share an id
/// (dedup via `by_hash`), so common names like ".git", "node_modules",
/// "index.js" are stored once.
///
/// After scan completes, call `freeze()` to drop the dedup table (no longer
/// needed once the tree is flattened).
#[derive(Clone)]
pub struct NameArena {
    bytes: Vec<u8>,
    offsets: Vec<(u32, u32)>, // (start, len) per id
    by_hash: HashMap<u64, u32>,
}

impl NameArena {
    pub fn new() -> Self {
        let mut a = Self {
            bytes: Vec::new(),
            offsets: Vec::new(),
            by_hash: HashMap::new(),
        };
        // id 0 = empty string
        a.offsets.push((0, 0));
        a
    }

    pub fn intern(&mut self, s: &str) -> NameId {
        let mut hasher = DefaultHasher::new();
        s.hash(&mut hasher);
        let hash = hasher.finish();

        if let Some(&id) = self.by_hash.get(&hash) {
            let (start, len) = self.offsets[id as usize];
            if &self.bytes[start as usize..(start + len) as usize] == s.as_bytes() {
                return id;
            }
            // hash collision — fall through and store separately
        }

        let start = self.bytes.len() as u32;
        let len = s.len() as u32;
        self.bytes.extend_from_slice(s.as_bytes());
        let id = self.offsets.len() as u32;
        self.offsets.push((start, len));
        self.by_hash.insert(hash, id);
        id
    }

    pub fn get(&self, id: NameId) -> &str {
        let (start, len) = self.offsets[id as usize];
        // SAFETY: we only ever insert valid UTF-8 via intern(&str)
        unsafe {
            std::str::from_utf8_unchecked(&self.bytes[start as usize..(start + len) as usize])
        }
    }

    /// Drop dedup map; shrink allocations. Call after scan completes.
    pub fn freeze(&mut self) {
        self.bytes.shrink_to_fit();
        self.offsets.shrink_to_fit();
        self.by_hash = HashMap::new();
    }
}

impl Default for NameArena {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_arena_has_empty_at_zero() {
        let a = NameArena::new();
        assert_eq!(a.get(0), "");
    }

    #[test]
    fn intern_returns_new_id_for_new_string() {
        let mut a = NameArena::new();
        let id1 = a.intern("foo");
        let id2 = a.intern("bar");
        assert_ne!(id1, id2);
        assert_eq!(a.get(id1), "foo");
        assert_eq!(a.get(id2), "bar");
    }

    #[test]
    fn intern_dedups_identical_strings() {
        let mut a = NameArena::new();
        let id1 = a.intern("index.js");
        let id2 = a.intern("index.js");
        assert_eq!(id1, id2);
    }

    #[test]
    fn intern_preserves_unicode() {
        let mut a = NameArena::new();
        let id = a.intern("файл.txt");
        assert_eq!(a.get(id), "файл.txt");
    }

    #[test]
    fn freeze_keeps_existing_names_accessible() {
        let mut a = NameArena::new();
        let id = a.intern("keep");
        a.freeze();
        assert_eq!(a.get(id), "keep");
    }

    #[test]
    fn intern_many_distinct_keeps_ids_unique() {
        let mut a = NameArena::new();
        let ids: Vec<_> = (0..1000)
            .map(|i| a.intern(&format!("file_{}.txt", i)))
            .collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
    }
}
