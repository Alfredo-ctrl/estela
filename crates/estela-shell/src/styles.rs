//! Pull the CSS out of a page: `<style>` blocks and external `<link>`
//! stylesheets, joined in document order so the cascade sees them the
//! way the page wrote them.

use estela_html::{parse, Node};
use estela_net::url::Scheme;
use estela_net::Url;

/// Inline `<style>` text plus every external stylesheet the page links to,
/// in document order. `fetch_css` gets the resolved stylesheet url and
/// returns its text, or None when it could not be loaded — a missing
/// stylesheet never stops the page from rendering.
pub fn collect_styles<F>(html: &str, base: Option<&Url>, fetch_css: &mut F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let dom = parse(html);
    let mut css = String::new();
    collect(&dom, base, fetch_css, &mut css);
    css
}

fn collect<F>(node: &Node, base: Option<&Url>, fetch_css: &mut F, css: &mut String)
where
    F: FnMut(&str) -> Option<String>,
{
    match node.tag_name() {
        Some("style") => {
            css.push_str(&node.text_content());
            css.push('\n');
            return;
        }
        Some("link") => {
            if let Some(href) = stylesheet_href(node) {
                if let Some(url) = resolve_href(base, href) {
                    if let Some(text) = fetch_css(&url) {
                        css.push_str(&text);
                        css.push('\n');
                    }
                }
            }
            return;
        }
        _ => {}
    }
    for child in node.children() {
        collect(child, base, fetch_css, css);
    }
}

// The href of a link that is really a stylesheet for the screen, if any.
// Alternate stylesheets and print-only ones stay out.
fn stylesheet_href<'a>(node: &'a Node) -> Option<&'a str> {
    let rel = node.get_attribute("rel")?;
    let mut is_stylesheet = false;
    for token in rel.split_whitespace() {
        if token.eq_ignore_ascii_case("stylesheet") {
            is_stylesheet = true;
        }
        if token.eq_ignore_ascii_case("alternate") {
            return None;
        }
    }
    if !is_stylesheet {
        return None;
    }
    if let Some(media) = node.get_attribute("media") {
        let for_screen = media.split(',').any(|part| {
            let kind = part.split_whitespace().next().unwrap_or("");
            kind.eq_ignore_ascii_case("all") || kind.eq_ignore_ascii_case("screen")
        });
        if !for_screen {
            return None;
        }
    }
    let href = node.get_attribute("href")?.trim();
    if href.is_empty() {
        None
    } else {
        Some(href)
    }
}

// Turn an href into a fetchable url: absolute as-is, `//host/path` keeps
// the page scheme, anything else resolves against the page url. Shared
// with scripts.rs, which resolves `src` the same way.
pub(crate) fn resolve_href(base: Option<&Url>, href: &str) -> Option<String> {
    if href.contains("://") {
        return Some(href.to_string());
    }
    let base = base?;
    if let Some(rest) = href.strip_prefix("//") {
        let scheme = match base.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
        };
        return Some(format!("{scheme}://{rest}"));
    }
    base.resolve(href).ok().map(|url| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Inline styles only, no fetching.
    fn extract_styles(html: &str) -> String {
        collect_styles(html, None, &mut |_| None)
    }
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

    fn fake_fetch(map: &[(&str, &str)]) -> impl FnMut(&str) -> Option<String> {
        let owned: Vec<(String, String)> = map
            .iter()
            .map(|(url, css)| (url.to_string(), css.to_string()))
            .collect();
        move |url| {
            owned
                .iter()
                .find(|(known, _)| known == url)
                .map(|(_, css)| css.clone())
        }
    }

    #[test]
    fn linked_stylesheet_is_fetched_and_joined() {
        let html = "<html><head><link rel=\"stylesheet\" href=\"main.css\"></head></html>";
        let base = Url::parse("http://example.com/blog/post.html").unwrap();
        let mut fetch = fake_fetch(&[("http://example.com/blog/main.css", "p { color: red; }")]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "p { color: red; }\n"
        );
    }

    #[test]
    fn style_and_link_keep_document_order() {
        let html = "<html><head><style>h1 { color: blue; }</style>\
            <link rel=\"stylesheet\" href=\"/late.css\">\
            <style>p { color: green; }</style></head></html>";
        let base = Url::parse("https://example.com/a/b.html").unwrap();
        let mut fetch = fake_fetch(&[("https://example.com/late.css", "h1 { color: red; }")]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "h1 { color: blue; }\nh1 { color: red; }\np { color: green; }\n"
        );
    }

    #[test]
    fn only_real_stylesheet_links_count() {
        let html = "<html><head>\
            <link rel=\"icon\" href=\"favicon.ico\">\
            <link rel=\"alternate stylesheet\" href=\"alt.css\">\
            <link rel=\"stylesheet\" media=\"print\" href=\"print.css\">\
            <link rel=\"StyleSheet\" href=\"real.css\">\
            <link rel=\"stylesheet\">\
            </head></html>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[
            ("http://example.com/alt.css", "a { color: red; }"),
            ("http://example.com/print.css", "p { color: red; }"),
            ("http://example.com/real.css", "h1 { color: blue; }"),
        ]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "h1 { color: blue; }\n"
        );
    }

    #[test]
    fn screen_and_all_media_count() {
        let html = "<html><head>\
            <link rel=\"stylesheet\" media=\"screen\" href=\"a.css\">\
            <link rel=\"stylesheet\" media=\"print, all\" href=\"b.css\">\
            </head></html>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[
            ("http://example.com/a.css", "a { color: red; }"),
            ("http://example.com/b.css", "b { color: red; }"),
        ]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "a { color: red; }\nb { color: red; }\n"
        );
    }

    #[test]
    fn protocol_relative_href_keeps_the_page_scheme() {
        let html = "<link rel=\"stylesheet\" href=\"//cdn.example.com/x.css\">";
        let base = Url::parse("https://example.com/").unwrap();
        let mut fetch = fake_fetch(&[("https://cdn.example.com/x.css", "x { color: red; }")]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "x { color: red; }\n"
        );
    }

    #[test]
    fn a_stylesheet_that_fails_to_load_is_skipped() {
        let html = "<html><head><link rel=\"stylesheet\" href=\"gone.css\">\
            <style>p { color: green; }</style></head></html>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[]);
        assert_eq!(
            collect_styles(html, Some(&base), &mut fetch),
            "p { color: green; }\n"
        );
    }

    #[test]
    fn linked_styles_actually_paint_the_page() {
        let html = "<html><head><link rel=\"stylesheet\" href=\"main.css\"></head>\
            <body><h1>hi</h1></body></html>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[("http://example.com/main.css", "h1 { color: blue; }")]);
        let css = collect_styles(html, Some(&base), &mut fetch);
        let canvas = render(html, &css, 40, 40);
        assert_eq!(canvas.pixel(4, 10), Some(Color::rgb(0, 0, 255)));
    }
}
