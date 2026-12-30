//! Generate typed compiler-known lookups from a manifest. Cargo owns the
//! generated file, so a dirty or missing output never needs a manual xtask.
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::PathBuf;
use std::{env, fs};

fn identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic()) && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn main() {
    println!("cargo::rerun-if-changed=catalog/manifest");

    let manifest = include_str!("catalog/manifest");
    let mut source = String::new();

    for path in manifest.lines().filter(|s| !s.is_empty()) {
        assert!(path.ends_with(".mrdef") && !path.contains(['/', '\\']));
        println!("cargo::rerun-if-changed=catalog/{path}");
        source.push_str(&fs::read_to_string(format!("catalog/{path}")).unwrap());
        source.push('\n');
    }

    let code = generate(&source);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    fs::write(out.join("catalog.rs"), code).unwrap();
}

fn generate(source: &str) -> String {
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut methods = BTreeSet::new();
    let mut operations = BTreeSet::new();
    let mut constants = String::new();
    let mut providers = String::new();
    let mut builtin_types = Vec::new();
    let mut declarations = String::new();
    let mut arms = String::new();

    for line in source.lines().map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('#')) {
        let words: Vec<_> = line.split_ascii_whitespace().collect();

        match words.as_slice() {
            [
                provider @ ("ambient" | "library"),
                id,
                shape,
                path,
                signature @ ..,
            ] => {
                assert!(identifier(id) && identifier(shape) && path.split('.').all(identifier), "{line}");
                assert!(names.insert(*path) && ids.insert(*id), "duplicate declaration {line}");

                let (module, name) = match path.rsplit_once('.') {
                    Some((m, n)) if *provider == "library" && m.starts_with("std.") => (Some(m), n),
                    None if *provider == "ambient" => (None, *path),
                    _ => panic!("invalid scope {line}"),
                };

                writeln!(constants, "pub const {id}: &str = {path:?};").unwrap();

                if let Some(module) = module {
                    writeln!(providers, "pub const {id}: &str = {module:?};").unwrap();
                } else if matches!(*shape, "Scalar" | "Aggregate") {
                    builtin_types.push(format!("names::{id}"));
                }

                writeln!(
                    declarations,
                    "Declaration {{ module:{module:?}, name:{name:?}, shape: Shape::{shape}, signature:{:?} }},",
                    signature.join(" ")
                )
                .unwrap();
            }
            ["method", op, receiver, name, scope, params @ ..] => {
                assert!(identifier(op) && identifier(name) && ids.contains(receiver), "{line}");

                assert!(
                    operations.insert(*op) && methods.insert((*receiver, *name)),
                    "duplicate method {line}"
                );

                let guard = if *scope == "public" {
                    String::new()
                } else {
                    assert!(scope.starts_with("std.") && scope.split('.').all(identifier), "{line}");

                    format!(" if module == {scope:?}")
                };

                let mut labels = BTreeSet::new();
                let mut named = false;

                let params: Vec<_> = params
                    .iter()
                    .map(|p| {
                        let positional = p.starts_with('+');
                        let label = p.strip_prefix('+').unwrap_or(p);

                        assert!(identifier(label) && labels.insert(label) && !(named && positional), "{line}");
                        named |= !positional;

                        (label, positional)
                    })
                    .collect();

                writeln!(arms,"(names::{receiver},{name:?}){guard} => Method {{ operation:Operation::{op}, parameters:&{params:?} }},").unwrap();
            }
            _ => panic!("invalid catalogue entry {line}"),
        }
    }

    assert!(!declarations.is_empty() && !operations.is_empty());

    let variants = operations.into_iter().collect::<Vec<_>>().join(",");
    let builtin_types = builtin_types.join(" | ");

    format!(
        "pub mod names {{ {constants} }}
        /// Declaring modules keyed by the same identifiers as the qualified names.
        pub mod providers {{ {providers} }}
        pub static DECLARATIONS:&[Declaration]=&[{declarations}];
        pub fn is_builtin_type(name: &str) -> bool {{
            matches!(name, {builtin_types})
        }}
        #[derive(Debug,Clone,Copy,PartialEq,Eq)]
        pub enum Operation {{ {variants} }}
        pub fn method(receiver:&str,name:&str,module:&str)->Option<Method> {{
            Some(match (receiver,name) {{
                {arms}
                _=>return None,
            }})
        }}"
    )
}
