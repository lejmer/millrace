//! Measure conversion of a real result batch to Arrow Int64 buffer layout.
//! The companion DuckDB run checks a producer and consumer over a C stream.
use millrace_results::{Batch, Cell, Column, Field, Kind, Values};
use std::hint::black_box;
use std::time::Instant;

#[derive(Default)]
struct Buffers {
    validity: Vec<u8>,
    slots: Vec<i64>,
}

struct Int64<'a> {
    validity: Option<&'a [u8]>,
    values: &'a [i64],
}

impl Int64<'_> {
    fn get(&self, i: usize) -> Option<i64> {
        self.validity
            .is_none_or(|v| v[i / 8] & (1 << (i % 8)) != 0)
            .then(|| self.values[i])
    }
}

impl Buffers {
    fn convert<'a>(&'a mut self, column: &'a Column) -> Int64<'a> {
        let Values::I64(dense) = &column.values else {
            unreachable!()
        };

        let levels = &column.levels;

        if levels.is_empty() || dense.len() == levels.len() {
            return Int64 { validity: None, values: dense };
        }

        self.validity.clear();
        self.slots.clear();

        let mut values = dense.iter();

        for group in levels.chunks(8) {
            let mut bits = 0;

            for (shift, &level) in group.iter().enumerate() {
                let value = if level > 0 {
                    bits |= 1 << shift;

                    *values.next().unwrap()
                } else {
                    0
                };

                self.slots.push(value);
            }

            self.validity.push(bits);
        }

        assert!(values.next().is_none());

        Int64 {
            validity: Some(&self.validity),
            values: &self.slots,
        }
    }
}

fn measure(n: usize, every: usize) {
    let mut batch = Batch::project(&[Field { name: "value", kind: Kind::I64, nullable: true }], |_| true);
    let at = |i: usize| (every == 0 || !i.is_multiple_of(every)).then_some(i as i64);

    let build = |b: &mut Batch| {
        b.clear();

        for i in 0..n {
            b.push(&[at(i).map_or(Cell::Null, Cell::I64)]).unwrap();
        }
    };

    let repeats = 8_388_608 / n;

    build(&mut batch);

    let start = Instant::now();

    for _ in 0..repeats {
        build(black_box(&mut batch));
        black_box(&batch);
    }

    let per_row = |start: Instant| start.elapsed().as_nanos() as f64 / (n * repeats) as f64;
    let build_ns = per_row(start);
    let column = batch.columns().next().unwrap();
    let mut buffers = Buffers::default();
    let array = buffers.convert(column);

    for i in 0..n {
        assert_eq!(array.get(i), at(i));
    }

    let Values::I64(values) = &column.values else {
        unreachable!()
    };

    assert_eq!(values.as_ptr() == array.values.as_ptr(), every == 0);

    let dense = values.len() * 8 + column.levels.len() * 2;
    let copied = buffers.slots.len() * 8 + buffers.validity.len();

    let start = Instant::now();

    for _ in 0..repeats {
        black_box(buffers.convert(black_box(column)));
    }

    let convert_ns = per_row(start);

    println!("rows={n} every={every} dense={dense} copied={copied} build={build_ns:.3} convert={convert_ns:.3} ns/row");
}

fn main() {
    for n in [4095, 65536] {
        for every in [0, 16, 2, 1] {
            measure(n, every);
        }
    }
}
