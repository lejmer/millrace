use millrace_bytecode::BytecodeInstruction::{
    AddInteger, AddRational, BeginIf, CopyBoolean, CopyInteger, CopyRational, DivideRational, Else,
    EndIf, FloorRational, GreaterInteger, GreaterRational, IntegerToRational, MaxInteger,
    MaxRational, MultiplyInteger, MultiplyRational, StoreBoolean, StoreInteger, StoreRational,
    SubtractInteger, SubtractRational,
};
use millrace_bytecode::{
    BytecodeBinary, BytecodeInstruction, BytecodeOperand, BytecodeRegister, BytecodeShape,
    BytecodeSource,
};
use millrace_expression_ir::BinaryOperator::{Add, Divide, Greater, Max, Multiply, Subtract};

use crate::BytecodeEmissionError;
use crate::schedule::Domain::{Boolean, Integer, Rational};
use crate::schedule::{Action, Location, ScheduledValue, ScheduledValueId};

impl ScheduledValue {
    fn register<T>(self) -> BytecodeRegister<T> {
        let Location::Register(index) = self.location else {
            unreachable!("scheduled destination has a physical slot")
        };
        match self.shape {
            BytecodeShape::Scalar => BytecodeRegister::scalar(index),
            BytecodeShape::Vector => BytecodeRegister::vector(index),
        }
    }

    fn operand<T>(self) -> BytecodeOperand<T> {
        match self.location {
            Location::Constant(index) => BytecodeOperand::Constant(index),
            Location::Column(slot) => BytecodeOperand::Column(slot),
            Location::Register(_) => self.register().into(),
            Location::Temporary => unreachable!("read before scheduled definition"),
        }
    }
}

fn binary<T, U>(
    dst: ScheduledValue,
    left: ScheduledValue,
    right: ScheduledValue,
) -> BytecodeBinary<T, U> {
    BytecodeBinary {
        destination: dst.register(),
        left: left.operand(),
        right: right.operand(),
    }
}

// Select physical signatures only. Unit compatibility is established
// by semantic checking before the plan exists.
pub(super) fn select_instruction(
    action: Action,
    values: &[ScheduledValue],
    source: BytecodeSource,
) -> Result<BytecodeInstruction, BytecodeEmissionError> {
    let get = |id: ScheduledValueId| values[id.0];
    let invalid = BytecodeEmissionError::InvalidSignature(source);
    let instruction = match action {
        Action::Binary(op, dst, left, right) => {
            let (d, a, b) = (get(dst), get(left), get(right));
            if a.domain != b.domain {
                return Err(invalid);
            }
            match (op, a.domain, d.domain) {
                (Add, Integer, Integer) => AddInteger(binary(d, a, b)),
                (Subtract, Integer, Integer) => SubtractInteger(binary(d, a, b)),
                (Multiply, Integer, Integer) => MultiplyInteger(binary(d, a, b)),
                (Max, Integer, Integer) => MaxInteger(binary(d, a, b)),
                (Greater, Integer, Boolean) => GreaterInteger(binary(d, a, b)),
                (Add, Rational, Rational) => AddRational(binary(d, a, b)),
                (Subtract, Rational, Rational) => SubtractRational(binary(d, a, b)),
                (Multiply, Rational, Rational) => MultiplyRational(binary(d, a, b)),
                (Divide, Rational, Rational) => DivideRational(binary(d, a, b)),
                (Max, Rational, Rational) => MaxRational(binary(d, a, b)),
                (Greater, Rational, Boolean) => GreaterRational(binary(d, a, b)),
                _ => return Err(invalid),
            }
        }
        Action::Promote(dst, input) => IntegerToRational {
            destination: get(dst).register(),
            value: get(input).operand(),
        },
        Action::Floor(dst, input) => {
            let (d, a) = (get(dst), get(input));
            match (d.domain, a.domain) {
                (Integer, Rational) => FloorRational {
                    destination: d.register(),
                    value: a.operand(),
                },
                (Integer, Integer) => CopyInteger {
                    destination: d.register(),
                    value: a.operand(),
                },
                _ => return Err(invalid),
            }
        }
        Action::Copy(dst, input) => {
            let (d, a) = (get(dst), get(input));
            if d.domain != a.domain {
                return Err(invalid);
            }
            match d.domain {
                Integer => CopyInteger {
                    destination: d.register(),
                    value: a.operand(),
                },
                Rational => CopyRational {
                    destination: d.register(),
                    value: a.operand(),
                },
                Boolean => CopyBoolean {
                    destination: d.register(),
                    value: a.operand(),
                },
            }
        }
        Action::BeginIf(guard) => {
            if get(guard).domain != Boolean {
                return Err(invalid);
            }
            BeginIf(get(guard).operand())
        }
        Action::Else => Else,
        Action::EndIf => EndIf,
        Action::Require(index, left, right) => {
            let a = get(left);
            let b = right.map(get);
            if b.is_some_and(|v| v.domain != a.domain) {
                return Err(invalid);
            }
            match a.domain {
                Integer => BytecodeInstruction::RequireInteger(
                    index,
                    a.operand(),
                    b.ok_or(invalid)?.operand(),
                ),
                Rational => BytecodeInstruction::RequireRational(
                    index,
                    a.operand(),
                    b.ok_or(invalid)?.operand(),
                ),
                Boolean => {
                    BytecodeInstruction::RequireBoolean(index, a.operand(), b.map(|x| x.operand()))
                }
            }
        }
        Action::Store(input) => {
            let a = get(input);
            let output = source.demand;
            match a.domain {
                Integer => StoreInteger {
                    output,
                    value: a.operand(),
                },
                Rational => StoreRational {
                    output,
                    value: a.operand(),
                },
                Boolean => StoreBoolean {
                    output,
                    value: a.operand(),
                },
            }
        }
    };
    Ok(instruction)
}
