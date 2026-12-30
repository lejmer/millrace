//! Lift references to open definitions into explicit, named routine inputs.
use millrace_expression_ir::routine::*;
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use std::collections::BTreeMap;

// Names bind arguments, identities determine sharing. Two independent
// instances with a port called x cannot silently become one open input.
#[derive(Default)]
pub struct OpenInputs {
    parameters: BTreeMap<usize, millrace_symbols::Inputs>,
    origins: BTreeMap<usize, Vec<usize>>,
}

impl OpenInputs {
    pub fn register(&mut self, entry: usize, f: &mut Routine) -> Result<(), SourceSpan> {
        let origins = lift(f, self)?;

        if !f.parameters.is_empty() {
            self.parameters.insert(entry, f.parameters.clone());

            self.origins
                .insert(entry, origins.unwrap_or_else(|| vec![entry; f.parameters.len()]));
        }

        Ok(())
    }
}

pub fn lift(f: &mut Routine, open: &OpenInputs) -> Result<Option<Vec<usize>>, SourceSpan> {
    if open.parameters.is_empty() || f.callable {
        return Ok(None);
    }

    let mut names = BTreeMap::new();

    visit(&mut f.body, &mut |s| {
        if let Action::Set(_, Operation::Constant(id)) = s.action
            && let Some(inputs) = open.parameters.get(&id)
        {
            for ((name, t, _), &origin) in inputs.iter().zip(&open.origins[&id]) {
                if names
                    .insert(name.clone(), (t.clone(), origin))
                    .is_some_and(|(_, prior)| prior != origin)
                {
                    return Err(s.site);
                }
            }
        }

        Ok(())
    })?;

    if names.is_empty() {
        return Ok(None);
    }

    f.callable = true;

    let origins = names.values().map(|(_, origin)| *origin).collect();

    f.parameters = names.into_iter().map(|(name, (t, _))| (name, t, false)).collect();
    f.slots.splice(..0, f.parameters.iter().map(|(_, ty, _)| ty.clone()));

    let n = f.parameters.len();

    visit(&mut f.body, &mut |s| {
        shift(&mut s.action, n);

        Ok(())
    })?;

    rewrite(&mut f.body, &mut f.slots, &f.parameters, open);

    Ok(Some(origins))
}

pub fn visit(
    body: &mut [Statement],
    fun: &mut impl FnMut(&mut Statement) -> Result<(), SourceSpan>,
) -> Result<(), SourceSpan> {
    for s in body {
        fun(s)?;

        match &mut s.action {
            Action::If { yes, no, .. } => {
                visit(yes, fun)?;
                visit(no, fun)?;
            }
            Action::Block { body, .. } | Action::For { body, .. } | Action::While { body, .. } => visit(body, fun)?,
            _ => {}
        }
    }

    Ok(())
}

fn rewrite(body: &mut Vec<Statement>, slots: &mut Vec<Type>, inputs: &millrace_symbols::Inputs, open: &OpenInputs) {
    for mut statement in std::mem::take(body) {
        let site = statement.site;

        match &mut statement.action {
            Action::Set(dst, Operation::Constant(id)) if open.parameters.contains_key(id) => {
                let callee = slots.len();
                let params = &open.parameters[id];

                let arguments = params
                    .iter()
                    .map(|(key, _, _)| inputs.binary_search_by(|p| p.0.cmp(key)).unwrap())
                    .collect();

                slots.push(Type::Callable(params.clone(), slots[*dst].clone().into()));

                body.push(Statement {
                    site,
                    action: Action::Set(callee, Operation::Literal(Data::Callable(*id))),
                });

                statement.action = Action::Set(*dst, Operation::Call { callee, arguments });
            }
            Action::If { yes, no, .. } => {
                rewrite(yes, slots, inputs, open);
                rewrite(no, slots, inputs, open);
            }
            Action::While { body, prefix: count, .. } => {
                let mut tail = body.split_off(*count);

                rewrite(body, slots, inputs, open);
                *count = body.len();
                rewrite(&mut tail, slots, inputs, open);
                body.append(&mut tail);
            }
            Action::Block { body, .. } | Action::For { body, .. } => rewrite(body, slots, inputs, open),
            _ => {}
        }

        body.push(statement);
    }
}

fn shift(action: &mut Action, n: usize) {
    match action {
        Action::Set(i, op) => {
            *i += n;

            match op {
                Operation::Call { callee, arguments } => {
                    *callee += n;

                    for x in arguments {
                        *x += n;
                    }
                }
                Operation::Interpret { model, .. } => *model += n,
                Operation::Bind { model, values } => {
                    *model += n;

                    for (_, x) in values {
                        *x += n;
                    }
                }
                Operation::Record(items)
                | Operation::Array(_, _, items)
                | Operation::Apply(_, items, _)
                | Operation::Sequence(items) => {
                    for x in items {
                        *x += n;
                    }
                }
                Operation::Field(i, _)
                | Operation::Copy(i)
                | Operation::PerSecond(i)
                | Operation::Wrap(i)
                | Operation::Present(i)
                | Operation::Payload(i) => *i += n,
                Operation::IntegerDraw { low, high, .. } => {
                    *low += n;
                    *high += n;
                }
                Operation::Constant(_) | Operation::Literal(_) | Operation::Origin | Operation::Port(_) => {}
            }
        }
        Action::Yield(i, _)
        | Action::Return(i)
        | Action::Assert(i, _)
        | Action::Block { result: i, .. }
        | Action::If { test: i, .. }
        | Action::While { test: i, .. } => *i += n,
        Action::For { item, source, end, .. } => {
            *item += n;
            *source += n;

            if let Some(i) = end {
                *i += n;
            }
        }
        Action::Information(check) => {
            check.value += n;

            if let Some(i) = &mut check.guard {
                *i += n;
            }

            for source in &mut check.sources {
                if let FlowSource::Parameter(i) = source {
                    *i += n;
                }
            }
        }
    }
}
