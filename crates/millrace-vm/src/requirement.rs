use millrace_bytecode::{BytecodeConstants, BytecodeInstruction as Op};
use millrace_expression_ir::Comparison;
use millrace_symbols::ScalarValue;

use crate::batch::Layout;
use crate::mask::Active;
use crate::register::{Bank, Element, Read, Registers};

type Failure = (usize, (ScalarValue, ScalarValue));

impl Registers {
    pub fn check(
        &self,
        instruction: Op,
        op: Comparison,
        layout: &Layout,
        pool: &BytecodeConstants,
        active: Active<'_>,
    ) -> Result<(), Failure> {
        match instruction {
            Op::RequireInteger(_, a, b) => {
                let bank = &self.integers;
                check(
                    bank,
                    bank.resolve(a, layout, &pool.integers),
                    bank.resolve(b, layout, &pool.integers),
                    op,
                    active,
                    ScalarValue::Integer,
                )
            }
            Op::RequireRational(_, a, b) => {
                let bank = &self.rationals;
                check(
                    bank,
                    bank.resolve(a, layout, &pool.rationals),
                    bank.resolve(b, layout, &pool.rationals),
                    op,
                    active,
                    |x| ScalarValue::Ratio {
                        numerator: x.numerator(),
                        denominator: x.denominator(),
                    },
                )
            }
            Op::RequireBoolean(_, a, b) => {
                let bank = &self.booleans;
                check(
                    bank,
                    bank.resolve(a, layout, &pool.booleans),
                    b.map_or(Read::Scalar(true), |v| {
                        bank.resolve(v, layout, &pool.booleans)
                    }),
                    op,
                    active,
                    ScalarValue::Boolean,
                )
            }
            _ => unreachable!("requirement opcode"),
        }
    }
}

fn check<T: Element + Ord>(
    bank: &Bank<T>,
    a: Read<T>,
    b: Read<T>,
    op: Comparison,
    active: Active<'_>,
    scalar: impl Fn(T) -> ScalarValue,
) -> Result<(), Failure> {
    active.try_each(|lane| {
        let left = bank.at(a, lane);
        let right = bank.at(b, lane);
        if op.holds(left, right) {
            Ok(())
        } else {
            Err((scalar(left), scalar(right)))
        }
    })
}
