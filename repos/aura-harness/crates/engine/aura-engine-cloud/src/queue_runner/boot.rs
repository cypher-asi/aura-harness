//! All cloud nodes run the same supervised service. Only the runner
//! arms the watchdog. A clean stop must not fight an explicit restart.

pub use aura_launch::vm::NODE_UNIT;

#[cfg(test)]
mod tests;
