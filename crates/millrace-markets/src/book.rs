//! Indexed price-time heaps. Each ticket can appear in exactly one partition.
//! A trial touches only the paths of amended, matched and withdrawn tickets.
use millrace_execution_ir::market::MarketPlan;
use millrace_symbols::market::{Side, Ticket};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Unused,
    Open,
    Cancelled,
    Filled,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Order {
    pub remaining: i64,
    pub price: i64,
    pub status: Status,
    pub priority: u64,
    index: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Book {
    pub orders: Vec<Order>,
    heap: Vec<u32>,
    sizes: Vec<usize>,
    stamp: u64,
}

fn partition(t: Ticket) -> usize {
    2 * t.venue as usize + usize::from(t.side == Side::Sell)
}

fn better(a: Order, b: Order, bid: bool) -> bool {
    if a.price == b.price {
        a.priority < b.priority
    } else {
        (a.price > b.price) == bid
    }
}

impl Book {
    pub fn new(p: &MarketPlan) -> Self {
        Self {
            orders: vec![Order::default(); p.tickets.len()],
            heap: vec![0; p.tickets.len()],
            sizes: vec![0; p.venues.len() * 2],
            stamp: 0,
        }
    }

    pub(super) fn valid(&self, p: &MarketPlan) -> bool {
        if self.orders.len() != p.tickets.len()
            || self.heap.len() != p.tickets.len()
            || self.sizes.len() != 2 * p.venues.len()
        {
            return false;
        }

        let mut count = 0;

        for (k, &size) in self.sizes.iter().enumerate() {
            let start = p.offsets[k];

            if size > p.offsets[k + 1] - start {
                return false;
            }

            for i in 0..size {
                let id = self.heap[start + i] as usize;

                let Some(&o) = self.orders.get(id) else {
                    return false;
                };

                if partition(p.tickets[id]) != k
                    || o.index != i
                    || o.priority > self.stamp
                    || o.status != Status::Open
                    || o.remaining <= 0
                    || o.price <= 0
                {
                    return false;
                }

                if i > 0 && better(o, self.orders[self.heap[start + (i - 1) / 2] as usize], k.is_multiple_of(2)) {
                    return false;
                }
            }

            count += size;
        }

        count == self.orders.iter().filter(|o| o.status == Status::Open).count()
    }
}

/// Sparse set over a dense, fixed universe. Stale indices are safe because
/// lookup also checks the key. Reset and publication never scan capacity.
#[derive(Default)]
struct Overlay<T> {
    indices: Vec<u32>,
    edits: Vec<(u32, T)>,
}

impl<T: Copy> Overlay<T> {
    fn reset(&mut self, len: usize) {
        self.indices.resize(len, 0);
        self.edits.clear();
    }

    fn get(&self, key: usize) -> Option<T> {
        self.edits
            .get(self.indices[key] as usize)
            .and_then(|&(k, v)| (k as usize == key).then_some(v))
    }

    fn set(&mut self, key: usize, value: T) {
        if let Some((id, old)) = self.edits.get_mut(self.indices[key] as usize)
            && *id as usize == key
        {
            *old = value;
        } else {
            self.indices[key] = self.edits.len() as u32;
            self.edits.push((key as u32, value));
        }
    }

    fn commit(&self, target: &mut [T]) {
        for &(i, v) in &self.edits {
            target[i as usize] = v
        }
    }
}

#[derive(Default)]
pub(super) struct Changes {
    orders: Overlay<Order>,
    heap: Overlay<u32>,
    sizes: Overlay<usize>,
    stamp: u64,
}

impl Changes {
    pub fn reset(&mut self, old: &Book) {
        self.orders.reset(old.orders.len());
        self.heap.reset(old.heap.len());
        self.sizes.reset(old.sizes.len());
        self.stamp = old.stamp;
    }

    pub fn commit(&self, b: &mut Book) {
        b.stamp = self.stamp;
        self.orders.commit(&mut b.orders);
        self.heap.commit(&mut b.heap);
        self.sizes.commit(&mut b.sizes);
    }

    pub fn get(&self, old: &Book, id: u32) -> Order {
        self.orders.get(id as usize).unwrap_or(old.orders[id as usize])
    }

    fn id(&self, old: &Book, i: usize) -> u32 {
        self.heap.get(i).unwrap_or(old.heap[i])
    }

    fn size(&self, old: &Book, k: usize) -> usize {
        self.sizes.get(k).unwrap_or(old.sizes[k])
    }

    pub fn head(&self, p: &MarketPlan, old: &Book, k: usize) -> Option<u32> {
        (self.size(old, k) > 0).then(|| self.id(old, p.offsets[k]))
    }

    fn set(&mut self, old: &Book, start: usize, i: usize, id: u32) {
        self.heap.set(start + i, id);

        let mut o = self.get(old, id);

        o.index = i;
        self.orders.set(id as usize, o);
    }

    fn sift(&mut self, old: &Book, k: usize, start: usize, mut i: usize, id: u32) {
        let size = self.size(old, k);
        let bid = k.is_multiple_of(2);
        let item = self.get(old, id);

        while i > 0 {
            let parent = (i - 1) / 2;
            let other = self.id(old, start + parent);

            if !better(item, self.get(old, other), bid) {
                break;
            }

            self.set(old, start, i, other);
            i = parent;
        }

        while 2 * i + 1 < size {
            let mut child = 2 * i + 1;
            let mut other = self.id(old, start + child);

            if child + 1 < size {
                let right = self.id(old, start + child + 1);

                if better(self.get(old, right), self.get(old, other), bid) {
                    other = right;
                    child += 1;
                }
            }

            if !better(self.get(old, other), item, bid) {
                break;
            }

            self.set(old, start, i, other);
            i = child;
        }

        self.set(old, start, i, id);
    }

    pub fn replace(
        &mut self,
        p: &MarketPlan,
        old: &Book,
        id: u32,
        price: i64,
        remaining: i64,
        status: Status,
    ) -> Option<()> {
        let k = partition(p.tickets[id as usize]);
        let start = p.offsets[k];
        let mut o = self.get(old, id);
        let open = o.status == Status::Open;
        let size = self.size(old, k);
        let requeue = !open || o.price != price || o.remaining < remaining;

        if requeue && status == Status::Open {
            self.stamp = self.stamp.checked_add(1)?;
            o.priority = self.stamp;
        }

        o.price = price;
        o.remaining = remaining;
        o.status = status;
        self.orders.set(id as usize, o);

        if status != Status::Open {
            self.sizes.set(k, size - 1);

            if o.index < size - 1 {
                self.sift(old, k, start, o.index, self.id(old, start + size - 1));
            }
        } else if !open {
            self.sizes.set(k, size + 1);
            self.sift(old, k, start, size, id);
        } else if requeue {
            self.sift(old, k, start, o.index, id);
        }

        Some(())
    }
}
