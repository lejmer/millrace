use millrace_base::{Cancellation, Cancelled};
use millrace_syntax::Kind;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}
impl Token {
    pub fn text(self, s: &str) -> &str {
        &s[self.start..self.end]
    }
}
pub(crate) fn keyword(s: &str) -> bool {
    matches!(
        s,
        "module"
            | "export"
            | "using"
            | "alias"
            | "type"
            | "opaque"
            | "dim"
            | "unit"
            | "qty"
            | "axis"
            | "const"
            | "func"
            | "pred"
            | "pos"
            | "requires"
            | "static"
            | "ensures"
            | "when"
            | "model"
            | "in"
            | "param"
            | "obs"
            | "from"
            | "delay"
            | "def"
            | "out"
            | "premise"
            | "scenario"
            | "let"
            | "mut"
            | "if"
            | "else"
            | "then"
            | "for"
            | "return"
            | "true"
            | "false"
            | "result"
            | "baseline"
            | "treatment"
            | "bind"
            | "expt"
            | "query"
            | "hyp"
            | "domain"
            | "intervene"
            | "given"
            | "expect"
            | "candidate"
            | "target"
            | "record"
            | "derive"
            | "prove"
            | "find"
            | "minimal"
            | "supports"
            | "counterexample"
            | "explain"
            | "difference"
            | "derivation"
            | "counterexamples"
            | "event"
            | "state"
            | "driver"
            | "seconds"
            | "minutes"
            | "hours"
            | "mechanism"
            | "on"
            | "at"
            | "check"
            | "transfer"
            | "next"
    )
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
        return Ok(Token {
            start,
            end: start,
            kind: Kind::Trailing,
        });
    };
    let mut i = start + 1;
    let kind = match a {
        b' ' | b'\t' | b'\n' | b'\r' if a != b'\r' || b.get(i) == Some(&b'\n') => {
            while i < b.len()
                && (matches!(b[i], b' ' | b'\t' | b'\n')
                    || (b[i] == b'\r' && b.get(i + 1) == Some(&b'\n')))
            {
                if i & 4095 == 0 {
                    c.check()?
                }
                i += 1
            }
            Kind::Space
        }
        b'/' if b.get(i) == Some(&b'/') => {
            while i < b.len() && !matches!(b[i], 0 | b'\n' | b'\r') {
                if i & 4095 == 0 {
                    c.check()?
                }
                i += 1
            }
            Kind::Comment
        }
        b'a'..=b'z' | b'A'..=b'Z' => {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                if i & 4095 == 0 {
                    c.check()?
                }
                i += 1
            }
            if keyword(&s[start..i]) {
                Kind::Keyword
            } else {
                Kind::Identifier
            }
        }
        b'0'..=b'9' => {
            i = digits(b, start, c)?;
            if i == start + 2
                && b.get(i) == Some(&b':')
                && b.get(i + 1..i + 3)
                    .is_some_and(|x| x.iter().all(u8::is_ascii_digit))
            {
                i += 3;
                if &s[start..start + 2] < "24" && &s[start + 3..i] < "60" {
                    Kind::Clock
                } else {
                    Kind::Invalid
                }
            } else if b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i = digits(b, i + 1, c)?;
                Kind::Decimal
            } else {
                Kind::Integer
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
                    if b.get(i)
                        .is_some_and(|x| matches!(x, b'\\' | b'"' | b'n' | b't' | b'r'))
                    {
                        i += 1
                    } else {
                        valid = false
                    }
                }
            }
            if closed && valid {
                Kind::String
            } else {
                Kind::Invalid
            }
        }
        _ => {
            let rest = &s[start..];
            if rest.starts_with("..=") {
                i += 2;
                Kind::Symbol
            } else if matches!(
                b.get(start..start + 2),
                Some(
                    b".."
                        | b"->"
                        | b"=="
                        | b"!="
                        | b"<="
                        | b">="
                        | b"&&"
                        | b"||"
                        | b"+="
                        | b"-="
                        | b"*="
                        | b"/="
                        | b"@="
                        | b"^="
                        | b"\\="
                        | b"::"
                )
            ) {
                i += 1;
                Kind::Symbol
            } else if b".?'^\\+-*/!<>=()[]{}@:;,".contains(&a) {
                Kind::Symbol
            } else {
                i = start + rest.chars().next().unwrap().len_utf8();
                Kind::Invalid
            }
        }
    };
    Ok(Token {
        kind,
        start,
        end: i,
    })
}
