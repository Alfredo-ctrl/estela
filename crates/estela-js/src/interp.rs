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
}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Null | Value::Undefined => false,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Function { .. } => true,
        }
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
            Value::Str(s) => s.trim().parse().unwrap_or(f64::NAN),
            Value::Function { .. } => f64::NAN,
        }
    }

    pub fn to_js_string(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Null => "null".into(),
            Value::Undefined => "undefined".into(),
            Value::Function { .. } => "function".into(),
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
            Value::Null => "object",
            Value::Undefined => "undefined",
            Value::Function { .. } => "function",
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
        }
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
                match (&object, name.as_str()) {
                    (Value::Str(s), "length") => Ok(Value::Number(s.chars().count() as f64)),
                    (Value::Null | Value::Undefined, _) => Err(format!(
                        "TypeError: cannot read '{name}' of {}",
                        object.to_js_string()
                    )),
                    _ => Ok(Value::Undefined),
                }
            }
            Expr::Call { callee, args } => {
                let callee = self.eval(callee, env)?;
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    values.push(self.eval(arg, env)?);
                }
                self.call(callee, values)
            }
            Expr::Binary { op, left, right } => self.binary(*op, left, right, env),
        }
    }

    fn call(&mut self, callee: Value, args: Vec<Value>) -> Result<Value, String> {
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
        match self.exec_block(&body, &scope)? {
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
        Ok(match op {
            BinaryOp::Add => {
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
            BinaryOp::Gt => {
                Value::Bool(compare(&left, &right) == Some(std::cmp::Ordering::Greater))
            }
            BinaryOp::GtEq => Value::Bool(matches!(
                compare(&left, &right),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            )),
            BinaryOp::And | BinaryOp::Or => unreachable!(),
        })
    }
}

fn loose_eq(left: &Value, right: &Value) -> bool {
    if left.type_name() == right.type_name() {
        return left == right;
    }
    match (left, right) {
        (Value::Null, Value::Undefined) | (Value::Undefined, Value::Null) => true,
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
    fn block_scope_hides_inner_names() {
        assert_eq!(run("let x = 1; { let x = 2; } x"), Value::Number(1.0));
    }
}
