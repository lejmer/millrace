use std::collections::BTreeMap;
use std::sync::Arc;

/// Persistent directory for sparse file IDs. Share complete, untouched pages.
/// Two-level copy-on-write keeps traversal ordered and pages small.
#[derive(Clone)]
pub struct Directory<T>(Arc<BTreeMap<u32, Arc<BTreeMap<u8, T>>>>);
impl<T> Default for Directory<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}
impl<T> Directory<T> {
    pub fn get(&self, key: u32) -> Option<&T> {
        self.0.get(&(key >> 8))?.get(&(key as u8))
    }
    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.0.iter().flat_map(|(&page, items)| {
            items
                .iter()
                .map(move |(&i, v)| ((page << 8) | u32::from(i), v))
        })
    }
}
impl<T: Clone> Directory<T> {
    pub fn insert(&mut self, key: u32, value: T) -> Option<T> {
        let page = Arc::make_mut(&mut self.0).entry(key >> 8).or_default();
        Arc::make_mut(page).insert(key as u8, value)
    }
    pub fn remove(&mut self, key: u32) -> Option<T> {
        self.get(key)?;
        let pages = Arc::make_mut(&mut self.0);
        let page = pages.get_mut(&(key >> 8))?;
        let old = Arc::make_mut(page).remove(&(key as u8));
        if page.is_empty() {
            pages.remove(&(key >> 8));
        }
        old
    }
}
#[cfg(test)]
mod tests {
    use super::Directory;
    #[test]
    fn versions_share_sparse_pages() {
        let mut a = Directory::default();
        for k in [0, 255, 256, u32::MAX] {
            a.insert(k, k);
        }
        let mut b = a.clone();
        b.remove(255);
        b.insert(256, 0);
        assert_eq!(a.get(255), Some(&255));
        assert_eq!(a.get(256), Some(&256));
        assert_eq!(
            b.iter().map(|(i, _)| i).collect::<Vec<_>>(),
            [0, 256, u32::MAX]
        );
    }
}
