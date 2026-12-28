//! Flat projected storage. Read only requested column chunks. Integer
//! ticks already use the supplied economic timeline. Never reinterpret
//! a civil timestamp, floating price or byte array as such an integer.
use millrace_base::Cancellation;
use millrace_import::{Batch, Bytes, Error, Reader, Role};
use parquet::{
    basic::{ConvertedType, Type},
    column::reader::{ColumnReader, ColumnReaderImpl},
    data_type::DataType,
    file::reader::{FileReader, SerializedFileReader},
    schema::types::ColumnDescriptor,
};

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
        _ => false,
    }
}

impl Reader for Parquet {
    fn identity(&self) -> Vec<u8> {
        b"parquet".to_vec()
    }

    fn decode(&self, input: Bytes, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error> {
        let file = SerializedFileReader::new(input).map_err(|_| Error::Format)?;
        let meta = file.metadata().file_metadata();
        let total = usize::try_from(meta.num_rows()).map_err(|_| Error::Format)?;

        projection.check_rows(total)?;

        let schema = meta.schema_descr();
        let columns = projection.resolve(&schema.columns().iter().map(|c| c.name()).collect::<Vec<_>>())?;

        for (field, &index) in columns.iter().enumerate() {
            if !validate(&schema.column(index), &projection.fields()[field].role) {
                return Err(Error::Field(field));
            }
        }

        let mut seen = 0usize;

        for g in 0..file.num_row_groups() {
            stop.check()?;

            let group = file.get_row_group(g).map_err(|_| Error::Format)?;
            let n = usize::try_from(group.metadata().num_rows()).map_err(|_| Error::Format)?;

            if n > total - seen {
                return Err(Error::Format);
            }

            for (field, &index) in columns.iter().enumerate() {
                let desc = schema.column(index);
                let mut sink = Sink { projection, field, desc: &desc, stop };

                match group.get_column_reader(index).map_err(|_| Error::Format)? {
                    ColumnReader::Int64ColumnReader(c) => sink.read(c, n)?,
                    ColumnReader::Int32ColumnReader(c) => sink.read(c, n)?,
                    ColumnReader::BoolColumnReader(c) => sink.read(c, n)?,
                    ColumnReader::ByteArrayColumnReader(c) => sink.read(c, n)?,
                    _ => return Err(Error::Field(field)),
                }
            }

            seen += n;
        }

        if seen != total {
            return Err(Error::Format);
        }

        Ok(())
    }
}

struct Sink<'a, 'b> {
    projection: &'a mut Batch<'b>,
    field: usize,
    desc: &'a ColumnDescriptor,
    stop: &'a dyn Cancellation,
}

impl Sink<'_, '_> {
    fn read<T: DataType>(&mut self, mut reader: ColumnReaderImpl<T>, mut rows: usize) -> Result<(), Error>
    where
        T::T: Physical,
    {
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

                T::T::decode(v, self.projection, self.field, bound)?;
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
    fn decode(value: Option<&Self>, projection: &mut Batch<'_>, field: usize, bound: Option<i64>) -> Result<(), Error>;
}

macro_rules! numeric {
    ($t:ty) => {
        impl Physical for $t {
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
