//! Lossless, declaration-paged syntax. Nodes and tokens use relative offsets.
mod green;
mod red;

pub use green::{GreenBlock, GreenBuilder, Kind};
pub use red::{Children, SyntaxNode, SyntaxTree};

mod token;

pub use token::TokenKind;
