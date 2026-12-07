//! The shared HTTP client for fire-and-forget calls out (zOS, Mixpanel,
//! Anthropic), and the timeout every such request sets.

use std::sync::OnceLock;
use std::time::Duration;

/// Longest any outbound request (connect, send and read) may take.
pub const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(15);

/// One pooled client for the process. Each request sets
/// [`OUTBOUND_TIMEOUT`] itself.
pub fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(reqwest::Client::new)
}
