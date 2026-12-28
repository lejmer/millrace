use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_syntax::Kind as K;

const SOURCE: &str = include_str!("../../../docs/language/examples/history.mr");

fn project(code: &str) -> Workspace {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "history.mr", code).unwrap();

    Workspace::standard().update(source).unwrap()
}

#[test]
fn named_and_inline_sources_resolve_identically_without_file_access() {
    let inline = SOURCE
        .split_once("mapping Feed: Quotes")
        .unwrap()
        .1
        .split_once("scenario")
        .unwrap()
        .0;

    for code in [SOURCE.to_owned(), SOURCE.replace("via Feed;", inline)] {
        let w = project(&code);
        let bag = w.diagnostics(1, &|| false).unwrap();

        assert!(!bag.has_errors(), "{bag:?}");

        let index = w.index(&|| false).unwrap();
        let symbol = index.resolve("research.history", "Market").unwrap();
        let decl = index.node(&symbol).unwrap().child(K::Data).unwrap();
        let source = millrace_binder::data::bind(&index, "research.history", decl).unwrap();

        assert_eq!(&*source.location, "market.parquet");

        assert_eq!(
            source.columns.iter().map(|c| &*c.physical).collect::<Vec<_>>(),
            [
                "sequence",
                "event_tick",
                "delivery_tick",
                "version",
                "bid_px_00",
                "ask_px_00"
            ]
        );
    }
}

#[test]
fn reject_invalid_schemas_and_mappings_even_before_execution() {
    for (from, to) in [
        ("time timestamp: Instant", "time timestamp: Duration"),
        ("available published: Instant;", ""),
        ("key sequence", "key bid"),
        ("ask_px_00", "bid_px_00"),
        ("ask: \"ask_px_00\"", "ask: \"ask\" + \"_px_00\""),
        ("bid: bid_column", "bid: nonexistent"),
        ("bid: bid_column", "other: bid_column"),
        ("via Feed", "via Quotes"),
        ("Parquet(", "Missing("),
    ] {
        let code = SOURCE.replace(from, to);

        assert_ne!(code, SOURCE);
        assert!(project(&code).diagnostics(1, &|| false).unwrap().has_errors(), "{from} -> {to}");
    }
}

#[test]
fn mapping_is_bound_to_a_schema_specialisation() {
    let code = SOURCE
        .replace("type Quote", "type Quote<T>")
        .replace("bid: rational", "bid: T")
        .replace("dataset Quotes: Quote", "dataset Quotes<T>: Quote<T>")
        .replace("Feed: Quotes", "Feed: Quotes<int>")
        .replace("quotes: Quotes", "quotes: Quotes<int>");

    let bag = project(&code).diagnostics(1, &|| false).unwrap();

    assert!(!bag.has_errors(), "{bag:?}");

    let other = code.replace("quotes: Quotes<int>", "quotes: Quotes<bool>");

    assert!(project(&other).diagnostics(1, &|| false).unwrap().has_errors());
}
