//! Use the existing syntax snapshot to colour authored snippets. Preserve the
//! original expression (including full identifiers) when displaying evidence.
use super::{View, inline};
use crate::presentation::style::Palette;
use millrace_source::SourceSpan;
use millrace_syntax::{Kind, TokenKind};
use std::fmt::Write;
use unicode_width::UnicodeWidthStr;

pub(super) struct Snippet {
    pub text: String,
    pub width: usize,
}

pub(super) fn snippet(paint: Palette, v: &View<'_>, site: SourceSpan) -> Snippet {
    let fallback = || {
        let text = inline(v.text(site));

        Snippet { width: text.width(), text }
    };

    if !paint.0 {
        return fallback();
    }

    let Ok(Some(parsed)) = v.w.parse(site.source().file, &|| false) else {
        return fallback();
    };

    let mut at = site.range().start;
    let mut text = String::new();
    let mut width = 0;
    let mut space = false;

    while at < site.range().end {
        let Some(token) = parsed.tree.token_at(at) else {
            return fallback();
        };

        if token.range().start != at || token.range().end > site.range().end {
            return fallback();
        }

        at = token.range().end;

        if token.kind() == Kind::Space {
            space = !text.is_empty();
            continue;
        }

        if space {
            text.push(' ');
            width += 1;
            space = false;
        }

        let cleaned;

        let part = if matches!(token.kind(), Kind::String | Kind::Comment) {
            cleaned = inline(token.text());

            &cleaned
        } else {
            token.text()
        };

        width += part.width();

        match token.token_kind() {
            Some(TokenKind::Baseline | TokenKind::Treatment) => {
                write!(text, "{}", paint.name(part))
            }
            _ if token.kind() == Kind::Identifier => write!(text, "{}", paint.name(part)),
            Some(
                TokenKind::True
                | TokenKind::False
                | TokenKind::One
                | TokenKind::Integer
                | TokenKind::Decimal
                | TokenKind::String
                | TokenKind::Clock,
            ) => write!(text, "{}", paint.value(part)),
            _ => write!(text, "{}", paint.symbol(part)),
        }
        .expect("writing to a string");
    }

    Snippet { text, width }
}
