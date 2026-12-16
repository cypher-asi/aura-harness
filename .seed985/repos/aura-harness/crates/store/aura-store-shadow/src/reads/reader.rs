//! The `aura-db-reads` thread: Postgres reads for a caller that can't
//! await.
//!
//! [`ReadStore`](aura_store_record::ReadStore) is synchronous, and its
//! callers run on blocking threads and on the runtime alike, while a sqlx
//! pool belongs to the runtime that made it. So the reader owns a thread
//! with a current-thread runtime and its own pool; callers send a
//! [`Request`] and wait at most [`TIMEOUT`] for the answer. Each request
//! runs as a task, so reads overlap up to the pool's size; a request whose
//! caller has given up is dropped unread.

use aura_db::{scan, AgentKey, DbError, PgPool, RecordRow, Tenant, TenantTx};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Longest a caller waits for Postgres, and a query runs.
pub(crate) const TIMEOUT: Duration = Duration::from_millis(500);

/// One scan: up to `limit` rows of `agent` from `from`.
pub(crate) struct Request {
    pub(crate) agent: AgentKey,
    pub(crate) from: u64,
    pub(crate) limit: u32,
    /// After this the caller has read locally: don't bother
    pub(crate) deadline: Instant,
    pub(crate) reply: std_mpsc::SyncSender<Result<Vec<RecordRow>, DbError>>,
}

/// Why a read didn't come back.
#[derive(Debug)]
pub(crate) enum Failure {
    /// No answer within [`TIMEOUT`], or the thread is gone.
    Timeout,
    /// Postgres answered with an error.
    Db(DbError),
}

/// The caller's end of the reader thread.
pub(crate) struct Reader {
    requests: mpsc::UnboundedSender<Request>,
    /// Set once the thread's pool is connected
    connected: Arc<AtomicBool>,
}

impl Reader {
    /// Start the thread, connecting with `connect` for `tenant`. Returns
    /// at once; `connected` reports the connection's outcome once.
    pub(crate) fn start<F, Fut>(
        tenant: Tenant,
        connect: F,
        connected: std_mpsc::SyncSender<Result<(), String>>,
    ) -> std::io::Result<Self>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<PgPool, DbError>>,
    {
        let (requests, inbox) = mpsc::unbounded_channel();
        let flag = Arc::new(AtomicBool::new(false));
        let thread_flag = Arc::clone(&flag);
        std::thread::Builder::new()
            .name("aura-db-reads".to_string())
            .spawn(move || serve(tenant, connect, inbox, &thread_flag, &connected))?;
        Ok(Self {
            requests,
            connected: flag,
        })
    }

    /// Whether the thread's pool is connected and the thread runs.
    pub(crate) fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire) && !self.requests.is_closed()
    }

    /// Up to `limit` rows of `agent` from `from`, within [`TIMEOUT`].
    pub(crate) fn scan(
        &self,
        agent: AgentKey,
        from: u64,
        limit: u32,
    ) -> Result<Vec<RecordRow>, Failure> {
        let (reply, answer) = std_mpsc::sync_channel(1);
        let deadline = Instant::now() + TIMEOUT;
        let request = Request {
            agent,
            from,
            limit,
            deadline,
            reply,
        };
        self.requests.send(request).map_err(|_| Failure::Timeout)?;
        match answer.recv_timeout(TIMEOUT) {
            Ok(Ok(rows)) => Ok(rows),
            Ok(Err(err)) => Err(Failure::Db(err)),
            Err(_) => Err(Failure::Timeout),
        }
    }
}

/// The thread: a runtime, the pool, then each request as a task until
/// every sender is gone.
fn serve<F, Fut>(
    tenant: Tenant,
    connect: F,
    mut inbox: mpsc::UnboundedReceiver<Request>,
    connected: &AtomicBool,
    told: &std_mpsc::SyncSender<Result<(), String>>,
) where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<PgPool, DbError>>,
{
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = told.try_send(Err(format!("starting its runtime: {err}")));
            return;
        }
    };
    runtime.block_on(async move {
        let pool = match connect().await {
            Ok(pool) => pool,
            Err(err) => {
                tracing::warn!(error = %err, "Postgres reads couldn't connect; reading locally");
                let _ = told.try_send(Err(err.to_string()));
                return;
            }
        };
        connected.store(true, Ordering::Release);
        // Nobody may be waiting to hear: the app doesn't.
        let _ = told.try_send(Ok(()));
        while let Some(request) = inbox.recv().await {
            if Instant::now() < request.deadline {
                tokio::spawn(answer(pool.clone(), tenant, request));
            }
        }
        pool.close().await;
    });
}

/// Run `request` and send its rows back, if its caller still waits.
async fn answer(pool: PgPool, tenant: Tenant, request: Request) {
    let rows = tokio::time::timeout(TIMEOUT, read(&pool, tenant, &request)).await;
    let rows = rows.unwrap_or_else(|_| {
        Err(DbError::Timeout {
            what: "read the record",
            target: "Postgres".to_string(),
            after: TIMEOUT,
        })
    });
    // The caller may have read locally already; then nobody listens.
    let _ = request.reply.try_send(rows);
}

async fn read(pool: &PgPool, tenant: Tenant, request: &Request) -> Result<Vec<RecordRow>, DbError> {
    let mut tx = TenantTx::begin(pool, tenant).await?;
    scan(&mut tx, request.agent, request.from, request.limit).await
}
