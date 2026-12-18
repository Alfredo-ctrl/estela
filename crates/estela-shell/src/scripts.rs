//! Run a page's `<script>` blocks: inline ones and external `src` files,
//! in document order, sharing one interpreter the way a browser shares
//! one global scope across a page's scripts. Scripts also get timers
//! (`setTimeout` and friends); the queue they fill comes back in
//! `PageScripts` so the shell can fire callbacks as time passes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use estela_dom::Document;
use estela_html::{parse, Node};
use estela_js::{host_method, HostObject, HostValue, Interpreter, TimerQueue, Value};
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

/// What a page's scripts left behind: one result per script, plus the
/// timers they scheduled. Timers only run when the shell asks —
/// `fire_due` from the window event loop, `drain` for screenshots —
/// never inside the script that scheduled them, like a browser.
pub struct PageScripts {
    pub results: Vec<Result<Value, String>>,
    queue: Rc<RefCell<TimerQueue>>,
    started: Instant,
    nesting: Rc<Cell<u32>>,
}

impl PageScripts {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    #[cfg(test)]
    pub fn has_timers(&self) -> bool {
        !self.queue.borrow().is_empty()
    }

    /// When the next timer fires, for the event loop to wait until.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.queue
            .borrow()
            .next_deadline()
            .map(|ms| self.started + Duration::from_millis(ms))
    }

    /// Fire every timer that is due right now. A throwing callback is
    /// reported and the rest still run. Returns the errors.
    pub fn fire_due(&mut self) -> Vec<String> {
        self.fire_due_counted(10_000).1
    }

    fn fire_due_counted(&mut self, max_callbacks: usize) -> (usize, Vec<String>) {
        let mut fired = 0;
        let mut errors = Vec::new();
        while fired < max_callbacks {
            let Some(due) = self.queue.borrow_mut().pop_due(self.now_ms()) else {
                break;
            };
            fired += 1;
            // los timers que este callback agende cuentan un nivel
            // mas de anidamiento, para el clamp de 4ms de la cola
            self.nesting.set(due.nesting + 1);
            let mut interpreter = Interpreter::new();
            if let Err(err) = interpreter.call_value(due.callback, due.args, Value::Undefined) {
                errors.push(err);
            }
            self.nesting.set(0);
        }
        (fired, errors)
    }

    /// Wait for timers and fire them, up to `budget` of wall time and
    /// `max_callbacks` callbacks — how a screenshot lets a page settle
    /// without an interval keeping it waiting forever. Timers past
    /// the budget stay pending.
    pub fn drain(&mut self, budget: Duration, max_callbacks: usize) -> Vec<String> {
        let end = Instant::now() + budget;
        let mut fired = 0;
        let mut errors = Vec::new();
        loop {
            let (count, mut errs) = self.fire_due_counted(max_callbacks - fired);
            fired += count;
            errors.append(&mut errs);
            if fired >= max_callbacks {
                break;
            }
            match self.next_deadline() {
                Some(deadline) if deadline <= end => {
                    std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
                }
                _ => break,
            }
        }
        errors
    }
}

/// The host object behind the timer globals. It only exists so the
/// interpreter has somewhere to send `setTimeout(...)` calls; scripts
/// never see the object itself.
struct TimerHost {
    queue: Rc<RefCell<TimerQueue>>,
    started: Instant,
    nesting: Rc<Cell<u32>>,
}

impl HostObject for TimerHost {
    fn get(&self, _this: &Value, _key: &str) -> Option<Value> {
        None
    }

    fn call(&self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let repeat = match name {
            "setTimeout" => false,
            "setInterval" => true,
            "clearTimeout" | "clearInterval" => {
                let id = args.first().map(|value| value.to_number()).unwrap_or(0.0);
                if id.is_finite() && id > 0.0 {
                    self.queue.borrow_mut().clear(id as u32);
                }
                return Some(Ok(Value::Undefined));
            }
            _ => return None,
        };
        let Some(callback) = args.first().filter(|value| value.is_callable()) else {
            return Some(Err(format!("TypeError: {name} needs a function")));
        };
        let delay = args.get(1).map(|value| value.to_number()).unwrap_or(0.0);
        let extra: Vec<Value> = args.iter().skip(2).cloned().collect();
        let id = self.queue.borrow_mut().schedule(
            callback.clone(),
            delay,
            repeat,
            extra,
            self.started.elapsed().as_millis() as u64,
            self.nesting.get(),
        );
        Some(Ok(Value::Number(id as f64)))
    }
}

/// Run every script in order in one interpreter, so a later script sees
/// what an earlier one declared. `document` (and `window.document`) is
/// the live page: changes scripts make are what renders afterwards.
/// Each script gets its own result: one that throws does not stop the
/// ones after it, same as a browser. Timers scheduled along the way
/// come back pending in `PageScripts`.
pub fn run_scripts(sources: &[String], document: &Document) -> PageScripts {
    let started = Instant::now();
    let queue = Rc::new(RefCell::new(TimerQueue::new()));
    let nesting = Rc::new(Cell::new(0));
    let host = Value::Host(HostValue::new(TimerHost {
        queue: queue.clone(),
        started,
        nesting: nesting.clone(),
    }));
    let timers: Vec<(&'static str, Value)> = [
        "setTimeout",
        "setInterval",
        "clearTimeout",
        "clearInterval",
    ]
    .into_iter()
    .map(|name| (name, host_method(name, &host)))
    .collect();

    let mut interpreter = Interpreter::new();
    interpreter.define_global("document", document.js_document());
    let window = document.js_window();
    // window.setTimeout es el mismo timer que el global, como siempre
    if let Value::Object(props) = &window {
        let mut props = props.borrow_mut();
        for (name, timer) in &timers {
            props.push((name.to_string(), timer.clone()));
        }
    }
    interpreter.define_global("window", window);
    for (name, timer) in timers {
        interpreter.define_global(name, timer);
    }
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
    PageScripts {
        results,
        queue,
        started,
        nesting,
    }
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
            .results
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
            .results
            .into_iter()
            .map(|r| r.unwrap().to_js_string())
            .collect();
        assert_eq!(results, vec!["undefined", "42"]);
    }

    #[test]
    fn scripts_change_the_page_that_renders() {
        let html = "<h1 id=\"titulo\">antes</h1>            <script>document.getElementById('titulo').textContent = 'despues';</script>            <script>document.title = 'Listo';</script>";
        let document = Document::from_html(html);
        let results = run_scripts(&inline(html), &document).results;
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
        let results = run_scripts(&inline(html), &document).results;
        assert!(results.iter().all(|result| result.is_ok()));
        assert!(document.to_html().contains(">listo</h1>"));
        assert_eq!(document.title(), "Cargado");
    }

    #[test]
    fn timeout_runs_after_the_scripts_not_inside_them() {
        let html = "<p id=\"orden\"></p><script>\
            let orden = document.getElementById('orden');\
            orden.textContent = 'a';\
            setTimeout(function() { orden.textContent = orden.textContent + 'c'; }, 0);\
            orden.textContent = orden.textContent + 'b';</script>";
        let document = Document::from_html(html);
        let mut page = run_scripts(&inline(html), &document);
        assert!(page.results.iter().all(|result| result.is_ok()));
        assert!(document.to_html().contains(">ab</p>"));
        assert!(page.has_timers());
        assert!(page.drain(Duration::from_millis(200), 10).is_empty());
        assert!(document.to_html().contains(">abc</p>"));
        assert!(!page.has_timers());
    }

    #[test]
    fn clear_timeout_stops_the_callback() {
        let html = "<p id=\"x\">antes</p><script>\
            let id = setTimeout(function() {\
              document.getElementById('x').textContent = 'despues'; }, 0);\
            clearTimeout(id);</script>";
        let document = Document::from_html(html);
        let mut page = run_scripts(&inline(html), &document);
        assert!(page.drain(Duration::from_millis(100), 10).is_empty());
        assert!(document.to_html().contains(">antes</p>"));
    }

    #[test]
    fn interval_repeats_until_it_clears_itself() {
        let html = "<p id=\"cuenta\">0</p><script>\
            let cuenta = document.getElementById('cuenta');\
            let veces = 0;\
            let id = setInterval(function() {\
              veces = veces + 1;\
              cuenta.textContent = '' + veces;\
              if (veces === 3) { clearInterval(id); }\
            }, 5);</script>";
        let document = Document::from_html(html);
        let mut page = run_scripts(&inline(html), &document);
        assert!(page.drain(Duration::from_millis(500), 100).is_empty());
        assert!(document.to_html().contains(">3</p>"));
        assert!(!page.has_timers());
    }

    #[test]
    fn timer_args_and_window_timers_work() {
        let html = "<p id=\"x\"></p><script>\
            window.setTimeout(function(nombre, n) {\
              document.getElementById('x').textContent = nombre + ' ' + n;\
            }, 0, 'estela', 42);</script>";
        let document = Document::from_html(html);
        let mut page = run_scripts(&inline(html), &document);
        assert!(page.results.iter().all(|result| result.is_ok()));
        assert!(page.drain(Duration::from_millis(200), 10).is_empty());
        assert!(document.to_html().contains(">estela 42</p>"));
    }

    #[test]
    fn a_timer_without_a_function_is_a_type_error() {
        let results = values("<script>setTimeout('alert(1)', 0);</script>");
        assert!(results[0].contains("needs a function"), "got {}", results[0]);
    }

    #[test]
    fn a_throwing_timer_does_not_stop_the_next() {
        let html = "<p id=\"x\">antes</p><script>\
            setTimeout(function() { nope + 1; }, 0);\
            setTimeout(function() {\
              document.getElementById('x').textContent = 'despues'; }, 0);</script>";
        let document = Document::from_html(html);
        let mut page = run_scripts(&inline(html), &document);
        let errors = page.drain(Duration::from_millis(200), 10);
        assert_eq!(errors.len(), 1);
        assert!(document.to_html().contains(">despues</p>"));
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
