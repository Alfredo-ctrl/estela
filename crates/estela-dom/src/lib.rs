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
use estela_js::{Interpreter, Value};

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

/// Un listener registrado con addEventListener (o via onclick).
#[derive(Clone)]
struct Listener {
    kind: String,
    callback: Value,
    capture: bool,
    once: bool,
    // true si vino de la propiedad onclick: solo puede haber uno
    property: bool,
}

/// El estado de un evento mientras viaja por el arbol. El objeto que
/// ven los scripts (host.rs) lee y toca este mismo estado.
struct EventState {
    kind: String,
    target: usize,
    current: Option<usize>,
    bubbles: bool,
    cancelable: bool,
    default_prevented: bool,
    stop: bool,
    stop_immediate: bool,
    // 1 captura, 2 en el target, 3 burbuja, como en el DOM
    phase: u8,
    // donde cayo el mouse, para eventos de mouse; 0 en los demas
    client_x: f64,
    client_y: f64,
}

struct Dom {
    nodes: Vec<DomNode>,
    root: usize,
    listeners: HashMap<usize, Vec<Listener>>,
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

    fn add_listener(&mut self, id: usize, listener: Listener) {
        let list = self.listeners.entry(id).or_default();
        // registrar el mismo callback dos veces no lo duplica
        let duplicate = list.iter().any(|old| {
            !old.property
                && !listener.property
                && old.kind == listener.kind
                && old.capture == listener.capture
                && old.callback.same_reference(&listener.callback)
        });
        if !duplicate {
            list.push(listener);
        }
    }

    fn remove_listener(&mut self, id: usize, kind: &str, callback: &Value, capture: bool) {
        if let Some(list) = self.listeners.get_mut(&id) {
            list.retain(|old| {
                old.property
                    || old.kind != kind
                    || old.capture != capture
                    || !old.callback.same_reference(callback)
            });
        }
    }

    fn property_handler(&self, id: usize, kind: &str) -> Option<Value> {
        self.listeners.get(&id).and_then(|list| {
            list.iter()
                .find(|old| old.property && old.kind == kind)
                .map(|old| old.callback.clone())
        })
    }

    fn set_property_handler(&mut self, id: usize, kind: &str, callback: Option<Value>) {
        let list = self.listeners.entry(id).or_default();
        list.retain(|old| !(old.property && old.kind == kind));
        if let Some(callback) = callback {
            list.push(Listener {
                kind: kind.to_string(),
                callback,
                capture: false,
                once: false,
                property: true,
            });
        }
    }
}

impl Dom {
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

/// Dispara un evento en un nodo: baja en captura desde la raiz,
/// llega al target y sube en burbuja si el evento burbujea. Un
/// listener que truena no detiene a los demas, como en un navegador:
/// los errores vuelven en la lista. Devuelve (no fue cancelado,
/// errores).
fn dispatch(
    dom: &Rc<RefCell<Dom>>,
    target: usize,
    kind: &str,
    bubbles: bool,
    cancelable: bool,
) -> (bool, Vec<String>) {
    dispatch_at(dom, target, kind, bubbles, cancelable, 0.0, 0.0)
}

fn dispatch_at(
    dom: &Rc<RefCell<Dom>>,
    target: usize,
    kind: &str,
    bubbles: bool,
    cancelable: bool,
    client_x: f64,
    client_y: f64,
) -> (bool, Vec<String>) {
    let state = Rc::new(RefCell::new(EventState {
        kind: kind.to_string(),
        target,
        current: None,
        bubbles,
        cancelable,
        default_prevented: false,
        stop: false,
        stop_immediate: false,
        phase: 0,
        client_x,
        client_y,
    }));
    let event = host::event_value(dom, &state);

    // el camino: del target hasta la raiz
    let mut path = vec![target];
    let mut current = dom.borrow().nodes[target].parent;
    while let Some(id) = current {
        path.push(id);
        current = dom.borrow().nodes[id].parent;
    }
    let ancestors: Vec<usize> = path[1..].to_vec();

    let mut errors = Vec::new();
    // captura: de la raiz hacia abajo, sin el target
    for id in ancestors.iter().rev() {
        if state.borrow().stop {
            break;
        }
        fire(dom, &state, &event, *id, 1, &mut errors);
    }
    if !state.borrow().stop {
        fire(dom, &state, &event, target, 2, &mut errors);
    }
    if bubbles && !state.borrow().stop {
        for id in &ancestors {
            if state.borrow().stop {
                break;
            }
            fire(dom, &state, &event, *id, 3, &mut errors);
        }
    }
    let mut state = state.borrow_mut();
    state.current = None;
    state.phase = 0;
    (!state.default_prevented, errors)
}

// Corre los listeners de un nodo en una fase. La lista se copia al
// llegar: registrar o quitar listeners durante el despacho no
// cambia los que ya tocaban en este nodo.
fn fire(
    dom: &Rc<RefCell<Dom>>,
    state: &Rc<RefCell<EventState>>,
    event: &Value,
    id: usize,
    phase: u8,
    errors: &mut Vec<String>,
) {
    let kind = state.borrow().kind.clone();
    let listeners: Vec<Listener> = dom
        .borrow()
        .listeners
        .get(&id)
        .map(|list| {
            list.iter()
                .filter(|listener| {
                    listener.kind == kind
                        && match phase {
                            1 => listener.capture,
                            // en el target corren todos, en orden de registro
                            2 => true,
                            _ => !listener.capture,
                        }
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if listeners.is_empty() {
        return;
    }
    {
        let mut state = state.borrow_mut();
        state.current = Some(id);
        state.phase = phase;
    }
    let this = host::node_value(dom, id);
    for listener in listeners {
        if state.borrow().stop_immediate {
            break;
        }
        if listener.once {
            dom.borrow_mut()
                .remove_listener(id, &kind, &listener.callback, listener.capture);
        }
        // interprete fresco por listener: el closure ya trae su
        // entorno, y el tope de pasos aplica por listener
        let mut interpreter = Interpreter::new();
        if let Err(err) =
            interpreter.call_value(listener.callback, vec![event.clone()], this.clone())
        {
            errors.push(err);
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
            listeners: HashMap::new(),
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

    /// Fire an event at the document itself, like `DOMContentLoaded`
    /// once the page's scripts have run. Listener errors come back
    /// for the shell to report, browser-console style.
    pub fn dispatch_event(&self, kind: &str, bubbles: bool) -> Vec<String> {
        let root = self.dom.borrow().root;
        dispatch(&self.dom, root, kind, bubbles, false).1
    }

    /// Fire a mouse event (`mousedown`, `mouseup`, `click`) at the
    /// element that sits at `element_index` in document order — the
    /// index layout hit testing hands back. It bubbles and can be
    /// canceled, like a real click. An index that matches nothing
    /// fires nothing. Listener errors come back for the shell.
    pub fn dispatch_mouse(
        &self,
        kind: &str,
        element_index: usize,
        client_x: f64,
        client_y: f64,
    ) -> Vec<String> {
        let target = {
            let dom = self.dom.borrow();
            dom.descendants(dom.root)
                .into_iter()
                .filter(|id| dom.tag(*id).is_some())
                .nth(element_index)
        };
        match target {
            Some(id) => dispatch_at(&self.dom, id, kind, true, true, client_x, client_y).1,
            None => Vec::new(),
        }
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
    fn click_bubbles_from_target_to_document() {
        let document = Document::from_html(PAGE);
        let order = run(
            &document,
            "let orden = []; \
             document.addEventListener('click', function(e) { orden.push('doc:' + e.eventPhase); }); \
             document.querySelector('.card').addEventListener('click', function(e) { \
               orden.push('card:' + e.currentTarget.className + ':' + e.target.textContent); }); \
             document.querySelector('.nota').addEventListener('click', function(e) { \
               orden.push('nota:' + e.eventPhase + ':' + (this === e.target)); }); \
             document.querySelector('.nota').click(); \
             orden.join('|');",
        );
        assert_eq!(
            order,
            Value::Str("nota:2:true|card:card:uno|doc:3".into())
        );
    }

    #[test]
    fn capture_runs_down_before_the_target() {
        let document = Document::from_html(PAGE);
        let order = run(
            &document,
            "let orden = []; \
             document.body.addEventListener('click', function() { orden.push('body-captura'); }, true); \
             document.body.addEventListener('click', function() { orden.push('body-burbuja'); }); \
             document.querySelector('.nota').addEventListener('click', function() { orden.push('nota'); }); \
             document.querySelector('.nota').click(); \
             orden.join('|');",
        );
        assert_eq!(
            order,
            Value::Str("body-captura|nota|body-burbuja".into())
        );
    }

    #[test]
    fn stop_propagation_and_prevent_default() {
        let document = Document::from_html(PAGE);
        let result = run(
            &document,
            "let visto = 0; \
             document.addEventListener('ping', function() { visto = visto + 1; }); \
             let nota = document.querySelector('.nota'); \
             nota.addEventListener('ping', function(e) { e.stopPropagation(); e.preventDefault(); }); \
             let libre = nota.dispatchEvent({type: 'ping', bubbles: true, cancelable: true}); \
             visto + ':' + libre;",
        );
        assert_eq!(result, Value::Str("0:false".into()));
    }

    #[test]
    fn once_remove_and_duplicates() {
        let document = Document::from_html(PAGE);
        let result = run(
            &document,
            "let veces = 0; let nota = document.querySelector('.nota'); \
             function suma() { veces = veces + 1; } \
             nota.addEventListener('click', suma); \
             nota.addEventListener('click', suma); \
             nota.click(); \
             nota.removeEventListener('click', suma); \
             nota.click(); \
             nota.addEventListener('click', suma, {once: true}); \
             nota.click(); nota.click(); \
             veces;",
        );
        // duplicado no cuenta, remove quita, once corre una sola vez
        assert_eq!(result, Value::Number(2.0));
    }

    #[test]
    fn onclick_property_replaces_itself() {
        let document = Document::from_html(PAGE);
        let result = run(
            &document,
            "let nota = document.querySelector('.nota'); let quien = ''; \
             nota.onclick = function() { quien = 'primero'; }; \
             nota.onclick = function() { quien = 'segundo'; }; \
             nota.click(); \
             let guardado = nota.onclick; \
             nota.onclick = null; nota.click(); \
             quien + ':' + (guardado === null) + ':' + (nota.onclick === null);",
        );
        assert_eq!(result, Value::Str("segundo:false:true".into()));
    }

    #[test]
    fn a_throwing_listener_does_not_stop_the_rest() {
        let document = Document::from_html(PAGE);
        run(
            &document,
            "document.addEventListener('DOMContentLoaded', function() { no_existe(); }); \
             document.addEventListener('DOMContentLoaded', function() { \
               document.getElementById('titulo').textContent = 'listo'; });",
        );
        let errors = document.dispatch_event("DOMContentLoaded", true);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("no_existe"), "got {}", errors[0]);
        assert!(document.to_html().contains(">listo</h1>"));
    }

    #[test]
    fn mouse_events_land_on_the_element_by_document_order() {
        // PAGE en orden: html 0, head 1, title 2, body 3, h1 4,
        // div.card 5, p.nota 6, p.nota 7, ul 8
        let document = Document::from_html(PAGE);
        run(
            &document,
            "document.querySelector('.nota').addEventListener('click', function(e) { \
               document.getElementById('titulo').textContent = \
                 'click ' + e.clientX + ',' + e.clientY + ' en ' + e.target.textContent; }); \
             document.querySelector('.card').addEventListener('click', function() { \
               document.title = 'burbujeo'; });",
        );
        let errors = document.dispatch_mouse("click", 6, 12.0, 34.0);
        assert!(errors.is_empty(), "got {errors:?}");
        assert!(document.to_html().contains(">click 12,34 en uno</h1>"));
        assert_eq!(document.title(), "burbujeo");
    }

    #[test]
    fn mousedown_is_its_own_event_and_a_miss_fires_nothing() {
        let document = Document::from_html(PAGE);
        run(
            &document,
            "let veces = 0; \
             document.body.addEventListener('mousedown', function() { \
               veces = veces + 1; document.title = '' + veces; }); \
             document.body.addEventListener('click', function() { \
               veces = veces + 10; document.title = '' + veces; });",
        );
        assert!(document.dispatch_mouse("mousedown", 4, 1.0, 1.0).is_empty());
        assert!(document.dispatch_mouse("click", 999, 1.0, 1.0).is_empty());
        assert_eq!(document.title(), "1");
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
