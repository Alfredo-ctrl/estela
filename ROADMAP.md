# Estela — Roadmap

A browser from scratch in Rust, one piece at a time. Each stage lands with tests.

Stage 6 is under way: the JavaScript lexer and parser landed 12 Dec 2026, the tree-walking interpreter on 13 Dec, `<script>` wiring in the shell on 14 Dec, objects/arrays on 15 Dec, a small DOM on 16 Dec and events on 17 Dec, and timers plus mouse input on 18 Dec.

## Stages

0. **Foundation** — workspace, `estela-html` crate: tokenizer + parser that builds a DOM, with tests. ✅ Done 1 Dec 2026.
1. **HTML, complete** — parser with basic error recovery, usable DOM, more tests. ✅ Done 2 Dec 2026.
2. **CSS** — parser + cascade + simple selectors. ✅ Done 4 Dec 2026.
3. **Layout** — block, inline, boxes. ✅ Done 5 Dec 2026.
4. **Painting** — a window showing a rendered page (software renderer + winit). ✅ Done 6 Dec 2026. Text still paints as blocks until the font stage; `color` inherits at paint time for now.
5. **Networking** — our own HTTP client (TLS via a library, that part isn't written from scratch) + address bar + navigation. ✅ Done 10 Dec 2026 (`estela-net`: URL parsing, HTTP/1.1, TLS via rustls, redirects, 25 tests; TLS handshake verified against a local server, live https fetch not yet tried from this machine). Address bar first cut done 8 Dec 2026 (`estela <url>` fetches and renders a page; `History` back/forward with Alt+Left/Right; relative `Location` redirects resolve). Inline `<style>` done 9 Dec 2026 (fetched pages render with their own styles). On-screen address bar done 10 Dec 2026 (bar shows the current url; Ctrl+L to focus, type, Enter to load, Escape to cancel; page renders under the bar). External `<link>` stylesheets done 11 Dec 2026 (fetched in document order with the inline `<style>` blocks; alternate and print-only sheets skipped; a sheet that fails to load never blocks the page).
6. **JavaScript** — our own minimal interpreter, in stages. In progress: lexer + parser (`estela-js`, declarations, functions, if/while, calls, precedence, 17 tests) done 12 Dec 2026; tree-walking interpreter done 13 Dec 2026 (values/coercion, scopes, closures, recursion, const checks, step limit, 16 more tests); `<script>` wiring done 14 Dec 2026 (inline and external scripts run in document order in one shared global scope, a throwing script never stops the rest or the render, data blocks and module scripts skipped for now, 10 more tests); objects and arrays done 15 Dec 2026 (literals, index/member assignment, array methods, function expressions, methods with `this`, reference semantics, array size cap, 7 more tests); a small DOM done 16 Dec 2026 (`estela-dom`: arena with stable node identity and parent links, `document`/`window` for scripts, `getElementById`, `querySelector`/`querySelectorAll` with compound and descendant selectors cached after parsing, `createElement`/`appendChild`/`remove`, `textContent`, `innerHTML`, `classList`, attributes, `document.title` driving the window title, script changes render; 11 more tests). events done 17 Dec 2026 (`addEventListener`/`removeEventListener` with capture → target → bubble over the ancestor chain, `stopPropagation`/`stopImmediatePropagation`/`preventDefault`, `{once: true}`, duplicate registration ignored, `onclick`, `element.click()`, `dispatchEvent({type, bubbles})`, a throwing listener never stops the rest, `DOMContentLoaded` and `load` fire after the page's scripts; host objects became reentrant so a listener can touch the node that fired the event; 8 more tests). timers and mouse input done 18 Dec 2026 (`setTimeout`/`setInterval`/`clearTimeout`/`clearInterval` on a virtual-clock queue with the HTML nesting clamp and a pending-timer cap, extra arguments passed through, callbacks firing from the window event loop and in a bounded drain for screenshots; layout boxes keep their element's document-order index, hit testing finds the deepest element under the cursor, and the shell dispatches `mousedown`/`mouseup`/`click` with `clientX`/`clientY`, click only when press and release land on the same element; 24 more tests). Known limits: a `<style>` added by a script does not apply yet (styles are collected before scripts run), `children` is a snapshot array, no live collections, no `Event` constructor yet (plain objects for `dispatchEvent`), string callbacks for `setTimeout` are a `TypeError` (no implicit eval), and clicking a link does not navigate yet. Next: flexbox, images and forms (stage 7), or link navigation and scrolling — whatever the pages we try need first.
7. **After that** — flexbox, images, forms, and whatever the roadmap needs next.

## Design

- **Pretty and customizable**: themes, colors, start page, shortcuts. The UI is designed to be customized from the start.
- **Android later**: same core, separate shell (JNI/NDK) once the engine renders.
- **Safe Rust** throughout; `unsafe` only where there's no other way, kept small and justified.

## Rules

- Every piece ships with tests; `cargo test` green before anything lands.
- No existing engine, ever. If a layer exists somewhere else, we still write our own.
