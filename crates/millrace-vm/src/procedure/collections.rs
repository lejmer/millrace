mod packed;
mod probe;

use super::{Cause, Fault, V, int};
use millrace_expression_ir::routine::{CollectionOp as Op, Entry};
use millrace_numerics::Number;
use std::hash::{DefaultHasher, Hash, Hasher};

fn component(x: f64, h: &mut DefaultHasher) -> Result<(), Cause> {
    if !x.is_finite() {
        return Err(Cause::Numeric(Fault::Domain));
    }

    // Ordinary numeric equality identifies the two signs of zero.
    h.write_u64(if x == 0. {
        0
    } else {
        x.to_bits()
    });

    Ok(())
}

fn number(n: Number, h: &mut DefaultHasher) -> Result<(), Cause> {
    match n {
        Number::Int(i) => h.write_i64(i),
        Number::Ratio(q) => q.hash(h),
        Number::ExactComplex(a, b) => {
            a.hash(h);
            b.hash(h);
        }
        Number::Real(x) => component(x, h)?,
        Number::Complex(x, y) => {
            component(x, h)?;
            component(y, h)?;
        }
    }

    Ok(())
}

fn hash(key: &V, h: &mut DefaultHasher, work: &mut usize, depth: u8) -> Result<(), Cause> {
    if depth == 0 {
        return Err(Cause::Limit);
    }

    *work = work.checked_sub(1).ok_or(Cause::Limit)?;
    std::mem::discriminant(key).hash(h);

    match key {
        V::Absent => {}
        V::Bool(b) => b.hash(h),
        V::Variant(v) => h.write_usize(v.code),
        V::Num(n) => number(*n, h)?,
        V::Array(a) => {
            let shape = a.shape();

            let (rows, cols) = shape.extents();

            let count = shape.count()?;

            *work = work.checked_sub(count).ok_or(Cause::Limit)?;
            std::mem::discriminant(&shape).hash(h);
            h.write_usize(rows);
            h.write_usize(cols);

            if count != 0 {
                for i in 0..rows {
                    for j in 0..cols {
                        number(a.get(i, j)?, h)?;
                    }
                }
            }
        }
        V::Record(fields) | V::List(fields) => {
            h.write_usize(fields.len());

            for item in fields.iter() {
                hash(item, h, work, depth - 1)?;
            }
        }
        _ => return Err(Cause::Invalid),
    }

    Ok(())
}

pub(super) fn apply(op: Op, [receiver, key, value]: [&V; 3], work: &mut usize) -> Result<V, Cause> {
    let V::Collection(table) = receiver else {
        return Err(Cause::Invalid);
    };

    if op == Op::Probe {
        let V::List(probes) = key else {
            return Err(Cause::Invalid);
        };

        return probe::contains(receiver, table, probes, work);
    }

    if op == Op::Count {
        return Ok(V::Num(Number::Int(table.entries.len().try_into().map_err(|_| Cause::Limit)?)));
    }

    if matches!(op, Op::KeyAt | Op::ValueAt) {
        let i = usize::try_from(int(key)?).map_err(|_| Fault::Index)?;
        let e = table.entries.nth(i).ok_or(Fault::Index)?;

        return if op == Op::KeyAt {
            Ok(e.key.clone())
        } else {
            e.value.clone().ok_or(Cause::Invalid)
        };
    }

    let before = *work;
    let mut hasher = DefaultHasher::new();

    hash(key, &mut hasher, work, 64)?;

    let digest = hasher.finish();
    let cost = before - *work;

    let same = |e: &Entry| -> Result<bool, Cause> {
        *work = work.checked_sub(cost).ok_or(Cause::Limit)?;

        Ok(crate::intrinsic::equal(key, &e.key)?)
    };

    match op {
        Op::Get => Ok(table
            .entries
            .get(digest, same)?
            .and_then(|e| e.value.clone())
            .unwrap_or(V::Absent)),
        Op::Contains => Ok(V::Bool(table.entries.get(digest, same)?.is_some())),
        Op::Remove => {
            let mut next = table.as_ref().clone();

            next.entries.remove(digest, same)?;

            Ok(V::Collection(next.into()))
        }
        Op::Include | Op::Put => {
            let mut next = table.as_ref().clone();

            let entry = Entry {
                key: key.clone(),
                value: table.map.then(|| value.clone()),
            };

            if !next.entries.insert_with(digest, same, entry, |old, new| {
                table.map.then(|| Entry { key: old.key.clone(), value: new.value })
            })? {
                return Err(Cause::Limit);
            }

            Ok(V::Collection(next.into()))
        }
        _ => Err(Cause::Invalid),
    }
}
