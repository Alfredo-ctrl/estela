//! Stylesheet parser: rules of selectors + declarations.
//!
//! Forgiving on purpose, like a real browser: comments are ignored, `@`-rules
//! are skipped for now, and a broken declaration never kills the whole rule.

use crate::selector::Selector;
use crate::value::Value;

/// One `property: value` pair.
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    pub property: String,
    pub value: Value,
}

/// One rule: a list of selectors sharing the same declarations.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
}

/// A whole stylesheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
}

struct Cursor<'a> {
    chars: Vec<char>,
    pos: usize,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Self {
        Cursor {
            chars: text.chars().collect(),
            pos: 0,
            _marker: std::marker::PhantomData,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn eof(&self) -> bool {
        self.pos >= self.chars.len()
    }

    /// Skip whitespace and `/* ... */` comments.
    fn skip_ws_and_comments(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.bump();
                }
                Some('/') if self.peek_next() == Some('*') => {
                    self.bump();
                    self.bump();
                    while !(self.peek() == Some('*') && self.peek_next() == Some('/')) {
                        if self.bump().is_none() {
                            return;
                        }
                    }
                    self.bump();
                    self.bump();
                }
                _ => return,
            }
        }
    }

    /// Read until one of the stop chars (not consumed), or EOF.
    /// Comments are stripped out, so they never reach the declarations.
    fn read_until(&mut self, stops: &[char]) -> String {
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if stops.contains(&c) {
                break;
            }
            if c == '/' && self.peek_next() == Some('*') {
                self.skip_ws_and_comments();
                out.push(' ');
                continue;
            }
            out.push(c);
            self.bump();
        }
        out
    }

    /// Skip an `@`-rule: either up to `;` or a balanced `{ ... }` block.
    fn skip_at_rule(&mut self) {
        self.skip_ws_and_comments();
        let mut depth = 0;
        while let Some(c) = self.bump() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
                ';' if depth == 0 => return,
                _ => {}
            }
        }
    }
}

/// Parse a whole stylesheet. Never panics on bad input.
pub fn parse_stylesheet(input: &str) -> Stylesheet {
    let mut cursor = Cursor::new(input);
    let mut sheet = Stylesheet::default();
    loop {
        cursor.skip_ws_and_comments();
        if cursor.eof() {
            break;
        }
        if cursor.peek() == Some('@') {
            cursor.skip_at_rule();
            continue;
        }
        // Selectors up to `{`.
        let selector_text = cursor.read_until(&['{']);
        if cursor.peek() != Some('{') {
            break; // trailing junk without a block
        }
        cursor.bump(); // consume `{`
        let body = cursor.read_until(&['}']);
        cursor.bump(); // consume `}` (or EOF, fine)
        let selectors: Vec<Selector> = selector_text
            .split(',')
            .filter_map(Selector::parse)
            .collect();
        if selectors.is_empty() {
            continue; // no usable selector: drop the rule, keep going
        }
        let declarations = parse_declarations(&body);
        sheet.rules.push(Rule {
            selectors,
            declarations,
        });
    }
    sheet
}

fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    for part in body.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some(colon) = part.find(':') else {
            continue; // no colon: broken declaration, skip it
        };
        let (name, value) = part.split_at(colon);
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        out.push(Declaration {
            property: name,
            value: Value::parse(value[1..].trim()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_simple_rule() {
        let sheet = parse_stylesheet("p { color: red; font-size: 16px; }");
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(sheet.rules[0].selectors.len(), 1);
        assert_eq!(sheet.rules[0].declarations.len(), 2);
        assert_eq!(sheet.rules[0].declarations[0].property, "color");
        assert_eq!(
            sheet.rules[0].declarations[0].value,
            Value::Keyword("red".into())
        );
    }

    #[test]
    fn comma_selectors_share_declarations() {
        let sheet = parse_stylesheet("h1, h2 { margin: 0; }");
        assert_eq!(sheet.rules[0].selectors.len(), 2);
    }

    #[test]
    fn comments_are_ignored() {
        let sheet = parse_stylesheet("/* hi */ p { /* c */ color: #fff; }");
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(
            sheet.rules[0].declarations[0].value,
            Value::Color(255, 255, 255)
        );
    }

    #[test]
    fn at_rules_are_skipped() {
        let sheet = parse_stylesheet("@media screen { p { color: red; } } p { color: blue; }");
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(
            sheet.rules[0].declarations[0].value,
            Value::Keyword("blue".into())
        );
    }

    #[test]
    fn broken_declarations_dont_kill_the_rule() {
        let sheet = parse_stylesheet("p { color red; font-size: 12px; oops }");
        assert_eq!(sheet.rules[0].declarations.len(), 1);
        assert_eq!(sheet.rules[0].declarations[0].property, "font-size");
    }

    #[test]
    fn empty_stylesheet_parses() {
        assert!(parse_stylesheet("").rules.is_empty());
        assert!(parse_stylesheet("  /* only a comment */ ").rules.is_empty());
    }
}
