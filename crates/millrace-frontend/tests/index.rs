use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::sync::Arc;
fn doc(id: u32, revision: u32, text: &str) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file: id, revision }, "m", text).unwrap()
}
fn files(texts: &[&str]) -> Workspace {
    let mut w = Workspace::default();
    for (i, s) in texts.iter().enumerate() {
        w = w.update(doc(i as u32, 1, s)).unwrap();
        assert!(
            w.parse(i as u32, &|| false)
                .unwrap()
                .unwrap()
                .diagnostics
                .is_empty(),
            "{s}"
        )
    }
    w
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
    let next = w
        .update(doc(0, 2, "module a; export type P = int;"))
        .unwrap();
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
        assert!(
            files(&texts)
                .index(&|| false)
                .unwrap()
                .diagnostics
                .has_errors(),
            "{texts:?}"
        );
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
    let broken = next
        .update(doc(0, 2, "module a; export alias Int = bool;"))
        .unwrap();
    let after = broken.model("b", "B", &|| false).unwrap().unwrap();
    assert!(after.is_err());
    assert!(!Arc::ptr_eq(&before, &after));
}
