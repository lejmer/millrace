//! The authored example shared by inspection, conformance tests and the compile probe.

use std::error::Error;

use millrace::BinaryOp::{Add, Divide, Max, Multiply, Subtract};
use millrace::Operand::{Input as Read, Result as FromRoot};
use millrace::{
    Access, Assumption, AssumptionId, AssumptionRef, Binding, Category, ColumnId, Currency,
    Expression, Input, InputId, InstrumentId, Model, QuantityType, RootId, Scalar, Source, Unit,
    ValueType,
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

const INITIAL_A: RootId = RootId(1);
const GAIN_A: RootId = RootId(2);
const MARKED_WEALTH: RootId = RootId(3);
const TARGET_B: RootId = RootId(4);
const CURRENT_B: RootId = RootId(5);
pub const ADJUSTMENT: RootId = RootId(6);
const ZERO_MONEY: RootId = RootId(7);
const PURCHASE: RootId = RootId(8);
const COST: RootId = RootId(9);
const FRACTIONAL_LOTS: RootId = RootId(10);
const WHOLE_LOTS: RootId = RootId(11);
const ZERO_LOTS: RootId = RootId(12);
pub const LOTS: RootId = RootId(13);
pub const SHARES: RootId = RootId(14);
const INITIAL_B: RootId = RootId(15);
const GAIN_B: RootId = RootId(16);
const AFTER_A: RootId = RootId(17);
const AFTER_B: RootId = RootId(18);
pub const OUTPUTS: [RootId; 3] = [ADJUSTMENT, LOTS, SHARES];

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
        model.assumptions.insert(Assumption {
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
    model.define(
        GAIN_A,
        binary(Multiply, FromRoot(INITIAL_A), Read(RETURN_A)),
    )?;
    model.define(INITIAL_B, binary(Multiply, Read(WEALTH), Read(WEIGHT_B)))?;
    model.define(
        GAIN_B,
        binary(Multiply, FromRoot(INITIAL_B), Read(RETURN_B)),
    )?;
    model.define(AFTER_A, binary(Add, Read(WEALTH), FromRoot(GAIN_A)))?;
    model.define(AFTER_B, binary(Add, FromRoot(AFTER_A), FromRoot(GAIN_B)))?;
    model.define(MARKED_WEALTH, binary(Add, FromRoot(AFTER_B), Read(FLOWS)))?;
    model.define(
        TARGET_B,
        binary(Multiply, FromRoot(MARKED_WEALTH), Read(WEIGHT_B)),
    )?;
    model.define(
        CURRENT_B,
        binary(Add, FromRoot(INITIAL_B), FromRoot(GAIN_B)),
    )?;
    model.define(
        ADJUSTMENT,
        binary(Subtract, FromRoot(TARGET_B), FromRoot(CURRENT_B)),
    )?;

    model.define(ZERO_MONEY, Expression::Zero(money))?;
    model.define(
        PURCHASE,
        binary(Max, FromRoot(ZERO_MONEY), FromRoot(ADJUSTMENT)),
    )?;
    model.define(COST, binary(Multiply, Read(PRICE), Read(LOT_SIZE)))?;
    model.define(
        FRACTIONAL_LOTS,
        binary(Divide, FromRoot(PURCHASE), FromRoot(COST)),
    )?;
    model.define(WHOLE_LOTS, Expression::Floor(FromRoot(FRACTIONAL_LOTS)))?;
    model.define(ZERO_LOTS, Expression::Zero(lots))?;
    model.define(
        LOTS,
        Expression::If {
            guard: Read(OPEN),
            when_true: FromRoot(WHOLE_LOTS),
            when_false: FromRoot(ZERO_LOTS),
        },
    )?;
    model.define(SHARES, binary(Multiply, FromRoot(LOTS), Read(LOT_SIZE)))?;
    Ok(model)
}
