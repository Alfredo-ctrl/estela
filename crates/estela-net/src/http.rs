use std::io::{BufRead, BufReader, Read, Write};

use crate::error::Error;
use crate::url::Url;

/// An HTTP response: status, headers, and the raw body bytes.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// First header with this name, case-insensitive.
    pub fn header(&self, name: &str) -> Option<&str> {
        let want = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| key.to_ascii_lowercase() == want)
            .map(|(_, value)| value.as_str())
    }

    /// The body as text, replacing invalid UTF-8 instead of failing.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Writes a plain `GET` request for `url` on any writable stream.
pub fn write_request<W: Write>(stream: &mut W, url: &Url) -> Result<(), Error> {
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Estela/0.1\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        url.request_target(),
        url.host_header(),
    );
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    Ok(())
}

/// Reads a full HTTP/1.1 response from any readable stream.
pub fn read_response<R: Read>(stream: R) -> Result<Response, Error> {
    let mut reader = BufReader::new(stream);
    let status = read_status_line(&mut reader)?;
    let headers = read_headers(&mut reader)?;
    let body = read_body(&mut reader, &headers)?;
    Ok(Response {
        status,
        headers,
        body,
    })
}

fn read_status_line<R: BufRead>(reader: &mut R) -> Result<u16, Error> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let line = line.trim_end();
    let mut parts = line.splitn(3, ' ');
    let version = parts
        .next()
        .ok_or_else(|| Error::BadResponse("empty status line".to_string()))?;
    if !version.starts_with("HTTP/") {
        return Err(Error::BadResponse(format!("not HTTP: {line}")));
    }
    let status = parts
        .next()
        .ok_or_else(|| Error::BadResponse(format!("no status code: {line}")))?;
    status
        .parse::<u16>()
        .map_err(|_| Error::BadResponse(format!("bad status code: {line}")))
}

fn read_headers<R: BufRead>(reader: &mut R) -> Result<Vec<(String, String)>, Error> {
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim_end();
        if line.is_empty() {
            return Ok(headers);
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| Error::BadResponse(format!("bad header: {line}")))?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
}

fn read_body<R: BufRead>(reader: &mut R, headers: &[(String, String)]) -> Result<Vec<u8>, Error> {
    let get = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    if let Some(encoding) = get("transfer-encoding") {
        if encoding.to_ascii_lowercase().contains("chunked") {
            return read_chunked(reader);
        }
    }
    if let Some(length) = get("content-length") {
        let length: usize = length
            .parse()
            .map_err(|_| Error::BadResponse(format!("bad content-length: {length}")))?;
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body)?;
        return Ok(body);
    }
    // No length, no chunks: the body runs until the server hangs up.
    let mut body = Vec::new();
    reader.read_to_end(&mut body)?;
    Ok(body)
}

fn read_chunked<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    loop {
        let mut size_line = String::new();
        reader.read_line(&mut size_line)?;
        let size = size_line.trim().split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16)
            .map_err(|_| Error::BadResponse(format!("bad chunk size: {size_line}")))?;
        if size == 0 {
            // Trailers, if any, run until an empty line.
            loop {
                let mut line = String::new();
                reader.read_line(&mut line)?;
                if line.trim().is_empty() {
                    break;
                }
            }
            return Ok(body);
        }
        let mut chunk = vec![0u8; size];
        reader.read_exact(&mut chunk)?;
        body.extend_from_slice(&chunk);
        // The CRLF after each chunk.
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_content_length_body() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/html\r\n\r\nhello";
        let response = read_response(Cursor::new(raw)).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text(), "hello");
        assert_eq!(response.header("content-type"), Some("text/html"));
        assert_eq!(response.header("CONTENT-TYPE"), Some("text/html"));
    }

    #[test]
    fn reads_chunked_body() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n1\r\n!\r\n0\r\n\r\n";
        let response = read_response(Cursor::new(raw)).unwrap();
        assert_eq!(response.text(), "hello!");
    }

    #[test]
    fn reads_body_until_close() {
        let raw = b"HTTP/1.0 200 OK\r\n\r\nplain old body";
        let response = read_response(Cursor::new(raw)).unwrap();
        assert_eq!(response.text(), "plain old body");
    }

    #[test]
    fn keeps_status_and_headers_on_errors() {
        let raw = b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found";
        let response = read_response(Cursor::new(raw)).unwrap();
        assert_eq!(response.status, 404);
        assert_eq!(response.text(), "not found");
    }

    #[test]
    fn rejects_garbage_status_line() {
        let raw = b"this is not http\r\n\r\n";
        assert!(matches!(
            read_response(Cursor::new(raw)),
            Err(Error::BadResponse(_))
        ));
    }

    #[test]
    fn writes_a_plain_get_request() {
        let url = Url::parse("http://example.com:8080/a/b?x=1").unwrap();
        let mut out = Vec::new();
        write_request(&mut out, &url).unwrap();
        let request = String::from_utf8(out).unwrap();
        assert!(request.starts_with("GET /a/b?x=1 HTTP/1.1\r\n"));
        assert!(request.contains("Host: example.com:8080\r\n"));
        assert!(request.contains("User-Agent: Estela/0.1\r\n"));
        assert!(request.ends_with("\r\n\r\n"));
    }
}
