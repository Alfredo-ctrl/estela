//! Pull the CSS out of a page: the text inside every `<style>` element,
//! joined in document order. External stylesheets (`<link>`) come later.

use estela_html::parse;

/// All the inline CSS in a page, in the order the `<style>` elements appear.
pub fn extract_styles(html: &str) -> String {
    let dom = parse(html);
    let mut css = String::new();
    for style in dom.find_all("style") {
        css.push_str(&style.text_content());
        css.push('\n');
    }
    css
}

#[cfg(test)]
mod tests {
    use super::*;
    use estela_paint::render;
    use estela_paint::Color;

    #[test]
    fn page_without_style_has_no_css() {
        assert_eq!(extract_styles("<html><body><p>hi</p></body></html>"), "");
    }

    #[test]
    fn one_style_block_comes_out_whole() {
        let html = "<html><head><style>h1 { color: blue; }</style></head><body></body></html>";
        assert_eq!(extract_styles(html), "h1 { color: blue; }\n");
    }

    #[test]
    fn several_style_blocks_join_in_order() {
        let html = "<html><head><style>h1 { color: blue; }</style></head>\
            <body><style>p { color: red; }</style></body></html>";
        assert_eq!(
            extract_styles(html),
            "h1 { color: blue; }\np { color: red; }\n"
        );
    }

    #[test]
    fn style_in_body_counts_too() {
        let html = "<html><body><style>.card { color: red; }</style></body></html>";
        assert_eq!(extract_styles(html), ".card { color: red; }\n");
    }

    #[test]
    fn style_attributes_dont_matter() {
        let html = "<html><head><style type=\"text/css\">p { color: red; }</style></head></html>";
        assert_eq!(extract_styles(html), "p { color: red; }\n");
    }

    #[test]
    fn braces_and_quotes_inside_style_survive() {
        let html = "<html><head><style>a::after { content: \"{x}\"; }</style></head></html>";
        assert_eq!(extract_styles(html), "a::after { content: \"{x}\"; }\n");
    }

    #[test]
    fn extracted_styles_actually_paint_the_page() {
        let html = "<html><head><style>h1 { color: blue; }</style></head>\
            <body><h1>hi</h1></body></html>";
        let css = extract_styles(html);
        let canvas = render(html, &css, 40, 40);
        assert_eq!(canvas.pixel(4, 10), Some(Color::rgb(0, 0, 255)));
    }
}
