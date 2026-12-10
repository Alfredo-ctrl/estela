//! Estela's desktop shell: a window showing a rendered page.
//!
//! `estela` shows a sample page. `estela <url>` fetches the page and shows
//! that instead — the first cut of the address bar. `estela --screenshot
//! out.ppm [url]` renders to a file instead of opening a window — handy
//! where there is no display. Alt+Left goes back, Alt+Right goes forward.

mod address_bar;
mod navigation;
mod styles;

use std::num::NonZeroU32;
use std::sync::Arc;

use estela_net::fetch;
use estela_paint::{render, Canvas};
use navigation::History;
use softbuffer::{Context, Surface};
use styles::extract_styles;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const HTML: &str = r#"<html><head><title>Estela</title></head><body>
<h1>Estela</h1>
<p>A browser built from scratch, one piece at a time.</p>
<div class="card"><p>HTML, CSS and layout are our own code.</p></div>
</body></html>"#;

const CSS: &str = r#"body { background-color: #fdfdfd; color: #222222; }
h1 { color: #2563eb; }
.card { background-color: #e0e7ff; border: 2px solid #4338ca; padding: 12px; }"#;

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

// Fetch a page. Its `<style>` blocks come along as the page CSS;
// external stylesheets (`<link>`) are not picked up yet.
fn fetch_page(url: &str) -> Result<String, estela_net::Error> {
    Ok(fetch(url)?.text().to_string())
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
    html: String,
    css: String,
    width: u32,
    height: u32,
    history: History,
    alt: bool,
}

impl App {
    fn new() -> Self {
        App {
            window: None,
            surface: None,
            canvas: render(HTML, CSS, WIDTH, HEIGHT),
            html: HTML.to_string(),
            css: CSS.to_string(),
            width: WIDTH,
            height: HEIGHT,
            history: History::new(),
            alt: false,
        }
    }

    fn title(&self) -> &str {
        self.history.current().unwrap_or("Estela")
    }

    fn set_title(&self) {
        if let Some(window) = self.window.as_ref() {
            window.set_title(self.title());
        }
    }

    fn render_current(&mut self) {
        self.canvas = render(&self.html, &self.css, self.width, self.height);
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Fetch the page and show it. Returns false when the fetch failed —
    /// the page on screen stays as it was.
    fn load(&mut self, url: &str) -> bool {
        match fetch_page(url) {
            Ok(html) => {
                self.css = extract_styles(&html);
                self.html = html;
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
                self.set_title();
            }
        }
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
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    match event.logical_key {
                        Key::Named(NamedKey::Escape) => event_loop.exit(),
                        Key::Named(NamedKey::ArrowLeft) if self.alt => self.go_back(),
                        Key::Named(NamedKey::ArrowRight) if self.alt => self.go_forward(),
                        _ => {}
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
            WindowEvent::RedrawRequested => self.present(),
            _ => {}
        }
    }
}
