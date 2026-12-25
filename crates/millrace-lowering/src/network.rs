use millrace_execution_ir::network::{NetworkPlan, ResponsePlan, Step};
use millrace_expression_ir::network::Response;
use millrace_model_ir::network::NetworkIr;

// The checker requires parents before children. Reverse accumulation
// followed by prefix assignment works even for deeply nested economies.
pub(super) fn lower_network(n: NetworkIr, interface: [u8; 32]) -> Box<NetworkPlan> {
    let count = n.subsystems.len();
    let mut sizes = vec![1u32; count];

    for (i, s) in n.subsystems.iter().enumerate().skip(1).rev() {
        sizes[s.parent.unwrap() as usize] += sizes[i];
    }

    let mut cursors = vec![1; count];
    let mut intervals = Vec::with_capacity(count);

    intervals.push(0..count as u32);

    for (i, s) in n.subsystems.iter().enumerate().skip(1) {
        let parent = s.parent.unwrap() as usize;
        let start = cursors[parent];

        cursors[parent] += sizes[i];
        cursors[i] = start + 1;
        intervals.push(start..cursors[parent]);
    }

    fn index(keys: impl Iterator<Item = u64>) -> Box<[(u64, u32)]> {
        let mut keys: Vec<_> = keys.enumerate().map(|(i, k)| (k, i as u32)).collect();

        keys.sort_unstable();

        keys.into()
    }

    Box::new(NetworkPlan {
        interface,
        intervals: intervals.into(),
        role_keys: index(n.roles.iter().map(|r| r.key)),
        link_keys: index(n.links.iter().map(|l| l.key)),
        subsystems: n.subsystems.into(),
        roles: n.roles.into(),
        bindings: n.bindings.into(),
        definitions: n.definitions.into(),
        links: n.links.into(),
        responses: n.responses.into_iter().map(lower_response).collect(),
    })
}

fn lower_response(policy: Response) -> ResponsePlan {
    match policy {
        Response::Pass => ResponsePlan::Pass,
        Response::Production { units_per_input: n } | Response::Lots { units_per_lot: n } => ResponsePlan::Multiply(n),
        Response::Constant(value) => ResponsePlan::Constant(value),
        Response::Threshold { minimum, below, otherwise } => ResponsePlan::Threshold { minimum, below, otherwise },
        Response::Lottery { probability, success, failure } => ResponsePlan::Lottery { probability, success, failure },
        Response::Population(mut bands) => {
            // Equal thresholds enter together. Accumulate in wide storage
            // so ordering never changes a representable endpoint.
            bands.sort_unstable_by_key(|b| (b.minimum, b.key));

            let mut total = 0i128;

            ResponsePlan::Population(
                bands
                    .into_iter()
                    .map(|b| {
                        total += i128::from(b.units);

                        Step { minimum: b.minimum, member: b.key, total }
                    })
                    .collect(),
            )
        }
    }
}
