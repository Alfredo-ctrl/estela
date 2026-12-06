//! Colors: RGB triples, plus the CSS names we know so far.

use estela_css::Value;

/// One color, three channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
    };
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };

    pub fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b }
    }

    /// As one u32 in 0x00RRGGBB — the layout the window buffer wants.
    pub fn as_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }

    pub fn from_u32(pixel: u32) -> Color {
        Color {
            r: ((pixel >> 16) & 0xff) as u8,
            g: ((pixel >> 8) & 0xff) as u8,
            b: (pixel & 0xff) as u8,
        }
    }

    /// A CSS value as a color, when it is one (`#ff0000`, `rgb(...)`, `red`).
    pub fn from_value(value: &Value) -> Option<Color> {
        match value {
            Value::Color(r, g, b) => Some(Color::rgb(*r, *g, *b)),
            Value::Keyword(name) => named_color(name),
            _ => None,
        }
    }
}

/// The basic CSS color names. Unknown names stay unknown (no guessing).
fn named_color(name: &str) -> Option<Color> {
    let (r, g, b) = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "pink" => (255, 192, 203),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "maroon" => (128, 0, 0),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "olive" => (128, 128, 0),
        "aqua" | "cyan" => (0, 255, 255),
        "fuchsia" | "magenta" => (255, 0, 255),
        _ => return None,
    };
    Some(Color::rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_rgb_values_become_colors() {
        assert_eq!(
            Color::from_value(&Value::parse("#ff0000")),
            Some(Color::rgb(255, 0, 0))
        );
        assert_eq!(
            Color::from_value(&Value::parse("rgb(10, 20, 30)")),
            Some(Color::rgb(10, 20, 30))
        );
    }

    #[test]
    fn named_colors_resolve() {
        assert_eq!(
            Color::from_value(&Value::parse("red")),
            Some(Color::rgb(255, 0, 0))
        );
        assert_eq!(
            Color::from_value(&Value::parse("navy")),
            Some(Color::rgb(0, 0, 128))
        );
    }

    #[test]
    fn unknown_names_and_lengths_are_not_colors() {
        assert_eq!(Color::from_value(&Value::parse("blurple")), None);
        assert_eq!(Color::from_value(&Value::parse("12px")), None);
    }

    #[test]
    fn u32_round_trips() {
        let color = Color::rgb(12, 34, 56);
        assert_eq!(Color::from_u32(color.as_u32()), color);
    }
}
