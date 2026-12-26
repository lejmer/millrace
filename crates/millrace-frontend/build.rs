//! Bootstrap the bundled library with the host compiler's frontend passes.
//! All outputs stay in Cargo's profile and target specific build directory.
use bincode::Options;
use millrace_binder::{
    Index,
    routine::{bind_routines, module_roots},
};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_syntax::{Kind, SyntaxTree};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

const ROOT: &str = "../../stdlib/std";

fn main() {
    println!("cargo:rerun-if-changed={ROOT}");

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let mut files: Vec<_> = fs::read_dir(ROOT)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "mr"))
        .collect();

    files.sort();
    assert!(!files.is_empty(), "missing standard library");

    let mut code = format!("static MODULES: [Library; {}] = [\n", files.len());

    for path in files {
        let name = path.file_stem().unwrap().to_str().unwrap();

        assert!(
            name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "invalid library filename {name}"
        );

        let module = format!("std.{name}");
        let text = fs::read_to_string(&path).unwrap();
        let source = SourceSnapshot::new(SourceRevision { file: 0, revision: 0 }, module.as_str(), text).unwrap();
        let parsed = millrace_parser::parse(source, &|| false).unwrap();
        let mut image = String::new();

        if !parsed.diagnostics.has_errors() {
            let declared: String = parsed
                .tree
                .roots()
                .next()
                .unwrap()
                .child(Kind::Path)
                .unwrap()
                .significant()
                .map(|t| t.text())
                .collect();

            assert_eq!(declared, module, "module must match its library filename");

            let blocks = parsed.tree.blocks().iter().map(|(_, b)| b).collect::<Vec<_>>();
            let bytes = bincode::DefaultOptions::new().serialize(&blocks).unwrap();

            fs::write(out.join(format!("{module}.syntax")), bytes).unwrap();
            write!(image, "include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{module}.syntax\"))").unwrap();
        } else {
            // Keep the checker available to render errors against the original file.
            image.push_str("&[]");
        }

        let routines = if parsed.diagnostics.has_errors() {
            None
        } else {
            compile(&out, &module, parsed.tree)
        };

        writeln!(
            code,
            r#"Library {{
            compiled: CompiledModule {{
                module: {module:?},
                source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/{ROOT}/{name}.mr")),
                routines: &[{entries}],
            }},
            checked: {checked},
            image: {image},
            blocks: OnceLock::new(),
        }},"#,
            entries = routines.as_deref().unwrap_or_default(),
            checked = routines.is_some()
        )
        .unwrap();
    }

    code.push_str("];");
    fs::write(out.join("stdlib.rs"), code).unwrap();
}

/// Only closed modules can be linked without pinning another module's revision.
/// Leave dependent modules, constants and executable model checks to the workspace.
fn compile(out: &Path, module: &str, tree: SyntaxTree) -> Option<String> {
    if tree.roots().any(|r| {
        r.kind() == Kind::Import
            || r.parts().any(|d| {
                matches!(
                    d.kind(),
                    Kind::Constant
                        | Kind::Model
                        | Kind::Mechanism
                        | Kind::Actor
                        | Kind::Scenario
                        | Kind::Experiment
                        | Kind::Hypothesis
                        | Kind::Query
                )
            })
    }) {
        return None;
    }

    let index = Index::build([tree], &|| false).unwrap();

    if index.diagnostics.has_errors() || !index.modules.contains_key(module) {
        return None;
    }

    let roots = module_roots(&index, module);
    let ir = bind_routines(&index, &roots).ok()?;

    millrace_type_checker::routine::check(&ir, |_| {}).ok()?;

    // A concrete body that introduces a generic specialisation needs its
    // instantiation environment. Do not treat that entry as a public symbol.
    if ir.entries.len() != roots.len() {
        return None;
    }

    let mut entries = String::new();

    for (i, (id, body)) in roots.iter().zip(ir.entries).enumerate() {
        let bytes = bincode::DefaultOptions::new().serialize(&body).unwrap();

        fs::write(out.join(format!("{module}.{i}.ir")), bytes).unwrap();

        writeln!(
            entries,
            r#"({:?}, include_bytes!(concat!(env!("OUT_DIR"), "/{module}.{i}.ir"))),"#,
            id.name
        )
        .unwrap();
    }

    Some(entries)
}
