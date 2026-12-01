//! Turns tokens into a DOM tree.
//!
//! Stack-based, forgiving like a real browser: unclosed tags get closed at
//! the end, a stray end tag is ignored, void elements never get children.
//! Full tree-construction rules (implicit html/head/body and friends) come
//! in stage 1 — this is the foundation.

use crate::dom::{Element, Node};
use crate::tokenizer::{Token, Tokenizer};

/// Tags that never have children or an end tag.
pub const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
    "source", "track", "wbr",
];

/// Parse a whole HTML document into a DOM tree.
pub fn parse(input: &str) -> Node {
    let mut tokenizer = Tokenizer::new(input);
    let mut root: Vec<Node> = Vec::new();
    let mut stack: Vec<Element> = Vec::new();

    loop {
        match tokenizer.next_token() {
            Token::Eof => break,
            Token::Doctype => {}
            Token::Text(text) => {
                if !text.is_empty() {
                    attach(&mut stack, &mut root, Node::Text(text));
                }
            }
            Token::Comment(text) => {
                attach(&mut stack, &mut root, Node::Comment(text));
            }
            Token::StartTag {
                name,
                attrs,
                self_closing,
            } => {
                let el = Element {
                    tag: name.clone(),
                    attributes: attrs,
                    children: Vec::new(),
                };
                if self_closing || VOID_ELEMENTS.contains(&name.as_str()) {
                    attach(&mut stack, &mut root, Node::Element(el));
                } else {
                    stack.push(el);
                }
            }
            Token::EndTag { name } => {
                // walk down the stack looking for the matching open tag
                if let Some(pos) = stack.iter().rposition(|el| el.tag == name) {
                    while stack.len() > pos {
                        let el = stack.pop().unwrap();
                        attach(&mut stack, &mut root, Node::Element(el));
                    }
                }
                // no match: stray end tag, just ignore it
            }
        }
    }

    // whatever is still open gets closed at the end
    while let Some(el) = stack.pop() {
        attach(&mut stack, &mut root, Node::Element(el));
    }

    Node::Document(root)
}

fn attach(stack: &mut Vec<Element>, root: &mut Vec<Node>, node: Node) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => root.push(node),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_page_nests() {
        let dom = parse("<html><head><title>Hi</title></head><body><p>hello</p></body></html>");
        assert_eq!(dom.text_content(), "Hihello");
        assert_eq!(dom.find_all("p").len(), 1);
        assert_eq!(dom.find_all("title")[0].text_content(), "Hi");
    }

    #[test]
    fn attributes_are_reachable() {
        let dom = parse(r#"<a href="https://example.com">click</a>"#);
        let link = dom.find_all("a")[0];
        assert_eq!(link.get_attribute("href"), Some("https://example.com"));
        assert_eq!(link.get_attribute("nope"), None);
    }

    #[test]
    fn unclosed_tags_close_at_eof() {
        let dom = parse("<div><p>hi");
        let div = dom.find_all("div")[0];
        assert_eq!(div.find_all("p").len(), 1);
        assert_eq!(dom.text_content(), "hi");
    }

    #[test]
    fn mismatched_end_tag_ignored() {
        // </span> has no open span, so it is dropped; the div still closes fine
        let dom = parse("<div>text</span></div>");
        assert_eq!(dom.find_all("div").len(), 1);
        assert_eq!(dom.text_content(), "text");
    }

    #[test]
    fn end_tag_closes_everything_above_it() {
        let dom = parse("<div><span>x</div>");
        let div = dom.find_all("div")[0];
        assert_eq!(div.find_all("span").len(), 1);
        assert_eq!(dom.text_content(), "x");
    }

    #[test]
    fn void_elements_have_no_children() {
        let dom = parse("<p>a<br>b<img src=\"x.png\"></p>");
        assert_eq!(dom.find_all("br").len(), 1);
        assert_eq!(dom.find_all("img").len(), 1);
        assert_eq!(dom.find_all("img")[0].children().len(), 0);
        assert_eq!(dom.text_content(), "ab");
    }

    #[test]
    fn comments_and_doctype_do_not_break_anything() {
        let dom = parse("<!DOCTYPE html><!-- note --><p>hi</p>");
        assert_eq!(dom.text_content(), "hi");
        assert_eq!(dom.find_all("p").len(), 1);
    }

    #[test]
    fn find_all_returns_every_match() {
        let dom = parse("<ul><li>one</li><li>two</li><li>three</li></ul>");
        assert_eq!(dom.find_all("li").len(), 3);
        assert_eq!(dom.text_content(), "onetwothree");
    }
}
