use crate::Error;

/// http or https. Nothing else — ftp and friends can wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn default_port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
        }
    }
}

/// A parsed URL: scheme, host, port, path, query. No fragments, no userinfo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Option<String>,
}

impl Url {
    pub fn parse(raw: &str) -> Result<Url, Error> {
        let (scheme, rest) = raw
            .split_once("://")
            .ok_or_else(|| Error::InvalidUrl(raw.to_string()))?;
        let scheme = match scheme {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            other => return Err(Error::UnsupportedScheme(other.to_string())),
        };

        // host[:port] is everything up to the first / or ? — or the end.
        let authority_end = rest.find(|c| c == '/' || c == '?').unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() {
            return Err(Error::InvalidUrl(raw.to_string()));
        }
        let (host, port) = parse_authority(authority, scheme)?;
        if host.is_empty() {
            return Err(Error::InvalidUrl(raw.to_string()));
        }

        let tail = &rest[authority_end..];
        let (path, query) = match tail.split_once('?') {
            Some((path, query)) => (path, Some(query.to_string())),
            None => (tail, None),
        };
        let path = if path.is_empty() {
            "/".to_string()
        } else {
            path.to_string()
        };

        Ok(Url {
            scheme,
            host,
            port,
            path,
            query,
        })
    }

    /// The path and query as they go on the request line: `/page?q=1`.
    pub fn request_target(&self) -> String {
        match &self.query {
            Some(query) => format!("{}?{}", self.path, query),
            None => self.path.clone(),
        }
    }

    /// `Host` header value: the host, plus the port when it isn't the default.
    pub fn host_header(&self) -> String {
        if self.port == self.scheme.default_port() {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// Resolve a `Location` header: an absolute URL, a path on this same
    /// site, or a path relative to the page we are on (`next`, `../up`).
    pub fn resolve(&self, location: &str) -> Result<Url, Error> {
        if location.is_empty() {
            return Err(Error::InvalidUrl("empty redirect location".to_string()));
        }
        if location.contains("://") {
            return Url::parse(location);
        }
        let (path, query) = match location.split_once('?') {
            Some((path, query)) => (path, Some(query.to_string())),
            None => (location, None),
        };
        // `?x=1` on its own keeps the page, only swaps the query.
        if path.is_empty() {
            let mut url = self.clone();
            url.query = query;
            return Ok(url);
        }
        let mut url = self.clone();
        url.query = query;
        if let Some(path) = path.strip_prefix('/') {
            url.path = format!("/{path}");
            return Ok(url);
        }
        // Relative: walk the segments against the directory of this page.
        let mut parts: Vec<&str> = self
            .path
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .unwrap_or("")
            .split('/')
            .filter(|seg| !seg.is_empty())
            .collect();
        for seg in path.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                _ => parts.push(seg),
            }
        }
        url.path = format!("/{}", parts.join("/"));
        Ok(url)
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scheme = match self.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
        };
        write!(f, "{scheme}://{}", self.host_header())?;
        write!(f, "{}", self.request_target())
    }
}

// Splits `example.com:8080` or `[::1]:8080` into host and port.
fn parse_authority(authority: &str, scheme: Scheme) -> Result<(String, u16), Error> {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, rest) = bracketed
            .split_once(']')
            .ok_or_else(|| Error::InvalidUrl(authority.to_string()))?;
        let port = match rest.strip_prefix(':') {
            Some(port) => parse_port(port)?,
            None => scheme.default_port(),
        };
        return Ok((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            Ok((host.to_string(), parse_port(port)?))
        }
        _ => Ok((authority.to_string(), scheme.default_port())),
    }
}

fn parse_port(port: &str) -> Result<u16, Error> {
    port.parse()
        .map_err(|_| Error::InvalidUrl(format!("bad port: {port}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    #[test]
    fn parses_plain_http() {
        let parsed = url("http://example.com");
        assert_eq!(parsed.scheme, Scheme::Http);
        assert_eq!(parsed.host, "example.com");
        assert_eq!(parsed.port, 80);
        assert_eq!(parsed.path, "/");
        assert_eq!(parsed.query, None);
    }

    #[test]
    fn parses_https_with_path_and_query() {
        let parsed = url("https://example.com:8443/search?q=rust&lang=en");
        assert_eq!(parsed.scheme, Scheme::Https);
        assert_eq!(parsed.port, 8443);
        assert_eq!(parsed.path, "/search");
        assert_eq!(parsed.query, Some("q=rust&lang=en".to_string()));
        assert_eq!(parsed.request_target(), "/search?q=rust&lang=en");
    }

    #[test]
    fn explicit_default_port_is_fine() {
        assert_eq!(url("http://example.com:80").port, 80);
        assert_eq!(url("https://example.com:443").port, 443);
    }

    #[test]
    fn parses_ipv6_host() {
        let parsed = url("http://[::1]:8080/page");
        assert_eq!(parsed.host, "::1");
        assert_eq!(parsed.port, 8080);
    }

    #[test]
    fn rejects_missing_scheme() {
        assert!(matches!(
            Url::parse("example.com/page"),
            Err(Error::InvalidUrl(_))
        ));
    }

    #[test]
    fn rejects_other_schemes() {
        assert!(matches!(
            Url::parse("ftp://example.com/file"),
            Err(Error::UnsupportedScheme(_))
        ));
    }

    #[test]
    fn rejects_empty_host() {
        assert!(matches!(
            Url::parse("http:///page"),
            Err(Error::InvalidUrl(_))
        ));
    }

    #[test]
    fn rejects_bad_port() {
        assert!(matches!(
            Url::parse("http://example.com:99999/"),
            Err(Error::InvalidUrl(_))
        ));
    }

    #[test]
    fn host_header_omits_default_port() {
        assert_eq!(url("http://example.com").host_header(), "example.com");
        assert_eq!(
            url("http://example.com:8080").host_header(),
            "example.com:8080"
        );
    }

    #[test]
    fn resolves_absolute_redirect() {
        let base = url("http://example.com/old");
        let next = base.resolve("https://other.org/new").unwrap();
        assert_eq!(next.host, "other.org");
        assert_eq!(next.scheme, Scheme::Https);
    }

    #[test]
    fn resolves_root_relative_redirect() {
        let base = url("http://example.com:8080/old?x=1");
        let next = base.resolve("/new?y=2").unwrap();
        assert_eq!(next.host, "example.com");
        assert_eq!(next.port, 8080);
        assert_eq!(next.path, "/new");
        assert_eq!(next.query, Some("y=2".to_string()));
    }

    #[test]
    fn round_trips_through_display() {
        let raw = "https://example.com:8443/a/b?x=1";
        assert_eq!(url(raw).to_string(), raw);
    }

    #[test]
    fn resolves_relative_redirect_in_the_same_dir() {
        let base = url("http://example.com/a/b/page");
        let next = base.resolve("next").unwrap();
        assert_eq!(next.path, "/a/b/next");
        assert_eq!(next.query, None);
    }

    #[test]
    fn resolves_parent_and_dot_relative_redirects() {
        let base = url("http://example.com/a/b/page");
        assert_eq!(base.resolve("../up").unwrap().path, "/a/up");
        assert_eq!(base.resolve("./same").unwrap().path, "/a/b/same");
        assert_eq!(base.resolve("sub/deep").unwrap().path, "/a/b/sub/deep");
    }

    #[test]
    fn too_many_dot_dots_clamp_at_the_root() {
        let base = url("http://example.com/a/page");
        assert_eq!(base.resolve("../../x").unwrap().path, "/x");
    }

    #[test]
    fn resolves_query_only_redirect() {
        let base = url("http://example.com/a/page?x=1");
        let next = base.resolve("?x=2").unwrap();
        assert_eq!(next.path, "/a/page");
        assert_eq!(next.query, Some("x=2".to_string()));
    }

    #[test]
    fn resolves_relative_redirect_with_query() {
        let base = url("http://example.com/a/page");
        let next = base.resolve("next?y=1").unwrap();
        assert_eq!(next.path, "/a/next");
        assert_eq!(next.query, Some("y=1".to_string()));
    }

    #[test]
    fn rejects_empty_redirect_location() {
        let base = url("http://example.com/a/page");
        assert!(matches!(base.resolve(""), Err(Error::InvalidUrl(_))));
    }
}
