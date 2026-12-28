use millrace::{BytecodeBackend, Cell, ModelProgram, Rational};
use millrace_core::ColumnId;
use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_studies::observations::{Binding, Failure, Selection};
use millrace_symbols::{Domain, Type};
use std::collections::BTreeMap;

#[test]
fn written_call_uses_the_delivered_price_and_checks_port_kinds() {
    let source = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "payoff.mr",
        include_str!("../../../examples/empirical/payoff.mr"),
    )
    .unwrap();

    let site = source.span(0..0).unwrap();
    let w = Workspace::standard().update(source).unwrap();
    let model = w.model("empirical.payoff", "Call", &|| false).unwrap().unwrap();
    let model = model.as_ref().as_ref().unwrap();
    let spot = ColumnId(1);
    let key = Key { entity: 1, event: 10, sequence: 1 };

    let versions = vec![
        Fact { key, revision: 0, available: Time::new(11, 0) },
        Fact { key, revision: 1, available: Time::new(12, 1) },
    ];

    let prices = Snapshot::prepare(
        Source(4),
        [0; 32],
        versions,
        vec![
            Column {
                id: spot,
                ty: model.ports["spot"].1.clone(),
                values: Values::Decimal { coefficients: vec![10450, 10100], scale: 2 },
                nulls: None,
            },
            Column {
                id: ColumnId(2),
                ty: Type::number(Domain::Int),
                values: Values::Integer(vec![1, 2]),
                nulls: None,
            },
        ],
        &|| false,
    )
    .unwrap();

    assert!(matches!(
        Binding::prepare(model, "strike", &prices, spot),
        Err(Failure::NotObservation(_))
    ));

    assert!(matches!(
        Binding::prepare(model, "spot", &prices, ColumnId(2)),
        Err(Failure::Incompatible(..))
    ));

    let quote = Binding::prepare(model, "spot", &prices, spot).unwrap();
    let query = Selection::Exact(key);
    let access = |_, f: Fact| Some(f.available);

    assert!(matches!(quote.read(Time::new(10, 0), &access, query), Err(Failure::Absent(_))));

    let root = model.outputs["intrinsic"].0;
    let program = ModelProgram::compile(model, &[root], site).unwrap();
    let prepared = program.prepare(&BytecodeBackend { instruction_limit: 1000 }).unwrap();
    let mut worker = prepared.worker();

    for (batch, expected) in [
        (0, Rational::new(9, 2).unwrap()),
        (1, 1.into()),
        (0, Rational::new(9, 2).unwrap()),
    ] {
        let observation = quote.read(Time::new(12, batch), &access, query).unwrap();

        assert_eq!(observation.fact.revision, batch);

        let values = BTreeMap::from([
            (observation.port, observation.value),
            (model.ports["strike"].0, Cell::Ratio(100.into())),
        ]);

        assert_eq!(worker.evaluate(&values).unwrap()[&root], Cell::Ratio(expected));
    }
}
