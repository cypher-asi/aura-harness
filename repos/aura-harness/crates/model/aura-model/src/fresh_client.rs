//! An HTTP client whose kept connections can be dropped.
//!
//! A provider keeps its connections open between calls. On a cloud
//! machine a proxy between the node and the provider swaps the plan
//! token into each request, and may have tied an open connection to the
//! token it knew when the connection opened. [`ClientSlot::renew`] makes
//! the next call open a new one.
//!
//! ## Invariants
//!
//! - A call under way keeps the client it took and ends on it.
//! - A client that can't be built again keeps the one in use.

use std::sync::{PoisonError, RwLock};

use tracing::warn;

type Build = Box<dyn Fn() -> reqwest::Result<reqwest::Client> + Send + Sync>;

/// A `reqwest` client and how to build it again.
pub(crate) struct ClientSlot {
    build: Build,
    current: RwLock<reqwest::Client>,
}

impl ClientSlot {
    /// A slot holding the client `build` makes.
    ///
    /// # Errors
    ///
    /// When `build` fails.
    pub(crate) fn new(
        build: impl Fn() -> reqwest::Result<reqwest::Client> + Send + Sync + 'static,
    ) -> reqwest::Result<Self> {
        let current = RwLock::new(build()?);
        Ok(Self {
            build: Box::new(build),
            current,
        })
    }

    /// The client to send the next request with (a cheap handle).
    pub(crate) fn get(&self) -> reqwest::Client {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Use a new client from now on: its first request opens a new
    /// connection, and the old one's idle connections close once the
    /// calls still holding it end.
    pub(crate) fn renew(&self) {
        match (self.build)() {
            Ok(client) => {
                *self.current.write().unwrap_or_else(PoisonError::into_inner) = client;
            }
            Err(error) => {
                warn!(%error, "Could not build a new HTTP client; keeping the connections in use");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClientSlot;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serve keep-alive HTTP/1.1 on a local port, counting connections.
    async fn serve() -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}/", listener.local_addr().expect("addr"));
        let opened = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&opened);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = [0_u8; 2048];
                    let mut seen = Vec::new();
                    while let Ok(n) = stream.read(&mut buf).await {
                        if n == 0 {
                            return;
                        }
                        seen.extend_from_slice(&buf[..n]);
                        if seen.ends_with(b"\r\n\r\n") {
                            seen.clear();
                            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                            if stream.write_all(answer).await.is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        (url, opened)
    }

    async fn get(slot: &ClientSlot, url: &str) {
        let body = slot.get().get(url).send().await.expect("send");
        assert_eq!(body.text().await.expect("body"), "ok");
    }

    #[tokio::test]
    async fn a_renewed_slot_opens_a_new_connection() {
        let (url, opened) = serve().await;
        let slot = ClientSlot::new(|| reqwest::Client::builder().no_proxy().build()).expect("slot");

        get(&slot, &url).await;
        get(&slot, &url).await;
        assert_eq!(opened.load(Ordering::SeqCst), 1, "the connection is kept");

        slot.renew();
        get(&slot, &url).await;
        assert_eq!(opened.load(Ordering::SeqCst), 2, "a new one after renew");
    }
}
