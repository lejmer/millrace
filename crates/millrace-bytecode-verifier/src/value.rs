use std::collections::{BTreeMap, BTreeSet};

use millrace_bytecode::{BytecodeConstants, BytecodeOperand, BytecodeProgram, BytecodeRegister, BytecodeShape};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, InputAccess, NumberDomain, ScalarValue, ValueType};

use crate::{BytecodeVerificationError, BytecodeViolation as Violation};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Domain {
    Integer,
    Rational,
    Boolean,
}

impl Domain {
    pub fn of(ty: ValueType) -> Self {
        match ty {
            ValueType::Boolean => Self::Boolean,
            ValueType::Quantity(q) => match q.domain {
                NumberDomain::Integer => Self::Integer,
                NumberDomain::Rational => Self::Rational,
            },
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Slot {
    pub domain: Domain,
    pub vector: bool,
    index: u32,
}

impl Slot {
    pub fn checked<T: Physical>(
        program: &BytecodeProgram<'_>,
        register: BytecodeRegister<T>,
    ) -> Result<Self, Violation> {
        let banks = program.registers();

        let bank = match T::DOMAIN {
            Domain::Integer => banks.integers,
            Domain::Rational => banks.rationals,
            Domain::Boolean => banks.booleans,
        };

        let vector = register.shape == BytecodeShape::Vector;

        let count = if vector {
            bank.vectors
        } else {
            bank.scalars
        };

        if register.index >= count {
            return Err(Violation::RegisterOutOfBounds);
        }

        Ok(Self { domain: T::DOMAIN, vector, index: register.index })
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Value {
    Integer(i64),
    Rational(Rational),
    Boolean(bool),
    Column(Domain, usize),
    Definition(Slot, usize),
}

impl Value {
    pub fn domain(self) -> Domain {
        match self {
            Self::Integer(_) => Domain::Integer,
            Self::Rational(_) => Domain::Rational,
            Self::Boolean(_) => Domain::Boolean,
            Self::Column(domain, _) => domain,
            Self::Definition(slot, _) => slot.domain,
        }
    }

    pub fn vector(self) -> bool {
        match self {
            Self::Column(..) => true,
            Self::Definition(slot, _) => slot.vector,
            _ => false,
        }
    }

    pub fn occupies(self, slot: Slot) -> bool {
        matches!(self, Self::Definition(other, _) if slot == other)
    }

    pub fn check<T: Physical>(
        self,
        program: &BytecodeProgram<'_>,
        writers: &BTreeMap<Slot, usize>,
        operand: BytecodeOperand<T>,
    ) -> Result<(), Violation> {
        if T::DOMAIN != self.domain() {
            return Err(Violation::WrongDomain);
        }

        let actual = match operand {
            BytecodeOperand::Register(register) => {
                let slot = Slot::checked(program, register)?;
                let writer = writers.get(&slot).ok_or(Violation::InvalidRead)?;

                Self::Definition(slot, *writer)
            }
            // Equality with the resolved binding proves the column exists
            // and belongs to this operand, even for aliased column IDs.
            BytecodeOperand::Column(column) => Self::Column(T::DOMAIN, column.0 as usize),
            BytecodeOperand::Constant(index) => {
                T::constant(program.constants(), index as usize).ok_or(Violation::ConstantOutOfBounds)?
            }
        };

        if actual == self {
            Ok(())
        } else if matches!(actual, Self::Definition(..)) || matches!(self, Self::Definition(..)) {
            Err(Violation::InvalidRead)
        } else {
            Err(Violation::WrongInput)
        }
    }
}

pub(super) trait Physical: Copy {
    const DOMAIN: Domain;

    fn constant(pool: &BytecodeConstants, index: usize) -> Option<Value>;
}

impl Physical for i64 {
    const DOMAIN: Domain = Domain::Integer;

    fn constant(pool: &BytecodeConstants, index: usize) -> Option<Value> {
        pool.integers.get(index).copied().map(Value::Integer)
    }
}

impl Physical for Rational {
    const DOMAIN: Domain = Domain::Rational;

    fn constant(pool: &BytecodeConstants, index: usize) -> Option<Value> {
        pool.rationals.get(index).copied().map(Value::Rational)
    }
}

impl Physical for bool {
    const DOMAIN: Domain = Domain::Boolean;

    fn constant(pool: &BytecodeConstants, index: usize) -> Option<Value> {
        pool.booleans.get(index).copied().map(Value::Boolean)
    }
}

pub(super) fn inputs(plan: &ExecutionPlan) -> Result<Vec<Value>, BytecodeVerificationError> {
    let mut roots = BTreeSet::new();

    for output in plan.outputs() {
        if !roots.insert(output.root) {
            return Err(BytecodeVerificationError::DuplicateRoot(output.root));
        }
    }

    let mut columns = BTreeMap::new();
    let mut values = Vec::with_capacity(plan.inputs().len());

    for input in plan.inputs() {
        let binding = input.binding;
        let invalid = BytecodeVerificationError::InvalidInput(input.id);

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

                Value::Column(domain, index)
            }
            BindingSource::Fixed(value) => match value {
                ScalarValue::Integer(n) if domain == Domain::Rational => Value::Rational(n.into()),
                ScalarValue::Integer(n) => Value::Integer(n),
                ScalarValue::Ratio { numerator, denominator } => {
                    Value::Rational(Rational::new(numerator, denominator).map_err(|_| invalid)?)
                }
                ScalarValue::Boolean(b) => Value::Boolean(b),
            },
        };

        values.push(value);
    }

    Ok(values)
}
