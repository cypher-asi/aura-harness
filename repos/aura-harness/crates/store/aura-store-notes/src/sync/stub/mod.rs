//! A stub of aura-api's notes routes for tests: an HTTP server on
//! localhost that keeps the `/v1/notes` contract in memory
//! ([`StubState`]). It checks the bearer against [`StubState::tokens`]
//! (each token a user of its own), paths, hashes and names, versions and
//! tombstones, the seq and paging, each user's contents, the object limit
//! and the quota, and answers errors as `{"error":{"code","message"}}`.
//!
//! Compiled in rather than behind a feature, per the repo's rule on test
//! helpers; nothing outside tests starts one.

mod routes;
mod store;

pub use store::StubState;

use crate::sync::naming::sha256_hex;
use std::sync::{Arc, Mutex, MutexGuard};

/// A running stub cloud; it stops when dropped.
pub struct StubCloud {
    url: String,
    state: Arc<Mutex<StubState>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StubCloud {
    /// Start a stub that takes the token `token`.
    ///
    /// # Errors
    /// When it can't bind a local port or start its thread.
    pub fn start(token: &str) -> std::io::Result<Self> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}", listener.local_addr()?);
        let mut state = StubState::default();
        state.tokens.insert(token.to_owned());
        let state = Arc::new(Mutex::new(state));
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let app = routes::router(Arc::clone(&state));
        let thread = std::thread::Builder::new()
            .name("stub-cloud".into())
            .spawn(move || serve(listener, app, stopped))?;
        Ok(Self {
            url,
            state,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// Its origin, as aura-api's.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// What it holds, to look at or change.
    ///
    /// # Panics
    /// When a handler panicked while holding it (a bug in the stub).
    pub fn state(&self) -> MutexGuard<'_, StubState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Take a seq now for a commit that lands later, below cursors read
    /// in between (see [`Self::land_late`]).
    #[must_use]
    pub fn reserve_seq(&self) -> u64 {
        self.state().next_seq()
    }

    /// Land a row of `bytes` at `path` in `library` with a seq taken
    /// earlier, below cursors read since: aura-api serializes commits, so
    /// this stands for a row put back from outside (a restore).
    pub fn land_late(&self, library: &str, path: &str, bytes: &[u8], seq: u64) {
        let hash = sha256_hex(bytes);
        let mut state = self.state();
        let Some(owner) = state.libraries.get(library).map(|l| l.owner.clone()) else {
            return;
        };
        state.objects.insert((owner, hash.clone()), bytes.to_vec());
        let version = state
            .libraries
            .get(library)
            .and_then(|l| l.rows.get(path))
            .map_or(1, |row| row.version + 1);
        state.place_row(library, path, Some(hash), version, seq);
    }

    /// Lose every user's copy of `bytes`, as if it was swept.
    pub fn lose_object(&self, bytes: &[u8]) {
        let hash = sha256_hex(bytes);
        self.state().objects.retain(|(_, held), _| *held != hash);
    }

    /// The bytes of `path` in `library`, when it holds a live row.
    #[must_use]
    pub fn file(&self, library: &str, path: &str) -> Option<Vec<u8>> {
        let state = self.state();
        let stub = state.libraries.get(library)?;
        let hash = stub.rows.get(path)?.sha256.clone()?;
        state.objects.get(&(stub.owner.clone(), hash)).cloned()
    }

    /// The id of the library called `name`.
    #[must_use]
    pub fn library_named(&self, name: &str) -> Option<String> {
        let state = self.state();
        let found = state.libraries.values().find(|l| l.library.name == name)?;
        Some(found.library.id.clone())
    }

    /// The row of `path` in `library`.
    #[must_use]
    pub fn row(&self, library: &str, path: &str) -> Option<crate::sync::wire::FileEntry> {
        self.state().libraries.get(library)?.rows.get(path).cloned()
    }
}

impl Drop for StubCloud {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(
    listener: std::net::TcpListener,
    app: axum::Router,
    stopped: tokio::sync::oneshot::Receiver<()>,
) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        tracing::warn!("the stub cloud's runtime didn't start");
        return;
    };
    runtime.block_on(async move {
        let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
            return;
        };
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await;
    });
}
