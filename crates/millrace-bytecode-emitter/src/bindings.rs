use std::collections::{BTreeMap, BTreeSet};

use millrace_bytecode::{BytecodeColumnSlot, BytecodeConstants};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, InputAccess, ScalarValue};

use crate::BytecodeEmissionError;
use crate::schedule::{Domain, ScheduledValue};

#[derive(Default)]
pub(super) struct Bindings {
    pub inputs: Vec<ScheduledValue>,
    integers: BTreeMap<i64, usize>,
    rationals: BTreeMap<Rational, usize>,
    booleans: BTreeMap<bool, usize>,
}

fn intern<T: Ord>(pool: &mut BTreeMap<T, usize>, value: T) -> usize {
    let next = pool.len();

    *pool.entry(value).or_insert(next)
}

fn freeze<T: Copy>(pool: BTreeMap<T, usize>, zero: T) -> Box<[T]> {
    let mut values = vec![zero; pool.len()];

    for (value, index) in pool {
        values[index] = value;
    }

    values.into_boxed_slice()
}

impl Bindings {
    pub fn prepare(plan: &ExecutionPlan) -> Result<Self, BytecodeEmissionError> {
        let mut roots = BTreeSet::new();

        for output in plan.outputs() {
            if !roots.insert(output.root) {
                return Err(BytecodeEmissionError::DuplicateRoot(output.root));
            }
        }

        let mut columns = BTreeMap::new();
        let mut bindings = Self::default();

        bindings.inputs.reserve(plan.inputs().len());

        for input in plan.inputs() {
            let binding = input.binding;
            let invalid = BytecodeEmissionError::InvalidInput(input.id);

            if binding.access != InputAccess::Readable || binding.validate().is_err() {
                return Err(invalid);
            }

            let domain = Domain::of(binding.ty);

            let value = match binding.source {
                BindingSource::Column(id) => {
                    let next = columns.len();

                    let (index, ty) = *columns.entry(id).or_insert((next, binding.ty));

                    if ty != binding.ty {
                        return Err(invalid);
                    }

                    ScheduledValue::column(domain, BytecodeColumnSlot(index))
                }
                BindingSource::Fixed(value) => {
                    let index = match value {
                        ScalarValue::Integer(n) => bindings.integer_literal(domain, n),
                        ScalarValue::Ratio { numerator, denominator } => {
                            let ratio = Rational::new(numerator, denominator).map_err(|_| invalid)?;

                            intern(&mut bindings.rationals, ratio)
                        }
                        ScalarValue::Boolean(b) => intern(&mut bindings.booleans, b),
                    };

                    ScheduledValue::constant(domain, index)
                }
            };

            bindings.inputs.push(value);
        }

        Ok(bindings)
    }

    pub fn integer_literal(&mut self, domain: Domain, n: i64) -> usize {
        match domain {
            Domain::Integer => intern(&mut self.integers, n),
            Domain::Rational => intern(&mut self.rationals, n.into()),
            Domain::Boolean => unreachable!("checked numeric literal"),
        }
    }

    pub fn constants(self) -> BytecodeConstants {
        BytecodeConstants {
            integers: freeze(self.integers, 0),
            rationals: freeze(self.rationals, 0.into()),
            booleans: freeze(self.booleans, false),
        }
    }
}
