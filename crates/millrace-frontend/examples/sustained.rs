//! Paired interventions on the two published source programs.
//! Use SUSTAINED_COSTS=1 for the instrumented scaling runs.
#[path = "sustained/costs.rs"]
mod costs;

use millrace::dynamics::{Commit, Progress, Run, Value};
use millrace_frontend::{Workspace, dynamics::Simulation};
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

const SECTORS: &str = include_str!("../../../examples/dynamics/sectors.mr");
const JOB: &str = include_str!("../../../examples/dynamics/sectors.json");
const SESSION: &str = include_str!("../../../examples/markets/session.mr");
const MARKET: &str = include_str!("../../../examples/markets/session.json");

struct Program {
    workspace: Workspace,
    module: &'static str,
    site: SourceSpan,
}

impl Program {
    fn new(module: &'static str, text: &str) -> Self {
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, format!("{module}.mr"), text).unwrap();
        let site = doc.span(0..6).unwrap();

        Self {
            workspace: Workspace::standard().update(doc).unwrap(),
            module,
            site,
        }
    }

    fn compile(&self, job: Json) -> Simulation {
        self.workspace
            .simulation(self.module, serde_json::from_value(job).unwrap(), self.site)
            .unwrap()
    }
}

// Sum flows only. Close prices and stocks are available in the CLI dataset.
fn totals(sim: &Simulation, end: u64) -> BTreeMap<&str, i64> {
    let grid = sim.series.as_ref().unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let opening: i64 = run.balances().iter().sum();
    let mut stream = grid.stream(&run, false).unwrap();
    let mut batch = Commit::new(grid.envelopes());
    let requests = &grid.specification().requests;
    let mut sums = vec![0_i64; requests.len()];

    loop {
        let step = run.step_into(end, &mut vm, &mut batch).unwrap();

        stream
            .observe(&run, step, &batch, &mut |s| {
                if !matches!(
                    requests[s.request].name.as_str(),
                    "price" | "inventory" | "arrears" | "savings" | "held"
                ) {
                    sums[s.request] += match s.value.unwrap() {
                        Value::Int(n) | Value::Shares { units: n, .. } | Value::Money { minor: n, .. } => n,
                        other => panic!("unexpected flow {other:?}"),
                    };
                }

                Ok::<_, ()>(())
            })
            .unwrap();

        if step == Progress::Complete {
            break;
        }
    }

    assert_eq!(opening, run.balances().iter().sum::<i64>());

    requests.iter().map(|r| r.name.as_str()).zip(sums).collect()
}

fn paired() {
    let program = Program::new("sectors", SECTORS);

    println!(
        "replicate,household,policy,shocks,output,employment,wages,orders,spending,borrowing,refusals,repayment,defaults,loss,tax,benefits,volume"
    );

    for replicate in 0..32 {
        let mut job: Json = serde_json::from_str(JOB).unwrap();

        job["scenario"]["realisation"]["replicate"] = json!(replicate);

        let mut shocks = None;

        for household in ["adaptive", "fixed"] {
            if household == "fixed" {
                job["economy"]["substitutions"] = json!({"family.consumer":"FixedBasket"});
            }

            for policy in ["base", "tight", "slow"] {
                let mut arm = job.clone();

                arm["economy"]["metrics"]["arm"] = json!(policy);

                let services = &mut arm["economy"]["services"];

                match policy {
                    "tight" => services["desks"]["line"]["ceiling"] = json!(100),
                    "slow" => services["books"]["equities"]["settlement_delay"] = json!(10800),
                    _ => {}
                }

                let sim = program.compile(arm);
                let flows = totals(&sim, 365 * 86400 - 1);

                assert_eq!(*shocks.get_or_insert(flows["shocks"]), flows["shocks"]);
                print!("{replicate},{household},{policy}");

                for name in [
                    "shocks",
                    "output",
                    "employment",
                    "wages",
                    "orders",
                    "spending",
                    "borrowing",
                    "refusals",
                    "repayment",
                    "defaults",
                    "loss",
                    "tax",
                    "benefits",
                    "volume",
                ] {
                    print!(",{}", flows[name]);
                }

                println!();
            }
        }
    }
}

fn main() {
    if std::env::var_os("COMPARISON_COSTS").is_some() {
        costs::comparisons();
    } else if std::env::var_os("SUSTAINED_COSTS").is_some() {
        costs::run();
    } else {
        paired();
    }
}
