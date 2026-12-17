use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{BinaryOp, DeclKind, Expr, Literal, Stmt, UnaryOp};

#[derive(Clone)]
pub enum Value {
    Number(f64),
    Str(String),
    Bool(bool),
    Null,
    Undefined,
    Function {
        params: Vec<String>,
        body: Rc<Vec<Stmt>>,
        env: Env,
    },
    // por referencia, como en JS: dos variables pueden ver el mismo objeto
    Object(Rc<RefCell<Vec<(String, Value)>>>),
    Array(Rc<RefCell<Vec<Value>>>),
    // metodo del motor ya amarrado a su objeto, ej. a.push
    Builtin {
        name: &'static str,
        this: Box<Value>,
    },
    // objeto del anfitrion (el DOM, por ejemplo): vive fuera del
    // interprete pero se comporta como un objeto de JS
    Host(HostValue),
}

/// Lo que un objeto del anfitrion tiene que saber hacer para vivir
/// dentro del interprete. `get` devuelve None si la propiedad no
/// existe; los metodos se anuncian devolviendo un Builtin amarrado
/// al propio objeto y se ejecutan en `call`.
// Los metodos toman &self a proposito: un listener de eventos corre
// dentro de la llamada que disparo el evento y puede volver a tocar
// el mismo objeto, asi que el anfitrion usa interior mutability.
pub trait HostObject {
    fn get(&self, this: &Value, key: &str) -> Option<Value>;
    /// True si el anfitrion se quedo con el valor; false deja que el
    /// interprete lo guarde como propiedad suelta (expando).
    fn set(&self, _key: &str, _value: Value) -> Result<bool, String> {
        Ok(false)
    }
    fn call(&self, _name: &str, _args: &[Value]) -> Option<Result<Value, String>> {
        None
    }
    fn display(&self) -> String {
        "[object Object]".into()
    }
}

/// Un objeto del anfitrion mas sus propiedades sueltas. La identidad
/// es el objeto de adentro: dos valores con el mismo objeto son el
/// mismo objeto en JS (`===`).
#[derive(Clone)]
pub struct HostValue {
    object: Rc<RefCell<dyn HostObject>>,
    props: Rc<RefCell<Vec<(String, Value)>>>,
}

impl HostValue {
    pub fn new(object: impl HostObject + 'static) -> HostValue {
        HostValue {
            object: Rc::new(RefCell::new(object)),
            props: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// Direccion del objeto de adentro, para que el anfitrion reconozca
    /// sus propios objetos cuando vuelven como argumento.
    pub fn identity(&self) -> usize {
        Rc::as_ptr(&self.object) as *const () as usize
    }
}

/// Un metodo del anfitrion amarrado a su objeto, listo para llamarse.
pub fn host_method(name: &'static str, this: &Value) -> Value {
    builtin(name, this)
}

// tope para que a[999999999] = 1 no intente reservar memoria de golpe
const MAX_ARRAY: usize = 1_000_000;

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Null | Value::Undefined => false,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Function { .. }
            | Value::Object(_)
            | Value::Array(_)
            | Value::Host(_)
            | Value::Builtin { .. } => true,
        }
    }

    /// True si los dos valores son el mismo objeto/funcion, no solo
    /// iguales: asi removeEventListener reconoce el callback exacto.
    pub fn same_reference(&self, other: &Value) -> bool {
        match (self, other) {
            (
                Value::Function {
                    body: a, env: env_a, ..
                },
                Value::Function {
                    body: b, env: env_b, ..
                },
            ) => Rc::ptr_eq(a, b) && Rc::ptr_eq(&env_a.0, &env_b.0),
            (
                Value::Builtin {
                    name: a,
                    this: this_a,
                },
                Value::Builtin {
                    name: b,
                    this: this_b,
                },
            ) => a == b && this_a.same_reference(this_b),
            _ => self == other,
        }
    }

    pub fn is_callable(&self) -> bool {
        matches!(self, Value::Function { .. } | Value::Builtin { .. })
    }

    pub fn to_number(&self) -> f64 {
        match self {
            Value::Number(n) => *n,
            Value::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Value::Null => 0.0,
            Value::Undefined => f64::NAN,
            Value::Str(s) => {
                if s.trim().is_empty() {
                    0.0
                } else {
                    s.trim().parse().unwrap_or(f64::NAN)
                }
            }
            Value::Array(_) => self.to_js_string().trim().parse().unwrap_or(f64::NAN),
            Value::Function { .. }
            | Value::Object(_)
            | Value::Host(_)
            | Value::Builtin { .. } => f64::NAN,
        }
    }

    pub fn to_js_string(&self) -> String {
        self.to_js_string_depth(0)
    }

    fn to_js_string_depth(&self, depth: usize) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".into(),
            Value::Undefined => "undefined".into(),
            Value::Function { .. } | Value::Builtin { .. } => "function".into(),
            Value::Object(_) => "[object Object]".into(),
            Value::Host(host) => host.object.borrow().display(),
            Value::Array(items) => {
                if depth > 8 {
                    return String::new();
                }
                items
                    .borrow()
                    .iter()
                    .map(|item| match item {
                        Value::Null | Value::Undefined => String::new(),
                        other => other.to_js_string_depth(depth + 1),
                    })
                    .collect::<Vec<_>>()
                    .join(",")
            }
            Value::Number(n) => {
                if n.is_nan() {
                    "NaN".into()
                } else if n.is_infinite() {
                    if *n > 0.0 {
                        "Infinity".into()
                    } else {
                        "-Infinity".into()
                    }
                } else if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Value::Number(_) => "number",
            Value::Str(_) => "string",
            Value::Bool(_) => "boolean",
            Value::Null | Value::Object(_) | Value::Array(_) | Value::Host(_) => "object",
            Value::Undefined => "undefined",
            Value::Function { .. } | Value::Builtin { .. } => "function",
        }
    }
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_js_string())
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Null, Value::Null) | (Value::Undefined, Value::Undefined) => true,
            // objetos y arreglos comparan por referencia, no por contenido
            (Value::Object(a), Value::Object(b)) => Rc::ptr_eq(a, b),
            (Value::Array(a), Value::Array(b)) => Rc::ptr_eq(a, b),
            (Value::Host(a), Value::Host(b)) => Rc::ptr_eq(&a.object, &b.object),
            _ => false,
        }
    }
}

struct Scope {
    vars: HashMap<String, (Value, bool)>, // valor, es const
    parent: Option<Env>,
}

#[derive(Clone)]
pub struct Env(Rc<RefCell<Scope>>);

impl Env {
    fn new(parent: Option<Env>) -> Env {
        Env(Rc::new(RefCell::new(Scope {
            vars: HashMap::new(),
            parent,
        })))
    }

    fn define(&self, name: &str, value: Value, constant: bool) {
        self.0
            .borrow_mut()
            .vars
            .insert(name.to_string(), (value, constant));
    }

    fn get(&self, name: &str) -> Option<Value> {
        let scope = self.0.borrow();
        if let Some((value, _)) = scope.vars.get(name) {
            return Some(value.clone());
        }
        let parent = scope.parent.clone();
        drop(scope);
        parent.and_then(|p| p.get(name))
    }

    fn assign(&self, name: &str, value: Value) -> Result<(), String> {
        let mut scope = self.0.borrow_mut();
        if let Some(slot) = scope.vars.get_mut(name) {
            if slot.1 {
                return Err(format!("TypeError: assignment to constant variable '{name}'"));
            }
            slot.0 = value;
            return Ok(());
        }
        let parent = scope.parent.clone();
        drop(scope);
        match parent {
            Some(p) => p.assign(name, value),
            // sin declarar crea global, como el JS de antes (sloppy mode)
            None => {
                self.define(name, value, false);
                Ok(())
            }
        }
    }
}

enum Flow {
    Normal,
    Return(Value),
}

pub struct Interpreter {
    global: Env,
    steps: usize,
    // valor de la ultima expresion, como la consola del navegador
    last: Value,
    // tope para que un while(true) de una pagina no cuelgue todo
    max_steps: usize,
    this_value: Value,
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    pub fn new() -> Interpreter {
        Interpreter {
            global: Env::new(None),
            steps: 0,
            last: Value::Undefined,
            max_steps: 1_000_000,
            this_value: Value::Undefined,
        }
    }

    /// Deja un valor listo como global antes de correr scripts,
    /// asi entra `document` a la pagina.
    pub fn define_global(&mut self, name: &str, value: Value) {
        self.global.define(name, value, false);
    }

    /// Llama un valor de JS desde el anfitrion, ej. un listener de
    /// eventos que la pagina registro y el motor dispara despues.
    pub fn call_value(
        &mut self,
        callee: Value,
        args: Vec<Value>,
        this_value: Value,
    ) -> Result<Value, String> {
        self.call(callee, args, this_value)
    }

    pub fn run(&mut self, program: &[Stmt]) -> Result<Value, String> {
        let env = self.global.clone();
        self.last = Value::Undefined;
        for stmt in program {
            if let Flow::Return(value) = self.exec(stmt, &env)? {
                return Ok(value);
            }
        }
        Ok(self.last.clone())
    }

    fn tick(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err("RangeError: script ran too long, stopped".into());
        }
        Ok(())
    }

    fn exec_block(&mut self, stmts: &[Stmt], env: &Env) -> Result<Flow, String> {
        for stmt in stmts {
            if let flow @ Flow::Return(_) = self.exec(stmt, env)? {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }

    fn exec(&mut self, stmt: &Stmt, env: &Env) -> Result<Flow, String> {
        self.tick()?;
        match stmt {
            Stmt::Expr(expr) => {
                self.last = self.eval(expr, env)?;
                Ok(Flow::Normal)
            }
            Stmt::VarDecl { kind, name, init } => {
                let value = match init {
                    Some(expr) => self.eval(expr, env)?,
                    None => Value::Undefined,
                };
                env.define(name, value, *kind == DeclKind::Const);
                Ok(Flow::Normal)
            }
            Stmt::FunctionDecl { name, params, body } => {
                let func = Value::Function {
                    params: params.clone(),
                    body: Rc::new(body.clone()),
                    env: env.clone(),
                };
                env.define(name, func, false);
                Ok(Flow::Normal)
            }
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                if self.eval(cond, env)?.truthy() {
                    self.exec(then, env)
                } else if let Some(otherwise) = otherwise {
                    self.exec(otherwise, env)
                } else {
                    Ok(Flow::Normal)
                }
            }
            Stmt::While { cond, body } => {
                while self.eval(cond, env)?.truthy() {
                    self.tick()?;
                    if let flow @ Flow::Return(_) = self.exec(body, env)? {
                        return Ok(flow);
                    }
                }
                Ok(Flow::Normal)
            }
            Stmt::Return(expr) => {
                let value = match expr {
                    Some(expr) => self.eval(expr, env)?,
                    None => Value::Undefined,
                };
                Ok(Flow::Return(value))
            }
            Stmt::Block(stmts) => {
                let child = Env::new(Some(env.clone()));
                self.exec_block(stmts, &child)
            }
        }
    }

    fn eval(&mut self, expr: &Expr, env: &Env) -> Result<Value, String> {
        self.tick()?;
        match expr {
            Expr::Literal(lit) => Ok(match lit {
                Literal::Number(n) => Value::Number(*n),
                Literal::Str(s) => Value::Str(s.clone()),
                Literal::Bool(b) => Value::Bool(*b),
                Literal::Null => Value::Null,
                Literal::Undefined => Value::Undefined,
            }),
            Expr::Ident(name) => env
                .get(name)
                .ok_or_else(|| format!("ReferenceError: {name} is not defined")),
            Expr::Unary { op, expr } => {
                let value = self.eval(expr, env)?;
                Ok(match op {
                    UnaryOp::Neg => Value::Number(-value.to_number()),
                    UnaryOp::Not => Value::Bool(!value.truthy()),
                })
            }
            Expr::Assign { name, value } => {
                let value = self.eval(value, env)?;
                env.assign(name, value.clone())?;
                Ok(value)
            }
            Expr::Member { object, name } => {
                let object = self.eval(object, env)?;
                get_member(&object, name)
            }
            Expr::Index { object, index } => {
                let object = self.eval(object, env)?;
                let key = self.eval(index, env)?.to_js_string();
                get_member(&object, &key)
            }
            Expr::Array(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(match item {
                        Some(expr) => self.eval(expr, env)?,
                        None => Value::Undefined,
                    });
                }
                Ok(Value::Array(Rc::new(RefCell::new(values))))
            }
            Expr::Object(props) => {
                let mut values: Vec<(String, Value)> = Vec::new();
                for (key, expr) in props {
                    let value = self.eval(expr, env)?;
                    set_prop(&mut values, key, value);
                }
                Ok(Value::Object(Rc::new(RefCell::new(values))))
            }
            Expr::Function { params, body } => Ok(Value::Function {
                params: params.clone(),
                body: Rc::new(body.clone()),
                env: env.clone(),
            }),
            Expr::This => Ok(self.this_value.clone()),
            Expr::MemberAssign {
                object,
                key,
                compound,
                value,
            } => {
                let object = self.eval(object, env)?;
                let key = self.eval(key, env)?.to_js_string();
                let value = self.eval(value, env)?;
                let value = match compound {
                    Some(op) => apply_binary(*op, get_member(&object, &key)?, value),
                    None => value,
                };
                set_member(&object, &key, value.clone())?;
                Ok(value)
            }
            Expr::Call { callee, args } => {
                // o.metodo() amarra this a o; una llamada suelta no
                let (callee, this_value) = match &**callee {
                    Expr::Member { object, name } => {
                        let object = self.eval(object, env)?;
                        (get_member(&object, name)?, object)
                    }
                    Expr::Index { object, index } => {
                        let object = self.eval(object, env)?;
                        let key = self.eval(index, env)?.to_js_string();
                        (get_member(&object, &key)?, object)
                    }
                    _ => (self.eval(callee, env)?, Value::Undefined),
                };
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, env)?);
                }
                self.call(callee, values, this_value)
            }
            Expr::Binary { op, left, right } => self.binary(*op, left, right, env),
        }
    }

    fn call(
        &mut self,
        callee: Value,
        args: Vec<Value>,
        this_value: Value,
    ) -> Result<Value, String> {
        if let Value::Builtin { name, this } = &callee {
            return call_builtin(name, this, &args);
        }
        let Value::Function { params, body, env } = callee else {
            return Err(format!(
                "TypeError: {} is not a function",
                callee.to_js_string()
            ));
        };
        let scope = Env::new(Some(env));
        for (i, param) in params.iter().enumerate() {
            let value = args.get(i).cloned().unwrap_or(Value::Undefined);
            scope.define(param, value, false);
        }
        let previous = std::mem::replace(&mut self.this_value, this_value);
        let result = self.exec_block(&body, &scope);
        self.this_value = previous;
        match result? {
            Flow::Return(value) => Ok(value),
            Flow::Normal => Ok(Value::Undefined),
        }
    }

    fn binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        env: &Env,
    ) -> Result<Value, String> {
        // && y || cortan y devuelven el valor, no un bool
        match op {
            BinaryOp::And => {
                let left = self.eval(left, env)?;
                if !left.truthy() {
                    return Ok(left);
                }
                return self.eval(right, env);
            }
            BinaryOp::Or => {
                let left = self.eval(left, env)?;
                if left.truthy() {
                    return Ok(left);
                }
                return self.eval(right, env);
            }
            _ => {}
        }
        let left = self.eval(left, env)?;
        let right = self.eval(right, env)?;
        Ok(apply_binary(op, left, right))
    }
}

fn apply_binary(op: BinaryOp, left: Value, right: Value) -> Value {
    match op {
        BinaryOp::Add => {
            // un objeto/arreglo primero se vuelve texto, como en JS
            let left = to_primitive(&left);
            let right = to_primitive(&right);
            if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) {
                Value::Str(format!("{}{}", left.to_js_string(), right.to_js_string()))
            } else {
                Value::Number(left.to_number() + right.to_number())
            }
        }
        BinaryOp::Sub => Value::Number(left.to_number() - right.to_number()),
        BinaryOp::Mul => Value::Number(left.to_number() * right.to_number()),
        BinaryOp::Div => Value::Number(left.to_number() / right.to_number()),
        BinaryOp::Mod => Value::Number(left.to_number() % right.to_number()),
        BinaryOp::StrictEq => Value::Bool(left == right),
        BinaryOp::StrictNotEq => Value::Bool(left != right),
        BinaryOp::Eq => Value::Bool(loose_eq(&left, &right)),
        BinaryOp::NotEq => Value::Bool(!loose_eq(&left, &right)),
        BinaryOp::Lt => Value::Bool(compare(&left, &right) == Some(std::cmp::Ordering::Less)),
        BinaryOp::LtEq => Value::Bool(matches!(
            compare(&left, &right),
            Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
        )),
        BinaryOp::Gt => Value::Bool(compare(&left, &right) == Some(std::cmp::Ordering::Greater)),
        BinaryOp::GtEq => Value::Bool(matches!(
            compare(&left, &right),
            Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
        )),
        BinaryOp::And | BinaryOp::Or => unreachable!(),
    }
}

fn to_primitive(value: &Value) -> Value {
    match value {
        Value::Object(_) | Value::Array(_) | Value::Host(_) => {
            Value::Str(value.to_js_string())
        }
        other => other.clone(),
    }
}

fn set_prop(props: &mut Vec<(String, Value)>, key: &str, value: Value) {
    if let Some(slot) = props.iter_mut().find(|(name, _)| name == key) {
        slot.1 = value;
    } else {
        props.push((key.to_string(), value));
    }
}

fn array_index(key: &str) -> Option<usize> {
    let index: usize = key.parse().ok()?;
    // "01" y " 1" no son indices en JS, son propiedades con ese nombre
    if index.to_string() == key {
        Some(index)
    } else {
        None
    }
}

fn builtin(name: &'static str, this: &Value) -> Value {
    Value::Builtin {
        name,
        this: Box::new(this.clone()),
    }
}

fn get_member(object: &Value, key: &str) -> Result<Value, String> {
    match object {
        Value::Null | Value::Undefined => Err(format!(
            "TypeError: cannot read '{key}' of {}",
            object.to_js_string()
        )),
        Value::Object(props) => {
            if let Some((_, value)) = props.borrow().iter().find(|(name, _)| name == key) {
                return Ok(value.clone());
            }
            Ok(match key {
                "hasOwnProperty" => builtin("hasOwnProperty", object),
                _ => Value::Undefined,
            })
        }
        Value::Array(items) => {
            if key == "length" {
                return Ok(Value::Number(items.borrow().len() as f64));
            }
            if let Some(index) = array_index(key) {
                return Ok(items
                    .borrow()
                    .get(index)
                    .cloned()
                    .unwrap_or(Value::Undefined));
            }
            Ok(match key {
                "push" => builtin("push", object),
                "pop" => builtin("pop", object),
                "join" => builtin("join", object),
                "indexOf" => builtin("indexOf", object),
                "includes" => builtin("includes", object),
                _ => Value::Undefined,
            })
        }
        Value::Str(text) => {
            if key == "length" {
                return Ok(Value::Number(text.chars().count() as f64));
            }
            if let Some(index) = array_index(key) {
                return Ok(text
                    .chars()
                    .nth(index)
                    .map(|c| Value::Str(c.to_string()))
                    .unwrap_or(Value::Undefined));
            }
            Ok(match key {
                "charAt" => builtin("charAt", object),
                "indexOf" => builtin("indexOf", object),
                "includes" => builtin("includes", object),
                "toUpperCase" => builtin("toUpperCase", object),
                "toLowerCase" => builtin("toLowerCase", object),
                "trim" => builtin("trim", object),
                _ => Value::Undefined,
            })
        }
        Value::Function { params, .. } => Ok(match key {
            "length" => Value::Number(params.len() as f64),
            _ => Value::Undefined,
        }),
        Value::Host(host) => {
            if let Some(value) = host.object.borrow().get(object, key) {
                return Ok(value);
            }
            let props = host.props.borrow();
            Ok(props
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or(Value::Undefined))
        }
        _ => Ok(Value::Undefined),
    }
}

fn set_member(object: &Value, key: &str, value: Value) -> Result<(), String> {
    match object {
        Value::Null | Value::Undefined => Err(format!(
            "TypeError: cannot set '{key}' of {}",
            object.to_js_string()
        )),
        Value::Object(props) => {
            set_prop(&mut props.borrow_mut(), key, value);
            Ok(())
        }
        Value::Array(items) => {
            let mut items = items.borrow_mut();
            if key == "length" {
                let len = value.to_number();
                if !(0.0..=MAX_ARRAY as f64).contains(&len) || len.fract() != 0.0 {
                    return Err("RangeError: invalid array length".into());
                }
                items.resize(len as usize, Value::Undefined);
            } else if let Some(index) = array_index(key) {
                if index >= MAX_ARRAY {
                    return Err("RangeError: array too large".into());
                }
                if index >= items.len() {
                    items.resize(index + 1, Value::Undefined);
                }
                items[index] = value;
            }
            // propiedades con nombre en un arreglo: se aceptan y se tiran por ahora
            Ok(())
        }
        Value::Host(host) => {
            if host.object.borrow().set(key, value.clone())? {
                return Ok(());
            }
            set_prop(&mut host.props.borrow_mut(), key, value);
            Ok(())
        }
        // en sloppy mode asignar sobre un primitivo no truena, nomas no pasa nada
        _ => Ok(()),
    }
}

fn call_builtin(name: &str, this: &Value, args: &[Value]) -> Result<Value, String> {
    if let Value::Host(host) = this {
        if let Some(result) = host.object.borrow().call(name, args) {
            return result;
        }
        return Err(format!("TypeError: {name} is not a function"));
    }
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Undefined);
    match (name, this) {
        ("push", Value::Array(items)) => {
            let mut items = items.borrow_mut();
            if items.len() + args.len() > MAX_ARRAY {
                return Err("RangeError: array too large".into());
            }
            items.extend(args.iter().cloned());
            Ok(Value::Number(items.len() as f64))
        }
        ("pop", Value::Array(items)) => {
            Ok(items.borrow_mut().pop().unwrap_or(Value::Undefined))
        }
        ("join", Value::Array(items)) => {
            let sep = match args.first() {
                Some(value) if !matches!(value, Value::Undefined) => value.to_js_string(),
                _ => ",".to_string(),
            };
            let text = items
                .borrow()
                .iter()
                .map(|item| match item {
                    Value::Null | Value::Undefined => String::new(),
                    other => other.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(&sep);
            Ok(Value::Str(text))
        }
        ("indexOf", Value::Array(items)) => Ok(Value::Number(
            items
                .borrow()
                .iter()
                .position(|item| *item == arg(0))
                .map(|i| i as f64)
                .unwrap_or(-1.0),
        )),
        ("includes", Value::Array(items)) => Ok(Value::Bool(
            items.borrow().iter().any(|item| *item == arg(0)),
        )),
        ("hasOwnProperty", Value::Object(props)) => Ok(Value::Bool(
            props.borrow().iter().any(|(name, _)| *name == arg(0).to_js_string()),
        )),
        ("charAt", Value::Str(text)) => {
            let index = arg(0).to_number();
            Ok(if index >= 0.0 {
                text.chars()
                    .nth(index as usize)
                    .map(|c| Value::Str(c.to_string()))
                    .unwrap_or(Value::Str(String::new()))
            } else {
                Value::Str(String::new())
            })
        }
        ("indexOf", Value::Str(text)) => Ok(Value::Number(
            text.find(&arg(0).to_js_string())
                .map(|byte| text[..byte].chars().count() as f64)
                .unwrap_or(-1.0),
        )),
        ("includes", Value::Str(text)) => {
            Ok(Value::Bool(text.contains(&arg(0).to_js_string())))
        }
        ("toUpperCase", Value::Str(text)) => Ok(Value::Str(text.to_uppercase())),
        ("toLowerCase", Value::Str(text)) => Ok(Value::Str(text.to_lowercase())),
        ("trim", Value::Str(text)) => Ok(Value::Str(text.trim().to_string())),
        _ => Err(format!("TypeError: {name} is not a function")),
    }
}

fn loose_eq(left: &Value, right: &Value) -> bool {
    if left.type_name() == right.type_name() {
        return left == right;
    }
    match (left, right) {
        (Value::Null, Value::Undefined) | (Value::Undefined, Value::Null) => true,
        (Value::Null | Value::Undefined, _) | (_, Value::Null | Value::Undefined) => false,
        // [1] == 1 y [1,2] == '1,2' en JS
        (Value::Object(_) | Value::Array(_) | Value::Host(_), _) => {
            loose_eq(&to_primitive(left), right)
        }
        (_, Value::Object(_) | Value::Array(_) | Value::Host(_)) => {
            loose_eq(left, &to_primitive(right))
        }
        _ => left.to_number() == right.to_number(),
    }
}

fn compare(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    if let (Value::Str(a), Value::Str(b)) = (left, right) {
        return Some(a.cmp(b));
    }
    left.to_number().partial_cmp(&right.to_number())
}

/// parse + run in one go, returns the value of the last expression
pub fn eval_source(source: &str) -> Result<Value, String> {
    let program = crate::parser::parse(source)?;
    Interpreter::new().run(&program)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Value {
        eval_source(source).unwrap()
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(run("1 + 2 * 3"), Value::Number(7.0));
        assert_eq!(run("(1 + 2) * 3"), Value::Number(9.0));
        assert_eq!(run("10 % 3"), Value::Number(1.0));
        assert_eq!(run("-5 + 2"), Value::Number(-3.0));
    }

    #[test]
    fn string_concat_coerces() {
        assert_eq!(run("'a' + 1 + true"), Value::Str("a1true".into()));
        assert_eq!(run("1 + 2 + 'x'"), Value::Str("3x".into()));
    }

    #[test]
    fn variables_and_assignment() {
        assert_eq!(run("let x = 2; x += 3; x"), Value::Number(5.0));
        assert_eq!(run("let x; x"), Value::Undefined);
        assert_eq!(run("x = 4; x * 2"), Value::Number(8.0));
    }

    #[test]
    fn const_cannot_be_reassigned() {
        assert!(eval_source("const x = 1; x = 2").is_err());
    }

    #[test]
    fn undefined_name_is_an_error_not_a_panic() {
        let err = eval_source("nope + 1").unwrap_err();
        assert!(err.contains("ReferenceError"));
    }

    #[test]
    fn if_else_and_truthiness() {
        assert_eq!(run("if (0) { 1 } else { 2 }"), Value::Number(2.0));
        assert_eq!(run("if ('hola') { 1 } else { 2 }"), Value::Number(1.0));
        assert_eq!(run("!''"), Value::Bool(true));
    }

    #[test]
    fn while_loop_sums() {
        let src = "let total = 0; let i = 1; while (i <= 10) { total += i; i += 1; } total";
        assert_eq!(run(src), Value::Number(55.0));
    }

    #[test]
    fn infinite_loop_gets_stopped() {
        let err = eval_source("while (true) { }").unwrap_err();
        assert!(err.contains("RangeError"));
    }

    #[test]
    fn functions_and_recursion() {
        let src = "function fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); } fib(10)";
        assert_eq!(run(src), Value::Number(55.0));
    }

    #[test]
    fn closures_capture_their_scope() {
        let src = "let base = 100; function add(x) { return base + x; } base = 1; add(5)";
        assert_eq!(run(src), Value::Number(6.0));
    }

    #[test]
    fn missing_args_are_undefined() {
        assert_eq!(
            run("function f(a, b) { return b; } f(1)"),
            Value::Undefined
        );
    }

    #[test]
    fn calling_a_non_function_errors() {
        assert!(eval_source("let x = 3; x()").is_err());
    }

    #[test]
    fn equality_loose_and_strict() {
        assert_eq!(run("1 == '1'"), Value::Bool(true));
        assert_eq!(run("1 === '1'"), Value::Bool(false));
        assert_eq!(run("null == undefined"), Value::Bool(true));
        assert_eq!(run("null === undefined"), Value::Bool(false));
    }

    #[test]
    fn logical_operators_return_values() {
        assert_eq!(run("0 || 'fallback'"), Value::Str("fallback".into()));
        assert_eq!(run("'a' && 'b'"), Value::Str("b".into()));
        assert_eq!(run("false && nope"), Value::Bool(false));
    }

    #[test]
    fn string_length_member() {
        assert_eq!(run("'estela'.length"), Value::Number(6.0));
        assert!(eval_source("null.length").is_err());
    }

    #[test]
    fn objects_read_write_and_share_by_reference() {
        assert_eq!(run("let o = { x: 1, y: 2 }; o.x + o['y']"), Value::Number(3.0));
        assert_eq!(run("let o = {}; o.nuevo = 7; o.nuevo"), Value::Number(7.0));
        // dos variables, un solo objeto: cambiar por una se ve por la otra
        assert_eq!(run("let a = { n: 1 }; let b = a; b.n = 9; a.n"), Value::Number(9.0));
        assert_eq!(run("let o = { x: 1 }; o.falta"), Value::Undefined);
        assert_eq!(run("let x = 5; let o = { x }; o.x"), Value::Number(5.0));
        assert_eq!(run("let o = { x: 1 }; o.hasOwnProperty('x')"), Value::Bool(true));
        assert!(eval_source("null.x = 1").is_err());
    }

    #[test]
    fn arrays_index_length_and_methods() {
        assert_eq!(run("let a = [10, 20, 30]; a[1] + a.length"), Value::Number(23.0));
        assert_eq!(run("let a = [1, 2]; a.push(3); a.join('-')"), Value::Str("1-2-3".into()));
        assert_eq!(run("let a = [1, 2, 3]; a.pop() + a.length"), Value::Number(5.0));
        assert_eq!(run("let a = ['x', 'y']; a.indexOf('y')"), Value::Number(1.0));
        assert_eq!(run("let a = [1, 2]; a.includes(9)"), Value::Bool(false));
        assert_eq!(run("let a = [1]; a[3] = 4; a.length"), Value::Number(4.0));
        assert_eq!(run("let a = [1, 2, 3]; a.length = 1; a.join(',')"), Value::Str("1".into()));
        assert_eq!(run("let a = [1,,3]; a[1]"), Value::Undefined);
    }

    #[test]
    fn huge_array_index_is_a_range_error_not_a_crash() {
        let err = eval_source("let a = []; a[999999999] = 1").unwrap_err();
        assert!(err.contains("RangeError"));
        assert!(eval_source("let a = [1]; a.length = -1").is_err());
    }

    #[test]
    fn methods_get_this_and_function_expressions_work() {
        let src = "let contador = { n: 0, sube: function() { this.n += 1; return this.n; } }; contador.sube(); contador.sube()";
        assert_eq!(run(src), Value::Number(2.0));
        assert_eq!(run("let doble = function(x) { return x * 2; }; doble(21)"), Value::Number(42.0));
    }

    #[test]
    fn objects_and_arrays_coerce_like_js() {
        assert_eq!(run("[1, 2] + ''"), Value::Str("1,2".into()));
        assert_eq!(run("[5] - 2"), Value::Number(3.0));
        assert_eq!(run("[1] == 1"), Value::Bool(true));
        assert_eq!(run("let a = [1]; a === a"), Value::Bool(true));
        assert_eq!(run("[1] === [1]"), Value::Bool(false));
        assert_eq!(run("if ([]) { 1 } else { 2 }"), Value::Number(1.0));
        assert_eq!(run("'hola'[1]"), Value::Str("o".into()));
        assert_eq!(run("'  Estela '.trim().toLowerCase()"), Value::Str("estela".into()));
    }

    struct Counter {
        n: RefCell<f64>,
    }

    impl HostObject for Counter {
        fn get(&self, this: &Value, key: &str) -> Option<Value> {
            match key {
                "n" => Some(Value::Number(*self.n.borrow())),
                "bump" => Some(host_method("bump", this)),
                _ => None,
            }
        }
        fn set(&self, key: &str, value: Value) -> Result<bool, String> {
            if key == "n" {
                *self.n.borrow_mut() = value.to_number();
                return Ok(true);
            }
            Ok(false)
        }
        fn call(&self, name: &str, _args: &[Value]) -> Option<Result<Value, String>> {
            match name {
                "bump" => {
                    *self.n.borrow_mut() += 1.0;
                    Some(Ok(Value::Number(*self.n.borrow())))
                }
                _ => None,
            }
        }
        fn display(&self) -> String {
            "[object Counter]".into()
        }
    }

    #[test]
    fn host_objects_read_write_and_keep_identity() {
        let counter = Value::Host(HostValue::new(Counter { n: RefCell::new(1.0) }));
        let mut interpreter = Interpreter::new();
        interpreter.define_global("counter", counter.clone());
        let program = crate::parser::parse("counter.bump(); counter.n = 41; counter.n + 1").unwrap();
        assert_eq!(interpreter.run(&program).unwrap(), Value::Number(42.0));
        // propiedades sueltas y display, como un objeto de verdad
        let program =
            crate::parser::parse("counter.nota = 'hola'; counter.nota + counter").unwrap();
        assert_eq!(
            interpreter.run(&program).unwrap(),
            Value::Str("hola[object Counter]".into())
        );
        let program = crate::parser::parse("counter === counter").unwrap();
        assert_eq!(interpreter.run(&program).unwrap(), Value::Bool(true));
    }

    #[test]
    fn host_can_call_a_page_function_back() {
        // lo que necesita un listener: la pagina deja la funcion y
        // el motor la llama despues, con su this y sus argumentos
        let mut interpreter = Interpreter::new();
        let program = crate::parser::parse(
            "let seen = ''; function saluda(quien) { seen = this.nombre + ' ' + quien; } saluda;",
        )
        .unwrap();
        let callback = interpreter.run(&program).unwrap();
        assert!(callback.is_callable());
        assert!(callback.same_reference(&callback.clone()));
        let this = Value::Object(Rc::new(RefCell::new(vec![(
            "nombre".to_string(),
            Value::Str("hola".into()),
        )])));
        interpreter
            .call_value(callback, vec![Value::Str("estela".into())], this)
            .unwrap();
        let program = crate::parser::parse("seen").unwrap();
        assert_eq!(
            interpreter.run(&program).unwrap(),
            Value::Str("hola estela".into())
        );
        // dos funciones distintas no son la misma referencia
        let program = crate::parser::parse("function otra() {} otra;").unwrap();
        let otra = interpreter.run(&program).unwrap();
        assert!(!otra.same_reference(&Value::Undefined));
    }

    #[test]
    fn block_scope_hides_inner_names() {
        assert_eq!(run("let x = 1; { let x = 2; } x"), Value::Number(1.0));
    }
}
