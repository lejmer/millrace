use crate::command::{Command, Input};
use millrace::BytecodeBackend;
use millrace_diagnostics::{DiagnosticBag, Issue};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};
use millrace_syntax::Kind as K;
use std::collections::{BTreeSet, VecDeque};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

fn hex(hash: &[u8; 32]) -> String {
    use std::fmt::Write;

    let mut result = String::with_capacity(64);

    for byte in hash {
        write!(result, "{byte:02x}").unwrap();
    }

    result
}

pub enum Problem {
    Horizon(crate::command::horizon::HorizonError),
    UnknownInspectionTarget(String),
    UnsupportedInspectionTarget {
        name: String,
        keyword: String,
        site: SourceSpan,
    },
    StudyOutput,
    Reports(DiagnosticBag),
    Publication {
        reports: DiagnosticBag,
        cause: Box<Problem>,
    },
    Io {
        path: PathBuf,
        error: io::Error,
    },
    Output(io::Error),
}

impl From<crate::command::horizon::HorizonError> for Problem {
    fn from(error: crate::command::horizon::HorizonError) -> Self {
        Self::Horizon(error)
    }
}

impl From<Issue> for Problem {
    fn from(issue: Issue) -> Self {
        Self::Reports(std::iter::once(issue).collect())
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

impl Problem {
    pub(crate) fn file(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        move |error| Self::Io { path: path.to_owned(), error }
    }
}

pub type Result<T> = std::result::Result<T, Problem>;

pub fn execute(
    w: &mut Workspace,
    command: Command,
    out: &mut impl Write,
    renderer: &crate::report::Renderer,
) -> Result<DiagnosticBag> {
    let mut reports = vec![];

    match command {
        Command::Host {
            store,
            audit_bytes,
            memory_bytes,
            lag,
            client_labels,
        } => millrace_host::serve_localized(
            store.as_deref(),
            audit_bytes,
            memory_bytes,
            lag,
            client_labels.then_some(renderer.locale),
            std::io::BufReader::new(std::io::stdin()),
            &mut *out,
        )?,
        cmd @ Command::Compare { .. } => compare::execute(w, cmd, out, renderer)?,
        cmd @ Command::Research { .. } => research::execute(w, cmd, out, renderer)?,
        cmd @ Command::Simulate { .. } => simulation::execute(w, cmd, out, renderer)?,
        cmd @ Command::Study { .. } => reports.extend(supports::execute(w, cmd, out, renderer)?),
        cmd @ (Command::Verify { .. } | Command::Check { .. }) => return check::execute(w, cmd, out, renderer),
        cmd @ (Command::Run { .. } | Command::Eval { .. } | Command::Inspect { .. }) => {
            reports.extend(tools::execute(w, cmd, out, renderer)?)
        }
        cmd @ (Command::Fmt { .. } | Command::Emit { .. } | Command::Package { .. }) => {
            artifacts::execute(w, cmd, out, renderer)?
        }
    }

    out.flush()?;

    Ok(reports.into_iter().collect())
}

fn paths(input: Input) -> impl Iterator<Item = PathBuf> {
    std::iter::once(input.file).chain(input.libraries)
}

fn open(w: &mut Workspace, file: u32, path: &Path) -> Result<()> {
    let text = std::fs::read_to_string(path).map_err(Problem::file(path))?;

    let source = SourceSnapshot::new(SourceRevision { file, revision: 0 }, path.to_string_lossy().as_ref(), text)
        .map_err(|_| Problem::file(path)(io::ErrorKind::FileTooLarge.into()))?;

    *w = w.update(source).expect("unique source file id");

    Ok(())
}

fn load(w: &mut Workspace, files: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<()> {
    load_with_progress(w, files, |_, _| Ok(()))
}

fn load_with_progress(
    w: &mut Workspace,
    files: impl IntoIterator<Item = impl AsRef<Path>>,
    mut starting: impl FnMut(usize, &Path) -> io::Result<()>,
) -> Result<()> {
    let mut errors = vec![];

    let mut pending: VecDeque<_> = files.into_iter().map(|p| p.as_ref().to_owned()).collect();
    let mut seen: BTreeSet<_> = pending.iter().filter_map(|p| p.canonicalize().ok()).collect();
    let mut id = 0u32;

    while let Some(p) = pending.pop_front() {
        starting(id as usize, &p)?;
        open(w, id, &p)?;

        let syntax = w.parse(id, &|| false).unwrap().unwrap();

        if syntax.diagnostics.has_errors() {
            errors.push(syntax.diagnostics.clone());
        } else {
            // A file declaring a.b.c under a/b/ belongs to the project root
            // above those directories. A standalone file keeps its own directory.
            let folder = p.parent().unwrap_or(Path::new(""));
            let mut root = folder;

            if let Some(header) = syntax.tree.roots().next().and_then(|n| n.child(K::Path)) {
                let segments: Vec<_> = header.parts().filter(|n| n.kind() == K::Identifier).collect();

                for segment in segments.iter().rev().skip(1) {
                    if root.file_name() != Some(std::ffi::OsStr::new(segment.text())) {
                        root = folder;
                        break;
                    }

                    root = root.parent().unwrap_or(folder);
                }
            }

            // Probe only prefixes named in imports, including module.member.
            // The binder diagnoses ambiguous exports.
            for import in syntax.tree.roots().filter(|n| n.kind() == K::Import) {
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

                    let candidate = prefix.with_extension("mr");

                    if !candidate.is_file() {
                        continue;
                    }

                    let key = candidate.canonicalize().map_err(Problem::file(&candidate))?;

                    if seen.insert(key) {
                        pending.push_back(candidate);
                    }
                }
            }
        }

        id += 1;
    }

    if !errors.is_empty() {
        return Err(Problem::Reports(DiagnosticBag::merge(&errors)));
    }

    *w = w.with_standard_library(u32::MAX).expect("reserved library id");

    let index = w.index(&|| false).unwrap();

    if index.diagnostics.has_errors() {
        return Err(Problem::Reports(index.diagnostics.clone()));
    }

    Ok(())
}

fn publish(path: &Path, write: impl FnOnce(&mut std::fs::File) -> io::Result<()>) -> io::Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut stage = tempfile::NamedTempFile::new_in(parent)?;

    write(stage.as_file_mut())?;
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path)?;

    Ok(())
}

pub(crate) fn backend() -> BytecodeBackend {
    BytecodeBackend { instruction_limit: 1_000_000 }
}

mod artifacts;
mod check;
mod tools;

fn entry(w: &Workspace) -> String {
    let index = w.index(&|| false).unwrap();

    index.module_for(0).expect("entry module indexed").to_owned()
}

mod compare;
mod research;
mod simulation;
mod supports;
