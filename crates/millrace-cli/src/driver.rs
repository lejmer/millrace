use crate::command::{Command, Input};
use millrace::BytecodeBackend;
use millrace_diagnostics::{DiagnosticBag, Issue};
use millrace_frontend::{Workspace, format_tree};
use millrace_source::{SourceRevision, SourceSnapshot};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub enum Problem {
    Reports(DiagnosticBag),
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
        Command::Host { store, audit_bytes, memory_bytes, lag } => millrace_host::serve(
            store.as_deref(),
            audit_bytes,
            memory_bytes,
            lag,
            std::io::BufReader::new(std::io::stdin()),
            &mut *out,
        )?,
        cmd @ Command::Compare { .. } => compare::execute(w, cmd, out, renderer)?,
        cmd @ Command::Research { .. } => research::execute(w, cmd, out, renderer)?,
        cmd @ Command::Simulate { .. } => simulation::execute(w, cmd, out, renderer)?,
        cmd @ Command::Study { .. } => reports.extend(supports::execute(w, cmd, out, renderer)?),
        cmd @ (Command::Check { .. } | Command::Run { .. } | Command::Eval { .. } | Command::Inspect { .. }) => {
            reports.extend(tools::execute(w, cmd, out, renderer)?)
        }
        Command::Fmt { file } => {
            open(w, 0, &file)?;

            let parsed = w.parse(0, &|| false).unwrap().unwrap();

            out.write_all(format_tree(&parsed.tree).as_bytes())?;
        }
        Command::Verify { package } => {
            let bytes = std::fs::read(&package).map_err(Problem::file(&package))?;

            *w = Workspace::load_package(&bytes).map_err(Problem::file(&package))?;
            check(w, out, &mut reports)?;
        }
        Command::Emit { input, name, output } => {
            load(w, paths(input))?;

            let generated = w.emit_study(&entry(w), &name)?;

            if let Some(path) = output {
                publish(&path, |f| f.write_all(generated.text.as_bytes())).map_err(Problem::file(&path))?
            } else {
                out.write_all(generated.text.as_bytes())?
            }
        }
        Command::Package { input, destination } => {
            load(w, paths(input))?;

            publish(&destination, |file| w.emit_package(file)).map_err(Problem::file(&destination))?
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

fn check(w: &Workspace, out: &mut impl Write, reports: &mut Vec<Issue>) -> Result<()> {
    reports.extend(diagnostics(w, |_| Ok(()))?);
    writeln!(out, "Checked imports, constants, functions, model outputs and studies")?;

    Ok(())
}

fn diagnostics(w: &Workspace, mut complete: impl FnMut(u32) -> io::Result<()>) -> Result<Vec<Issue>> {
    let mut bags = vec![];

    for (id, _) in w.files() {
        bags.push(w.diagnostics(id, &|| false).unwrap());
        complete(id)?;
    }

    let diagnostics = DiagnosticBag::merge(&bags);

    if diagnostics.has_errors() {
        return Err(Problem::Reports(diagnostics));
    }

    Ok(diagnostics.iter().cloned().collect())
}

mod tools;

fn entry(w: &Workspace) -> String {
    let index = w.index(&|| false).unwrap();

    index.module_for(0).expect("entry module indexed").to_owned()
}

mod compare;
mod research;
mod simulation;
mod supports;
