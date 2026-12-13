//! Every `keyed_rows` code given out ([`ASSIGNED`]), so two stores never
//! store their rows under one `kind`.
//!
//! This file is merged by union (`.gitattributes`): two branches that
//! each add a line merge cleanly in either order. So add your store's
//! lines, one `(code, "name"),` per table, and never edit or move a line:
//! a code is stored in every copied row and must not change once it
//! lands. Take a code no line has; ranges needn't be contiguous. The
//! store declares the same code and name with `aura_db::Table::new` in
//! its own module, and its crate's tests check the two agree.
//!
//! The order of the lines doesn't matter.

/// Every code given out, with its table's name, built or not.
pub const ASSIGNED: &[(i16, &str)] = &[
    (1, "agents"),
    (2, "projects"),
    (3, "registry_meta"),
    (4, "runtime_capabilities"),
    (5, "user_tool_defaults"),
    (6, "memories"),
    (7, "channels"),
    (8, "channel_members"),
    (9, "channel_posts"),
    (10, "workflows"),
    (11, "workflow_runs"),
    (12, "workflow_run_events"),
    (13, "process_history"),
    (14, "approval_rules"),
    (15, "owed_reports"),
    (16, "integrations"),
    (17, "integration_secrets"),
    (18, "gate_attempts"),
    (19, "gate_replay_criteria"),
    (20, "sessions"),
    (21, "chat_notes"),
    (22, "file_checkpoints"),
    (25, "cloud_placements"),
    (26, "cloud_snapshots"),
    (27, "cloud_saved_patches"),
    (28, "vault_entries"),
    (29, "vault_audit"),
    (30, "integration_spend"),
    (40, "merge_queues"),
    (41, "merge_history"),
    (42, "release_feed"),
    (43, "note_entities"),
    (44, "note_chat_archive"),
    (110, "trace_runs"),
    (111, "trace_steps"),
    (112, "trace_index"),
    (50, "device_states"),
    (51, "device_commands"),
    (52, "hubs"),
    (53, "hub_grants"),
    (54, "hub_jtis"),
    (55, "hub_audit"),
    (56, "cloud_hub_makes"),
    (57, "github_links"),
];

#[cfg(test)]
mod tests;
