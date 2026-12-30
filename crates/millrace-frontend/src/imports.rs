//! Shared, syntax-directed source discovery. Hosts decide which candidates
//! exist on disk or in an unsaved overlay. The binder resolves exports.
use millrace_syntax::{Kind as K, SyntaxTree};
use std::path::{Path, PathBuf};

pub fn project_root<'a>(file: &'a Path, tree: &SyntaxTree) -> &'a Path {
    // A file declaring a.b.c under a/b/ belongs to the project root
    // above those directories. A standalone file keeps its own directory.
    let folder = file.parent().unwrap_or(Path::new(""));
    let mut root = folder;

    if let Some(header) = tree.roots().next().and_then(|n| n.child(K::Path)) {
        let segments: Vec<_> = header.parts().filter(|n| n.kind() == K::Identifier).collect();

        for segment in segments.iter().rev().skip(1) {
            if root.file_name() != Some(std::ffi::OsStr::new(segment.text())) {
                root = folder;
                break;
            }

            root = root.parent().unwrap_or(folder);
        }
    }

    root
}

pub fn import_candidates(file: &Path, tree: &SyntaxTree) -> Vec<PathBuf> {
    let root = project_root(file, tree);
    let mut candidates = Vec::new();

    // Probe only prefixes named in imports, including module.member.
    // The binder diagnoses ambiguous exports.
    for import in tree.roots().filter(|n| n.kind() == K::Import) {
        let Some(path) = import.child(K::Path) else {
            continue;
        };

        let Some(module) = path.name() else {
            continue;
        };

        if module.text() == "std" {
            continue;
        }

        let mut prefix = root.to_path_buf();

        for part in path.parts().filter(|n| n.kind() == K::Identifier) {
            prefix.push(part.text());

            candidates.push(prefix.with_extension("mr"));
        }
    }

    candidates
}
