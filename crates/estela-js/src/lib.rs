//! JavaScript for Estela, written from scratch.
//!
//! Stage 6: a lexer and parser that turn source into an AST, plus a
//! tree-walking interpreter that runs it (values, scopes, closures,
//! a step limit so a runaway script cannot hang the browser).

pub mod ast;
pub mod interp;
pub mod parser;
pub mod timers;
pub mod token;

pub use interp::{eval_source, host_method, HostObject, HostValue, Interpreter, Value};
pub use timers::{DueTimer, TimerQueue};
pub use parser::parse;
