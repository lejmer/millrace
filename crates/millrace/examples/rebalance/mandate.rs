//! A model-level mandate, independent of the mechanism producing an order.
use super::fund;
use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    BinaryOperator, Comparison, ConstraintIr, ConstraintRole, ConstraintUseIr, ExpressionId,
    ExpressionIr, ModelBuilder, OperandIr, PredicateIr, QuantityType, Unit,
};
use std::error::Error;

pub const WEIGHTS: AssumptionId = AssumptionId(101);
pub const WEALTH: AssumptionId = AssumptionId(102);
pub const RETURN: AssumptionId = AssumptionId(103);

pub fn attach(model: &mut ModelBuilder, allow_leverage: bool) -> Result<(), Box<dyn Error>> {
    use OperandIr::{Expression, Input};
    let one = ExpressionId(20);
    let zero = ExpressionId(21);
    let minus_one = ExpressionId(22);
    let sum = ExpressionId(23);
    model.define_expression(one, ExpressionIr::One)?;
    model.define_expression(
        zero,
        ExpressionIr::Zero(QuantityType::rational(Unit::Scalar)),
    )?;
    model.define_expression(
        minus_one,
        ExpressionIr::binary(BinaryOperator::Subtract, Expression(zero), Expression(one)),
    )?;
    if !allow_leverage {
        model.define_expression(
            sum,
            ExpressionIr::binary(
                BinaryOperator::Add,
                Input(fund::WEIGHT_A),
                Input(fund::WEIGHT_B),
            ),
        )?;
    }
    for (id, name, statement, left, op, right) in [
        (
            WEIGHTS,
            "fund.unleveraged",
            "Weights A and B sum to at most 100%",
            Expression(sum),
            Comparison::AtMost,
            Expression(one),
        ),
        (
            WEALTH,
            "fund.initial_positive",
            "Initial wealth must be positive",
            Input(fund::WEALTH),
            Comparison::Greater,
            Expression(fund::ZERO_MONEY),
        ),
        (
            RETURN,
            "shock.A.admissible",
            "Simple return on A must exceed -100%",
            Input(fund::RETURN_A),
            Comparison::Greater,
            Expression(minus_one),
        ),
    ] {
        if id == WEIGHTS && allow_leverage {
            continue;
        }
        let reference = AssumptionRef { id, revision: 1 };
        model.declare_assumption(AssumptionIr {
            reference,
            name: name.into(),
            category: AssumptionCategory::Scenario,
            statement: statement.into(),
            scope: "fund rebalance decision".into(),
            origin: file!().into(),
            rationale: "Define admissible starting portfolios and shocks".into(),
            content: AssumptionContentIr::Constraint(ConstraintIr {
                guard: None,
                predicate: PredicateIr::Compare { left, op, right },
            }),
        })?;
        for root in fund::OUTPUTS {
            model.attach_constraint(ConstraintUseIr {
                root,
                reference,
                role: ConstraintRole::Required,
            })?;
        }
    }
    Ok(())
}
