//! Reuse short immutable records across dynamic activations. Release in
//! reverse construction order so outer records let go of their fields first.
use super::{Arc, Cause, V, get};

const MAX_WIDTH: usize = 16;
const MAX_CELLS: usize = 256;

#[derive(Default)]
pub(super) struct Records {
    free: Vec<Vec<Arc<[V]>>>,
    active: Vec<Arc<[V]>>,
    cells: usize,
}

impl Records {
    pub fn reset(&mut self) {
        while let Some(mut record) = self.active.pop() {
            let width = record.len();

            if let Some(fields) = Arc::get_mut(&mut record) {
                // Drop all values, including potentially large arrays.
                fields.fill(V::Bool(false));
                self.free[width].push(record);
            } else {
                // A retained result must stay immutable.
                self.cells -= width;
            }
        }
    }
}

pub(super) fn build(pool: Option<&mut Records>, slots: &[usize], reg: &[Option<V>]) -> Result<V, Cause> {
    let width = slots.len();

    if let Some(pool) = pool
        && (1..=MAX_WIDTH).contains(&width)
    {
        if pool.free.len() <= width {
            pool.free.resize_with(width + 1, Vec::new);
        }

        let buffer = pool.free[width].pop().or_else(|| {
            if pool.cells + width > MAX_CELLS {
                return None;
            }

            pool.cells += width;

            Some(Arc::from_iter((0..width).map(|_| V::Bool(false))))
        });

        if let Some(mut record) = buffer {
            let fields = Arc::get_mut(&mut record).ok_or(Cause::Invalid)?;

            for (field, &slot) in fields.iter_mut().zip(slots) {
                *field = get(reg, slot)?.clone();
            }

            pool.active.push(record.clone());

            return Ok(V::Record(record));
        }
    }

    let fields = slots.iter().map(|&s| get(reg, s).cloned()).collect::<Result<Vec<_>, _>>()?;

    Ok(V::Record(fields.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_results_survive_reuse_and_nested_fields_are_released() {
        let mut records = Records::default();
        let held = build(Some(&mut records), &[0], &[Some(V::Bool(true))]).unwrap();
        let inner = build(Some(&mut records), &[0], &[Some(V::Bool(false))]).unwrap();

        build(Some(&mut records), &[0, 0], &[Some(inner)]).unwrap();
        records.reset();

        assert_eq!(records.cells, 3);
        assert_eq!(records.free[1].len(), 1);
        assert_eq!(records.free[2].len(), 1);

        build(Some(&mut records), &[0], &[Some(V::Bool(false))]).unwrap();
        assert!(matches!(held, V::Record(fields) if matches!(fields[0], V::Bool(true))));
    }
}
