//! The system's file picker, for the input's `+`, Alt+A and `/attach`.
//!
//! A picker holds its thread until the user picks or closes it, so it
//! runs on a thread of its own and wakes the loop with what was picked.
//! On Linux it is the desktop portal's (`rfd` through ashpd and zbus),
//! which works under Flatpak and any desktop that has a portal.

use super::Wake;
use std::path::PathBuf;
use winit::event_loop::EventLoopProxy;

/// Open the picker for the tab with id `tab`; the files picked come back
/// as [`Wake::FilesPicked`].
pub(super) fn open(tab: u64, proxy: EventLoopProxy<Wake>) {
    let started = std::thread::Builder::new()
        .name("aura-file-picker".to_string())
        .spawn(move || {
            let paths = pick();
            let _ = proxy.send_event(Wake::FilesPicked { tab, paths });
        });
    if let Err(error) = started {
        tracing::warn!(%error, "the file picker could not start");
    }
}

/// The files the user picks; none when the picker is closed or there is
/// none to open.
fn pick() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Attach files")
        .pick_files()
        .unwrap_or_default()
}
