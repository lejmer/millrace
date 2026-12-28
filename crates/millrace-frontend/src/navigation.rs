//! Revision-local navigation. Use binding links, never textual name searches.
use crate::Workspace;
use millrace_source::{Encoding::Utf16, Position, SourceSpan};
use millrace_syntax::{Kind as K, SyntaxNode};

pub struct Element {
    pub id: String,
    pub parent: String,
    pub name: String,
    pub role: &'static str,
    pub span: SourceSpan,
    pub label: SourceSpan,
    pub ty: Option<SourceSpan>,
    pub dependencies: Vec<SourceSpan>,
}

fn role(kind: K) -> Option<&'static str> {
    Some(match kind {
        K::Model => "model",
        K::Link => "link",
        K::Actor => "actor",
        K::Resource => "resource",
        K::Role => "role",
        K::Owner => "owner",
        K::Population => "population",
        K::Sample => "sample",
        K::Process => "process",
        K::Occurrence => "occurrence",
        K::EventOutput => "event output",
        K::Mechanism => "mechanism",
        K::Event => "event",
        K::Alias => "alias",
        K::Nominal => "type",
        K::Method => "method",
        K::Enum => "enum",
        K::Variant => "variant",
        K::Opaque => "opaque",
        K::Dimension => "dimension",
        K::Quantity => "quantity",
        K::CoordinateSpace => "space",
        K::Point => "point",
        K::Dataset => "dataset",
        K::Mapping => "mapping",
        K::Unit => "unit",
        K::Scenario => "scenario",
        K::Experiment => "experiment",
        K::Query => "query",
        K::Hypothesis => "hypothesis",
        K::Input => "input",
        K::ParameterPort => "parameter",
        K::Observation => "observation",
        K::Output => "output",
        K::Definition => "definition",
        K::Premise => "premise",
        K::State => "state",
        K::Trigger => "trigger",
        K::Driver => "driver",
        K::Instance => "instance",
        K::Field => "field",
        K::Function => "function",
        K::Predicate => "predicate",
        K::Constant | K::TextConstant => "constant",
        _ => return None,
    })
}

impl Workspace {
    pub fn locate(&self, file: u32, position: Position) -> Option<(SourceSpan, SourceSpan)> {
        let source = self.source(file)?;
        let at = source.offset(position, Utf16)?;
        let parsed = self.parse(file, &|| false).ok()??;
        let site = parsed.tree.token_at(at)?.span();
        let target = self.index(&|| false).ok()?.definition(site)?;

        Some((site, target))
    }

    pub fn elements(&self) -> Vec<Element> {
        let index = self.index(&|| false).unwrap();

        let element = |parent: &str, node: SyntaxNode<'_>| {
            let name = node.name()?;
            let kind = role(node.kind())?;
            let id = format!("{parent}/{kind}/{}", name.text());

            // Containers do not own the references of nested declarations.
            let dependencies = node
                .parts()
                .filter(|n| role(n.kind()).is_none())
                .flat_map(|n| n.significant())
                .filter_map(|t| index.definition(t.span()))
                .filter(|s| *s != name.span())
                .collect();

            Some(Element {
                id,
                parent: parent.into(),
                name: name.text().into(),
                role: kind,
                label: name.span(),
                span: node.significant_span(),
                ty: node.child(K::Type).map(|t| t.significant_span()),
                dependencies,
            })
        };

        let mut elements = vec![];

        for (file, _) in self.authored_files() {
            let Some(module) = index.module_for(file) else {
                continue;
            };

            let Some(tree) = index.tree(module) else {
                continue;
            };

            for node in tree.roots().flat_map(|root| root.parts()) {
                if let Some(container) = element(module, node) {
                    elements.extend(node.parts().filter_map(|n| element(&container.id, n)));
                    elements.push(container);
                }
            }
        }

        elements
    }
}

/// Candidate operations for a declaration in an immutable syntax snapshot.
/// Only walk direct children. Discovery must never force binding or preparation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryPoint {
    Standalone,
    Simulation,
    Deployment,
    Policy,
    Study,
    Value,
}

pub(crate) fn dynamic_part(part: SyntaxNode<'_>) -> bool {
    matches!(part.kind(), K::State | K::Driver | K::Next)
        || part.kind() == K::Observation && part.child(K::Path).is_some()
}

/// A transparent wrapper can inherit a child's state without declaring
/// any storage itself. Cycles are diagnosed by the binder.
pub(crate) fn needs_activation<'a>(index: &'a millrace_binder::Index, module: &'a str, node: SyntaxNode<'a>) -> bool {
    if node.parts().any(dynamic_part) {
        return true;
    }

    if node.child(K::Instance).is_none() {
        return false;
    }

    let mut pending = vec![(module, node)];
    let mut seen = std::collections::BTreeSet::new();

    while let Some((owner, n)) = pending.pop() {
        for child in n.parts().filter(|d| d.kind() == K::Instance) {
            let Some(path) = child.child(K::Path) else {
                continue;
            };

            let key: String = path.significant().map(|t| t.text()).collect();

            let Some(symbol) = index.resolve(owner, &key) else {
                continue;
            };

            if !seen.insert(symbol.clone()) {
                continue;
            }

            if let Some(target) = index.node(&symbol) {
                if target.parts().any(dynamic_part) {
                    return true;
                }

                if let Some(m) = index.module_for(target.span().source().file) {
                    pending.push((m, target));
                }
            }
        }
    }

    false
}

pub fn entry_point(node: SyntaxNode<'_>) -> Option<EntryPoint> {
    if node.child(K::GenericList).is_some() {
        return None;
    }

    Some(match node.kind() {
        K::Scenario | K::Actor | K::Mechanism | K::Population => EntryPoint::Simulation,
        K::Model => {
            if node.parts().any(|part| {
                dynamic_part(part) || matches!(part.kind(), K::Trigger | K::Sample | K::Process | K::EventOutput)
            }) {
                EntryPoint::Simulation
            } else {
                EntryPoint::Standalone
            }
        }
        K::Experiment if millrace_binder::deployment::form(node).is_some() => {
            if node.child(K::Intervention).is_some() || node.child(K::Substitution).is_some() {
                EntryPoint::Policy
            } else {
                EntryPoint::Deployment
            }
        }
        K::Query | K::Experiment | K::Hypothesis => EntryPoint::Study,
        K::Constant => EntryPoint::Value,
        K::Function | K::Predicate if node.child(K::Parameters)?.child(K::Parameter).is_none() => EntryPoint::Value,
        _ => return None,
    })
}
