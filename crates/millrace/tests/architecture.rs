//! Guard production dependencies, including paths through helper crates.
//! Integration tests and benchmarks are allowed to assemble the whole stack.
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

type Graph = BTreeMap<String, Vec<String>>;

fn workspace() -> Graph {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
        ])
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();

    let name = |package: &serde_json::Value| {
        let id = package["name"].as_str().unwrap();

        id.strip_prefix("millrace-").unwrap_or(id).to_owned()
    };

    data["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| {
            let deps = package["dependencies"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["kind"] != "dev" && d["path"].is_string())
                .map(name)
                .collect();

            (name(package), deps)
        })
        .collect()
}

fn check(graph: &Graph, from: &str, forbidden: &[&str]) {
    let mut pending = vec![vec![from]];
    let mut seen = BTreeSet::new();

    while let Some(path) = pending.pop() {
        let node = *path.last().unwrap();

        assert!(!forbidden.contains(&node), "forbidden dependency: {}", path.join(" -> "));

        if seen.insert(node) {
            for next in &graph[node] {
                let mut extended = path.clone();

                extended.push(next);
                pending.push(extended);
            }
        }
    }
}

#[test]
fn production_boundaries() {
    let graph = workspace();

    for name in graph.keys() {
        if !matches!(name.as_str(), "millrace" | "cli" | "host" | "lsp") {
            check(&graph, name, &["millrace", "cli", "host", "lsp"]);
        }
    }

    for name in [
        "symbols",
        "expression-ir",
        "assumption-ir",
        "model-ir",
        "execution-ir",
    ] {
        check(
            &graph,
            name,
            &[
                "syntax",
                "parser",
                "binder",
                "type-checker",
                "lowering",
                "compilation",
                "runtime",
            ],
        );
    }

    check(
        &graph,
        "symbols",
        &["expression-ir", "assumption-ir", "model-ir", "execution-ir"],
    );

    check(&graph, "model-ir", &["execution-ir"]);
    check(&graph, "execution-ir", &["model-ir", "assumption-ir"]);

    for name in [
        "compilation",
        "type-checker",
        "symbolic-analysis",
        "optimizer",
        "lowering",
        "studies",
    ] {
        check(&graph, name, &["frontend", "syntax", "parser", "binder"]);
    }

    for name in ["backend", "runtime", "vm", "expression-evaluator"] {
        check(
            &graph,
            name,
            &[
                "model-ir",
                "type-checker",
                "frontend",
                "compilation",
                "symbolic-analysis",
                "studies",
            ],
        );
    }

    check(&graph, "runtime", &["vm", "bytecode", "native"]);
    check(&graph, "backend", &["vm", "native", "storage", "runtime"]);
    check(&graph, "expression-evaluator", &["vm", "runtime"]);
    check(&graph, "bytecode-verifier", &["bytecode-emitter", "vm"]);
    check(&graph, "diagnostics", &["messages"]);
    check(&graph, "results", &["runtime", "experiments", "export"]);
    check(&graph, "export", &["runtime", "experiments", "export-csv", "export-parquet"]);
    check(&graph, "data", &["frontend", "parser", "binder", "runtime", "studies", "cli"]);
    check(&graph, "import", &["import-csv", "import-parquet", "runtime", "frontend"]);

    for name in ["data", "frontend", "runtime", "studies", "backend"] {
        check(&graph, name, &["import-parquet", "import-csv"]);
    }

    check(&graph, "cli", &["lsp"]);
    check(&graph, "lsp", &["cli"]);
}
