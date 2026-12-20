/// Maximum gap between confirmed workspace bundle writes.
pub const SEED_IDLE: std::time::Duration = std::time::Duration::from_secs(60);
/// Absolute bound across all seed attempts and checkout.
pub const SEED_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// Authenticated status (GET) and suffix upload (POST).
pub const SEED_PATH: &str = "/v1/workspace/seed";
/// Authenticated GET of one of the agent's branches, `?branch=aura/...`,
/// as a git bundle of the commits past what the hub seeded
/// ([`crate::workspace::HUB_HEAD_REF`]): how a machine without `origin`
/// hands a shipped branch to its hub. `204` when the branch has none.
pub const BRANCH_BUNDLE_PATH: &str = "/v1/workspace/branch-bundle";
/// Largest branch bundle a node serves and a hub takes.
pub const BRANCH_BUNDLE_LIMIT: u64 = 64 * 1024 * 1024;
/// Response header of a branch bundle: the commit the branch points at.
pub const BRANCH_TIP_HEADER: &str = "x-aura-commit";
/// Response header of a branch bundle: how many commits it holds.
pub const BRANCH_COUNT_HEADER: &str = "x-aura-commits";
