# Estela

A browser built from scratch in Rust. No Chromium, no Servo, no existing engine — every layer is our own code: HTTP, HTML, CSS, layout, painting, JavaScript.

## Status

Day 10: the address bar is on screen — the window shows the current url at the top, Ctrl+L focuses it, type a url and Enter loads it, Escape cancels. Back/forward history works with Alt+Left/Right. External stylesheets (`<link>`) still to come. See `ROADMAP.md` for what's next.

## Layout

- `crates/estela-html` — HTML tokenizer, parser and DOM. Platform independent.
- `crates/estela-css` — CSS parser, cascade and simple selectors. Platform independent.
- `crates/estela-layout` — block and inline layout: box model, styled tree, line wrapping. Platform independent.
- `crates/estela-paint` — software renderer: canvas, backgrounds, borders, text blocks, PPM export. Platform independent.
- `crates/estela-net` — HTTP client: URL parsing, HTTP/1.1, TLS via rustls, redirect following. Platform independent.
- `crates/estela-shell` — desktop shell: a winit window showing the rendered page, with an on-screen address bar (Ctrl+L to type a url, Enter to load it, Escape to cancel, Alt+Left/Right for back/forward). `estela <url>` fetches and renders a page, `estela --screenshot out.ppm [url]` renders to a file instead.
- The core (HTML, CSS, layout) stays platform independent from day one; shells (desktop first, Android later) live apart.

## Build

```sh
cargo test
```
