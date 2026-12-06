//! Painting for Estela: turns a laid-out tree into pixels.
//!
//! `render` is the easy path: HTML + CSS in, a `Canvas` out. `paint` draws
//! a layout tree onto a canvas you already have.

pub mod canvas;
pub mod color;
pub mod painter;

pub use canvas::Canvas;
pub use color::Color;
pub use painter::{paint, render};
