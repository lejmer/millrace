//! Editor occurrences in a selector or argument list are relative to the
//! receiver or callee. Never resolve a label in the caller's lexical scope.
use super::{Index, K, Node, SourceSpan, SyntaxTree, path};

type Links = Vec<(SourceSpan, SourceSpan)>;

fn labels(owner: Node<'_>, arguments: Node<'_>, links: &mut Links) {
    let (signature, kind) = if arguments.kind() == K::Initializer {
        (owner, K::Field)
    } else {
        let Some(params) = owner
            .child(K::Parameters)
            .or_else(|| owner.child(K::Type)?.child(K::Parameters))
        else {
            return;
        };

        (params, K::Parameter)
    };

    for label in arguments.parts().filter(|a| a.kind() == K::Argument).filter_map(|a| a.name()) {
        if let Some(target) = signature
            .parts()
            .filter(|n| n.kind() == kind)
            .filter_map(|n| n.name())
            .find(|n| n.text() == label.text())
        {
            links.push((label.span(), target.span()));
        }
    }
}

impl Index {
    fn receiver<'a>(&'a self, declaration: Node<'a>) -> Option<Node<'a>> {
        if matches!(
            declaration.kind(),
            K::Nominal | K::Event | K::Enum | K::Model | K::Mechanism | K::Actor
        ) {
            return Some(declaration);
        }

        let ty = declaration.child(K::Type).unwrap_or(declaration);
        let reference = ty.child(K::Path)?;
        let module = self.module_for(reference.span().source().file)?;

        self.node(&self.resolve(module, &path(reference))?)
    }

    fn member<'a>(&'a self, receiver: Node<'a>, name: &str) -> Option<Node<'a>> {
        self.receiver(receiver)?.parts().find(|field| {
            matches!(
                field.kind(),
                K::Field
                    | K::Method
                    | K::Variant
                    | K::Output
                    | K::Definition
                    | K::Input
                    | K::ParameterPort
                    | K::Observation
                    | K::State
            ) && field.name().is_some_and(|label| label.text() == name)
        })
    }

    pub(super) fn member_links(
        &self,
        module: &str,
        tree: &SyntaxTree,
        declaration: Node<'_>,
        expr: Node<'_>,
        links: &mut Links,
    ) {
        let mut parts = expr.parts();

        let Some(head) = parts.next().filter(|n| n.kind() == K::Identifier) else {
            return;
        };

        let mut current = if head.text() == "self" && declaration.kind() == K::Nominal {
            Some(declaration)
        } else {
            self.linked_owner(tree, head)
        };

        // A qualified routine or constructor can have several namespace
        // segments. Only try module lookup until a value is selected.
        let mut qualified = None;
        let mut namespace = current.is_none_or(|n| n.kind() == K::Path);

        for part in parts {
            match part.kind() {
                K::Member => {
                    let Some(id) = part.name() else {
                        break;
                    };

                    current = if namespace {
                        let name = qualified.get_or_insert_with(|| head.text().to_owned());

                        name.push('.');
                        name.push_str(id.text());

                        self.resolve(module, name).and_then(|symbol| self.node(&symbol))
                    } else {
                        current.and_then(|symbol| self.member(symbol, id.text()))
                    };

                    if let Some(target) = current.and_then(|n| n.name()) {
                        links.push((id.span(), target.span()));
                    }

                    namespace = namespace && current.is_none_or(|n| n.kind() == K::Header);
                }
                K::Initializer | K::Arguments => {
                    let Some(owner) = current else {
                        break;
                    };

                    namespace = false;
                    labels(owner, part, links);
                }
                K::Specialise | K::Propagate => {}
                _ => break,
            }
        }
    }
}
