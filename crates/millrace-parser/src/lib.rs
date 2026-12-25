//! Edition 1 recursive descent with a bounded token cursor and declaration reuse.
mod declarations;
mod expression;
mod grammar;
mod lexer;
mod parser;

pub use parser::{ParseStats, Parsed, parse, reparse};
