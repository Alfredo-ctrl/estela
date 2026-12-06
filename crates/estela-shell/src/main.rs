//! Estela's desktop shell: a window showing a rendered page.
//!
//! `estela --screenshot out.ppm` renders the sample page to a file instead
//! of opening a window — handy where there is no display.

use std::num::NonZeroU32;
use std::sync::Arc;

use estela_paint::{render, Canvas};
use softbuffer::{Context, Surface};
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--screenshot" {
        let canvas = render(HTML, CSS, WIDTH, HEIGHT);
        match canvas.write_ppm(&args[2]) {
            Ok(()) => println!("wrote {}", args[2]),
            Err(err) => {
                eprintln!("could not write {}: {}", args[2], err);
                std::process::exit(1);
            }
        }
        return;
    }

    let event_loop = EventLoop::new().expect("no event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        window: None,
        surface: None,
        canvas: render(HTML, CSS, WIDTH, HEIGHT),
    };
    event_loop.run_app(&mut app).expect("event loop broke");
}

struct App {
    window: Option<Arc<Window>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
    canvas: Canvas,
}

impl App {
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
                        .with_title("Estela")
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
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape)
                {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.canvas = render(HTML, CSS, size.width, size.height);
                    if let Some(surface) = self.surface.as_mut() {
                        surface
                            .resize(
                                NonZeroU32::new(size.width).unwrap(),
                                NonZeroU32::new(size.height).unwrap(),
                            )
                            .expect("could not resize the surface");
                    }
                    if let Some(window) = self.window.as_ref() {
                        window.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => self.present(),
            _ => {}
        }
    }
}
