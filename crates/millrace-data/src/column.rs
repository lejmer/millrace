use crate::Error;
use millrace_core::ColumnId;
use millrace_symbols::{Domain, ScalarValue, Type};
use sha2::{Digest, Sha256};

/// One physical representation per column. A fixed decimal scale costs
/// one denominator per column, regardless of the observation count.
#[derive(Debug)]
pub enum Values {
    Integer(Vec<i64>),
    Decimal {
        coefficients: Vec<i64>,
        scale: u8,
    },
    Boolean(Vec<bool>),
    Category {
        codes: Vec<u32>,
        members: Vec<std::sync::Arc<millrace_symbols::Variant>>,
    },
}

#[derive(Debug)]
pub struct Column {
    pub id: ColumnId,
    pub ty: Type,
    pub values: Values,
    /// Absent for required columns. Set bits distinguish null from zero.
    pub nulls: Option<Vec<u64>>,
}

impl Column {
    pub(crate) fn validate(&self, len: usize) -> Result<(), Error> {
        let valid = match (&self.values, &self.ty) {
            (Values::Integer(v), Type::Number(Domain::Int, _)) => v.len() == len,
            (Values::Decimal { coefficients, scale }, Type::Number(Domain::Rational, _)) => {
                *scale <= 18 && coefficients.len() == len
            }
            (Values::Category { codes, members }, Type::Enum(domain)) => {
                !members.is_empty()
                    && members.len() == domain.variants.len()
                    && codes.len() == len
                    && members.iter().enumerate().all(|(i, m)| {
                        m.code as usize == i && m.owner == domain.identity && domain.variants.get(&m.label) == Some(m)
                    })
                    && codes.iter().all(|&code| (code as usize) < members.len())
            }
            (Values::Boolean(v), Type::Bool) => v.len() == len,
            _ => false,
        };

        if !valid
            || self.nulls.as_ref().is_some_and(|bits| {
                bits.len() != len.div_ceil(64)
                    || (!len.is_multiple_of(64) && bits.last().is_some_and(|v| v >> (len % 64) != 0))
            })
        {
            return Err(Error::InvalidColumn(self.id));
        }

        Ok(())
    }

    pub(crate) fn absent(&self, i: usize) -> bool {
        self.nulls.as_ref().is_some_and(|bits| bits[i / 64] & (1 << (i % 64)) != 0)
    }

    pub(crate) fn value(&self, i: usize) -> Option<ScalarValue> {
        if self.absent(i) {
            return None;
        }

        Some(match &self.values {
            Values::Integer(v) => ScalarValue::Integer(v[i]),
            Values::Decimal { coefficients, scale } => ScalarValue::Ratio {
                numerator: coefficients[i],
                denominator: 10i64.pow((*scale).into()),
            },
            Values::Boolean(v) => ScalarValue::Boolean(v[i]),
            Values::Category { .. } => return None,
        })
    }

    pub(crate) fn digest(&self, h: &mut Sha256, stop: &dyn millrace_base::Cancellation) -> Result<(), Error> {
        h.update(self.id.0.to_le_bytes());

        let schema = bincode::serialize(&self.ty).map_err(|_| Error::InvalidColumn(self.id))?;

        h.update((schema.len() as u64).to_le_bytes());
        h.update(schema);
        h.update([self.nulls.is_some() as u8]);

        if let Some(bits) = &self.nulls {
            for b in bits {
                h.update(b.to_le_bytes());
            }
        }

        match &self.values {
            Values::Decimal { coefficients: v, .. } | Values::Integer(v) => {
                if let Values::Decimal { scale, .. } = &self.values {
                    h.update([*scale]);
                }

                for chunk in v.chunks(4096) {
                    stop.check()?;

                    for n in chunk {
                        h.update(n.to_le_bytes());
                    }
                }
            }
            Values::Category { codes, .. } => {
                for chunk in codes.chunks(4096) {
                    stop.check()?;

                    for code in chunk {
                        h.update(code.to_le_bytes());
                    }
                }
            }
            Values::Boolean(v) => {
                for chunk in v.chunks(4096) {
                    stop.check()?;

                    for b in chunk {
                        h.update([*b as u8]);
                    }
                }
            }
        }

        Ok(())
    }
}
