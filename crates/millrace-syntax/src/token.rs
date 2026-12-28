use crate::Kind;

/// Exact lexical kind. Contextual premise modifiers remain usable as names.
/// The grammar singles out the literal one in unit products.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[repr(u8)]
pub enum TokenKind {
    Space,
    Comment,
    Identifier,
    Integer,
    Decimal,
    String,
    Clock,
    Invalid,
    Eof,
    Module,
    Export,
    Using,
    Alias,
    Type,
    Opaque,
    Dim,
    Unit,
    Qty,
    SpaceKeyword,
    Dataset,
    Mapping,
    Data,
    Via,
    Key,
    Time,
    Available,
    Revision,
    Point,
    Enum,
    Lambda,
    Match,
    Case,
    Wildcard,
    NoneLiteral,
    Origin,
    Const,
    Func,
    Predicate,
    Pos,
    Requires,
    Static,
    Ensures,
    When,
    Model,
    In,
    Param,
    Obs,
    From,
    Delay,
    Def,
    Out,
    Premise,
    Scenario,
    Let,
    Mut,
    If,
    Else,
    Then,
    For,
    Return,
    Yield,
    True,
    False,
    Result,
    Baseline,
    Treatment,
    Bind,
    Expt,
    Query,
    Hyp,
    Domain,
    Intervene,
    Given,
    Expect,
    Candidate,
    Target,
    Record,
    Derive,
    Prove,
    Find,
    Minimal,
    Supports,
    Counterexample,
    Explain,
    Difference,
    Derivation,
    Counterexamples,
    Event,
    State,
    Driver,
    Nanosecond,
    Microsecond,
    Millisecond,
    Second,
    Minute,
    Hour,
    Seconds,
    Minutes,
    Hours,
    Link,
    Start,
    Send,
    Actor,
    Command,
    Pop,
    Count,
    Sample,
    Every,
    Uses,
    After,
    Process,
    Nanoseconds,
    Microseconds,
    Milliseconds,
    Independent,
    Shared,
    Res,
    Role,
    Mechanism,
    On,
    AtKeyword,
    Check,
    Transfer,
    Next,
    Advance,
    Substitute,
    Initial,
    Institutional,
    Behavioural,
    Observation,
    RangeInclusive,
    Range,
    Dot,
    Arrow,
    Equal,
    NotEqual,
    LessEqual,
    GreaterEqual,
    And,
    Or,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    AtAssign,
    PowerAssign,
    SolveAssign,
    Question,
    Transpose,
    Power,
    Solve,
    Plus,
    Minus,
    Star,
    Slash,
    Not,
    Less,
    Greater,
    Assign,
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    At,
    Colon,
    Comma,
    Semicolon,
    One,
}

impl TokenKind {
    pub fn nanos_per_unit(self) -> Option<u64> {
        Some(match self {
            Self::Nanosecond | Self::Nanoseconds => 1,
            Self::Microsecond | Self::Microseconds => 1_000,
            Self::Millisecond | Self::Milliseconds => 1_000_000,
            Self::Second | Self::Seconds => 1_000_000_000,
            Self::Minute | Self::Minutes => 60_000_000_000,
            Self::Hour | Self::Hours => 3_600_000_000_000,
            _ => return None,
        })
    }

    pub fn category(self) -> Kind {
        match self {
            Self::Space => Kind::Space,
            Self::Comment => Kind::Comment,
            Self::Integer | Self::One => Kind::Integer,
            Self::Decimal => Kind::Decimal,
            Self::String => Kind::String,
            Self::Clock => Kind::Clock,
            Self::Invalid => Kind::Invalid,
            Self::Eof => Kind::Trailing,
            Self::Identifier
            | Self::Dataset
            | Self::Mapping
            | Self::Data
            | Self::Via
            | Self::Key
            | Self::Time
            | Self::Available
            | Self::Revision
            | Self::Origin
            | Self::Link
            | Self::Start
            | Self::Send
            | Self::Actor
            | Self::Command
            | Self::Pop
            | Self::Count
            | Self::Sample
            | Self::Every
            | Self::Uses
            | Self::After
            | Self::Process
            | Self::Nanosecond
            | Self::Microsecond
            | Self::Millisecond
            | Self::Second
            | Self::Minute
            | Self::Hour
            | Self::Nanoseconds
            | Self::Microseconds
            | Self::Milliseconds
            | Self::Independent
            | Self::Shared
            | Self::Res
            | Self::Role
            | Self::Initial
            | Self::Institutional
            | Self::Behavioural
            | Self::Observation => Kind::Identifier,
            Self::RangeInclusive
            | Self::Range
            | Self::Dot
            | Self::Arrow
            | Self::Equal
            | Self::NotEqual
            | Self::LessEqual
            | Self::GreaterEqual
            | Self::And
            | Self::Or
            | Self::PlusAssign
            | Self::MinusAssign
            | Self::StarAssign
            | Self::SlashAssign
            | Self::AtAssign
            | Self::PowerAssign
            | Self::SolveAssign
            | Self::Question
            | Self::Transpose
            | Self::Power
            | Self::Solve
            | Self::Plus
            | Self::Minus
            | Self::Star
            | Self::Slash
            | Self::Not
            | Self::Less
            | Self::Greater
            | Self::Assign
            | Self::LeftParen
            | Self::RightParen
            | Self::LeftBracket
            | Self::RightBracket
            | Self::Wildcard
            | Self::LeftBrace
            | Self::RightBrace
            | Self::At
            | Self::Colon
            | Self::Comma
            | Self::Semicolon => Kind::Symbol,
            _ => Kind::Keyword,
        }
    }

    pub fn is_identifier(self) -> bool {
        matches!(
            self,
            Self::Identifier
                | Self::Dataset
                | Self::Mapping
                | Self::Data
                | Self::Via
                | Self::Key
                | Self::Time
                | Self::Available
                | Self::Revision
                | Self::Origin
                | Self::Link
                | Self::Start
                | Self::Send
                | Self::Actor
                | Self::Command
                | Self::Pop
                | Self::Count
                | Self::Sample
                | Self::Every
                | Self::Uses
                | Self::After
                | Self::Process
                | Self::Nanosecond
                | Self::Microsecond
                | Self::Millisecond
                | Self::Second
                | Self::Minute
                | Self::Hour
                | Self::Nanoseconds
                | Self::Microseconds
                | Self::Milliseconds
                | Self::Independent
                | Self::Shared
                | Self::Res
                | Self::Role
                | Self::Initial
                | Self::Institutional
                | Self::Behavioural
                | Self::Observation
        )
    }

    pub fn is_integer(self) -> bool {
        matches!(self, Self::One | Self::Integer)
    }

    pub fn trivia(self) -> bool {
        matches!(self, Self::Space | Self::Comment)
    }
}
