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

fn axis_label(axis: &millrace_symbols::Axis) -> String {
    use millrace_symbols::{Axis, CoordinateSpace};

    match axis {
        Axis::Size(n) => n.to_string(),
        Axis::Dynamic => "_".into(),
        Axis::Space(space) => match &**space {
            CoordinateSpace::Extent(name, _) | CoordinateSpace::Labelled(name, _) => name.to_string(),
        },
    }
}

fn type_label(ty: &millrace_symbols::Type) -> String {
    use millrace_symbols::Type;

    match ty {
        Type::Bool => "bool".into(),
        Type::Number(domain, measure) => {
            let name = match domain {
                millrace_symbols::Domain::ExactComplex => "complex<rational>".into(),
                _ => format!("{domain:?}").to_lowercase(),
            };

            let units = measure
                .0
                .iter()
                .map(|(basis, power)| {
                    let name = &basis.identity;

                    if power.denominator() != 1 {
                        format!("{name}^({}/{})", power.numerator(), power.denominator())
                    } else if power.numerator() != 1 {
                        format!("{name}^{}", power.numerator())
                    } else {
                        name.to_string()
                    }
                })
                .collect::<Vec<_>>();

            if units.is_empty() {
                name
            } else {
                format!("{name}[{}]", units.join(" * "))
            }
        }
        Type::Sequence(inner) => format!("[{}]", type_label(inner)),
        Type::Vector(inner, size, row) => {
            let suffix = if *row {
                ", row"
            } else {
                ""
            };

            format!("vector<{}, {}{suffix}>", type_label(inner), axis_label(size))
        }
        Type::Matrix(inner, rows, columns) => {
            format!("matrix<{}, {}, {}>", type_label(inner), axis_label(rows), axis_label(columns))
        }
        Type::Point(point) => point.identity.to_string(),
        Type::Nullable(inner) => format!("{}?", type_label(inner)),
        Type::Tuple(items) => format!("({})", items.iter().map(type_label).collect::<Vec<_>>().join(", ")),
        _ => ty.label(),
    }
}

/// Do not leak a nested parameter's documentation into its owner's label.
fn append_signature(text: &mut String, node: SyntaxNode<'_>) {
    let mut space = false;
    let base = text.len();

    for token in node.tokens() {
        match token.kind() {
            K::Comment => continue,
            K::Space => space = true,
            _ => {
                if space
                    && text.len() != base
                    && !text.ends_with('(')
                    && token.token_kind() != Some(millrace_syntax::TokenKind::RightParen)
                {
                    text.push(' ');
                }

                text.push_str(token.text());
                space = false;
            }
        }
    }
}

impl Workspace {
    /// Resolve a declaration in its original revision. Infer unannotated
    /// model members together, lazily, without retaining a second model IR.
    pub fn hover(&self, target: SourceSpan, stop: &dyn millrace_base::Cancellation) -> Option<String> {
        let name = self.source_text(target)?;
        let file = target.source().file;
        let parsed = self.parse(file, stop).ok()??;
        let declaration = parsed.tree.token_at(target.range().start)?.parent()?;

        let label = match declaration.kind() {
            K::Parameter => "parameter",
            K::Generic => "generic parameter",
            K::Let | K::Loop => "local",
            K::Data => "data",
            K::DataRole => "dataset role",
            K::ResearchSample => "sample",
            K::Partition => "partition",
            kind => role(kind).unwrap_or("local"),
        };

        let mut text = if declaration.kind() == K::Path {
            format!("module {}", declaration.trimmed())
        } else {
            format!("{label} {name}")
        };

        if let Some(parameters) = declaration.child(K::Parameters) {
            append_signature(&mut text, parameters);
        }

        if let Some(annotation) = declaration.child(K::Type) {
            text.push_str(if declaration.child(K::Parameters).is_some() {
                " -> "
            } else {
                ": "
            });

            append_signature(&mut text, annotation);
        } else if let Some(model) = declaration.parent().filter(|n| n.kind() == K::Model)
            && declaration.kind() == K::Definition
        {
            let index = self.index(stop).ok()?;
            let module = index.module_for(file)?;
            let owner = model.name()?.text();
            let symbol = index.resolve(module, owner)?;
            let query = self.member_types.lock().unwrap().entry(symbol).or_default().clone();

            let types = query
                .get(stop, |cancel| {
                    cancel.check()?;

                    Ok(
                        millrace_binder::model_member_types(&index, module, owner, crate::procedure::evaluate_group)
                            .unwrap_or_default(),
                    )
                })
                .ok()?;

            if let Some(ty) = types.get(name) {
                text.push_str(": ");
                text.push_str(&type_label(ty));
            }
        }

        if let Some(documentation) = declaration.documentation() {
            text.push_str("\n\n");
            text.push_str(&documentation);
        }

        Some(text)
    }

    pub fn locate(&self, file: u64, position: Position) -> Option<(SourceSpan, SourceSpan)> {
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
