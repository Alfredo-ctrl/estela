//! Laying boxes out: widths, heights, positions.
//!
//! Blocks stack vertically and fill their containing width unless the style
//! says otherwise. Inline content flows in lines and wraps. Text is measured
//! at half the font size per character — no font metrics yet, so that is a
//! rough guess. Vertical margins don't collapse yet, either.

use estela_css::Stylesheet;
use estela_html::Node;

use crate::geometry::{Dimensions, Rect};
use crate::layout_box::{BoxType, LayoutBox};
use crate::style::{edge_length, length_px, style_tree};

/// Lay out a whole document in a viewport this wide. Returns the root box.
pub fn layout(node: &Node, sheet: &Stylesheet, viewport_width: f32) -> LayoutBox {
    let styled = style_tree(node, sheet);
    let mut root =
        LayoutBox::build(&styled).unwrap_or_else(|| LayoutBox::new(BoxType::AnonymousBlock));
    let viewport = Dimensions {
        content: Rect::new(0.0, 0.0, viewport_width, 0.0),
        ..Default::default()
    };
    root.layout(&viewport);
    root
}

/// The element under a point, by document order: the deepest box
/// that contains it wins, and text or anonymous boxes hand the hit
/// up to the element around them. `None` when the point misses the
/// page content entirely.
pub fn hit_test(root: &LayoutBox, x: f32, y: f32) -> Option<usize> {
    // los hijos se pintan despues del padre y los ultimos encima de
    // los primeros, asi que se busca al reves
    for child in root.children.iter().rev() {
        if let Some(hit) = hit_test(child, x, y) {
            return Some(hit);
        }
    }
    if root.dimensions.border_box().contains(x, y) {
        return root.element_index;
    }
    None
}

impl LayoutBox {
    /// Lay this box out inside `containing`. The containing block's height
    /// is the running cursor: each child stacks below what is already there.
    pub fn layout(&mut self, containing: &Dimensions) {
        match self.box_type {
            BoxType::Block => self.layout_block(containing),
            BoxType::AnonymousBlock => self.layout_anonymous(containing),
            BoxType::Inline => self.layout_inline_box(containing),
            BoxType::Text(_) => self.layout_text(containing),
        }
    }

    fn layout_block(&mut self, containing: &Dimensions) {
        self.calculate_block_width(containing);
        self.calculate_block_position(containing);
        self.layout_block_children();
        self.calculate_block_height();
    }

    fn calculate_block_width(&mut self, containing: &Dimensions) {
        let font_size = self.font_size();
        let containing_width = containing.content.width;
        let mut d = self.dimensions;
        d.margin.left = edge_length(&self.style, "margin", "left", containing_width, font_size);
        d.margin.right = edge_length(&self.style, "margin", "right", containing_width, font_size);
        d.margin.top = edge_length(&self.style, "margin", "top", containing_width, font_size);
        d.margin.bottom = edge_length(&self.style, "margin", "bottom", containing_width, font_size);
        d.padding.left = edge_length(&self.style, "padding", "left", containing_width, font_size);
        d.padding.right = edge_length(&self.style, "padding", "right", containing_width, font_size);
        d.padding.top = edge_length(&self.style, "padding", "top", containing_width, font_size);
        d.padding.bottom = edge_length(
            &self.style,
            "padding",
            "bottom",
            containing_width,
            font_size,
        );
        d.content.width = match self
            .style
            .get("width")
            .and_then(|v| length_px(v, containing_width, font_size))
        {
            Some(width) => width,
            // auto margins don't center anything yet, they just stay zero
            None => {
                containing_width
                    - d.margin.horizontal()
                    - d.padding.horizontal()
                    - d.border.horizontal()
            }
        };
        self.dimensions = d;
    }

    fn calculate_block_position(&mut self, containing: &Dimensions) {
        let d = &mut self.dimensions;
        d.content.x = containing.content.x + d.margin.left + d.border.left + d.padding.left;
        d.content.y = containing.content.y
            + containing.content.height
            + d.margin.top
            + d.border.top
            + d.padding.top;
    }

    fn layout_block_children(&mut self) {
        for i in 0..self.children.len() {
            let containing = self.dimensions;
            self.children[i].layout(&containing);
            let height = self.children[i].dimensions.margin_box().height;
            self.dimensions.content.height += height;
        }
    }

    fn calculate_block_height(&mut self) {
        if let Some(height) = self
            .style
            .get("height")
            .and_then(|v| length_px(v, self.dimensions.content.width, self.font_size()))
        {
            self.dimensions.content.height = height;
        }
        // Otherwise the height the children accumulated already stands.
    }

    fn layout_anonymous(&mut self, containing: &Dimensions) {
        // Anonymous boxes have no style of their own: they fill the width.
        // Their children are usually inline (a wrapped run) — but the
        // document root is anonymous too, and its children are blocks.
        let x = containing.content.x;
        let y = containing.content.y + containing.content.height;
        let width = containing.content.width;
        self.dimensions.content.x = x;
        self.dimensions.content.y = y;
        self.dimensions.content.width = width;
        let mut state = InlineState::new(x, y, x + width);
        for i in 0..self.children.len() {
            if self.children[i].is_inline_level() {
                place_inline(&mut self.children[i], &mut state);
            } else {
                // A block child goes below the lines so far, then the
                // line layout resumes underneath it.
                let line_bottom = state.max_y;
                let mut child_containing = Dimensions::default();
                child_containing.content = Rect::new(x, y, width, line_bottom - y);
                self.children[i].layout(&child_containing);
                let height = self.children[i].dimensions.margin_box().height;
                let new_y = line_bottom + height;
                state = InlineState::new(x, new_y, x + width);
                state.max_y = new_y;
            }
        }
        self.dimensions.content.height = state.max_y - y;
    }

    fn layout_inline_box(&mut self, containing: &Dimensions) {
        // Inline boxes normally get placed by the line layout; on their own
        // they just take one line, no wrapping.
        let x = containing.content.x;
        let y = containing.content.y + containing.content.height;
        let mut state = InlineState::new(x, y, f32::INFINITY);
        place_inline(self, &mut state);
    }

    fn layout_text(&mut self, containing: &Dimensions) {
        let font_size = self.font_size();
        let text = match &self.box_type {
            BoxType::Text(text) => text.clone(),
            _ => String::new(),
        };
        let width = text.chars().count() as f32 * font_size * 0.5;
        self.dimensions.content = Rect::new(
            containing.content.x,
            containing.content.y + containing.content.height,
            width,
            font_size * 1.2,
        );
    }
}

/// Where the current line is, while inline content flows.
struct InlineState {
    x: f32,
    y: f32,
    line_start_x: f32,
    line_end_x: f32,
    line_height: f32,
    max_y: f32,
}

impl InlineState {
    fn new(x: f32, y: f32, line_end_x: f32) -> InlineState {
        InlineState {
            x,
            y,
            line_start_x: x,
            line_end_x,
            line_height: 0.0,
            max_y: y,
        }
    }

    /// Place one word, wrapping to a new line when it doesn't fit.
    /// Returns the word's rectangle.
    fn place_word(&mut self, word: &str, font_size: f32) -> Rect {
        let space = font_size * 0.5;
        let width = word.chars().count() as f32 * font_size * 0.5;
        let height = font_size * 1.2;
        if self.x > self.line_start_x && self.x + space + width > self.line_end_x {
            self.new_line();
        }
        if self.x > self.line_start_x {
            self.x += space;
        }
        let rect = Rect::new(self.x, self.y, width, height);
        self.x += width;
        self.line_height = self.line_height.max(height);
        self.max_y = self.max_y.max(self.y + self.line_height);
        rect
    }

    fn new_line(&mut self) {
        self.y += self.line_height;
        self.x = self.line_start_x;
        self.line_height = 0.0;
    }
}

/// Place an inline-level box in the current line, word by word.
/// Returns the bounding rectangle of what was placed, and stores it
/// on the box itself.
fn place_inline(box_: &mut LayoutBox, state: &mut InlineState) -> Rect {
    let box_type = box_.box_type.clone();
    match box_type {
        BoxType::Text(text) => {
            let font_size = box_.font_size();
            let mut bounds: Option<Rect> = None;
            for word in text.split_whitespace() {
                let rect = state.place_word(word, font_size);
                bounds = Some(match bounds {
                    None => rect,
                    Some(prev) => prev.union(rect),
                });
            }
            let rect = bounds.unwrap_or(Rect::new(state.x, state.y, 0.0, font_size * 1.2));
            box_.dimensions.content = rect;
            rect
        }
        BoxType::Inline => {
            let mut bounds: Option<Rect> = None;
            for child in &mut box_.children {
                let rect = place_inline(child, state);
                bounds = Some(match bounds {
                    None => rect,
                    Some(prev) => prev.union(rect),
                });
            }
            let rect = bounds.unwrap_or(Rect::new(state.x, state.y, 0.0, 0.0));
            box_.dimensions.content = rect;
            rect
        }
        _ => Rect::new(state.x, state.y, 0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_page(html: &str, css: &str, width: f32) -> LayoutBox {
        let doc = estela_html::parse(html);
        let sheet = estela_css::parse_stylesheet(css);
        layout(&doc, &sheet, width)
    }

    /// html > body > the first div, skipping the empty head.
    fn first_div(page: &LayoutBox) -> &LayoutBox {
        let html = &page.children[0];
        let body = &html.children[0];
        &body.children[0]
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn block_fills_the_viewport() {
        let page = layout_page("<div></div>", "", 800.0);
        let div = first_div(&page);
        assert!(approx(div.dimensions.content.width, 800.0));
        assert!(approx(div.dimensions.content.x, 0.0));
        assert!(approx(page.dimensions.content.width, 800.0));
    }

    #[test]
    fn explicit_width_and_margins() {
        let page = layout_page(
            "<div></div>",
            "div { width: 400px; margin-left: 10px; margin-right: 20px; }",
            800.0,
        );
        let div = first_div(&page);
        assert!(approx(div.dimensions.content.width, 400.0));
        assert!(approx(div.dimensions.content.x, 10.0));
    }

    #[test]
    fn percentage_width_uses_the_containing_block() {
        let page = layout_page("<div></div>", "div { width: 50%; }", 800.0);
        assert!(approx(first_div(&page).dimensions.content.width, 400.0));
    }

    #[test]
    fn blocks_stack_vertically() {
        let page = layout_page("<p>one</p><p>two</p>", "p { height: 30px; }", 800.0);
        let html = &page.children[0];
        let body = &html.children[0];
        assert_eq!(body.children.len(), 2);
        assert!(approx(body.children[0].dimensions.content.y, 0.0));
        assert!(approx(body.children[1].dimensions.content.y, 30.0));
        assert!(approx(body.dimensions.content.height, 60.0));
    }

    #[test]
    fn padding_shrinks_the_content_box() {
        let page = layout_page("<div></div>", "div { padding: 10px; }", 800.0);
        let div = first_div(&page);
        assert!(approx(div.dimensions.content.width, 780.0));
        assert!(approx(div.dimensions.padding_box().width, 800.0));
    }

    #[test]
    fn nested_blocks_nest_positions() {
        let page = layout_page("<div><div></div></div>", "div { padding: 10px; }", 800.0);
        let outer = first_div(&page);
        let inner = &outer.children[0];
        // The inner box sits inside the outer content box (10, 10), and its
        // own 10px padding pushes its content to (20, 20).
        assert!(approx(inner.dimensions.padding_box().x, 10.0));
        assert!(approx(inner.dimensions.padding_box().y, 10.0));
        assert!(approx(inner.dimensions.content.x, 20.0));
        assert!(approx(inner.dimensions.content.y, 20.0));
        assert!(approx(inner.dimensions.content.width, 760.0));
    }

    #[test]
    fn explicit_height_wins_over_children() {
        let page = layout_page("<div>hi</div>", "div { height: 50px; }", 800.0);
        assert!(approx(first_div(&page).dimensions.content.height, 50.0));
    }

    #[test]
    fn short_text_is_one_line() {
        let page = layout_page("<p>hi</p>", "", 800.0);
        let p = first_div(&page);
        assert!(approx(p.dimensions.content.height, 19.2));
    }

    #[test]
    fn long_text_wraps_into_two_lines() {
        // 16px font: each 4-letter word is 32px wide, spaces are 8px.
        // Line fits "aaaa bbbb" (72px), the next word wraps.
        let page = layout_page("<p>aaaa bbbb cccc dddd</p>", "", 100.0);
        let p = first_div(&page);
        assert!(approx(p.dimensions.content.height, 38.4));
    }

    #[test]
    fn display_none_takes_no_space() {
        let page = layout_page("<p>hi</p>", "p { display: none; }", 800.0);
        let html = &page.children[0];
        let body = &html.children[0];
        assert!(body.children.is_empty());
        assert!(approx(body.dimensions.content.height, 0.0));
    }

    #[test]
    fn hit_test_finds_the_deepest_element() {
        // html 0, head 1, body 2, div 3, p 4
        let page = layout_page("<div><p>hi</p></div>", "div { padding: 10px; }", 200.0);
        assert_eq!(hit_test(&page, 15.0, 15.0), Some(4)); // el p
        assert_eq!(hit_test(&page, 5.0, 5.0), Some(3)); // el padding del div
        assert_eq!(hit_test(&page, 15.0, 500.0), None); // abajo de la pagina
    }

    #[test]
    fn hit_test_on_text_lands_on_its_element() {
        // html 0, head 1, body 2, p 3, span 4
        let page = layout_page("<p>hola <span>mundo</span></p>", "", 200.0);
        // "hola" ocupa 32px + 8 de espacio: el span empieza en 40
        assert_eq!(hit_test(&page, 45.0, 5.0), Some(4));
        assert_eq!(hit_test(&page, 5.0, 5.0), Some(3));
    }

    #[test]
    fn hit_test_skips_display_none_but_keeps_counting() {
        // html 0, head 1, body 2, p 3 (display:none), div 4
        let page = layout_page(
            "<p>oculto</p><div>visible</div>",
            "p { display: none; }",
            200.0,
        );
        assert_eq!(hit_test(&page, 5.0, 5.0), Some(4));
    }

    #[test]
    fn head_takes_no_space() {
        let page = layout_page(
            "<html><head><title>hello title</title></head><body><p>hi</p></body></html>",
            "",
            800.0,
        );
        let html = &page.children[0];
        assert_eq!(html.children.len(), 1); // only body; head renders nothing
        assert!(approx(page.dimensions.content.height, 19.2));
    }
}
