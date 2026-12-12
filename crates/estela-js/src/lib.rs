//! JavaScript for Estela, written from scratch.
//!
//! Stage 6, first cut: a lexer and a parser that turn source into an AST.
//! The interpreter that runs the AST comes next.

pub mod ast;
pub mod parser;
pub mod token;

pub use parser::parse;
