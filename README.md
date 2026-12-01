# Estela

A browser built from scratch in Rust. No Chromium, no Servo, no existing engine — every layer is our own code: HTTP, HTML, CSS, layout, painting, JavaScript.

## Status

Day 1: the workspace exists and `estela-html` can tokenize HTML and build a DOM. See `ROADMAP.md` for what's next.

## Layout

- `crates/estela-html` — HTML tokenizer, parser and DOM. Platform independent.
- The core (HTML, CSS, layout) stays platform independent from day one; shells (desktop first, Android later) live apart.

## Build

```sh
cargo test
```
