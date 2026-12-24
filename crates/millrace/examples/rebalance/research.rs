//! Research catalogue and query for the one-decision submission hypothesis.
use super::{fund, mandate};
use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    BindingSource, Comparison, ConstraintIr, ConstraintRole, ConstraintUseIr, InputAccess,
    InputBinding, InputId, InputIr, ModelBuilder, OperandIr, PredicateIr, QuantityType, Rational,
    ScalarValue, SearchBudget, ThresholdDomain, Unit,
};
use std::error::Error;

pub const BUDGET: SearchBudget = SearchBudget {
    subsets: 4096,
    regions: 512,
};

pub fn domain(parameters: &[i64]) -> ThresholdDomain<'_> {
    ThresholdDomain {
        variable: fund::RETURN_A,
        guard: fund::OPEN,
        lower: 0.into(),
        upper: Rational::new(1, 100).unwrap(),
        parameters,
        max_denominator: 1_000_000,
    }
}

pub fn build() -> Result<ModelBuilder, Box<dyn Error>> {
    use OperandIr::Input;
    let mut m = fund::build_model()?;
    mandate::attach(&mut m, false)?;
    let lower = InputId(201);
    let single = InputId(202);
    let upper = InputId(203);
    let scalar = QuantityType::rational(Unit::Scalar);
    for (id, ty, value) in [
        (
            lower,
            scalar,
            ScalarValue::Ratio {
                numerator: 1,
                denominator: 480,
            },
        ),
        (
            single,
            QuantityType::integer(Unit::SharesPerLot(fund::B)),
            ScalarValue::Integer(1),
        ),
        (
            upper,
            scalar,
            ScalarValue::Ratio {
                numerator: 1,
                denominator: 240,
            },
        ),
    ] {
        m.declare_input(
            id,
            InputIr::Direct(InputBinding {
                ty: ty.into(),
                access: InputAccess::Readable,
                source: BindingSource::Fixed(value),
            }),
        )?;
    }
    let bound = |id| PredicateIr::Compare {
        left: Input(fund::RETURN_A),
        op: Comparison::AtLeast,
        right: Input(id),
    };
    for (id, name, statement, predicate) in [
        (
            201,
            "access.open",
            "Venue accepts orders",
            PredicateIr::Holds(Input(fund::OPEN)),
        ),
        (
            202,
            "shock.lower_bound",
            "Return on A is at least 1/480",
            bound(lower),
        ),
        (
            203,
            "venue.B.one_share",
            "A lot contains one share",
            PredicateIr::Compare {
                left: Input(fund::LOT_SIZE),
                op: Comparison::Equal,
                right: Input(single),
            },
        ),
        (
            204,
            "shock.stronger_bound",
            "Return on A is at least 1/240",
            bound(upper),
        ),
    ] {
        let reference = AssumptionRef {
            id: AssumptionId(id),
            revision: 1,
        };
        m.declare_assumption(AssumptionIr {
            reference,
            name: name.into(),
            statement: statement.into(),
            origin: file!().into(),
            rationale: "Test sufficiency for submission".into(),
            category: AssumptionCategory::Scenario,
            scope: "fund decision".into(),
            content: AssumptionContentIr::Constraint(ConstraintIr {
                guard: None,
                predicate,
            }),
        })?;
        m.attach_constraint(ConstraintUseIr {
            root: fund::OUTPUTS[1],
            role: ConstraintRole::Candidate,
            reference,
        })?;
    }
    Ok(m)
}
