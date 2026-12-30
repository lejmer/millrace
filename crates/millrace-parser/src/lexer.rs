use millrace_base::{Cancellation, Cancelled};
use millrace_diagnostics::ExpectedSyntax;
use millrace_syntax::TokenKind as T;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: T,
    pub leading: Option<T>,
    pub start: usize,
    pub end: usize,
}

pub(crate) enum Spelling {
    Literal(&'static str),
    Category(ExpectedSyntax),
}

// Keyword and punctuation spellings belong to the lexer. Clients translate category names.
macro_rules! lexicon {
    ($($word:literal => $keyword:ident,)* ; $([$($punct:literal),+] => $symbol:ident,)*) => {
        fn punctuation(bytes: &[u8]) -> Option<(T, usize)> {
            Some(match bytes {
                $([$($punct),+, ..] => (T::$symbol, [$($punct),+].len()),)*
                _ => return None,
            })
        }

        fn word(s: &str) -> T {
            match s {
                $($word => T::$keyword,)*
                _ => T::Identifier,
            }
        }

        pub(crate) fn spelling(kind: T) -> Spelling {
            match kind {
                $(T::$keyword => Spelling::Literal($word),)*
                $(T::$symbol => Spelling::Literal(std::str::from_utf8(&[$($punct),+]).unwrap()),)*
                T::One => Spelling::Literal("1"),
                T::Clock => Spelling::Literal("HH:MM"),
                T::Integer => Spelling::Category(ExpectedSyntax::Integer),
                T::Identifier => Spelling::Category(ExpectedSyntax::Identifier),
                T::Decimal => Spelling::Category(ExpectedSyntax::Decimal),
                T::String => Spelling::Category(ExpectedSyntax::String),
                T::Space => Spelling::Category(ExpectedSyntax::Space),
                T::Comment => Spelling::Category(ExpectedSyntax::Comment),
                T::Eof => Spelling::Category(ExpectedSyntax::EndOfInput),
                T::Invalid => Spelling::Category(ExpectedSyntax::InvalidToken),
            }
        }

        #[cfg(test)]
        const WORDS: &[(&str, T)] = &[$(($word, T::$keyword)),*];

        #[cfg(test)]
        #[test]
        fn every_terminal_round_trips() {
            for kind in [$(T::$keyword,)* $(T::$symbol,)* T::One] {
                let Spelling::Literal(text) = spelling(kind) else {
                    panic!("expected literal spelling for {kind:?}");
                };
                let token = scan(text, 0, &|| false).unwrap();
                assert_eq!(token.kind, kind, "{text}");
                assert_eq!(token.end, text.len());
            }
        }
    };
}

// Longest punctuation patterns must precede their prefixes.
lexicon! {
    "module" => Module,
    "export" => Export,
    "using" => Using,
    "alias" => Alias,
    "type" => Type,
    "opaque" => Opaque,
    "dim" => Dim,
    "unit" => Unit,
    "qty" => Qty,
    "space" => SpaceKeyword,
    "dataset" => Dataset,
    "view" => View,
    "mapping" => Mapping,
    "data" => Data,
    "via" => Via,
    "key" => Key,
    "time" => Time,
    "available" => Available,
    "revision" => Revision,
    "point" => Point,
    "origin" => Origin,
    "const" => Const,
    "func" => Func,
    "predicate" => Predicate,
    "pos" => Pos,
    "requires" => Requires,
    "static" => Static,
    "ensures" => Ensures,
    "when" => When,
    "model" => Model,
    "in" => In,
    "param" => Param,
    "obs" => Obs,
    "from" => From,
    "delay" => Delay,
    "def" => Def,
    "out" => Out,
    "premise" => Premise,
    "scenario" => Scenario,
    "let" => Let,
    "mut" => Mut,
    "if" => If,
    "else" => Else,
    "then" => Then,
    "for" => For,
    "return" => Return,
    "yield" => Yield,
    "enum" => Enum,
    "lambda" => Lambda,
    "match" => Match,
    "case" => Case,
    "none" => NoneLiteral,
    "true" => True,
    "false" => False,
    "result" => Result,
    "baseline" => Baseline,
    "treatment" => Treatment,
    "bind" => Bind,
    "expt" => Expt,
    "query" => Query,
    "hyp" => Hyp,
    "domain" => Domain,
    "intervene" => Intervene,
    "given" => Given,
    "expect" => Expect,
    "candidate" => Candidate,
    "target" => Target,
    "record" => Record,
    "derive" => Derive,
    "prove" => Prove,
    "find" => Find,
    "minimal" => Minimal,
    "supports" => Supports,
    "counterexample" => Counterexample,
    "explain" => Explain,
    "difference" => Difference,
    "derivation" => Derivation,
    "counterexamples" => Counterexamples,
    "event" => Event,
    "state" => State,
    "driver" => Driver,
    "nanosecond" => Nanosecond,
    "microsecond" => Microsecond,
    "millisecond" => Millisecond,
    "second" => Second,
    "minute" => Minute,
    "day" => Day,
    "days" => Days,
    "hour" => Hour,
    "seconds" => Seconds,
    "minutes" => Minutes,
    "hours" => Hours,
    "link" => Link,
    "start" => Start,
    "send" => Send,
    "actor" => Actor,
    "command" => Command,
    "pop" => Pop,
    "count" => Count,
    "sample" => Sample,
    "every" => Every,
    "uses" => Uses,
    "after" => After,
    "process" => Process,
    "nanoseconds" => Nanoseconds,
    "microseconds" => Microseconds,
    "milliseconds" => Milliseconds,

    "independent" => Independent,
    "shared" => Shared,
    "res" => Res,
    "role" => Role,
    "mechanism" => Mechanism,
    "on" => On,
    "at" => AtKeyword,
    "check" => Check,
    "transfer" => Transfer,
    "next" => Next,
    "advance" => Advance,
    "substitute" => Substitute,
    "initial" => Initial,
    "institutional" => Institutional,
    "behavioural" => Behavioural,
    "observation" => Observation,
    ;
    [b'.', b'.', b'='] => RangeInclusive,
    [b'.', b'.'] => Range,
    [b'-', b'>'] => Arrow,
    [b'=', b'='] => Equal,
    [b'!', b'='] => NotEqual,
    [b'<', b'='] => LessEqual,
    [b'>', b'='] => GreaterEqual,
    [b'&', b'&'] => And,
    [b'|', b'|'] => Or,
    [b'+', b'='] => PlusAssign,
    [b'-', b'='] => MinusAssign,
    [b'*', b'='] => StarAssign,
    [b'/', b'='] => SlashAssign,
    [b'@', b'='] => AtAssign,
    [b'^', b'='] => PowerAssign,
    [b'\\', b'='] => SolveAssign,
    [b'.'] => Dot,
    [b'?'] => Question,
    [b'_'] => Wildcard,
    [b'\''] => Transpose,
    [b'^'] => Power,
    [b'\\'] => Solve,
    [b'+'] => Plus,
    [b'-'] => Minus,
    [b'*'] => Star,
    [b'/'] => Slash,
    [b'!'] => Not,
    [b'<'] => Less,
    [b'>'] => Greater,
    [b'='] => Assign,
    [b'('] => LeftParen,
    [b')'] => RightParen,
    [b'['] => LeftBracket,
    [b']'] => RightBracket,
    [b'{'] => LeftBrace,
    [b'}'] => RightBrace,
    [b'@'] => At,
    [b':'] => Colon,
    [b','] => Comma,
    [b';'] => Semicolon,
}

fn digits(b: &[u8], mut i: usize, c: &dyn Cancellation) -> Result<usize, Cancelled> {
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        if i & 4095 < 2 {
            c.check()?
        }

        i += 1;

        if b.get(i) == Some(&b'_') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1
        }
    }

    Ok(i)
}

pub(crate) fn scan(s: &str, start: usize, c: &dyn Cancellation) -> Result<Token, Cancelled> {
    c.check()?;

    let b = s.as_bytes();

    let Some(&a) = b.get(start) else {
        return Ok(Token { start, end: start, kind: T::Eof, leading: None });
    };

    let mut i = start + 1;

    let kind = match a {
        b' ' | b'\t' | b'\n' | b'\r' if a != b'\r' || b.get(i) == Some(&b'\n') => {
            while i < b.len()
                && (matches!(b[i], b' ' | b'\t' | b'\n') || (b[i] == b'\r' && b.get(i + 1) == Some(&b'\n')))
            {
                if i & 4095 == 0 {
                    c.check()?
                }

                i += 1
            }

            T::Space
        }
        b'/' if b.get(i) == Some(&b'/') => {
            while i < b.len() && !matches!(b[i], 0 | b'\n' | b'\r') {
                if i & 4095 == 0 {
                    c.check()?
                }

                i += 1
            }

            T::Comment
        }
        b'a'..=b'z' | b'A'..=b'Z' => {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                if i & 4095 == 0 {
                    c.check()?
                }

                i += 1
            }

            word(&s[start..i])
        }
        b'0'..=b'9' => {
            i = digits(b, start, c)?;

            if i == start + 2
                && b.get(i) == Some(&b':')
                && b.get(i + 1..i + 3).is_some_and(|x| x.iter().all(u8::is_ascii_digit))
            {
                i += 3;

                if &s[start..start + 2] < "24" && &s[start + 3..i] < "60" {
                    T::Clock
                } else {
                    T::Invalid
                }
            } else if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i = digits(b, i + 1, c)?;

                T::Decimal
            } else {
                if a == b'1' && i == start + 1 {
                    T::One
                } else {
                    T::Integer
                }
            }
        }
        b'"' => {
            let mut valid = true;
            let mut closed = false;

            while i < b.len() && b[i] >= 32 {
                if i & 4095 < 2 {
                    c.check()?
                }

                let ch = b[i];

                i += 1;

                if ch == b'"' {
                    closed = true;
                    break;
                }

                if ch == b'\\' {
                    if b.get(i).is_some_and(|x| matches!(x, b'\\' | b'"' | b'n' | b't' | b'r')) {
                        i += 1
                    } else {
                        valid = false
                    }
                }
            }

            if closed && valid {
                T::String
            } else {
                T::Invalid
            }
        }
        _ => {
            if let Some((kind, len)) = punctuation(&b[start..]) {
                i = start + len;

                kind
            } else {
                i = start + s[start..].chars().next().unwrap().len_utf8();

                T::Invalid
            }
        }
    };

    Ok(Token { kind, leading: None, start, end: i })
}

#[cfg(test)]
mod tests {
    use super::{T, WORDS, scan};
    use millrace_source::{SourceRevision, SourceSnapshot};
    use millrace_syntax::{Kind, SyntaxTree};

    fn tree(text: &str) -> SyntaxTree {
        let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 1 }, "test", text).unwrap();
        let parsed = crate::parse(source, &|| false).unwrap();

        assert!(parsed.diagnostics.is_empty(), "{text}\n{:?}", parsed.diagnostics);

        parsed.tree
    }

    #[test]
    fn contextual_words_keep_their_lexical_kind_in_both_roles() {
        let fixture = tree(include_str!("../tests/contextual.mr"));

        for &(word, kind) in WORDS {
            if !kind.is_identifier() {
                continue;
            }

            let names = tree(&format!("module names;\n\nfunc echo({word}: int) -> int\n    = {word};\n"));
            let roles = names.tokens().filter(|n| n.token_kind() == Some(kind)).map(|n| n.kind());

            assert!(roles.eq([Kind::Identifier; 2]), "{word}");

            // Only name resolution can distinguish a point origin from a bound name.
            if kind == T::Origin {
                continue;
            }

            let usage = if kind.nanos_per_unit().is_some() {
                &tree(&format!("module clocks;\n\nconst step: Duration = 1 {word};\n"))
            } else {
                &fixture
            };

            assert!(
                usage
                    .tokens()
                    .any(|t| t.token_kind() == Some(kind) && t.kind() == Kind::Keyword),
                "{word}"
            );
        }
    }

    #[test]
    fn lexical_boundaries() {
        for (k, good, bad) in [
            (T::Space, " ", "\u{a0}"),
            (T::Space, "\t", "\u{0b}"),
            (T::Space, "\r\n", "\r"),
            (T::Comment, "//€", "//\0"),
            (T::Comment, "//", "#"),
            (T::Identifier, "X9_", "_X"),
            (T::Identifier, "a", "æ"),
            (T::Integer, "2", "²"),
            (T::Integer, "2_3", "2__3"),
            (T::Integer, "123", "123_"),
            (T::Clock, "23:59", "24:00"),
            (T::Clock, "00:01", "00:60"),
            (T::Decimal, "1.2_3", "1."),
            (T::String, "\"a\"", "\"a"),
            (T::String, "\"€\"", "\"\0\""),
            (T::String, "\"\\r\"", "\"\\x\""),
            (T::PowerAssign, "^=", "&"),
        ] {
            let complete = |s: &str| {
                let token = scan(s, 0, &|| false).unwrap();

                token.end == s.len() && token.kind == k
            };

            assert!(complete(good), "{good:?}");
            assert!(!complete(bad), "{bad:?}");
        }
    }
}
