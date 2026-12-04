//! Simple selectors: type, `#id`, `.class` and `*`, combined in one compound.
//!
//! No combinators yet (no `div p`, no `>`): matching is against a single element.
//! Specificity is the usual (ids, classes, tags) triple.

use estela_html::Element;

/// One compound selector, e.g. `div.card#main`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Selector {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
}

impl Selector {
    /// Parse one compound selector. Returns `None` if it's empty or has
    /// characters we don't support yet (combinators, attributes, `:pseudo`).
    pub fn parse(input: &str) -> Option<Selector> {
        let text = input.trim();
        if text.is_empty() {
            return None;
        }
        let mut sel = Selector::default();
        let mut chars = text.chars().peekable();
        // Optional type selector or `*` at the start.
        if matches!(chars.peek(), Some(&c) if c.is_ascii_alphabetic() || c == '*') {
            let mut tag = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_alphanumeric() || c == '-' || c == '*' {
                    tag.push(c);
                    chars.next();
                } else {
                    break;
                }
            }
            if tag != "*" {
                sel.tag = Some(tag.to_ascii_lowercase());
            }
        }
        while let Some(&c) = chars.peek() {
            match c {
                '#' | '.' => {
                    let is_id = c == '#';
                    chars.next();
                    let mut name = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            name.push(c);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    if name.is_empty() {
                        return None;
                    }
                    if is_id {
                        if sel.id.is_some() {
                            return None; // two ids in one selector: not valid
                        }
                        sel.id = Some(name);
                    } else {
                        sel.classes.push(name);
                    }
                }
                _ => return None,
            }
        }
        Some(sel)
    }

    /// Specificity as (ids, classes, tags), for comparing selectors.
    pub fn specificity(&self) -> (usize, usize, usize) {
        (
            if self.id.is_some() { 1 } else { 0 },
            self.classes.len(),
            if self.tag.is_some() { 1 } else { 0 },
        )
    }

    /// True if this selector matches the element.
    pub fn matches(&self, element: &Element) -> bool {
        if let Some(tag) = &self.tag {
            if element.tag != *tag {
                return false;
            }
        }
        if let Some(id) = &self.id {
            if element.get_attribute("id") != Some(id.as_str()) {
                return false;
            }
        }
        self.classes.iter().all(|c| element.has_class(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(tag: &str, id: &str, class: &str) -> Element {
        let mut attrs = vec![];
        if !id.is_empty() {
            attrs.push(("id".to_string(), id.to_string()));
        }
        if !class.is_empty() {
            attrs.push(("class".to_string(), class.to_string()));
        }
        Element {
            tag: tag.to_string(),
            attributes: attrs,
            children: vec![],
        }
    }

    #[test]
    fn universal_matches_anything() {
        let sel = Selector::parse("*").unwrap();
        assert!(sel.matches(&el("div", "", "")));
        assert_eq!(sel.specificity(), (0, 0, 0));
    }

    #[test]
    fn compound_selector_needs_all_parts() {
        let sel = Selector::parse("div.card#main").unwrap();
        assert!(sel.matches(&el("div", "main", "card big")));
        assert!(!sel.matches(&el("div", "main", "other")));
        assert!(!sel.matches(&el("p", "main", "card")));
        assert!(!sel.matches(&el("div", "other", "card")));
    }

    #[test]
    fn specificity_id_beats_class_beats_tag() {
        let by_id = Selector::parse("#main").unwrap();
        let by_class = Selector::parse(".card").unwrap();
        let by_tag = Selector::parse("div").unwrap();
        assert!(by_id.specificity() > by_class.specificity());
        assert!(by_class.specificity() > by_tag.specificity());
    }

    #[test]
    fn combinators_are_rejected_for_now() {
        assert!(Selector::parse("div p").is_none());
        assert!(Selector::parse("a:hover").is_none());
        assert!(Selector::parse("").is_none());
    }
}
