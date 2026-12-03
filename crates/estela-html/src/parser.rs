//! Turns tokens into a DOM tree.
//!
//! Stack-based, forgiving like a real browser: unclosed tags get closed at
//! the end, a stray end tag is ignored, void elements never get children.
//! Stage 1 adds the tree-construction bits that make pages usable:
//! implicit html/head/body, auto-closing <p>/<li>/<td> and friends,
//! raw text in <script>/<style> and RCDATA in <title>/<textarea>.

use crate::dom::{Element, Node, VOID_ELEMENTS};
use crate::tokenizer::{decode_entities, Token, Tokenizer};

/// Elements that close an open <p> when they start.
const BLOCK_CLOSES_P: &[&str] = &[
    "address", "article", "aside", "blockquote", "div", "dl", "fieldset", "figure", "footer",
    "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "main", "nav", "ol", "p",
    "pre", "section", "table", "ul",
];

/// Tags that belong in <head> when the page doesn't say otherwise.
const HEAD_CONTENT: &[&str] = &["base", "link", "meta", "noscript", "script", "style", "title"];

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
                // a second <html>, <head> or <body> is just ignored
                if matches!(name.as_str(), "html" | "head" | "body")
                    && stack.iter().any(|el| el.tag == name)
                {
                    continue;
                }
                close_implied(&mut stack, &mut root, &name);
                let el = Element {
                    tag: name.clone(),
                    attributes: attrs,
                    children: Vec::new(),
                };
                if self_closing || VOID_ELEMENTS.contains(&name.as_str()) {
                    attach(&mut stack, &mut root, Node::Element(el));
                } else {
                    let raw = matches!(name.as_str(), "script" | "style");
                    let rcdata = matches!(name.as_str(), "title" | "textarea");
                    stack.push(el);
                    if raw || rcdata {
                        // the content is text, not markup: read it raw
                        // (entities still decoded for title/textarea)
                        let text = tokenizer.read_raw_text_until(&name);
                        let text = if rcdata { decode_entities(&text) } else { text };
                        if !text.is_empty() {
                            attach(&mut stack, &mut root, Node::Text(text));
                        }
                    }
                }
            }
            Token::EndTag { name } => {
                if name == "br" {
                    // </br> is treated as <br> in real browsers
                    attach(
                        &mut stack,
                        &mut root,
                        Node::Element(Element {
                            tag: "br".into(),
                            attributes: vec![],
                            children: vec![],
                        }),
                    );
                } else if let Some(pos) = stack.iter().rposition(|el| el.tag == name) {
                    close_to(&mut stack, &mut root, pos);
                }
                // no match: stray end tag, just ignore it
            }
        }
    }

    // whatever is still open gets closed at the end
    while let Some(el) = stack.pop() {
        attach(&mut stack, &mut root, Node::Element(el));
    }

    normalize_document(root)
}

fn attach(stack: &mut Vec<Element>, root: &mut Vec<Node>, node: Node) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => root.push(node),
    }
}

/// Close everything from `pos` up, attaching each closed element to its parent.
fn close_to(stack: &mut Vec<Element>, root: &mut Vec<Node>, pos: usize) {
    while stack.len() > pos {
        let el = stack.pop().unwrap();
        attach(stack, root, Node::Element(el));
    }
}

/// Close the nearest open element whose tag is in `tags`, if there is one.
fn close_nearest(stack: &mut Vec<Element>, root: &mut Vec<Node>, tags: &[&str]) {
    if let Some(pos) = stack.iter().rposition(|el| tags.contains(&el.tag.as_str())) {
        close_to(stack, root, pos);
    }
}

/// Close elements the spec closes implicitly before this start tag.
fn close_implied(stack: &mut Vec<Element>, root: &mut Vec<Node>, name: &str) {
    match name {
        "li" => close_nearest(stack, root, &["li"]),
        "dt" | "dd" => close_nearest(stack, root, &["dt", "dd"]),
        "tr" => close_nearest(stack, root, &["tr"]),
        "td" | "th" => close_nearest(stack, root, &["td", "th"]),
        "option" => close_nearest(stack, root, &["option"]),
        "optgroup" => close_nearest(stack, root, &["optgroup", "option"]),
        _ => {}
    }
    // a <p> closes itself, and any block-level start closes an open <p>
    if name == "p" || BLOCK_CLOSES_P.contains(&name) {
        if let Some(pos) = stack.iter().rposition(|el| el.tag == "p") {
            // only if nothing block-level sits between the <p> and here
            if stack[pos + 1..]
                .iter()
                .all(|el| !BLOCK_CLOSES_P.contains(&el.tag.as_str()))
            {
                close_to(stack, root, pos);
            }
        }
    }
}

/// Turn the flat top-level nodes into a real document: one <html> holding
/// a <head> and a <body>. Content the page didn't place explicitly gets
/// sorted: head stuff (title, meta, ...) into <head>, the rest into <body>.
fn normalize_document(root: Vec<Node>) -> Node {
    // pull out the first <html> element, if the page has one
    let html_pos = root.iter().position(|n| n.tag_name() == Some("html"));
    let mut before: Vec<Node> = Vec::new();
    let mut children: Vec<Node> = Vec::new();
    match html_pos {
        Some(pos) => {
            let mut nodes = root.into_iter();
            for node in nodes.by_ref().take(pos) {
                match node {
                    Node::Comment(_) => before.push(node),
                    Node::Text(t) if t.trim().is_empty() => {}
                    other => children.push(other),
                }
            }
            let html = nodes.next().unwrap();
            if let Node::Element(el) = html {
                children.extend(el.children);
            }
            // anything after </html> just goes into the body too
            children.extend(nodes);
        }
        None => children = root,
    }

    // flatten any extra <html> wrappers left over
    let mut flat: Vec<Node> = Vec::new();
    for node in children {
        if node.tag_name() == Some("html") {
            if let Node::Element(el) = node {
                flat.extend(el.children);
                continue;
            }
        }
        flat.push(node);
    }

    let html = build_html(flat);
    before.push(Node::Element(html));
    Node::Document(before)
}

fn build_html(children: Vec<Node>) -> Element {
    let mut head: Option<Element> = None;
    let mut body: Option<Element> = None;
    let mut stray: Vec<Node> = Vec::new();
    for child in children {
        if let Node::Element(el) = &child {
            if el.tag == "head" && head.is_none() {
                head = Some(el.clone());
                continue;
            }
            if el.tag == "body" && body.is_none() {
                body = Some(el.clone());
                continue;
            }
        }
        stray.push(child);
    }

    // sort whatever is left: head stuff before the body starts, the rest after
    let mut head_nodes: Vec<Node> = Vec::new();
    let mut body_nodes: Vec<Node> = Vec::new();
    let mut body_started = body.is_some();
    for node in stray {
        match &node {
            Node::Text(t) if t.trim().is_empty() && !body_started => continue,
            Node::Element(el) if !body_started && HEAD_CONTENT.contains(&el.tag.as_str()) => {
                head_nodes.push(node)
            }
            Node::Comment(_) if !body_started => head_nodes.push(node),
            _ => {
                body_started = true;
                body_nodes.push(node);
            }
        }
    }

    let mut head_el = head.unwrap_or(Element {
        tag: "head".into(),
        attributes: vec![],
        children: vec![],
    });
    head_el.children.extend(head_nodes);
    let mut body_el = body.unwrap_or(Element {
        tag: "body".into(),
        attributes: vec![],
        children: vec![],
    });
    body_el.children.extend(body_nodes);
    Element {
        tag: "html".into(),
        attributes: vec![],
        children: vec![Node::Element(head_el), Node::Element(body_el)],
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

    #[test]
    fn implicit_html_head_body() {
        let dom = parse("<p>hi</p>");
        let html = dom.document_element().unwrap();
        assert_eq!(html.tag_name(), Some("html"));
        assert_eq!(dom.head().unwrap().children().len(), 0);
        let body = dom.body().unwrap();
        assert_eq!(body.children().len(), 1);
        assert_eq!(body.children()[0].tag_name(), Some("p"));
    }

    #[test]
    fn head_content_goes_to_head() {
        let dom = parse("<title>T</title><meta charset=\"utf-8\"><p>hi</p>");
        let head = dom.head().unwrap();
        assert_eq!(head.find_all("title").len(), 1);
        assert_eq!(head.find_all("meta").len(), 1);
        let body = dom.body().unwrap();
        assert_eq!(body.find_all("p").len(), 1);
        assert_eq!(body.find_all("title").len(), 0);
    }

    #[test]
    fn explicit_structure_is_kept() {
        let dom = parse("<html><head><title>T</title></head><body><p>hi</p></body></html>");
        assert_eq!(dom.head().unwrap().find_all("title").len(), 1);
        assert_eq!(dom.body().unwrap().find_all("p").len(), 1);
    }

    #[test]
    fn p_closes_itself() {
        let dom = parse("<p>one<p>two");
        let body = dom.body().unwrap();
        assert_eq!(body.find_all("p").len(), 2);
        assert_eq!(body.children().len(), 2);
        assert_eq!(dom.text_content(), "onetwo");
    }

    #[test]
    fn block_start_closes_p() {
        let dom = parse("<p>text<div>box</div>");
        let body = dom.body().unwrap();
        assert_eq!(body.find_all("p").len(), 1);
        assert_eq!(body.find_all("div").len(), 1);
        assert_eq!(body.children().len(), 2);
    }

    #[test]
    fn li_closes_itself() {
        let dom = parse("<ul><li>one<li>two</ul>");
        let ul = dom.find_all("ul")[0];
        assert_eq!(ul.find_all("li").len(), 2);
        assert_eq!(dom.text_content(), "onetwo");
    }

    #[test]
    fn script_content_is_raw_text() {
        let dom = parse("<script>if (a < b) { x = '<div>'; }</script><p>hi</p>");
        let script = dom.find_all("script")[0];
        assert_eq!(script.text_content(), "if (a < b) { x = '<div>'; }");
        assert_eq!(dom.find_all("div").len(), 0);
        assert_eq!(dom.find_all("p").len(), 1);
    }

    #[test]
    fn style_content_is_raw_text() {
        let dom = parse("<style>a > b { color: red }</style>");
        let style = dom.find_all("style")[0];
        assert_eq!(style.text_content(), "a > b { color: red }");
    }

    #[test]
    fn title_decodes_entities() {
        let dom = parse("<title>fish &amp; chips</title>");
        assert_eq!(dom.find_all("title")[0].text_content(), "fish & chips");
    }

    #[test]
    fn textarea_is_rcdata_not_markup() {
        let dom = parse("<textarea><b>no</b></textarea>");
        let area = dom.find_all("textarea")[0];
        assert_eq!(area.text_content(), "<b>no</b>");
        assert_eq!(dom.find_all("b").len(), 0);
    }

    #[test]
    fn table_cells_close_each_other() {
        let dom = parse("<table><tr><td>a<td>b</tr></table>");
        let tr = dom.find_all("tr")[0];
        assert_eq!(tr.find_all("td").len(), 2);
        assert_eq!(dom.text_content(), "ab");
    }

    #[test]
    fn br_end_tag_becomes_br() {
        let dom = parse("<p>a</br>b</p>");
        assert_eq!(dom.find_all("br").len(), 1);
        assert_eq!(dom.text_content(), "ab");
    }

    #[test]
    fn to_html_of_parsed_page() {
        let dom = parse("<p class=\"note\">hi</p>");
        assert_eq!(
            dom.to_html(),
            "<html><head></head><body><p class=\"note\">hi</p></body></html>"
        );
    }

    #[test]
    fn empty_input_gives_empty_document() {
        let dom = parse("");
        assert!(dom.document_element().is_some());
        assert_eq!(dom.head().unwrap().children().len(), 0);
        assert_eq!(dom.body().unwrap().children().len(), 0);
        assert_eq!(dom.text_content(), "");
    }

    #[test]
    fn bare_text_lands_in_body() {
        let dom = parse("hello");
        assert_eq!(dom.head().unwrap().children().len(), 0);
        assert_eq!(dom.body().unwrap().text_content(), "hello");
    }

    #[test]
    fn text_content_skips_comments() {
        let dom = parse("<p>one<!-- hidden -->two</p>");
        assert_eq!(dom.find_all("p")[0].text_content(), "onetwo");
    }

    #[test]
    fn get_element_by_id_returns_first() {
        let dom = parse("<div id=\"x\">first</div><div id=\"x\">second</div>");
        assert_eq!(dom.get_element_by_id("x").unwrap().text_content(), "first");
    }
}
