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

fn hover_at(workspace: &Workspace, file: u64, needle: &str) -> String {
    let source = workspace.source(file).unwrap();
    let offset = source.text().rfind(needle).unwrap();
    let parsed = workspace.parse(file, &|| false).unwrap().unwrap();
    let site = parsed.tree.token_at(offset).unwrap().span();
    let target = workspace.index(&|| false).unwrap().definition(site).expect(needle);

    workspace.hover(target, &|| false).expect(needle)
}

#[test]
fn documentation_follows_declarations_across_modules_and_shadowing() {
    let library = r#"/// Market data.
module prices;

/// A quote in öre.
///
///   One unit per tick.
export type Quote
{
    /// Last trade.
    price: int;

    /// Adds the fee.
    func adjusted(
        /// Fee per trade.
        fee: int,
    ) -> int
    {
        /// Full cost.
        let cost = self.price + fee;

        return cost;
    }
}

/// A different symbol.
export func price() -> int = 0;

export enum Side
{
    /// Buy side.
    Bid;
    Ask;
}
"#;

    let client = r#"module client;

using prices;

func read(quote: Quote) -> int
    = quote.price;

func create() -> Quote
    = Quote { price = 3 };

func adjusted(quote: Quote) -> int
    = quote.adjusted(fee = 2);

func direction() -> Side
    = Side.Bid;
"#;

    for newline in ["\n", "\r\n"] {
        let w = files(&[&library.replace('\n', newline), client]);

        for (file, needle, expected) in [
            (0, "prices;", "module prices\n\nMarket data."),
            (0, "price()", "function price() -> int\n\nA different symbol."),
            (0, "price +", "field price: int\n\nLast trade."),
            (0, "fee;", "parameter fee: int\n\nFee per trade."),
            (0, "cost;", "local cost\n\nFull cost."),
            (1, "Quote)", "type Quote\n\nA quote in öre.\n\n  One unit per tick."),
            (1, "price;", "field price: int\n\nLast trade."),
            (1, "price =", "field price: int\n\nLast trade."),
            (1, "fee =", "parameter fee: int\n\nFee per trade."),
            (1, "Bid;", "variant Bid\n\nBuy side."),
        ] {
            assert_eq!(hover_at(&w, file, needle), expected, "{needle}");
        }

        let method = hover_at(&w, 1, "adjusted(fee");

        assert!(method.ends_with("\n\nAdds the fee."));
        assert!(!method.contains("Fee per trade."));
    }
}

#[test]
fn documentation_never_drifts_between_declarations_or_revisions() {
    let source = r#"module docs;

model Book
{
    /// Orphaned.

    in x: int; /// Trailing.
    in y: int;

    /// Detached.
    // Ordinary.
    in z: int;

    /// Total.
    out total: int = x + y + z;
}
"#;

    let w = files(&[source]);

    for name in ["x:", "y:", "z:"] {
        assert!(!hover_at(&w, 0, name).contains('\n'));
    }

    let next = w.update(doc(0, 2, &source.replace("/// Total.", "// Removed."))).unwrap();

    assert_eq!(hover_at(&next, 0, "total:"), "output total: int");
    assert_eq!(hover_at(&w, 0, "total:"), "output total: int\n\nTotal.");
}

#[test]
fn documentation_distinguishes_outputs_and_inputs_from_other_names() {
    let source = r#"module energy;

/// Price feed.
dataset Prices: Price
{
    /// Publication sequence.
    key sequence: int;
}

model Plant
{
    /// Grid limit.
    in limit: int;

    /// Net load.
    def load = limit - 1;

    /// The published result.
    out load: int;
}

scenario Replay
{
    /// Physical source.
    data prices: Prices = Csv("prices.csv")
    {
        value: "spot";
    }
}
"#;

    let w = files(&[source]);

    for (needle, documentation) in [
        ("Prices:", "Price feed."),
        ("sequence:", "Publication sequence."),
        ("limit -", "Grid limit."),
        ("load =", "Net load."),
        ("load:", "The published result."),
        ("prices:", "Physical source."),
    ] {
        assert!(hover_at(&w, 0, needle).ends_with(documentation), "{needle}");
    }
}
