use crate::{Error, Limits, Source};
use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{CategoryCodes, Column, Fact, Key, Snapshot, Time, Values};
use millrace_symbols::{Domain, Encoding, Type};
use std::collections::BTreeSet;

pub struct Mapping {
    pub source: Source,
    /// Host-supplied policy, time base, vintage and transformation identity.
    pub context: [u8; 32],
    pub fields: Vec<Field>,
}

pub struct Field {
    pub name: String,
    pub role: Role,
}

#[derive(Clone)]
pub enum Role {
    Entity,
    Identity(std::sync::Arc<crate::Crosswalk>),
    Event,
    Sequence,
    Revision,
    Available,
    Batch,
    Category {
        id: ColumnId,
        ty: Type,
        encoding: std::sync::Arc<Encoding>,
        nullable: bool,
    },
    Value {
        id: ColumnId,
        ty: Type,
        scale: Option<u8>,
        nullable: bool,
    },
}

impl Role {
    pub(crate) fn signature(&self) -> [u8; 9] {
        let mut result = [0; 9];

        result[0] = match self {
            Self::Entity | Self::Identity(_) => 0,
            Self::Event => 1,
            Self::Sequence => 2,
            Self::Revision => 3,
            Self::Available => 4,
            Self::Batch => 5,
            Self::Category { id, .. } | Self::Value { id, .. } => {
                result[1..].copy_from_slice(&id.0.to_le_bytes());

                6
            }
        };

        result
    }

    pub(crate) fn encoding(&self) -> Option<&Encoding> {
        match self {
            Self::Category { encoding, .. } => Some(encoding),
            Self::Identity(crosswalk) => Some(&crosswalk.encoding),
            _ => None,
        }
    }

    pub fn text(&self) -> bool {
        matches!(self.encoding(), Some(Encoding::Text(_)))
    }

    pub fn scale(&self) -> Option<u8> {
        if let Self::Value { scale, .. } = self {
            *scale
        } else {
            None
        }
    }

    pub fn boolean(&self) -> bool {
        matches!(self, Self::Value { ty: Type::Bool, .. })
    }
}

/// A field is decoded once into its final column or temporal index.
/// Readers append consecutive slices, never materialising a row map.
pub struct Batch<'a> {
    mapping: &'a Mapping,
    limits: Limits,
    batch_end: usize,
    facts: Vec<Fact>,
    fields: Vec<Option<Column>>,
    counts: Vec<usize>,
    multipliers: Vec<i64>,
}

impl<'a> Batch<'a> {
    pub(crate) fn new(mapping: &'a Mapping, limits: Limits) -> Result<Self, Error> {
        if limits.batch == 0 || mapping.fields.len() > limits.cells {
            return Err(Error::Budget);
        }

        let mut roles = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut fields = Vec::new();
        let mut multipliers = vec![1; mapping.fields.len()];

        for (i, f) in mapping.fields.iter().enumerate() {
            if f.name.is_empty() || !names.insert(&f.name) || !roles.insert(f.role.signature()) {
                return Err(Error::Field(i));
            }

            fields.push(if let Role::Category { id, ref ty, ref encoding, nullable } = f.role {
                let Type::Enum(domain) = ty else {
                    return Err(Error::Field(i));
                };

                let mut members = domain.variants.values().cloned().collect::<Vec<_>>();

                members.sort_unstable_by_key(|m| m.code);

                let mut codes = match encoding.as_ref() {
                    Encoding::Text(map) => map.values().copied().collect::<Vec<_>>(),
                    Encoding::Integer(map) => map.values().copied().collect::<Vec<_>>(),
                };

                codes.sort_unstable();

                if members.is_empty()
                    || codes.len() != members.len()
                    || codes.iter().enumerate().any(|(i, &code)| code != i)
                {
                    return Err(Error::Field(i));
                }

                Some(Column {
                    id,
                    ty: ty.clone(),
                    values: Values::Category { codes: CategoryCodes::new(members.len()), members },
                    nulls: nullable.then(Vec::new),
                })
            } else if let Role::Value { id, ref ty, scale, nullable } = f.role {
                let values = match (ty, scale) {
                    (Type::Bool, None) => Values::Boolean(vec![]),
                    (Type::Number(Domain::Int, u), None) => {
                        let shift = u.scale().filter(|v| (0..=18).contains(v)).ok_or(Error::Field(i))?;

                        multipliers[i] = 10_i64.pow(shift as u32);

                        Values::Integer(vec![])
                    }
                    (Type::Number(Domain::Rational, u), Some(scale @ 0..=18)) => {
                        // Physical decimals are display quantities. Convert once
                        // into exactly the storage units used by source literals.
                        let shift = u
                            .scale()
                            .and_then(|v| v.checked_sub(i64::from(scale)))
                            .filter(|v| (-18..=18).contains(v))
                            .ok_or(Error::Field(i))?;

                        multipliers[i] = 10_i64.pow(shift.max(0) as u32);

                        Values::Decimal { coefficients: vec![], scale: (-shift).max(0) as u8 }
                    }
                    _ => return Err(Error::Field(i)),
                };

                Some(Column {
                    id,
                    ty: ty.clone(),
                    values,
                    nulls: nullable.then(Vec::new),
                })
            } else {
                None
            });
        }

        if !roles.contains(&Role::Event.signature()) || !roles.contains(&Role::Available.signature()) {
            return Err(Error::Schema);
        }

        Ok(Self {
            mapping,
            limits,
            batch_end: limits.rows,
            facts: vec![],
            counts: vec![0; fields.len()],
            multipliers,
            fields,
        })
    }

    pub(crate) fn begin_batch(&mut self) -> Result<usize, Error> {
        let start = self.rows()?;

        self.batch_end = start.saturating_add(self.limits.batch);

        Ok(start)
    }

    /// Enforce a synchronized batch boundary for transactional cursors.
    pub(crate) fn rows(&self) -> Result<usize, Error> {
        if self.counts.iter().any(|&n| n != self.facts.len()) {
            return Err(Error::Format);
        }

        Ok(self.facts.len())
    }

    pub fn fields(&self) -> &'a [Field] {
        &self.mapping.fields
    }

    pub fn batch_size(&self) -> usize {
        self.limits.batch.min(self.limits.rows).clamp(1, 65536)
    }

    pub fn resolve(&self, names: &[&str]) -> Result<Vec<usize>, Error> {
        let mut physical = std::collections::BTreeMap::new();

        for (i, &name) in names.iter().enumerate() {
            if physical.insert(name, i).is_some() {
                return Err(Error::Schema);
            }
        }

        self.fields()
            .iter()
            .enumerate()
            .map(|(i, f)| physical.get(f.name.as_str()).copied().ok_or(Error::Field(i)))
            .collect()
    }

    pub fn check_rows(&self, n: usize) -> Result<(), Error> {
        if n > self.batch_end || n > self.limits.rows || n > self.limits.cells / self.fields.len() {
            return Err(Error::Budget);
        }

        Ok(())
    }

    pub fn push_text(&mut self, field: usize, value: Option<&str>) -> Result<(), Error> {
        let Some(encoding) = self.mapping.fields.get(field).and_then(|f| f.role.encoding()) else {
            return Err(Error::Field(field));
        };

        let Encoding::Text(map) = encoding else {
            return Err(Error::Field(field));
        };

        let code = value
            .map(|s| {
                map.get(s)
                    .copied()
                    .and_then(|code| i64::try_from(code).ok())
                    .ok_or(Error::Value { field, row: self.counts[field] })
            })
            .transpose()?;

        self.store(field, code)
    }

    pub fn push(&mut self, field: usize, value: Option<i64>) -> Result<(), Error> {
        let value = if let Some(encoding) = self.mapping.fields.get(field).and_then(|f| f.role.encoding()) {
            let Encoding::Integer(map) = encoding else {
                return Err(Error::Field(field));
            };

            value
                .map(|s| {
                    map.get(&s)
                        .copied()
                        .and_then(|code| i64::try_from(code).ok())
                        .ok_or(Error::Value { field, row: self.counts[field] })
                })
                .transpose()?
        } else {
            value
        };

        self.store(field, value)
    }

    fn store(&mut self, field: usize, value: Option<i64>) -> Result<(), Error> {
        let row = *self.counts.get(field).ok_or(Error::Field(field))?;
        let invalid = || Error::Value { field, row };

        self.check_rows(row + 1)?;

        if row == self.facts.len() {
            self.facts.push(Fact {
                key: Key { entity: 0, event: 0, sequence: 0 },
                revision: 0,
                available: Time::default(),
            });
        }

        if let Some(c) = &mut self.fields[field] {
            if let Some(bits) = &mut c.nulls {
                if row % 64 == 0 {
                    bits.push(0);
                }

                if value.is_none() {
                    bits[row / 64] |= 1 << (row % 64);
                }
            } else if value.is_none() {
                return Err(invalid());
            }

            let n = value
                .unwrap_or_default()
                .checked_mul(self.multipliers[field])
                .ok_or_else(invalid)?;

            match &mut c.values {
                Values::Category { codes, .. } => {
                    codes.push(n.try_into().map_err(|_| invalid())?).map_err(|_| invalid())?
                }
                Values::Integer(v) | Values::Decimal { coefficients: v, .. } => v.push(n),
                Values::Boolean(v) => match n {
                    0 | 1 => v.push(n == 1),
                    _ => return Err(invalid()),
                },
            }
        } else {
            let fact = &mut self.facts[row];
            let n = u64::try_from(value.ok_or_else(invalid)?).map_err(|_| invalid())?;

            match self.mapping.fields[field].role {
                Role::Entity => fact.key.entity = n,
                Role::Identity(ref crosswalk) => {
                    fact.key.entity = crosswalk
                        .registry
                        .stable(n.try_into().map_err(|_| invalid())?)
                        .ok_or_else(invalid)?;
                }
                Role::Sequence => fact.key.sequence = n,
                Role::Event => fact.key.event = n,
                Role::Revision => fact.revision = n,
                Role::Available => fact.available.tick = n,
                Role::Batch => fact.available.batch = n,
                Role::Category { .. } | Role::Value { .. } => return Err(invalid()),
            }
        }

        self.counts[field] += 1;

        Ok(())
    }

    pub(crate) fn finish(self, provenance: [u8; 32], stop: &dyn Cancellation) -> Result<Snapshot, Error> {
        self.rows()?;

        let namespace = self.mapping.fields.iter().find_map(|f| match &f.role {
            Role::Identity(crosswalk) => Some(crosswalk.registry.namespace()),
            _ => None,
        });

        Snapshot::prepare_in(
            self.mapping.source,
            namespace,
            provenance,
            self.facts,
            self.fields.into_iter().flatten().collect(),
            stop,
        )
        .map_err(Error::Data)
    }
}
