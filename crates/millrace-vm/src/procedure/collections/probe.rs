use super::{Cause, Number, Op, V, apply, packed::Packed};
use millrace_expression_ir::routine::Collection;

fn integer(value: &V) -> Option<u64> {
    match value {
        V::Num(Number::Int(i)) => Some(*i as u64),
        V::Variant(v) => Some(u64::from(v.code)),
        _ => None,
    }
}

struct Index {
    packed: Packed,
    absent: bool,
}

impl Index {
    fn build(table: &Collection, count: usize, work: &mut usize) -> Result<Option<Self>, Cause> {
        let n = table.entries.len();

        if n == 0 || n > 1 << 19 || count < 64 || count < 2 * n {
            return Ok(None);
        }

        let mut keys = table.entries.iter().map(|e| &e.key).filter(|k| **k != V::Absent);

        if keys.next().and_then(integer).is_none() {
            return Ok(None);
        }

        *work = work.checked_sub(n).ok_or(Cause::Limit)?;

        let mut packed = Packed::new(n).ok_or(Cause::Limit)?;
        let mut absent = false;

        for entry in table.entries.iter() {
            if matches!(entry.key, V::Absent) {
                absent = true;
            } else {
                packed.insert(integer(&entry.key).ok_or(Cause::Invalid)?);
            }
        }

        Ok(Some(Self { packed, absent }))
    }
}

pub(super) fn contains(receiver: &V, table: &Collection, probes: &[V], work: &mut usize) -> Result<V, Cause> {
    let n = probes.len();

    *work = work.checked_sub(n).ok_or(Cause::Limit)?;

    let index = Index::build(table, n, work)?;
    let mut output = Vec::new();

    output.try_reserve_exact(n).map_err(|_| Cause::Limit)?;

    let scalar = |item: &V, work: &mut usize| apply(Op::Contains, [receiver, item, &V::Absent], work);

    let mut tail = probes;

    if let Some(index) = index {
        let (blocks, rest) = probes.as_chunks::<8>();

        for block in blocks {
            let keys = std::array::from_fn(|i| integer(&block[i]).unwrap_or_default());
            let found = index.packed.probe(keys);

            for (item, hit) in block.iter().zip(found) {
                output.push(match (item, hit) {
                    (V::Absent, _) => V::Bool(index.absent),
                    (_, Some(b)) if integer(item).is_some() => V::Bool(b),
                    _ => scalar(item, work)?,
                });
            }
        }

        tail = rest;
    }

    for item in tail {
        output.push(scalar(item, work)?);
    }

    Ok(V::List(output.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    fn key(i: usize) -> V {
        if i.is_multiple_of(67) {
            V::Absent
        } else {
            V::Num(Number::Int((i as i64).wrapping_mul(-123456789012345)))
        }
    }

    fn set(n: usize) -> V {
        let mut set = V::Collection(Collection::default().into());
        let mut work = usize::MAX;

        for i in 0..n {
            set = apply(Op::Include, [&set, &key(i), &V::Absent], &mut work).unwrap();
        }

        set
    }

    fn scalar(set: &V, items: &[V]) -> V {
        let mut work = usize::MAX;

        V::List(
            items
                .iter()
                .map(|item| apply(Op::Contains, [set, item, &V::Absent], &mut work).unwrap())
                .collect(),
        )
    }

    fn batch(set: &V, items: &[V]) -> V {
        let V::Collection(table) = set else {
            unreachable!()
        };

        let mut work = usize::MAX;

        contains(set, table, items, &mut work).unwrap()
    }

    #[test]
    fn projections_agree_for_unaligned_nullable_keys_tails_and_collisions() {
        for size in [0, 1, 7, 32, 63, 512] {
            let set = set(size);
            let input = (0..2054).map(|i| key(i % (2 * size + 1))).collect::<Vec<_>>();

            for end in [0, 7, 63, 64, 65, 129, 2053] {
                let items = &input[1..end + 1];

                assert_eq!(batch(&set, items), scalar(&set, items));
            }
        }

        // All hash values occupy the sole bucket. The fifth key needs
        // an exact fallback, as does a missing key in this bucket.
        let mut packed = Packed::new(1).unwrap();

        for i in 0..5 {
            packed.insert(i);
        }

        assert_eq!(
            packed.probe([0, 1, 2, 3, 4, 5, 6, 7]),
            [
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                None,
                None,
                None,
                None
            ]
        );
    }

    #[test]
    fn worker_scratch_is_private_and_work_exhaustion_is_atomic() {
        let keys = set(128);
        let input = (0..2053).map(|i| key(i % 256)).collect::<Vec<_>>();
        let reference = scalar(&keys, &input);

        let V::Collection(table) = &keys else {
            unreachable!()
        };

        let mut work = usize::MAX;

        contains(&keys, table, &input, &mut work).unwrap();

        let budget = usize::MAX - work;

        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let mut short = budget - 1;

                    assert!(matches!(contains(&keys, table, &input, &mut short), Err(Cause::Limit)));

                    let mut exact = budget;

                    assert_eq!(contains(&keys, table, &input, &mut exact).unwrap(), reference);
                    assert_eq!(exact, 0);
                });
            }
        });
    }

    #[test]
    #[ignore = "Release-mode membership probe measurement"]
    fn measure_membership() {
        for (size, probes) in [
            (7, 13),
            (32, 64),
            (32, 4095),
            (1024, 2048),
            (1024, 65537),
            (16384, 131073),
        ] {
            let keys = set(size);
            let input = (0..probes).map(|i| key(i % (size * 2))).collect::<Vec<_>>();
            let repeat = 1_000_000 / probes;

            assert_eq!(batch(&keys, &input), scalar(&keys, &input));

            let measure = |f: fn(&V, &[V]) -> V| {
                let start = Instant::now();

                for _ in 0..repeat {
                    black_box(f(black_box(&keys), black_box(&input)));
                }

                start.elapsed().as_nanos() / (probes * repeat) as u128
            };

            let V::Collection(table) = &keys else {
                unreachable!()
            };

            let mut work = usize::MAX;
            let bytes = Index::build(table, probes, &mut work).unwrap().map_or(0, |i| i.packed.bytes());

            println!(
                "keys={size} probes={probes} packed_bytes={bytes} scalar_ns={} batch_ns={}",
                measure(scalar),
                measure(batch)
            );
        }
    }
}
