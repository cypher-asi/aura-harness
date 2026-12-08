//! The system's file picker, for the input's `+`, Alt+A and `/attach`.
//!
//! A picker holds its thread until the user picks or closes it, so it
//! runs on a thread of its own and wakes the loop with what was picked.
//! On Linux `rfd` opens the desktop portal without a Tokio runtime.
//! If the picker panics, the input asks for a path instead.

use super::Wake;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use winit::event_loop::EventLoopProxy;

/// Open the picker for the tab with id `tab`; the files picked come back
/// as [`Wake::FilesPicked`].
pub(super) fn open(tab: u64, proxy: EventLoopProxy<Wake>) {
    let started = std::thread::Builder::new()
        .name("aura-file-picker".to_string())
        .spawn(move || {
            let picked = guarded(|| futures::executor::block_on(pick()));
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

/// What `pick` gives back, a panic in it turned into `Err` with its
/// message.
fn guarded<T>(pick: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(pick)).map_err(|panic| {
        (panic.downcast_ref::<&str>().map(|s| (*s).to_string()))
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "it stopped unexpectedly".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::guarded;

    #[test]
    fn a_pick_that_panics_comes_back_as_why() {
        let picked: Result<(), String> = guarded(|| panic!("no portal"));
        assert_eq!(picked, Err("no portal".to_string()));
        let picked: Result<(), String> = guarded(|| panic!("{} portal", "no"));
        assert_eq!(picked, Err("no portal".to_string()));
        assert_eq!(guarded(|| 1), Ok(1));
    }
}
