//! The DOM: a tiny tree of nodes. Nothing fancy yet, just enough to hold a page.

/// Tags that never have children or an end tag.
pub const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
    "source", "track", "wbr",
];

/// One node in the tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Document(Vec<Node>),
    Element(Element),
    Text(String),
    Comment(String),
}

/// An element: tag name, attributes in order, children.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub tag: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    /// Value of an attribute, if present.
    pub fn get_attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// True if the `class` attribute lists this class (whitespace separated).
    pub fn has_class(&self, class: &str) -> bool {
        self.get_attribute("class")
            .map_or(false, |c| c.split_whitespace().any(|part| part == class))
    }
}

impl Node {
    /// Children of this node (empty for text and comments).
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Document(children) => children,
            Node::Element(el) => &el.children,
            Node::Text(_) | Node::Comment(_) => &[],
        }
    }

    /// Tag name if this is an element.
    pub fn tag_name(&self) -> Option<&str> {
        match self {
            Node::Element(el) => Some(&el.tag),
            _ => None,
        }
    }

    /// Value of an attribute, if this is an element and has it.
    pub fn get_attribute(&self, name: &str) -> Option<&str> {
        match self {
            Node::Element(el) => el.get_attribute(name),
            _ => None,
        }
    }

    /// The `<html>` element of a parsed document, if there is one.
    pub fn document_element(&self) -> Option<&Node> {
        self.children().iter().find(|n| n.tag_name() == Some("html"))
    }

    /// The `<head>` element, if the document has one.
    pub fn head(&self) -> Option<&Node> {
        self.document_element()
            .and_then(|html| html.children().iter().find(|n| n.tag_name() == Some("head")))
    }

    /// The `<body>` element, if the document has one.
    pub fn body(&self) -> Option<&Node> {
        self.document_element()
            .and_then(|html| html.children().iter().find(|n| n.tag_name() == Some("body")))
    }

    /// All the text inside this node, concatenated.
    pub fn text_content(&self) -> String {
        match self {
            Node::Text(t) => t.clone(),
            Node::Document(children) | Node::Element(Element { children, .. }) => {
                children.iter().map(|c| c.text_content()).collect()
            }
            Node::Comment(_) => String::new(),
        }
    }

    /// Every element with this tag, in document order.
    pub fn find_all<'a>(&'a self, tag: &str) -> Vec<&'a Node> {
        let mut out = Vec::new();
        self.collect(tag, &mut out);
        out
    }

    fn collect<'a>(&'a self, tag: &str, out: &mut Vec<&'a Node>) {
        if self.tag_name() == Some(tag) {
            out.push(self);
        }
        for child in self.children() {
            child.collect(tag, out);
        }
    }

    /// The first element with this id, in document order.
    pub fn get_element_by_id<'a>(&'a self, id: &str) -> Option<&'a Node> {
        if self.get_attribute("id") == Some(id) {
            return Some(self);
        }
        self.children()
            .iter()
            .find_map(|child| child.get_element_by_id(id))
    }

    /// Every element that has this class, in document order.
    pub fn get_elements_by_class_name<'a>(&'a self, class: &str) -> Vec<&'a Node> {
        let mut out = Vec::new();
        self.collect_class(class, &mut out);
        out
    }

    fn collect_class<'a>(&'a self, class: &str, out: &mut Vec<&'a Node>) {
        if let Node::Element(el) = self {
            if el.has_class(class) {
                out.push(self);
            }
        }
        for child in self.children() {
            child.collect_class(class, out);
        }
    }

    /// Serialize this node back to HTML (handy for debugging the parser).
    pub fn to_html(&self) -> String {
        match self {
            Node::Document(children) => children.iter().map(|c| c.to_html()).collect(),
            Node::Text(t) => escape_text(t),
            Node::Comment(c) => format!("<!--{}-->", c),
            Node::Element(el) => {
                let mut out = String::new();
                out.push('<');
                out.push_str(&el.tag);
                for (name, value) in &el.attributes {
                    out.push(' ');
                    out.push_str(name);
                    if !value.is_empty() {
                        out.push_str("=\"");
                        out.push_str(&escape_attr(value));
                        out.push('"');
                    }
                }
                out.push('>');
                if !VOID_ELEMENTS.contains(&el.tag.as_str()) {
                    for child in &el.children {
                        out.push_str(&child.to_html());
                    }
                    out.push_str("</");
                    out.push_str(&el.tag);
                    out.push('>');
                }
                out
            }
        }
    }
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(tag: &str) -> Node {
        Node::Element(Element {
            tag: tag.to_string(),
            attributes: vec![],
            children: vec![],
        })
    }

    #[test]
    fn get_element_by_id_finds_nested() {
        let dom = Node::Document(vec![Node::Element(Element {
            tag: "div".into(),
            attributes: vec![("id".into(), "main".into())],
            children: vec![Node::Element(Element {
                tag: "p".into(),
                attributes: vec![("id".into(), "intro".into())],
                children: vec![Node::Text("hi".into())],
            })],
        })]);
        assert_eq!(dom.get_element_by_id("intro").unwrap().tag_name(), Some("p"));
        assert_eq!(dom.get_element_by_id("main").unwrap().tag_name(), Some("div"));
        assert!(dom.get_element_by_id("nope").is_none());
    }

    #[test]
    fn get_elements_by_class_name_matches_whole_words() {
        let dom = Node::Document(vec![
            el("p"),
            Node::Element(Element {
                tag: "div".into(),
                attributes: vec![("class".into(), "card big".into())],
                children: vec![],
            }),
            Node::Element(Element {
                tag: "span".into(),
                attributes: vec![("class".into(), "card".into())],
                children: vec![],
            }),
            Node::Element(Element {
                tag: "a".into(),
                attributes: vec![("class".into(), "cardigan".into())],
                children: vec![],
            }),
        ]);
        let found = dom.get_elements_by_class_name("card");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].tag_name(), Some("div"));
        assert_eq!(found[1].tag_name(), Some("span"));
    }

    #[test]
    fn to_html_round_trips_a_page() {
        let dom = Node::Document(vec![Node::Element(Element {
            tag: "p".into(),
            attributes: vec![("class".into(), "note".into())],
            children: vec![
                Node::Text("a & b".into()),
                Node::Element(Element {
                    tag: "br".into(),
                    attributes: vec![],
                    children: vec![],
                }),
                Node::Text("c".into()),
            ],
        })]);
        assert_eq!(dom.to_html(), "<p class=\"note\">a &amp; b<br>c</p>");
    }

    #[test]
    fn to_html_keeps_comments() {
        let dom = Node::Document(vec![Node::Comment(" hi ".into()), el("p")]);
        assert_eq!(dom.to_html(), "<!-- hi --><p></p>");
    }

    #[test]
    fn to_html_escapes_quotes_in_attributes() {
        let dom = Node::Element(Element {
            tag: "a".into(),
            attributes: vec![("title".into(), "say \"hi\"".into())],
            children: vec![],
        });
        assert_eq!(dom.to_html(), "<a title=\"say &quot;hi&quot;\"></a>");
    }
}
