//! Evaluate operands once against the same frozen view as ordinary effects.
use millrace_diagnostics::dynamics::Fault;
use millrace_expression_ir::{dynamics::ReadIr, market::MarketOpIr as Op};
use millrace_symbols::dynamics::{Kind, Value};

pub(crate) fn resolve(op: Op, read: impl Fn(ReadIr) -> Result<Value, Fault>) -> Result<Op<i64>, Fault> {
    let number = |x| match read(x)? {
        Value::Shares { units, .. } => Ok(units),
        Value::Money { minor, .. } | Value::Price { minor, .. } => Ok(minor),
        _ => Err(Fault::Type),
    };

    Ok(match op {
        Op::Supply { position, change, quantity } => Op::Supply { position, change, quantity: number(quantity)? },
        Op::Move { from, to, quantity } => Op::Move { from, to, quantity: number(quantity)? },
        Op::Mark { instrument, price } => Op::Mark { instrument, price: number(price)? },
        Op::Service { claim, operation, amount } => Op::Service {
            claim,
            operation,
            amount: amount.map(number).transpose()?,
        },
        Op::Convert { quote, from, to, amount } => Op::Convert { quote, from, to, amount: number(amount)? },
        Op::Place { ticket, quantity, limit, rank } => Op::Place {
            ticket,
            quantity: number(quantity)?,
            limit: number(limit)?,
            rank,
        },
        Op::Amend { ticket, quantity, limit, rank } => Op::Amend {
            ticket,
            quantity: number(quantity)?,
            limit: number(limit)?,
            rank,
        },
        Op::Withdraw { ticket } => Op::Withdraw { ticket },
        Op::Invoke { endpoint, rank } => Op::Invoke { endpoint, rank },
        Op::Clear { venue } => Op::Clear { venue },
        Op::Solve { problem } => Op::Solve { problem },
    })
}

pub(crate) fn solution(kind: Kind, n: i64) -> Result<Value, Fault> {
    Ok(match kind {
        Kind::Int => Value::Int(n),
        Kind::Money(unit) => Value::Money { unit, minor: n },
        Kind::Shares(asset) => Value::Shares { asset, units: n },
        Kind::Price { unit, asset } => Value::Price { unit, asset, minor: n },
        _ => return Err(Fault::Type),
    })
}
