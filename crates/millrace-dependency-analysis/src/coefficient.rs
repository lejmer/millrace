//! Transitive port dependencies of a piecewise-constant coefficient.
//! Branches contribute their union. Called functions receive explicit
//! arguments, while definition reads can reach further boundary ports.
use millrace_expression_ir::routine::{Action, Operation, Routines};
use std::collections::BTreeSet;

pub fn ports(ir: &Routines, entry: usize) -> Option<Vec<usize>> {
    let mut seen = BTreeSet::new();
    let mut ports = BTreeSet::new();
    let mut pending = vec![entry];

    while let Some(i) = pending.pop() {
        if !seen.insert(i) {
            continue;
        }

        let mut blocks = vec![&ir.entries.get(i)?.body];

        while let Some(block) = blocks.pop() {
            for statement in block {
                match &statement.action {
                    Action::Set(_, Operation::Constant(j)) => pending.push(*j),
                    Action::Set(_, Operation::Port(j) | Operation::IntegerDraw { port: j, .. }) => {
                        ports.insert(*j);
                    }
                    Action::If { yes, no, .. } => {
                        blocks.push(yes);

                        blocks.push(no)
                    }
                    Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => {
                        blocks.push(body)
                    }
                    _ => {}
                }
            }
        }
    }

    Some(ports.into_iter().collect())
}
