use crate::ast::{BinaryOp, DeclKind, Expr, Literal, Stmt, UnaryOp};
use crate::token::{lex, Token};

pub fn parse(source: &str) -> Result<Vec<Stmt>, String> {
    let tokens = lex(source)?;
    let mut parser = Parser { tokens, pos: 0 };
    let mut stmts = Vec::new();
    while !parser.at(&Token::Eof) {
        if parser.eat(&Token::Semi) {
            continue;
        }
        stmts.push(parser.statement()?);
    }
    Ok(stmts)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn at(&self, token: &Token) -> bool {
        self.peek() == token
    }

    fn bump(&mut self) -> Token {
        let token = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        token
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.at(token) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &Token) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(format!("expected {token:?}, got {:?}", self.peek()))
        }
    }

    fn ident(&mut self) -> Result<String, String> {
        match self.bump() {
            Token::Ident(name) => Ok(name),
            other => Err(format!("expected a name, got {other:?}")),
        }
    }

    // los ; son opcionales por ahora, como un ASI muy simple
    fn semi(&mut self) {
        self.eat(&Token::Semi);
    }

    fn statement(&mut self) -> Result<Stmt, String> {
        match self.peek().clone() {
            Token::Let | Token::Const | Token::Var => {
                let kind = match self.bump() {
                    Token::Let => DeclKind::Let,
                    Token::Const => DeclKind::Const,
                    _ => DeclKind::Var,
                };
                let name = self.ident()?;
                let init = if self.eat(&Token::Eq) {
                    Some(self.expression()?)
                } else {
                    None
                };
                self.semi();
                Ok(Stmt::VarDecl { kind, name, init })
            }
            Token::Function => {
                self.bump();
                let name = self.ident()?;
                self.expect(&Token::LParen)?;
                let mut params = Vec::new();
                if !self.at(&Token::RParen) {
                    loop {
                        params.push(self.ident()?);
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&Token::RParen)?;
                let body = self.block()?;
                Ok(Stmt::FunctionDecl { name, params, body })
            }
            Token::If => {
                self.bump();
                self.expect(&Token::LParen)?;
                let cond = self.expression()?;
                self.expect(&Token::RParen)?;
                let then = Box::new(self.statement()?);
                let otherwise = if self.eat(&Token::Else) {
                    Some(Box::new(self.statement()?))
                } else {
                    None
                };
                Ok(Stmt::If { cond, then, otherwise })
            }
            Token::While => {
                self.bump();
                self.expect(&Token::LParen)?;
                let cond = self.expression()?;
                self.expect(&Token::RParen)?;
                let body = Box::new(self.statement()?);
                Ok(Stmt::While { cond, body })
            }
            Token::Return => {
                self.bump();
                let value = if self.at(&Token::Semi) || self.at(&Token::RBrace) || self.at(&Token::Eof) {
                    None
                } else {
                    Some(self.expression()?)
                };
                self.semi();
                Ok(Stmt::Return(value))
            }
            Token::LBrace => Ok(Stmt::Block(self.block()?)),
            _ => {
                let expr = self.expression()?;
                self.semi();
                Ok(Stmt::Expr(expr))
            }
        }
    }

    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(&Token::LBrace)?;
        let mut stmts = Vec::new();
        while !self.at(&Token::RBrace) {
            if self.at(&Token::Eof) {
                return Err("unterminated block".to_string());
            }
            if self.eat(&Token::Semi) {
                continue;
            }
            stmts.push(self.statement()?);
        }
        self.bump();
        Ok(stmts)
    }

    fn expression(&mut self) -> Result<Expr, String> {
        self.assignment()
    }

    fn assignment(&mut self) -> Result<Expr, String> {
        let left = self.binary(0)?;
        let compound = match self.peek() {
            Token::Eq => None,
            Token::PlusEq => Some(BinaryOp::Add),
            Token::MinusEq => Some(BinaryOp::Sub),
            _ => return Ok(left),
        };
        self.bump();
        let name = match left {
            Expr::Ident(name) => name,
            _ => return Err("invalid assignment target".to_string()),
        };
        let value = self.assignment()?;
        let value = match compound {
            Some(op) => Expr::Binary {
                op,
                left: Box::new(Expr::Ident(name.clone())),
                right: Box::new(value),
            },
            None => value,
        };
        Ok(Expr::Assign {
            name,
            value: Box::new(value),
        })
    }

    // precedencia tipo Pratt: || < && < igualdad < comparacion < suma < producto
    fn binary(&mut self, min_prec: u8) -> Result<Expr, String> {
        let mut left = self.unary()?;
        loop {
            let (op, prec) = match self.peek() {
                Token::PipePipe => (BinaryOp::Or, 1),
                Token::AmpAmp => (BinaryOp::And, 2),
                Token::EqEq => (BinaryOp::Eq, 3),
                Token::EqEqEq => (BinaryOp::StrictEq, 3),
                Token::NotEq => (BinaryOp::NotEq, 3),
                Token::NotEqEq => (BinaryOp::StrictNotEq, 3),
                Token::Lt => (BinaryOp::Lt, 4),
                Token::LtEq => (BinaryOp::LtEq, 4),
                Token::Gt => (BinaryOp::Gt, 4),
                Token::GtEq => (BinaryOp::GtEq, 4),
                Token::Plus => (BinaryOp::Add, 5),
                Token::Minus => (BinaryOp::Sub, 5),
                Token::Star => (BinaryOp::Mul, 6),
                Token::Slash => (BinaryOp::Div, 6),
                Token::Percent => (BinaryOp::Mod, 6),
                _ => break,
            };
            if prec < min_prec {
                break;
            }
            self.bump();
            let right = self.binary(prec + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat(&Token::Minus) {
            return Ok(Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(self.unary()?),
            });
        }
        if self.eat(&Token::Bang) {
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(self.unary()?),
            });
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.primary()?;
        loop {
            if self.eat(&Token::Dot) {
                let name = self.ident()?;
                expr = Expr::Member {
                    object: Box::new(expr),
                    name,
                };
            } else if self.eat(&Token::LParen) {
                let mut args = Vec::new();
                if !self.at(&Token::RParen) {
                    loop {
                        args.push(self.expression()?);
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&Token::RParen)?;
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.bump() {
            Token::Number(n) => Ok(Expr::Literal(Literal::Number(n))),
            Token::Str(s) => Ok(Expr::Literal(Literal::Str(s))),
            Token::True => Ok(Expr::Literal(Literal::Bool(true))),
            Token::False => Ok(Expr::Literal(Literal::Bool(false))),
            Token::Null => Ok(Expr::Literal(Literal::Null)),
            Token::Undefined => Ok(Expr::Literal(Literal::Undefined)),
            Token::Ident(name) => Ok(Expr::Ident(name)),
            Token::LParen => {
                let expr = self.expression()?;
                self.expect(&Token::RParen)?;
                Ok(expr)
            }
            other => Err(format!("unexpected {other:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_expr(source: &str) -> Expr {
        match parse(source).unwrap().into_iter().next().unwrap() {
            Stmt::Expr(expr) => expr,
            other => panic!("expected expression statement, got {other:?}"),
        }
    }

    #[test]
    fn multiplication_binds_tighter_than_addition() {
        // 1 + 2 * 3 es 1 + (2 * 3), no (1 + 2) * 3
        let expr = first_expr("1 + 2 * 3");
        match expr {
            Expr::Binary { op: BinaryOp::Add, right, .. } => {
                assert!(matches!(*right, Expr::Binary { op: BinaryOp::Mul, .. }));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn parentheses_override_precedence() {
        let expr = first_expr("(1 + 2) * 3");
        assert!(matches!(expr, Expr::Binary { op: BinaryOp::Mul, .. }));
    }

    #[test]
    fn var_decl_with_init() {
        let stmts = parse("let total = 40 + 2;").unwrap();
        match &stmts[0] {
            Stmt::VarDecl { kind: DeclKind::Let, name, init: Some(_) } => {
                assert_eq!(name, "total");
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn semicolons_are_optional() {
        assert_eq!(parse("let a = 1\nlet b = 2").unwrap().len(), 2);
    }

    #[test]
    fn function_decl_with_return() {
        let stmts = parse("function suma(a, b) { return a + b; }").unwrap();
        match &stmts[0] {
            Stmt::FunctionDecl { name, params, body } => {
                assert_eq!(name, "suma");
                assert_eq!(params, &["a", "b"]);
                assert!(matches!(body[0], Stmt::Return(Some(_))));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn if_else_and_while() {
        let stmts = parse("if (x > 0) { y = 1; } else { y = 2; } while (x < 10) x += 1;").unwrap();
        assert!(matches!(stmts[0], Stmt::If { otherwise: Some(_), .. }));
        assert!(matches!(stmts[1], Stmt::While { .. }));
    }

    #[test]
    fn member_and_call_chain() {
        let expr = first_expr("document.getElementById('app')");
        match expr {
            Expr::Call { callee, args } => {
                assert!(matches!(*callee, Expr::Member { .. }));
                assert_eq!(args.len(), 1);
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn compound_assignment_desugars() {
        // x += 1 se guarda como x = x + 1
        let expr = first_expr("x += 1");
        match expr {
            Expr::Assign { name, value } => {
                assert_eq!(name, "x");
                assert!(matches!(*value, Expr::Binary { op: BinaryOp::Add, .. }));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn assignment_is_right_associative() {
        let expr = first_expr("a = b = 3");
        match expr {
            Expr::Assign { value, .. } => {
                assert!(matches!(*value, Expr::Assign { .. }));
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn bad_programs_are_errors_not_panics() {
        assert!(parse("let = 3").is_err());
        assert!(parse("1 +").is_err());
        assert!(parse("if (x { }").is_err());
        assert!(parse("{ let a = 1;").is_err());
        assert!(parse("1 = 2").is_err());
    }
}
