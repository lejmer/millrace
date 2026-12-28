//! Persistent sparse u64 index. Each branch consumes a differing nibble
//! of the key. Uniform prefixes cost no nodes. Depth is bounded by 16.
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Radix<T>(Option<Arc<Node<T>>>);

impl<T> Default for Radix<T> {
    fn default() -> Self {
        Self(None)
    }
}

#[derive(Clone, Debug)]
struct Node<T> {
    representative: u64,
    count: usize,
    content: Contents<T>,
}

#[derive(Clone, Debug)]
enum Contents<T> {
    Leaf(T),
    Branch {
        shift: u32,
        mask: u16,
        children: Vec<Arc<Node<T>>>,
    },
}

fn bit(key: u64, shift: u32) -> u16 {
    1 << ((key >> shift) & 15)
}

fn rank(mask: u16, bit: u16) -> usize {
    (mask & (bit - 1)).count_ones() as usize
}

impl<T> Node<T> {
    fn leaf(key: u64, value: T) -> Arc<Self> {
        Arc::new(Self {
            representative: key,
            count: 1,
            content: Contents::Leaf(value),
        })
    }
}

impl<T> Radix<T> {
    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |node| node.count)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn get(&self, key: u64) -> Option<&T> {
        let mut node = self.0.as_deref()?;

        loop {
            match &node.content {
                Contents::Leaf(value) => return (node.representative == key).then_some(value),
                Contents::Branch { shift, mask, children } => {
                    let b = bit(key, *shift);

                    if mask & b == 0 {
                        return None;
                    }

                    node = &children[rank(*mask, b)];
                }
            }
        }
    }

    /// Select by ascending key rank without scanning holes after removal.
    pub fn nth(&self, mut index: usize) -> Option<&T> {
        let mut node = self.0.as_deref()?;

        if index >= node.count {
            return None;
        }

        loop {
            match &node.content {
                Contents::Leaf(value) => return Some(value),
                Contents::Branch { children, .. } => {
                    node = children.iter().find(|child| {
                        if index < child.count {
                            true
                        } else {
                            index -= child.count;

                            false
                        }
                    })?;
                }
            }
        }
    }
}

impl<T: Clone> Radix<T> {
    pub fn insert(&mut self, key: u64, value: T) {
        if let Some(node) = &mut self.0 {
            Node::insert(node, key, value);
        } else {
            self.0 = Some(Node::leaf(key, value));
        }
    }

    pub fn remove(&mut self, key: u64) {
        if let Some(node) = &mut self.0
            && Node::remove(node, key)
        {
            self.0 = None;
        }
    }
}

impl<T: Clone> Node<T> {
    fn insert(node: &mut Arc<Self>, key: u64, value: T) {
        let differs = node.representative ^ key;

        let split = match &node.content {
            Contents::Leaf(_) => {
                if differs == 0 {
                    *node = Self::leaf(key, value);
                    return;
                }

                true
            }
            Contents::Branch { shift, .. } => differs.leading_zeros() < 60 - shift,
        };

        if split {
            let shift = differs.ilog2() & !3;
            let old = bit(node.representative, shift);
            let new = bit(key, shift);
            let leaf = Self::leaf(key, value);

            let children = if old < new {
                vec![node.clone(), leaf]
            } else {
                vec![leaf, node.clone()]
            };

            *node = Arc::new(Self {
                representative: key,
                count: node.count + 1,
                content: Contents::Branch { shift, mask: old | new, children },
            });

            return;
        }

        let n = Arc::make_mut(node);

        let Contents::Branch { shift, mask, children } = &mut n.content else {
            unreachable!()
        };

        let b = bit(key, *shift);
        let i = rank(*mask, b);

        if *mask & b == 0 {
            children.insert(i, Self::leaf(key, value));
            *mask |= b;
            n.count += 1;
        } else {
            n.count -= children[i].count;
            Self::insert(&mut children[i], key, value);
            n.count += children[i].count;
        }
    }

    // True removes this node from its parent. A unary branch collapses.
    fn remove(node: &mut Arc<Self>, key: u64) -> bool {
        if matches!(node.content, Contents::Leaf(_)) {
            return node.representative == key;
        }

        let n = Arc::make_mut(node);

        let Contents::Branch { shift, mask, children } = &mut n.content else {
            unreachable!()
        };

        let b = bit(key, *shift);

        if *mask & b == 0 {
            return false;
        }

        let i = rank(*mask, b);

        n.count -= children[i].count;

        if Self::remove(&mut children[i], key) {
            children.remove(i);
            *mask &= !b;

            if children.len() == 1 {
                *node = children.pop().unwrap();
            }
        } else {
            n.count += children[i].count;
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn updates_and_rank_match_ordered_reference_across_prefixes() {
        let mut tree = Radix::default();
        let mut control = BTreeMap::new();
        let mut seed = 917u64;

        for i in 0..6000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);

            let key = match i % 5 {
                0 => seed,
                1 => seed & 255,
                2 => seed << 56,
                3 => u64::MAX - (seed & 255),
                _ => 0,
            };

            let old = tree.clone();
            let before = control.get(&key).copied();

            if seed & 0x400 != 0 {
                tree.insert(key, i);
                control.insert(key, i);
            } else {
                tree.remove(key);
                control.remove(&key);
            }

            assert_eq!(before, old.get(key).copied());
            assert_eq!(tree.len(), control.len());
            assert_eq!(tree.get(key), control.get(&key));

            if i % 100 == 0 {
                for (j, (&k, v)) in control.iter().enumerate() {
                    assert_eq!(tree.get(k), Some(v));
                    assert_eq!(tree.nth(j), Some(v));
                }

                assert_eq!(tree.nth(tree.len()), None);
            }
        }
    }
}
