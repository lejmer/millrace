//! Evaluate parameter-dependent initial state without instantiating the
//! mechanism, its program or its port map once per actor.
use super::*;
use millrace_model_ir::economy::FamiliesIr;

pub(super) struct Mount<'a> {
    pub role: &'a str,
    pub owner: &'a str,
    pub binding: &'a Binding,
    pub kernels: std::ops::Range<u32>,
    pub state_base: u32,
    pub units: &'a [String],
}

pub(super) fn install(
    columns: &mut Map<String, Vec<Value>>,
    f: &mut FamiliesIr,
    m: Mount<'_>,
    a: &ActivationIr,
    plan: &ProcedurePlan,
    init: Initialized,
) -> Result<(), Issue> {
    let mut varying = Map::new();
    let mut defaults = vec![];
    let mut states = vec![];

    for p in &a.boundaries {
        match p.role {
            Role::Parameter | Role::Input => {
                let path = format!("{}.{}.{}", m.owner, m.role, p.name);

                if let Some(col) = columns.remove(&path) {
                    varying.insert(p.first, col);
                } else if matches!(p.role, Role::Parameter) && !m.binding.parameters.contains_key(&p.name) {
                    defaults.push(p)
                }
            }
            Role::State => states.push(p),
            _ => {}
        }
    }

    let Some(first) = varying.values().next() else {
        return Ok(());
    };

    let count = first.len();

    let mut vm =
        Machine::prepare(plan, Limits::default()).ok_or_else(|| Issue::new(a.boundaries[0].site, E::ResourceLimit))?;

    let mut values = init.values;
    let mut scratch = vec![];
    let mut computed = Map::new();

    for p in defaults.iter().chain(&states) {
        let kind = boundary_kind(&p.ty, m.units).map_err(|_| Issue::new(p.site, E::TypeMismatch))?;

        computed.insert(p.first, (kind, Vec::with_capacity(count)));
    }

    for lane in 0..count {
        for (&slot, col) in &varying {
            values[slot] = Some(internal(col[lane]))
        }

        for p in &defaults {
            vm.activate_into(&[a.defaults[&p.name]], &values, &mut scratch)
                .map_err(|e| procedure::failure(e, p.site))?;

            values[p.first] = scratch.pop();
        }

        for (i, entries) in &a.initial {
            let p = &a.boundaries[*i];

            if matches!(p.role, Role::State) {
                vm.activate_into(entries, &values, &mut scratch)
                    .map_err(|e| procedure::failure(e, p.site))?;

                values[p.first] = scratch.pop();
            }
        }

        for p in defaults.iter().chain(&states) {
            let (kind, col) = computed.get_mut(&p.first).unwrap();

            let value = values[p.first].as_ref().ok_or_else(|| Issue::new(p.site, E::Missing))?;

            col.push(external(value, *kind).map_err(|_| Issue::new(p.site, E::TypeMismatch))?);
        }
    }

    for (i, p) in states.iter().enumerate() {
        let (_, col) = computed.remove(&p.first).unwrap();

        if col.iter().any(|v| *v != col[0]) {
            f.states.insert(m.state_base + i as u32, col);
        }
    }

    for (slot, (_, col)) in computed {
        if col.iter().any(|v| *v != col[0]) {
            varying.insert(slot, col);
        }
    }

    for (slot, col) in varying {
        if !m.kernels.is_empty() {
            let index = f.columns.len();

            f.columns.push(col);

            for k in m.kernels.clone() {
                if !f
                    .clocks
                    .iter()
                    .any(|c| matches!(c.source,millrace_symbols::clocks::Source::Hazard{kernel,..} if kernel==k))
                {
                    f.parameters.insert((k, slot), index);
                }
            }
        }
    }

    Ok(())
}
