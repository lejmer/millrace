//! Headless Edition 1 compiler client.
mod run;
use millrace_binder::Index;
use millrace_diagnostics::Issue;
use millrace_frontend::{Workspace, format_tree};
use millrace_messages::{Locale, render};
use millrace_source::{Encoding, SourceRevision, SourceSnapshot};
use millrace_syntax::Kind;
use std::path::Path;
use std::process::ExitCode;
const HELP: &str = "millrace check FILE...
millrace package FILE DESTINATION [--lib=FILE ...]
millrace verify PACKAGE
millrace fmt FILE
millrace inspect FILE MODEL [--lib=FILE ...]
millrace run FILE MODEL [NAME=VALUE ...] [--out=NAME] [--lib=FILE ...]
The standard finance module is available through using std.finance.
Supply external amounts in storage units (e.g. öre). Exact inputs accept n/d.";
fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(s) => {
            eprintln!("{s}");
            ExitCode::FAILURE
        }
    }
}
fn report(w: &Workspace, i: &Issue) -> String {
    let span = i.span;
    let s = w.source(span.source().file).unwrap();
    let p = s.position(span.range().start, Encoding::Utf16).unwrap();
    let locale = Locale::select(&std::env::var("LANG").unwrap_or_default());
    let mut msg = format!(
        "{}:{}:{} {} {}",
        s.origin(),
        p.line + 1,
        p.character + 1,
        i.kind.code(),
        render(i, locale)
    );
    for r in i.related.iter() {
        if let Some(source) = w.source(r.source().file)
            && let Some(p) = source.position(r.range().start, Encoding::Utf16)
        {
            msg.push_str(&format!(
                "\n  {}:{}:{}",
                source.origin(),
                p.line + 1,
                p.character + 1
            ))
        }
    }
    msg
}
fn add(w: &mut Workspace, id: u32, name: &str, text: &str) -> Result<(), String> {
    let s = SourceSnapshot::new(
        SourceRevision {
            file: id,
            revision: 0,
        },
        name,
        text,
    )
    .map_err(|e| format!("{e:?}"))?;
    *w = w.update(s).map_err(|e| format!("{e:?}"))?;
    Ok(())
}
fn execute() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    if matches!(command.as_str(), "help" | "-h" | "--help" | "") {
        println!("{HELP}");
        return Ok(());
    }
    let file = args.next().ok_or(HELP)?;
    if command == "verify" {
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        let w = Workspace::load_package(&bytes).map_err(|e| e.to_string())?;
        return check(&w, &w.index(&|| false).unwrap());
    }
    let mut w = Workspace::default();
    let mut files = vec![file];
    let mut opts = Vec::new();
    for a in args {
        if let Some(lib) = a.strip_prefix("--lib=") {
            files.push(lib.to_string())
        } else if command == "check" {
            files.push(a)
        } else {
            opts.push(a)
        }
    }
    let mut finance = false;
    for (i, p) in files.iter().enumerate() {
        let source = std::fs::read_to_string(Path::new(p)).map_err(|e| format!("{p} {e}"))?;
        add(&mut w, i as u32, p, &source)?;
        let syntax = w.parse(i as u32, &|| false).unwrap().unwrap();
        if command == "fmt" {
            print!("{}", format_tree(&syntax.tree));
            return Ok(());
        }
        if syntax.diagnostics.has_errors() {
            return Err(syntax
                .diagnostics
                .iter()
                .map(|d| report(&w, d))
                .collect::<Vec<_>>()
                .join("\n"));
        }
        finance |= syntax
            .tree
            .roots()
            .next()
            .unwrap()
            .significant()
            .map(|n| n.text())
            .collect::<String>()
            == "modulestd.finance;";
    }
    if !finance {
        add(
            &mut w,
            files.len() as u32,
            "std.finance",
            include_str!("../../../docs/language/examples/finance.mr"),
        )?
    }
    let index = w.index(&|| false).unwrap();
    if index.diagnostics.has_errors() {
        return Err(index
            .diagnostics
            .iter()
            .map(|i| report(&w, i))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    if command == "package" {
        let [dest] = opts.as_slice() else {
            return Err(HELP.into());
        };
        let path = Path::new(dest);
        let stage = tempfile::NamedTempFile::new_in(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )
        .map_err(|e| e.to_string())?;
        w.emit_package(&mut stage.as_file())
            .map_err(|e| e.to_string())?;
        stage.as_file().sync_all().map_err(|e| e.to_string())?;
        stage.persist_noclobber(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if command == "check" {
        return check(&w, &index);
    }
    let module = index
        .modules
        .keys()
        .find(|m| index.tree(m).unwrap().source().revision().file == 0)
        .unwrap();
    let (name, args) = opts.split_first().ok_or(HELP)?;
    if !matches!(command.as_str(), "inspect" | "run") {
        return Err(HELP.into());
    }
    let result = w
        .model(module, name, &|| false)
        .unwrap()
        .ok_or_else(|| format!("Unknown model {name}"))?;
    let model = result.as_ref().as_ref().map_err(|i| report(&w, i))?;
    run::model(model, args, command == "inspect")
}
fn check(w: &Workspace, index: &Index) -> Result<(), String> {
    let mut diagnostics = Vec::new();
    for module in index.modules.keys() {
        for model in index
            .tree(module)
            .unwrap()
            .roots()
            .filter_map(|r| r.child(Kind::Model))
        {
            let name = model.name().unwrap().text();
            match w.model(module, name, &|| false).unwrap().unwrap().as_ref() {
                Ok(m) => {
                    if let Err(e) = run::plan(m, None) {
                        diagnostics.push(e)
                    }
                }
                Err(i) => diagnostics.push(report(w, i)),
            }
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics.join("\n"));
    }
    println!("Checked imports and exact model outputs");
    Ok(())
}
