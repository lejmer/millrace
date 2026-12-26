use super::{Command, Problem, Result, Workspace, backend, entry, load, paths, publish};
use millrace::inference::Search;
use millrace::study::{Budget, Finding, Request, prepare_streaming};
use millrace_diagnostics::{Issue, IssueKind};
use sha2::{Digest, Sha256};
use std::io::Write;

fn revision(w: &Workspace, name: &str) -> [u8; 32] {
    let mut hash = Sha256::new()
        .chain_update(b"millrace.written-supports.v1")
        .chain_update((name.len() as u64).to_le_bytes())
        .chain_update(name.as_bytes());

    for (id, file) in w.files() {
        hash.update(id.to_le_bytes());
        hash.update((file.text().len() as u64).to_le_bytes());
        hash.update(file.text().as_bytes());
    }

    hash.finalize().into()
}

pub(super) fn execute(w: &mut Workspace, command: Command, out: &mut impl Write) -> Result<Vec<Issue>> {
    let Command::Study { input, name, steps, branches, save, resume } = command else {
        unreachable!()
    };

    load(w, paths(input))?;

    let module = entry(w);

    let bound = w.study(&module, &name, &|| false).unwrap().ok_or_else(|| {
        Issue::source(
            w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span(),
            IssueKind::Unknown,
            &name,
        )
    })??;

    let invalid = || {
        Issue::new(
            bound.study.site,
            IssueKind::Existing(millrace_diagnostics::DiagnosticCode::InvalidSupportCursor),
        )
    };

    if bound.study.request != Request::Supports && (branches.is_some() || resume.is_some() || save.is_some()) {
        return Err(Issue::new(bound.study.site, IssueKind::InvalidCall).into());
    }

    let mut budget = Budget { steps: steps.get(), ..Default::default() };

    if let Some(n) = branches {
        budget.subsets = n.get();
    }

    let mut report = prepare_streaming(bound.model(), &bound.study, &backend(), budget, &|| false)?;

    if let Some(path) = resume {
        let bytes = std::fs::read(&path).map_err(Problem::file(&path))?;

        let Finding::Frontier(mut f) = report.finding else {
            return Err(invalid().into());
        };

        f.search = Search::restore(f.search.into_table(), revision(w, &name), &bytes).ok_or_else(invalid)?;
        report.finding = Finding::Frontier(f);
    }

    crate::study::print(out, bound.model(), &bound.study, &mut report, budget.subsets)?;

    if let (Some(path), Finding::Frontier(f)) = (save, &report.finding) {
        out.flush()?;

        let bytes = f.search.checkpoint(revision(w, &name));

        publish(&path, |file| file.write_all(&bytes)).map_err(Problem::file(&path))?;
    }

    Ok(report.diagnostics)
}
