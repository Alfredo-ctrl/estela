//! The cascade: which declarations win for an element.
//!
//! Rules are ordered by specificity, then by position in the stylesheet:
//! higher specificity wins, and on a tie the later rule wins.

use std::collections::HashMap;

use estela_html::Element;

use crate::parser::Stylesheet;
use crate::value::Value;

/// The winning declarations for one element, as specified values
/// (no inheritance or defaults yet — that comes with layout).
pub fn computed_style(element: &Element, sheet: &Stylesheet) -> HashMap<String, Value> {
    let mut matches: Vec<((usize, usize, usize), usize, &crate::parser::Declaration)> = Vec::new();
    for (rule_index, rule) in sheet.rules.iter().enumerate() {
        for selector in &rule.selectors {
            if selector.matches(element) {
                for decl in &rule.declarations {
                    matches.push((selector.specificity(), rule_index, decl));
                }
            }
        }
    }
    // Lowest first, so later (winning) writes overwrite earlier ones.
    matches.sort_by_key(|(spec, index, _)| (*spec, *index));
    let mut out = HashMap::new();
    for (_, _, decl) in matches {
        out.insert(decl.property.clone(), decl.value.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_stylesheet;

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
    fn id_beats_class_beats_tag() {
        let sheet =
            parse_stylesheet("p { color: red; } .note { color: green; } #main { color: blue; }");
        let style = computed_style(&el("p", "main", "note"), &sheet);
        assert_eq!(style["color"], Value::Keyword("blue".into()));
    }

    #[test]
    fn later_rule_wins_on_a_tie() {
        let sheet = parse_stylesheet("p { color: red; } p { color: blue; }");
        let style = computed_style(&el("p", "", ""), &sheet);
        assert_eq!(style["color"], Value::Keyword("blue".into()));
    }

    #[test]
    fn unrelated_properties_merge() {
        let sheet = parse_stylesheet("p { color: red; } .note { font-size: 20px; }");
        let style = computed_style(&el("p", "", "note"), &sheet);
        assert_eq!(style.len(), 2);
        assert_eq!(
            style["font-size"],
            Value::Length(20.0, crate::value::LengthUnit::Px)
        );
    }

    #[test]
    fn no_match_means_empty_style() {
        let sheet = parse_stylesheet("div { color: red; }");
        assert!(computed_style(&el("p", "", ""), &sheet).is_empty());
    }
}
