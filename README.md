# Estela

A browser built from scratch in Rust. No Chromium, no Servo, no existing engine — every layer is our own code: HTTP, HTML, CSS, layout, painting, JavaScript.

## Status

Day 7: `estela-net` fetches real pages — our own HTTP/1.1 client (URL parsing, redirects, TLS via rustls), tested against a local server. See `ROADMAP.md` for what's next.

## Layout

- `crates/estela-html` — HTML tokenizer, parser and DOM. Platform independent.
- `crates/estela-css` — CSS parser, cascade and simple selectors. Platform independent.
- `crates/estela-layout` — block and inline layout: box model, styled tree, line wrapping. Platform independent.
- `crates/estela-paint` — software renderer: canvas, backgrounds, borders, text blocks, PPM export. Platform independent.
- `crates/estela-net` — HTTP client: URL parsing, HTTP/1.1, TLS via rustls, redirect following. Platform independent.
- `crates/estela-shell` — desktop shell: a winit window showing the rendered page (`estela --screenshot out.ppm` renders to a file instead).
- The core (HTML, CSS, layout) stays platform independent from day one; shells (desktop first, Android later) live apart.

## Build

```sh
cargo test
```
