use millrace_syntax::{Kind, SyntaxTree};

/// Reindent complete lines. Preserve token separation inside lines, comment
/// payloads, relative continuation indentation and the original newline style.
pub fn format_tree(tree: &SyntaxTree) -> String {
    let source = tree.source().text();
    let mut tokens = tree.tokens().filter(|t| t.kind() != Kind::Space).peekable();
    let mut out = String::with_capacity(source.len());
    let (mut depth, mut offset) = (0usize, 0);
    let mut continuation = false;
    for line in source.split_inclusive('\n') {
        let end = offset + line.len();
        let indent = depth;
        let mut first = None;
        let mut last = None;
        let mut preserve = false;
        while let Some(t) = tokens.next_if(|t| t.range().start < end) {
            let text = t.text();
            first.get_or_insert(text);
            if matches!(t.kind(), Kind::Missing | Kind::Invalid) {
                preserve = true
            }
            if t.kind() != Kind::Comment {
                last = Some(text)
            }
            match text {
                "{" => depth += 1,
                "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if preserve {
            out.push_str(line)
        } else {
            let body = line.trim_start_matches([' ', '\t']);
            if !matches!(body, "" | "\n" | "\r\n") {
                let extra = continuation && !matches!(first, Some("{" | "}"));
                let level =
                    indent.saturating_sub(usize::from(first == Some("}"))) + usize::from(extra);
                for _ in 0..level {
                    out.push_str("    ")
                }
            }
            out.push_str(body)
        }
        if let Some(t) = last {
            continuation = !matches!(t, "{" | "}" | ";")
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
    fn stable() {
        for s in [
            include_str!("../../../docs/language/examples/rebalancing.mr"),
            "module a;\r\n model B {\r\n // 😀  \r\n def x = (1 + 2)*3;\r\n def y = ;\r\n}\r\n",
        ] {
            let tree = |s: &str| {
                parse(
                    SourceSnapshot::new(
                        SourceRevision {
                            file: 0,
                            revision: 0,
                        },
                        "m",
                        s,
                    )
                    .unwrap(),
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
