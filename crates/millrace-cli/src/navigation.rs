//! Discover entry points from cached syntax. Never bind or execute a
//! declaration merely to print a suggestion.
use crate::{command::Command, driver::Problem, presentation::layout::Layout};
use millrace_diagnostics::{Issue, IssueDetail, IssueKind};
use millrace_frontend::Workspace;
use millrace_messages::{Label as L, Locale};
use millrace_syntax::{Kind, SyntaxNode};
use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Inspect,
    Study,
    Eval,
}

impl Action {
    fn command(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::Study => "study",
            Self::Eval => "eval",
        }
    }

    fn label(self) -> L {
        match self {
            Self::Inspect => L::AvailableModels,
            Self::Study => L::AvailableStudies,
            Self::Eval => L::AvailableValues,
        }
    }

    fn target(node: SyntaxNode<'_>) -> Option<(Self, &str)> {
        let action = match node.kind() {
            Kind::Query | Kind::Experiment | Kind::Hypothesis => Self::Study,
            Kind::Model | Kind::Mechanism => Self::Inspect,
            Kind::Constant => Self::Eval,
            Kind::Function | Kind::Predicate if node.child(Kind::Parameters)?.child(Kind::Parameter).is_none() => {
                Self::Eval
            }
            _ => return None,
        };

        if node.child(Kind::GenericList).is_some() {
            return None;
        }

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
            format!("millrace {command} {} {name}{}", args.file, args.libraries)
        } else {
            format!("millrace help {command}")
        }
    }
}

pub fn next(w: &Workspace, out: &mut impl Write, layout: Layout, locale: Locale, verbose: bool) -> io::Result<()> {
    let parsed = w.parse(0, &|| false).unwrap().expect("checked entry");
    let args = Arguments::from_workspace(w);
    let mut seen = Vec::new();
    let mut more = false;
    let mut simulation = false;
    let mut first = true;

    let mut suggest = |example: &str| -> io::Result<()> {
        if first {
            writeln!(out, "\n  {}", layout.paint.header(locale.label(L::TryNext)))?;
            first = false;
        }

        writeln!(out, "    {}", layout.paint.name(example))
    };

    for node in parsed.tree.roots().flat_map(|r| r.parts()) {
        if matches!(node.kind(), Kind::Scenario | Kind::Actor) && !simulation {
            simulation = true;
            suggest("millrace help simulate")?;
        }

        if let Some((action, name)) = Action::target(node) {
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
            Command::Run { selection, .. } => Self::Run(selection.model.clone()),
            Command::Inspect { selection, .. } => Self::Target(Action::Inspect, selection.model.clone()),
            Command::Study { name, .. } | Command::Emit { name, .. } => Self::Target(Action::Study, name.clone()),
            Command::Eval { name, .. } => Self::Target(Action::Eval, name.clone()),
            _ => Self::Other,
        }
    }

    pub fn note(&self, w: &Workspace, locale: Locale, problem: &Problem, issue: Option<&Issue>) -> Option<String> {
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
            let parsed = w.parse(0, &|| false).ok()??;

            let mut names = parsed
                .tree
                .roots()
                .flat_map(|r| r.parts())
                .filter_map(Action::target)
                .filter_map(|(a, n)| (a == action && n != name).then_some(n))
                .take(6)
                .collect::<Vec<_>>();

            if names.is_empty() {
                return Some(format!("millrace help {}", action.command()));
            }

            if names.len() == 6 {
                names[5] = "…";
            }

            return Some(format!("{}  {}", locale.label(action.label()), names.join(", ")));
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
