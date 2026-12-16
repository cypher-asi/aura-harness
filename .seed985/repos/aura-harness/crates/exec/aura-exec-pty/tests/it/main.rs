//! aura-exec-pty's tests: the emulator fed bytes directly, OSC 7, and
//! real shells on a PTY.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod emulation;
mod modes;
mod osc7;
mod session;
mod speed;
