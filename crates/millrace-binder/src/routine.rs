//! Resolve one reachable set of callable specialisations into shared typed routines.
mod body;
mod boundary;
mod call;
mod collections;
mod expression;
mod inference;
mod information;
mod iteration;
mod library;
mod matching;
mod methods;
pub(crate) mod model;
mod nullable;
pub(crate) mod projection;
mod sampling;
mod timestamp;
mod views;

pub use library::CompiledModule;

pub use model::activation::{bind_activation, bind_variant, endpoints, periodic};
pub use model::creation::{bind_actor, bind_population};

use crate::index::issue;
use crate::{Index, Types};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_expression_ir::routine::{
    Action, Builtin as B, Data as V, Operation as Op, Routine, Routines, Slot, Statement,
};
use millrace_numerics::Number as N;
use millrace_symbols::{Domain as D, LocalScope, LocalSymbol, Parameters, Symbol, Type as T};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use millrace_type_checker::{assignable, intrinsic::result_type};
use std::collections::BTreeMap as Map;

type Checked<T> = Result<T, Issue>;

pub(crate) fn is_expr(n: Node<'_>) -> bool {
    matches!(
        n.kind(),
        K::Conditional | K::Or | K::And | K::Compare | K::Sum | K::Product | K::Unary | K::Power | K::Postfix
    )
}

pub(crate) fn expr(n: Node<'_>) -> Checked<Node<'_>> {
    n.parts().find(|p| is_expr(*p)).ok_or_else(|| issue(n, E::Missing))
}

fn type_node(n: Node<'_>) -> Checked<Node<'_>> {
    n.child(K::Type).ok_or_else(|| issue(n, E::Missing))
}

pub(crate) fn marker(n: Node<'_>, k: Token) -> bool {
    n.parts().any(|t| t.token_kind() == Some(k))
}

fn params(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child(K::Parameters)
        .into_iter()
        .flat_map(|x| x.parts())
        .filter(|p| p.kind() == K::Parameter)
}

fn args(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.parts().filter(|a| a.kind() == K::Argument)
}

pub(crate) fn name(n: Node<'_>) -> Checked<&str> {
    n.name().map(|t| t.text()).ok_or_else(|| issue(n, E::Missing))
}

#[derive(Clone)]
struct Instance<'a> {
    source: Node<'a>,
    symbol: Symbol,
    env: Parameters,
    signature: T,
}

struct World<'a> {
    projections: projection::Selections,
    composition: model::composition::Expansion,
    first: usize,
    current: Option<usize>,
    parents: Vec<Option<std::num::NonZeroUsize>>,
    types: Types<'a>,
    samplers: Map<usize, Vec<sampling::Binding>>,
    entries: Vec<Instance<'a>>,
    intern: Map<(Symbol, Vec<T>), usize>,
}

impl<'a> World<'a> {
    fn new(index: &'a Index, first: usize) -> Self {
        Self {
            projections: Default::default(),
            composition: Default::default(),
            first,
            current: None,
            parents: vec![],
            types: Types::new(index),
            samplers: Map::new(),
            entries: vec![],
            intern: Map::new(),
        }
    }

    fn instance(&mut self, symbol: Symbol, mut actuals: Vec<T>, at: Node<'a>) -> Checked<usize> {
        let n = self.types.index.node(&symbol).ok_or_else(|| issue(at, E::Unknown))?;
        let m = &symbol.module;

        let env = if n.kind() == K::Method {
            self.method_environment(m, n, &mut actuals)?
        } else {
            self.types.parameters(m, n, &mut actuals)?
        };

        self.intern_instance(n, symbol, actuals, env, at)
    }

    fn intern_instance(
        &mut self,
        n: Node<'a>,
        symbol: Symbol,
        actuals: Vec<T>,
        env: Parameters,
        at: Node<'a>,
    ) -> Checked<usize> {
        let m = &symbol.module;
        let key = (symbol.clone(), actuals);

        // Polymorphic recursion can expand a single source call into
        // infinitely many types. Check the instantiation path before reuse.
        if !env.is_empty() {
            let mut cursor = self.current;

            while let Some(i) = cursor {
                let ancestor = &self.entries[i];

                if ancestor.symbol == symbol {
                    if ancestor.env != env {
                        return Err(issue(at, E::Cycle).with_related(ancestor.source.significant_span()));
                    }

                    break;
                }

                cursor = self.parents[i].map(|p| p.get() - 1);
            }
        }

        if let Some(i) = self.intern.get(&key) {
            return Ok(*i);
        }

        if self.entries.len() >= 65536 {
            return Err(issue(at, E::ResourceLimit));
        }

        let result = if n.kind() == K::Nominal {
            T::Nominal(symbol.qualified().into(), key.1.clone().into())
        } else if n.kind() == K::Predicate {
            T::Bool
        } else {
            self.types.resolve(m, type_node(n)?, &env)?
        };

        let mut inputs = vec![];

        if n.kind() == K::Nominal {
            inputs.push(("row".into(), result.clone(), true));
        }

        let mut named = false;

        for p in params(n) {
            let pos = marker(p, Token::Pos);

            if pos && named {
                return Err(issue(p, E::InvalidCall));
            }

            named |= !pos;

            inputs.push((name(p)?.into(), self.types.resolve(m, type_node(p)?, &env)?, pos))
        }

        if n.kind() == K::Method && !marker(n, Token::Static) {
            inputs.push(("self".into(), env["Self"].clone(), false));
        }

        if let Some(clause) = n.child(K::Uses) {
            self.samplers
                .insert(self.entries.len(), sampling::bindings(n, clause, &inputs)?);
        }

        let signature = T::Callable(inputs.into(), result.into());
        let i = self.entries.len();

        self.parents.push(self.current.and_then(|i| std::num::NonZeroUsize::new(i + 1)));
        self.entries.push(Instance { source: n, symbol, env, signature });
        self.intern.insert(key, i);

        Ok(i)
    }
}

/// All concrete procedures that require checking when compiling a module.
pub fn module_roots(index: &Index, module: &str) -> Vec<Symbol> {
    let mut roots = vec![];

    for id in index.modules[module].visible.values().filter(|s| &*s.module == module) {
        let Some(n) = index.node(id) else {
            continue;
        };

        if n.kind() == K::Nominal && n.child(K::GenericList).is_none() {
            for method in n.parts().filter(|n| n.kind() == K::Method && n.child(K::GenericList).is_none()) {
                if let Some(label) = method.name() {
                    roots.push(Symbol::local(module, format!("{}.{}", id.name, label.text())));
                }
            }
        }

        if matches!(n.kind(), K::Constant | K::Predicate | K::Function) && n.child(K::GenericList).is_none() {
            roots.push(id.clone())
        }
    }

    roots.sort_unstable();
    roots.dedup();

    roots
}

pub fn bind_routines(index: &Index, roots: &[Symbol]) -> Checked<Routines> {
    let mut world = World::new(index, 0);
    let mut ir = Routines::default();

    for root in roots {
        let n = index.node(root).expect("roots from module index");

        if !matches!(n.kind(), K::Constant | K::Predicate | K::Function | K::Method) {
            return Err(issue(n, E::InvalidCall));
        }

        let i = world.instance(root.clone(), vec![], n)?;

        if n.kind() != K::Method && matches!(&world.entries[i].signature, T::Callable(args, _) if args.is_empty()) {
            ir.roots.push((root.qualified(), i))
        }
    }

    finish_world(world, ir)
}

fn expression_builder<'w, 'a>(world: &'w mut World<'a>, module: &str, n: Node<'a>) -> Builder<'w, 'a> {
    let symbol = Symbol::local(module, "<expression>");

    let inst = Instance {
        source: n,
        symbol,
        env: Map::new(),
        signature: T::Bool,
    };

    let f = Routine {
        name: "<expression>".into(),
        callable: false,
        parameters: Default::default(),
        slots: vec![],
        result: T::Bool,
        body: vec![],
    };

    Builder {
        world,
        members: None,
        guard_base: None,
        yielding: Vec::new(),
        snapshot_reads: false,
        allow_return: false,
        inst,
        f,
        scope: LocalScope::default(),
        depth: 0,
        defaults: vec![],
        known: Map::new(),
        guards: Vec::new(),
        invariants: Vec::new(),
        annotations: Map::new(),
    }
}

/// Check the same field and quantity contracts as record construction.
/// Preserve the VM boundary. External records cannot be trusted, so pass
/// the checked scalar inputs separately, in declared payload order.
pub(crate) fn row_validator<'a>(index: &'a Index, module: &str, row: &T, at: Node<'a>) -> Checked<Option<Routines>> {
    let mut world = World::new(index, 1);
    let mut b = expression_builder(&mut world, module, at);

    let (inst, fields) = b.fields(row, at)?;

    let slots: Vec<_> = fields.iter().map(|(_, ty, _)| b.slot(ty.clone())).collect();

    b.f.callable = true;
    b.check_fields(inst, &fields, &slots)?;

    if b.f.body.is_empty() {
        return Ok(None);
    }

    b.f.parameters = fields.into();

    let pass = b.emit(at, T::Bool, Op::Literal(V::Bool(true)));

    b.push(at, Action::Return(pass));

    let ir = Routines { entries: vec![b.f], ..Default::default() };

    finish_world(world, ir).map(Some)
}

/// Build a zero-input entry for a closed subexpression of a model.
/// Dependencies use the same specialisation table and VM as named functions.
pub fn closed<'a>(index: &'a Index, module: &str, n: Node<'a>, want: Option<&T>) -> Checked<Routines> {
    expression_with_view(index, module, n, want, None)
}

pub(crate) fn expression_with_view<'a>(
    index: &'a Index,
    module: &str,
    n: Node<'a>,
    want: Option<&T>,
    parameter: Option<(&str, T)>,
) -> Checked<Routines> {
    let mut world = World::new(index, 1);
    let mut b = expression_builder(&mut world, module, n);
    let has_view = parameter.is_some();

    let slot = if let Some((name, ty)) = parameter {
        b.f.callable = true;
        b.f.parameters = vec![(name.into(), ty.clone(), true)].into();

        let slot = b.slot(ty);

        b.scope.insert(name.to_owned(), LocalSymbol { slot, mutable: false });

        b.expect(n, want.ok_or_else(|| issue(n, E::Missing))?)?
    } else {
        b.value(n, want)?
    };

    b.f.result = b.ty(slot).clone();
    b.push(n, Action::Return(slot));

    let ir = Routines {
        ports: Vec::new(),
        entries: vec![b.f],
        roots: if has_view {
            vec![]
        } else {
            vec![("<expression>".to_string(), 0)]
        },
    };

    finish_world(world, ir)
}

fn finish_world(mut world: World<'_>, mut ir: Routines) -> Checked<Routines> {
    while ir.entries.len() < world.first + world.entries.len() {
        let current = ir.entries.len() - world.first;

        world.current = Some(current);

        let inst = world.entries[current].clone();

        if let Some(compiled) = world.types.index.library.get(inst.symbol.module.as_ref()).copied()
            && let Some(f) = compiled.link(&mut world, &inst)?
        {
            ir.entries.push(f);
            continue;
        }

        let T::Callable(parameters, out) = &inst.signature else {
            unreachable!()
        };

        let f = Routine {
            name: inst.symbol.qualified().into(),
            callable: inst.source.kind() != K::Constant,
            parameters: parameters.clone(),
            slots: parameters.iter().map(|(_, t, _)| t.clone()).collect(),
            result: (**out).clone(),
            body: vec![],
        };

        let n = inst.source;

        let mut b = Builder {
            world: &mut world,
            members: None,
            guard_base: None,
            yielding: Vec::new(),
            snapshot_reads: false,
            allow_return: false,
            inst,
            f,
            scope: LocalScope::default(),
            depth: 0,
            defaults: vec![],
            known: Map::new(),
            guards: Vec::new(),
            invariants: Vec::new(),
            annotations: Map::new(),
        };

        if n.kind() == K::Nominal {
            b.validate_row(n)?;
            ir.entries.push(b.f);
            continue;
        }

        b.receiver(n, None)?;

        for (slot, parameter) in params(n).enumerate() {
            if let Ok(e) = expr(parameter) {
                // Check the declaration once, in the preceding parameter scope.
                // Only an omitted argument emits runtime work at a call site.
                let ty = b.ty(slot).clone();

                b.default_value(e, &ty)?;
                b.f.body.clear();
                b.f.slots.truncate(b.f.parameters.len());
                b.known.clear();
            }

            b.bind(parameter, slot, false)?;
        }

        for (slot, parameter) in params(n).enumerate() {
            b.quantity(type_node(parameter)?, slot)?;
        }

        b.obligations(n, false)?;
        b.allow_return = matches!(n.kind(), K::Function | K::Method | K::Lambda);

        if let Some(block) = n.child(K::Block) {
            if !b.block(block)? {
                return Err(issue(block, E::Missing));
            }
        } else {
            b.finish(expr(n)?)?
        }

        ir.entries.push(b.f)
    }

    world.projections.interpret(&mut ir, world.first)?;

    Ok(ir)
}

struct YieldTarget {
    expected: Option<T>,
    result: Option<Slot>,
}

struct Builder<'w, 'a> {
    world: &'w mut World<'a>,
    guard_base: Option<usize>,
    yielding: Vec<YieldTarget>,
    snapshot_reads: bool,
    allow_return: bool,
    members: Option<&'w millrace_symbols::MemberScope>,
    inst: Instance<'a>,
    f: Routine,
    scope: LocalScope,
    depth: usize,
    defaults: Vec<millrace_source::SourceSpan>,
    known: Map<Slot, i64>,
    guards: Vec<Slot>,
    invariants: Vec<Symbol>,
    annotations: Map<Slot, Node<'a>>,
}

impl<'a> Builder<'_, 'a> {
    fn resolve(&mut self, n: Node<'a>) -> Checked<T> {
        self.world.types.resolve(&self.inst.symbol.module, n, &self.inst.env)
    }

    fn ty(&self, i: Slot) -> &T {
        &self.f.slots[i]
    }

    fn push(&mut self, n: Node<'a>, action: Action) {
        self.f.body.push(Statement { site: n.significant_span(), action })
    }

    fn slot(&mut self, ty: T) -> Slot {
        let i = self.f.slots.len();

        self.f.slots.push(ty);

        i
    }

    fn emit(&mut self, n: Node<'a>, ty: T, op: Op) -> Slot {
        let dst = self.slot(ty);

        if let Op::Literal(V::Num(N::Int(i))) = op {
            self.known.insert(dst, i);
        }

        self.push(n, Action::Set(dst, op));

        dst
    }

    fn apply(&mut self, n: Node<'a>, op: B, slots: &[Slot]) -> Checked<Slot> {
        let fixed = slots.get(1).and_then(|i| self.known.get(i)).copied();
        let args: Vec<_> = slots.iter().map(|&i| self.ty(i)).collect();
        let t = result_type(op, &args, fixed).ok_or_else(|| issue(n, E::TypeMismatch))?;
        let d = t.storage_domain();
        let out = self.emit(n, t, Op::Apply(op, slots.into(), d));

        if self.ty(out) == &T::number(D::Int)
            && let Some(&a) = self.known.get(&slots[0])
        {
            let value = millrace_type_checker::intrinsic::known_int(op, a, fixed);

            if let Some(k) = value {
                self.known.insert(out, k);
            }
        }

        Ok(out)
    }

    fn coerce(&mut self, n: Node<'a>, i: Slot, t: &T) -> Checked<Slot> {
        if let T::Nullable(inner) = t
            && !matches!(self.ty(i), T::Nullable(_))
        {
            let payload = self.coerce(n, i, inner)?;

            return Ok(self.emit(n, t.clone(), Op::Wrap(payload)));
        }

        if !assignable(t, self.ty(i)) {
            return Err(issue(n, E::TypeMismatch));
        }

        if matches!((t, self.ty(i)), (T::Number(D::Rational, _), T::Number(D::Int, _))) {
            self.apply(n, B::Widen, &[i])
        } else if t != self.ty(i) {
            Ok(self.emit(n, t.clone(), Op::Copy(i)))
        } else {
            Ok(i)
        }
    }

    fn default_value(&mut self, e: Node<'a>, ty: &T) -> Checked<Slot> {
        if self.defaults.contains(&e.span()) {
            return Err(issue(e, E::Cycle));
        }

        self.defaults.push(e.span());

        let yielding = std::mem::take(&mut self.yielding);

        let result = self.expect(e, ty);

        self.defaults.pop();
        self.yielding = yielding;

        result
    }

    fn expect(&mut self, n: Node<'a>, ty: &T) -> Checked<Slot> {
        let i = self.value(n, Some(ty))?;

        self.coerce(n, i, ty)
    }

    fn symbol(&self, n: Node<'a>, key: &str) -> Checked<Symbol> {
        self.world
            .types
            .index
            .resolve(&self.inst.symbol.module, key)
            .ok_or_else(|| issue(n, E::Unknown))
    }

    fn bind(&mut self, n: Node<'a>, slot: Slot, mutable: bool) -> Checked<()> {
        let key = name(n)?;

        if self.scope.contains_key(key) || (key == "self" && self.inst.source.kind() == K::Method) {
            return Err(issue(n, E::Duplicate));
        }

        self.scope.insert(key.into(), LocalSymbol { slot, mutable });

        Ok(())
    }
}
