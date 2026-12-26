//! One typed batch per row group. No Arrow conversion or engine dependency.
use millrace_export::{Encoding, Output, Receipt, Writer};
use millrace_results::{Batch, Kind, Schema, Values};
use parquet::{
    basic::{Compression, Encoding as Codec, LogicalType, Repetition, Type as Physical},
    data_type::{BoolType, ByteArray, ByteArrayType, DoubleType, Int64Type},
    file::{
        properties::{EnabledStatistics, WriterProperties},
        writer::SerializedFileWriter,
    },
    schema::types::Type,
};
use std::io;

pub struct Parquet;

struct Encoder {
    writer: SerializedFileWriter<Output>,
    unsigned: Vec<i64>,
    strings: Vec<ByteArray>,
}

impl Encoding for Parquet {
    fn batches_per_file(&self) -> usize {
        // Bound live row group metadata and leave room for wide schemas.
        256
    }

    fn extension(&self) -> &'static str {
        "parquet"
    }

    fn encode(&self, schema: &Schema, out: Output) -> io::Result<Box<dyn Writer>> {
        let mut fields = Vec::new();
        let mut props = WriterProperties::builder().set_dictionary_enabled(false);

        for f in &schema.columns {
            // Clock and identity columns are usually monotone or repeated.
            // Avoid a dictionary allocation per high-cardinality numeric column.
            props = match f.kind {
                Kind::I64 | Kind::U64 => props.set_column_encoding(f.name.into(), Codec::DELTA_BINARY_PACKED),
                Kind::Utf8 => props.set_column_dictionary_enabled(f.name.into(), true),
                _ => props,
            };

            let (storage, logical) = match f.kind {
                Kind::I64 => (Physical::INT64, None),
                Kind::U64 => (Physical::INT64, Some(LogicalType::Integer { bit_width: 64, is_signed: false })),
                Kind::Bool => (Physical::BOOLEAN, None),
                Kind::F64 => (Physical::DOUBLE, None),
                Kind::Utf8 => (Physical::BYTE_ARRAY, Some(LogicalType::String)),
            };

            let field = Type::primitive_type_builder(f.name, storage)
                .with_repetition(if f.nullable {
                    Repetition::OPTIONAL
                } else {
                    Repetition::REQUIRED
                })
                .with_logical_type(logical)
                .build()
                .map_err(io::Error::other)?;

            fields.push(field.into());
        }

        let root = Type::group_type_builder(schema.name)
            .with_fields(fields)
            .build()
            .map_err(io::Error::other)?;

        let props = props
            .set_compression(Compression::SNAPPY)
            .set_statistics_enabled(EnabledStatistics::Chunk)
            .build();

        let writer = SerializedFileWriter::new(out, root.into(), props.into()).map_err(io::Error::other)?;

        Ok(Box::new(Encoder { writer, unsigned: vec![], strings: vec![] }))
    }
}

impl Writer for Encoder {
    fn write(&mut self, batch: &Batch) -> io::Result<()> {
        let mut group = self.writer.next_row_group().map_err(io::Error::other)?;

        for column in batch.columns() {
            let mut sink = group
                .next_column()
                .map_err(io::Error::other)?
                .ok_or(io::ErrorKind::InvalidData)?;

            let levels = column.field.nullable.then_some(column.levels.as_slice());

            match &column.values {
                Values::Bool(v) => sink.typed::<BoolType>().write_batch(v, levels, None),
                Values::I64(v) => sink.typed::<Int64Type>().write_batch(v, levels, None),
                Values::F64(v) => sink.typed::<DoubleType>().write_batch(v, levels, None),
                Values::U64(v) => {
                    // Parquet stores UINT_64 in the identical signed physical bits.
                    self.unsigned.clear();
                    self.unsigned.extend(v.iter().map(|&x| x as i64));

                    sink.typed::<Int64Type>().write_batch(&self.unsigned, levels, None)
                }
                Values::Utf8 { bytes, ends } => {
                    let data = ByteArray::from(bytes.as_bytes());

                    self.strings.clear();
                    self.strings.extend(ends.windows(2).map(|p| data.slice(p[0], p[1] - p[0])));

                    sink.typed::<ByteArrayType>().write_batch(&self.strings, levels, None)
                }
            }
            .map_err(io::Error::other)?;

            sink.close().map_err(io::Error::other)?;
        }

        self.strings.clear();

        let metadata = group.close().map_err(io::Error::other)?;

        if metadata.num_rows() != batch.rows() as i64 {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(())
    }

    fn finish(self: Box<Self>) -> io::Result<Receipt> {
        self.writer.into_inner().map_err(io::Error::other)?.finish()
    }
}
