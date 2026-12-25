//! Replace an entire producer population behind one unchanged sum port.
//! The individual contributors are private to the selected subsystem.
use super::{Change, Fault, Index, NetworkPlan, Run, Visits};
use millrace_symbols::network::Multiplicity;

fn prepare(
    p: &NetworkPlan,
    index: &Index,
    scope: u32,
    input: u64,
    old: &[u64],
    new: &[u64],
    edits: &mut Vec<Change>,
) -> Result<(), Fault> {
    let sink = p.role(input).ok_or(Fault::Missing)?;
    let role = p.roles[sink];
    let contract = p.definitions[role.definition as usize].input.ok_or(Fault::Missing)?;

    if !p.contains(scope, sink as u32)
        || contract.mode != Multiplicity::Sum
        || old.is_empty()
        || new.is_empty()
        || index.degrees(sink).0 as usize != old.len()
    {
        return Err(Fault::Incompatible);
    }

    let mut binding = None;

    edits.clear();

    for (links, entering) in [(old, false), (new, true)] {
        for &key in links {
            let i = p.link(key).ok_or(Fault::Missing)?;
            let link = p.links[i];
            let j = link.from as usize;
            let source = p.roles[j];

            // Distinct links, timing, port and permission compatibility
            // were checked at compilation. Reject shared or stateful
            // producers and changes to the information or driver binding.
            let b = p.bindings[j].ok_or(Fault::Missing)?;

            if link.to as usize != sink
                || !p.contains(scope, link.from)
                || source.inbox.is_some()
                || index.connected(i) == entering
                || index.degrees(j).1 != u32::from(!entering)
                || *binding.get_or_insert(b) != b
            {
                return Err(Fault::Incompatible);
            }

            if entering {
                edits.extend([Change::Enter(source.key), Change::Connect(key)]);
            } else {
                edits.extend([Change::Disconnect(key), Change::Retire(source.key)]);
            }
        }
    }

    Ok(())
}

impl Run<'_> {
    /// Retire the old producers and enter their replacements in one
    /// transaction. Arguments are stable input role and incoming link keys.
    pub fn replace_population(
        &mut self,
        expected: u64,
        subsystem: u32,
        input: u64,
        old: &[u64],
        new: &[u64],
    ) -> Result<Visits, Fault> {
        if self.sequence() != expected {
            return Err(Fault::Revision);
        }

        let p = self.plan.network.as_deref().ok_or(Fault::Missing)?;
        let n = self.data.network.as_mut().ok_or(Fault::Missing)?;

        prepare(p, &n.index, subsystem, input, old, new, &mut n.replacement)?;

        let edits = std::mem::take(&mut n.replacement);
        let result = self.edit(expected, &edits);

        self.data.network.as_mut().unwrap().replacement = edits;

        result
    }
}
