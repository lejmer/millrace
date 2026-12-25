use crate::{
    command::{Binding, Command, Input, Selection},
    run,
};
use millrace::BytecodeBackend;
use millrace_diagnostics::{DiagnosticBag, Issue, IssueKind};
use millrace_frontend::{Workspace, format_tree};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_syntax::Kind;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub enum Problem {
    Reports(DiagnosticBag),
    Io { path: PathBuf, error: io::Error },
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
    fn file(path: &Path) -> impl FnOnce(io::Error) -> Self + '_ {
        move |error| Self::Io {
            path: path.to_owned(),
            error,
        }
    }
}
pub type Result<T> = std::result::Result<T, Problem>;
pub fn execute(w: &mut Workspace, command: Command, out: &mut impl Write) -> Result<DiagnosticBag> {
    let mut reports = vec![];
    match command {
        Command::Study { input, name, steps } => {
            load(w, paths(input))?;
            let module = entry(w);
            let bound = w
                .study(&module, &name, &|| false)
                .unwrap()
                .ok_or_else(|| {
                    Issue::new(
                        w.parse(0, &|| false)
                            .unwrap()
                            .unwrap()
                            .tree
                            .roots()
                            .next()
                            .unwrap()
                            .span(),
                        IssueKind::Unknown,
                        name,
                    )
                })??;
            let report = millrace::study::run(
                bound.model(),
                &bound.study,
                &backend(),
                millrace::study::Budget {
                    steps: steps.get(),
                    ..Default::default()
                },
            )?;
            crate::study::print(out, bound.model(), &bound.study, &report)?;
            reports.extend(report.diagnostics);
        }
        Command::Eval {
            input,
            name,
            evidence,
        } => {
            load(w, paths(input))?;
            let module = &entry(w);
            let result = w.evaluate_with_evidence(module, &name)?;
            reports.extend(millrace_frontend::warnings(&result.solves));
            writeln!(out, "{name} = {}", result.value)?;
            if evidence {
                for (_, solution) in result.solves {
                    writeln!(
                        out,
                        "{:?} v1  {} × {}  rank = {}",
                        solution.method, solution.shape.0, solution.shape.1, solution.rank
                    )?;
                    for (i, squared) in solution.residual_squared.iter().enumerate() {
                        writeln!(out, "residual_squared[{i}] = {squared}")?
                    }
                }
            }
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
        Command::Check { files } => {
            load(w, files)?;
            check(w, out, &mut reports)?
        }
        Command::Emit {
            input,
            name,
            output,
        } => {
            load(w, paths(input))?;
            let generated = w.emit_study(&entry(w), &name)?;
            if let Some(path) = output {
                publish(&path, |f| f.write_all(generated.text.as_bytes()))
                    .map_err(Problem::file(&path))?
            } else {
                out.write_all(generated.text.as_bytes())?
            }
        }
        Command::Package { input, destination } => {
            load(w, paths(input))?;
            publish(&destination, |file| w.emit_package(file))
                .map_err(Problem::file(&destination))?
        }
        Command::Inspect(selection) => select(w, selection, None, out)?,
        Command::Run {
            selection,
            bindings,
        } => select(w, selection, Some(bindings), out)?,
    }
    out.flush()?;
    Ok(reports.into_iter().collect())
}
fn paths(input: Input) -> impl Iterator<Item = PathBuf> {
    std::iter::once(input.file).chain(input.libraries)
}
fn open(w: &mut Workspace, file: u32, path: &Path) -> Result<()> {
    let text = std::fs::read_to_string(path).map_err(Problem::file(path))?;
    let source = SourceSnapshot::new(
        SourceRevision { file, revision: 0 },
        path.to_string_lossy().as_ref(),
        text,
    )
    .map_err(|_| Problem::file(path)(io::ErrorKind::FileTooLarge.into()))?;
    *w = w.update(source).expect("unique source file id");
    Ok(())
}
fn load(w: &mut Workspace, files: impl IntoIterator<Item = PathBuf>) -> Result<()> {
    let mut errors = vec![];
    let mut finance = false;
    for (i, p) in files.into_iter().enumerate() {
        let id = i as u32;
        open(w, id, &p)?;
        let syntax = w.parse(id, &|| false).unwrap().unwrap();
        if syntax.diagnostics.has_errors() {
            errors.push(syntax.diagnostics.clone());
            continue;
        }
        if let Some(header) = syntax.tree.roots().next().and_then(|n| n.child(Kind::Path)) {
            finance |= header
                .significant()
                .map(|n| n.text())
                .eq(["std", ".", "finance"]);
        }
    }
    if !errors.is_empty() {
        return Err(Problem::Reports(DiagnosticBag::merge(&errors)));
    }
    if !finance {
        let std = SourceSnapshot::new(
            SourceRevision {
                file: u32::MAX,
                revision: 0,
            },
            "std.finance",
            include_str!("../../../docs/language/examples/finance.mr"),
        )
        .unwrap();
        *w = w.update(std).expect("reserved library id")
    }
    let index = w.index(&|| false).unwrap();
    if index.diagnostics.has_errors() {
        return Err(Problem::Reports(index.diagnostics.clone()));
    }
    Ok(())
}
fn publish(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut stage = tempfile::NamedTempFile::new_in(parent)?;
    write(stage.as_file_mut())?;
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path)?;
    Ok(())
}
fn select(
    w: &mut Workspace,
    selection: Selection,
    bindings: Option<Vec<Binding>>,
    out: &mut impl Write,
) -> Result<()> {
    load(w, paths(selection.input))?;
    let index = w.index(&|| false).unwrap();
    let (module, tree) = index
        .modules
        .keys()
        .find_map(|m| {
            index
                .tree(m)
                .filter(|tree| tree.source().revision().file == 0)
                .map(|t| (m, t))
        })
        .expect("entry module indexed");
    let name = selection.model;
    let def = index
        .resolve(module, &name)
        .and_then(|s| index.node(&s))
        .ok_or_else(|| {
            Issue::new(
                tree.roots().next().unwrap().span(),
                IssueKind::Unknown,
                name.as_str(),
            )
        })?;
    let site = def.name().unwrap_or(def).span();
    let result = w
        .model(module, &name, &|| false)
        .unwrap()
        .ok_or_else(|| Issue::new(site, IssueKind::TypeMismatch, name))?;
    let model = result.as_ref().as_ref().map_err(Clone::clone)?;
    run::model(
        model,
        site,
        bindings.as_deref(),
        selection.output.as_deref(),
        out,
    )
}
pub(crate) fn backend() -> BytecodeBackend {
    BytecodeBackend {
        instruction_limit: 1_000_000,
    }
}
fn check(w: &Workspace, out: &mut impl Write, reports: &mut Vec<Issue>) -> Result<()> {
    let bags = w
        .files()
        .map(|(file, _)| w.diagnostics(file, &|| false).unwrap())
        .collect::<Vec<_>>();
    let diagnostics = DiagnosticBag::merge(&bags);
    if diagnostics.has_errors() {
        return Err(Problem::Reports(diagnostics));
    }
    reports.extend(diagnostics.iter().cloned());
    writeln!(
        out,
        "Checked imports, constants, functions, model outputs and studies"
    )?;
    Ok(())
}

fn entry(w: &Workspace) -> String {
    let index = w.index(&|| false).unwrap();
    let module = index
        .modules
        .keys()
        .find(|m| index.tree(m).unwrap().source().revision().file == 0)
        .expect("entry module indexed");
    module.clone()
}
