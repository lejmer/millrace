//! A `uses` binding is a recipe for a call site. The callable itself
//! remains pure and has exactly its ordinary, fully explicit signature.
use super::*;
use crate::index::path;
use millrace_model_ir::economy::{CreationLaw, Innovation, SampleIr, SampleTransform};
use millrace_symbols::{MemberScope, clocks::Primitive};

pub(super) struct Binding {
    parameter: usize,
    name: String,
    primitive: Primitive,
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

fn primitive(binding: Node<'_>) -> Checked<Primitive> {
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

    let mut values = [String::new(), String::new()];

    for (i, n) in call::order(list, &labels)? {
        values[i] = literal(n)?;
    }

    let [a, b] = values;

    let domain = || issue(list, E::Domain);

    if integer {
        let low = a.parse().map_err(|_| domain())?;
        let high = b.parse().map_err(|_| domain())?;

        if low > high {
            return Err(domain());
        }

        Ok(Primitive::Integer(low, high))
    } else {
        let low = a.parse().map_err(|_| domain())?;
        let high = b.parse().map_err(|_| domain())?;

        millrace_type_checker::dynamics::clocks::open_interval(low, high).ok_or_else(domain)
    }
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

        let primitive = primitive(item)?;

        let want = if matches!(primitive, Primitive::Integer(..)) {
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
            primitive,
            site: item.significant_span(),
        };

        if let Some(old) = bindings.insert(key, binding) {
            return Err(issue(item, E::Duplicate).with_related(old.site));
        }
    }

    if bindings.is_empty() {
        return Err(issue(clause, E::Missing));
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

pub(crate) fn entries(index: &Index, module: &str, n: Node<'_>, handler: bool) -> usize {
    if n.child(K::Path).and_then(|p| index.resolve(module, &path(p))).is_some() {
        1
    } else {
        usize::from(handler) + n.child(K::Arguments).map_or(0, |a| args(a).count())
    }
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
        let mut paths = member.parts().filter(|p| p.kind() == K::Path).map(path);
        let law = paths.next().ok_or_else(|| issue(member, E::Missing))?;
        let shared = paths.next();

        let transform = if let Some(symbol) = self.world.types.index.resolve(&self.scope.symbol.module, &law) {
            let mut b = Builder::definition(self.world, self.scope, self.members, "<sample>");

            let (value, inputs) = b.sample_call(member, symbol, ty, &mut self.ir.ports)?;

            if let Some(group) = &shared {
                let layout = inputs
                    .iter()
                    .map(|i| (i.name.clone(), matches!(i.primitive, Primitive::Integer(..))))
                    .collect();

                couple(self.groups, group, layout, member)?;
            }

            b.f.result = ty.clone();
            b.push(member, Action::Return(value));

            let entry = self.ir.entries.len();

            self.ir.entries.push(b.f);

            SampleTransform::Function { entry, inputs }
        } else {
            let (law, params) = builtin(member, &law, ty)?;

            if let Some(group) = &shared {
                couple(
                    self.groups,
                    group,
                    vec![(String::new(), law == CreationLaw::UniformInt)],
                    member,
                )?;
            }

            let mut arguments = Vec::with_capacity(params.len());

            for (arg, t) in params {
                let mut b = Builder::definition(self.world, self.scope, self.members, "<sample argument>");
                let value = b.expect(expr(arg)?, &t)?;

                b.f.result = t;
                b.push(arg, Action::Return(value));
                arguments.push(self.ir.entries.len());
                self.ir.entries.push(b.f);
            }

            SampleTransform::Builtin { law, arguments }
        };

        Ok(SampleIr {
            name: name(member)?.into(),
            shared,
            transform,
            site: member.significant_span(),
        })
    }
}

impl<'a> Builder<'_, 'a> {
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
        let bindings = &self.world.samplers[&index];
        let mut provided = Vec::with_capacity(bindings.len());
        let mut inputs = Vec::with_capacity(bindings.len());

        for binding in bindings.iter() {
            let ty = params[binding.parameter].1.clone();
            let port = ports.len();

            ports.push(ty.clone());
            provided.push((binding.parameter, port, ty));

            inputs.push(Innovation {
                name: binding.name.clone(),
                site: binding.site,
                primitive: binding.primitive,
                port,
            });
        }

        let supplied = provided
            .into_iter()
            .map(|(i, port, t)| (i, self.emit(n, t, Op::Port(port))))
            .collect::<Vec<_>>();

        let arguments = self.bind_arguments(list, &params, Some(inst), &supplied)?;

        Ok((
            self.emit(n, want.clone(), Op::Call { callee, arguments }),
            inputs.into_boxed_slice(),
        ))
    }
}

type BuiltinSignature<'a> = (CreationLaw, Vec<(Node<'a>, T)>);

fn builtin<'a>(member: Node<'a>, law: &str, ty: &T) -> Checked<BuiltinSignature<'a>> {
    let int = T::number(D::Int);
    let real = T::number(D::Real);

    let (kind, signature) = match law {
        "Bernoulli" if *ty == T::Bool => (CreationLaw::Bernoulli, vec![("probability", real)]),
        "UniformInt" if *ty == int => (CreationLaw::UniformInt, vec![("low", int.clone()), ("high", int)]),
        "Pick" if matches!(ty, T::Number(..) | T::Bool) => (
            CreationLaw::Pick,
            vec![
                ("low", ty.clone()),
                ("high", ty.clone()),
                ("probability", real),
            ],
        ),
        "Pick" | "Bernoulli" | "UniformInt" => return Err(issue(member, E::TypeMismatch)),
        _ => return Err(issue(member, E::Unknown)),
    };

    let mut supplied = Map::new();

    for arg in args(member.child(K::Arguments).ok_or_else(|| issue(member, E::Missing))?) {
        if supplied.insert(name(arg)?, arg).is_some() {
            return Err(issue(arg, E::Duplicate));
        }
    }

    let mut arguments = Vec::new();

    for (k, t) in signature {
        let arg = supplied.remove(k).ok_or_else(|| issue(member, E::Missing))?;

        arguments.push((arg, t));
    }

    if !supplied.is_empty() {
        return Err(issue(member, E::Unknown));
    }

    Ok((kind, arguments))
}

impl<'a> Builder<'_, 'a> {
    /// Preserve the source sampler and its ordered primitive ports. Only
    /// the activation supplies the random coordinates.
    pub(super) fn model_sample(&mut self, site: Node<'a>, ty: T, ir: &mut Routines, address: &str) -> Checked<()> {
        let mut paths = site.parts().filter(|n| n.kind() == K::Path).map(path);
        let source = paths.next().ok_or_else(|| issue(site, E::Missing))?;
        let shared = paths.next();
        let symbol = self.symbol(site, &source)?;

        let (slot, inputs) = self.sample_call(site, symbol, &ty, &mut ir.ports)?;

        self.f.result = ty;
        self.push(site, Action::Return(slot));

        let selections = &mut self.world.projections;
        let entry = ir.entries.len();

        let coordinate = if let Some(group) = &shared {
            let layout = inputs
                .iter()
                .map(|i| (i.name.clone(), matches!(i.primitive, Primitive::Integer(..))))
                .collect();

            couple(&mut selections.groups, group, layout, site)?;

            *selections.shared.entry(group.clone()).or_insert(entry)
        } else {
            entry
        };

        selections.coordinates.insert(entry, coordinate);

        selections.samples.push(SampleIr {
            name: address.into(),
            shared,
            transform: SampleTransform::Function { entry, inputs },
            site: site.significant_span(),
        });

        Ok(())
    }
}
