//! Walks the layout tree and paints it: backgrounds, borders, text runs.
//!
//! Text is blocks for now — real glyphs come with the font stage. The blocks
//! sit where the words sit, so the shape of the page is already right.

use estela_css::{parse_stylesheet, Value};
use estela_html::parse;
use estela_layout::style::length_px;
use estela_layout::{layout, BoxType, LayoutBox};

use crate::{Canvas, Color};

/// HTML + CSS in, pixels out. The easy path for tests and the shell.
pub fn render(html: &str, css: &str, width: u32, height: u32) -> Canvas {
    let dom = parse(html);
    let sheet = parse_stylesheet(css);
    let root = layout(&dom, &sheet, width as f32);
    let mut canvas = Canvas::new(width, height);
    paint(&mut canvas, &root);
    canvas
}

/// Paint a laid-out tree onto a canvas.
pub fn paint(canvas: &mut Canvas, root: &LayoutBox) {
    paint_box(canvas, root, None);
}

// `color` inherits down the tree at paint time: style_tree only hands text
// nodes a font size for now, so the painter carries the color along.
fn paint_box(canvas: &mut Canvas, box_: &LayoutBox, inherited_color: Option<Color>) {
    let border_box = box_.dimensions.border_box();
    if let Some(color) = box_
        .style
        .get("background-color")
        .and_then(Color::from_value)
    {
        canvas.fill_rect(border_box, color);
    }
    if let Some(color) = border_color(box_) {
        let width = border_width(box_);
        if width > 0.0 {
            paint_border(canvas, border_box, width, color);
        }
    }
    let color = box_
        .style
        .get("color")
        .and_then(Color::from_value)
        .or(inherited_color);
    if let BoxType::Text(text) = &box_.box_type {
        paint_text(canvas, box_, text, color.unwrap_or(Color::BLACK));
    }
    for child in &box_.children {
        paint_box(canvas, child, color);
    }
}

fn paint_border(
    canvas: &mut Canvas,
    border_box: estela_layout::geometry::Rect,
    width: f32,
    color: Color,
) {
    use estela_layout::geometry::Rect;
    let (x, y, w, h) = (
        border_box.x,
        border_box.y,
        border_box.width,
        border_box.height,
    );
    canvas.fill_rect(Rect::new(x, y, w, width), color);
    canvas.fill_rect(Rect::new(x, y + h - width, w, width), color);
    canvas.fill_rect(Rect::new(x, y, width, h), color);
    canvas.fill_rect(Rect::new(x + w - width, y, width, h), color);
}

/// Border width: `border-width` first, then the leading length of `border`.
fn border_width(box_: &LayoutBox) -> f32 {
    let font_size = box_.font_size();
    if let Some(value) = box_.style.get("border-width") {
        if let Some(px) = length_px(value, 0.0, font_size) {
            return px;
        }
    }
    if let Some(Value::Raw(shorthand)) = box_.style.get("border") {
        if let Some(first) = shorthand.split_whitespace().next() {
            if let Some(px) = length_px(&Value::parse(first), 0.0, font_size) {
                return px;
            }
        }
    }
    0.0
}

/// Border color: `border-color` first, then the trailing word of `border`.
fn border_color(box_: &LayoutBox) -> Option<Color> {
    if let Some(value) = box_.style.get("border-color") {
        if let Some(color) = Color::from_value(value) {
            return Some(color);
        }
    }
    if let Some(Value::Raw(shorthand)) = box_.style.get("border") {
        if let Some(last) = shorthand.split_whitespace().last() {
            return Color::from_value(&Value::parse(last));
        }
    }
    None
}

/// One block per word, in the text color, centered on the line.
fn paint_text(canvas: &mut Canvas, box_: &LayoutBox, text: &str, color: Color) {
    use estela_layout::geometry::Rect;
    let font_size = box_.font_size();
    let char_width = font_size * 0.5;
    let block_height = font_size * 0.7;
    let content = box_.dimensions.content;
    let mut x = content.x;
    let y = content.y + (content.height - block_height) / 2.0;
    for word in text.split_whitespace() {
        let width = word.chars().count() as f32 * char_width;
        canvas.fill_rect(Rect::new(x, y, width, block_height), color);
        x += width + char_width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn div_background_fills_its_box() {
        let canvas = render("<div>hi</div>", "div { background-color: red; }", 40, 40);
        assert_eq!(canvas.pixel(20, 10), Some(Color::rgb(255, 0, 0)));
        assert_eq!(canvas.pixel(39, 39), Some(Color::WHITE));
    }

    #[test]
    fn inner_background_covers_outer_padding_shows_through() {
        let canvas = render(
            "<div class=\"outer\"><div class=\"inner\">hi</div></div>",
            ".outer { background-color: red; padding: 10px; } .inner { background-color: blue; }",
            40,
            40,
        );
        assert_eq!(canvas.pixel(5, 5), Some(Color::rgb(255, 0, 0)));
        assert_eq!(canvas.pixel(20, 12), Some(Color::rgb(0, 0, 255)));
    }

    #[test]
    fn border_shorthand_draws_edges_only() {
        let canvas = render(
            "<div>x</div>",
            "div { background-color: white; border: 2px solid black; }",
            40,
            40,
        );
        assert_eq!(canvas.pixel(20, 1), Some(Color::BLACK));
        assert_eq!(canvas.pixel(1, 10), Some(Color::BLACK));
        assert_eq!(canvas.pixel(20, 10), Some(Color::WHITE));
    }

    #[test]
    fn text_paints_word_blocks_in_the_text_color() {
        let canvas = render("<p>hi</p>", "p { color: blue; }", 40, 40);
        assert_eq!(canvas.pixel(4, 10), Some(Color::rgb(0, 0, 255)));
        assert_eq!(canvas.pixel(4, 1), Some(Color::WHITE));
        assert_eq!(canvas.pixel(20, 10), Some(Color::WHITE));
    }

    #[test]
    fn unknown_colors_paint_nothing() {
        let canvas = render(
            "<div>hi</div>",
            "div { background-color: blurple; }",
            40,
            40,
        );
        assert_eq!(canvas.pixel(20, 10), Some(Color::WHITE));
    }

    #[test]
    fn empty_page_renders_white() {
        let canvas = render("", "", 10, 10);
        assert_eq!(canvas.pixel(0, 0), Some(Color::WHITE));
        assert_eq!(canvas.pixel(9, 9), Some(Color::WHITE));
    }
}
