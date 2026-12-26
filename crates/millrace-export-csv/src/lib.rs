//! RFC-style UTF-8 records. Null is \N. Escape leading backslashes in strings.
use millrace_export::{Encoding, Output, Receipt, Writer};
use millrace_results::{Batch, Cell, Schema};
use std::{fmt::Write, io};

pub struct Csv;

struct Encoder {
    writer: csv::Writer<Output>,
    positions: Vec<usize>,
    field: String,
}

impl Encoding for Csv {
    fn extension(&self) -> &'static str {
        "csv"
    }

    fn encode(&self, schema: &Schema, out: Output) -> io::Result<Box<dyn Writer>> {
        let mut writer = csv::Writer::from_writer(out);

        writer.write_record(schema.columns.iter().map(|f| f.name))?;

        Ok(Box::new(Encoder {
            writer,
            positions: vec![0; schema.columns.len()],
            field: String::new(),
        }))
    }
}

impl Writer for Encoder {
    fn write(&mut self, batch: &Batch) -> io::Result<()> {
        self.positions.fill(0);

        for row in 0..batch.rows() {
            for (col, pos) in batch.columns().zip(&mut self.positions) {
                if col.levels.get(row) == Some(&0) {
                    self.writer.write_field(r"\N")?;
                    continue;
                }

                let field = &mut self.field;

                field.clear();

                match col.dense(*pos) {
                    Cell::Text(text) => {
                        if text.starts_with('\\') {
                            field.push('\\');
                        }

                        field.push_str(text);
                    }
                    Cell::Bool(v) => field.push_str(if v {
                        "true"
                    } else {
                        "false"
                    }),
                    Cell::I64(v) => write!(field, "{v}").unwrap(),
                    Cell::U64(v) => write!(field, "{v}").unwrap(),
                    Cell::F64(v) => write!(field, "{v}").unwrap(),
                    Cell::Null => unreachable!(),
                }

                *pos += 1;
                self.writer.write_field(&*field)?;
            }

            self.writer.write_record(None::<&str>)?;
        }

        Ok(())
    }

    fn finish(self: Box<Self>) -> io::Result<Receipt> {
        self.writer.into_inner().map_err(|e| e.into_error())?.finish()
    }
}
