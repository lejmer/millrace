//! An explicit terminal operation. Nested calls share the ordinary VM
//! stack and budgets. Only active materialisations own an output buffer.
use super::{Cause, V};
use millrace_numerics::Number;

pub(super) struct Buffer {
    pub destination: usize,
    items: Vec<V>,
}

impl Buffer {
    pub fn new(destination: usize) -> Self {
        Self { destination, items: Vec::new() }
    }

    pub fn append(&mut self, item: &V, work: &mut usize) -> Result<(), Cause> {
        *work = work.checked_sub(1).ok_or(Cause::Limit)?;
        self.items.try_reserve(1).map_err(|_| Cause::Limit)?;
        self.items.push(item.clone());

        Ok(())
    }

    pub fn finish(mut self, sorted: bool, work: &mut usize) -> Result<V, Cause> {
        if sorted && !self.items.is_empty() {
            let n = self.items.len();
            let cost = n.checked_mul(1 + n.ilog2() as usize).ok_or(Cause::Limit)?;

            *work = work.checked_sub(cost).ok_or(Cause::Limit)?;

            // Check even singletons. Once validated every comparison
            // has the same ordered domain and cannot fail.
            let V::Num(first) = self.items[0] else {
                return Err(Cause::Invalid);
            };

            for item in &self.items {
                let V::Num(x) = item else {
                    return Err(Cause::Invalid);
                };

                first.compare(*x)?;
            }

            self.items.sort_by(|a, b| {
                let (V::Num(a), V::Num(b)) = (a, b) else {
                    unreachable!()
                };

                Number::compare(*a, *b).expect("validated common ordered domain")
            });
        }

        Ok(V::List(self.items.into()))
    }
}
