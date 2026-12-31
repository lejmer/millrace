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
pub struct GreenBlock(Storage);

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Eq, PartialEq)]
enum Storage {
    Compact(Arc<[Entry<u32>]>),
    Wide(Arc<[Entry]>),
}

impl GreenBlock {
    // All offsets are relative to one block and bounded by its root.
    // The parent sentinel consumes one index, never a byte position.
    fn freeze(nodes: &[Entry]) -> Self {
        if nodes.len() > u32::MAX as usize || nodes[0].end > u32::MAX as usize {
            return Self(Storage::Wide(Arc::from(nodes)));
        }

        let compact = nodes
            .iter()
            .map(|e| Entry {
                kind: e.kind,
                token: e.token,
                start: e.start as u32,
                end: e.end as u32,
                after: e.after as u32,
                parent: e.parent as u32,
            })
            .collect();

        Self(Storage::Compact(compact))
    }

    pub(crate) fn entry(&self, index: usize) -> Entry {
        match &self.0 {
            Storage::Wide(nodes) => nodes[index],
            Storage::Compact(nodes) => {
                let e = nodes[index];

                Entry {
                    kind: e.kind,
                    token: e.token,
                    start: e.start as usize,
                    end: e.end as usize,
                    after: e.after as usize,
                    parent: if e.parent == u32::MAX {
                        usize::MAX
                    } else {
                        e.parent as usize
                    },
                }
            }
        }
    }

    pub(crate) fn partition(&self, offset: usize) -> usize {
        match &self.0 {
            Storage::Wide(nodes) => nodes.partition_point(|e| e.start <= offset),
            Storage::Compact(nodes) => nodes.partition_point(|e| e.start as usize <= offset),
        }
    }

    pub fn width(&self) -> usize {
        self.entry(0).end
    }

    pub fn kind(&self) -> Kind {
        self.entry(0).kind
    }

    pub fn ptr_eq(&self, b: &Self) -> bool {
        match (&self.0, &b.0) {
            (Storage::Compact(a), Storage::Compact(b)) => Arc::ptr_eq(a, b),
            (Storage::Wide(a), Storage::Wide(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    pub fn bytes(&self) -> usize {
        match &self.0 {
            Storage::Compact(a) => std::mem::size_of_val(&**a),
            Storage::Wide(a) => std::mem::size_of_val(&**a),
        }
    }

    pub fn entries(&self) -> usize {
        self.entry(0).after
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Entry<I = usize> {
    pub kind: Kind,
    pub token: Option<TokenKind>,
    pub start: I,
    pub end: I,
    pub after: I,
    pub parent: I,
}

/// Build a preorder arena. Subtree end indices allow constant-time sibling jumps.
#[derive(Default)]
pub struct GreenBuilder {
    nodes: Vec<Entry>,
    cursor: usize,
    parent: Option<usize>,
}

/// A position within the current open parent of a green block.
pub struct Checkpoint {
    len: usize,
    cursor: usize,
    parent: Option<usize>,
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
        let i = self.nodes.len();

        self.nodes.push(Entry {
            kind,
            token: None,
            start: self.cursor,
            end: self.cursor,
            after: i + 1,
            parent: self.parent.unwrap_or(usize::MAX),
        });

        self.parent = Some(i)
    }

    pub fn finish(&mut self) {
        let i = self.parent.expect("unbalanced green builder");
        let len = self.nodes.len();
        let node = &mut self.nodes[i];

        node.after = len;
        node.end = self.cursor;
        self.parent = (node.parent != usize::MAX).then_some(node.parent);
    }

    pub fn token(&mut self, kind: TokenKind, width: usize) {
        self.push_token(kind, kind.category(), width)
    }

    /// A contextual word used as a name retains its exact lexical kind.
    pub fn identifier(&mut self, kind: TokenKind, width: usize) {
        debug_assert!(kind.is_identifier());

        self.push_token(kind, Kind::Identifier, width)
    }

    fn push_token(&mut self, kind: TokenKind, category: Kind, width: usize) {
        self.leaf(category, width);

        self.nodes.last_mut().unwrap().token = Some(kind)
    }

    pub fn leaf(&mut self, kind: Kind, width: usize) {
        self.start(kind);
        self.cursor = self.cursor.checked_add(width).expect("source exceeds byte limit");

        self.finish()
    }

    pub fn seal(&mut self) -> GreenBlock {
        assert!(self.parent.is_none() && !self.nodes.is_empty());
        assert_eq!(self.nodes[0].after, self.nodes.len());
        self.cursor = 0;

        // Elide single-operand precedence levels. Rebuild parent/sibling
        // links in place using the retained ancestors as a stack.
        let mut active = usize::MAX;
        let mut written = 0;

        for i in 0..self.nodes.len() {
            while active != usize::MAX && self.nodes[active].after == i {
                let e = &mut self.nodes[active];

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
            self.nodes[written] = e;
            written += 1;
        }

        while active != usize::MAX {
            let e = &mut self.nodes[active];

            e.after = written;
            active = e.parent;
        }

        let block = GreenBlock::freeze(&self.nodes[..written]);

        self.nodes.clear();

        block
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;

    #[test]
    fn block_width_is_independent_of_entry_count() {
        let mut builder = GreenBuilder::default();

        for width in [u32::MAX as usize, u32::MAX as usize + 1, 42] {
            builder.start(Kind::Sum);
            builder.leaf(Kind::Identifier, width);
            builder.leaf(Kind::Identifier, 0);
            builder.finish();

            let block = builder.seal();

            assert_eq!(block.width(), width);
            assert_eq!(block.entry(0).parent, usize::MAX);
            assert_eq!(block.entry(2).parent, 0);
            assert_eq!(block.partition(width - 1), 2);
            assert_eq!(block.partition(width), 3);
            assert_eq!(matches!(block.0, Storage::Compact(_)), width <= u32::MAX as usize);
        }
    }
}
