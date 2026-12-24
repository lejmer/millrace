//! The authored example shared by inspection, conformance tests and the compile probe.

use std::error::Error;

use millrace::BinaryOperator::{Add, Divide, Max, Multiply, Subtract};
use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    BindingSource, ColumnId, Currency, ExpressionId, ExpressionIr, InputAccess, InputBinding,
    InputId, InputIr, InstrumentId, ModelBuilder, OperandIr, QuantityType, RootId, ScalarValue,
    Unit, ValueType,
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
pub const ZERO_MONEY: ExpressionId = ExpressionId(7);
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

pub fn build_model() -> Result<ModelBuilder, Box<dyn Error>> {
    build_with_lot(BindingSource::Column(ColumnId(LOT_SIZE.0)), 1)
}

pub fn build_with_lot(lot: BindingSource, revision: u32) -> Result<ModelBuilder, Box<dyn Error>> {
    build_with_sources(lot, revision, None)
}

pub fn build_with_sources(
    lot: BindingSource,
    revision: u32,
    weights: Option<(u32, [ScalarValue; 2])>,
) -> Result<ModelBuilder, Box<dyn Error>> {
    let mut model = ModelBuilder::new();
    let money = QuantityType::rational(Unit::Money(Currency::SEK));
    let ratio = QuantityType::rational(Unit::Scalar);
    let price = QuantityType::rational(Unit::Price(Currency::SEK, B));
    let grid = QuantityType::integer(Unit::SharesPerLot(B));
    let lots = QuantityType::integer(Unit::Lots(B));

    // The logical columns use exact amounts in ore, unit fractions for weights,
    // a signed ratio for A's return, whole shares per lot and a Boolean guard.
    let fixed_zero = BindingSource::Fixed(ScalarValue::Integer(0));
    let column = |input: InputId| match (input, weights) {
        (WEIGHT_A, Some((_, [a, _]))) => BindingSource::Fixed(a),
        (WEIGHT_B, Some((_, [_, b]))) => BindingSource::Fixed(b),
        _ => BindingSource::Column(ColumnId(input.0)),
    };
    for (input, name, category, statement, rationale, ty, source) in [
        (
            WEALTH,
            "fund.initial",
            AssumptionCategory::InitialCondition,
            "Start at target weights",
            "Set both initial positions",
            money.into(),
            column(WEALTH),
        ),
        (
            WEIGHT_A,
            "fund.weights.A",
            AssumptionCategory::Behaviour,
            "Maintain A weight",
            "Determine exposure to A",
            ratio.into(),
            column(WEIGHT_A),
        ),
        (
            WEIGHT_B,
            "fund.weights.B",
            AssumptionCategory::Behaviour,
            "Maintain B weight",
            "Set the target after revaluation",
            ratio.into(),
            column(WEIGHT_B),
        ),
        (
            RETURN_A,
            "shock.A",
            AssumptionCategory::Scenario,
            "Simple return on A",
            "Vary the cross-asset shock",
            ratio.into(),
            column(RETURN_A),
        ),
        (
            PRICE,
            "venue.B.price",
            AssumptionCategory::Observation,
            "Positive B mark per share",
            "Value the lot at decision time",
            price.into(),
            column(PRICE),
        ),
        (
            LOT_SIZE,
            "venue.B.lot_size",
            AssumptionCategory::InstitutionalRule,
            "Positive whole shares per lot",
            "Quantise submitted demand",
            grid.into(),
            lot,
        ),
        (
            OPEN,
            "access.open",
            AssumptionCategory::InstitutionalRule,
            "Venue permits submission",
            "Gate orders independently of desired trades",
            ValueType::Boolean,
            column(OPEN),
        ),
        (
            RETURN_B,
            "shock.B",
            AssumptionCategory::Scenario,
            "B earns zero",
            "Isolate the move in A",
            ratio.into(),
            fixed_zero,
        ),
        (
            FLOWS,
            "fund.flows",
            AssumptionCategory::Scenario,
            "No cash interest, fees or external flows",
            "Isolate revaluation",
            money.into(),
            fixed_zero,
        ),
    ] {
        let id = AssumptionId(input.0);
        let revision = match (input, source) {
            (LOT_SIZE, _) => revision,
            (WEIGHT_A | WEIGHT_B, BindingSource::Fixed(_)) => weights.expect("fixed weights").0,
            _ => 1,
        };
        let reference = AssumptionRef { id, revision };
        model.declare_assumption(AssumptionIr {
            reference,
            name: name.into(),
            category,
            statement: statement.into(),
            rationale: rationale.into(),
            scope: "fund rebalance decision".into(),
            origin: file!().into(),
            content: AssumptionContentIr::Binding(InputBinding {
                ty,
                source,
                access: InputAccess::Readable,
            }),
        })?;
        model.declare_input(input, InputIr::Assumption(reference))?;
    }

    let binary = ExpressionIr::binary;
    model.define_expression(
        INITIAL_A,
        binary(
            Multiply,
            OperandIr::Input(WEALTH),
            OperandIr::Input(WEIGHT_A),
        ),
    )?;
    model.define_expression(
        GAIN_A,
        binary(
            Multiply,
            OperandIr::Expression(INITIAL_A),
            OperandIr::Input(RETURN_A),
        ),
    )?;
    model.define_expression(
        INITIAL_B,
        binary(
            Multiply,
            OperandIr::Input(WEALTH),
            OperandIr::Input(WEIGHT_B),
        ),
    )?;
    model.define_expression(
        GAIN_B,
        binary(
            Multiply,
            OperandIr::Expression(INITIAL_B),
            OperandIr::Input(RETURN_B),
        ),
    )?;
    model.define_expression(
        AFTER_A,
        binary(Add, OperandIr::Input(WEALTH), OperandIr::Expression(GAIN_A)),
    )?;
    model.define_expression(
        AFTER_B,
        binary(
            Add,
            OperandIr::Expression(AFTER_A),
            OperandIr::Expression(GAIN_B),
        ),
    )?;
    model.define_expression(
        MARKED_WEALTH,
        binary(Add, OperandIr::Expression(AFTER_B), OperandIr::Input(FLOWS)),
    )?;
    model.define_expression(
        TARGET_B,
        binary(
            Multiply,
            OperandIr::Expression(MARKED_WEALTH),
            OperandIr::Input(WEIGHT_B),
        ),
    )?;
    model.define_expression(
        CURRENT_B,
        binary(
            Add,
            OperandIr::Expression(INITIAL_B),
            OperandIr::Expression(GAIN_B),
        ),
    )?;
    model.define_expression(
        ADJUSTMENT,
        binary(
            Subtract,
            OperandIr::Expression(TARGET_B),
            OperandIr::Expression(CURRENT_B),
        ),
    )?;

    model.define_expression(ZERO_MONEY, ExpressionIr::Zero(money))?;
    model.define_expression(
        PURCHASE,
        binary(
            Max,
            OperandIr::Expression(ZERO_MONEY),
            OperandIr::Expression(ADJUSTMENT),
        ),
    )?;
    model.define_expression(
        COST,
        binary(
            Multiply,
            OperandIr::Input(PRICE),
            OperandIr::Input(LOT_SIZE),
        ),
    )?;
    model.define_expression(
        FRACTIONAL_LOTS,
        binary(
            Divide,
            OperandIr::Expression(PURCHASE),
            OperandIr::Expression(COST),
        ),
    )?;
    model.define_expression(
        WHOLE_LOTS,
        ExpressionIr::Floor(OperandIr::Expression(FRACTIONAL_LOTS)),
    )?;
    model.define_expression(ZERO_LOTS, ExpressionIr::Zero(lots))?;
    model.define_expression(
        LOTS,
        ExpressionIr::If {
            guard: OperandIr::Input(OPEN),
            when_true: OperandIr::Expression(WHOLE_LOTS),
            when_false: OperandIr::Expression(ZERO_LOTS),
        },
    )?;
    model.define_expression(
        SHARES,
        binary(
            Multiply,
            OperandIr::Expression(LOTS),
            OperandIr::Input(LOT_SIZE),
        ),
    )?;
    for (root, expression) in OUTPUTS.into_iter().zip([ADJUSTMENT, LOTS, SHARES]) {
        model.declare_output(root, expression)?;
    }
    Ok(model)
}
