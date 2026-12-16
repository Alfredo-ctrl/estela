//! The JavaScript face of the DOM: one host object per node, plus
//! `classList`. Everything a script can touch goes through here.

use std::cell::RefCell;
use std::rc::Rc;

use estela_js::{host_method, HostObject, HostValue, Value};

use crate::{Dom, Kind};

/// The one JS object for a node, created on first use and kept, so
/// finding the same node twice gives the same object.
pub fn node_value(dom: &Rc<RefCell<Dom>>, id: usize) -> Value {
    if let Some(value) = dom.borrow().wrappers.get(&id) {
        return value.clone();
    }
    let value = Value::Host(HostValue::new(NodeHost {
        dom: dom.clone(),
        id,
    }));
    let mut dom = dom.borrow_mut();
    if let Value::Host(host) = &value {
        dom.by_identity.insert(host.identity(), id);
    }
    dom.wrappers.insert(id, value.clone());
    value
}

fn array_of(dom: &Rc<RefCell<Dom>>, ids: &[usize]) -> Value {
    Value::Array(Rc::new(RefCell::new(
        ids.iter().map(|id| node_value(dom, *id)).collect(),
    )))
}

fn arg_text(args: &[Value], index: usize) -> String {
    args.get(index)
        .map(|value| value.to_js_string())
        .unwrap_or_default()
}

// El nodo que vino como argumento, si es de este documento.
fn arg_node(dom: &Rc<RefCell<Dom>>, value: Option<&Value>) -> Result<usize, String> {
    match value {
        Some(Value::Host(host)) => dom
            .borrow()
            .by_identity
            .get(&host.identity())
            .copied()
            .ok_or_else(|| "TypeError: node belongs to another document".to_string()),
        _ => Err("TypeError: expected a node".into()),
    }
}

const DOCUMENT_METHODS: &[&str] = &[
    "getElementById",
    "querySelector",
    "querySelectorAll",
    "getElementsByClassName",
    "getElementsByTagName",
    "createElement",
    "createTextNode",
];

const ELEMENT_METHODS: &[&str] = &[
    "querySelector",
    "querySelectorAll",
    "getElementsByClassName",
    "getElementsByTagName",
    "appendChild",
    "removeChild",
    "remove",
    "setAttribute",
    "getAttribute",
    "hasAttribute",
    "removeAttribute",
];

// propiedades que reflejan un atributo tal cual, ej. a.href
const REFLECTED: &[&str] = &[
    "href", "src", "value", "name", "type", "placeholder", "alt", "title",
];

struct NodeHost {
    dom: Rc<RefCell<Dom>>,
    id: usize,
}

impl NodeHost {
    fn kind_is_document(&self) -> bool {
        matches!(self.dom.borrow().nodes[self.id].kind, Kind::Document)
    }

    fn kind_is_element(&self) -> bool {
        matches!(self.dom.borrow().nodes[self.id].kind, Kind::Element { .. })
    }

    fn query(&self, args: &[Value], all: bool) -> Result<Value, String> {
        let text = arg_text(args, 0);
        let found = self.dom.borrow_mut().query_all(self.id, &text)?;
        if all {
            Ok(array_of(&self.dom, &found))
        } else {
            Ok(found
                .first()
                .map(|id| node_value(&self.dom, *id))
                .unwrap_or(Value::Null))
        }
    }

    fn by_class(&self, args: &[Value]) -> Value {
        let wanted: Vec<String> = arg_text(args, 0)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let dom = self.dom.borrow();
        let found: Vec<usize> = if wanted.is_empty() {
            Vec::new()
        } else {
            dom.descendants(self.id)
                .into_iter()
                .filter(|id| {
                    let classes = dom.classes(*id);
                    wanted.iter().all(|class| classes.contains(class))
                })
                .collect()
        };
        drop(dom);
        array_of(&self.dom, &found)
    }

    fn by_tag(&self, args: &[Value]) -> Value {
        let wanted = arg_text(args, 0).to_ascii_lowercase();
        let dom = self.dom.borrow();
        let found: Vec<usize> = dom
            .descendants(self.id)
            .into_iter()
            .filter(|id| match dom.tag(*id) {
                Some(tag) => wanted == "*" || tag == wanted,
                None => false,
            })
            .collect();
        drop(dom);
        array_of(&self.dom, &found)
    }
}

impl HostObject for NodeHost {
    fn get(&mut self, this: &Value, key: &str) -> Option<Value> {
        let is_document = self.kind_is_document();
        let is_element = self.kind_is_element();
        let methods = if is_document {
            DOCUMENT_METHODS
        } else if is_element {
            ELEMENT_METHODS
        } else {
            &["remove"][..]
        };
        if methods.contains(&key) {
            return Some(host_method(
                // los nombres salen de las listas de arriba, viven para siempre
                methods.iter().find(|name| **name == key).unwrap(),
                this,
            ));
        }

        let dom = self.dom.borrow();
        let node = &dom.nodes[self.id];
        let value = match key {
            "nodeType" => Value::Number(match node.kind {
                Kind::Element { .. } => 1.0,
                Kind::Text(_) => 3.0,
                Kind::Comment(_) => 8.0,
                Kind::Document => 9.0,
            }),
            "nodeName" | "tagName" if is_element => {
                Value::Str(dom.tag(self.id).unwrap_or_default().to_ascii_uppercase())
            }
            "nodeName" => Value::Str(
                match node.kind {
                    Kind::Text(_) => "#text",
                    Kind::Comment(_) => "#comment",
                    _ => "#document",
                }
                .into(),
            ),
            "id" if is_element => {
                Value::Str(dom.attribute(self.id, "id").unwrap_or_default().into())
            }
            "className" if is_element => {
                Value::Str(dom.attribute(self.id, "class").unwrap_or_default().into())
            }
            "textContent" => {
                if is_document {
                    Value::Null
                } else {
                    Value::Str(dom.text_content(self.id))
                }
            }
            "nodeValue" => match &node.kind {
                Kind::Text(text) | Kind::Comment(text) => Value::Str(text.clone()),
                _ => Value::Null,
            },
            "innerHTML" if is_element => {
                let mut out = String::new();
                for child in &node.children {
                    dom.serialize(*child, &mut out);
                }
                Value::Str(out)
            }
            "title" if is_document => Value::Str(
                dom.find_tag(dom.root, "title")
                    .map(|id| dom.text_content(id))
                    .unwrap_or_default(),
            ),
            "children" if is_element || is_document => {
                let ids = dom.element_children(self.id);
                drop(dom);
                return Some(array_of(&self.dom, &ids));
            }
            "firstElementChild" | "lastElementChild" if is_element || is_document => {
                let ids = dom.element_children(self.id);
                let found = if key == "firstElementChild" {
                    ids.first()
                } else {
                    ids.last()
                };
                let found = found.copied();
                drop(dom);
                return Some(
                    found
                        .map(|id| node_value(&self.dom, id))
                        .unwrap_or(Value::Null),
                );
            }
            "parentNode" => {
                let parent = node.parent;
                drop(dom);
                return Some(
                    parent
                        .map(|id| node_value(&self.dom, id))
                        .unwrap_or(Value::Null),
                );
            }
            "parentElement" => {
                let parent = node
                    .parent
                    .filter(|id| dom.tag(*id).is_some());
                drop(dom);
                return Some(
                    parent
                        .map(|id| node_value(&self.dom, id))
                        .unwrap_or(Value::Null),
                );
            }
            "documentElement" | "head" | "body" if is_document => {
                let tag = if key == "documentElement" {
                    "html"
                } else {
                    key
                };
                let found = dom.find_tag(dom.root, tag);
                drop(dom);
                return Some(
                    found
                        .map(|id| node_value(&self.dom, id))
                        .unwrap_or(Value::Null),
                );
            }
            "ownerDocument" => {
                let root = dom.root;
                drop(dom);
                return Some(node_value(&self.dom, root));
            }
            "defaultView" if is_document => {
                let window = dom.window.clone();
                drop(dom);
                return Some(window.unwrap_or(Value::Null));
            }
            "classList" if is_element => {
                drop(dom);
                return Some(class_list_value(&self.dom, self.id));
            }
            _ if is_element && REFLECTED.contains(&key) => {
                Value::Str(dom.attribute(self.id, key).unwrap_or_default().into())
            }
            _ => return None,
        };
        Some(value)
    }

    fn set(&mut self, key: &str, value: Value) -> Result<bool, String> {
        let text = value.to_js_string();
        let is_document = self.kind_is_document();
        let is_element = self.kind_is_element();
        match key {
            "title" if is_document => {
                let mut dom = self.dom.borrow_mut();
                match dom.find_tag(dom.root, "title") {
                    Some(id) => dom.set_text_content(id, &text),
                    None => {
                        if let Some(head) = dom.find_tag(dom.root, "head") {
                            let title = dom.add(
                                Kind::Element {
                                    tag: "title".into(),
                                    attributes: Vec::new(),
                                },
                                Some(head),
                            );
                            dom.set_text_content(title, &text);
                        }
                    }
                }
                Ok(true)
            }
            "id" if is_element => {
                self.dom.borrow_mut().set_attribute(self.id, "id", &text);
                Ok(true)
            }
            "className" if is_element => {
                self.dom
                    .borrow_mut()
                    .set_attribute(self.id, "class", &text);
                Ok(true)
            }
            "textContent" if !is_document => {
                self.dom.borrow_mut().set_text_content(self.id, &text);
                Ok(true)
            }
            "nodeValue" if !is_element && !is_document => {
                self.dom.borrow_mut().set_text_content(self.id, &text);
                Ok(true)
            }
            "innerHTML" if is_element => {
                // se parsea como pagina y se injertan los hijos del body;
                // los <script> que entren asi no corren, como en un navegador
                let parsed = crate::parse(&text);
                let fragment: Vec<crate::Node> = parsed
                    .body()
                    .map(|body| body.children().to_vec())
                    .unwrap_or_default();
                let mut dom = self.dom.borrow_mut();
                let old = std::mem::take(&mut dom.nodes[self.id].children);
                for child in old {
                    dom.nodes[child].parent = None;
                }
                for child in &fragment {
                    dom.graft(child, Some(self.id));
                }
                Ok(true)
            }
            _ if is_element && REFLECTED.contains(&key) => {
                self.dom.borrow_mut().set_attribute(self.id, key, &text);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let result = match name {
            "getElementById" => {
                let wanted = arg_text(args, 0);
                let dom = self.dom.borrow();
                let found = if wanted.is_empty() {
                    None
                } else {
                    dom.descendants(dom.root)
                        .into_iter()
                        .find(|id| dom.attribute(*id, "id") == Some(wanted.as_str()))
                };
                drop(dom);
                Ok(found
                    .map(|id| node_value(&self.dom, id))
                    .unwrap_or(Value::Null))
            }
            "querySelector" => self.query(args, false),
            "querySelectorAll" => self.query(args, true),
            "getElementsByClassName" => Ok(self.by_class(args)),
            "getElementsByTagName" => Ok(self.by_tag(args)),
            "createElement" => {
                let tag = arg_text(args, 0).to_ascii_lowercase();
                if tag.is_empty()
                    || !tag
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    Err(format!(
                        "InvalidCharacterError: '{tag}' is not a valid tag name"
                    ))
                } else {
                    let id = self.dom.borrow_mut().add(
                        Kind::Element {
                            tag,
                            attributes: Vec::new(),
                        },
                        None,
                    );
                    Ok(node_value(&self.dom, id))
                }
            }
            "createTextNode" => {
                let id = self
                    .dom
                    .borrow_mut()
                    .add(Kind::Text(arg_text(args, 0)), None);
                Ok(node_value(&self.dom, id))
            }
            "appendChild" => match arg_node(&self.dom, args.first()) {
                Ok(child) => {
                    let appended = self.dom.borrow_mut().append_child(self.id, child);
                    match appended {
                        Ok(()) => Ok(node_value(&self.dom, child)),
                        Err(err) => Err(err),
                    }
                }
                Err(err) => Err(err),
            },
            "removeChild" => match arg_node(&self.dom, args.first()) {
                Ok(child) => {
                    let mut dom = self.dom.borrow_mut();
                    if dom.nodes[child].parent == Some(self.id) {
                        dom.detach(child);
                        drop(dom);
                        Ok(node_value(&self.dom, child))
                    } else {
                        Err("NotFoundError: node is not a child of this element".into())
                    }
                }
                Err(err) => Err(err),
            },
            "remove" => {
                self.dom.borrow_mut().detach(self.id);
                Ok(Value::Undefined)
            }
            "setAttribute" => {
                let name = arg_text(args, 0).to_ascii_lowercase();
                self.dom
                    .borrow_mut()
                    .set_attribute(self.id, &name, &arg_text(args, 1));
                Ok(Value::Undefined)
            }
            "getAttribute" => {
                let name = arg_text(args, 0).to_ascii_lowercase();
                let dom = self.dom.borrow();
                Ok(match dom.attribute(self.id, &name) {
                    Some(value) => Value::Str(value.to_string()),
                    None => Value::Null,
                })
            }
            "hasAttribute" => {
                let name = arg_text(args, 0).to_ascii_lowercase();
                Ok(Value::Bool(
                    self.dom.borrow().attribute(self.id, &name).is_some(),
                ))
            }
            "removeAttribute" => {
                let name = arg_text(args, 0).to_ascii_lowercase();
                self.dom.borrow_mut().remove_attribute(self.id, &name);
                Ok(Value::Undefined)
            }
            _ => return None,
        };
        Some(result)
    }

    fn display(&self) -> String {
        let dom = self.dom.borrow();
        match &dom.nodes[self.id].kind {
            Kind::Document => "[object HTMLDocument]".into(),
            Kind::Text(_) => "[object Text]".into(),
            Kind::Comment(_) => "[object Comment]".into(),
            Kind::Element { tag, .. } => {
                let mut name = tag.clone();
                if let Some(first) = name.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                format!("[object HTML{name}Element]")
            }
        }
    }
}

fn class_list_value(dom: &Rc<RefCell<Dom>>, id: usize) -> Value {
    if let Some(value) = dom.borrow().class_lists.get(&id) {
        return value.clone();
    }
    let value = Value::Host(HostValue::new(ClassList {
        dom: dom.clone(),
        id,
    }));
    dom.borrow_mut().class_lists.insert(id, value.clone());
    value
}

struct ClassList {
    dom: Rc<RefCell<Dom>>,
    id: usize,
}

impl ClassList {
    fn write(&self, classes: &[String]) {
        self.dom
            .borrow_mut()
            .set_attribute(self.id, "class", &classes.join(" "));
    }

    fn checked(args: &[Value]) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        for arg in args {
            let name = arg.to_js_string();
            if name.is_empty() || name.chars().any(char::is_whitespace) {
                return Err(format!(
                    "InvalidCharacterError: '{name}' is not a valid class name"
                ));
            }
            names.push(name);
        }
        Ok(names)
    }
}

impl HostObject for ClassList {
    fn get(&mut self, this: &Value, key: &str) -> Option<Value> {
        match key {
            "length" => Some(Value::Number(
                self.dom.borrow().classes(self.id).len() as f64,
            )),
            "value" => Some(Value::Str(
                self.dom
                    .borrow()
                    .attribute(self.id, "class")
                    .unwrap_or_default()
                    .into(),
            )),
            "add" | "remove" | "contains" | "toggle" => {
                let name: &'static str = match key {
                    "add" => "add",
                    "remove" => "remove",
                    "contains" => "contains",
                    _ => "toggle",
                };
                Some(host_method(name, this))
            }
            _ => None,
        }
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let result = match name {
            "add" => match Self::checked(args) {
                Ok(names) => {
                    let mut classes = self.dom.borrow().classes(self.id);
                    for name in names {
                        if !classes.contains(&name) {
                            classes.push(name);
                        }
                    }
                    self.write(&classes);
                    Ok(Value::Undefined)
                }
                Err(err) => Err(err),
            },
            "remove" => match Self::checked(args) {
                Ok(names) => {
                    let classes: Vec<String> = self
                        .dom
                        .borrow()
                        .classes(self.id)
                        .into_iter()
                        .filter(|class| !names.contains(class))
                        .collect();
                    self.write(&classes);
                    Ok(Value::Undefined)
                }
                Err(err) => Err(err),
            },
            "contains" => Ok(Value::Bool(
                self.dom
                    .borrow()
                    .classes(self.id)
                    .contains(&arg_text(args, 0)),
            )),
            "toggle" => match Self::checked(&args[..args.len().min(1)]) {
                Ok(names) => {
                    let name = names.into_iter().next().unwrap_or_default();
                    let mut classes = self.dom.borrow().classes(self.id);
                    let present = classes.contains(&name);
                    let want = match args.get(1) {
                        Some(force) => force.truthy(),
                        None => !present,
                    };
                    if want && !present {
                        classes.push(name);
                    } else if !want && present {
                        classes.retain(|class| *class != name);
                    }
                    self.write(&classes);
                    Ok(Value::Bool(want))
                }
                Err(err) => Err(err),
            },
            _ => return None,
        };
        Some(result)
    }

    fn display(&self) -> String {
        self.dom
            .borrow()
            .attribute(self.id, "class")
            .unwrap_or_default()
            .to_string()
    }
}
