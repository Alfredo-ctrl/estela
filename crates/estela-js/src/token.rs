#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Number(f64),
    Str(String),
    Ident(String),
    Let,
    Const,
    Var,
    Function,
    Return,
    If,
    Else,
    While,
    True,
    False,
    Null,
    Undefined,
    This,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Eq,
    EqEq,
    EqEqEq,
    NotEq,
    NotEqEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AmpAmp,
    PipePipe,
    PlusEq,
    MinusEq,
    Semi,
    Comma,
    Dot,
    Colon,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Eof,
}

pub fn lex(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '/' if peek(&chars, i) == Some('/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if peek(&chars, i) == Some('*') => {
                let start = i;
                i += 2;
                let mut closed = false;
                while i + 1 < chars.len() {
                    if chars[i] == '*' && chars[i + 1] == '/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err(format!("unterminated comment at {start}"));
                }
            }
            c if c.is_ascii_digit() || (c == '.' && peek(&chars, i).is_some_and(|n| n.is_ascii_digit())) => {
                let (token, next) = lex_number(&chars, i)?;
                tokens.push(token);
                i = next;
            }
            '"' | '\'' => {
                let (token, next) = lex_string(&chars, i)?;
                tokens.push(token);
                i = next;
            }
            c if c.is_alphabetic() || c == '_' || c == '$' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                tokens.push(match word.as_str() {
                    "let" => Token::Let,
                    "const" => Token::Const,
                    "var" => Token::Var,
                    "function" => Token::Function,
                    "return" => Token::Return,
                    "if" => Token::If,
                    "else" => Token::Else,
                    "while" => Token::While,
                    "true" => Token::True,
                    "false" => Token::False,
                    "null" => Token::Null,
                    "undefined" => Token::Undefined,
                    "this" => Token::This,
                    _ => Token::Ident(word),
                });
            }
            '+' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::PlusEq, &mut i),
            '-' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::MinusEq, &mut i),
            '=' if peek2(&chars, i) == (Some('='), Some('=')) => push3(&mut tokens, Token::EqEqEq, &mut i),
            '=' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::EqEq, &mut i),
            '!' if peek2(&chars, i) == (Some('='), Some('=')) => push3(&mut tokens, Token::NotEqEq, &mut i),
            '!' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::NotEq, &mut i),
            '<' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::LtEq, &mut i),
            '>' if peek(&chars, i) == Some('=') => push2(&mut tokens, Token::GtEq, &mut i),
            '&' if peek(&chars, i) == Some('&') => push2(&mut tokens, Token::AmpAmp, &mut i),
            '|' if peek(&chars, i) == Some('|') => push2(&mut tokens, Token::PipePipe, &mut i),
            '+' => push1(&mut tokens, Token::Plus, &mut i),
            '-' => push1(&mut tokens, Token::Minus, &mut i),
            '*' => push1(&mut tokens, Token::Star, &mut i),
            '/' => push1(&mut tokens, Token::Slash, &mut i),
            '%' => push1(&mut tokens, Token::Percent, &mut i),
            '!' => push1(&mut tokens, Token::Bang, &mut i),
            '=' => push1(&mut tokens, Token::Eq, &mut i),
            '<' => push1(&mut tokens, Token::Lt, &mut i),
            '>' => push1(&mut tokens, Token::Gt, &mut i),
            ';' => push1(&mut tokens, Token::Semi, &mut i),
            ',' => push1(&mut tokens, Token::Comma, &mut i),
            '.' => push1(&mut tokens, Token::Dot, &mut i),
            ':' => push1(&mut tokens, Token::Colon, &mut i),
            '(' => push1(&mut tokens, Token::LParen, &mut i),
            ')' => push1(&mut tokens, Token::RParen, &mut i),
            '{' => push1(&mut tokens, Token::LBrace, &mut i),
            '}' => push1(&mut tokens, Token::RBrace, &mut i),
            '[' => push1(&mut tokens, Token::LBracket, &mut i),
            ']' => push1(&mut tokens, Token::RBracket, &mut i),
            other => return Err(format!("unexpected character {other:?} at {i}")),
        }
    }
    tokens.push(Token::Eof);
    Ok(tokens)
}

fn peek(chars: &[char], i: usize) -> Option<char> {
    chars.get(i + 1).copied()
}

fn peek2(chars: &[char], i: usize) -> (Option<char>, Option<char>) {
    (peek(chars, i), chars.get(i + 2).copied())
}

fn push1(tokens: &mut Vec<Token>, token: Token, i: &mut usize) {
    tokens.push(token);
    *i += 1;
}

fn push2(tokens: &mut Vec<Token>, token: Token, i: &mut usize) {
    tokens.push(token);
    *i += 2;
}

fn push3(tokens: &mut Vec<Token>, token: Token, i: &mut usize) {
    tokens.push(token);
    *i += 3;
}

fn lex_number(chars: &[char], start: usize) -> Result<(Token, usize), String> {
    let mut i = start;
    if chars[i] == '0' && matches!(peek(chars, i), Some('x' | 'X')) {
        i += 2;
        let digits_start = i;
        while i < chars.len() && chars[i].is_ascii_hexdigit() {
            i += 1;
        }
        if i == digits_start {
            return Err(format!("bad hex number at {start}"));
        }
        let text: String = chars[digits_start..i].iter().collect();
        let value = i64::from_str_radix(&text, 16)
            .map_err(|_| format!("bad hex number at {start}"))?;
        return Ok((Token::Number(value as f64), i));
    }
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < chars.len() && matches!(chars[i], 'e' | 'E') {
        let mut j = i + 1;
        if j < chars.len() && matches!(chars[j], '+' | '-') {
            j += 1;
        }
        if j < chars.len() && chars[j].is_ascii_digit() {
            i = j;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        }
    }
    let text: String = chars[start..i].iter().collect();
    let value: f64 = text.parse().map_err(|_| format!("bad number at {start}"))?;
    Ok((Token::Number(value), i))
}

fn lex_string(chars: &[char], start: usize) -> Result<(Token, usize), String> {
    let quote = chars[start];
    let mut i = start + 1;
    let mut out = String::new();
    while i < chars.len() {
        match chars[i] {
            c if c == quote => return Ok((Token::Str(out), i + 1)),
            '\n' => return Err(format!("unterminated string at {start}")),
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                out.push(match chars[i] {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '0' => '\0',
                    other => other,
                });
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Err(format!("unterminated string at {start}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_operators() {
        assert_eq!(
            lex("1 + 2.5e2").unwrap(),
            vec![Token::Number(1.0), Token::Plus, Token::Number(250.0), Token::Eof]
        );
    }

    #[test]
    fn hex_numbers() {
        assert_eq!(lex("0xff").unwrap()[0], Token::Number(255.0));
    }

    #[test]
    fn strings_with_escapes() {
        assert_eq!(
            lex(r#"'it\'s\nok'"#).unwrap()[0],
            Token::Str("it's\nok".to_string())
        );
    }

    #[test]
    fn keywords_and_idents() {
        let tokens = lex("let total = true").unwrap();
        assert_eq!(tokens[0], Token::Let);
        assert_eq!(tokens[1], Token::Ident("total".to_string()));
        assert_eq!(tokens[3], Token::True);
    }

    #[test]
    fn comments_are_skipped() {
        assert_eq!(
            lex("1 // suma\n/* bloque */ + 2").unwrap(),
            vec![Token::Number(1.0), Token::Plus, Token::Number(2.0), Token::Eof]
        );
    }

    #[test]
    fn strict_equality_is_one_token() {
        assert_eq!(lex("a === b").unwrap()[1], Token::EqEqEq);
        assert_eq!(lex("a !== b").unwrap()[1], Token::NotEqEq);
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        assert!(lex("'sin cerrar").is_err());
        assert!(lex("/* sin cerrar").is_err());
        assert!(lex("@").is_err());
    }
}
