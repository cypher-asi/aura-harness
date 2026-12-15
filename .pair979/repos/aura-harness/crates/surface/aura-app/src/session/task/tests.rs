use super::*;
use aura_core_types::AgentId;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Started no background commands.
struct NoBackground;

impl BackgroundProcessHook for NoBackground {
    fn log_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }

    fn adopt(
        &self,
        _agent: AgentId,
        _process: aura_exec_tools::BackgroundProcess,
    ) -> Result<(), String> {
        Err("not in this test".into())
    }
}

/// A session task whose event loop is `event_loop`, given the quit
/// token.
fn session_task<F, Fut>(event_loop: F) -> SessionTask
where
    F: FnOnce(CancellationToken) -> Fut,
    Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
{
    session_task_with(Arc::new(NoBackground), event_loop)
}

/// [`session_task`] whose agents started the commands of `background`.
fn session_task_with<F, Fut>(
    background: Arc<dyn BackgroundProcessHook>,
    event_loop: F,
) -> SessionTask
where
    F: FnOnce(CancellationToken) -> Fut,
    Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
{
    let quit = CancellationToken::new();
    SessionTask::running(Running {
        handle: tokio::spawn(event_loop(quit.clone())),
        stopping_background: stop_background_on_quit(Arc::clone(&background), quit.clone()),
        background,
        quit,
    })
}

/// The bug behind "cancelled a turn, closed the app, and lost the
/// data": `finish` aborted the loop while it was still running, so
/// turns cancelled at quit never got to save their sessions.
#[tokio::test(start_paused = true)]
async fn finish_lets_the_event_loop_shut_down_instead_of_aborting_it() {
    let saved = Arc::new(AtomicBool::new(false));
    let loop_saved = Arc::clone(&saved);
    let task = session_task(move |quit| async move {
        quit.cancelled().await;
        // Its cancelled turns end and save their sessions.
        tokio::time::sleep(Duration::from_secs(2)).await;
        loop_saved.store(true, Ordering::SeqCst);
        Ok(())
    });

    task.finish().await.unwrap();

    assert!(
        saved.load(Ordering::SeqCst),
        "the loop was told to quit and allowed to finish"
    );
}

#[tokio::test(start_paused = true)]
async fn finish_aborts_an_event_loop_that_does_not_shut_down_in_time() {
    let (alive, aborted) = tokio::sync::oneshot::channel::<()>();
    let task = session_task(move |_quit| async move {
        // Dropped, closing the channel, when the loop is aborted.
        let _alive = alive;
        std::future::pending::<anyhow::Result<()>>().await
    });
    let started = tokio::time::Instant::now();

    task.finish().await.unwrap();

    assert!(started.elapsed() >= event_loop::FINISH_GRACE);
    let ended = tokio::time::timeout(Duration::from_secs(1), aborted).await;
    assert!(matches!(ended, Ok(Err(_))), "the stuck loop was aborted");
}

#[tokio::test(start_paused = true)]
async fn finish_reports_an_event_loop_that_failed() {
    let task = session_task(|_quit| async { Err(anyhow::anyhow!("store closed")) });

    let error = task.finish().await.unwrap_err();

    assert_eq!(
        format!("{error:#}"),
        "agent event loop failed: store closed"
    );
}

/// One background command, running until it is stopped; stopping it
/// takes `.1`.
struct OneRunning(Arc<AtomicBool>, Duration);

impl BackgroundProcessHook for OneRunning {
    fn log_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }

    fn adopt(
        &self,
        _agent: AgentId,
        _process: aura_exec_tools::BackgroundProcess,
    ) -> Result<(), String> {
        Err("not in this test".into())
    }

    fn running(&self, _agent: Option<AgentId>) -> Vec<aura_exec_tools::BackgroundJob> {
        if self.0.load(Ordering::SeqCst) {
            return Vec::new();
        }
        vec![aura_exec_tools::BackgroundJob {
            id: "1f".into(),
            agent_id: AgentId::new([1; 32]),
            command: "cargo test".into(),
            pid: Some(31),
            log_path: std::env::temp_dir(),
            started_ms: 0,
        }]
    }

    fn kill(&self, _id: &str) -> Result<(), String> {
        std::thread::sleep(self.1);
        self.0.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// A power stop cancels the quit token while the window is open, long
/// before `finish`: an agent's `cargo test` must not hold Cargo's lock
/// while the build is checked.
#[tokio::test]
async fn cancelling_the_quit_token_stops_background_commands() {
    let stopped = Arc::new(AtomicBool::new(false));
    let quit = CancellationToken::new();
    let hook = OneRunning(Arc::clone(&stopped), Duration::ZERO);
    let _watcher = stop_background_on_quit(Arc::new(hook), quit.clone());
    tokio::task::yield_now().await;
    assert!(!stopped.load(Ordering::SeqCst), "not before the quit");

    quit.cancel();

    let waited = tokio::time::timeout(Duration::from_secs(10), async {
        while !stopped.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(waited.is_ok(), "the background command was stopped");
}

/// The loop's shutdown and the background commands' kill run at the same
/// time: quitting takes as long as the slower of them, not the sum.
#[tokio::test]
async fn finish_stops_the_loop_and_the_background_commands_together() {
    let pause = Duration::from_millis(500);
    let stopped = Arc::new(AtomicBool::new(false));
    let hook = Arc::new(OneRunning(Arc::clone(&stopped), pause));
    let task = session_task_with(hook, move |quit| async move {
        quit.cancelled().await;
        tokio::time::sleep(pause).await;
        Ok(())
    });
    let started = std::time::Instant::now();

    task.finish().await.unwrap();

    let took = started.elapsed();
    assert!(stopped.load(Ordering::SeqCst), "the command was killed");
    assert!(took >= pause, "{took:?}");
    assert!(took < pause * 2, "one after the other: {took:?}");
}
