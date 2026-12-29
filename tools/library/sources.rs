//! Source discovery shared by the host build, xtask and syntax conformance tests.
use std::io;
use std::path::{Path, PathBuf};

/// Return sorted paths relative to root. Do not follow directory links.
pub fn discover(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut pending = vec![PathBuf::new()];
    let mut sources = Vec::new();

    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(root.join(&dir))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = dir.join(entry.file_name());

            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "mr") {
                sources.push(path);
            }
        }
    }

    sources.sort();

    Ok(sources)
}
