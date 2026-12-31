//! Keep protocol indices and the advertised legend in the same order.
use millrace_base::Cancellation;
use millrace_frontend::Workspace;
use millrace_source::Encoding::Utf16;
use millrace_syntax::{Kind, SyntaxTree};
use serde_json::{Value, json};

macro_rules! token_types {
    ($($kind:ident => $scope:literal),+ $(,)?) => {
        #[repr(u32)]
        enum Highlight {
            $($kind),+
        }

        pub(super) const LEGEND: &[&str] = &[$($scope),+];
    };
}

token_types! {
    Keyword => "keyword",
    Variable => "variable",
    Number => "number",
    String => "string",
    Comment => "comment",
    Operator => "operator",
    Type => "type",
    Function => "function",
    Parameter => "parameter",
    Property => "property",
    Namespace => "namespace",
    EnumMember => "enumMember",
}

fn identifier(role: Option<Kind>) -> Highlight {
    use Kind::*;

    match role {
        Some(Keyword) => Highlight::Keyword,
        Some(
            Type | Nominal | Opaque | Alias | Enum | Dimension | Unit | Quantity | CoordinateSpace | Point | Dataset
            | Model | Event | Mechanism | Actor | Scenario,
        ) => Highlight::Type,
        Some(Function | Method | Predicate) => Highlight::Function,
        Some(Parameter | ParameterPort | Input) => Highlight::Parameter,
        Some(Field | Output | Definition | Observation | State | Resource | DataRole | Member | ColumnMap) => {
            Highlight::Property
        }
        Some(Path) => Highlight::Namespace,
        Some(Variant) => Highlight::EnumMember,
        _ => Highlight::Variable,
    }
}

pub(super) fn tokens(snapshot: &Workspace, tree: &SyntaxTree, c: &dyn Cancellation) -> Value {
    let source = tree.source();

    let Ok(index) = snapshot.index(c) else {
        return Value::Null;
    };

    let mut data = Vec::new();

    let (mut line, mut col) = (0, 0);

    for t in tree.tokens() {
        if c.cancelled() {
            break;
        }

        let k = match t.kind() {
            Kind::Keyword => Highlight::Keyword,
            Kind::Identifier => identifier(index.identifier_role(tree, t)),
            Kind::Integer | Kind::Decimal | Kind::Clock => Highlight::Number,
            Kind::String => Highlight::String,
            Kind::Comment => Highlight::Comment,
            Kind::Symbol => Highlight::Operator,
            _ => continue,
        };

        let p = source.position(t.range().start, Utf16).unwrap();

        data.extend([
            p.line - line,
            if line == p.line {
                p.character - col
            } else {
                p.character
            },
            t.text().encode_utf16().count() as u32,
            k as u32,
            0,
        ]);

        (line, col) = (p.line, p.character)
    }

    json!({ "data": data })
}
