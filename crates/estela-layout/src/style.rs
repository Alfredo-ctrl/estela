//! A styled node: a DOM node plus the declarations that won for it.
//!
//! The cascade already decided which declarations apply; here we add the
//! two things layout needs on top: inherited `font-size` (16px by default)
//! and the `display` of each element (from the style, or from the tag).

use std::collections::HashMap;

use estela_css::{computed_style, LengthUnit, Stylesheet, Value};
use estela_html::Node;

/// How this node shows up in layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    None,
}

/// One DOM node with its winning declarations and styled children.
#[derive(Debug)]
pub struct StyledNode<'a> {
    pub node: &'a Node,
    pub style: HashMap<String, Value>,
    pub children: Vec<StyledNode<'a>>,
}

/// Style a whole document: every element gets its cascade result,
/// every text node inherits its parent's font size.
pub fn style_tree<'a>(node: &'a Node, sheet: &Stylesheet) -> StyledNode<'a> {
    style_tree_with_font_size(node, sheet, 16.0)
}

fn style_tree_with_font_size<'a>(
    node: &'a Node,
    sheet: &Stylesheet,
    parent_font_size: f32,
) -> StyledNode<'a> {
    match node {
        Node::Element(el) => {
            let mut style = computed_style(el, sheet);
            let font_size = style
                .get("font-size")
                .and_then(|v| length_px(v, 0.0, parent_font_size))
                .unwrap_or(parent_font_size);
            style.insert("font-size".into(), Value::Length(font_size, LengthUnit::Px));
            let children = el
                .children
                .iter()
                .map(|child| style_tree_with_font_size(child, sheet, font_size))
                .collect();
            StyledNode {
                node,
                style,
                children,
            }
        }
        Node::Document(children) => {
            let children = children
                .iter()
                .map(|child| style_tree_with_font_size(child, sheet, parent_font_size))
                .collect();
            StyledNode {
                node,
                style: HashMap::new(),
                children,
            }
        }
        _ => StyledNode {
            node,
            style: font_size_style(parent_font_size),
            children: vec![],
        },
    }
}

fn font_size_style(font_size: f32) -> HashMap<String, Value> {
    let mut style = HashMap::new();
    style.insert("font-size".into(), Value::Length(font_size, LengthUnit::Px));
    style
}

impl StyledNode<'_> {
    /// The `display` of this node: from the style, or the tag's default.
    pub fn display(&self) -> Display {
        if let Some(Value::Keyword(keyword)) = self.style.get("display") {
            return match keyword.as_str() {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "none" => Display::None,
                _ => default_display(self.node),
            };
        }
        default_display(self.node)
    }

    /// The font size that applies here (always set by `style_tree`).
    pub fn font_size(&self) -> f32 {
        self.style
            .get("font-size")
            .and_then(|v| length_px(v, 0.0, 16.0))
            .unwrap_or(16.0)
    }

    /// A length from the style, resolved against `containing` for `%`.
    pub fn length(&self, name: &str, containing: f32) -> Option<f32> {
        self.style
            .get(name)
            .and_then(|v| length_px(v, containing, self.font_size()))
    }
}

/// Default display by tag. Head stuff never renders; most things are blocks.
fn default_display(node: &Node) -> Display {
    match node.tag_name() {
        Some("html") | Some("body") | Some("div") | Some("p") | Some("h1") | Some("h2")
        | Some("h3") | Some("h4") | Some("h5") | Some("h6") | Some("ul") | Some("ol")
        | Some("li") | Some("section") | Some("article") | Some("header") | Some("footer")
        | Some("main") | Some("nav") | Some("form") | Some("blockquote") | Some("pre")
        | Some("table") => Display::Block,
        Some("head") | Some("title") | Some("script") | Some("style") | Some("meta")
        | Some("link") => Display::None,
        Some(_) => Display::Inline,
        // Text nodes and the document itself lay out inline.
        None => Display::Inline,
    }
}

/// A CSS value as pixels. Percentages use `containing`; em uses `font_size`.
pub fn length_px(value: &Value, containing: f32, font_size: f32) -> Option<f32> {
    match value {
        Value::Length(n, LengthUnit::Px) => Some(*n),
        Value::Length(n, LengthUnit::Em) => Some(n * font_size),
        Value::Length(n, LengthUnit::Rem) => Some(n * 16.0),
        Value::Length(n, LengthUnit::Pt) => Some(n * 96.0 / 72.0),
        Value::Percentage(p) => Some(containing * p / 100.0),
        _ => None,
    }
}

/// One side of `margin` or `padding`: the side property wins, then the
/// shorthand when it is a single length, then zero.
pub fn edge_length(
    style: &HashMap<String, Value>,
    shorthand: &str,
    side: &str,
    containing: f32,
    font_size: f32,
) -> f32 {
    let side_name = format!("{}-{}", shorthand, side);
    if let Some(value) = style.get(&side_name) {
        if let Some(px) = length_px(value, containing, font_size) {
            return px;
        }
    }
    if let Some(value) = style.get(shorthand) {
        if let Some(px) = length_px(value, containing, font_size) {
            return px;
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use estela_css::parse_stylesheet;
    use estela_html::{Element, Node};

    fn el(tag: &str, children: Vec<Node>) -> Node {
        Node::Element(Element {
            tag: tag.into(),
            attributes: vec![],
            children,
        })
    }

    fn text(t: &str) -> Node {
        Node::Text(t.into())
    }

    #[test]
    fn display_comes_from_the_tag_by_default() {
        let sheet = parse_stylesheet("");
        let node = el("div", vec![el("span", vec![])]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(tree.display(), Display::Block);
        assert_eq!(tree.children[0].display(), Display::Inline);
    }

    #[test]
    fn display_none_in_style_wins() {
        let sheet = parse_stylesheet("div { display: none; }");
        let node = el("div", vec![]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(tree.display(), Display::None);
    }

    #[test]
    fn style_can_flip_display() {
        let sheet = parse_stylesheet("span { display: block; }");
        let node = el("span", vec![]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(tree.display(), Display::Block);
    }

    #[test]
    fn head_stuff_never_renders() {
        let sheet = parse_stylesheet("");
        for tag in ["head", "title", "script", "style", "meta"] {
            let node = el(tag, vec![]);
            let tree = style_tree(&node, &sheet);
            assert_eq!(tree.display(), Display::None, "{}", tag);
        }
    }

    #[test]
    fn font_size_inherits_down_the_tree() {
        let sheet = parse_stylesheet("div { font-size: 20px; }");
        let node = el("div", vec![text("hi")]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(tree.font_size(), 20.0);
        assert_eq!(tree.children[0].font_size(), 20.0);
    }

    #[test]
    fn font_size_defaults_to_16() {
        let sheet = parse_stylesheet("");
        let node = el("p", vec![text("hi")]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(tree.font_size(), 16.0);
        assert_eq!(tree.children[0].font_size(), 16.0);
    }

    #[test]
    fn lengths_resolve_px_percent_and_em() {
        assert_eq!(length_px(&Value::parse("10px"), 200.0, 16.0), Some(10.0));
        assert_eq!(length_px(&Value::parse("50%"), 200.0, 16.0), Some(100.0));
        assert_eq!(length_px(&Value::parse("2em"), 200.0, 16.0), Some(32.0));
        assert_eq!(length_px(&Value::parse("red"), 200.0, 16.0), None);
    }

    #[test]
    fn edge_reads_side_then_shorthand() {
        let sheet = parse_stylesheet("div { margin: 5px; margin-left: 9px; }");
        let node = el("div", vec![]);
        let tree = style_tree(&node, &sheet);
        assert_eq!(edge_length(&tree.style, "margin", "left", 0.0, 16.0), 9.0);
        assert_eq!(edge_length(&tree.style, "margin", "right", 0.0, 16.0), 5.0);
        assert_eq!(edge_length(&tree.style, "padding", "top", 0.0, 16.0), 0.0);
    }
}
