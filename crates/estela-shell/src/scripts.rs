//! Run a page's `<script>` blocks: inline ones and external `src` files,
//! in document order, sharing one interpreter the way a browser shares
//! one global scope across a page's scripts.

use estela_dom::Document;
use estela_html::{parse, Node};
use estela_js::{Interpreter, Value};
use estela_net::Url;

use crate::styles::resolve_href;

/// The source of every script the page would run, in document order.
/// `fetch_js` gets the resolved `src` url and returns its text, or None
/// when it could not be loaded — a missing script never stops the page.
pub fn collect_scripts<F>(html: &str, base: Option<&Url>, fetch_js: &mut F) -> Vec<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let dom = parse(html);
    let mut scripts = Vec::new();
    collect(&dom, base, fetch_js, &mut scripts);
    scripts
}

fn collect<F>(node: &Node, base: Option<&Url>, fetch_js: &mut F, scripts: &mut Vec<String>)
where
    F: FnMut(&str) -> Option<String>,
{
    if node.tag_name() == Some("script") {
        if let Some(source) = script_source(node, base, fetch_js) {
            if !source.trim().is_empty() {
                scripts.push(source);
            }
        }
        return;
    }
    for child in node.children() {
        collect(child, base, fetch_js, scripts);
    }
}

// One script's source: the fetched file when it has a src (the inline
// body is ignored then, like in a real browser), else its own text.
// Data blocks (type="application/json" and friends) are not code, and
// module scripts wait until the parser knows import/export.
fn script_source<F>(node: &Node, base: Option<&Url>, fetch_js: &mut F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    if let Some(kind) = node.get_attribute("type") {
        let kind = kind.trim().to_ascii_lowercase();
        let runnable = kind.is_empty()
            || kind == "text/javascript"
            || kind == "application/javascript"
            || kind == "text/ecmascript"
            || kind == "application/ecmascript";
        if !runnable {
            return None;
        }
    }
    match node.get_attribute("src").map(str::trim) {
        Some(src) if !src.is_empty() => {
            let url = resolve_href(base, src)?;
            fetch_js(&url)
        }
        _ => Some(node.text_content()),
    }
}

/// Run every script in order in one interpreter, so a later script sees
/// what an earlier one declared. `document` (and `window.document`) is
/// the live page: changes scripts make are what renders afterwards.
/// Each script gets its own result: one that throws does not stop the
/// ones after it, same as a browser.
pub fn run_scripts(sources: &[String], document: &Document) -> Vec<Result<Value, String>> {
    let mut interpreter = Interpreter::new();
    interpreter.define_global("document", document.js_document());
    interpreter.define_global("window", document.js_window());
    let mut results: Vec<Result<Value, String>> = sources
        .iter()
        .map(|source| {
            let program = estela_js::parse(source)?;
            interpreter.run(&program)
        })
        .collect();
    // ya corrieron los scripts: la pagina avisa que esta lista, en
    // el orden de un navegador. Lo que los listeners cambien es lo
    // que se renderiza, igual que con los scripts.
    for kind in ["DOMContentLoaded", "load"] {
        for err in document.dispatch_event(kind, true) {
            results.push(Err(err));
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(html: &str) -> Vec<String> {
        collect_scripts(html, None, &mut |_| None)
    }

    fn values(html: &str) -> Vec<String> {
        let document = Document::from_html(html);
        run_scripts(&inline(html), &document)
            .into_iter()
            .map(|result| match result {
                Ok(value) => value.to_js_string(),
                Err(err) => err,
            })
            .collect()
    }

    #[test]
    fn page_without_scripts_has_none() {
        assert!(inline("<html><body><p>hi</p></body></html>").is_empty());
    }

    #[test]
    fn inline_scripts_come_out_in_order() {
        let html = "<script>let a = 1;</script><p>x</p><script>a + 1;</script>";
        assert_eq!(inline(html), vec!["let a = 1;", "a + 1;"]);
    }

    #[test]
    fn later_scripts_see_earlier_globals() {
        let html = "<script>let total = 40;</script><script>total + 2;</script>";
        assert_eq!(values(html), vec!["undefined", "42"]);
    }

    #[test]
    fn a_script_that_throws_does_not_stop_the_next() {
        let html = "<script>nope + 1;</script><script>2 + 3;</script>";
        let results = values(html);
        assert!(results[0].contains("nope"), "got {}", results[0]);
        assert_eq!(results[1], "5");
    }

    #[test]
    fn a_script_that_does_not_parse_does_not_stop_the_next() {
        let html = "<script>let = ;</script><script>'ok';</script>";
        let results = values(html);
        assert!(!results[0].is_empty() && results[0] != "ok");
        assert_eq!(results[1], "ok");
    }

    #[test]
    fn data_blocks_and_modules_are_not_run() {
        let html = "<script type=\"application/json\">{\"a\": 1}</script>\
            <script type=\"module\">let a = 1;</script>\
            <script type=\"text/javascript\">7;</script>";
        assert_eq!(values(html), vec!["7"]);
    }

    #[test]
    fn empty_scripts_are_skipped() {
        assert!(inline("<script>   </script><script></script>").is_empty());
    }

    fn fake_fetch(map: &[(&str, &str)]) -> impl FnMut(&str) -> Option<String> {
        let owned: Vec<(String, String)> = map
            .iter()
            .map(|(url, js)| (url.to_string(), js.to_string()))
            .collect();
        move |url| {
            owned
                .iter()
                .find(|(known, _)| known == url)
                .map(|(_, js)| js.clone())
        }
    }

    #[test]
    fn external_script_is_fetched_and_run() {
        let html = "<script src=\"app.js\"></script><script>answer;</script>";
        let base = Url::parse("http://example.com/blog/post.html").unwrap();
        let mut fetch = fake_fetch(&[("http://example.com/blog/app.js", "let answer = 42;")]);
        let sources = collect_scripts(html, Some(&base), &mut fetch);
        let document = Document::from_html(html);
        let results: Vec<String> = run_scripts(&sources, &document)
            .into_iter()
            .map(|r| r.unwrap().to_js_string())
            .collect();
        assert_eq!(results, vec!["undefined", "42"]);
    }

    #[test]
    fn scripts_change_the_page_that_renders() {
        let html = "<h1 id=\"titulo\">antes</h1>            <script>document.getElementById('titulo').textContent = 'despues';</script>            <script>document.title = 'Listo';</script>";
        let document = Document::from_html(html);
        let results = run_scripts(&inline(html), &document);
        assert!(results.iter().all(|result| result.is_ok()));
        assert!(document.to_html().contains(">despues</h1>"));
        assert_eq!(document.title(), "Listo");
    }

    #[test]
    fn dom_content_loaded_fires_after_scripts() {
        let html = "<h1 id=\"titulo\">antes</h1>\
            <script>document.addEventListener('DOMContentLoaded', function() { \
              document.getElementById('titulo').textContent = 'listo'; });</script>\
            <script>document.addEventListener('load', function() { \
              document.title = 'Cargado'; });</script>";
        let document = Document::from_html(html);
        let results = run_scripts(&inline(html), &document);
        assert!(results.iter().all(|result| result.is_ok()));
        assert!(document.to_html().contains(">listo</h1>"));
        assert_eq!(document.title(), "Cargado");
    }

    #[test]
    fn src_ignores_the_inline_body() {
        let html = "<script src=\"app.js\">let ignored = 1;</script>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[("http://example.com/app.js", "let real = 2;")]);
        assert_eq!(
            collect_scripts(html, Some(&base), &mut fetch),
            vec!["let real = 2;"]
        );
    }

    #[test]
    fn a_script_that_fails_to_load_is_skipped() {
        let html = "<script src=\"gone.js\"></script><script>1 + 1;</script>";
        let base = Url::parse("http://example.com/").unwrap();
        let mut fetch = fake_fetch(&[]);
        let sources = collect_scripts(html, Some(&base), &mut fetch);
        assert_eq!(sources, vec!["1 + 1;"]);
    }
}
