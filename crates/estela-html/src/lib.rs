//! HTML for Estela: tokenizer, parser and DOM.
//!
//! `parse` is the entry point: it turns a string of HTML into a `Node::Document`.

pub mod dom;
pub mod parser;
pub mod tokenizer;

pub use dom::{Element, Node};
pub use parser::parse;
