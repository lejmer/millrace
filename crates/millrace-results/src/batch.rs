use super::{Cell, Field, Kind};
use std::io;

pub enum Values {
    Bool(Vec<bool>),
    I64(Vec<i64>),
    U64(Vec<u64>),
    F64(Vec<f64>),
    Utf8 {
        bytes: String,
        ends: Vec<usize>,
    },
}

/// Dense, non-null values. Optional columns carry one definition level per row.
pub struct Column {
    pub field: Field,
    pub levels: Vec<i16>,
    pub values: Values,
}

impl Column {
    fn new(field: Field) -> Self {
        let values = match field.kind {
            Kind::Bool => Values::Bool(vec![]),
            Kind::I64 => Values::I64(vec![]),
            Kind::U64 => Values::U64(vec![]),
            Kind::F64 => Values::F64(vec![]),
            Kind::Utf8 => Values::Utf8 { bytes: String::new(), ends: vec![0] },
        };

        Self { field, levels: vec![], values }
    }

    fn push(&mut self, value: Cell<'_>) {
        if self.field.nullable {
            self.levels.push(i16::from(!matches!(value, Cell::Null)));
        }

        match (&mut self.values, value) {
            (_, Cell::Null) => {}
            (Values::Bool(v), Cell::Bool(x)) => v.push(x),
            (Values::I64(v), Cell::I64(x)) => v.push(x),
            (Values::U64(v), Cell::U64(x)) => v.push(x),
            (Values::F64(v), Cell::F64(x)) => v.push(x),
            (Values::Utf8 { bytes, ends }, Cell::Text(s)) => {
                bytes.push_str(s);
                ends.push(bytes.len());
            }
            _ => unreachable!("checked before insertion"),
        }
    }

    pub fn dense(&self, index: usize) -> Cell<'_> {
        match &self.values {
            Values::Bool(a) => Cell::Bool(a[index]),
            Values::I64(a) => Cell::I64(a[index]),
            Values::U64(a) => Cell::U64(a[index]),
            Values::F64(a) => Cell::F64(a[index]),
            Values::Utf8 { bytes, ends } => Cell::Text(&bytes[ends[index]..ends[index + 1]]),
        }
    }

    fn clear(&mut self) {
        self.levels.clear();

        match &mut self.values {
            Values::Bool(v) => v.clear(),
            Values::I64(v) => v.clear(),
            Values::U64(v) => v.clear(),
            Values::F64(v) => v.clear(),
            Values::Utf8 { bytes, ends } => {
                bytes.clear();
                ends.truncate(1);
            }
        }
    }
}

pub struct Batch {
    columns: Vec<(usize, Column)>,
    width: usize,
    rows: usize,
    bytes: usize,
}

impl Batch {
    pub fn project(fields: &[Field], keep: impl Fn(Field) -> bool) -> Self {
        let columns = fields
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, f)| keep(f))
            .map(|(i, f)| (i, Column::new(f)))
            .collect();

        Self { columns, width: fields.len(), rows: 0, bytes: 0 }
    }

    pub fn columns(&self) -> impl ExactSizeIterator<Item = &Column> {
        self.columns.iter().map(|(_, c)| c)
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn push(&mut self, row: &[Cell<'_>]) -> io::Result<()> {
        if row.len() != self.width || self.columns.iter().any(|(i, c)| !row[*i].accepts(c.field)) {
            return Err(io::ErrorKind::InvalidData.into());
        }

        for (i, c) in &mut self.columns {
            c.push(row[*i]);
            self.bytes += 10;

            if let Cell::Text(s) = row[*i] {
                self.bytes += s.len();
            }
        }

        self.rows += 1;

        Ok(())
    }

    pub fn clear(&mut self) {
        self.rows = 0;
        self.bytes = 0;

        for (_, c) in &mut self.columns {
            c.clear();
        }
    }
}
