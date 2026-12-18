# Estela

A browser built from scratch in Rust. No Chromium, no Servo, no existing engine — every layer is our own code: HTTP, HTML, CSS, layout, painting, JavaScript.

## Status

Day 18: timers and mouse input — `setTimeout`/`setInterval`/`clearTimeout`/`clearInterval` (also on `window`, with the HTML nesting clamp) fire from the window event loop, and clicking the page hit-tests the layout tree and dispatches `mousedown`/`mouseup`/`click` with `clientX`/`clientY` to the element under the cursor. Events from day 17 (`addEventListener` with capture/target/bubble, `stopPropagation`/`preventDefault`, `{once: true}`, `onclick`, `dispatchEvent`, `DOMContentLoaded`/`load`) and the small DOM from day 16 (`getElementById`, `querySelector`/`querySelectorAll`, `createElement`, `textContent`, `innerHTML`, `classList`, `document.title`) are the surface scripts touch. External stylesheets, the address bar (Ctrl+L, or click it) and back/forward history already work. See `ROADMAP.md`.

## Layout

- `crates/estela-html` — HTML tokenizer, parser and DOM. Platform independent.
- `crates/estela-css` — CSS parser, cascade and simple selectors. Platform independent.
- `crates/estela-layout` — block and inline layout: box model, styled tree, line wrapping. Platform independent.
- `crates/estela-paint` — software renderer: canvas, backgrounds, borders, text blocks, PPM export. Platform independent.
- `crates/estela-net` — HTTP client: URL parsing, HTTP/1.1, TLS via rustls, redirect following. Platform independent.
- `crates/estela-js` — JavaScript lexer, parser and tree-walking interpreter, with host objects so the DOM can live inside it. Platform independent.
- `crates/estela-dom` — a small DOM over the parsed tree: stable node identity, selectors, mutation, serialization back to HTML. Platform independent.
- `crates/estela-shell` — desktop shell: a winit window showing the rendered page, with an on-screen address bar (Ctrl+L to type a url, Enter to load it, Escape to cancel, Alt+Left/Right for back/forward). `estela <url>` fetches and renders a page, `estela --screenshot out.ppm [url]` renders to a file instead, waiting a bounded moment for timers so the page settles.
- The core (HTML, CSS, layout) stays platform independent from day one; shells (desktop first, Android later) live apart.

## Build

```sh
cargo test
```
