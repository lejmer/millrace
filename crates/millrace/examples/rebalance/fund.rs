//! The authored example shared by inspection, conformance tests and the compile probe.

use std::error::Error;

use millrace::BinaryOp::{Add, Divide, Max, Multiply, Subtract};
use millrace::Operand::{Expression as Ref, Input as Read};
use millrace::{
    Access, Assumption, AssumptionId, AssumptionRef, Binding, Category, ColumnId, Currency,
    Expression, ExpressionId, Input, InputId, InstrumentId, Model, QuantityType, RootId, Scalar,
    Source, Unit, ValueType,
};

pub const WEALTH: InputId = InputId(1);
pub const WEIGHT_A: InputId = InputId(2);
pub const WEIGHT_B: InputId = InputId(3);
pub const RETURN_A: InputId = InputId(4);
pub const PRICE: InputId = InputId(5);
pub const LOT_SIZE: InputId = InputId(6);
pub const OPEN: InputId = InputId(7);
const RETURN_B: InputId = InputId(8);
const FLOWS: InputId = InputId(9);
pub const B: InstrumentId = InstrumentId(2);

const INITIAL_A: ExpressionId = ExpressionId(1);
const GAIN_A: ExpressionId = ExpressionId(2);
const MARKED_WEALTH: ExpressionId = ExpressionId(3);
const TARGET_B: ExpressionId = ExpressionId(4);
const CURRENT_B: ExpressionId = ExpressionId(5);
pub const ADJUSTMENT: ExpressionId = ExpressionId(6);
const ZERO_MONEY: ExpressionId = ExpressionId(7);
const PURCHASE: ExpressionId = ExpressionId(8);
pub const COST: ExpressionId = ExpressionId(9);
const FRACTIONAL_LOTS: ExpressionId = ExpressionId(10);
const WHOLE_LOTS: ExpressionId = ExpressionId(11);
const ZERO_LOTS: ExpressionId = ExpressionId(12);
pub const LOTS: ExpressionId = ExpressionId(13);
pub const SHARES: ExpressionId = ExpressionId(14);
const INITIAL_B: ExpressionId = ExpressionId(15);
const GAIN_B: ExpressionId = ExpressionId(16);
const AFTER_A: ExpressionId = ExpressionId(17);
const AFTER_B: ExpressionId = ExpressionId(18);
pub const OUTPUTS: [RootId; 3] = [RootId(101), RootId(102), RootId(103)];

pub fn model() -> Result<Model, Box<dyn Error>> {
    let mut model = Model::new();
    let money = QuantityType::rational(Unit::Money(Currency::SEK));
    let ratio = QuantityType::rational(Unit::Scalar);
    let price = QuantityType::rational(Unit::Price(Currency::SEK, B));
    let grid = QuantityType::integer(Unit::SharesPerLot(B));
    let lots = QuantityType::integer(Unit::Lots(B));

    // The logical columns use exact amounts in ore, unit fractions for weights,
    // a signed ratio for A's return, whole shares per lot and a Boolean guard.
    let fixed_zero = Source::Fixed(Scalar::Integer(0));
    let column = |input: InputId| Source::Column(ColumnId(input.0));
    for (input, name, category, statement, rationale, ty, source) in [
        (
            WEALTH,
            "fund.initial",
            Category::InitialCondition,
            "Start at target weights",
            "Set both initial positions",
            money.into(),
            column(WEALTH),
        ),
        (
            WEIGHT_A,
            "fund.weights.A",
            Category::Behaviour,
            "Maintain A weight",
            "Determine exposure to A",
            ratio.into(),
            column(WEIGHT_A),
        ),
        (
            WEIGHT_B,
            "fund.weights.B",
            Category::Behaviour,
            "Maintain B weight",
            "Set the target after revaluation",
            ratio.into(),
            column(WEIGHT_B),
        ),
        (
            RETURN_A,
            "shock.A",
            Category::Scenario,
            "Simple return on A",
            "Vary the cross-asset shock",
            ratio.into(),
            column(RETURN_A),
        ),
        (
            PRICE,
            "venue.B.price",
            Category::Observation,
            "Positive B mark per share",
            "Value the lot at decision time",
            price.into(),
            column(PRICE),
        ),
        (
            LOT_SIZE,
            "venue.B.lot_size",
            Category::InstitutionalRule,
            "Positive whole shares per lot",
            "Quantise submitted demand",
            grid.into(),
            column(LOT_SIZE),
        ),
        (
            OPEN,
            "access.open",
            Category::InstitutionalRule,
            "Venue permits submission",
            "Gate orders independently of desired trades",
            ValueType::Boolean,
            column(OPEN),
        ),
        (
            RETURN_B,
            "shock.B",
            Category::Scenario,
            "B earns zero",
            "Isolate the move in A",
            ratio.into(),
            fixed_zero,
        ),
        (
            FLOWS,
            "fund.flows",
            Category::Scenario,
            "No cash interest, fees or external flows",
            "Isolate revaluation",
            money.into(),
            fixed_zero,
        ),
    ] {
        let id = AssumptionId(input.0);
        model.assume(Assumption {
            reference: AssumptionRef { id, revision: 1 },
            name: name.into(),
            category,
            statement: statement.into(),
            rationale: rationale.into(),
            scope: "fund rebalance decision".into(),
            origin: file!().into(),
            binding: Binding {
                ty,
                source,
                access: Access::Readable,
            },
        })?;
        model.declare(input, Input::Assumption(id))?;
    }

    let binary = Expression::binary;
    model.define(INITIAL_A, binary(Multiply, Read(WEALTH), Read(WEIGHT_A)))?;
    model.define(GAIN_A, binary(Multiply, Ref(INITIAL_A), Read(RETURN_A)))?;
    model.define(INITIAL_B, binary(Multiply, Read(WEALTH), Read(WEIGHT_B)))?;
    model.define(GAIN_B, binary(Multiply, Ref(INITIAL_B), Read(RETURN_B)))?;
    model.define(AFTER_A, binary(Add, Read(WEALTH), Ref(GAIN_A)))?;
    model.define(AFTER_B, binary(Add, Ref(AFTER_A), Ref(GAIN_B)))?;
    model.define(MARKED_WEALTH, binary(Add, Ref(AFTER_B), Read(FLOWS)))?;
    model.define(
        TARGET_B,
        binary(Multiply, Ref(MARKED_WEALTH), Read(WEIGHT_B)),
    )?;
    model.define(CURRENT_B, binary(Add, Ref(INITIAL_B), Ref(GAIN_B)))?;
    model.define(ADJUSTMENT, binary(Subtract, Ref(TARGET_B), Ref(CURRENT_B)))?;

    model.define(ZERO_MONEY, Expression::Zero(money))?;
    model.define(PURCHASE, binary(Max, Ref(ZERO_MONEY), Ref(ADJUSTMENT)))?;
    model.define(COST, binary(Multiply, Read(PRICE), Read(LOT_SIZE)))?;
    model.define(FRACTIONAL_LOTS, binary(Divide, Ref(PURCHASE), Ref(COST)))?;
    model.define(WHOLE_LOTS, Expression::Floor(Ref(FRACTIONAL_LOTS)))?;
    model.define(ZERO_LOTS, Expression::Zero(lots))?;
    model.define(
        LOTS,
        Expression::If {
            guard: Read(OPEN),
            when_true: Ref(WHOLE_LOTS),
            when_false: Ref(ZERO_LOTS),
        },
    )?;
    model.define(SHARES, binary(Multiply, Ref(LOTS), Read(LOT_SIZE)))?;
    for (root, expression) in OUTPUTS.into_iter().zip([ADJUSTMENT, LOTS, SHARES]) {
        model.output(root, expression)?;
    }
    Ok(model)
}
