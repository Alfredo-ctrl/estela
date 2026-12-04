//! CSS for Estela: parser, cascade and simple selectors.
//!
//! `parse_stylesheet` turns CSS text into a `Stylesheet`; `computed_style`
//! resolves which declarations win for a given element.

pub mod cascade;
pub mod parser;
pub mod selector;
pub mod value;

pub use cascade::computed_style;
pub use parser::{parse_stylesheet, Declaration, Rule, Stylesheet};
pub use selector::Selector;
pub use value::{LengthUnit, Value};
