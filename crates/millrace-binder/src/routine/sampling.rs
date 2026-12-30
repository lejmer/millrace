//! A `uses` binding is a recipe for a call site. The callable itself
//! remains pure and has exactly its ordinary, fully explicit signature.
use super::*;
use crate::index::path;
use millrace_model_ir::economy::{Innovation, SampleIr};
use millrace_symbols::{
    MemberScope,
    clocks::{Draw, Primitive},
};

pub(super) struct Binding {
    parameter: usize,
    name: String,
    recipe: Recipe,
    site: millrace_source::SourceSpan,
}

fn literal(n: Node<'_>) -> Checked<String> {
    let mut tokens = n.significant().peekable();
    let negative = tokens.next_if(|t| t.token_kind() == Some(Token::Minus)).is_some();

    let magnitude = tokens
        .next()
        .filter(|t| matches!(t.kind(), K::Integer | K::Decimal))
        .ok_or_else(|| issue(n, E::InvalidCall))?;

    if tokens.next().is_some() {
        return Err(issue(n, E::InvalidCall));
    }

    let mut value = magnitude.text().replace('_', "");

    if negative {
        value.insert(0, '-')
    }

    Ok(value)
}

#[derive(Clone, Copy)]
enum Bound {
    Literal(i64),
    Parameter(usize),
}

#[derive(Clone, Copy)]
enum Recipe {
    Fixed(Primitive),
    Integer(Bound, Bound),
}

fn bound(n: Node<'_>, inputs: &[call::Input]) -> Checked<Bound> {
    let mut tokens = n.significant();

    if let Some(id) = tokens.next()
        && id.kind() == K::Identifier
        && tokens.next().is_none()
    {
        let i = inputs
            .iter()
            .position(|(key, _, _)| &**key == id.text())
            .ok_or_else(|| issue(n, E::Unknown))?;

        if inputs[i].1 != T::number(D::Int) {
            return Err(issue(n, E::TypeMismatch));
        }

        return Ok(Bound::Parameter(i));
    }

    literal(n)?.parse().map(Bound::Literal).map_err(|_| issue(n, E::Domain))
}

fn primitive(binding: Node<'_>, inputs: &[call::Input]) -> Checked<Recipe> {
    let law = binding.child(K::Path).ok_or_else(|| issue(binding, E::Missing))?;
    let list = binding.child(K::Arguments).ok_or_else(|| issue(binding, E::Missing))?;

    let integer = match path(law).as_str() {
        "UniformOpen" => false,
        "UniformInt" => true,
        _ => return Err(issue(law, E::Unknown)),
    };

    let labels = if integer {
        [("low", true), ("high", true)]
    } else {
        [("lower", true), ("upper", true)]
    };

    let mut values = [None; 2];

    for (i, n) in call::order(list, &labels)? {
        values[i] = Some(n);
    }

    let [Some(a), Some(b)] = values else {
        return Err(issue(list, E::Missing));
    };

    let domain = || issue(list, E::Domain);

    let primitive = if integer {
        match (bound(a, inputs)?, bound(b, inputs)?) {
            (Bound::Literal(low), Bound::Literal(high)) if low <= high => Primitive::Integer(low, high),
            (Bound::Literal(_), Bound::Literal(_)) => return Err(domain()),
            (low, high) => return Ok(Recipe::Integer(low, high)),
        }
    } else {
        let low = literal(a)?.parse().map_err(|_| domain())?;
        let high = literal(b)?.parse().map_err(|_| domain())?;

        millrace_type_checker::dynamics::clocks::open_interval(low, high).ok_or_else(domain)?
    };

    Ok(Recipe::Fixed(primitive))
}

/// Check the clause even on an ordinary call or an unused declaration.
pub(super) fn bindings(n: Node<'_>, clause: Node<'_>, inputs: &[call::Input]) -> Checked<Vec<Binding>> {
    let mut bindings = Map::new();

    for item in clause.parts().filter(|x| x.kind() == K::Innovation) {
        let key = name(item)?;

        let parameter = inputs
            .iter()
            .position(|(k, _, _)| &**k == key)
            .ok_or_else(|| issue(item, E::Unknown))?;

        let p = params(n).nth(parameter).ok_or_else(|| issue(item, E::Missing))?;

        if expr(p).is_ok() {
            return Err(issue(item, E::InvalidCall).with_related(p.significant_span()));
        }

        let recipe = primitive(item, inputs)?;

        let want = if matches!(recipe, Recipe::Integer(..) | Recipe::Fixed(Primitive::Integer(..))) {
            D::Int
        } else {
            D::Real
        };

        if inputs[parameter].1 != T::number(want) {
            return Err(issue(item, E::TypeMismatch).with_related(p.significant_span()));
        }

        let binding = Binding {
            parameter,
            name: key.into(),
            recipe,
            site: item.significant_span(),
        };

        if let Some(old) = bindings.insert(key, binding) {
            return Err(issue(item, E::Duplicate).with_related(old.site));
        }
    }

    if bindings.is_empty() {
        return Err(issue(clause, E::Missing));
    }

    // Bounds are ordinary arguments. Innovations must never depend on the
    // order in which the caller requests the components of a shared draw.
    for binding in bindings.values() {
        if let Recipe::Integer(a, b) = binding.recipe {
            for bound in [a, b] {
                if let Bound::Parameter(i) = bound
                    && bindings.contains_key(&*inputs[i].0)
                {
                    return Err(issue(clause, E::InvalidCall));
                }
            }
        }
    }

    Ok(bindings.into_values().collect())
}

pub(crate) type Groups = Map<String, Vec<(String, bool)>>;

pub(crate) fn couple(groups: &mut Groups, key: &str, layout: Vec<(String, bool)>, site: Node<'_>) -> Checked<()> {
    if key.contains('.') || groups.get(key).is_some_and(|prev| *prev != layout) {
        return Err(issue(site, E::InvalidCall));
    }

    groups.entry(key.into()).or_insert(layout);

    Ok(())
}

pub(super) struct Site<'a, 'b> {
    pub world: &'b mut World<'a>,
    pub scope: &'b Instance<'a>,
    pub members: &'b MemberScope,
    pub ir: &'b mut Routines,
    pub groups: &'b mut Groups,
}

impl<'a> Site<'a, '_> {
    pub fn bind(&mut self, member: Node<'a>, ty: &T) -> Checked<SampleIr> {
        let mut b = Builder::definition(self.world, self.scope, self.members, "<sample>");

        let (symbol, shared) = b.resolve_sampler(member)?;

        let (value, inputs) = b.sample_call(member, symbol, ty, &mut self.ir.ports)?;

        if let Some(group) = &shared {
            let layout = inputs.iter().map(|i| (i.name.clone(), i.source.integer())).collect();

            couple(self.groups, group, layout, member)?;
        }

        b.f.result = ty.clone();
        b.push(member, Action::Return(value));

        let entry = self.ir.entries.len();

        self.ir.entries.push(b.f);

        Ok(SampleIr {
            name: name(member)?.into(),
            shared,
            entry,
            inputs,
            site: member.significant_span(),
        })
    }
}

impl<'a> Builder<'_, 'a> {
    fn resolve_sampler(&self, site: Node<'a>) -> Checked<(Symbol, Option<String>)> {
        let mut paths = site.parts().filter(|n| n.kind() == K::Path);
        let source = paths.next().ok_or_else(|| issue(site, E::Missing))?;
        let symbol = self.symbol(source, &path(source))?;

        Ok((symbol, paths.next().map(path)))
    }

    fn sample_call(
        &mut self,
        n: Node<'a>,
        symbol: Symbol,
        want: &T,
        ports: &mut Vec<T>,
    ) -> Checked<(Slot, Box<[Innovation]>)> {
        let list = n.child(K::Arguments).ok_or_else(|| issue(n, E::Missing))?;

        let decl = self
            .world
            .types
            .index
            .node(&symbol)
            .filter(|d| d.kind() == K::Function && d.child(K::Uses).is_some())
            .ok_or_else(|| issue(n, E::InvalidCall))?;

        let actuals = if decl.child(K::GenericList).is_some() {
            self.infer(&symbol, decl, Some(list), Some(want), true)?
        } else {
            vec![]
        };

        let index = self.world.instance(symbol, actuals, n)?;
        let inst = self.world.entries[index].clone();

        let T::Callable(params, out) = inst.signature.clone() else {
            return Err(issue(n, E::InvalidCall));
        };

        if &*out != want {
            return Err(issue(n, E::TypeMismatch).with_related(decl.significant_span()));
        }

        let callee = self.emit(n, inst.signature.clone(), Op::Literal(V::Callable(self.world.first + index)));
        let mut generated = vec![None; params.len()];
        let mut sources = Vec::new();

        // Ports are canonical by component name. Evaluate generated arguments
        // in formal order so later defaults can use an earlier innovation.
        for binding in &self.world.samplers[&index] {
            generated[binding.parameter] = Some((ports.len(), binding.recipe));
            ports.push(params[binding.parameter].1.clone());
            sources.push(None);
        }

        let first = ports.len() - sources.len();
        let slots = self.explicit_arguments(list, &params, |i| generated[i].is_none())?;

        let arguments = self.complete_arguments(list, &params, Some(inst), slots, None, |builder, i, slots| {
            let Some((port, recipe)) = generated[i] else {
                return Ok(None);
            };

            let source = match recipe {
                Recipe::Fixed(p) => Draw::Fixed(p),
                Recipe::Integer(a, b) => {
                    let mut bound = |v| match v {
                        Bound::Parameter(i) => slots[i].ok_or_else(|| issue(n, E::InvalidCall)),
                        Bound::Literal(x) => Ok(builder.emit(n, T::number(D::Int), Op::Literal(V::Num(N::Int(x))))),
                    };

                    let low = bound(a)?;
                    let high = bound(b)?;

                    if let (Some(&l), Some(&h)) = (builder.known.get(&low), builder.known.get(&high))
                        && l <= h
                    {
                        Draw::Fixed(Primitive::Integer(l, h))
                    } else {
                        sources[port - first] = Some(Draw::IntegerRange);

                        return Ok(Some(builder.emit(n, params[i].1.clone(), Op::IntegerDraw { port, low, high })));
                    }
                }
            };

            sources[port - first] = Some(source);

            Ok(Some(builder.emit(n, params[i].1.clone(), Op::Port(port))))
        })?;

        let inputs = self.world.samplers[&index]
            .iter()
            .zip(sources)
            .enumerate()
            .map(|(i, (binding, source))| Innovation {
                name: binding.name.clone(),
                site: binding.site,
                source: source.expect("each generated parameter was bound"),
                port: first + i,
            })
            .collect();

        Ok((self.emit(n, want.clone(), Op::Call { callee, arguments }), inputs))
    }
}

impl<'a> Builder<'_, 'a> {
    /// Preserve the source sampler and its ordered primitive ports. Only
    /// the activation supplies the random coordinates.
    pub(super) fn model_sample(&mut self, site: Node<'a>, ty: T, ir: &mut Routines, address: &str) -> Checked<()> {
        let (symbol, shared) = self.resolve_sampler(site)?;

        let (slot, inputs) = self.sample_call(site, symbol, &ty, &mut ir.ports)?;

        self.f.result = ty;
        self.push(site, Action::Return(slot));

        let selections = &mut self.world.projections;
        let entry = ir.entries.len();

        let coordinate = if let Some(group) = &shared {
            let layout = inputs.iter().map(|i| (i.name.clone(), i.source.integer())).collect();

            couple(&mut selections.groups, group, layout, site)?;

            *selections.shared.entry(group.clone()).or_insert(entry)
        } else {
            entry
        };

        selections.coordinates.insert(entry, coordinate);

        selections.samples.push(SampleIr {
            name: address.into(),
            shared,
            entry,
            inputs,
            site: site.significant_span(),
        });

        Ok(())
    }
}
