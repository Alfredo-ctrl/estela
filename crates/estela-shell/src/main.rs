//! Estela's desktop shell: a window showing a rendered page.
//!
//! `estela` shows a sample page. `estela <url>` fetches the page and shows
//! that instead. The address bar sits at the top of the window: Ctrl+L
//! focuses it, type a url, Enter loads it, Escape cancels. `estela
//! --screenshot out.ppm [url]` renders to a file instead of opening a
//! window — handy where there is no display. Alt+Left goes back, Alt+Right
//! goes forward. A page's `<script>` blocks run when it loads, inline and
//! external, in document order; script errors go to stderr, like a
//! browser console, and never stop the page from rendering. Scripts
//! get the live `document`: what they change is what renders, and
//! `DOMContentLoaded`/`load` fire once they have all run. Timers
//! (`setTimeout`/`setInterval`) fire from the window event loop as
//! they come due; a screenshot waits a bounded moment for them so
//! the page can settle. Clicking the page hit-tests the layout tree
//! and dispatches `mousedown`/`mouseup`/`click` to the element under
//! the cursor; clicking the bar focuses it.

mod address_bar;
mod navigation;
mod scripts;
mod styles;

use address_bar::AddressBar;
use std::num::NonZeroU32;
use std::sync::Arc;

use estela_css::parse_stylesheet;
use estela_dom::Document;
use estela_html::parse;
use estela_layout::{hit_test, layout};
use estela_net::{fetch, Url};
use estela_paint::{render, Canvas, Color};
use navigation::History;
use scripts::{collect_scripts, run_scripts, PageScripts};
use softbuffer::{Context, Surface};
use styles::collect_styles;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const HTML: &str = r#"<html><head><title>Estela</title></head><body>
<h1>Estela</h1>
<p>A browser built from scratch, one piece at a time.</p>
<div class="card" id="tarjeta"><p id="estado">HTML, CSS and layout are our own code.</p></div>
<script>let pieces = 6;
let clicks = 0;
let estado = document.getElementById('estado');
document.addEventListener('DOMContentLoaded', function() {
  estado.textContent =
    'HTML, CSS, layout, JavaScript and events are our own code. Pieces so far: ' + (pieces + 1) + '. Click this card.';
});
document.getElementById('tarjeta').addEventListener('click', function() {
  clicks = clicks + 1;
  estado.textContent = 'That click reached the page. Clicks so far: ' + clicks + '.';
});
setTimeout(function() {
  if (clicks === 0) {
    estado.textContent = 'Timers work too: this line arrived a second after load. Click this card.';
  }
}, 1000);
</script>
</body></html>"#;

const CSS: &str = r#"body { background-color: #fdfdfd; color: #222222; }
h1 { color: #2563eb; }
.card { background-color: #e0e7ff; border: 2px solid #4338ca; padding: 12px; }"#;

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;
const BAR_HEIGHT: u32 = 36;

// The strip at the top of the window: background, a bottom border, the url
// as word blocks (text is blocks until the font stage), and a cursor block
// while the user is typing.
fn paint_bar(canvas: &mut Canvas, bar: &AddressBar) {
    let bg = if bar.is_editing() {
        Color::WHITE
    } else {
        Color::rgb(238, 238, 238)
    };
    canvas.fill_xy(0.0, 0.0, canvas.width as f32, BAR_HEIGHT as f32, bg);
    canvas.fill_xy(
        0.0,
        BAR_HEIGHT as f32 - 1.0,
        canvas.width as f32,
        1.0,
        Color::rgb(204, 204, 204),
    );
    // Same block metrics as the painter: half a font size per character.
    let font_size = 14.0;
    let char_width = font_size * 0.5;
    let block_height = font_size * 0.7;
    let y = (BAR_HEIGHT as f32 - block_height) / 2.0;
    let mut x = 8.0;
    for word in bar.text().split_whitespace() {
        let width = word.chars().count() as f32 * char_width;
        canvas.fill_xy(x, y, width, block_height, Color::rgb(34, 34, 34));
        x += width + char_width;
    }
    if bar.is_editing() {
        let cursor_x = 8.0 + bar.cursor_chars() as f32 * char_width;
        canvas.fill_xy(cursor_x, y, 2.0, block_height, Color::BLACK);
    }
}

// Fetch a page. Its `<style>` blocks and linked stylesheets come along
// as the page CSS, in document order. A stylesheet that fails to load
// is skipped — the page still renders without it.
fn fetch_page(url: &str) -> Result<(Document, String, PageScripts), estela_net::Error> {
    let html = fetch(url)?.text().to_string();
    let base = Url::parse(url).ok();
    let css = collect_styles(&html, base.as_ref(), &mut |sheet_url| {
        match fetch(sheet_url) {
            Ok(response) if (200..300).contains(&response.status) => {
                Some(response.text().to_string())
            }
            Ok(response) => {
                eprintln!("stylesheet {sheet_url}: HTTP {}", response.status);
                None
            }
            Err(err) => {
                eprintln!("could not fetch stylesheet {sheet_url}: {err}");
                None
            }
        }
    });
    // los scripts corren contra el documento vivo y lo que dejen es
    // lo que se renderiza; los estilos se juntaron antes, asi que un
    // <style> que meta un script todavia no aplica
    let document = Document::from_html(&html);
    let scripts = run_page_scripts(&html, base.as_ref(), &document);
    Ok((document, css, scripts))
}

// Run the page's scripts once it has loaded: inline blocks and external
// files in document order, one shared global scope. A script that fails
// to load is skipped; one that throws is reported and the rest still run.
fn run_page_scripts(html: &str, base: Option<&Url>, document: &Document) -> PageScripts {
    let sources = collect_scripts(html, base, &mut |script_url| {
        match fetch(script_url) {
            Ok(response) if (200..300).contains(&response.status) => {
                Some(response.text().to_string())
            }
            Ok(response) => {
                eprintln!("script {script_url}: HTTP {}", response.status);
                None
            }
            Err(err) => {
                eprintln!("could not fetch script {script_url}: {err}");
                None
            }
        }
    });
    let page = run_scripts(&sources, document);
    for result in &page.results {
        if let Err(err) = result {
            eprintln!("script error: {err}");
        }
    }
    page
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot: Option<String> = None;
    let mut url: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                screenshot = args.get(i + 1).cloned();
                i += 2;
            }
            other => {
                url = Some(other.to_string());
                i += 1;
            }
        }
    }
    if args.iter().any(|arg| arg == "--screenshot") && screenshot.is_none() {
        eprintln!("usage: estela [--screenshot out.ppm] [url]");
        std::process::exit(1);
    }

    let mut app = App::new();
    if let Some(url) = &url {
        if !app.open(url) && screenshot.is_some() {
            std::process::exit(1);
        }
    }

    if let Some(path) = screenshot {
        app.settle_for_screenshot();
        match app.canvas.write_ppm(&path) {
            Ok(()) => println!("wrote {path}"),
            Err(err) => {
                eprintln!("could not write {path}: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    let event_loop = EventLoop::new().expect("no event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut app).expect("event loop broke");
}

struct App {
    window: Option<Arc<Window>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    canvas: Canvas,
    // la pagina viva: los listeners y timers de sus scripts siguen
    // existiendo despues de cargar, no solo el HTML ya renderizado
    document: Document,
    scripts: PageScripts,
    css: String,
    width: u32,
    height: u32,
    history: History,
    bar: AddressBar,
    alt: bool,
    control: bool,
    cursor: (f64, f64),
    // el elemento donde cayo el mousedown: el click solo se dispara
    // si el mouse se suelta sobre el mismo elemento
    pressed: Option<usize>,
}

impl App {
    fn new() -> Self {
        let document = Document::from_html(HTML);
        let scripts = run_page_scripts(HTML, None, &document);
        let mut app = App {
            window: None,
            surface: None,
            canvas: Canvas::new(WIDTH, HEIGHT),
            document,
            scripts,
            css: CSS.to_string(),
            width: WIDTH,
            height: HEIGHT,
            history: History::new(),
            bar: AddressBar::new(),
            alt: false,
            control: false,
            cursor: (0.0, 0.0),
            pressed: None,
        };
        app.render_current();
        app
    }

    fn title(&self) -> String {
        let title = self.document.title();
        if !title.is_empty() {
            title
        } else {
            self.history.current().unwrap_or("Estela").to_string()
        }
    }

    fn set_title(&self) {
        if let Some(window) = self.window.as_ref() {
            window.set_title(&self.title());
        }
    }

    /// The page rendered under the bar, the bar painted on top.
    fn render_current(&mut self) {
        let page_height = self.height.saturating_sub(BAR_HEIGHT);
        let mut canvas = Canvas::filled(self.width, self.height, Color::WHITE);
        if page_height > 0 {
            let html = self.document.to_html();
            let page = render(&html, &self.css, self.width, page_height);
            canvas.blit(&page, 0, BAR_HEIGHT as i32);
        }
        paint_bar(&mut canvas, &self.bar);
        self.canvas = canvas;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Let pending timers run a bounded moment so a screenshot shows
    /// the settled page. An interval cannot keep this waiting: the
    /// budget and the callback cap both stop it.
    fn settle_for_screenshot(&mut self) {
        for err in self
            .scripts
            .drain(std::time::Duration::from_secs(2), 1_000)
        {
            eprintln!("script error: {err}");
        }
        self.render_current();
    }

    /// Fetch the page and show it. Returns false when the fetch failed —
    /// the page on screen stays as it was.
    fn load(&mut self, url: &str) -> bool {
        match fetch_page(url) {
            Ok((document, css, scripts)) => {
                self.document = document;
                self.scripts = scripts;
                self.css = css;
                self.render_current();
                true
            }
            Err(err) => {
                eprintln!("could not fetch {url}: {err}");
                false
            }
        }
    }

    /// Go to a url and remember it in the history.
    fn open(&mut self, url: &str) -> bool {
        if self.load(url) {
            self.history.visit(url);
            self.bar.show(url);
            self.render_current();
            self.set_title();
            true
        } else {
            false
        }
    }

    fn go_back(&mut self) {
        if !self.history.can_go_back() {
            return;
        }
        if let Some(url) = self.history.back().map(str::to_string) {
            if self.load(&url) {
                self.bar.show(&url);
                self.render_current();
                self.set_title();
            }
        }
    }

    fn go_forward(&mut self) {
        if !self.history.can_go_forward() {
            return;
        }
        if let Some(url) = self.history.forward().map(str::to_string) {
            if self.load(&url) {
                self.bar.show(&url);
                self.render_current();
                self.set_title();
            }
        }
    }

    /// One key while the bar has focus: type it, move in the text, or act.
    fn key_in_bar(&mut self, key: &Key) {
        match key {
            Key::Named(NamedKey::Enter) => {
                if let Some(url) = self.bar.submit() {
                    if !self.open(&url) {
                        // Fetch failed: the page on screen stays, so the bar
                        // goes back to showing its url.
                        if let Some(current) = self.history.current().map(str::to_string) {
                            self.bar.show(&current);
                        }
                        self.render_current();
                    }
                } else {
                    self.bar.unfocus();
                    self.render_current();
                }
            }
            Key::Named(NamedKey::Escape) => {
                self.bar.cancel();
                self.render_current();
            }
            Key::Named(NamedKey::Backspace) => {
                self.bar.backspace();
                self.render_current();
            }
            Key::Named(NamedKey::Delete) => {
                self.bar.delete();
                self.render_current();
            }
            Key::Named(NamedKey::ArrowLeft) => {
                self.bar.move_left();
                self.render_current();
            }
            Key::Named(NamedKey::ArrowRight) => {
                self.bar.move_right();
                self.render_current();
            }
            Key::Named(NamedKey::Home) => {
                self.bar.home();
                self.render_current();
            }
            Key::Named(NamedKey::End) => {
                self.bar.end();
                self.render_current();
            }
            Key::Character(text) => {
                for c in text.chars() {
                    self.bar.type_char(c);
                }
                self.render_current();
            }
            _ => {}
        }
    }

    /// The element under a window point, by document order. Points
    /// on the address bar belong to the bar, not the page.
    fn element_at(&self, x: f64, y: f64) -> Option<usize> {
        if y < BAR_HEIGHT as f64 {
            return None;
        }
        let html = self.document.to_html();
        let dom = parse(&html);
        let sheet = parse_stylesheet(&self.css);
        let root = layout(&dom, &sheet, self.width as f32);
        hit_test(&root, x as f32, (y - BAR_HEIGHT as f64) as f32)
    }

    fn mouse_pressed(&mut self) {
        let (x, y) = self.cursor;
        if y < BAR_HEIGHT as f64 {
            self.bar.show(self.history.current().unwrap_or(""));
            self.bar.focus();
            self.render_current();
            return;
        }
        self.pressed = self.element_at(x, y);
        if let Some(element) = self.pressed {
            self.dispatch_mouse("mousedown", element, x, y);
        }
    }

    fn mouse_released(&mut self) {
        let (x, y) = self.cursor;
        if y < BAR_HEIGHT as f64 {
            self.pressed = None;
            return;
        }
        if let Some(element) = self.element_at(x, y) {
            self.dispatch_mouse("mouseup", element, x, y);
            if self.pressed == Some(element) {
                self.dispatch_mouse("click", element, x, y);
            }
        }
        self.pressed = None;
    }

    // clientX/clientY cuentan desde la pagina, no desde la ventana:
    // la barra de direcciones no es parte de la pagina
    fn dispatch_mouse(&mut self, kind: &str, element: usize, x: f64, y: f64) {
        for err in self
            .document
            .dispatch_mouse(kind, element, x, y - BAR_HEIGHT as f64)
        {
            eprintln!("script error: {err}");
        }
        self.render_current();
        self.set_title();
    }

    fn present(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let mut buffer = surface.buffer_mut().expect("no frame buffer");
        buffer.copy_from_slice(self.canvas.buffer());
        buffer.present().expect("could not show the frame");
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title(self.title())
                        .with_inner_size(LogicalSize::new(WIDTH, HEIGHT)),
                )
                .expect("no window"),
        );
        let context = Context::new(window.clone()).expect("no softbuffer context");
        let mut surface = Surface::new(&context, window.clone()).expect("no surface");
        surface
            .resize(
                NonZeroU32::new(WIDTH).unwrap(),
                NonZeroU32::new(HEIGHT).unwrap(),
            )
            .expect("could not size the surface");
        self.window = Some(window);
        self.surface = Some(surface);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.alt = modifiers.state().alt_key();
                self.control = modifiers.state().control_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if self.bar.is_editing() {
                        self.key_in_bar(&event.logical_key);
                    } else {
                        match event.logical_key {
                            Key::Named(NamedKey::Escape) => event_loop.exit(),
                            Key::Named(NamedKey::ArrowLeft) if self.alt => self.go_back(),
                            Key::Named(NamedKey::ArrowRight) if self.alt => self.go_forward(),
                            Key::Character(ref text) if self.control && text.as_str() == "l" => {
                                self.bar.show(self.history.current().unwrap_or(""));
                                self.bar.focus();
                                self.render_current();
                            }
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.width = size.width;
                    self.height = size.height;
                    self.render_current();
                    if let Some(surface) = self.surface.as_mut() {
                        surface
                            .resize(
                                NonZeroU32::new(size.width).unwrap(),
                                NonZeroU32::new(size.height).unwrap(),
                            )
                            .expect("could not resize the surface");
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => self.mouse_pressed(),
                ElementState::Released => self.mouse_released(),
            },
            WindowEvent::RedrawRequested => self.present(),
            _ => {}
        }
    }

    // los timers de la pagina corren aqui: se despierta el loop
    // cuando vence el siguiente, se disparan los que tocan y lo que
    // cambien se vuelve a pintar
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(deadline) = self.scripts.next_deadline() {
            if deadline <= std::time::Instant::now() {
                for err in self.scripts.fire_due() {
                    eprintln!("script error: {err}");
                }
                self.render_current();
                self.set_title();
            }
        }
        match self.scripts.next_deadline() {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicking_the_sample_card_reaches_the_page() {
        let mut app = App::new();
        // la tarjeta de ejemplo vive debajo del h1 y el parrafo,
        // ya contando la barra de direcciones
        app.cursor = (20.0, BAR_HEIGHT as f64 + 55.0);
        app.mouse_pressed();
        app.mouse_released();
        assert!(app.document.to_html().contains("That click reached the page. Clicks so far: 1.</p>"));
    }

    #[test]
    fn releasing_outside_the_pressed_element_is_not_a_click() {
        let mut app = App::new();
        app.cursor = (20.0, BAR_HEIGHT as f64 + 55.0);
        app.mouse_pressed();
        app.cursor = (20.0, BAR_HEIGHT as f64 + 5.0);
        app.mouse_released();
        assert!(app.document.to_html().contains("Pieces so far: 7. Click this card.</p>"));
    }

    #[test]
    fn clicking_the_bar_focuses_it() {
        let mut app = App::new();
        app.cursor = (20.0, 10.0);
        app.mouse_pressed();
        assert!(app.bar.is_editing());
        assert_eq!(app.element_at(20.0, 10.0), None);
    }
}
