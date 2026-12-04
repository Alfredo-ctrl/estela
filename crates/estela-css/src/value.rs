//! CSS values: lengths, percentages, colors and keywords.
//!
//! Anything that doesn't fit a typed form is kept as `Raw`, so the parser
//! never drops a declaration it doesn't understand yet.

/// Length units we understand so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthUnit {
    Px,
    Em,
    Rem,
    Pt,
}

impl LengthUnit {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "px" => Some(LengthUnit::Px),
            "em" => Some(LengthUnit::Em),
            "rem" => Some(LengthUnit::Rem),
            "pt" => Some(LengthUnit::Pt),
            _ => None,
        }
    }
}

/// One CSS value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Keyword(String),
    Length(f32, LengthUnit),
    Percentage(f32),
    Color(u8, u8, u8),
    /// Shorthands and anything not typed yet (`1px solid red`, `url(...)`...).
    Raw(String),
}

impl Value {
    /// Parse a single value. Never fails: unknown shapes become `Raw`.
    pub fn parse(input: &str) -> Value {
        let text = input.trim();
        if text.is_empty() {
            return Value::Raw(String::new());
        }
        if let Some(color) = parse_hex_color(text) {
            return color;
        }
        if let Some(color) = parse_rgb(text) {
            return color;
        }
        if let Some(value) = parse_length_or_percentage(text) {
            return value;
        }
        // Single word: a keyword. Anything with spaces is a shorthand for now.
        if text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            return Value::Keyword(text.to_ascii_lowercase());
        }
        Value::Raw(text.to_string())
    }
}

fn parse_hex_color(text: &str) -> Option<Value> {
    let hex = text.strip_prefix('#')?;
    let (r, g, b) = match hex.len() {
        3 => {
            let mut d = [0u8; 3];
            for (i, b) in hex.bytes().enumerate() {
                d[i] = expand_nibble(b)?;
            }
            (d[0] * 16 + d[0], d[1] * 16 + d[1], d[2] * 16 + d[2])
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b)
        }
        _ => return None,
    };
    Some(Value::Color(r, g, b))
}

fn expand_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_rgb(text: &str) -> Option<Value> {
    let inner = text.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
    if parts.len() != 3 {
        return None;
    }
    let mut channels = [0u8; 3];
    for (i, part) in parts.iter().enumerate() {
        channels[i] = part.parse::<u8>().ok()?;
    }
    Some(Value::Color(channels[0], channels[1], channels[2]))
}

fn parse_length_or_percentage(text: &str) -> Option<Value> {
    if let Some(number) = text.strip_suffix('%') {
        return number.parse::<f32>().ok().map(Value::Percentage);
    }
    // Split leading number from the unit.
    let split = text.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')?;
    let (number, unit) = text.split_at(split);
    if number.is_empty() || unit.is_empty() {
        return None;
    }
    let value: f32 = number.parse().ok()?;
    LengthUnit::from_str(unit).map(|u| Value::Length(value, u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lengths_and_percentages() {
        assert_eq!(Value::parse("16px"), Value::Length(16.0, LengthUnit::Px));
        assert_eq!(Value::parse("1.5em"), Value::Length(1.5, LengthUnit::Em));
        assert_eq!(Value::parse("50%"), Value::Percentage(50.0));
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(Value::parse("#ff0000"), Value::Color(255, 0, 0));
        assert_eq!(Value::parse("#0f0"), Value::Color(0, 255, 0));
    }

    #[test]
    fn parses_rgb_colors() {
        assert_eq!(Value::parse("rgb(10, 20, 30)"), Value::Color(10, 20, 30));
    }

    #[test]
    fn keywords_are_lowercased() {
        assert_eq!(Value::parse("BOLD"), Value::Keyword("bold".into()));
    }

    #[test]
    fn shorthands_stay_raw() {
        assert_eq!(
            Value::parse("1px solid red"),
            Value::Raw("1px solid red".into())
        );
    }
}
