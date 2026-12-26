//! Same-process release controls. Net live allocator bytes exclude the input.
use millrace_base::Directory;
use millrace_parser::{parse, reparse};
use millrace_source::{Encoding, SourceRevision, SourceSnapshot};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, collections::BTreeMap, hint::black_box, time::Instant};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn sample<T>(name: &str, mut work: impl FnMut() -> T) {
    let mut times = [0; 21];
    let mut drops = [0; 21];
    let mut data = (0, 0, 0);

    for i in 0..21 {
        let region = Region::new(GLOBAL);
        let t = Instant::now();
        let value = black_box(work());

        times[i] = t.elapsed().as_nanos();

        let stats = region.change();

        data = (
            stats.allocations,
            stats.bytes_allocated,
            stats.bytes_allocated.saturating_sub(stats.bytes_deallocated),
        );

        let t = Instant::now();

        drop(value);
        drops[i] = t.elapsed().as_nanos();
    }

    times.sort_unstable();
    drops.sort_unstable();

    println!(
        "{name} {} {} {} {} {} {} {}",
        times[0], times[10], times[19], drops[10], data.0, data.1, data.2
    );
}

fn doc(text: &str, r: u32) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file: 0, revision: r }, "probe", text).unwrap()
}

fn owners() {
    use millrace_frontend::Workspace;
    use std::fmt::Write;

    let source = include_str!("../../../docs/language/examples/owners.mr");

    let (definitions, _) = source.split_once("scenario Payroll").unwrap();

    let workspace = Workspace::standard();

    for n in [2, 32, 512] {
        let mut text = format!("{definitions}scenario Payroll {{");

        for i in 0..n {
            writeln!(text, "actor p{i}: Participant(opening = 10, regular = 3);").unwrap();
        }

        text.push('}');

        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "owners.mr", text).unwrap();

        let build = || {
            let w = workspace.update(doc.clone()).unwrap();
            let result = w.economy("owners", "Payroll", &|| false).unwrap().unwrap();

            assert_eq!(result.as_ref().as_ref().unwrap().owners.len(), n);

            w
        };

        sample(&format!("owners-cold-{n}"), build);

        let w = build();

        sample(&format!("owners-warm-{n}"), || {
            w.economy("owners", "Payroll", &|| false).unwrap().unwrap()
        });
    }
}

fn turns() {
    use millrace::dynamics::{Retention, Run};
    use millrace_frontend::{Workspace, dynamics::Job};

    let standard = Workspace::standard();

    for (name, model, manifest) in [
        (
            "control",
            include_str!("../../../examples/dynamics/circulation.mr"),
            include_str!("../../../examples/dynamics/circulation.json"),
        ),
        (
            "turns",
            include_str!("../../../docs/language/examples/turns.mr"),
            include_str!("../../../examples/dynamics/turns.json"),
        ),
    ] {
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "circulation.mr", model).unwrap();
        let site = doc.span(0..6).unwrap();

        let build = || {
            let workspace = standard.update(doc.clone()).unwrap();
            let mut j: Job = serde_json::from_str(manifest).unwrap();

            j.scenario.retention = Retention::Required { archive: vec![], trace: false };

            workspace.simulation("circulation", j, site).unwrap()
        };

        sample(&format!("{name}-compile"), build);

        let sim = build();
        let prepare = || (Run::new(&sim.plan).unwrap(), sim.prepare().unwrap());

        sample(&format!("{name}-prepare"), prepare);

        let (mut run, mut vm) = prepare();

        let mut days = 1;

        run.advance(86399, &mut vm).unwrap();

        for n in [1, 100, 1000] {
            sample(&format!("{name}-{n}-days"), || {
                let allocations = Region::new(GLOBAL);

                days += n;

                run.advance(days * 86400 - 1, &mut vm).unwrap();

                let stats = allocations.change();

                assert_eq!((stats.allocations, stats.reallocations), (0, 0));
                assert_eq!(run.pending(), 1);
                assert_eq!(run.balances().iter().sum::<i64>(), 1000);
            });
        }
    }
}

fn main() {
    println!("case min_ns median_ns p95_ns drop_ns alloc bytes live");

    match std::env::args().nth(1).as_deref() {
        Some("owners") => return owners(),
        Some("turns") => return turns(),
        _ => {}
    }

    for n in [100u32, 10000] {
        let mut files = Directory::default();
        let mut full = BTreeMap::new();

        for i in 0..n {
            files.insert(i, i);
            full.insert(i, i);
        }

        let vec: Vec<_> = (0..n).collect();

        sample("page", || {
            let mut updated = files.clone();

            updated.insert(n / 2, 4);

            updated
        });

        sample("full", || {
            let mut updated = full.clone();

            updated.insert(n / 2, 4);

            updated
        });

        sample("dense", || {
            let mut updated = vec.clone();

            updated[n as usize / 2] = 4;

            updated
        });

        let mut s = String::from("module m;\nconst x: int = 1;\n");

        for i in 0..n {
            use std::fmt::Write;

            writeln!(s, "const y{i}: int = x + 1;").unwrap()
        }

        let source = doc(&s, 1);
        let p = parse(source.clone(), &|| false).unwrap();
        let updated = doc(&s.replacen(" = 1;", " = 2;", 1), 2);
        let e = reparse(updated.clone(), Some(&p), &|| false).unwrap();
        let count: usize = p.tree.blocks().iter().map(|(_, b)| b.entries()).sum();

        println!(
            "{n} {} bytes, {count} entries, {} scanned, {} reused, {} rescanned",
            s.len(),
            p.stats.scanned,
            e.stats.reused,
            e.stats.scanned
        );

        sample("cold", || parse(updated.clone(), &|| false).unwrap());
        sample("edit", || reparse(updated.clone(), Some(&p), &|| false).unwrap());
        sample("lookup", || p.tree.token_at(black_box(s.len() / 2)));

        sample("first", || {
            let x = doc(&s, 2);

            black_box(x.position(s.len(), Encoding::Utf16));

            x
        });

        sample("cached", || source.position(s.len(), Encoding::Utf16));

        let bad = doc(&s.replace("+ 1;", "+ ;"), 3);

        sample("broken", || parse(bad.clone(), &|| false).unwrap());
    }

    let mut w = millrace_frontend::Workspace::default()
        .update(doc(include_str!("../../../docs/language/examples/rebalancing.mr"), 2))
        .unwrap();

    w = w
        .update(
            SourceSnapshot::new(
                SourceRevision { file: 1, revision: 0 },
                "finance",
                include_str!("../../../docs/language/examples/finance.mr"),
            )
            .unwrap(),
        )
        .unwrap();

    let index = w.index(&|| false).unwrap();

    sample("bind-fund", || {
        millrace_frontend::bind_model(&index, "research.rebalancing", "RebalancingFund").unwrap()
    });

    sample("cached-fund", || {
        w.model("research.rebalancing", "RebalancingFund", &|| false).unwrap().unwrap()
    });

    let vm = millrace::BytecodeBackend { instruction_limit: 1_000_000 };

    for name in [
        "FirstBuyLot",
        "SufficientConditions",
        "LotSizeEffect",
        "LargerLotsReduceDemand",
    ] {
        let b = w.study("research.rebalancing", name, &|| false).unwrap().unwrap().unwrap();

        sample(name, || {
            millrace::study::run(b.model(), &b.study, &vm, Default::default()).unwrap()
        });
    }

    let src = "module m; func sum(pos n:int)->int {let mut s=0; for i in 0..n {s+=i;}return s;}
        model M {in n:int;def total=sum(n);out x:int=total;out y:int=total+1;}";

    let w = millrace_frontend::Workspace::default().update(doc(src, 1)).unwrap();
    let m = w.model("m", "M", &|| false).unwrap().unwrap();
    let m = m.as_ref().as_ref().unwrap();
    let site = m.port_sites[&m.ports["n"].0];
    let x = m.outputs["x"].0;
    let y = m.outputs["y"].0;
    let program = millrace::ModelProgram::compile(m, &[x, y], site).unwrap();
    let activation = program.prepare(&vm).unwrap();
    let mut worker = activation.worker();

    for n in [0, 10, 1000] {
        let inputs = BTreeMap::from([(m.ports["n"].0, millrace::Cell::Int(n))]);
        let result = worker.evaluate(&inputs).unwrap();

        assert_eq!(result[&x], millrace::Cell::Int(n * (n - 1) / 2));
        assert_eq!(result[&y], millrace::Cell::Int(n * (n - 1) / 2 + 1));
        sample(&format!("shared-{n}"), || worker.evaluate(&inputs).unwrap());
    }

    for n in [50, 100, 200] {
        let mut src = String::from("module chain;const x00000:int=0;");

        for i in 1..n {
            use std::fmt::Write;
            write!(src, "const x{i:05}:int=x{:05}+1;", i - 1).unwrap();
        }

        let ws = millrace_frontend::Workspace::default().update(doc(&src, 1)).unwrap();
        let p = ws.procedures("chain", &|| false).unwrap().unwrap();
        let plan = &p.as_ref().as_ref().unwrap().plan;
        let mut vm = millrace_vm::procedure::Machine::prepare(plan, Default::default()).unwrap();

        sample(&format!("chain-{n}"), || {
            for (_, id) in &plan.roots {
                black_box(vm.evaluate(*id, &[]).unwrap());
            }
        });

        let entries: Vec<_> = plan.roots.iter().map(|(_, i)| *i).collect();

        sample(&format!("batch-{n}"), || {
            vm.check_constants(entries.iter().copied(), |_, _| {}).unwrap()
        });

        assert_eq!(
            vm.activate(&entries, &[]).unwrap().last().unwrap().to_string(),
            (n - 1).to_string()
        );
    }

    semantic_layouts();

    let deep = doc(&format!("module m; const x: int = {}0{};", "(".repeat(55), ")".repeat(55)), 0);

    sample("deep", || parse(deep.clone(), &|| false).unwrap());
}

fn semantic_layouts() {
    use std::fmt::Write;

    for n in [2, 16, 128] {
        let mut src = String::from("module labels;using std.finance;unit SEK:Currency(2);");
        let labels: Vec<_> = (0..n).map(|i| format!("A{i}")).collect();

        for key in &labels {
            write!(src, "unit {key}:Instrument;").unwrap();
        }

        write!(src, "axis Basket={{{}}};", labels.join(",")).unwrap();
        src.push_str("func value(pos p:vector<Price<SEK,Basket>,Basket>,pos h:vector<Shares<Basket>,Basket>)->Money<SEK> = p' @ h;");
        src.push_str("func identity<T>(pos v:T)->T=v;");

        for i in 0..n {
            write!(src, "const x{i}:int=identity::<int>({i});").unwrap();
        }

        let w = millrace_frontend::Workspace::standard()
            .update(SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "labels", src.as_str()).unwrap())
            .unwrap();

        let index = w.index(&|| false).unwrap();

        assert!(!index.diagnostics.has_errors());

        let keys: Vec<_> = index.modules["labels"]
            .visible
            .values()
            .filter(|s| &*s.module == "labels" && (s.name.starts_with('x') || &*s.name == "value"))
            .cloned()
            .collect();

        let bind = || millrace_binder::routine::bind_routines(&index, &keys).unwrap();
        let ir = bind();

        assert_eq!(ir.entries.len(), n + 2);
        sample(&format!("labels-{n}"), bind);
    }
}
