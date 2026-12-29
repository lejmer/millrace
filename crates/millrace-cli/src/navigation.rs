//! Discover entry points from cached syntax and the declaration index. Never bind or execute a
//! declaration merely to print a suggestion.
use crate::{command::Command, driver::Problem, presentation::layout::Layout};
use millrace_diagnostics::{Issue, IssueDetail, IssueKind};
use millrace_frontend::Workspace;
use millrace_frontend::navigation::{EntryPoint, entry_point};
use millrace_messages::{Label as L, Locale};
use millrace_syntax::SyntaxNode;
use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Inspect,
    Study,
    Eval,
    Solve,
}

impl Action {
    fn command(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::Study => "study",
            Self::Eval | Self::Solve => "eval",
        }
    }

    fn label(self) -> L {
        match self {
            Self::Inspect => L::AvailableModels,
            Self::Study => L::AvailableStudies,
            Self::Eval | Self::Solve => L::AvailableValues,
        }
    }

    fn target(node: SyntaxNode<'_>, entry: EntryPoint) -> Option<(Self, &str)> {
        let action = match entry {
            EntryPoint::Study => Self::Study,
            EntryPoint::Standalone => Self::Inspect,
            EntryPoint::Value => Self::Eval,
            EntryPoint::Simulation | EntryPoint::Deployment | EntryPoint::Policy => return None,
        };

        Some((action, node.name()?.text()))
    }
}

// Show literal commands only when the arguments can be copied safely in
// both PowerShell and a POSIX shell. Otherwise offer the command's help.
pub(super) fn argument(value: &str) -> Option<String> {
    if value.is_empty() || value.starts_with('-') {
        return None;
    }

    let mut quote = false;

    for c in value.chars() {
        if c.is_alphanumeric() || "_-./:".contains(c) {
            continue;
        }

        if !r" \#!{}()[]~+".contains(c) {
            return None;
        }

        quote = true;
    }

    Some(if quote {
        format!("'{value}'")
    } else {
        value.to_owned()
    })
}

struct Arguments {
    file: String,
    libraries: String,
}

impl Arguments {
    fn from_workspace(w: &Workspace) -> Option<Self> {
        let file = argument(w.source(0)?.origin())?;
        let mut libraries = String::new();

        for (id, source) in w.authored_files() {
            if id != 0 {
                libraries.push_str(" --lib ");
                libraries.push_str(&argument(source.origin())?);
            }
        }

        Some(Self { file, libraries })
    }

    fn example(args: Option<&Self>, action: Action, name: &str) -> String {
        let command = action.command();

        if let (Some(args), Some(name)) = (args, argument(name)) {
            let option = if action == Action::Solve {
                " --solve"
            } else {
                ""
            };

            format!("millrace {command} {} {name}{option}{}", args.file, args.libraries)
        } else {
            format!("millrace help {command}")
        }
    }
}

pub fn next(w: &Workspace, out: &mut impl Write, layout: Layout, locale: Locale, verbose: bool) -> io::Result<()> {
    let parsed = w.parse(0, &|| false).unwrap().expect("checked entry");
    let args = Arguments::from_workspace(w);
    let index = w.index(&|| false).expect("checked workspace");
    let module = index.module_for(0).expect("checked entry");

    let numerical = index
        .tree("std.numerics")
        .is_some_and(|tree| w.is_embedded(tree.source().revision().file));

    let mut seen = Vec::new();
    let mut more = false;

    let mut simulation = parsed
        .tree
        .roots()
        .flat_map(|r| r.parts())
        .any(|n| entry_point(n) == Some(EntryPoint::Deployment));

    let mut first = true;

    let mut suggest = |example: &str| -> io::Result<()> {
        if first {
            writeln!(out, "\n  {}", layout.paint.header(locale.label(L::TryNext)))?;
            first = false;
        }

        writeln!(out, "    {}", layout.paint.name(example))
    };

    for node in parsed.tree.roots().flat_map(|r| r.parts()) {
        let Some(entry) = entry_point(node) else {
            continue;
        };

        if matches!(entry, EntryPoint::Deployment | EntryPoint::Policy) {
            if let Some(args) = &args
                && let Some(name) = node.name().and_then(|n| argument(n.text()))
            {
                if entry == EntryPoint::Deployment {
                    suggest(&format!("millrace simulate {} --experiment {name}", args.file))?;
                } else {
                    suggest(&format!("millrace compare {} {name}", args.file))?;
                }
            } else {
                suggest("millrace help simulate")?;
            }
        }

        if entry == EntryPoint::Simulation && !simulation {
            simulation = true;
            suggest("millrace help simulate")?;
        }

        if let Some((mut action, name)) = Action::target(node, entry) {
            // Use the indexed, explicit return type. Never evaluate an
            // initializer or infer a type merely to offer a command.
            if action == Action::Eval
                && numerical
                && let Some(ty) = node.child(millrace_syntax::Kind::Type)
                && let Some(symbol) = index.resolve(module, ty.text().trim())
                && symbol.module.as_ref() == "std.numerics"
                && args.is_some()
            {
                action = Action::Solve;
            }

            if !verbose || args.is_none() {
                if seen.contains(&action) {
                    more = args.is_some();
                    continue;
                }

                seen.push(action);
            }

            suggest(&Arguments::example(args.as_ref(), action, name))?;
        }
    }

    if more {
        layout.hint(out, 2, locale.label(L::TryMore))?;
    }

    Ok(())
}

#[derive(Default)]
pub(super) enum Guide {
    #[default]
    Other,
    Verify,
    Run(String),
    Target(Action, String),
}

impl Guide {
    pub fn new(command: &Command) -> Self {
        match command {
            Command::Verify { .. } => Self::Verify,
            Command::Run { model, .. } => Self::Run(model.clone()),
            Command::Study { name, .. } | Command::Emit { name, .. } => Self::Target(Action::Study, name.clone()),
            Command::Eval { name, .. } => Self::Target(Action::Eval, name.clone()),
            _ => Self::Other,
        }
    }

    pub fn note(&self, w: &Workspace, locale: Locale, problem: &Problem, issue: Option<&Issue>) -> Option<String> {
        if let Problem::UnknownInspectionTarget(name) | Problem::UnsupportedInspectionTarget { name, .. } = problem {
            return alternatives(w, locale, name, Action::Inspect, L::AvailableTargets, |candidate| {
                matches!(candidate, Action::Inspect | Action::Study)
            });
        }

        if let Problem::Io { error, .. } = problem {
            return match error.kind() {
                io::ErrorKind::AlreadyExists => Some(locale.label(L::NewDestination).to_string()),
                io::ErrorKind::InvalidData if matches!(self, Self::Verify) => {
                    Some(locale.label(L::CheckPackage).to_string())
                }
                _ => None,
            };
        }

        let (action, name) = match self {
            Self::Run(model) => (Action::Inspect, model),
            Self::Target(action, name) => (*action, name),
            _ => return None,
        };

        let issue = issue?;

        if matches!(
            issue.kind,
            IssueKind::Unknown | IssueKind::InvalidCall | IssueKind::TypeMismatch
        ) && matches!(issue.detail(),IssueDetail::Source(s) if s.as_ref()==name)
        {
            return alternatives(w, locale, name, action, action.label(), |candidate| candidate == action);
        }

        if matches!(self, Self::Run(_))
            && matches!(issue.kind, IssueKind::Missing | IssueKind::Domain | IssueKind::Unknown)
        {
            let example = Arguments::example(Arguments::from_workspace(w).as_ref(), action, name);

            return Some(format!("{}  {example}", locale.label(L::TryNext)));
        }

        None
    }
}

fn alternatives(
    w: &Workspace,
    locale: Locale,
    name: &str,
    action: Action,
    label: L,
    accepts: impl Fn(Action) -> bool,
) -> Option<String> {
    let parsed = w.parse(0, &|| false).ok()??;

    let mut names = parsed
        .tree
        .roots()
        .flat_map(|r| r.parts())
        .filter_map(|node| Action::target(node, entry_point(node)?))
        .filter_map(|(a, n)| (accepts(a) && n != name).then_some(n))
        .take(6)
        .collect::<Vec<_>>();

    if names.is_empty() {
        return Some(format!("millrace help {}", action.command()));
    }

    if names.len() == 6 {
        names[5] = "…";
    }

    Some(format!("{}  {}", locale.label(label), names.join(", ")))
}
