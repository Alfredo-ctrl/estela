//! Layout for Estela: turns a styled DOM tree into positioned boxes.
//!
//! `layout` is the entry point: style the document, build the layout tree,
//! then lay it out in a viewport of the given width.

pub mod geometry;
pub mod layout;
pub mod layout_box;
pub mod style;

pub use geometry::{Dimensions, EdgeSizes, Rect};
pub use layout::{hit_test, layout};
pub use layout_box::{BoxType, LayoutBox};
pub use style::{style_tree, StyledNode};
