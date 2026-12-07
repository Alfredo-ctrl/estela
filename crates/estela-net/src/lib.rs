//! Networking for Estela: our own HTTP client.
//!
//! `fetch` is the entry point: it takes a URL, follows redirects, and
//! returns the response. HTTP/1.1 is our own code over a plain socket;
//! TLS goes through rustls — that part isn't written from scratch.

pub mod client;
pub mod error;
pub mod http;
pub mod tls;
pub mod url;

pub use client::{fetch, Client};
pub use error::Error;
pub use http::Response;
pub use url::Url;
