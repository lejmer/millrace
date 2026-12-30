use crate::TokenKind;
use std::sync::Arc;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Kind {
    Space,
    Comment,
    Identifier,
    Keyword,
    Integer,
    Decimal,
    String,
    Clock,
    Symbol,
    Invalid,
    Missing,
    Skipped,
    Header,
    Import,
    Declaration,
    Alias,
    Nominal,
    Method,
    Opaque,
    Dimension,
    Unit,
    Quantity,
    CoordinateSpace,
    ResearchSample,
    Partition,
    Dataset,
    DataRole,
    Mapping,
    ColumnMap,
    OperationMap,
    Interpret,
    Data,
    Provider,
    Point,
    Enum,
    Variant,
    Lambda,
    Match,
    Case,
    Pattern,
    Propagate,
    TextConstant,
    Constant,
    Function,
    Predicate,
    Model,
    Event,
    Link,
    Start,
    Send,
    When,
    Effects,
    Actor,
    Resource,
    Role,
    Owner,
    Population,
    Sample,
    Uses,
    Innovation,
    EventOutput,
    Mechanism,
    Scenario,
    Experiment,
    Query,
    Hypothesis,
    Path,
    Selection,
    Type,
    TypeArguments,
    GenericList,
    Generic,
    UnitProduct,
    UnitFactor,
    Parameters,
    Parameter,
    Contract,
    Guard,
    Field,
    Input,
    ParameterPort,
    Observation,
    Definition,
    Output,
    Instance,
    Premise,
    Metadata,
    State,
    Driver,
    Trigger,
    Schedule,
    Occurrence,
    Process,
    Periodic,
    Check,
    Next,
    Advance,
    Substitution,
    Transfer,
    Posting,
    Block,
    Let,
    Assign,
    If,
    Loop,
    Return,
    Yield,
    BlockExpression,
    Range,
    Conditional,
    Or,
    And,
    Compare,
    Sum,
    Product,
    Unary,
    Power,
    DurationLiteral,
    Postfix,
    Group,
    Sequence,
    Arguments,
    Initializer,
    Argument,
    Index,
    Member,
    Specialise,
    Transpose,
    Binding,
    Domain,
    Intervention,
    Arm,
    Given,
    Expect,
    Candidate,
    Target,
    Record,
    Derive,
    Prove,
    Find,
    Explain,
    Trailing,
}

impl Kind {
    pub fn trivia(self) -> bool {
        matches!(self, Self::Space | Self::Comment)
    }

    pub fn token(self) -> bool {
        (self as u8) < Self::Skipped as u8
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Eq, PartialEq)]
pub struct GreenBlock(pub(crate) Arc<[Entry]>);

impl GreenBlock {
    pub fn width(&self) -> u32 {
        self.0[0].end
    }

    pub fn kind(&self) -> Kind {
        self.0[0].kind
    }

    pub fn ptr_eq(&self, b: &Self) -> bool {
        Arc::ptr_eq(&self.0, &b.0)
    }

    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.0)
    }

    pub fn entries(&self) -> usize {
        self.0.len()
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Entry {
    pub kind: Kind,
    pub token: Option<TokenKind>,
    pub start: u32,
    pub end: u32,
    pub after: u32,
    pub parent: u32,
}

/// Build a preorder arena. Subtree end indices allow constant-time sibling jumps.
#[derive(Default)]
pub struct GreenBuilder {
    nodes: Vec<Entry>,
    cursor: u32,
    parent: Option<u32>,
}

/// A position within the current open parent of a green block.
pub struct Checkpoint {
    len: usize,
    cursor: u32,
    parent: Option<u32>,
}

impl GreenBuilder {
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            len: self.nodes.len(),
            cursor: self.cursor,
            parent: self.parent,
        }
    }

    /// Discard completed siblings while preserving the allocated storage.
    pub fn rewind(&mut self, checkpoint: Checkpoint) {
        assert_eq!(self.parent, checkpoint.parent);
        assert!(self.nodes.len() >= checkpoint.len);
        self.nodes.truncate(checkpoint.len);
        self.cursor = checkpoint.cursor;
    }

    pub fn start(&mut self, kind: Kind) {
        let i = u32::try_from(self.nodes.len()).expect("syntax block capacity");

        self.nodes.push(Entry {
            kind,
            token: None,
            start: self.cursor,
            end: self.cursor,
            after: i + 1,
            parent: self.parent.unwrap_or(u32::MAX),
        });

        self.parent = Some(i)
    }

    pub fn finish(&mut self) {
        let i = self.parent.expect("unbalanced green builder") as usize;
        let len = self.nodes.len() as u32;
        let node = &mut self.nodes[i];

        node.after = len;
        node.end = self.cursor;
        self.parent = (node.parent != u32::MAX).then_some(node.parent);
    }

    pub fn token(&mut self, kind: TokenKind, width: u32) {
        self.push_token(kind, kind.category(), width)
    }

    /// A contextual word used as a name retains its exact lexical kind.
    pub fn identifier(&mut self, kind: TokenKind, width: u32) {
        debug_assert!(kind.is_identifier());

        self.push_token(kind, Kind::Identifier, width)
    }

    fn push_token(&mut self, kind: TokenKind, category: Kind, width: u32) {
        self.leaf(category, width);

        self.nodes.last_mut().unwrap().token = Some(kind)
    }

    pub fn leaf(&mut self, kind: Kind, width: u32) {
        self.start(kind);
        self.cursor = self.cursor.checked_add(width).expect("source exceeds byte limit");

        self.finish()
    }

    pub fn seal(&mut self) -> GreenBlock {
        assert!(self.parent.is_none() && !self.nodes.is_empty());
        assert_eq!(self.nodes[0].after as usize, self.nodes.len());
        self.cursor = 0;

        // Elide single-operand precedence levels. Rebuild parent/sibling
        // links in place using the retained ancestors as a stack.
        let mut active = u32::MAX;
        let mut written = 0;

        for i in 0..self.nodes.len() {
            while active != u32::MAX && self.nodes[active as usize].after == i as u32 {
                let e = &mut self.nodes[active as usize];

                e.after = written;
                active = e.parent;
            }

            let mut e = self.nodes[i];

            if matches!(
                e.kind,
                Kind::Or | Kind::And | Kind::Compare | Kind::Sum | Kind::Product | Kind::Power
            ) && self.nodes.get(i + 1).is_some_and(|next| next.after == e.after)
            {
                continue;
            }

            e.parent = active;
            active = written;
            self.nodes[written as usize] = e;
            written += 1;
        }

        while active != u32::MAX {
            let e = &mut self.nodes[active as usize];

            e.after = written;
            active = e.parent;
        }

        let block = GreenBlock(Arc::from(&self.nodes[..written as usize]));

        self.nodes.clear();

        block
    }
}
