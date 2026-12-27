//! Resolve colour once per stream. Plain reports never generate escape
//! sequences, even when spooled before delivery.
use std::fmt::{self, Display};

#[derive(Clone, Copy)]
pub struct Palette(pub bool);

struct Painted<T>(Option<&'static str>, T);

impl<T: Display> Display for Painted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(style) = self.0 {
            write!(f, "{style}{}\x1b[0m", self.1)
        } else {
            self.1.fmt(f)
        }
    }
}

impl Palette {
    pub fn header(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[1;94m"), text)
    }

    pub fn name(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[36m"), text)
    }

    pub fn value(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[35m"), text)
    }

    pub fn symbol(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[2m"), text)
    }

    pub fn finding(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[1;35m"), text)
    }

    pub fn verdict(self, passed: Option<bool>, text: impl Display) -> impl Display {
        let code = match passed {
            Some(true) => "\x1b[1;32m",
            Some(false) => "\x1b[1;31m",
            None => "\x1b[1;33m",
        };

        Painted(self.0.then_some(code), text)
    }

    pub fn caution(self, text: impl Display) -> impl Display {
        Painted(self.0.then_some("\x1b[1;33m"), text)
    }

    pub fn change<'a>(self, a: &'a str, b: &'a str) -> impl Display + 'a {
        Change(self, a, b)
    }
}

struct Change<'a>(Palette, &'a str, &'a str);

impl Display for Change<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.0.value(self.1), self.0.symbol("→"), self.0.value(self.2))
    }
}
