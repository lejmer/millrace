//! Information contracts refer to source declarations without reading them.
use super::{Action, Builder, Checked, E, K, Node, Token, args, expr, issue, marker};
use millrace_expression_ir::routine::{FlowCheck, FlowSource};

impl<'a> Builder<'_, 'a> {
    pub(super) fn information(&mut self, condition: Node<'a>, guard: Option<usize>, proof: bool) -> Checked<bool> {
        let negated = condition.kind() == K::Unary && marker(condition, Token::Not);

        let call = if negated {
            expr(condition)?
        } else {
            condition
        };

        if call.kind() != K::Postfix {
            return Ok(false);
        }

        let mut parts = call.parts();

        let Some(head) = parts.next() else {
            return Ok(false);
        };

        let key = head.text();

        let only = match key {
            "depends_on" => false,
            "depends_only_on" => true,
            _ => return Ok(false),
        };

        if self.scope.contains_key(key) || self.member(key).is_some() || self.symbol(head, key).is_ok() {
            return Ok(false);
        }

        let list = parts
            .next()
            .filter(|n| n.kind() == K::Arguments && parts.next().is_none())
            .ok_or_else(|| issue(call, E::InvalidCall))?;

        let mut inputs = args(list).map(|arg| {
            if arg.name().is_some() {
                return Err(issue(arg, E::InvalidCall));
            }

            expr(arg)
        });

        let value = self.value(inputs.next().ok_or_else(|| issue(call, E::InvalidCall))??, None)?;
        let mut sources = Vec::new();

        for input in inputs {
            let n = input?;
            let key = n.significant().map(|t| t.text()).collect::<String>();

            let source = if let Some(local) = self.scope.get(key.as_str()).filter(|v| v.slot < self.f.parameters.len())
            {
                FlowSource::Parameter(local.slot)
            } else if let Some((id, _)) = self.member(&key) {
                FlowSource::Definition(*id)
            } else {
                return Err(issue(n, E::Inaccessible));
            };

            sources.push(source);
        }

        if sources.is_empty() || (!only && sources.len() != 1) {
            return Err(issue(call, E::InvalidCall));
        }

        self.push(
            condition,
            Action::Information(Box::new(FlowCheck {
                guard,
                value,
                sources: sources.into(),
                only,
                negated,
                proof,
            })),
        );

        Ok(true)
    }
}
