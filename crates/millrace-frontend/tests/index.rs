use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::sync::Arc;

fn doc(id: u64, revision: u64, text: &str) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file: id, revision }, "m", text).unwrap()
}

fn files(texts: &[&str]) -> Workspace {
    let mut w = Workspace::default();

    for (i, s) in texts.iter().enumerate() {
        w = w.update(doc(i as u64, 1, s)).unwrap();

        assert!(w.parse(i as u64, &|| false).unwrap().unwrap().diagnostics.is_empty(), "{s}")
    }

    w
}

#[test]
fn files_and_revisions_retain_their_high_bits() {
    let high = u64::from(u32::MAX) + 2;

    let original = Workspace::default()
        .update(doc(1, 1, "module first;"))
        .unwrap()
        .update(doc(high, 1, "module second;"))
        .unwrap();

    let changed = original.update(doc(high, high, "module third;")).unwrap();

    assert_eq!(changed.source(1).unwrap().text(), "module first;");
    assert_eq!(original.source(high).unwrap().text(), "module second;");
    assert_eq!(changed.source(high).unwrap().revision().revision, high);
    assert_eq!(changed.source(high).unwrap().text(), "module third;");
}

#[test]
fn identities() {
    let w = files(&[
        "module a; export type T = int; export type P = int;",
        "module b; using a.T; export alias U = a.T;",
        "module c; export using b;",
        "module d; using c.{U};",
    ]);

    let i = w.index(&|| false).unwrap();

    assert!(i.diagnostics.is_empty(), "{:?}", i.diagnostics);
    assert!(i.resolve("b", "a.P").is_none());
    assert_eq!(i.resolve("d", "U"), i.resolve("a", "T"));
    assert!(Arc::ptr_eq(&i, &w.index(&|| false).unwrap()));

    let p = w.parse(1, &|| false).unwrap().unwrap();
    let next = w.update(doc(0, 2, "module a; export type P = int;")).unwrap();

    assert!(Arc::ptr_eq(&p, &next.parse(1, &|| false).unwrap().unwrap()));
    assert!(next.index(&|| false).unwrap().diagnostics.has_errors());

    assert!(w.index(&|| false).unwrap().diagnostics.is_empty())
}

#[test]
fn invalid() {
    for texts in [
        vec!["module m; using nonexistent;"],
        vec!["module a; using b;", "module b; using a;"],
        vec!["module a; alias A = B; alias B = A;"],
        vec!["module a; alias A = int; alias A = bool;"],
        vec![
            "module a; export type T = int;",
            "module b; export type T = bool;",
            "module c; export using a; export using b;",
        ],
    ] {
        assert!(files(&texts).index(&|| false).unwrap().diagnostics.has_errors(), "{texts:?}");
    }
}

#[test]
fn keyed_by_dependencies() {
    let w = files(&[
        "module a; export alias Int = int;",
        "module b; using a; model B { in x: Int; out y: Int = x + 1; }",
        "module c;",
    ]);

    let before = w.model("b", "B", &|| false).unwrap().unwrap();

    assert!(before.is_ok());

    let next = w.update(doc(2, 2, "module c; dim D;")).unwrap();
    let after = next.model("b", "B", &|| false).unwrap().unwrap();

    assert!(Arc::ptr_eq(&before, &after));

    let broken = next.update(doc(0, 2, "module a; export alias Int = bool;")).unwrap();
    let after = broken.model("b", "B", &|| false).unwrap().unwrap();

    assert!(after.is_err());
    assert!(!Arc::ptr_eq(&before, &after));
}

#[test]
fn evidence_stays_with_its_source_revision() {
    let w = files(&["module a; model A { in x: int; out y: int = x + 1; }"]);
    let bound = w.model("a", "A", &|| false).unwrap().unwrap();
    let model = bound.as_ref().as_ref().unwrap();
    let &id = model.origins.keys().next().unwrap();
    let site = w.expression_site(model, id).unwrap();
    let next = w.update(doc(0, 2, "module a;")).unwrap();

    assert!(next.expression_site(model, id).is_none());
    assert!(next.source_text(site).is_none());
    assert!(!w.source_text(site).unwrap().is_empty());
}

#[test]
fn projected_observations_require_simulation() {
    use millrace_frontend::navigation::{EntryPoint, entry_point};

    let w = files(&["module a; model A { obs x: int from venue.price; }
                              model B { obs x: int; }"]);

    let parsed = w.parse(0, &|| false).unwrap().unwrap();
    let mut entries = parsed.tree.roots().flat_map(|r| r.parts()).filter_map(entry_point);

    assert!(matches!(entries.next(), Some(EntryPoint::Simulation)));
    assert!(matches!(entries.next(), Some(EntryPoint::Standalone)));
}
