//! The variables a queue check case clears before it runs the script.

/// Run under the queue, these tests inherit its variables: the case
/// decides them, so each is cleared first.
pub(super) const INHERITED: [&str; 25] = [
    "AURA_QUEUE_BASE",
    // What the queue's jail sets (aura_exec_merge_queue::jail).
    "AURA_QUEUE_OFFLINE",
    "AURA_QUEUE_INSTALL",
    "AURA_QUEUE_CONTAINER",
    "AURA_QUEUE_SELECT",
    "AURA_QUEUE_BATCH",
    "AURA_QUEUE_NEXTEST",
    "AURA_QUEUE_FMT",
    "AURA_QUEUE_TESTS",
    "AURA_QUEUE_TIP",
    "QUEUE_CHECK_STUB_NEXTEST",
    "QUEUE_CHECK_NO_RUSTFMT",
    "QUEUE_CHECK_REAL_FMT",
    "AURA_QUEUE_CLIPPY",
    "QUEUE_CHECK_NO_CLIPPY",
    "QUEUE_CHECK_CLIPPY_WARNS",
    "QUEUE_CHECK_RECORD_CLIPPY",
    "AURA_QUEUE_POLICY",
    "QUEUE_CHECK_RECORD_POLICY",
    "QUEUE_CHECK_POLICY_FAILS",
    "QUEUE_CHECK_NO_POLICY_TOOL",
    "QUEUE_CHECK_FAIL_ONCE",
    "CARGO_DB_URLS",
    "AURA_DB_TEST_URL",
    "DATABASE_URL",
];
