use millrace_binder::routine::bind_routines;
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};

fn source(file: u64, revision: u64, text: &str) -> SourceSnapshot {
    SourceSnapshot::new(SourceRevision { file, revision }, "explicit.mr", text).unwrap()
}

#[test]
fn shared_images_match_cold_parses_and_keep_workspace_locations() {
    let a = Workspace::standard();
    let b = Workspace::default().with_standard_library(19).unwrap();
    let ai = a.index(&|| false).unwrap();
    let bi = b.index(&|| false).unwrap();

    for module in [
        "std.time.calendar",
        "std.finance",
        "std.iteration",
        "std.random",
        "std.time",
        "std.transforms.fourier",
    ] {
        assert!(ai.precompiled(module) && bi.precompiled(module));
    }

    for module in ai.modules.keys() {
        let first = ai.tree(module).unwrap();
        let other = bi.tree(module).unwrap();
        let id = first.source().revision().file;
        let parsed = a.parse(id, &|| false).unwrap().unwrap();
        let cold = millrace_parser::parse(first.source().clone(), &|| false).unwrap();

        assert_ne!(id, other.source().revision().file);
        assert!(parsed.diagnostics.is_empty());
        assert_eq!(parsed.stats.scanned, 0);
        assert_eq!(parsed.stats.reused, first.blocks().len());
        assert_eq!(first.blocks(), cold.tree.blocks());
        assert!(first.blocks().iter().zip(other.blocks()).all(|(a, b)| a.1.ptr_eq(&b.1)));
    }
}

#[test]
fn precompiled_and_source_routines_have_the_same_reachable_ir() {
    let text = "module client;

using std.probability.bernoulli;
using std.probability.normal;
using std.probability.pareto;

const x: bool = bernoulli(p = 0.4, u = 0.2);
const y: real = normal(mean = 1.0, deviation = 3.0, u = 0.5, v = 0.9);
const z: real = pareto(scale = 2.0, shape = 4.0, u = 0.2);
";

    let w = Workspace::default().update(source(0, 0, text)).unwrap();
    let embedded = w.with_standard_library(0).unwrap();
    let index = embedded.index(&|| false).unwrap();
    let library = index.tree("std.random").unwrap().source();
    let authored = w.update(library.clone()).unwrap().with_standard_library(0).unwrap();
    let other = authored.index(&|| false).unwrap();

    assert!(index.precompiled("std.random"));
    assert!(!other.precompiled("std.random"));

    for name in ["x", "y", "z"] {
        let root = index.resolve("client", name).unwrap();
        let roots = [root];
        let linked = bind_routines(&index, &roots).unwrap();
        let direct = bind_routines(&other, &roots).unwrap();

        assert_eq!(linked.entries.len(), direct.entries.len());
        assert!(linked.entries.len() < 6);

        for (a, b) in linked.entries.iter().zip(&direct.entries) {
            assert_eq!(bincode::serialize(a).unwrap(), bincode::serialize(b).unwrap());
        }

        assert_eq!(
            embedded.evaluate("client", name).unwrap().to_string(),
            authored.evaluate("client", name).unwrap().to_string()
        );
    }
}

#[test]
fn opening_a_standard_source_after_the_bundle_selects_its_own_file() {
    let standard = Workspace::standard();
    let index = standard.index(&|| false).unwrap();

    for (id, library) in standard.files() {
        let name = index.module_for(id).unwrap();
        let open = standard.update(source(1, 0, library.text())).unwrap();
        let selected = open.index(&|| false).unwrap();

        assert_eq!(selected.module_for(1), Some(name));
        assert_eq!(selected.module_for(id), None);
        assert!(!selected.precompiled(name));
        assert!(!open.diagnostics(1, &|| false).unwrap().has_errors(), "{name}");
    }
}

#[test]
fn broken_local_bodies_stay_visible_until_the_module_changes_or_closes() {
    let standard = Workspace::standard();
    let name = "std.random";
    let broken = standard.update(source(1, 1, "module std.random;\n\nexport func bad(")).unwrap();

    assert!(broken.diagnostics(1, &|| false).unwrap().has_errors());
    assert!(broken.index(&|| false).unwrap().tree(name).is_none());

    let repaired = broken
        .update(source(1, 2, "module std.random;\n\nexport func bad() -> int = true;"))
        .unwrap();

    assert!(repaired.diagnostics(1, &|| false).unwrap().has_errors());
    assert!(!repaired.index(&|| false).unwrap().precompiled(name));

    let renamed = repaired.update(source(1, 3, "module local;")).unwrap();

    for workspace in [renamed, repaired.remove(1), standard] {
        assert!(workspace.index(&|| false).unwrap().precompiled(name));
    }
}

#[test]
fn edited_library_cannot_reuse_compiled_code_or_suppress_errors() {
    let w = Workspace::standard();
    let index = w.index(&|| false).unwrap();
    let id = index.tree("std.random").unwrap().source().revision().file;

    let revised = w
        .update(source(id, 1, "module std.random; export func test() -> int = true;"))
        .unwrap();

    assert!(w.is_embedded(id));
    assert!(!revised.is_embedded(id));
    assert!(!revised.index(&|| false).unwrap().precompiled("std.random"));
    assert!(revised.diagnostics(id, &|| false).unwrap().has_errors());
    assert!(!w.diagnostics(id, &|| false).unwrap().has_errors());
}

#[test]
fn replacing_a_dependency_rechecks_embedded_samplers() {
    let w = Workspace::standard();
    let index = w.index(&|| false).unwrap();
    let predicate = index.tree("std.random").unwrap().source().revision().file;
    let sampler = index.tree("std.probability.bernoulli").unwrap().source().revision().file;

    let replacement = "module std.random;

export predicate probability(pos p: real) = p >= 0.0 && p <= 1.0;
";

    let revised = w.update(source(predicate, 1, replacement)).unwrap();

    assert!(!w.diagnostics(sampler, &|| false).unwrap().has_errors());
    assert!(!revised.diagnostics(predicate, &|| false).unwrap().has_errors());
    assert!(revised.is_embedded(sampler));
    assert!(revised.diagnostics(sampler, &|| false).unwrap().has_errors());
    assert!(w.remove(predicate).diagnostics(sampler, &|| false).unwrap().has_errors());
}
