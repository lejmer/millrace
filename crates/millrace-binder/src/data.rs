//! Bind source schemas and external names without opening providers.
use crate::{
    Index, Types,
    index::{issue, path},
    routine::name,
};
use millrace_core::ColumnId;
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_model_ir::data::{Column, Provider, Role, Source};
use millrace_symbols::{Domain, Encoding, Parameters, Symbol, Type};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Checked<T> = Result<T, Issue>;

fn child(n: Node<'_>, k: K) -> Checked<Node<'_>> {
    n.child(k).ok_or_else(|| issue(n, E::Missing))
}

fn reference(index: &Index, module: &str, p: Node<'_>) -> Checked<Symbol> {
    index.resolve(module, &path(p)).ok_or_else(|| issue(p, E::Unknown))
}

fn text(index: &Index, module: &str, n: Node<'_>) -> Checked<Arc<str>> {
    let value = index.text_value(module, n)?;

    if value.is_empty() || value.contains('\0') {
        return Err(issue(n, E::Domain));
    }

    Ok(value)
}

struct Schema {
    id: Symbol,
    arguments: Vec<Type>,
    row: Type,
    columns: Vec<Column>,
}

impl Schema {
    fn resolve(types: &mut Types<'_>, module: &str, at: Node<'_>) -> Checked<Self> {
        let t = child(at, K::Type)?;
        let index = types.index;
        let id = reference(index, module, child(t, K::Path)?)?;

        let n = index
            .node(&id)
            .filter(|n| n.kind() == K::Dataset)
            .ok_or_else(|| issue(t, E::TypeMismatch))?;

        let mut arguments = types.args(module, t, &Parameters::new())?;
        let env = types.parameters(&id.module, n, &mut arguments)?;

        let (row, columns) = fields(types, &id.module, n, &env)?;

        Ok(Self { id, arguments, row, columns })
    }

    fn map(&mut self, index: &Index, module: &str, at: Node<'_>) -> Checked<()> {
        let mut names = BTreeMap::new();

        for item in at.parts().filter(|n| n.kind() == K::ColumnMap) {
            let target = item
                .parts()
                .find(|p| matches!(p.kind(), K::Path | K::String))
                .ok_or_else(|| issue(item, E::Missing))?;

            if item.child(K::Integer).is_some() {
                return Err(issue(item, E::TypeMismatch));
            }

            let physical = text(index, module, target)?;

            if names.insert(name(item)?, (physical, item)).is_some() {
                return Err(issue(item, E::Duplicate));
            }
        }

        let mut seen = BTreeMap::new();

        for field in &mut self.columns {
            if let Some((physical, site)) = names.remove(&*field.name) {
                field.physical = physical;
                field.site = site.significant_span();

                if site.parts().any(|p| p.token_kind() == Some(Token::Via)) {
                    let path = site
                        .parts()
                        .filter(|n| n.kind() == K::Path)
                        .last()
                        .ok_or_else(|| issue(site, E::Missing))?;

                    let symbol = reference(index, module, path)?;

                    let decl = index
                        .node(&symbol)
                        .filter(|n| n.kind() == K::Mapping)
                        .ok_or_else(|| issue(path, E::TypeMismatch))?;

                    let (ty, encoding) = encoding(index, &symbol.module, decl)?;

                    let expected = match &field.ty {
                        Type::Nullable(t) => t.as_ref(),
                        t => t,
                    };

                    if expected != &ty {
                        return Err(issue(path, E::TypeMismatch).with_related(decl.significant_span()));
                    }

                    field.encoding = Some(encoding.into());
                }
            }

            let inner = match &field.ty {
                Type::Nullable(t) => t.as_ref(),
                t => t,
            };

            if field.encoding.is_none() && matches!(inner, Type::Enum(_)) {
                return Err(Issue::new(field.site, E::Missing));
            }

            if let Some(previous) = seen.insert(field.physical.clone(), field.site) {
                return Err(Issue::new(field.site, E::Duplicate).with_related(previous));
            }
        }

        if let Some((_, n)) = names.into_values().next() {
            return Err(issue(n, E::Unknown));
        }

        Ok(())
    }
}

fn fields(types: &mut Types<'_>, module: &str, n: Node<'_>, env: &Parameters) -> Checked<(Type, Vec<Column>)> {
    let index = types.index;
    let target = child(n, K::Type)?;
    let id = reference(index, module, child(target, K::Path)?)?;

    let decl = index
        .node(&id)
        .filter(|n| n.kind() == K::Nominal && n.child(K::Field).is_some())
        .ok_or_else(|| issue(target, E::TypeMismatch))?;

    let row = types.resolve(module, target, env)?;
    let mut args = types.args(module, target, env)?;
    let context = types.parameters(&id.module, decl, &mut args)?;
    let mut seen = BTreeSet::new();
    let mut roles = BTreeSet::new();
    let mut columns = vec![];

    for field in n.parts().filter(|p| p.kind() == K::DataRole) {
        let mut parts = field.parts();
        let kind = parts.next().and_then(|p| p.token_kind());
        let label = parts.next().ok_or_else(|| issue(field, E::Missing))?;
        let ty = types.resolve(module, child(field, K::Type)?, env)?;
        let integer = ty == Type::number(Domain::Int);
        let instant = millrace_symbols::known::instant(&ty);

        let role = match kind {
            Some(Token::Key) if integer => Role::Sequence,
            Some(Token::Revision) if integer => Role::Revision,
            Some(Token::Time) if instant => Role::Event,
            Some(Token::Available) if instant => Role::Available,
            _ => return Err(issue(field, E::TypeMismatch)),
        };

        if !seen.insert(label.text().to_owned()) || !roles.insert(role) {
            return Err(issue(field, E::Duplicate));
        }

        let name: Arc<str> = label.text().into();

        columns.push(Column {
            encoding: None,
            physical: name.clone(),
            name,
            ty,
            role,
            site: field.significant_span(),
        });
    }

    if !roles.contains(&Role::Event) || !roles.contains(&Role::Available) {
        return Err(issue(n, E::Missing));
    }

    for (i, field) in decl.parts().filter(|p| p.kind() == K::Field).enumerate() {
        let ty = types.resolve(&id.module, child(field, K::Type)?, &context)?;
        let name: Arc<str> = name(field)?.into();

        if !seen.insert(name.to_string()) {
            return Err(issue(field, E::Duplicate));
        }

        columns.push(Column {
            encoding: None,
            physical: name.clone(),
            name,
            ty,
            role: Role::Value(ColumnId(i as u64)),
            site: field.significant_span(),
        });
    }

    Ok((row, columns))
}

fn frequency(
    index: &Index,
    module: &str,
    source: Node<'_>,
    evaluate: crate::scalar::Evaluate,
) -> Checked<millrace_symbols::time::Frequency> {
    use millrace_expression_ir::routine::Data;
    use millrace_numerics::Number;
    use millrace_symbols::time::Frequency;

    let Some(arg) = source.child(K::Argument) else {
        return Ok(Frequency::SECOND);
    };

    if name(arg)? != "granularity" {
        return Err(issue(arg, E::InvalidCall));
    }

    let at = crate::routine::expr(arg)?;
    let ir = crate::routine::closed(index, module, at, None)?;

    if ir.entries[ir.roots[0].1].result == Type::duration()
        && let Data::Num(Number::Ratio(q)) = evaluate(&ir, at.significant_span())?
    {
        return Frequency::from_step(q).ok_or_else(|| issue(at, E::Domain));
    }

    Err(issue(at, E::TypeMismatch))
}

pub fn bind(index: &Index, module: &str, n: Node<'_>, evaluate: crate::scalar::Evaluate) -> Checked<Source> {
    let mut types = Types::new(index);
    let mut schema = Schema::resolve(&mut types, module, n)?;
    let source = child(n, K::Provider)?;

    let provider = match path(child(source, K::Path)?).as_str() {
        "Parquet" => Provider::Parquet,
        "Csv" => Provider::Csv,
        _ => return Err(issue(source, E::Unknown)),
    };

    let location = source
        .parts()
        .filter(|p| matches!(p.kind(), K::String | K::Path))
        .nth(1)
        .ok_or_else(|| issue(source, E::Missing))?;

    if let Some(p) = n.child(K::Path) {
        let map = reference(index, module, p)?;

        let decl = index
            .node(&map)
            .filter(|d| d.kind() == K::Mapping)
            .ok_or_else(|| issue(p, E::TypeMismatch))?;

        let other = Schema::resolve(&mut types, &map.module, decl)?;

        if schema.id != other.id || schema.arguments != other.arguments {
            return Err(issue(p, E::TypeMismatch).with_related(decl.significant_span()));
        }

        schema.map(index, &map.module, decl)?;
    } else {
        schema.map(index, module, n)?;
    }

    let validator = crate::routine::row_validator(index, module, &schema.row, n)?;

    Ok(Source {
        validator: validator.map(Arc::new),
        name: name(n)?.into(),
        schema: schema.id,
        arguments: schema.arguments,
        row: schema.row,
        columns: schema.columns,
        provider,
        frequency: frequency(index, module, source, evaluate)?,
        location: text(index, module, location)?,
        site: n.significant_span(),
    })
}

pub fn check(index: &Index, module: &str, decl: Node<'_>, evaluate: crate::scalar::Evaluate) -> Checked<()> {
    let mut types = Types::new(index);

    match decl.kind() {
        K::Dataset if decl.child(K::GenericList).is_none() => {
            fields(&mut types, module, decl, &Parameters::new())?;
        }
        K::Mapping if decl.parts().filter(|p| p.kind() == K::Type).count() == 2 => {
            crate::routine::projection::validate(index, module, decl)?;
        }
        K::Mapping => {
            let t = child(decl, K::Type)?;
            let target = reference(index, module, child(t, K::Path)?)?;

            if index.node(&target).is_some_and(|n| n.kind() == K::Dataset) {
                Schema::resolve(&mut types, module, decl)?.map(index, module, decl)?;
            } else {
                encoding(index, module, decl)?;
            }
        }
        K::Experiment | K::Scenario => {
            let mut sources = crate::samples::Sources::new();

            for d in decl.parts().filter(|d| d.kind() == K::Data) {
                let source = bind(index, module, d, evaluate)?;

                if sources.insert(source.name.clone(), Arc::new(source)).is_some() {
                    return Err(issue(d, E::Duplicate));
                }
            }

            // Inclusions are resolved by study expansion in the caller's context.
            if decl.kind() == K::Scenario && decl.child(K::Import).is_none() {
                let mut samples = crate::samples::Samples::new();

                for n in decl.parts().filter(|p| p.kind() == K::ResearchSample) {
                    crate::samples::Context { index, module, evaluate }.bind(n, &sources, &mut samples)?;
                }
            }
        }
        _ => {}
    }

    Ok(())
}

pub(crate) fn encoding(index: &Index, module: &str, decl: Node<'_>) -> Checked<(Type, Encoding)> {
    let ty = Types::new(index).resolve(module, child(decl, K::Type)?, &Parameters::new())?;

    let Type::Enum(domain) = &ty else {
        return Err(issue(decl, E::TypeMismatch));
    };

    let mut keys = BTreeSet::new();
    let mut numbers = BTreeMap::new();
    let mut labels = BTreeMap::new();

    for entry in decl.parts().filter(|n| n.kind() == K::ColumnMap) {
        let key = name(entry)?;
        let variant = domain.variants.get(key).ok_or_else(|| issue(entry, E::Unknown))?;

        if !keys.insert(key) {
            return Err(issue(entry, E::Duplicate));
        }

        if entry.parts().any(|p| p.token_kind() == Some(Token::Via)) {
            return Err(issue(entry, E::TypeMismatch));
        }

        let duplicate = if let Some(value) = entry.child(K::Integer) {
            let mut raw = value.text().replace('_', "");

            if entry.parts().any(|t| t.token_kind() == Some(Token::Minus)) {
                raw.insert(0, '-');
            }

            let code = raw.parse::<i64>().map_err(|_| issue(value, E::Domain))?;

            numbers.insert(code, variant.code as usize).is_some()
        } else {
            let value = entry
                .parts()
                .find(|p| matches!(p.kind(), K::String | K::Path))
                .ok_or_else(|| issue(entry, E::Missing))?;

            labels.insert(text(index, module, value)?, variant.code as usize).is_some()
        };

        if duplicate {
            return Err(issue(entry, E::Duplicate));
        }

        if !labels.is_empty() && !numbers.is_empty() {
            return Err(issue(entry, E::TypeMismatch));
        }
    }

    if keys.len() != domain.variants.len() {
        return Err(issue(decl, E::Missing));
    }

    Ok((
        ty,
        if numbers.is_empty() {
            Encoding::Text(labels)
        } else {
            Encoding::Integer(numbers)
        },
    ))
}
