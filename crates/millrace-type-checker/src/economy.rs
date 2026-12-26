//! Cross-frontend checks on named resources and role inputs. No authority
//! follows from a matching currency or from possession of an account number.
use crate::dynamics::boundary_kind;
use millrace_diagnostics::dynamics::Fault;
use millrace_model_ir::economy::{Argument, ResourceIr};
use millrace_symbols::{
    Type,
    dynamics::{Account, Kind, Value},
    market::Grant,
};

pub fn account(
    request: &ResourceIr<Value>,
    units: &[String],
    owner: u32,
    grant: Grant,
    start: u64,
    scope: u64,
) -> Result<Account, Fault> {
    let Kind::Account(unit) = boundary_kind(&request.account, units)? else {
        return Err(Fault::Type);
    };

    let Value::Money { unit: currency, minor: opening } = request.opening else {
        return Err(Fault::Type);
    };

    if currency != unit {
        return Err(Fault::Type);
    }

    if opening < 0 {
        return Err(Fault::Balance);
    }

    if grant.owner != owner || grant.scope != scope || grant.unit != unit || !grant.live(start) {
        return Err(Fault::Provider);
    }

    Ok(Account { owner, unit, opening, delegates: vec![] })
}

pub fn argument(
    arg: &Argument<Value>,
    expected: &Type,
    units: &[String],
    parameter: bool,
    resource: Option<(u32, &Account)>,
    owner: u32,
) -> Result<millrace_expression_ir::dynamics::ReadIr, Fault> {
    use millrace_expression_ir::dynamics::ReadIr;

    let kind = boundary_kind(expected, units)?;

    if let Argument::Fixed(v) = *arg {
        // Raw account slots are never an issuance request.
        return if v.kind(&[]) == Some(kind) {
            Ok(ReadIr::Literal(v))
        } else {
            Err(Fault::Type)
        };
    }

    let (slot, account) = resource.ok_or(Fault::Missing)?;

    if owner != account.owner {
        return Err(Fault::Access);
    }

    match arg {
        Argument::Handle(_) if kind == Kind::Account(account.unit) => Ok(ReadIr::Literal(Value::Account(slot))),
        Argument::Posted(_) if !parameter && kind == Kind::Money(account.unit) => Ok(ReadIr::Balance(slot)),
        Argument::Available(_) if !parameter && kind == Kind::Money(account.unit) => Ok(ReadIr::Available(slot)),
        _ => Err(Fault::Type),
    }
}
