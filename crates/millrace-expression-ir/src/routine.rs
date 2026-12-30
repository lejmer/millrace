//! Typed pure procedures shared by programmatic and text frontends.
use millrace_numerics::{Array, Number};
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type};
use std::sync::Arc;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Data {
    Bool(bool),
    Absent,
    Variant(Arc<millrace_symbols::Variant>),
    Num(Number),
    List(Arc<[Data]>),
    Record(Arc<[Data]>),
    Callable(usize),
    // Source arrays lower to Operation::Array. Keep VM-only variants after
    // serializable ones so binary variant indices remain contiguous.
    #[serde(skip)]
    Array(Array),
    #[serde(skip)]
    View(Arc<View>),
    #[serde(skip)]
    Collection(Arc<Collection>),
    #[serde(skip)]
    Bound(Arc<BoundSelection>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoundSelection {
    pub entry: usize,
    pub arguments: Box<[Option<Data>]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub map: bool,
    pub entries: millrace_base::Ordered<Entry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Data,
    pub value: Option<Data>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionOp {
    Count,
    Put,
    Include,
    Get,
    Contains,
    Remove,
    KeyAt,
    ValueAt,
    Probe,
}

mod view;

pub use view::{Cursor, View};

pub type Slot = usize;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Min,
    Max,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Neg,
    Not,
    Floor,
    Grid(millrace_numerics::Rounding),
    ToReal,
    Widen,
    Cartesian,
    RealPart,
    ImagPart,
    Sqrt,
    Exp,
    Ln,
    Cos,
    Length,
    Window,
    Project,
    AsOf,
    Last,
    Advance,
    Since,
    ExactRow,
    NextVersion,
    Stamp,
    Current,
    KnownAt,
    Collection(CollectionOp),
    Collect,
    Sort,
    Rows,
    Cols,
    Index,
    Transpose,
    Adjoint,
    Conj,
    Contract,
    Dot,
    Outer,
    Solve,
    Rank,
    Inverse,
    MatrixPower,
    Erfc,
    Sin,
    Fourier,
}

impl Builtin {
    pub fn arity(self) -> usize {
        use Builtin::{
            Adjoint, Cols, Conj, Cos, Exp, Floor, ImagPart, Inverse, Length, Ln, Neg, Not, Rank, RealPart, Rows, Sqrt,
            ToReal, Transpose, Widen,
        };

        if matches!(
            self,
            Self::Collect | Self::Sort | Self::Last | Self::Advance | Self::NextVersion | Self::Stamp | Self::Current
        ) {
            return 1;
        }

        if self == Self::Collection(CollectionOp::Count) {
            return 1;
        }

        if matches!(self, Self::Window | Self::ExactRow | Self::Collection(CollectionOp::Put)) {
            return 3;
        }

        if matches!(
            self,
            Neg | Not
                | Floor
                | ToReal
                | Widen
                | RealPart
                | ImagPart
                | Sqrt
                | Exp
                | Ln
                | Cos
                | Self::Sin
                | Self::Fourier
                | Self::Erfc
                | Length
                | Rows
                | Cols
                | Transpose
                | Adjoint
                | Conj
                | Rank
                | Inverse
        ) {
            1
        } else {
            2
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Operation {
    Literal(Data),
    Copy(Slot),
    PerSecond(Slot),
    Apply(Builtin, Box<[Slot]>, Option<Domain>),
    Call {
        callee: Slot,
        arguments: Box<[Slot]>,
    },
    /// A finite, pre-specialized dispatch table for a model-valued parameter.
    Interpret {
        model: Slot,
        targets: Arc<[(usize, usize)]>,
    },
    /// Attach values in residual parameter order, without activating the selection.
    Bind {
        model: Slot,
        values: Box<[(usize, Slot)]>,
    },
    Constant(usize),
    /// Immutable port in the enclosing model activation.
    Port(usize),
    /// Addressed integer innovation over the caller's inclusive interval.
    IntegerDraw {
        port: usize,
        low: Slot,
        high: Slot,
    },
    Sequence(Box<[Slot]>),
    Record(Box<[Slot]>),
    Array(millrace_numerics::Shape, Domain, Box<[Slot]>),
    Field(Slot, usize),
    /// A zero in the nominal coordinate system of the destination.
    Origin,
    Wrap(Slot),
    Present(Slot),
    Payload(Slot),
}

/// An information source names an existing declaration. Checking it never
/// forces evaluation of the source.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlowSource {
    Parameter(Slot),
    Definition(usize),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct FlowCheck {
    pub guard: Option<Slot>,
    pub value: Slot,
    pub sources: Box<[FlowSource]>,
    pub only: bool,
    pub negated: bool,
    pub proof: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Action {
    Information(Box<FlowCheck>),
    Set(Slot, Operation),
    Assert(Slot, bool),
    Return(Slot),
    /// A lexical result boundary. All normally completing paths yield.
    Block {
        result: Slot,
        body: Vec<Statement>,
    },
    Yield(Slot, usize),
    If {
        test: Slot,
        yes: Vec<Statement>,
        no: Vec<Statement>,
    },
    /// Re-evaluate the linear prefix before each test. The suffix sees
    /// that prefix's temporaries, while callers see no local bindings.
    While {
        test: Slot,
        prefix: usize,
        body: Vec<Statement>,
    },
    For {
        item: Slot,
        source: Slot,
        end: Option<Slot>,
        inclusive: bool,
        body: Vec<Statement>,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Statement {
    pub site: SourceSpan,
    pub action: Action,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Routine {
    /// A source procedure consumes call depth and work. A shared definition does not.
    pub callable: bool,
    pub name: Arc<str>,
    pub parameters: millrace_symbols::Inputs,
    pub slots: Vec<Type>,
    pub result: Type,
    pub body: Vec<Statement>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Routines {
    pub ports: Vec<Type>,
    pub entries: Vec<Routine>,
    pub roots: Vec<(String, usize)>,
}

impl std::fmt::Display for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bound(_) => f.write_str("<model>"),
            Self::Absent => f.write_str("none"),
            Self::View(_) => f.write_str("<view>"),
            Self::Collection(c) => {
                f.write_str(if c.map {
                    "Map {"
                } else {
                    "Set {"
                })?;

                for (i, e) in c.entries.iter().enumerate() {
                    if i != 0 {
                        f.write_str(", ")?;
                    }

                    e.key.fmt(f)?;

                    if let Some(value) = &e.value {
                        write!(f, " = {value}")?;
                    }
                }

                f.write_str("}")
            }
            Self::Bool(b) => b.fmt(f),
            Self::Variant(v) => write!(f, "{}.{}", v.owner, v.label),
            Self::Num(n) => n.fmt(f),
            Self::Array(a) => a.fmt(f),
            Self::Callable(i) => write!(f, "<function {i}>"),
            Self::List(seq) | Self::Record(seq) => {
                let (l, r) = if matches!(self, Self::List(_)) {
                    ("[", "]")
                } else {
                    ("(", ")")
                };

                f.write_str(l)?;

                for (i, value) in seq.iter().enumerate() {
                    if i != 0 {
                        f.write_str(", ")?
                    }

                    value.fmt(f)?
                }

                f.write_str(r)
            }
        }
    }
}
