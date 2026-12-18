//! Rectangles and edge sizes: the box model in numbers.
//!
//! A box is four nested rectangles: content, padding, border, margin.
//! Everything layout computes ends up here.

/// A rectangle: position plus size, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// This rect grown by the given edges on each side.
    pub fn expanded_by(&self, edges: EdgeSizes) -> Rect {
        Rect {
            x: self.x - edges.left,
            y: self.y - edges.top,
            width: self.width + edges.left + edges.right,
            height: self.height + edges.top + edges.bottom,
        }
    }

    /// True when the point is inside, edges included on the
    /// top/left and excluded on the bottom/right like pixel bounds.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    /// The smallest rectangle containing both.
    pub fn union(&self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Rect {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
}

/// Thickness on each side of a box (padding, border or margin).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeSizes {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl EdgeSizes {
    pub fn all(value: f32) -> EdgeSizes {
        EdgeSizes {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

/// The four rectangles of one laid-out box.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Dimensions {
    pub content: Rect,
    pub padding: EdgeSizes,
    pub border: EdgeSizes,
    pub margin: EdgeSizes,
}

impl Dimensions {
    /// Content plus padding.
    pub fn padding_box(&self) -> Rect {
        self.content.expanded_by(self.padding)
    }

    /// Content plus padding plus border.
    pub fn border_box(&self) -> Rect {
        self.padding_box().expanded_by(self.border)
    }

    /// Everything, margins included.
    pub fn margin_box(&self) -> Rect {
        self.border_box().expanded_by(self.margin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_nest_in_order() {
        let d = Dimensions {
            content: Rect::new(10.0, 20.0, 100.0, 50.0),
            padding: EdgeSizes::all(5.0),
            border: EdgeSizes::all(2.0),
            margin: EdgeSizes::all(3.0),
        };
        assert_eq!(d.padding_box(), Rect::new(5.0, 15.0, 110.0, 60.0));
        assert_eq!(d.border_box(), Rect::new(3.0, 13.0, 114.0, 64.0));
        assert_eq!(d.margin_box(), Rect::new(0.0, 10.0, 120.0, 70.0));
    }

    #[test]
    fn uneven_edges_expand_each_side() {
        let d = Dimensions {
            content: Rect::new(0.0, 0.0, 50.0, 20.0),
            padding: EdgeSizes {
                left: 1.0,
                right: 2.0,
                top: 3.0,
                bottom: 4.0,
            },
            ..Default::default()
        };
        assert_eq!(d.padding_box(), Rect::new(-1.0, -3.0, 53.0, 27.0));
    }

    #[test]
    fn contains_checks_the_bounds() {
        let rect = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert!(rect.contains(10.0, 20.0));
        assert!(rect.contains(109.0, 69.0));
        assert!(!rect.contains(110.0, 20.0));
        assert!(!rect.contains(10.0, 70.0));
        assert!(!rect.contains(9.0, 20.0));
    }

    #[test]
    fn union_covers_both_rects() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 20.0, 10.0, 5.0);
        assert_eq!(a.union(b), Rect::new(0.0, 0.0, 15.0, 25.0));
    }

    #[test]
    fn default_dimensions_are_zero() {
        let d = Dimensions::default();
        assert_eq!(d.content, Rect::new(0.0, 0.0, 0.0, 0.0));
        assert_eq!(d.margin_box(), Rect::new(0.0, 0.0, 0.0, 0.0));
    }
}
