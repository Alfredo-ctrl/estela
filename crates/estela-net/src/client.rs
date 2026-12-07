use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};

use crate::error::Error;
use crate::http::{read_response, write_request, Response};
use crate::tls;
use crate::url::{Scheme, Url};

/// Our HTTP client: plain sockets for http, rustls for https.
/// Follows redirects; no cache and no cookies yet — those plug in later.
pub struct Client {
    config: Arc<ClientConfig>,
    max_redirects: usize,
}

impl Client {
    pub fn new() -> Self {
        Client {
            config: tls::client_config(),
            max_redirects: 5,
        }
    }

    pub fn fetch(&self, raw_url: &str) -> Result<Response, Error> {
        let mut url = Url::parse(raw_url)?;
        for _ in 0..=self.max_redirects {
            let response = self.fetch_once(&url)?;
            match response.status {
                301 | 302 | 303 | 307 | 308 => {
                    let Some(location) = response.header("location") else {
                        return Ok(response);
                    };
                    url = url.resolve(location)?;
                }
                _ => return Ok(response),
            }
        }
        Err(Error::TooManyRedirects)
    }

    fn fetch_once(&self, url: &Url) -> Result<Response, Error> {
        let addr = (url.host.as_str(), url.port)
            .to_socket_addrs()
            .map_err(|_| Error::Dns(url.host.clone()))?
            .next()
            .ok_or_else(|| Error::Dns(url.host.clone()))?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
            .map_err(|err| Error::Connect(err.to_string()))?;
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
        stream.set_write_timeout(Some(Duration::from_secs(15)))?;

        match url.scheme {
            Scheme::Http => {
                let mut stream = stream;
                write_request(&mut stream, url)?;
                read_response(stream)
            }
            Scheme::Https => {
                let name = ServerName::try_from(url.host.clone())
                    .map_err(|_| Error::Tls(format!("bad host for TLS: {}", url.host)))?;
                let conn = ClientConnection::new(self.config.clone(), name)?;
                let mut stream = StreamOwned::new(conn, stream);
                write_request(&mut stream, url)?;
                read_response(stream)
            }
        }
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

/// One-shot fetch with a default client.
pub fn fetch(raw_url: &str) -> Result<Response, Error> {
    Client::new().fetch(raw_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::thread;

    // A tiny local server: answers each connection with what `respond` says
    // for the request line it got, then closes. Returns the port it listens on.
    fn serve<F>(connections: usize, respond: F) -> u16
    where
        F: Fn(&str) -> Vec<u8> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for _ in 0..connections {
                let Ok((mut socket, _)) = listener.accept() else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let Ok(n) = socket.read(&mut buf) else {
                    return;
                };
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let first_line = request.lines().next().unwrap_or("").to_string();
                let response = respond(&first_line);
                let _ = socket.write_all(&response);
            }
        });
        port
    }

    fn plain(status: u16, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    #[test]
    fn fetches_a_page_from_a_local_server() {
        let port = serve(1, |_| plain(200, "<h1>hi</h1>"));
        let response = fetch(&format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), "<h1>hi</h1>");
    }

    #[test]
    fn follows_redirects_to_the_final_page() {
        let port = serve(2, |request| {
            if request.starts_with("GET /final") {
                plain(200, "arrived")
            } else {
                b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n".to_vec()
            }
        });
        let response = fetch(&format!("http://127.0.0.1:{port}/old")).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), "arrived");
    }

    #[test]
    fn passes_error_statuses_through() {
        let port = serve(1, |_| plain(404, "nope"));
        let response = fetch(&format!("http://127.0.0.1:{port}/missing")).unwrap();
        assert_eq!(response.status, 404);
        assert_eq!(response.text(), "nope");
    }

    #[test]
    fn reads_chunked_bodies_from_a_real_socket() {
        let port = serve(1, |_| {
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"
                .to_vec()
        });
        let response = fetch(&format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!(response.text(), "abcde");
    }

    #[test]
    fn refuses_to_chase_redirect_loops_forever() {
        let port = serve(6, |_| {
            b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n".to_vec()
        });
        let result = fetch(&format!("http://127.0.0.1:{port}/again"));
        assert!(matches!(result, Err(Error::TooManyRedirects)));
    }

    #[test]
    fn bad_url_fails_before_touching_the_network() {
        assert!(matches!(fetch("not a url"), Err(Error::InvalidUrl(_))));
    }
}
