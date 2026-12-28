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

        let source =
            millrace_binder::data::bind(&index, "research.history", decl, millrace_frontend::evaluate_constant)
                .unwrap();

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

        func recent<T, D: dataset<T>>(pos source: view D) -> view D
            = source.window(start = first, end = split).known_at(last);

        func limit(pos source: view Quotes) -> view dataset<Quote>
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

        dataset Other: Quote
        {{
            time stamp: Instant;
            available release: Instant;
        }}

        func first_view<T, D: dataset<T>>(pos a: view D, pos b: view D) -> view D = a;

        func erase<T>(pos x: view dataset<T>) -> view dataset<T> = x;

        func use_feed(pos x: view Quotes, pos y: view Other) -> view dataset<Quote>
            = erase(first_view(x, x));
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
    assert!(valid(&source.replace("first_view(x, x)", "y")));
    assert!(valid(&source.replace("first_view(x, x)", "first_view<Quote, Quotes>(x, x)")));

    for bad in [
        source.replace("first_view(x, x)", "first_view(x, y)"),
        source.replace("first_view(x, x)", "first_view<Quote, Other>(x, x)"),
        source.replace("erase(first_view(x, x))", "erase([x])"),
        source.replace("view dataset<Quote>", "view dataset<int>"),
        source.replace("x: view Quotes", "x: Quotes"),
        source.replace("x: view Quotes", "x: view Quote"),
        source.replace("view D = a", "view D = a.known_at(1 second)"),
    ] {
        assert!(!valid(&bad), "{bad}");
    }
}

#[test]
fn projected_views_only_decode_and_validate_the_visible_vintage() {
    use millrace_core::ColumnId;
    use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
    use millrace_expression_ir::routine::Data;
    use millrace_numerics::{Number, Rational};
    use millrace_studies::observations::Reader;
    use millrace_vm::procedure::{Cause, Limits, Machine};

    let header = SOURCE
        .replace(
            "using std.time;",
            "using std.time;\nusing std.observations;\nusing std.queries;",
        )
        .replace("type Quote", "type Quote requires(bid <= ask)");

    let w = project(&format!(
        r#"{header}

        func midpoint(pos item: Quote) -> rational = (item.bid + item.ask) / 2;

        func prices(pos quotes: view Quotes) -> view dataset<rational>
            = quotes.map(midpoint);

        func double(pos value: rational) -> rational = value * 2;

        func at_price(pos source: view Quotes, pos event_time: Instant) -> rational?
            = prices(source).map(double).asof(event_time);

        func at_bid(pos source: view Quotes) -> rational
            = latest(source).required().bid;

        func above(context: rational, item: Observation<rational>) -> bool
            = item.value > context;

        func payload(pos item: Observation<rational>) -> rational = item.value;

        func selected(pos source: view Quotes) -> rational
        {{
            let series = prices(source);
            let visible = observations(series);
            let threshold: rational = 100;

            let filtered = filter_with(visible, context = threshold, keep = above);
            let amounts = map(filtered, apply = payload);

            return sum(amounts);
        }}

        func collect_prices(pos source: view Quotes) -> rational
        {{
            let series = prices(source);
            let mut total: rational = 0;

            for row in observations(series)
            {{
                if row.stamp.delivery_time < row.stamp.event_time
                {{
                    return -1;
                }}

                total += row.value;
            }}

            return total;
        }}

        func keyed(pos source: view Quotes, pos event_time: Instant) -> rational?
            = exact(source, event_time = event_time, sequence = 42)?.ask;

        func recent(pos source: view Quotes, pos event_time: Instant) -> rational?
            = fresh(source, event_time = event_time, max_age = 2 seconds)?.ask;

        func audit(pos source: view Quotes) -> int
        {{
            let mut checksum = 0;

            for row in revisions(source)
            {{
                checksum = 10 * checksum + row.stamp.revision + 1;
            }}

            return checksum;
        }}

        func via_library(pos source: view Quotes, pos event_time: Instant) -> rational?
            = asof(source, cutoff = event_time)?.ask;
    "#
    ));

    let index = w.index(&|| false).unwrap();
    let symbol = index.resolve("research.history", "Market").unwrap();
    let decl = index.node(&symbol).unwrap().child(K::Data).unwrap();

    let source =
        millrace_binder::data::bind(&index, "research.history", decl, millrace_frontend::evaluate_constant).unwrap();

    let p = w.procedures("research.history", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;

    let entry = |name: &str| {
        plan.routines
            .iter()
            .position(|f| f.name.as_ref() == format!("research.history.{name}"))
            .unwrap()
    };

    let facts = [12, 20, 30]
        .into_iter()
        .enumerate()
        .map(|(i, t)| Fact {
            key: Key { entity: 0, event: 10, sequence: 42 },
            revision: i as u32,
            available: Time::new(t, 1),
        })
        .collect();

    let columns = [vec![99, 99, 102], vec![101, 103, 101]]
        .into_iter()
        .enumerate()
        .map(|(i, coefficients)| Column {
            id: ColumnId(i as u64),
            ty: source.columns[i + 4].ty.clone(),
            values: Values::Decimal { coefficients, scale: 0 },
            nulls: None,
        })
        .collect();

    let snapshot = Snapshot::prepare(Source(4), [0; 32], facts, columns, &|| false).unwrap();
    let delivery = |_, f: Fact| Some(f.available);
    let mut vm = Machine::prepare(plan, Limits::default()).unwrap();
    let value = |v: i64| Data::Num(Number::Ratio(v.into()));

    for (t, want) in [
        (12, None),
        (15, Some(200)),
        (20, Some(200)),
        (21, Some(202)),
        (15, Some(200)),
    ] {
        let mut reader = Reader::new(&source, &snapshot, &delivery, 0, 1.into(), Time::new(t, 0)).unwrap();
        let args = [reader.argument(), value(10)];
        let actual = vm.evaluate_with_views(entry("at_price"), &args, Some(&mut reader)).unwrap();

        assert_eq!(reader.reads.len(), usize::from(want.is_some()));

        match (actual, want) {
            (Data::Absent, None) => {}
            (Data::Num(Number::Ratio(q)), Some(n)) => assert_eq!(q, Rational::from(n)),
            other => panic!("{other:?}"),
        }

        let actual = vm
            .evaluate_with_views(entry("collect_prices"), &args[..1], Some(&mut reader))
            .unwrap();

        assert!(matches!(actual,Data::Num(Number::Ratio(q)) if q==Rational::from(want.unwrap_or(0)/2)));

        let selected = vm
            .evaluate_with_views(entry("selected"), &args[..1], Some(&mut reader))
            .unwrap();

        let expected = if want == Some(202) {
            101
        } else {
            0
        };

        assert!(matches!(selected,Data::Num(Number::Ratio(q)) if q==Rational::from(expected)));

        let original = vm.evaluate_with_views(entry("keyed"), &args, Some(&mut reader)).unwrap();
        let boundary = [reader.argument(), value(12)];

        assert_eq!(
            original,
            vm.evaluate_with_views(entry("recent"), &boundary, Some(&mut reader)).unwrap()
        );

        assert_eq!(
            original,
            match want {
                Some(n) => value(n - 99),
                None => Data::Absent,
            }
        );

        let past = [
            reader.argument(),
            Data::Num(Number::Ratio(Rational::new(25, 2).unwrap())),
        ];

        let off_grid = [
            reader.argument(),
            Data::Num(Number::Ratio(Rational::new(21, 2).unwrap())),
        ];

        let before = reader.reads.len();

        assert_eq!(
            vm.evaluate_with_views(entry("recent"), &past, Some(&mut reader)).unwrap(),
            Data::Absent
        );

        assert_eq!(
            vm.evaluate_with_views(entry("keyed"), &off_grid, Some(&mut reader)).unwrap(),
            Data::Absent
        );

        assert_eq!(reader.reads.len(), before);

        let versions = vm.evaluate_with_views(entry("audit"), &args[..1], Some(&mut reader)).unwrap();

        assert_eq!(
            versions,
            Data::Num(Number::Int(match want {
                Some(202) => 12,
                Some(_) => 1,
                None => 0,
            }))
        );

        let bid = vm.evaluate_with_views(entry("at_bid"), &args[..1], Some(&mut reader));

        if want.is_some() {
            assert!(matches!(bid,Ok(Data::Num(Number::Ratio(q))) if q==99.into()));
        } else {
            assert!(matches!(bid.unwrap_err().cause, Cause::Contract));
        }
    }

    let mut reader = Reader::new(&source, &snapshot, &delivery, 0, 1.into(), Time::new(31, 0)).unwrap();
    let args = [reader.argument(), value(10)];

    assert!(matches!(
        vm.evaluate_with_views(entry("at_price"), &args, Some(&mut reader))
            .unwrap_err()
            .cause,
        Cause::Contract
    ));

    assert!(vm.evaluate(entry("at_price"), &args).is_err());

    let mut reader = reader.restrict(0.into(), 10.into()).unwrap();
    let before = reader.reads.len();

    assert_eq!(
        vm.evaluate_with_views(entry("keyed"), &args, Some(&mut reader)).unwrap(),
        Data::Absent
    );

    assert_eq!(
        vm.evaluate_with_views(entry("audit"), &args[..1], Some(&mut reader)).unwrap(),
        Data::Num(Number::Int(0))
    );

    assert_eq!(reader.reads.len(), before);

    assert!(matches!(
        vm.evaluate_with_views(entry("via_library"), &args, Some(&mut reader)),
        Ok(Data::Absent)
    ));
}

#[test]
fn sample_protection_compares_instants_across_grids() {
    let source = SOURCE
        .replace(
            "sample forecast",
            r#"data finer: Quotes = Parquet("other.parquet", granularity = 1 microsecond,); sample forecast"#,
        )
        .replace("unseen: holdout = quotes.", "unseen: holdout = finer.");

    let diagnostics = |source: &str| project(source).diagnostics(1, &|| false).unwrap().has_errors();

    assert!(!diagnostics(&source));
    assert!(diagnostics(&source.replace("start = split", "start = split - 1 microsecond")));
    assert!(diagnostics(&source.replace("start = split", "start = split + 1 nanosecond")));

    for bad in [
        "frequency = 1 second",
        "granularity = 0 seconds",
        "granularity = 100",
        "granularity = 3 milliseconds",
    ] {
        assert!(diagnostics(&source.replace("granularity = 1 microsecond", bad)), "{bad}");
    }
}

#[test]
fn resampling_and_reconstruction_respect_distinct_knowledge_times() {
    use millrace_core::ColumnId;
    use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
    use millrace_expression_ir::routine::Data;
    use millrace_numerics::Number;
    use millrace_studies::observations::Reader;
    use millrace_vm::procedure::{Limits, Machine};

    let header = SOURCE.replace(
        "using std.time;",
        "using std.time;\nusing std.observations;\nusing std.iteration;",
    );

    let w = project(&format!(
        r#"{header}

        func midpoint(pos item: Quote) -> rational = (item.bid + item.ask) / 2;

        func rebuilt(
            pos source: view Quotes,
            pos sample_time: Instant,
            pos cutoff: Instant,
        ) -> rational?
        {{
            let series = source.map(midpoint);

            let result_row = interpolate(
                series,
                at_time = sample_time,
                decision = cutoff,
                max_age = 5 seconds,
                lookahead = 6 seconds,
            )?;

            return result_row.value;
        }}

        func carried(pos source: view Quotes, pos sample_time: Instant) -> rational?
        {{
            let grid = items<Instant>([sample_time]);
            let series = source.map(midpoint);

            for row in resample(series, grid = grid, max_age = 5 seconds)
            {{
                return row.value;
            }}

            return -1;
        }}
    "#
    ));

    let bag = w.diagnostics(1, &|| false).unwrap();

    assert!(!bag.has_errors(), "{bag:?}");

    let index = w.index(&|| false).unwrap();
    let symbol = index.resolve("research.history", "Market").unwrap();
    let decl = index.node(&symbol).unwrap().child(K::Data).unwrap();

    let source =
        millrace_binder::data::bind(&index, "research.history", decl, millrace_frontend::evaluate_constant).unwrap();

    let p = w.procedures("research.history", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;
    let mut vm = Machine::prepare(plan, Limits::default()).unwrap();

    let facts = [(10, 12, 0), (20, 21, 0), (20, 25, 1)]
        .into_iter()
        .map(|(event, t, revision)| Fact {
            key: Key { entity: 0, event, sequence: 42 },
            revision,
            available: Time::new(t, 0),
        })
        .collect();

    let columns = [vec![99, 109, 113], vec![101, 111, 115]]
        .into_iter()
        .enumerate()
        .map(|(i, coefficients)| Column {
            id: ColumnId(i as u64),
            ty: source.columns[i + 4].ty.clone(),
            values: Values::Decimal { coefficients, scale: 0 },
            nulls: None,
        })
        .collect();

    let snapshot = Snapshot::prepare(Source(4), [0; 32], facts, columns, &|| false).unwrap();
    let delivery = |_, f: Fact| Some(f.available);
    let value = |v: i64| Data::Num(Number::Ratio(v.into()));

    for (name, sample_time, cutoff, outer, want) in [
        ("carried", 11, 0, 30, None),
        ("carried", 15, 0, 30, Some(100)),
        ("carried", 16, 0, 30, None),
        ("carried", 21, 0, 30, Some(110)),
        ("rebuilt", 15, 20, 30, None),
        ("rebuilt", 15, 21, 30, Some(105)),
        ("rebuilt", 15, 25, 22, Some(105)),
        ("rebuilt", 15, 25, 30, Some(107)),
        ("rebuilt", 20, 25, 30, Some(114)),
        ("rebuilt", 14, 25, 30, None),
        ("rebuilt", 16, 25, 30, None),
    ] {
        let entry = plan
            .routines
            .iter()
            .position(|f| f.name.as_ref() == format!("research.history.{name}"))
            .unwrap();

        let mut reader = Reader::new(&source, &snapshot, &delivery, 0, 1.into(), Time::new(outer, 0)).unwrap();
        let args = [reader.argument(), value(sample_time), value(cutoff)];

        let actual = vm
            .evaluate_with_views(
                entry,
                &args[..if name == "carried" {
                    2
                } else {
                    3
                }],
                Some(&mut reader),
            )
            .unwrap();

        assert_eq!(
            actual,
            want.map_or(Data::Absent, value),
            "{name} {sample_time} {cutoff} {outer}"
        );
    }
}
