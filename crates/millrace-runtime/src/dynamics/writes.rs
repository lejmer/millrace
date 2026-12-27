//! Sparse set of provisional state writes. A row is live only when its
//! key round-trips through the dense log, so clearing never scans stale
//! entries, including after a population-wide update.
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::dynamics::Value;

#[derive(Default)]
pub(super) struct Writes {
    index: Vec<u32>,
    rows: Vec<(u32, Value)>,
}

impl Writes {
    pub fn clear(&mut self) {
        self.rows.clear();
    }

    pub fn get(&self, slot: u32) -> Option<Value> {
        let row = *self.index.get(slot as usize)?;
        let &(key, value) = self.rows.get(row as usize)?;

        (slot == key).then_some(value)
    }

    pub fn insert(&mut self, slot: u32, value: Value) -> Result<(), Fault> {
        if self.get(slot).is_some() {
            return Err(Fault::Conflict);
        }

        let key = slot as usize;

        if key >= self.index.len() {
            self.index.resize(key + 1, 0);
        }

        self.index[key] = u32::try_from(self.rows.len()).map_err(|_| Fault::Exhausted)?;
        self.rows.push((slot, value));

        Ok(())
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (u32, Value)> + '_ {
        self.rows.iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_burst_publishes_only_the_current_rows() {
        let mut w = Writes::default();

        for i in 0..100_000 {
            w.insert(i, Value::Int(i.into())).unwrap();
        }

        assert_eq!(w.insert(17, Value::Bool(true)), Err(Fault::Conflict));
        assert_eq!(w.get(17), Some(Value::Int(17)));
        w.clear();
        w.insert(99_999, Value::Int(-1)).unwrap();
        assert_eq!(w.get(0), None);
        assert_eq!(w.get(17), None);
        assert_eq!(w.get(99_999), Some(Value::Int(-1)));
        assert_eq!(w.iter().len(), 1);
    }
}
