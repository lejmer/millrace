use std::collections::BTreeMap;

// Most expressions have few distinct bindings. Keep the first few entries
// inline, with a bounded scan even for a very large generated model.
const INLINE: usize = 8;

pub struct InlineIndex<K, V> {
    local: [Option<(K, V)>; INLINE],
    overflow: BTreeMap<K, V>,
}

impl<K: Copy, V: Copy> Default for InlineIndex<K, V> {
    fn default() -> Self {
        Self {
            local: [None; INLINE],
            overflow: BTreeMap::new(),
        }
    }
}

impl<K: Copy + Ord, V: Copy> InlineIndex<K, V> {
    pub fn get(&self, key: K) -> Option<V> {
        for entry in &self.local {
            let (id, value) = (*entry)?;
            if id == key {
                return Some(value);
            }
        }
        self.overflow.get(&key).copied()
    }

    pub fn insert(&mut self, key: K, value: V) {
        for entry in &mut self.local {
            if entry.is_none_or(|(id, _)| id == key) {
                *entry = Some((key, value));
                return;
            }
        }
        self.overflow.insert(key, value);
    }
}
