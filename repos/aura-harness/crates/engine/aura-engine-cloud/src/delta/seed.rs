/// Maximum gap between confirmed workspace bundle writes.
pub const SEED_IDLE: std::time::Duration = std::time::Duration::from_secs(60);
/// Absolute bound across all seed attempts and checkout.
pub const SEED_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// Authenticated status (GET) and suffix upload (POST).
pub const SEED_PATH: &str = "/v1/workspace/seed";
