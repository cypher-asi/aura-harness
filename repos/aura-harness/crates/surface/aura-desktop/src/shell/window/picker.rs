//! The system's file picker, for the input's `+`, Alt+A and `/attach`.
//!
//! A picker holds its thread until the user picks or closes it, so it
//! runs on a thread of its own and wakes the loop with what was picked.
//! On Linux it is the desktop portal's (`rfd` through ashpd and zbus),
//! which works under Flatpak and any desktop that has a portal.
//!
//! zbus is built with tokio as its only runtime: it opens the portal's
//! socket with `tokio::task::spawn_blocking` and reads it from a task
//! `tokio::spawn` starts, both of which panic on a thread with no tokio
//! runtime. ashpd keeps that connection for the whole process, so its
//! reading task must outlive one pick: the picker awaits rfd's async
//! dialog on a runtime of its own that lives as long as the process
//! ([`run`]). A picker that still fails, or panics, comes back as
//! `Err` and the input asks for a path instead.

use super::Wake;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::runtime::Runtime;
use winit::event_loop::EventLoopProxy;

/// Open the picker for the tab with id `tab`; the files picked come back
/// as [`Wake::FilesPicked`].
pub(super) fn open(tab: u64, proxy: EventLoopProxy<Wake>) {
    let started = std::thread::Builder::new()
        .name("aura-file-picker".to_string())
        .spawn(move || {
            let picked = guarded(|| run(pick()));
            if let Err(error) = &picked {
                tracing::warn!(%error, "the file picker failed");
            }
            let _ = proxy.send_event(Wake::FilesPicked { tab, picked });
        });
    if let Err(error) = started {
        tracing::warn!(%error, "the file picker could not start");
    }
}

/// The files the user picks; none when the picker is closed or there is
/// none to open.
async fn pick() -> Vec<PathBuf> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Attach files")
        .pick_files()
        .await;
    picked
        .unwrap_or_default()
        .iter()
        .map(|file| file.path().to_path_buf())
        .collect()
}

/// `future` run to its end on the picker's runtime, which the tasks it
/// spawns keep running on after it ends. `Err` when there is no runtime.
pub(super) fn run<F: Future>(future: F) -> Result<F::Output, String> {
    Ok(runtime()?.block_on(future))
}

/// The picker's runtime, made the first time a picker opens: one worker
/// thread, enough for the portal's connection.
fn runtime() -> Result<&'static Runtime, String> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    let made = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("aura-file-picker-io")
            .enable_all()
            .build()
            .map_err(|error| format!("no runtime for it: {error}"))
    });
    made.as_ref().map_err(Clone::clone)
}

/// What `pick` gives back, a panic in it turned into `Err` with its
/// message.
pub(super) fn guarded<T>(pick: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(pick)).unwrap_or_else(|panic| {
        let why = (panic.downcast_ref::<&str>().map(|s| (*s).to_string()))
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "it stopped unexpectedly".to_string());
        Err(why)
    })
}

#[cfg(test)]
mod tests {
    use super::{guarded, run};

    #[test]
    fn a_pick_off_the_window_thread_can_do_what_zbus_does() {
        // What panicked before: blocking work and a task spawned on
        // tokio, from a plain thread with no runtime of its own.
        let done = std::thread::spawn(|| {
            run(async {
                let blocking = tokio::task::spawn_blocking(|| 2).await.unwrap();
                let spawned = tokio::spawn(async { 3 }).await.unwrap();
                blocking + spawned
            })
        })
        .join()
        .expect("the thread does not panic");
        assert_eq!(done, Ok(5));
    }

    #[test]
    fn a_task_a_pick_left_running_still_runs_for_the_next() {
        // ashpd keeps its connection, and the task reading it, for good.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<u32>();
        let (back, mut answers) = tokio::sync::mpsc::unbounded_channel::<u32>();
        run(async move {
            tokio::spawn(async move {
                while let Some(n) = rx.recv().await {
                    let _ = back.send(n * 2);
                }
            });
        })
        .unwrap();
        let answer = std::thread::spawn(move || {
            run(async move {
                tx.send(21).unwrap();
                answers.recv().await
            })
        })
        .join()
        .unwrap();
        assert_eq!(answer, Ok(Some(42)));
    }

    #[test]
    fn a_pick_that_panics_comes_back_as_why() {
        let picked: Result<(), String> = guarded(|| panic!("no portal"));
        assert_eq!(picked, Err("no portal".to_string()));
        let picked: Result<(), String> = guarded(|| panic!("{} portal", "no"));
        assert_eq!(picked, Err("no portal".to_string()));
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }
}
