use std::sync::Arc;

use rustls::ClientConfig;

/// TLS config for https: Mozilla's root store, TLS 1.2 and 1.3, ring for crypto.
// The TLS itself is rustls — writing a TLS stack from scratch is not the point here.
pub fn client_config() -> Arc<ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_builds() {
        // Just that the roots load and the config comes up — the real
        // handshake gets exercised against a live server, not in tests.
        let _config = client_config();
    }

    // Proves the TLS handshake works against a local server. Ignored by
    // default: it needs openssl and throwaway certs (never committed).
    //
    //   openssl req -x509 -newkey rsa:2048 -keyout /tmp/estela-tls/key.pem \
    //       -out /tmp/estela-tls/cert.pem -days 2 -nodes -subj "/CN=127.0.0.1" \
    //       -addext "subjectAltName=IP:127.0.0.1"
    //   openssl x509 -in /tmp/estela-tls/cert.pem -outform DER -out /tmp/estela-tls/cert.der
    //   ESTELA_TLS_CERT_DER=/tmp/estela-tls/cert.der ESTELA_TLS_KEY=/tmp/estela-tls/key.pem \
    //       cargo test -p estela-net tls::tests::handshake -- --ignored --nocapture
    #[test]
    #[ignore]
    fn handshake_with_local_openssl_server() {
        use rustls::pki_types::{CertificateDer, ServerName};
        use rustls::{ClientConnection, StreamOwned};
        use std::io::{Read, Write};
        use std::net::TcpStream;
        use std::process::Command;

        let cert_der = std::env::var("ESTELA_TLS_CERT_DER")
            .expect("set ESTELA_TLS_CERT_DER to a DER cert for 127.0.0.1");
        let key_pem = std::env::var("ESTELA_TLS_KEY").expect("set ESTELA_TLS_KEY");
        let cert_pem = cert_der.replace(".der", ".pem");
        const PORT: u16 = 18443;

        let mut server = Command::new("openssl")
            .args([
                "s_server",
                "-accept",
                &format!("127.0.0.1:{PORT}"),
                "-cert",
                &cert_pem,
                "-key",
                &key_pem,
                "-www",
                "-quiet",
            ])
            .spawn()
            .expect("openssl s_server failed to start");

        let result = (|| -> Result<String, Box<dyn std::error::Error>> {
            // Wait for the listener to come up.
            let mut tcp = None;
            for _ in 0..50 {
                match TcpStream::connect(format!("127.0.0.1:{PORT}")) {
                    Ok(stream) => {
                        tcp = Some(stream);
                        break;
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
                }
            }
            let tcp = tcp.ok_or("server never listened")?;
            tcp.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;

            let mut roots = rustls::RootCertStore::empty();
            let der = std::fs::read(&cert_der)?;
            roots.add(CertificateDer::from_slice(&der))?;
            let config = Arc::new(
                ClientConfig::builder()
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
            );
            let name = ServerName::try_from("127.0.0.1")?;
            let mut stream = StreamOwned::new(ClientConnection::new(config, name)?, tcp);
            stream.write_all(b"GET / HTTP/1.0\r\n\r\n")?;
            let mut body = String::new();
            stream.read_to_string(&mut body)?;
            Ok(body)
        })();

        let _ = server.kill();
        let _ = server.wait();

        let body = result.expect("TLS handshake or exchange failed");
        assert!(
            body.contains("HTTP/1.0 200"),
            "unexpected response from s_server: {body}"
        );
    }
}
