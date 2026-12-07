use std::fmt;

/// Everything that can go wrong while fetching a page.
#[derive(Debug)]
pub enum Error {
    InvalidUrl(String),
    UnsupportedScheme(String),
    Dns(String),
    Connect(String),
    Tls(String),
    Io(std::io::Error),
    BadResponse(String),
    TooManyRedirects,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidUrl(msg) => write!(f, "invalid URL: {msg}"),
            Error::UnsupportedScheme(scheme) => {
                write!(f, "unsupported scheme: {scheme} (only http and https)")
            }
            Error::Dns(host) => write!(f, "could not resolve host: {host}"),
            Error::Connect(msg) => write!(f, "could not connect: {msg}"),
            Error::Tls(msg) => write!(f, "TLS failed: {msg}"),
            Error::Io(err) => write!(f, "network error: {err}"),
            Error::BadResponse(msg) => write!(f, "bad response: {msg}"),
            Error::TooManyRedirects => write!(f, "too many redirects"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::Io(err)
    }
}

impl From<rustls::Error> for Error {
    fn from(err: rustls::Error) -> Self {
        Error::Tls(err.to_string())
    }
}
