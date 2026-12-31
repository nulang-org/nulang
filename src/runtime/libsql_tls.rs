//! HTTP(S) connector for remote libSQL databases.
//!
//! `libsql`'s `tls` feature is pinned to rustls 0.22, which is end-of-life and
//! has unpatched certificate validation advisories. This connector does the
//! same job with the rustls 0.23 that the rest of Nulang uses: system root
//! certificates, `http` and `https` URLs, and HTTP/1.1 only.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use hyper::client::connect::{Connected, Connection};
use hyper::client::HttpConnector;
use hyper::service::Service;
use hyper::Uri;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
pub(super) struct RemoteConnector {
    http: HttpConnector,
    tls: TlsConnector,
}

impl RemoteConnector {
    /// Trust the operating system's root certificates.
    pub(super) fn with_native_roots() -> io::Result<Self> {
        let loaded = rustls_native_certs::load_native_certs();
        for error in &loaded.errors {
            tracing::warn!("skipping an unreadable system root certificate: {error}");
        }
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(loaded.certs);
        Self::with_roots(roots)
    }

    fn with_roots(roots: RootCertStore) -> io::Result<Self> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        // No ALPN is offered, so the server cannot select HTTP/2.
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_nodelay(true);
        Ok(Self {
            http,
            tls: TlsConnector::from(Arc::new(config)),
        })
    }
}

impl Service<Uri> for RemoteConnector {
    type Response = RemoteStream;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<RemoteStream, BoxError>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.http.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let https = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            other => {
                let message = format!("unsupported libSQL URL scheme: {other:?}");
                return Box::pin(async move { Err(message.into()) });
            }
        };
        // `Uri` keeps the brackets around IPv6 hosts; certificates do not.
        let host = uri.host().unwrap_or_default();
        let host = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let tls = self.tls.clone();
        let connecting = self.http.call(uri);
        Box::pin(async move {
            if !https {
                return Ok(RemoteStream::Plain(connecting.await?));
            }
            let name = ServerName::try_from(host)?;
            let stream = tls.connect(name, connecting.await?).await?;
            Ok(RemoteStream::Tls(Box::new(stream)))
        })
    }
}

pub(super) enum RemoteStream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl Connection for RemoteStream {
    fn connected(&self) -> Connected {
        match self {
            Self::Plain(stream) => stream.connected(),
            Self::Tls(stream) => stream.get_ref().0.connected(),
        }
    }
}

impl AsyncRead for RemoteStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for RemoteStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Read one request, answer 401, and return the request head.
    async fn answer_unauthorized(mut stream: impl AsyncRead + AsyncWrite + Unpin) -> String {
        let mut head = Vec::new();
        let mut buf = [0u8; 1024];
        while !head.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = stream.read(&mut buf).await.unwrap();
            assert!(read > 0, "connection closed before the request head");
            head.extend_from_slice(&buf[..read]);
        }
        let reply = b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        stream.write_all(reply).await.unwrap();
        stream.flush().await.unwrap();
        String::from_utf8_lossy(&head).to_ascii_lowercase()
    }

    /// Run `SELECT 1` against a loopback server whose certificate names
    /// `cert_name`. Returns the request head the server saw, if the handshake
    /// got that far, and the client's error text.
    fn exchange(scheme: &str, cert_name: &str, trusted: bool) -> (Option<String>, String) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let identity = rcgen::generate_simple_self_signed(vec![cert_name.to_string()]).unwrap();
        let cert: CertificateDer<'static> = identity.cert.der().clone();
        let key = PrivateKeyDer::try_from(identity.signing_key.serialize_der()).unwrap();
        let mut roots = RootCertStore::empty();
        if trusted {
            roots.add(cert.clone()).unwrap();
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap();
        // Prefer HTTP/2 if the client offers it, so an ALPN regression shows.
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let https = scheme == "https";

        runtime.block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                if !https {
                    return Some(answer_unauthorized(stream).await);
                }
                match acceptor.accept(stream).await {
                    Ok(stream) => Some(answer_unauthorized(stream).await),
                    Err(_) => None,
                }
            });
            let url = format!("{scheme}://127.0.0.1:{port}");
            let connection = libsql::Builder::new_remote(url, "fixture-token".to_string())
                .connector(RemoteConnector::with_roots(roots).unwrap())
                .build()
                .await
                .unwrap()
                .connect()
                .unwrap();
            let limit = Duration::from_secs(20);
            let error = tokio::time::timeout(limit, connection.execute("SELECT 1", ()))
                .await
                .unwrap()
                .unwrap_err();
            let head = tokio::time::timeout(limit, server).await.unwrap().unwrap();
            (head, format!("{error:?}"))
        })
    }

    #[test]
    fn test_https_with_trusted_certificate_reaches_server_over_http1() {
        let (head, error) = exchange("https", "127.0.0.1", true);
        let head = head.expect("handshake must succeed");
        assert!(head.starts_with("post "), "{head}");
        assert!(head.contains(" http/1.1\r\n"), "{head}");
        assert!(
            head.contains("authorization: bearer fixture-token"),
            "{head}"
        );
        assert!(error.contains("401"), "{error}");
    }

    #[test]
    fn test_https_with_untrusted_certificate_is_refused() {
        let (head, error) = exchange("https", "127.0.0.1", false);
        assert!(head.is_none(), "the token must not be sent: {head:?}");
        assert!(error.contains("UnknownIssuer"), "{error}");
    }

    #[test]
    fn test_https_with_wrong_host_name_is_refused() {
        let (head, error) = exchange("https", "other.example", true);
        assert!(head.is_none(), "the token must not be sent: {head:?}");
        assert!(error.contains("not valid for name"), "{error}");
    }

    #[test]
    fn test_plain_http_url_still_works() {
        let (head, error) = exchange("http", "127.0.0.1", true);
        assert!(head.expect("request").starts_with("post "));
        assert!(error.contains("401"), "{error}");
    }

    #[test]
    fn test_other_schemes_are_refused() {
        let mut connector = RemoteConnector::with_roots(RootCertStore::empty()).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(connector.call(Uri::from_static("ftp://localhost/")));
        assert!(result.is_err());
    }
}
