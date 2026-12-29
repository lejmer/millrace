//! Repository conventions for shipped Millrace source. These checks do
//! not affect the grammar or diagnostics of a user's own program.
#[path = "../../../tools/library/sources.rs"]
mod sources;

use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_syntax::Kind;
use std::path::Path;

fn snake_case(name: &str) -> bool {
    name.split('_')
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn check_name(kind: Kind, name: &str, file: &Path) {
    if name.ends_with("Model") {
        assert_eq!(kind, Kind::Model, "{file:?}: {name} suggests a model declaration");
    }

    match kind {
        Kind::Function | Kind::Predicate | Kind::Method | Kind::Field | Kind::Constant | Kind::TextConstant => {
            assert!(snake_case(name), "{file:?}: use snake_case for {name}");
        }
        // Aliases take the spelling convention of their target.
        Kind::Alias => {}
        _ => {
            assert!(
                name.starts_with(|c: char| c.is_ascii_uppercase()) && !name.contains('_'),
                "{file:?}: use PascalCase for {name}",
            );
        }
    }
}

#[test]
fn library_and_example_declarations_follow_the_naming_guide() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    for directory in ["stdlib/std", "docs/language/examples", "examples"] {
        let dir = root.join(directory);

        for file in sources::discover(&dir).unwrap() {
            let text = std::fs::read_to_string(dir.join(&file)).unwrap();

            let source =
                SourceSnapshot::new(SourceRevision { file: 0, revision: 0 }, file.to_str().unwrap(), text).unwrap();

            let parsed = millrace_parser::parse(source, &|| false).unwrap();

            assert!(!parsed.diagnostics.has_errors(), "{file:?}: {:?}", parsed.diagnostics);

            let header = parsed.tree.roots().next().unwrap();
            let module = header.child(Kind::Path).unwrap();

            for part in module.parts().filter(|n| n.kind() == Kind::Identifier) {
                assert!(snake_case(part.text()), "{file:?}: use snake_case for {}", part.text());
            }

            for item in parsed.tree.roots().filter(|r| r.kind() == Kind::Declaration) {
                let declaration = item.parts().find(|n| !n.kind().token()).unwrap();
                let name = declaration.name().unwrap();

                check_name(declaration.kind(), name.text(), &file);

                for member in declaration.parts() {
                    if matches!(member.kind(), Kind::Method | Kind::Field | Kind::Variant) {
                        check_name(member.kind(), member.name().unwrap().text(), &file);
                    }
                }
            }
        }
    }
}
