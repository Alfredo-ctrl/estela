//! Turns raw HTML into a stream of tokens.
//!
//! Small on purpose: tag names and attribute names come out lowercased,
//! entities get decoded, and anything weird is skipped instead of crashing.

/// One piece of markup.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Doctype,
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
    },
    Text(String),
    Comment(String),
    Eof,
}

pub struct Tokenizer<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> Tokenizer<'a> {
    pub fn new(input: &'a str) -> Self {
        Tokenizer {
            chars: input.chars().peekable(),
        }
    }

    pub fn next_token(&mut self) -> Token {
        match self.chars.peek().copied() {
            None => Token::Eof,
            Some('<') if self.next_is_markup() => {
                self.chars.next();
                self.read_markup()
            }
            Some(_) => {
                let mut text = String::new();
                while let Some(c) = self.chars.peek().copied() {
                    if c == '<' && self.next_is_markup() {
                        break;
                    }
                    text.push(self.chars.next().unwrap());
                }
                Token::Text(decode_entities(&text))
            }
        }
    }

    /// Read everything up to (but not including) the matching end tag
    /// `</tag`, case-insensitive. Used for raw text elements like
    /// `<script>` and `<style>`, where markup inside is just text.
    /// Stops at end of input if there is no closing tag.
    pub fn read_raw_text_until(&mut self, tag: &str) -> String {
        let mut text = String::new();
        loop {
            if self.peek_is_end_tag(tag) {
                break;
            }
            match self.chars.next() {
                Some(c) => text.push(c),
                None => break,
            }
        }
        text
    }

    /// peek at the stream: is it `</tag` (case-insensitive) right now?
    fn peek_is_end_tag(&self, tag: &str) -> bool {
        let mut it = self.chars.clone();
        if it.next() != Some('<') || it.next() != Some('/') {
            return false;
        }
        tag.chars()
            .all(|t| it.next().map_or(false, |c| c.eq_ignore_ascii_case(&t)))
    }

    /// peek is '<': is the char after it the start of real markup?
    fn next_is_markup(&self) -> bool {
        let mut it = self.chars.clone();
        it.next(); // the '<'
        matches!(
            it.next(),
            Some(c) if c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?'
        )
    }

    fn read_markup(&mut self) -> Token {
        match self.chars.peek() {
            None => Token::Text("<".to_string()),
            Some(c) if c.is_ascii_alphabetic() => self.read_start_tag(),
            Some('/') => {
                self.chars.next();
                match self.chars.peek() {
                    Some(c) if c.is_ascii_alphabetic() => {
                        let name = self.read_name();
                        self.skip_until('>');
                        Token::EndTag { name }
                    }
                    _ => {
                        // bogus comment, skip it
                        self.skip_until('>');
                        self.next_token()
                    }
                }
            }
            Some('!') => {
                self.chars.next();
                if self.starts_with("--") {
                    self.chars.next();
                    self.chars.next();
                    let mut comment = String::new();
                    loop {
                        match self.chars.next() {
                            None => break,
                            Some('-') => {
                                if self.starts_with("->") {
                                    self.chars.next();
                                    self.chars.next();
                                    break;
                                }
                                comment.push('-');
                            }
                            Some(c) => comment.push(c),
                        }
                    }
                    Token::Comment(comment)
                } else if self.starts_with_case_insensitive("doctype") {
                    for _ in 0..7 {
                        self.chars.next();
                    }
                    self.skip_until('>');
                    Token::Doctype
                } else {
                    self.skip_until('>');
                    self.next_token()
                }
            }
            Some('?') => {
                self.chars.next();
                self.skip_until('>');
                self.next_token()
            }
            Some(_) => {
                // "<" followed by junk is just text
                let mut text = String::from("<");
                while let Some(&c) = self.chars.peek() {
                    if c == '<' {
                        break;
                    }
                    text.push(self.chars.next().unwrap());
                }
                Token::Text(decode_entities(&text))
            }
        }
    }

    fn read_start_tag(&mut self) -> Token {
        let name = self.read_name();
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            self.skip_whitespace();
            match self.chars.peek() {
                None => break,
                Some('>') => {
                    self.chars.next();
                    break;
                }
                Some('/') => {
                    self.chars.next();
                    if self.chars.peek() == Some(&'>') {
                        self.chars.next();
                        self_closing = true;
                    }
                    break;
                }
                Some(_) => {
                    let attr_name = self.read_name();
                    if attr_name.is_empty() {
                        // stray char like "=" on its own, skip it
                        self.chars.next();
                        continue;
                    }
                    self.skip_whitespace();
                    let mut value = String::new();
                    if self.chars.peek() == Some(&'=') {
                        self.chars.next();
                        self.skip_whitespace();
                        value = self.read_attr_value();
                    }
                    attrs.push((attr_name, value));
                }
            }
        }
        Token::StartTag {
            name,
            attrs,
            self_closing,
        }
    }

    fn read_attr_value(&mut self) -> String {
        match self.chars.peek() {
            Some('"') | Some('\'') => {
                let quote = self.chars.next().unwrap();
                let mut value = String::new();
                while let Some(c) = self.chars.next() {
                    if c == quote {
                        break;
                    }
                    value.push(c);
                }
                decode_entities(&value)
            }
            _ => {
                let mut value = String::new();
                while let Some(&c) = self.chars.peek() {
                    if c.is_whitespace() || c == '>' {
                        break;
                    }
                    value.push(self.chars.next().unwrap());
                }
                decode_entities(&value)
            }
        }
    }

    fn read_name(&mut self) -> String {
        let mut name = String::new();
        while let Some(&c) = self.chars.peek() {
            if c.is_ascii_alphanumeric() || c == '-' || c == ':' || c == '_' {
                name.push(c.to_ascii_lowercase());
                self.chars.next();
            } else {
                break;
            }
        }
        name
    }

    fn skip_whitespace(&mut self) {
        while self.chars.peek().map_or(false, |c| c.is_whitespace()) {
            self.chars.next();
        }
    }

    fn skip_until(&mut self, target: char) {
        while let Some(c) = self.chars.next() {
            if c == target {
                break;
            }
        }
    }

    fn starts_with(&mut self, prefix: &str) -> bool {
        let mut it = self.chars.clone();
        prefix.chars().all(|p| it.next() == Some(p))
    }

    fn starts_with_case_insensitive(&mut self, prefix: &str) -> bool {
        let mut it = self.chars.clone();
        prefix
            .chars()
            .all(|p| it.next().map_or(false, |c| c.eq_ignore_ascii_case(&p)))
    }
}

/// Decode the entities that show up everywhere: &amp; &lt; &gt; &quot; &apos;
/// &nbsp; and numeric ones like &#65; / &#x41;. Unknown ones stay as-is.
pub fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        rest = &rest[idx + 1..];
        match rest.find(';') {
            Some(end) if end <= 10 => {
                let entity = &rest[..end];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    _ => entity
                        .strip_prefix('#')
                        .and_then(|num| {
                            if let Some(hex) = num.strip_prefix('x').or(num.strip_prefix('X')) {
                                u32::from_str_radix(hex, 16).ok()
                            } else {
                                num.parse::<u32>().ok()
                            }
                        })
                        .and_then(char::from_u32),
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        rest = &rest[end + 1..];
                    }
                    None => {
                        out.push('&');
                    }
                }
            }
            _ => {
                out.push('&');
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(input: &str) -> Vec<Token> {
        let mut t = Tokenizer::new(input);
        let mut out = Vec::new();
        loop {
            let tok = t.next_token();
            if tok == Token::Eof {
                break;
            }
            out.push(tok);
        }
        out
    }

    #[test]
    fn simple_tags_and_text() {
        assert_eq!(
            tokens("<p>hello</p>"),
            vec![
                Token::StartTag {
                    name: "p".into(),
                    attrs: vec![],
                    self_closing: false
                },
                Token::Text("hello".into()),
                Token::EndTag { name: "p".into() },
            ]
        );
    }

    #[test]
    fn attributes_quoted_unquoted_and_boolean() {
        let toks = tokens(r#"<a href="https://example.com" title='hi' disabled data-n=42>x</a>"#);
        assert_eq!(
            toks[0],
            Token::StartTag {
                name: "a".into(),
                attrs: vec![
                    ("href".into(), "https://example.com".into()),
                    ("title".into(), "hi".into()),
                    ("disabled".into(), "".into()),
                    ("data-n".into(), "42".into()),
                ],
                self_closing: false,
            }
        );
    }

    #[test]
    fn self_closing_and_comment_and_doctype() {
        let toks = tokens("<!DOCTYPE html><!-- hi --><br/>");
        assert_eq!(toks[0], Token::Doctype);
        assert_eq!(toks[1], Token::Comment(" hi ".into()));
        assert_eq!(
            toks[2],
            Token::StartTag {
                name: "br".into(),
                attrs: vec![],
                self_closing: true
            }
        );
    }

    #[test]
    fn tag_names_lowercased() {
        let toks = tokens("<DIV>Hi</DIV>");
        assert_eq!(
            toks[0],
            Token::StartTag {
                name: "div".into(),
                attrs: vec![],
                self_closing: false
            }
        );
        assert_eq!(toks[2], Token::EndTag { name: "div".into() });
    }

    #[test]
    fn entities_in_text() {
        let toks = tokens("a &amp; b &lt;tag&gt; &#65;&#x42;");
        assert_eq!(toks, vec![Token::Text("a & b <tag> AB".into())]);
    }

    #[test]
    fn stray_lt_is_text() {
        let toks = tokens("1 < 2");
        assert_eq!(toks, vec![Token::Text("1 < 2".into())]);
    }

    #[test]
    fn raw_text_stops_at_matching_end_tag() {
        let mut t = Tokenizer::new("if (a < b) { x = '</div>'; }</script>rest");
        let raw = t.read_raw_text_until("script");
        assert_eq!(raw, "if (a < b) { x = '</div>'; }");
        assert_eq!(t.next_token(), Token::EndTag { name: "script".into() });
    }

    #[test]
    fn raw_text_without_closing_tag_runs_to_eof() {
        let mut t = Tokenizer::new("never closed");
        assert_eq!(t.read_raw_text_until("script"), "never closed");
        assert_eq!(t.next_token(), Token::Eof);
    }
}
