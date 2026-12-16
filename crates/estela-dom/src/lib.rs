//! A small DOM: the parsed page as a tree scripts can read and change.
//!
//! Nodes live in one arena with stable ids and parent links, so the
//! same node is always the same object in JavaScript (`===` works)
//! and walking up to the ancestors is cheap — events will need that.
//! After scripts run, the tree serializes back to HTML for rendering.

mod host;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use estela_css::Selector;
use estela_html::dom::VOID_ELEMENTS;
use estela_html::{parse, Element, Node};
use estela_js::Value;

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Document,
    Element {
        tag: String,
        attributes: Vec<(String, String)>,
    },
    Text(String),
    Comment(String),
}

#[derive(Debug, Clone)]
struct DomNode {
    kind: Kind,
    parent: Option<usize>,
    children: Vec<usize>,
}

struct Dom {
    nodes: Vec<DomNode>,
    root: usize,
    // un solo objeto JS por nodo, para que === diga la verdad
    wrappers: HashMap<usize, Value>,
    // identidad del objeto JS -> nodo, para reconocer argumentos
    by_identity: HashMap<usize, usize>,
    window: Option<Value>,
    class_lists: HashMap<usize, Value>,
    // selectores ya parseados: querySelector se llama mucho con el mismo texto
    selectors: HashMap<String, Rc<Vec<Vec<Selector>>>>,
}

impl Dom {
    fn add(&mut self, kind: Kind, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            kind,
            parent,
            children: Vec::new(),
        });
        if let Some(parent) = parent {
            self.nodes[parent].children.push(id);
        }
        id
    }

    fn graft(&mut self, node: &Node, parent: Option<usize>) -> usize {
        let kind = match node {
            Node::Document(_) => Kind::Document,
            Node::Element(el) => Kind::Element {
                tag: el.tag.clone(),
                attributes: el.attributes.clone(),
            },
            Node::Text(text) => Kind::Text(text.clone()),
            Node::Comment(text) => Kind::Comment(text.clone()),
        };
        let id = self.add(kind, parent);
        for child in node.children() {
            self.graft(child, Some(id));
        }
        id
    }

    fn tag(&self, id: usize) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { tag, .. } => Some(tag),
            _ => None,
        }
    }

    fn attribute(&self, id: usize, name: &str) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { attributes, .. } => attributes
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    fn set_attribute(&mut self, id: usize, name: &str, value: &str) {
        if let Kind::Element { attributes, .. } = &mut self.nodes[id].kind {
            if let Some(slot) = attributes.iter_mut().find(|(n, _)| n == name) {
                slot.1 = value.to_string();
            } else {
                attributes.push((name.to_string(), value.to_string()));
            }
        }
    }

    fn remove_attribute(&mut self, id: usize, name: &str) {
        if let Kind::Element { attributes, .. } = &mut self.nodes[id].kind {
            attributes.retain(|(n, _)| n != name);
        }
    }

    fn classes(&self, id: usize) -> Vec<String> {
        self.attribute(id, "class")
            .map(|c| c.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default()
    }

    fn text_content(&self, id: usize) -> String {
        match &self.nodes[id].kind {
            Kind::Text(text) => text.clone(),
            Kind::Comment(_) => String::new(),
            _ => self.nodes[id]
                .children
                .iter()
                .map(|child| self.text_content(*child))
                .collect(),
        }
    }

    fn set_text_content(&mut self, id: usize, text: &str) {
        match &mut self.nodes[id].kind {
            Kind::Text(old) | Kind::Comment(old) => *old = text.to_string(),
            _ => {
                let old = std::mem::take(&mut self.nodes[id].children);
                for child in old {
                    self.nodes[child].parent = None;
                }
                if !text.is_empty() {
                    self.add(Kind::Text(text.to_string()), Some(id));
                }
            }
        }
    }

    fn detach(&mut self, id: usize) {
        if let Some(parent) = self.nodes[id].parent.take() {
            self.nodes[parent].children.retain(|child| *child != id);
        }
    }

    fn is_ancestor(&self, maybe_ancestor: usize, id: usize) -> bool {
        let mut current = Some(id);
        while let Some(node) = current {
            if node == maybe_ancestor {
                return true;
            }
            current = self.nodes[node].parent;
        }
        false
    }

    fn append_child(&mut self, parent: usize, child: usize) -> Result<(), String> {
        if matches!(self.nodes[parent].kind, Kind::Text(_) | Kind::Comment(_)) {
            return Err("HierarchyRequestError: text nodes cannot have children".into());
        }
        if self.is_ancestor(child, parent) {
            return Err("HierarchyRequestError: a node cannot contain itself".into());
        }
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
        Ok(())
    }

    /// Every node under `scope` (not counting scope itself), in document order.
    fn descendants(&self, scope: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack: Vec<usize> = self.nodes[scope].children.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.nodes[id].children.iter().rev().copied());
        }
        out
    }

    fn find_tag(&self, scope: usize, tag: &str) -> Option<usize> {
        self.descendants(scope)
            .into_iter()
            .find(|id| self.tag(*id) == Some(tag))
    }

    fn element_children(&self, id: usize) -> Vec<usize> {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .filter(|child| self.tag(*child).is_some())
            .collect()
    }

    fn matches_compound(&self, id: usize, selector: &Selector) -> bool {
        let Kind::Element { tag, attributes } = &self.nodes[id].kind else {
            return false;
        };
        // reusa el matching de estela-css con una vista sin hijos
        selector.matches(&Element {
            tag: tag.clone(),
            attributes: attributes.clone(),
            children: Vec::new(),
        })
    }

    fn matches_chain(&self, id: usize, chain: &[Selector]) -> bool {
        let Some((last, rest)) = chain.split_last() else {
            return false;
        };
        if !self.matches_compound(id, last) {
            return false;
        }
        // cada parte anterior tiene que calzar con algun ancestro, en orden
        let mut needed = rest.iter().rev();
        let mut current = needed.next();
        let mut ancestor = self.nodes[id].parent;
        while let (Some(selector), Some(node)) = (current, ancestor) {
            if self.matches_compound(node, selector) {
                current = needed.next();
            }
            ancestor = self.nodes[node].parent;
        }
        current.is_none()
    }

    fn parse_selector(&mut self, text: &str) -> Result<Rc<Vec<Vec<Selector>>>, String> {
        if let Some(cached) = self.selectors.get(text) {
            return Ok(cached.clone());
        }
        let mut groups = Vec::new();
        for group in text.split(',') {
            let mut chain = Vec::new();
            for part in group.split_whitespace() {
                match Selector::parse(part) {
                    Some(selector) => chain.push(selector),
                    None => {
                        return Err(format!(
                            "SyntaxError: '{text}' is not a valid selector"
                        ))
                    }
                }
            }
            if chain.is_empty() {
                return Err(format!("SyntaxError: '{text}' is not a valid selector"));
            }
            groups.push(chain);
        }
        let parsed = Rc::new(groups);
        self.selectors.insert(text.to_string(), parsed.clone());
        Ok(parsed)
    }

    fn query_all(&mut self, scope: usize, text: &str) -> Result<Vec<usize>, String> {
        let groups = self.parse_selector(text)?;
        Ok(self
            .descendants(scope)
            .into_iter()
            .filter(|id| groups.iter().any(|chain| self.matches_chain(*id, chain)))
            .collect())
    }

    fn serialize(&self, id: usize, out: &mut String) {
        match &self.nodes[id].kind {
            Kind::Document => {
                for child in &self.nodes[id].children {
                    self.serialize(*child, out);
                }
            }
            Kind::Text(text) => out.push_str(&escape_text(text)),
            Kind::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
            Kind::Element { tag, attributes } => {
                out.push('<');
                out.push_str(tag);
                for (name, value) in attributes {
                    out.push(' ');
                    out.push_str(name);
                    if !value.is_empty() {
                        out.push_str("=\"");
                        out.push_str(&escape_attr(value));
                        out.push('"');
                    }
                }
                out.push('>');
                if !VOID_ELEMENTS.contains(&tag.as_str()) {
                    for child in &self.nodes[id].children {
                        self.serialize(*child, out);
                    }
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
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

/// One loaded page: parse it, hand `document` to the scripts, then
/// serialize whatever they left behind.
pub struct Document {
    dom: Rc<RefCell<Dom>>,
}

impl Document {
    pub fn from_html(html: &str) -> Document {
        let parsed = parse(html);
        let mut dom = Dom {
            nodes: Vec::new(),
            root: 0,
            wrappers: HashMap::new(),
            by_identity: HashMap::new(),
            window: None,
            class_lists: HashMap::new(),
            selectors: HashMap::new(),
        };
        dom.root = dom.graft(&parsed, None);
        Document {
            dom: Rc::new(RefCell::new(dom)),
        }
    }

    /// The page as HTML again, with every script change applied.
    pub fn to_html(&self) -> String {
        let dom = self.dom.borrow();
        let mut out = String::new();
        dom.serialize(dom.root, &mut out);
        out
    }

    pub fn title(&self) -> String {
        let dom = self.dom.borrow();
        dom.find_tag(dom.root, "title")
            .map(|id| dom.text_content(id))
            .unwrap_or_default()
    }

    /// The `document` object scripts see.
    pub fn js_document(&self) -> Value {
        let root = self.dom.borrow().root;
        host::node_value(&self.dom, root)
    }

    /// A plain `window` holding `document`, enough for `window.document`.
    pub fn js_window(&self) -> Value {
        if let Some(window) = &self.dom.borrow().window {
            return window.clone();
        }
        let document = self.js_document();
        let window = Value::Object(Rc::new(RefCell::new(vec![(
            "document".to_string(),
            document,
        )])));
        self.dom.borrow_mut().window = Some(window.clone());
        window
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use estela_js::Interpreter;

    const PAGE: &str = "<html><head><title>Prueba</title></head><body>\
        <h1 id=\"titulo\" class=\"grande rojo\">Hola</h1>\
        <div class=\"card\"><p class=\"nota\">uno</p><p class=\"nota\">dos</p></div>\
        <ul id=\"lista\"></ul></body></html>";

    fn run(document: &Document, source: &str) -> Value {
        let mut interpreter = Interpreter::new();
        interpreter.define_global("document", document.js_document());
        interpreter.define_global("window", document.js_window());
        let program = estela_js::parse(source).unwrap();
        interpreter.run(&program).unwrap()
    }

    #[test]
    fn scripts_read_the_page() {
        let document = Document::from_html(PAGE);
        assert_eq!(run(&document, "document.title"), Value::Str("Prueba".into()));
        assert_eq!(
            run(&document, "document.getElementById('titulo').textContent"),
            Value::Str("Hola".into())
        );
        assert_eq!(
            run(&document, "document.getElementById('titulo').tagName"),
            Value::Str("H1".into())
        );
        assert_eq!(
            run(&document, "document.getElementById('nope')"),
            Value::Null
        );
        assert_eq!(
            run(&document, "document.body.children.length"),
            Value::Number(3.0)
        );
        assert_eq!(
            run(&document, "window.document === document"),
            Value::Bool(true)
        );
    }

    #[test]
    fn same_node_is_the_same_object() {
        let document = Document::from_html(PAGE);
        let same = run(
            &document,
            "document.getElementById('titulo') === document.querySelector('h1')",
        );
        assert_eq!(same, Value::Bool(true));
        // y una propiedad suelta sobrevive entre busquedas
        let kept = run(
            &document,
            "let h = document.getElementById('titulo'); h.veces = 3; \
             document.querySelector('.grande').veces",
        );
        assert_eq!(kept, Value::Number(3.0));
    }

    #[test]
    fn query_selector_descendants_groups_and_all() {
        let document = Document::from_html(PAGE);
        assert_eq!(
            run(&document, "document.querySelectorAll('.card .nota').length"),
            Value::Number(2.0)
        );
        assert_eq!(
            run(&document, "document.querySelector('h1, .nota').textContent"),
            Value::Str("Hola".into())
        );
        assert_eq!(
            run(&document, "document.querySelectorAll('p.nota')[1].textContent"),
            Value::Str("dos".into())
        );
        assert_eq!(
            run(
                &document,
                "document.querySelector('.card').querySelector('.nota').textContent"
            ),
            Value::Str("uno".into())
        );
        assert_eq!(
            run(&document, "document.getElementsByClassName('nota').length"),
            Value::Number(2.0)
        );
        assert_eq!(
            run(&document, "document.getElementsByTagName('p').length"),
            Value::Number(2.0)
        );
    }

    #[test]
    fn invalid_selector_is_an_error_not_a_crash() {
        let document = Document::from_html(PAGE);
        let mut interpreter = Interpreter::new();
        interpreter.define_global("document", document.js_document());
        let program = estela_js::parse("document.querySelector('p:hover')").unwrap();
        let err = interpreter.run(&program).unwrap_err();
        assert!(err.contains("SyntaxError"), "got {err}");
    }

    #[test]
    fn scripts_change_text_classes_and_attributes() {
        let document = Document::from_html(PAGE);
        run(
            &document,
            "let h = document.getElementById('titulo'); \
             h.textContent = 'Adios <b>'; h.classList.remove('rojo'); \
             h.classList.add('azul'); h.setAttribute('data-x', '1'); \
             document.title = 'Nuevo';",
        );
        let html = document.to_html();
        assert!(html.contains("Adios &lt;b&gt;"), "got {html}");
        assert!(html.contains("class=\"grande azul\""), "got {html}");
        assert!(html.contains("data-x=\"1\""), "got {html}");
        assert_eq!(document.title(), "Nuevo");
        assert_eq!(
            run(
                &document,
                "document.getElementById('titulo').classList.contains('azul')"
            ),
            Value::Bool(true)
        );
    }

    #[test]
    fn create_append_and_remove_elements() {
        let document = Document::from_html(PAGE);
        run(
            &document,
            "let lista = document.getElementById('lista'); \
             let item = document.createElement('li'); \
             item.textContent = 'primero'; lista.appendChild(item); \
             let otro = document.createElement('li'); \
             otro.textContent = 'segundo'; lista.appendChild(otro); \
             item.remove();",
        );
        let html = document.to_html();
        assert!(html.contains("<li>segundo</li>"), "got {html}");
        assert!(!html.contains("primero"), "got {html}");
        assert_eq!(
            run(&document, "document.getElementById('lista').children.length"),
            Value::Number(1.0)
        );
    }

    #[test]
    fn inner_html_reads_and_replaces() {
        let document = Document::from_html(PAGE);
        assert_eq!(
            run(&document, "document.querySelector('.card').innerHTML"),
            Value::Str("<p class=\"nota\">uno</p><p class=\"nota\">dos</p>".into())
        );
        run(
            &document,
            "document.querySelector('.card').innerHTML = '<p>solo <b>esto</b></p>';",
        );
        assert_eq!(
            run(&document, "document.querySelector('.card b').textContent"),
            Value::Str("esto".into())
        );
    }

    #[test]
    fn appending_an_ancestor_is_rejected() {
        let document = Document::from_html(PAGE);
        let mut interpreter = Interpreter::new();
        interpreter.define_global("document", document.js_document());
        let program = estela_js::parse(
            "document.querySelector('.card').appendChild(document.body)",
        )
        .unwrap();
        let err = interpreter.run(&program).unwrap_err();
        assert!(err.contains("HierarchyRequestError"), "got {err}");
    }

    #[test]
    fn parent_and_children_walk_the_tree() {
        let document = Document::from_html(PAGE);
        assert_eq!(
            run(
                &document,
                "document.querySelector('.nota').parentElement.className"
            ),
            Value::Str("card".into())
        );
        assert_eq!(
            run(&document, "document.body.firstElementChild.id"),
            Value::Str("titulo".into())
        );
        assert_eq!(
            run(&document, "document.documentElement.tagName"),
            Value::Str("HTML".into())
        );
    }
}
