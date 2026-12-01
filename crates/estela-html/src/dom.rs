//! The DOM: a tiny tree of nodes. Nothing fancy yet, just enough to hold a page.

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
            Node::Element(el) => el
                .attributes
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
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
}
