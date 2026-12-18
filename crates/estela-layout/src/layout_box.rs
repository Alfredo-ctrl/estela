//! The layout tree: one box per styled node, plus anonymous boxes.
//!
//! Block boxes stack vertically. Inline boxes and text live inside lines,
//! so a block with mixed children gets its inline runs wrapped in
//! anonymous block boxes — the same trick real engines use.

use std::collections::HashMap;

use estela_css::Value;
use estela_html::Node;

use crate::geometry::Dimensions;
use crate::style::{Display, StyledNode};

/// What kind of box this is.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxType {
    Block,
    Inline,
    /// A wrapper around a run of inline content inside a block.
    AnonymousBlock,
    /// A run of text (never whitespace-only).
    Text(String),
}

/// One box in the layout tree.
#[derive(Debug)]
pub struct LayoutBox {
    pub box_type: BoxType,
    pub dimensions: Dimensions,
    pub children: Vec<LayoutBox>,
    /// The declarations that won for this node (font size lives here).
    pub style: HashMap<String, Value>,
    /// Which element this box came from, by document order — the
    /// thread mouse hit testing follows back to the live DOM.
    /// Anonymous and text boxes have none.
    pub element_index: Option<usize>,
}

impl LayoutBox {
    pub fn new(box_type: BoxType) -> LayoutBox {
        LayoutBox {
            box_type,
            dimensions: Dimensions::default(),
            children: vec![],
            style: HashMap::new(),
            element_index: None,
        }
    }

    /// The font size that applies to this box (16px when nothing says otherwise).
    pub fn font_size(&self) -> f32 {
        self.style
            .get("font-size")
            .and_then(|v| crate::style::length_px(v, 0.0, 16.0))
            .unwrap_or(16.0)
    }

    /// Build a layout tree from a styled node. `None` means "renders nothing".
    pub fn build(styled: &StyledNode) -> Option<LayoutBox> {
        match styled.node {
            Node::Document(_) => {
                let mut root = LayoutBox::new(BoxType::AnonymousBlock);
                for child in &styled.children {
                    if let Some(child_box) = LayoutBox::build(child) {
                        root.children.push(child_box);
                    }
                }
                Some(root)
            }
            Node::Element(_) => match styled.display() {
                Display::None => None,
                Display::Block => {
                    let mut box_ = LayoutBox::new(BoxType::Block);
                    box_.style = styled.style.clone();
                    box_.element_index = styled.element_index;
                    LayoutBox::add_block_children(&mut box_, styled);
                    Some(box_)
                }
                Display::Inline => {
                    let mut box_ = LayoutBox::new(BoxType::Inline);
                    box_.style = styled.style.clone();
                    box_.element_index = styled.element_index;
                    for child in &styled.children {
                        if let Some(child_box) = LayoutBox::build(child) {
                            box_.children.push(child_box);
                        }
                    }
                    Some(box_)
                }
            },
            Node::Text(text) => {
                if text.trim().is_empty() {
                    // Whitespace between blocks is just noise for now.
                    None
                } else {
                    let mut box_ = LayoutBox::new(BoxType::Text(text.clone()));
                    box_.style = styled.style.clone();
                    Some(box_)
                }
            }
            Node::Comment(_) => None,
        }
    }

    /// Children of a block: block children stay as they are, runs of inline
    /// children get wrapped in one anonymous block each.
    fn add_block_children(box_: &mut LayoutBox, styled: &StyledNode) {
        let mut inline_run: Vec<LayoutBox> = vec![];
        for child in &styled.children {
            let Some(child_box) = LayoutBox::build(child) else {
                continue;
            };
            if child_box.is_inline_level() {
                inline_run.push(child_box);
            } else {
                if !inline_run.is_empty() {
                    let mut anon = LayoutBox::new(BoxType::AnonymousBlock);
                    anon.children = std::mem::take(&mut inline_run);
                    box_.children.push(anon);
                }
                box_.children.push(child_box);
            }
        }
        if !inline_run.is_empty() {
            let mut anon = LayoutBox::new(BoxType::AnonymousBlock);
            anon.children = inline_run;
            box_.children.push(anon);
        }
    }

    pub(crate) fn is_inline_level(&self) -> bool {
        matches!(self.box_type, BoxType::Inline | BoxType::Text(_))
    }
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

    fn build(node: &Node) -> LayoutBox {
        let sheet = parse_stylesheet("");
        LayoutBox::build(&crate::style::style_tree(node, &sheet)).unwrap()
    }

    #[test]
    fn block_children_stay_blocks() {
        let root = build(&el("div", vec![el("p", vec![]), el("p", vec![])]));
        assert_eq!(root.box_type, BoxType::Block);
        assert_eq!(root.children.len(), 2);
        assert!(root.children.iter().all(|c| c.box_type == BoxType::Block));
    }

    #[test]
    fn inline_runs_get_one_anonymous_block_each() {
        let root = build(&el(
            "div",
            vec![
                text("hello"),
                el("span", vec![text("world")]),
                el("p", vec![]),
                text("tail"),
            ],
        ));
        assert_eq!(root.children.len(), 3);
        assert_eq!(root.children[0].box_type, BoxType::AnonymousBlock);
        assert_eq!(root.children[0].children.len(), 2);
        assert_eq!(root.children[1].box_type, BoxType::Block);
        assert_eq!(root.children[2].box_type, BoxType::AnonymousBlock);
    }

    #[test]
    fn display_none_builds_nothing() {
        let sheet = parse_stylesheet("p { display: none; }");
        let node = el("div", vec![el("p", vec![text("x")])]);
        let tree = crate::style::style_tree(&node, &sheet);
        let root = LayoutBox::build(&tree).unwrap();
        assert!(root.children.is_empty());
    }

    #[test]
    fn head_and_whitespace_text_are_skipped() {
        let root = build(&el(
            "html",
            vec![
                el("head", vec![el("title", vec![text("t")])]),
                el("body", vec![text("  "), text("hi")]),
            ],
        ));
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].box_type, BoxType::Block); // body
    }

    #[test]
    fn text_boxes_keep_their_font_size() {
        let sheet = parse_stylesheet("p { font-size: 20px; }");
        let node = el("p", vec![text("hi")]);
        let tree = crate::style::style_tree(&node, &sheet);
        let root = LayoutBox::build(&tree).unwrap();
        let anon = &root.children[0];
        assert_eq!(anon.children[0].font_size(), 20.0);
    }
}
