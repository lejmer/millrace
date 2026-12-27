use crate::command::{Command, Input};
use millrace::BytecodeBackend;
use millrace_diagnostics::{DiagnosticBag, Issue};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub enum Problem {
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

    for (i, p) in files.into_iter().enumerate() {
        starting(i, p.as_ref())?;

        let id = i as u32;

        open(w, id, p.as_ref())?;

        let syntax = w.parse(id, &|| false).unwrap().unwrap();

        if syntax.diagnostics.has_errors() {
            errors.push(syntax.diagnostics.clone());
        }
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
