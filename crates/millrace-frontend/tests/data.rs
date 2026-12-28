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
        .split_once("const first:")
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
        .replace("view Quotes", "view Quotes<int>")
        .replace("view dataset<Quote>", "view dataset<Quote<int>>")
        .replace("Feed: Quotes", "Feed: Quotes<int>")
        .replace("quotes: Quotes", "quotes: Quotes<int>");

    let bag = project(&code).diagnostics(1, &|| false).unwrap();

    assert!(!bag.has_errors(), "{bag:?}");

    let other = code.replace("quotes: Quotes<int>", "quotes: Quotes<bool>");

    assert!(project(&other).diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn repeated_roles_share_no_implicit_disjointness_guarantee() {
    let repeated = SOURCE.replace("start = pivot", "start = first");
    let condition = "ensures(disjoint(history, recent))";

    for (clause, valid) in [
        ("", true),
        (condition, false),
        ("when (false) { ensures(disjoint(history, recent)) }", true),
        ("when (true) { ensures(disjoint(history, recent)) }", false),
        ("requires(disjoint(history, recent))", false),
        ("requires(first < split) ensures(disjoint(history, unseen))", true),
        ("ensures(false)", false),
        ("ensures(disjoint(history, missing))", false),
    ] {
        let w = project(&repeated.replace(condition, clause));
        let bag = w.diagnostics(1, &|| false).unwrap();

        assert_eq!(!bag.has_errors(), valid, "{clause} {bag:?}");
    }
}

#[test]
fn sample_roles_protect_declared_windows_across_aliases() {
    for (from, to) in [
        ("start = split", "start = pivot"),
        ("end = pivot", "end = first"),
        ("recent: training", "history: training"),
        ("recent: training", "recent: invalid"),
        ("history: training", "history: holdout"),
        ("sample forecast", "sample quotes"),
        ("end = last", "end = 123"),
    ] {
        let mut code = SOURCE.replace(from, to);

        if to == "history: holdout" {
            code = code
                .replace("start = pivot", "start = first")
                .replace("ensures(disjoint(history, recent))", "");
        }

        assert!(project(&code).diagnostics(1, &|| false).unwrap().has_errors(), "{from} -> {to}");
    }

    let code = SOURCE
        .replace(
            "sample forecast",
            r#"data alias_feed: Quotes = Parquet("other.parquet"); sample forecast"#,
        )
        .replace(
            "unseen: holdout = quotes.window(start = split",
            "unseen: holdout = alias_feed.window(start = pivot",
        );

    assert!(project(&code).diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn enum_encodings_are_complete_injective_and_nominal() {
    let source = include_str!("../../../docs/language/examples/sides.mr");
    let valid = project(source).diagnostics(1, &|| false).unwrap();

    assert!(!valid.has_errors(), "{valid:?}");

    for (from, to) in [
        ("Sell: -1;", "Sell: 1;"),
        ("Sell: -1;", "Sell: 9_223_372_036_854_775_808;"),
        ("Sell: -1;", "Sell: buy_code;"),
        ("Sell: -1;", ""),
        ("Sell: -1;", "Buy: -1;"),
        ("Sell: -1;", "Other: -1;"),
        ("Sell: \"S\";", "Sell: \"B\";"),
        ("via Signs;", ";"),
        ("via Letters;", "via Feed;"),
        ("side: Side?;", "side: int?;"),
        ("mapping Signs: Side", "enum Rival { Buy; Sell; } mapping Signs: Rival"),
    ] {
        let w = project(&source.replace(from, to));

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors(), "{from} => {to}");
    }
}

#[test]
fn views_preserve_authority_while_erasing_only_the_schema_name() {
    use millrace_expression_ir::routine::{Data, View};
    use millrace_symbols::Type;
    use millrace_vm::procedure::{Limits, Machine};

    let w = project(&format!(
        r#"{SOURCE}
        func recent<T, D: dataset<T>>(pos source:view D)->view D
            = source.window(start=first,end=split).known_at(last);
        func limit(pos source:view Quotes)->view dataset<Quote>
            = shared(recent(source));
    "#
    ));

    let p = w.procedures("research.history", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;

    let (entry, routine) = plan
        .routines
        .iter()
        .enumerate()
        .find(|(_, f)| f.name.as_ref() == "research.history.limit")
        .unwrap();

    let Type::View(schema) = &routine.parameters[0].1 else {
        panic!()
    };

    let raw = View::new(schema.clone(), 42, 3600.into());
    let restricted = raw.window(10.into(), 100000.into()).unwrap();
    let mut vm = Machine::prepare(plan, Limits::default()).unwrap();

    let Data::View(selected) = vm.evaluate(entry, &[Data::View(restricted.into())]).unwrap() else {
        panic!()
    };

    assert_eq!(selected.source(), 42);
    assert_eq!(selected.schema(), schema.as_ref());
    assert_eq!(selected.decision(), 3600.into());
    assert_eq!(selected.bounds(), (Some(10.into()), Some(86400.into())));
    assert_eq!(raw.bounds(), (None, None));

    let mut other = (**schema).clone();

    other.identity = Some("research.history.Other".into());

    let wrong = View::new(other.into(), 42, 3600.into());

    assert!(vm.evaluate(entry, &[Data::View(wrong.into())]).is_err());
}

#[test]
fn schema_arguments_and_payloads_constrain_independently() {
    let source = format!(
        r#"{SOURCE}
        dataset Other:Quote {{ time stamp:Instant; available release:Instant; }}
        func first_view<T,D:dataset<T>>(pos a:view D,pos b:view D)->view D = a;
        func erase<T>(pos x:view dataset<T>)->view dataset<T> = x;
        func use_feed(pos x:view Quotes,pos y:view Other)->view dataset<Quote> = erase(first_view(x,x));
    "#
    );

    let valid = |text: &str| {
        project(text)
            .procedures("research.history", &|| false)
            .unwrap()
            .unwrap()
            .is_ok()
    };

    assert!(valid(&source));
    assert!(valid(&source.replace("first_view(x,x)", "y")));
    assert!(valid(&source.replace("first_view(x,x)", "first_view<Quote,Quotes>(x,x)")));

    for bad in [
        source.replace("first_view(x,x)", "first_view(x,y)"),
        source.replace("first_view(x,x)", "first_view<Quote,Other>(x,x)"),
        source.replace("erase(first_view(x,x))", "erase([x])"),
        source.replace("view dataset<Quote>", "view dataset<int>"),
        source.replace("x:view Quotes", "x:Quotes"),
        source.replace("x:view Quotes", "x:view Quote"),
        source.replace("view D = a", "view D = a.known_at(1 second)"),
    ] {
        assert!(!valid(&bad), "{bad}");
    }
}
