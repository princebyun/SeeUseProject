//! Human-readable descriptions of HTTP transport errors.
//!
//! `reqwest` 0.12 renders a transport failure as just
//! `error sending request for url (...)` and keeps the real cause
//! (`operation timed out`, DNS failure, refused connection, TLS error) in
//! `Error::source()`. These helpers keep the whole cause chain so the UI shows
//! *why* a request failed, and add a hint for connection failures: the typical
//! symptom of being offline or of an endpoint firewall that blocks the app.

use std::error::Error as StdError;

/// Appended to errors where the request timed out or no connection could be established.
pub const CONNECTION_FAILURE_HINT: &str = "네트워크 연결 실패: 인터넷 연결을 확인하세요. \
회사 PC라면 보안 프로그램(방화벽)이 UsagePulse의 인터넷 연결을 차단하고 있을 수 있으니 \
보안 담당자에게 허용을 요청하세요.";

/// Joins an error with all of its `source()` causes: `outer: cause: root cause`.
///
/// A cause whose text already appears in the message is skipped, so wrappers that
/// repeat their inner error are not printed twice.
pub fn format_error_chain(err: &(dyn StdError + 'static)) -> String {
    let mut message = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        let text = cause.to_string();
        if !text.is_empty() && !message.contains(&text) {
            message.push_str(": ");
            message.push_str(&text);
        }
        source = cause.source();
    }
    message
}

/// Describes a `reqwest` error with its full cause chain, adding
/// [`CONNECTION_FAILURE_HINT`] when the request timed out or the connection
/// could not be established.
pub fn describe_reqwest_error(err: &reqwest::Error) -> String {
    let chain = format_error_chain(err);
    if err.is_timeout() || err.is_connect() {
        format!("{chain} ({CONNECTION_FAILURE_HINT})")
    } else {
        chain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Debug)]
    struct Layer {
        message: &'static str,
        source: Option<Box<Layer>>,
    }

    impl fmt::Display for Layer {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.message)
        }
    }

    impl StdError for Layer {
        fn source(&self) -> Option<&(dyn StdError + 'static)> {
            self.source
                .as_deref()
                .map(|inner| inner as &(dyn StdError + 'static))
        }
    }

    fn layer(message: &'static str, source: Option<Layer>) -> Layer {
        Layer {
            message,
            source: source.map(Box::new),
        }
    }

    fn client_with_timeout(timeout: Duration) -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .expect("test client")
    }

    #[test]
    fn joins_every_cause_and_skips_repeated_text() {
        let err = layer(
            "error sending request for url (https://oauth2.googleapis.com/token)",
            Some(layer(
                "client error (Connect)",
                Some(layer(
                    "client error (Connect)",
                    Some(layer("operation timed out", None)),
                )),
            )),
        );
        assert_eq!(
            format_error_chain(&err),
            "error sending request for url (https://oauth2.googleapis.com/token): \
             client error (Connect): operation timed out"
        );
    }

    #[tokio::test]
    async fn stalled_connection_reports_timeout_cause_and_hint() {
        // Accepts the TCP connection but never answers, like a silently dropped network path.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
        });

        let err = client_with_timeout(Duration::from_millis(300))
            .get(format!("http://{addr}/token"))
            .send()
            .await
            .unwrap_err();
        server.abort();

        let message = describe_reqwest_error(&err);
        assert!(err.is_timeout(), "{message}");
        assert!(
            message.starts_with(&format!("error sending request for url (http://{addr}/token)")),
            "{message}"
        );
        assert!(message.contains(": operation timed out"), "{message}");
        assert!(message.ends_with(&format!("({CONNECTION_FAILURE_HINT})")), "{message}");
    }

    #[tokio::test]
    async fn refused_connection_reports_os_cause_and_hint() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener); // nothing listens on this port any more

        let err = client_with_timeout(Duration::from_secs(10))
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err();

        let message = describe_reqwest_error(&err);
        assert!(err.is_connect(), "{message}");
        let without_hint = message
            .strip_suffix(&format!(" ({CONNECTION_FAILURE_HINT})"))
            .expect("connection failures carry the hint");
        assert!(
            without_hint.len() > err.to_string().len(),
            "the OS-level cause must follow the top-level message: {message}"
        );
    }

    #[tokio::test]
    async fn decode_error_reports_parser_cause_without_network_hint() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = socket.read(&mut request).await;
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                      Content-Length: 9\r\nConnection: close\r\n\r\nnot json!",
                )
                .await
                .unwrap();
        });

        let err = client_with_timeout(Duration::from_secs(10))
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap_err();
        server.await.unwrap();

        let message = describe_reqwest_error(&err);
        assert!(err.is_decode(), "{message}");
        assert!(message.starts_with("error decoding response body: "), "{message}");
        assert!(!message.contains(CONNECTION_FAILURE_HINT), "{message}");
    }
}
