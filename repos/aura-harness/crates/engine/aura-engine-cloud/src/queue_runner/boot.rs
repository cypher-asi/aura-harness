//! All cloud nodes run the same supervised service. Only the runner
//! arms the watchdog. A clean stop must not fight an explicit restart.

/// Service definition before the guest login and home are substituted.
pub const NODE_UNIT: &str = include_str!("../vm/node.service");

#[cfg(test)]
mod tests;
