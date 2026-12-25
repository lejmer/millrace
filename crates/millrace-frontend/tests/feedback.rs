use millrace::{
    BytecodeBackend, Cell, InputId, ModelProgram, Rational as Q, ScalarValue,
    optimization::{Observation, Validation, propose_affine, revalidate},
};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::collections::BTreeMap;
const FUND: &str = include_str!("../../../docs/language/examples/rebalancing.mr");
const MODULE: &str = "research.rebalancing";
fn doc(text: &str, revision: u32) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file: 1, revision }, "fund.mr", text).unwrap()
}
fn workspace(text: &str) -> Workspace {
    Workspace::standard().update(doc(text, 1)).unwrap()
}

#[test]
fn revalidate_plan_observation_after_changing_wealth() {
    let w = workspace(FUND);
    let study = w
        .study(MODULE, "LotSizeEffect", &|| false)
        .unwrap()
        .unwrap()
        .unwrap();
    let m = study.model();
    let id = |name: &str| m.ports[name].0;
    let variable = id("return_a");
    let root = m.outputs["adjustment_b"].0;
    let program = ModelProgram::compile(m, &[root], study.study.site).unwrap();
    let prepared = program
        .prepare(&BytecodeBackend {
            instruction_limit: 1000,
        })
        .unwrap();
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
            Observation {
                bindings: &a,
                value: x,
            },
            Observation {
                bindings: &b,
                value: y,
            },
        ],
    )
    .unwrap();
    assert_eq!(proposal.coefficient, Q::from(1_200_000));
    let mut context = a.clone();
    context.remove(&variable);
    assert!(matches!(
        revalidate(&m.ir, &proposal, &context),
        Validation::Confirmed(_)
    ));
    context.insert(id("wealth"), ScalarValue::Integer(5_000_000));
    assert!(
        matches!(revalidate(&m.ir,&proposal,&context),Validation::Different(v) if v.coefficient==Q::from(600_000))
    );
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
    let bind = |w: &Workspace| {
        w.model(MODULE, "RebalancingFund", &|| false)
            .unwrap()
            .unwrap()
    };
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
    let adjustment = |model: &millrace::BoundModel| {
        millrace::compile_output(&model.ir, model.outputs["adjustment_b"].0).unwrap()
    };
    assert_eq!(adjustment(m), adjustment(n));
    assert_ne!(m.ir.expressions, n.ir.expressions);
}
