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

/// Check links and initial envelopes by nominal identity, before assigning
/// route slots. A resource path conveys identity only.
pub fn topology(
    economy: &millrace_model_ir::economy::EconomyIr,
    endpoints: &std::collections::BTreeMap<String, std::sync::Arc<millrace_model_ir::economy::EndpointIr>>,
) -> Result<(), millrace_diagnostics::Issue> {
    use millrace_diagnostics::{Issue, IssueKind as E};

    let endpoint = |path: &str, outgoing, site| {
        let e = endpoints.get(path).ok_or_else(|| Issue::source(site, E::Unknown, path))?;

        if e.outgoing != outgoing {
            return Err(Issue::new(site, E::Inaccessible).with_related(e.site));
        }

        Ok(e)
    };

    let mut connected = std::collections::BTreeSet::new();

    let family = |path: &str| {
        path.split_once('.')
            .and_then(|(owner, _)| economy.counts.get_key_value(owner).map(|p| p.0))
    };

    let mut observation_sources = std::collections::BTreeSet::new();

    for edge in economy.links.values() {
        let src = endpoint(&edge.source, true, edge.site)?;

        let a = family(&edge.source);
        let b = family(&edge.destination);

        if a.is_some() && b.is_some() && a != b {
            return Err(Issue::new(edge.site, E::InvalidCall).with_related(src.site));
        }

        let first = connected.insert(&edge.source);

        if src.command && (!first || a.is_none() && b.is_some()) {
            return Err(Issue::new(edge.site, E::Duplicate).with_related(src.site));
        }

        let dst = endpoint(&edge.destination, false, edge.site)?;

        if dst.observation
            && (src.command || a.is_some() && b.is_none() || !observation_sources.insert(&edge.destination))
        {
            return Err(Issue::new(edge.site, E::Duplicate).with_related(dst.site));
        }

        if src.event != dst.event || src.fields != dst.fields {
            return Err(Issue::new(edge.site, E::TypeMismatch).with_related(dst.site));
        }
    }

    for (name, e) in endpoints {
        if let Some(site) = e.first_send
            && !connected.contains(name)
        {
            return Err(Issue::source(site, E::Missing, name).with_related(e.site));
        }
    }

    for (name, start) in &economy.starts {
        let dst = endpoint(name, false, start.site)?;
        let error = || Issue::new(start.site, E::TypeMismatch).with_related(dst.site);

        if dst.event != start.event || dst.fields.len() != start.fields.len() {
            return Err(error());
        }

        for (field, ty) in &dst.fields {
            match start.fields.get(field) {
                Some(Argument::Handle(path)) => {
                    let (owner, res) = path.split_once('.').ok_or_else(error)?;

                    let account = economy
                        .owners
                        .get(owner)
                        .and_then(|o| o.resources.get(res))
                        .map(|r| &r.account)
                        .or_else(|| economy.deferred.get(owner)?.resources.get(res))
                        .ok_or_else(error)?;

                    if family(path).is_some() && family(path) != family(name) {
                        return Err(error());
                    }

                    if account != ty {
                        return Err(error());
                    }
                }
                Some(Argument::Fixed(v))
                    if v.kind(&[]) == Some(boundary_kind(ty, &economy.units).map_err(|_| error())?) => {}
                _ => return Err(error()),
            }
        }
    }

    Ok(())
}

/// Resolve only unambiguous uses under the role owner's own authority.
pub fn service_read(
    s: &millrace_model_ir::dynamics::ScenarioIr,
    account: u32,
    operation: &Argument<Value>,
    kind: Kind,
    owner: u32,
) -> Result<millrace_expression_ir::dynamics::ReadIr, Fault> {
    use millrace_expression_ir::dynamics::ReadIr;

    let a = s.accounts.get(account as usize).ok_or(Fault::Missing)?;

    if a.owner != owner {
        return Err(Fault::Access);
    }

    let m = &s.market;
    let services = &m.institutions;

    let unique = |slots: &mut dyn Iterator<Item = usize>| {
        let id = slots.next().ok_or(Fault::Missing)?;

        if slots.next().is_some() {
            return Err(Fault::Duplicate);
        }

        u32::try_from(id).map_err(|_| Fault::Exhausted)
    };

    match (operation, kind) {
        (Argument::Inventory(_), Kind::Shares(asset)) => {
            let mut ids = m.positions.iter().enumerate().filter_map(|(i, p)| {
                (p.account == account && m.instruments.get(p.instrument as usize)?.asset == asset).then_some(i)
            });

            Ok(ReadIr::Inventory(unique(&mut ids)?))
        }
        (Argument::Principal(_), Kind::Money(unit)) if a.unit == unit => {
            let mut ids = services.desks.iter().enumerate().filter_map(|(i, d)| {
                (d.lender == account || services.mandates.get(d.borrower as usize)?.account == account).then_some(i)
            });

            Ok(ReadIr::Principal(unique(&mut ids)?))
        }
        _ => Err(Fault::Type),
    }
}

/// Check the external interface before resolving the alternative with
/// the original arguments, links and grants. Private state may differ.
pub fn substitute(
    original: &millrace_model_ir::dynamics::ActivationIr,
    other: &millrace_model_ir::dynamics::ActivationIr,
) -> Result<(), Fault> {
    use millrace_model_ir::dynamics::Role;
    use std::collections::BTreeMap;

    fn inputs(a: &millrace_model_ir::dynamics::ActivationIr) -> BTreeMap<&str, (bool, &Type)> {
        a.boundaries
            .iter()
            .filter(|p| matches!(p.role, Role::Input | Role::Parameter))
            .map(|p| (p.name.as_str(), (matches!(p.role, Role::Parameter), &p.ty)))
            .collect()
    }

    if inputs(original) != inputs(other)
        || original.endpoints.len() != other.endpoints.len()
        || original.outputs.len() != other.outputs.len()
    {
        return Err(Fault::Incompatible);
    }

    for (name, &entry) in &original.outputs {
        let &replacement = other.outputs.get(name).ok_or(Fault::Incompatible)?;
        let published = original.computation.routines.entries.get(entry).ok_or(Fault::Missing)?;
        let candidate = other.computation.routines.entries.get(replacement).ok_or(Fault::Missing)?;

        if published.result != candidate.result {
            return Err(Fault::Incompatible);
        }
    }

    for (name, a) in &original.endpoints {
        let b = other.endpoints.get(name).ok_or(Fault::Incompatible)?;

        if a.event != b.event
            || a.fields != b.fields
            || a.outgoing != b.outgoing
            || a.command != b.command
            || a.observation != b.observation
        {
            return Err(Fault::Incompatible);
        }
    }

    Ok(())
}
