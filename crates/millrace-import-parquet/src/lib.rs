//! Flat projected storage. Read only requested column chunks. Integer
//! ticks already use the supplied economic timeline. Never reinterpret
//! a civil timestamp, floating price or byte array as such an integer.
use millrace_base::Cancellation;
use millrace_import::{Batch, Error, Input, Reader, Role};
use parquet::{
    basic::{ConvertedType, Type},
    column::reader::{ColumnReader, ColumnReaderImpl},
    data_type::DataType,
    file::reader::{FileReader, SerializedFileReader},
    schema::types::ColumnDescriptor,
};

mod chunks;
mod timestamp;
mod window;

use timestamp::Conversion;
pub use timestamp::{Clock, Timed};

use window::Filter;
pub use window::Window;

pub struct Parquet;

fn validate(c: &ColumnDescriptor, role: &Role) -> bool {
    if c.path().parts().len() != 1 || c.max_rep_level() != 0 || c.max_def_level() > 1 {
        return false;
    }

    if role.text() {
        return c.physical_type() == Type::BYTE_ARRAY && c.converted_type() == ConvertedType::UTF8;
    }

    if role.boolean() {
        return c.physical_type() == Type::BOOLEAN && c.logical_type_ref().is_none();
    }

    if !matches!(c.physical_type(), Type::INT32 | Type::INT64) {
        return false;
    }

    match c.converted_type() {
        ConvertedType::DECIMAL => {
            role.scale().is_some_and(|s| i32::from(s) == c.type_scale()) && (1..=18).contains(&c.type_precision())
        }
        ConvertedType::NONE => c.logical_type_ref().is_none() && role.scale().is_none_or(|s| s == 0),
        ConvertedType::INT_64 | ConvertedType::INT_32 => role.scale().is_none_or(|s| s == 0),
        // Millrace result tables store these roles as unsigned columns.
        // Batch::push checks every selected key through u64::try_from
        // before narrowing. High-bit INT64 values therefore cannot pass
        // as a negative signed value. Keep payload conversion explicit.
        ConvertedType::UINT_64 => {
            c.physical_type() == Type::INT64
                && matches!(
                    role,
                    Role::Entity | Role::Event | Role::Available | Role::Sequence | Role::Revision | Role::Batch
                )
        }
        _ => false,
    }
}

impl Reader for Parquet {
    fn identity(&self) -> Vec<u8> {
        b"parquet".to_vec()
    }

    fn decode(&self, input: Input, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error> {
        decode(input, projection, stop, None, None)
    }
}

fn decode(
    input: Input,
    projection: &mut Batch<'_>,
    stop: &dyn Cancellation,
    window: Option<&Window>,
    clock: Option<&Clock>,
) -> Result<(), Error> {
    if window.is_some_and(|w| !w.valid()) {
        return Err(Error::Schema);
    }

    let file = SerializedFileReader::new(chunks::Source(input)).map_err(|_| Error::Format)?;
    let meta = file.metadata().file_metadata();
    let total = usize::try_from(meta.num_rows()).map_err(|_| Error::Format)?;

    if window.is_none() {
        projection.check_rows(total)?;
    }

    let event = projection
        .fields()
        .iter()
        .position(|f| matches!(f.role, Role::Event))
        .ok_or(Error::Schema)?;

    let mut mask = Vec::new();

    let schema = meta.schema_descr();
    let columns = projection.resolve(&schema.columns().iter().map(|c| c.name()).collect::<Vec<_>>())?;

    let mut conversions = Vec::with_capacity(columns.len());

    for (field, &index) in columns.iter().enumerate() {
        let desc = schema.column(index);
        let role = &projection.fields()[field].role;
        let conversion = Conversion::resolve(&desc, role, clock);

        if conversion.is_none() && !validate(&desc, role) {
            return Err(Error::Field(field));
        }

        conversions.push(conversion);
    }

    let mut seen = 0usize;

    for g in 0..file.num_row_groups() {
        stop.check()?;

        let group = file.get_row_group(g).map_err(|_| Error::Format)?;
        let n = usize::try_from(group.metadata().num_rows()).map_err(|_| Error::Format)?;

        if n > total - seen {
            return Err(Error::Format);
        }

        seen += n;

        let selected = window.is_some();

        // Check the declared bounds before opening any selected column.
        // A flat field has one level entry per logical row, including nulls.
        for &index in &columns {
            let chunk = group.metadata().column(index);

            if chunk.num_values() != n as i64 || chunk.compressed_size() < 0 || chunk.uncompressed_size() < 0 {
                return Err(Error::Format);
            }
        }

        if let Some(window) = window {
            let index = columns[event];
            let desc = schema.column(index);

            if conversions[event].is_none() && window.excludes(group.metadata().column(index), &desc) {
                continue;
            }
        }

        if columns.iter().any(|&i| {
            let c = group.metadata().column(i);

            c.compressed_size().max(c.uncompressed_size()) > 64 << 20
        }) {
            return Err(Error::Budget);
        }

        if let Some(window) = window {
            let index = columns[event];
            let desc = schema.column(index);

            // Account for one candidate group even if few rows survive.
            projection.check_rows(n)?;
            mask.clear();
            mask.try_reserve_exact(n.div_ceil(64)).map_err(|_| Error::Budget)?;
            mask.resize(n.div_ceil(64), 0u64);

            let mut sink = Sink {
                base: seen - n,
                projection,
                field: event,
                desc: &desc,
                stop,
                conversion: conversions[event],
            };

            sink.consume(
                group.get_column_reader(index).map_err(|_| Error::Format)?,
                n,
                Filter::Event(window, &mut mask),
            )?;

            if mask.iter().all(|word| *word == 0) {
                continue;
            }
        }

        for (field, &index) in columns.iter().enumerate() {
            if selected && field == event {
                continue;
            }

            let desc = schema.column(index);

            let mut sink = Sink {
                base: seen - n,
                projection,
                field,
                desc: &desc,
                stop,
                conversion: conversions[field],
            };

            let filter = if selected {
                Filter::Masked(&mask)
            } else {
                Filter::All
            };

            sink.consume(group.get_column_reader(index).map_err(|_| Error::Format)?, n, filter)?;
        }
    }

    if seen != total {
        return Err(Error::Format);
    }

    Ok(())
}

struct Sink<'a, 'b> {
    base: usize,
    projection: &'a mut Batch<'b>,
    field: usize,
    desc: &'a ColumnDescriptor,
    stop: &'a dyn Cancellation,
    conversion: Option<Conversion<'a>>,
}

impl Sink<'_, '_> {
    fn consume(&mut self, reader: ColumnReader, n: usize, filter: Filter<'_>) -> Result<(), Error> {
        match reader {
            ColumnReader::Int64ColumnReader(c) => self.read(c, n, filter),
            ColumnReader::Int32ColumnReader(c) => self.read(c, n, filter),
            ColumnReader::BoolColumnReader(c) => self.read(c, n, filter),
            ColumnReader::ByteArrayColumnReader(c) => self.read(c, n, filter),
            _ => Err(Error::Field(self.field)),
        }
    }

    fn read<T: DataType>(
        &mut self,
        mut reader: ColumnReaderImpl<T>,
        mut rows: usize,
        mut filter: Filter<'_>,
    ) -> Result<(), Error>
    where
        T::T: Physical,
    {
        let mut row = 0;
        let optional = self.desc.max_def_level() != 0;

        let bound = (self.desc.converted_type() == ConvertedType::DECIMAL)
            .then(|| 10i64.pow(self.desc.type_precision() as u32));

        let mut values = Vec::new();
        let mut levels = Vec::new();

        while rows != 0 {
            self.stop.check()?;

            let count = rows.min(self.projection.batch_size());

            levels.clear();
            values.clear();

            let (n, valid, decoded) = reader
                .read_records(count, optional.then_some(&mut levels), None, &mut values)
                .map_err(|_| Error::Format)?;

            if n == 0 || n > count || n != decoded || values.len() != valid || (optional && levels.len() != n) {
                return Err(Error::Format);
            }

            let mut numbers = values.iter();

            let mut presence = levels.iter();

            for _ in 0..n {
                let v = if optional && presence.next() == Some(&0) {
                    None
                } else {
                    Some(numbers.next().ok_or(Error::Format)?)
                };

                // Report physical input rows even when earlier groups
                // were skipped or only part of this group survives.
                let mut consume = || -> Result<(), Error> {
                    if let Some(conversion) = self.conversion {
                        if filter.selected(row) {
                            let stamp = v
                                .and_then(Physical::signed)
                                .and_then(|n| conversion.convert(n))
                                .ok_or(Error::Value { field: self.field, row })?;

                            if filter.keep(row, Some(&stamp), self.field)? {
                                self.projection.push(self.field, Some(stamp))?;
                            }
                        }
                    } else if filter.keep(row, v, self.field)? {
                        T::T::decode(v, self.projection, self.field, bound)?;
                    }

                    Ok(())
                };

                consume().map_err(|error| match error {
                    Error::Value { field, .. } => Error::Value { field, row: self.base + row },
                    other => other,
                })?;

                row += 1;
            }

            if numbers.next().is_some() {
                return Err(Error::Format);
            }

            rows -= n;
        }

        Ok(())
    }
}

trait Physical {
    fn signed(&self) -> Option<i64> {
        None
    }

    fn tick(&self) -> Option<u64> {
        None
    }

    fn decode(value: Option<&Self>, projection: &mut Batch<'_>, field: usize, bound: Option<i64>) -> Result<(), Error>;
}

macro_rules! numeric {
    ($t:ty) => {
        impl Physical for $t {
            fn signed(&self) -> Option<i64> {
                Some(i64::from(*self))
            }
            fn tick(&self) -> Option<u64> {
                u64::try_from(i64::from(*self)).ok()
            }

            fn decode(
                value: Option<&Self>,
                projection: &mut Batch<'_>,
                field: usize,
                bound: Option<i64>,
            ) -> Result<(), Error> {
                let n = value.copied().map(i64::from);
                if n.zip(bound).is_some_and(|(v, b)| v <= -b || v >= b) {
                    return Err(Error::Field(field));
                }

                projection.push(field, n)
            }
        }
    };
}

numeric!(i64);

numeric!(i32);

numeric!(bool);

impl Physical for parquet::data_type::ByteArray {
    fn decode(value: Option<&Self>, projection: &mut Batch<'_>, field: usize, _: Option<i64>) -> Result<(), Error> {
        let text = value
            .map(|v| std::str::from_utf8(v.data()).map_err(|_| Error::Field(field)))
            .transpose()?;

        projection.push_text(field, text)
    }
}
