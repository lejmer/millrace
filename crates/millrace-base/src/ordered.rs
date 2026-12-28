//! Persistent insertion order and collision handling. The caller supplies
//! the domain's hash and equality, including any metering for large keys.
use crate::Radix;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Ordered<T> {
    index: Radix<Bucket>,
    order: Radix<Arc<T>>,
    next: u64,
}

#[derive(Clone, Debug)]
enum Bucket {
    Single(u64),
    Collision(Arc<[u64]>),
}

impl Bucket {
    fn slots(&self) -> &[u64] {
        match self {
            Self::Single(i) => std::slice::from_ref(i),
            Self::Collision(ids) => ids,
        }
    }
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self {
            index: Radix::default(),
            order: Radix::default(),
            next: 0,
        }
    }
}

impl<T: PartialEq> PartialEq for Ordered<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl<T> Ordered<T> {
    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn nth(&self, index: usize) -> Option<&T> {
        self.order.nth(index).map(Arc::as_ref)
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        (0..self.len()).map(|i| self.nth(i).unwrap())
    }

    fn find<E>(&self, hash: u64, mut matches: impl FnMut(&T) -> Result<bool, E>) -> Result<Option<(u64, &T)>, E> {
        if let Some(bucket) = self.index.get(hash) {
            for &slot in bucket.slots() {
                let item = self.order.get(slot).unwrap();

                if matches(item)? {
                    return Ok(Some((slot, item)));
                }
            }
        }

        Ok(None)
    }

    pub fn get<E>(&self, hash: u64, matches: impl FnMut(&T) -> Result<bool, E>) -> Result<Option<&T>, E> {
        Ok(self.find(hash, matches)?.map(|(_, item)| item))
    }

    /// Keep a replacement at its old rank. On exhaustion return false
    /// before mutating either index.
    pub fn insert<E>(&mut self, hash: u64, matches: impl FnMut(&T) -> Result<bool, E>, value: T) -> Result<bool, E> {
        self.insert_with(hash, matches, value, |_, new| Some(new))
    }

    /// The caller can retain the original key on replacement, or leave
    /// the binding untouched by returning None.
    pub fn insert_with<E>(
        &mut self,
        hash: u64,
        matches: impl FnMut(&T) -> Result<bool, E>,
        value: T,
        replace: impl FnOnce(&T, T) -> Option<T>,
    ) -> Result<bool, E> {
        if let Some((id, old)) = self.find(hash, matches)? {
            if let Some(value) = replace(old, value) {
                self.order.insert(id, Arc::new(value));
            }

            return Ok(true);
        }

        let id = self.next;

        let Some(next) = id.checked_add(1) else {
            return Ok(false);
        };

        let bucket = if let Some(old) = self.index.get(hash) {
            let mut ids = Vec::with_capacity(old.slots().len() + 1);

            ids.extend_from_slice(old.slots());
            ids.push(id);

            Bucket::Collision(ids.into())
        } else {
            Bucket::Single(id)
        };

        self.index.insert(hash, bucket);
        self.order.insert(id, Arc::new(value));
        self.next = next;

        Ok(true)
    }

    pub fn remove<E>(&mut self, hash: u64, matches: impl FnMut(&T) -> Result<bool, E>) -> Result<(), E> {
        let Some((id, _)) = self.find(hash, matches)? else {
            return Ok(());
        };

        match self.index.get(hash).unwrap() {
            Bucket::Single(_) => self.index.remove(hash),
            Bucket::Collision(ids) => {
                let mut rest = ids.iter().copied().filter(|&i| i != id);

                let bucket = if ids.len() == 2 {
                    Bucket::Single(rest.next().unwrap())
                } else {
                    Bucket::Collision(rest.collect())
                };

                self.index.insert(hash, bucket);
            }
        }

        self.order.remove(id);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_collision_replacement_preserves_rank_and_failed_comparison_is_atomic() {
        let mut table = Ordered::default();
        let same = |key| move |&(k, _): &(char, i32)| Ok::<_, ()>(k == key);

        for (k, v) in [('A', 1), ('B', 2), ('C', 3), ('A', 4)] {
            assert!(table.insert(0, same(k), (k, v)).unwrap());
        }

        let old = table.clone();

        assert_eq!(table.get(0, same('A')).unwrap(), Some(&('A', 4)));
        assert!(table.remove(0, |_| Err(())).is_err());
        assert_eq!(table, old);
        table.remove(0, same('A')).unwrap();
        table.remove(0, same('C')).unwrap();
        table.insert(0, same('A'), ('A', 5)).unwrap();
        assert_eq!(table.iter().copied().collect::<Vec<_>>(), [('B', 2), ('A', 5)]);
        assert_eq!(old.iter().copied().collect::<Vec<_>>(), [('A', 4), ('B', 2), ('C', 3)]);
    }
}
