use millrace_assumption_resolver::ResolvedInput;
use millrace_core::{AccountId, ColumnId, InboxId, InlineIndex, InstanceId};
use millrace_dependency_analysis::ExpressionDependencyGraph;
use millrace_diagnostics::{CompileError, ObservationError};
use millrace_model_ir::ModelIr;
use millrace_symbols::{
    BindingSource, Currency, EventType, InboxPolicy, ObservationSource, QuantityType, Unit,
};

pub struct ResolvedCheck {
    pub reader: InstanceId,
    pub inbox: InboxId,
    pub sender: InstanceId,
    pub currency: Currency,
    pub reads: Vec<ResolvedRead>,
}

pub struct ResolvedRead {
    pub input_index: usize,
    pub column: ColumnId,
    pub source: ObservationSource,
}

pub(super) fn resolve_check(
    graph: &ExpressionDependencyGraph<'_>,
    bindings: &[ResolvedInput],
) -> Result<Option<ResolvedCheck>, CompileError> {
    let model = graph.model_ir();
    let Some((root, check)) = graph
        .roots()
        .iter()
        .find_map(|&(id, _)| model.checks.get(&id).map(|c| (id, c)))
    else {
        return Ok(None);
    };
    let fail = |reason| CompileError::Observation { root, reason };
    if graph.roots().len() != 1 {
        return Err(fail(ObservationError::MixedRoots));
    }
    let invalid = fail(ObservationError::InvalidTrigger(check.inbox));
    let inbox = model.schedule.inboxes.get(&check.inbox).ok_or(invalid)?;
    let EventType::Money(currency) = inbox.payload else {
        return Err(invalid);
    };
    if inbox.policy != InboxPolicy::Single || inbox.sources.len() != 1 {
        return Err(invalid);
    }
    if inbox.recipient != check.reader {
        return Err(fail(ObservationError::WrongReader(check.reader)));
    }
    for &id in check.inputs.keys() {
        if !graph
            .input_index(id)
            .is_some_and(|i| matches!(bindings[i].binding.source, BindingSource::Column(_)))
        {
            return Err(fail(ObservationError::InvalidDestination(id)));
        }
    }

    let mut seen = InlineIndex::default();
    let mut reads = Vec::with_capacity(check.inputs.len());
    for (input_index, resolved) in bindings.iter().enumerate() {
        let BindingSource::Column(column) = resolved.binding.source else {
            continue;
        };
        let input = resolved.id;
        let &source = check
            .inputs
            .get(&input)
            .ok_or_else(|| fail(ObservationError::MissingOrigin(input)))?;
        if seen.get(column).is_some() {
            return Err(fail(ObservationError::AliasedColumn(column)));
        }
        seen.insert(column, ());
        let money = match source {
            ObservationSource::PreBalance(account) => Some(
                balance_currency(model, check.reader, account)
                    .ok_or_else(|| fail(ObservationError::InvalidBalance { input, account }))?,
            ),
            ObservationSource::DeliveredMoney => Some(currency),
            ObservationSource::External | ObservationSource::Intervention => None,
        };
        if let Some(unit) = money {
            let expected = QuantityType::integer(Unit::Money(unit)).into();
            let actual = resolved.binding.ty;
            if actual != expected {
                return Err(fail(ObservationError::WrongUnit {
                    input,
                    expected,
                    actual,
                }));
            }
        }
        reads.push(ResolvedRead {
            input_index,
            column,
            source,
        });
    }
    Ok(Some(ResolvedCheck {
        reader: check.reader,
        inbox: check.inbox,
        sender: *inbox.sources.first().expect("single source"),
        currency,
        reads,
    }))
}

/// Shared authority check for numerical inputs and conditional requests.
pub(super) fn balance_currency(
    model: &ModelIr,
    reader: InstanceId,
    account: AccountId,
) -> Option<Currency> {
    let ledger = model.ledger.as_ref()?;
    let a = ledger.accounts.get(&account)?;
    let owner = model.schedule.inboxes.get(&ledger.requests)?.recipient;
    (ledger.accounts.len() <= u32::MAX as usize && (reader == owner || a.reader == Some(reader)))
        .then_some(ledger.currency)
}
