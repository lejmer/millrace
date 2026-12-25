use millrace_parser::{Parsed, parse, reparse};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_syntax::Kind;
use std::path::Path;
fn doc(s: &str, r: u32) -> SourceSnapshot {
    SourceSnapshot::new(
        SourceRevision {
            file: 1,
            revision: r,
        },
        "test",
        s,
    )
    .unwrap()
}
fn read(s: &str) -> Parsed {
    let p = parse(doc(s, 1), &|| false).unwrap();
    assert_eq!(p.tree.tokens().map(|t| t.text()).collect::<String>(), s);
    p
}
#[test]
fn edition_one() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language");
    for e in std::fs::read_dir(dir.join("examples")).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|e| e != "mr") {
            continue;
        }
        let s = std::fs::read_to_string(&path).unwrap();
        let p = read(&s);
        assert!(
            p.diagnostics.is_empty(),
            "{path:?} {:?}",
            p.diagnostics.iter().take(6).collect::<Vec<_>>()
        )
    }
    for s in include_str!("../../../docs/language/invalid.txt")
        .lines()
        .filter(|s| !s.is_empty())
    {
        assert!(read(s).diagnostics.has_errors(), "{s}");
    }
    for (s, fence) in [
        (
            include_str!("../../../docs/language/conformance.md"),
            "```mr",
        ),
        (include_str!("../../../docs/language/arrays.md"), "```mr"),
        (include_str!("../../../docs/design/syntax.md"), "```text"),
    ] {
        for block in s
            .split(fence)
            .skip(1)
            .map(|p| p.split("```").next().unwrap())
        {
            let mut items = vec![block.to_string()];
            if fence.ends_with("text") {
                items.push(format!("module m; {block}"));
                items.push(format!("module m; model M {{ {block} }}"));
            }
            assert!(
                items.iter().any(|text| read(text).diagnostics.is_empty()),
                "{block}"
            )
        }
    }
}
#[test]
fn edits_match_full_rebuild() {
    let s = "module m; export using a.{b};\n// 😀\nconst x: int = -2^3; model M { def a = x; out y: int = a; } \n";
    let old = read(s);
    assert!(old.diagnostics.is_empty());
    for (i, c) in s.char_indices() {
        for edit in ["", "/*", ";", " ", "using a;", "a", "//", "\n", "😀"] {
            let mut text = s.to_string();
            text.replace_range(i..i + c.len_utf8(), edit);
            let doc = doc(&text, 2);
            let new = reparse(doc.clone(), Some(&old), &|| false).unwrap();
            let cold = parse(doc, &|| false).unwrap();
            assert_eq!(new.tree.blocks(), cold.tree.blocks(), "{text}");
            assert!(new.diagnostics.iter().eq(cold.diagnostics.iter()), "{text}");
        }
    }
}
#[test]
fn nesting_limit_and_recovery() {
    let p = read(&format!(
        "module m; const x: int = {}0{}; const a: int = ; const b: int = 1;",
        "(".repeat(300),
        ")".repeat(300)
    ));
    assert!(p.diagnostics.iter().len() > 1);
    assert!(p.tree.roots().any(|r| {
        r.descendants()
            .any(|n| n.kind() == Kind::Constant && n.name().map(|n| n.text()) == Some("b"))
    }));
}

#[test]
fn precise_kinds_survive_green_storage() {
    use millrace_syntax::TokenKind as T;
    let p = read("module m; model M { in initial: int; institutional premise Ok = initial >= 1; }");
    assert!(p.diagnostics.is_empty());
    let tokens: Vec<_> = p
        .tree
        .tokens()
        .filter(|n| !n.kind().trivia())
        .map(|n| n.token_kind().unwrap())
        .collect();
    assert_eq!(
        tokens,
        [
            T::Module,
            T::Identifier,
            T::Semicolon,
            T::Model,
            T::Identifier,
            T::LeftBrace,
            T::In,
            T::Initial,
            T::Colon,
            T::Identifier,
            T::Semicolon,
            T::Institutional,
            T::Premise,
            T::Identifier,
            T::Assign,
            T::Initial,
            T::GreaterEqual,
            T::One,
            T::Semicolon,
            T::RightBrace
        ]
    );
    assert_eq!(p.stats.scanned, p.tree.source().text().len());
    assert!(
        p.tree
            .tokens()
            .filter(|t| t.token_kind() == Some(T::Initial))
            .all(|t| t.kind() == Kind::Identifier)
    );
}
