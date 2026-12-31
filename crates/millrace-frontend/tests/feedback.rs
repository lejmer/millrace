use millrace::{
    BytecodeBackend, Cell, InputId, ModelProgram, Rational as Q, ScalarValue,
    optimization::{Observation, Validation, propose_affine, revalidate},
};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::collections::BTreeMap;

const FUND: &str = include_str!("../../../docs/language/examples/rebalancing.mr");
const MODULE: &str = "research.rebalancing";

fn doc(text: &str, revision: u64) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file: 1, revision }, "fund.mr", text).unwrap()
}

fn workspace(text: &str) -> Workspace {
    Workspace::standard().update(doc(text, 1)).unwrap()
}

#[test]
fn revalidate_plan_observation_after_changing_wealth() {
    let w = workspace(FUND);
    let study = w.study(MODULE, "LotSizeEffect", &|| false).unwrap().unwrap().unwrap();
    let m = study.model();
    let id = |name: &str| m.ports[name].0;
    let variable = id("return_a");
    let root = m.outputs["adjustment_b"].0;
    let program = ModelProgram::compile(m, &[root], study.study.site).unwrap();
    let prepared = program.prepare(&BytecodeBackend { instruction_limit: 1000 }).unwrap();
    let mut worker = prepared.worker();

    let point = |shock: i64| {
        BTreeMap::from([
            (id("wealth"), Cell::Ratio(10_000_000.into())),
            (id("weight_a"), Cell::Ratio(Q::new(2, 5).unwrap())),
            (id("weight_b"), Cell::Ratio(Q::new(3, 10).unwrap())),
            (id("net_flow"), Cell::Ratio(0.into())),
            (id("return_b"), Cell::Ratio(0.into())),
            (variable, Cell::Ratio(shock.into())),
        ])
    };

    let mut run = |x| {
        let bindings = point(x);

        let Cell::Ratio(y) = worker.evaluate(&bindings).unwrap()[&root] else {
            panic!()
        };

        (
            bindings
                .into_iter()
                .map(|(k, v)| (k, v.into()))
                .collect::<BTreeMap<InputId, ScalarValue>>(),
            y,
        )
    };

    let (a, x) = run(0);

    let (b, y) = run(1);

    let proposal = propose_affine(
        program.scalar_plan().unwrap(),
        root,
        variable,
        [
            Observation { bindings: &a, value: x },
            Observation { bindings: &b, value: y },
        ],
    )
    .unwrap();

    assert_eq!(proposal.coefficient, Q::from(1_200_000));

    let mut context = a.clone();

    context.remove(&variable);
    assert!(matches!(revalidate(&m.ir, &proposal, &context), Validation::Confirmed(_)));
    context.insert(id("wealth"), ScalarValue::Integer(5_000_000));

    assert!(matches!(
        revalidate(&m.ir, &proposal, &context),
        Validation::Different(v) if v.coefficient == Q::from(600_000)
    ));

    context.remove(&id("net_flow"));
    assert_eq!(revalidate(&m.ir, &proposal, &context), Validation::Open);
}

#[test]
fn generated_round_trip_preserves_scopes_and_evidence() {
    let w = workspace(FUND);

    for key in [
        "FirstBuyLot",
        "SufficientConditions",
        "LotSizeEffect",
        "LargerLotsReduceDemand",
    ] {
        let generated = w.emit_study(MODULE, key).unwrap();

        for entry in generated.origins {
            assert_eq!(generated.text[entry.bytes], FUND[entry.source.range()])
        }

        let next = workspace(&generated.text);
        let bind = |w: &Workspace| w.study(MODULE, key, &|| false).unwrap().unwrap().unwrap();
        let a = bind(&w);
        let b = bind(&next);

        assert!(std::sync::Arc::ptr_eq(&a, &bind(&w)));

        let (x, y) = (&a.study, &b.study);

        assert!(
            x.producers
                .iter()
                .map(|(i, (v, _))| (i, v))
                .eq(y.producers.iter().map(|(i, (v, _))| (i, v)))
        );

        assert!(
            x.records
                .iter()
                .map(|(k, v, _)| (k, v))
                .eq(y.records.iter().map(|(k, v, _)| (k, v)))
        );

        assert!(
            x.candidates
                .iter()
                .map(|c| (&c.name, c.revision))
                .eq(y.candidates.iter().map(|c| (&c.name, c.revision)))
        );

        assert_eq!(x.explain, y.explain);
        assert_eq!(a.model().ir.expressions, b.model().ir.expressions);
    }
}

#[test]
fn venue_edit_preserves_adjustment_and_matches_cold() {
    let before = workspace(FUND);
    let bind = |w: &Workspace| w.model(MODULE, "RebalancingFund", &|| false).unwrap().unwrap();
    let original = bind(&before);
    let edit = FUND.replace("if venue_open then", "if !venue_open then");
    let updated = before.update(doc(&edit, 2)).unwrap();
    let after = bind(&updated);
    let cold = bind(&workspace(&edit));

    let (m, n, c) = (
        original.as_ref().as_ref().unwrap(),
        after.as_ref().as_ref().unwrap(),
        cold.as_ref().as_ref().unwrap(),
    );

    assert_eq!(n.ir.expressions, c.ir.expressions);
    assert_eq!(n.definitions, c.definitions);

    let adjustment =
        |model: &millrace::BoundModel| millrace::compile_output(&model.ir, model.outputs["adjustment_b"].0).unwrap();

    assert_eq!(adjustment(m), adjustment(n));
    assert_ne!(m.ir.expressions, n.ir.expressions);
}

#[test]
fn discovery_checks_typed_cross_axis_supports_at_every_grid_point() {
    use millrace::inference::{Axis, Grid, discover_grid};

    let w = workspace(include_str!("../../../examples/research/credit.mr"));
    let model = w.model("research.credit", "Credit", &|| false).unwrap().unwrap();
    let m = model.as_ref().as_ref().unwrap();

    let (funds, ty) = &m.ports["funds"];

    let axes = vec![
        Axis {
            input: *funds,
            ty: ty.clone(),
            levels: vec![1, 2, 3],
        },
        Axis {
            input: m.ports["reserve"].0,
            ty: ty.clone(),
            levels: vec![1, 2, 3],
        },
    ];

    let run = |grid: &Grid, cancel: bool| {
        discover_grid(
            m,
            m.outputs["lend"].0,
            grid,
            &BytecodeBackend { instruction_limit: 1000 },
            m.port_sites[funds],
            &|| cancel,
        )
    };

    assert!(Grid::new(axes.clone(), 8, 72).is_none());
    assert!(Grid::new(axes.clone(), 9, 71).is_none());

    let grid = Grid::new(axes.clone(), 9, 72).unwrap();

    assert!(run(&grid, true).unwrap().is_none());

    let mut search = run(&grid, false).unwrap().unwrap();
    let mut proofs = vec![];

    search.advance(100, &|| false, |p| proofs.push(p));
    assert!(search.complete());

    // Deletion minimality includes the stricter (funds >= 3, reserve < 2):
    // weakening one cut differs from deleting that cut altogether.
    assert_eq!(proofs.len(), 3);

    for proof in &proofs {
        assert!(proof.verify(search.table()));
        assert_eq!(proof.removals.len(), 2);
    }

    for i in 0..9 {
        let mut point = [0; 2];

        grid.point(i, &mut point);

        let covered = proofs.iter().any(|p| {
            p.removals.iter().all(|&(j, _)| {
                let cut = grid.cuts()[j];

                cut.threshold.predict(point[cut.axis])
            })
        });

        assert_eq!(covered, point[0] > point[1]);
    }

    let mut wrong = axes;

    let unit = millrace_symbols::Measure::basis(millrace_symbols::Basis {
        identity: "other.EUR".into(),
        dimension: "Currency".into(),
        scale: 2,
    });

    wrong[0].ty = millrace_symbols::Type::Number(millrace_symbols::Domain::Int, unit);
    assert!(run(&Grid::new(wrong, 9, 72).unwrap(), false).is_err());
}

#[test]
fn host_cancellation_before_the_label_reservation_spends_no_history() {
    use millrace_frontend::research::{Control, Stage};
    use std::sync::atomic::{AtomicBool, Ordering};

    let w = workspace(include_str!("../../../examples/research/credit.mr"));

    let mut job: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/research/credit.json")).unwrap();

    job["registration"] = serde_json::json!({"series":"synthetic", "protocol":"loss", "authority":"desk"});

    let directory = tempfile::tempdir().unwrap();
    let cancelled = AtomicBool::new(false);

    let control = Control {
        expected: None,
        history: Some(directory.path()),
        stop: &|| cancelled.load(Ordering::Relaxed),
    };

    let error = w
        .run_research(
            "research.credit",
            serde_json::from_value(job).unwrap(),
            &BytecodeBackend { instruction_limit: 1000 },
            w.source(1).unwrap().span(0..0).unwrap(),
            control,
            |stage| {
                if matches!(stage, Stage::Validate) {
                    cancelled.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap_err();

    assert!(matches!(
        error.kind,
        millrace_diagnostics::IssueKind::Dynamics(millrace_diagnostics::dynamics::Fault::Cancellation, _)
    ));

    assert_eq!(directory.path().read_dir().unwrap().count(), 0);
}

#[test]
fn historical_consumers_follow_the_effective_binding() {
    let w = workspace(include_str!("../../../examples/research/credit.mr"));

    let job: millrace_frontend::research::Job =
        serde_json::from_str(include_str!("../../../examples/research/credit.json")).unwrap();

    let ctx = job.context;
    let site = w.source(1).unwrap().span(0..0).unwrap();
    let catalog = w.research_catalogue("research.credit", job, site).unwrap();

    for known in [0, 110] {
        let c = millrace::inference::Context { known, ..ctx };
        let names = catalog.consumers("desk.reserve", c).map(|r| r.id.as_str()).collect::<Vec<_>>();

        assert_eq!(names, ["code.Credit.ValidReserve"]);
    }
}

#[test]
fn metadata_uses_decoded_imports_and_tracks_revisions() {
    let source = r#"module credit;
        using labels;
        model Credit {
            in funds: int;
            @origin(label)
            @rationale("quoted \"note\"")
            premise Positive = funds > 0;
            out amount: int = funds;
        }"#;

    let library = r#"module labels;
        export const label = desk + "\n" + desk;
        const desk = "Öst";"#;

    let mut w = workspace(source);

    for (revision, name) in [(0, "Öst"), (1, "West")] {
        let file = SourceSnapshot::new(SourceRevision { file: 2, revision }, "labels.mr", library.replace("Öst", name))
            .unwrap();

        w = w.update(file).unwrap();

        let index = w.index(&|| false).unwrap();

        assert!(index.diagnostics.is_empty(), "{:?}", index.diagnostics);

        let model = millrace_frontend::bind_model(&index, "credit", "Credit").unwrap();
        let metadata = &model.premises["Positive"];

        assert_eq!(metadata.origin.as_ref().unwrap(), &format!("{name}\n{name}"));
        assert_eq!(metadata.rationale.as_deref(), Some("quoted \"note\""));
        assert!(millrace_binder::routine::module_roots(&index, "labels").is_empty());
    }
}

#[test]
fn metadata_rejects_cycles_unresolved_labels_and_nontext_values() {
    for s in [
        "const a = b; const b = a;",
        "const a = spelling_error;",
        "const x: int = 3; const y = x;",
    ] {
        let index = workspace(&format!("module m; {s}")).index(&|| false).unwrap();

        assert!(index.diagnostics.has_errors(), "{s}");
    }
}
