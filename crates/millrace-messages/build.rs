//! Embed Fluent catalogues and check the named argument contract at build time.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use unic_langid::LanguageIdentifier;

type Arguments = BTreeSet<String>;
type Schema = BTreeMap<String, Arguments>;

fn arguments(pattern: &Pattern<&str>, names: &mut Arguments) {
    for element in &pattern.elements {
        let PatternElement::Placeable { expression } = element else {
            continue;
        };

        let value = match expression {
            Expression::Inline(value) => value,
            Expression::Select { selector, variants } => {
                for variant in variants {
                    arguments(&variant.value, names);
                }

                selector
            }
        };

        match value {
            InlineExpression::VariableReference { id } => {
                names.insert(id.name.to_owned());
            }
            InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {}
            _ => panic!("only named arguments, literals and selectors are supported: {value:?}"),
        }
    }
}

fn catalogue(dir: &Path) -> (String, Schema) {
    let mut schema = Schema::new();
    let mut source = String::new();

    for path in children(dir).filter(|p| p.extension().is_some_and(|s| s == "ftl")) {
        let text = fs::read_to_string(&path).unwrap();

        let resource = fluent_syntax::parser::parse(text.as_str())
            .unwrap_or_else(|(_, errors)| panic!("{}: {errors:?}", path.display()));

        for entry in resource.body {
            let item = match entry {
                Entry::Message(item) => item,
                Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => continue,
                _ => panic!("{}: expected a standalone message", path.display()),
            };

            let key = item.id.name;

            assert!(item.attributes.is_empty(), "{}: unexpected attributes on {key}", path.display());

            let mut names = Arguments::new();

            arguments(item.value.as_ref().expect("message must have a value"), &mut names);

            assert!(
                schema.insert(key.into(), names).is_none(),
                "{}: duplicate {key}",
                path.display()
            );
        }

        source.push_str(&text);
        source.push_str("\n\n");
    }

    assert!(!schema.is_empty(), "{}: empty catalogue", dir.display());

    (source, schema)
}

fn children(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();

    paths.sort();

    paths.into_iter()
}

fn main() {
    println!("cargo:rerun-if-changed=locales");

    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut locales = BTreeMap::new();

    for dir in children(Path::new("locales")).filter(|p| p.is_dir()) {
        let tag = dir.file_name().unwrap().to_str().unwrap();
        let id: LanguageIdentifier = tag.parse().expect("invalid locale directory");

        assert_eq!(tag, id.to_string(), "use canonical locale directory names");

        let (source, schema) = catalogue(&dir);

        fs::write(out.join(format!("{tag}.ftl")), source).unwrap();
        locales.insert(tag.to_owned(), schema);
    }

    let english = &locales["en"];
    let mut generated = format!("static CATALOGUES: [Catalogue; {}] = [\n", locales.len());

    for (tag, schema) in &locales {
        for (key, names) in schema {
            let expected = english.get(key).unwrap_or_else(|| panic!("{tag}: unknown message {key}"));

            assert_eq!(expected, names, "{tag}: argument mismatch for {key}");
        }

        // A new compiler message can ship while translations catch up.
        let missing: Vec<_> = english.keys().filter(|key| !schema.contains_key(*key)).collect();

        if !missing.is_empty() {
            println!("cargo:warning={tag}: {} untranslated messages: {missing:?}", missing.len());
        }

        writeln!(generated, "Catalogue::new({tag:?}, include_str!(\"{tag}.ftl\")),").unwrap();
    }

    generated.push_str("];\nstatic CLIENT_KEYS: &[&str] = &[\n");

    for (key, args) in english {
        if args.is_empty() && (key.starts_with("ui-") || key.starts_with("studio-")) {
            writeln!(generated, "{key:?},").unwrap();
        }
    }

    generated.push_str("];\nmessages! {\n");

    for (key, args) in english {
        // Fluent identifiers are ASCII. Rust checks the resulting names and all call sites.
        let mut variant = String::new();

        for part in key.split('-') {
            let mut chars = part.chars();

            variant.push(chars.next().expect("empty message name component").to_ascii_uppercase());
            variant.push_str(chars.as_str());
        }

        // Client-only labels have no typed Rust call sites.
        if key.starts_with("studio-") {
            assert!(args.is_empty(), "client labels must be self-contained");
            continue;
        }

        write!(generated, "{variant} {key:?}").unwrap();

        if !args.is_empty() {
            write!(generated, " {{ {} }}", args.iter().cloned().collect::<Vec<_>>().join(", ")).unwrap();
        }

        generated.push_str(",\n");
    }

    generated.push_str("}\n");

    fs::write(out.join("catalogues.rs"), generated).unwrap();
}
