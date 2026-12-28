//! Explicit UTF-8 dialect. Decimal text never passes through floating point.
mod checked;

use millrace_base::Cancellation;
use millrace_import::{Batch, Error, Input, Reader, Role};

pub struct Csv {
    pub delimiter: u8,
    pub quote: u8,
    pub decimal: u8,
    pub null: String,
}

impl Default for Csv {
    fn default() -> Self {
        Self {
            delimiter: b',',
            quote: b'"',
            decimal: b'.',
            null: String::new(),
        }
    }
}

impl Reader for Csv {
    fn identity(&self) -> Vec<u8> {
        let mut id = b"csv-utf8".to_vec();

        id.extend([self.delimiter, self.quote, self.decimal]);
        id.extend(self.null.as_bytes());

        id
    }

    fn decode(&self, input: Input, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error> {
        if self.delimiter == self.quote
            || self.quote == self.decimal
            || !matches!(self.decimal, b'.' | b',')
            || [self.delimiter, self.quote]
                .iter()
                .any(|b| !b.is_ascii() || matches!(b, b'\r' | b'\n' | 0))
            || (self.null.parse::<f64>().is_ok() || matches!(self.null.as_str(), "true" | "false"))
        {
            return Err(Error::Schema);
        }

        let mut reader = csv::ReaderBuilder::new()
            .delimiter(self.delimiter)
            .quote(self.quote)
            .from_reader(checked::Checked::new(input, self, stop)?);

        let header = match reader.headers() {
            Ok(header) => header,
            Err(_) => return Err(reader.get_mut().failure()),
        };

        let columns = projection.resolve(&header.iter().collect::<Vec<_>>())?;
        let fields = projection.fields();
        let mut record = csv::StringRecord::new();
        let mut row = 0;

        while reader.read_record(&mut record).map_err(|_| reader.get_mut().failure())? {
            if row % projection.batch_size() == 0 {
                stop.check()?;
            }

            for (field, &index) in columns.iter().enumerate() {
                let text = &record[index];

                if fields[field].role.text() {
                    projection.push_text(field, (text != self.null).then_some(text))?;
                    continue;
                }

                let value = if text == self.null {
                    None
                } else {
                    Some(self.value(text, &fields[field].role).ok_or(Error::Value { field, row })?)
                };

                projection.push(field, value)?;
            }

            row += 1;
        }

        Ok(())
    }
}

impl Csv {
    fn value(&self, text: &str, role: &Role) -> Option<i64> {
        if role.boolean() {
            return text.parse::<bool>().ok().map(i64::from);
        }

        let Some(scale) = role.scale() else {
            return text.parse().ok();
        };

        let raw = text.strip_prefix(['-', '+']).unwrap_or(text);

        let (whole, frac) = match raw.split_once(char::from(self.decimal)) {
            Some((_, "")) => return None,
            Some(parts) => parts,
            None => (raw, ""),
        };

        if whole.is_empty() || !whole.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }

        let significant = frac.trim_end_matches('0');

        if significant.len() > scale as usize {
            return None;
        }

        let mut value = 0i64;

        let sign = if text.starts_with('-') {
            -1
        } else {
            1
        };

        for digit in whole.bytes().chain(significant.bytes()) {
            value = value.checked_mul(10)?.checked_add(sign * i64::from(digit - b'0'))?;
        }

        value.checked_mul(10i64.pow(u32::from(scale) - significant.len() as u32))
    }
}
