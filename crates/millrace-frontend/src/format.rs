use millrace_syntax::{Kind, SyntaxTree, TokenKind};

/// Reindent complete lines. Preserve token separation inside lines, comment
/// payloads, relative continuation indentation and the original newline style.
pub fn format_tree(tree: &SyntaxTree) -> String {
    let source = tree.source().text();
    let mut tokens = tree.tokens().filter(|t| t.kind() != Kind::Space).peekable();
    let mut out = String::with_capacity(source.len());

    let (mut depth, mut offset) = (0usize, 0);

    let mut continuation = false;
    let mut lists = Vec::new();

    for line in source.split_inclusive('\n') {
        let end = offset + line.len();
        let indent = depth;
        let mut first = None;
        let mut line_level = indent + usize::from(continuation);
        let mut last = None;
        let mut preserve = false;

        while let Some(t) = tokens.next_if(|t| t.range().start < end) {
            let kind = t.token_kind();

            // The braces in a guarded contract belong to a continuation
            // of the signature. Closing them still leaves the body to come.
            let guard = matches!(kind, Some(TokenKind::LeftBrace | TokenKind::RightBrace))
                && t.parent().is_some_and(|node| node.kind() == Kind::Guard);

            if first.is_none() {
                let closing = matches!(kind, Some(TokenKind::RightParen | TokenKind::RightBracket));

                if let Some(&level) = lists.last() {
                    line_level = level + usize::from(!closing);
                }
            }

            first.get_or_insert((kind, guard));

            if matches!(t.kind(), Kind::Missing | Kind::Invalid) {
                preserve = true
            }

            if t.kind() != Kind::Comment {
                last = Some((kind, guard))
            }

            match kind {
                Some(TokenKind::LeftParen | TokenKind::LeftBracket) => lists.push(line_level),
                Some(TokenKind::RightParen | TokenKind::RightBracket) => {
                    lists.pop();
                }
                Some(TokenKind::LeftBrace) => depth += 1,
                Some(TokenKind::RightBrace) => depth = depth.saturating_sub(1),
                _ => {}
            }
        }

        if preserve {
            out.push_str(line)
        } else {
            let body = line.trim_start_matches([' ', '\t']);

            if !matches!(body, "" | "\n" | "\r\n") {
                let level = match first {
                    Some((Some(TokenKind::RightBrace), guard)) => indent.saturating_sub(1) + usize::from(guard),
                    Some((Some(TokenKind::LeftBrace), guard)) => indent + usize::from(guard),
                    _ => line_level,
                };

                for _ in 0..level {
                    out.push_str("    ")
                }
            }

            out.push_str(body)
        }

        if let Some((kind, guard)) = last {
            continuation = match kind {
                Some(TokenKind::Semicolon) => false,
                Some(TokenKind::LeftBrace | TokenKind::RightBrace) => guard,
                _ => true,
            };
        }

        offset = end;
    }

    out
}

#[cfg(test)]
mod tests {
    use super::format_tree;
    use millrace_parser::parse;
    use millrace_source::{SourceRevision, SourceSnapshot};

    #[test]
    fn contracts_align_with_the_definition() {
        let expected = "module m;
type Probability
    requires(value >= 0, value <= 1)
    = rational;
qty Count
    static requires(value > 0)
    = int;
model M
{
    in x: int;
    out checked: int
        requires(x >= 0)
        when(x > 0)
        {
            requires(x >= 1)
            ensures(result > 0)
        }
        = x;
    out raw: int
        when(true) { ensures(result == x) }
        = x;
}";

        let flat = expected.lines().map(str::trim_start).collect::<Vec<_>>().join("\n");

        for source in [flat.as_str(), expected] {
            let doc = SourceSnapshot::new(SourceRevision { file: 0, revision: 0 }, "m", source).unwrap();
            let parsed = parse(doc, &|| false).unwrap();

            assert!(!parsed.diagnostics.has_errors());
            assert_eq!(format_tree(&parsed.tree), expected);
        }
    }

    #[test]
    fn arguments_follow_their_opening_line() {
        let expected = "module m;

using std.probability.uniform;

actor Home
{
    sample savings: int =
        uniform_int(
            low = 500,
            high = 7500,
        ) independent;
}
";

        let flat = expected.replace("    ", "");
        let source = SourceSnapshot::new(SourceRevision { file: 0, revision: 0 }, "m", flat).unwrap();
        let parsed = parse(source, &|| false).unwrap();

        assert!(!parsed.diagnostics.has_errors());
        assert_eq!(format_tree(&parsed.tree), expected);
    }

    #[test]
    fn stable() {
        for s in [
            include_str!("../../../docs/language/examples/rebalancing.mr"),
            "module a;\r\n model B {\r\n // 😀  \r\n def x = (1 + 2)*3;\r\n def y = ;\r\n}\r\n",
        ] {
            let tree = |s: &str| {
                parse(
                    SourceSnapshot::new(SourceRevision { file: 0, revision: 0 }, "m", s).unwrap(),
                    &|| false,
                )
                .unwrap()
                .tree
            };

            let a = tree(s);
            let f = format_tree(&a);
            let b = tree(&f);

            assert_eq!(format_tree(&b), f);

            assert!(
                a.tokens()
                    .filter(|n| n.kind() != millrace_syntax::Kind::Space)
                    .map(|n| n.text())
                    .eq(b
                        .tokens()
                        .filter(|n| n.kind() != millrace_syntax::Kind::Space)
                        .map(|n| n.text()))
            );
        }
    }
}
