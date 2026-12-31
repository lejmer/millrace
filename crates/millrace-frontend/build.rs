//! Bootstrap the bundled library with the host compiler's frontend passes.
//! All outputs stay in Cargo's profile and target specific build directory.
#[path = "../../tools/library/sources.rs"]
mod sources;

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

    let files = sources::discover(Path::new(ROOT)).unwrap();

    assert!(!files.is_empty(), "missing standard library");

    let mut known = std::collections::BTreeSet::new();
    let mut modules = Vec::with_capacity(files.len());

    for (i, relative) in files.into_iter().enumerate() {
        let path = Path::new(ROOT).join(&relative);
        let stem = relative.with_extension("");
        let parts: Vec<_> = stem.iter().map(|part| part.to_str().unwrap()).collect();

        for part in &parts {
            assert!(
                part.starts_with(|c: char| c.is_ascii_alphabetic())
                    && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "invalid library path {relative:?}"
            );
        }

        let name = parts.join("/");
        let module = format!("std.{}", parts.join("."));
        let text = fs::read_to_string(&path).unwrap();
        let file = u64::try_from(i).unwrap();
        let source = SourceSnapshot::new(SourceRevision { file, revision: 0 }, module.as_str(), text).unwrap();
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
            check_library(&module, &parsed.tree, &mut known);

            let blocks = parsed.tree.blocks().iter().map(|(_, b)| b).collect::<Vec<_>>();
            let bytes = bincode::DefaultOptions::new().serialize(&blocks).unwrap();

            fs::write(out.join(format!("{module}.syntax")), bytes).unwrap();
            write!(image, "include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{module}.syntax\"))").unwrap();
        } else {
            // Keep the checker available to render errors against the original file.
            image.push_str("&[]");
        }

        let tree = parsed.diagnostics.is_empty().then_some(parsed.tree);

        modules.push((module, name, image, tree));
    }

    let trees = modules.iter().filter_map(|(_, _, _, tree)| tree.clone());
    let index = Index::build(trees, &|| false).unwrap();
    let mut code = format!("pub(super) static MODULES: [Library; {}] = [\n", modules.len());

    for (module, name, image, tree) in modules {
        let routines = tree.and_then(|tree| compile(&out, &module, tree));

        let procedures = if routines.is_some() {
            "Linked"
        } else if clean_procedures(&index, &module) {
            "Validated"
        } else {
            "Workspace"
        };

        writeln!(
            code,
            r#"Library {{
            compiled: CompiledModule {{
                module: {module:?},
                source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/{ROOT}/{name}.mr")),
                routines: &[{entries}],
            }},
            procedures: Procedures::{procedures},
            image: {image},
            blocks: OnceLock::new(),
        }},"#,
            entries = routines.as_deref().unwrap_or_default(),
        )
        .unwrap();
    }

    for declaration in millrace_symbols::known::DECLARATIONS {
        if let Some(module) = declaration.module {
            assert!(
                known.contains(&(module, declaration.name)),
                "missing compiler-known declaration {module}.{}",
                declaration.name
            );
        }
    }

    code.push_str("];");
    fs::write(out.join("stdlib.rs"), code).unwrap();
}

/// Imported bodies can be checked against the complete bundled library even
/// when their typed IR cannot be relocated. Keep warnings and constant
/// evaluation in the workspace so their diagnostics have the right file IDs.
fn clean_procedures(index: &Index, module: &str) -> bool {
    if !index.diagnostics.is_empty() || !index.modules.contains_key(module) {
        return false;
    }

    let roots = module_roots(index, module);

    if roots
        .iter()
        .any(|id| index.node(id).is_some_and(|n| n.kind() == Kind::Constant))
    {
        return false;
    }

    let Ok(ir) = bind_routines(index, &roots) else {
        return false;
    };

    millrace_compilation::procedure::compile_routines(&ir)
        .is_ok_and(|plan| millrace_type_checker::routine::collection_warnings(&plan).is_empty())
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
                        | Kind::Mapping
                        | Kind::Dataset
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

    let plan = millrace_compilation::procedure::compile_routines(&ir).ok()?;

    if !millrace_type_checker::routine::collection_warnings(&plan).is_empty() {
        return None;
    }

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

/// Check only the parts of the public interface used for compiler storage
/// or dispatch. Private helpers, comments and method bodies are immaterial.
fn check_library(
    module: &str,
    tree: &SyntaxTree,
    found: &mut std::collections::BTreeSet<(&'static str, &'static str)>,
) {
    use millrace_symbols::known::{DECLARATIONS, Shape};
    use millrace_syntax::TokenKind;

    for spec in DECLARATIONS {
        let Some(owner) = spec.module.filter(|&name| name == module) else {
            continue;
        };

        let kind = match spec.shape {
            Shape::Nominal => Kind::Nominal,
            Shape::Point => Kind::Point,
            Shape::Dimension => Kind::Dimension,
            Shape::Quantity => Kind::Quantity,
            Shape::Unit => Kind::Unit,
            Shape::Enum => Kind::Enum,
            Shape::Opaque => Kind::Opaque,
            Shape::Dataset => Kind::Dataset,
            _ => panic!("invalid library kind for {module}.{}", spec.name),
        };

        for root in tree.roots() {
            if root.parts().next().and_then(|n| n.token_kind()) != Some(TokenKind::Export) {
                continue;
            }

            let Some(decl) = root.child(kind).filter(|n| n.name().is_some_and(|id| id.text() == spec.name)) else {
                continue;
            };

            assert!(found.insert((owner, spec.name)), "duplicate {module}.{}", spec.name);

            let mut signature = String::new();

            for node in decl.parts().filter(|n| {
                matches!(
                    n.kind(),
                    Kind::GenericList
                        | Kind::Path
                        | Kind::Integer
                        | Kind::Type
                        | Kind::Field
                        | Kind::Variant
                        | Kind::DataRole
                )
            }) {
                let word = |c: char| c.is_alphanumeric() || c == '_';

                if signature.ends_with('>') {
                    signature.push(' ');
                }

                for token in node.significant() {
                    if signature.ends_with(word) && token.text().starts_with(word) {
                        signature.push(' ');
                    }

                    signature.push_str(token.text());
                }
            }

            assert_eq!(signature, spec.signature, "invalid layout of {module}.{}", spec.name);
        }
    }
}
