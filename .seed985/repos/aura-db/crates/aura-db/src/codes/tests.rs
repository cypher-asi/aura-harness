use super::ASSIGNED;
use std::collections::HashSet;

/// The codes that had landed when [`ASSIGNED`] replaced the `Table` enum
/// (#308, #311). Never edited: a line here that leaves [`ASSIGNED`] or
/// changes in it means a landed code moved, and every row stored under
/// it would read as another table's.
const LANDED: &[(i16, &str)] = &[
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
    (40, "merge_queues"),
    (41, "merge_history"),
    (110, "trace_runs"),
    (111, "trace_steps"),
    (112, "trace_index"),
];

#[test]
fn every_code_and_every_name_is_given_out_once() {
    let codes: HashSet<i16> = ASSIGNED.iter().map(|&(code, _)| code).collect();
    let names: HashSet<&str> = ASSIGNED.iter().map(|&(_, name)| name).collect();
    assert_eq!(codes.len(), ASSIGNED.len(), "a code given out twice");
    assert_eq!(names.len(), ASSIGNED.len(), "a name given out twice");
}

#[test]
fn every_code_is_positive_and_every_name_snake_case() {
    for &(code, name) in ASSIGNED {
        assert!(code > 0, "{code} {name}");
        let snake = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        assert!(snake, "{code} {name}");
    }
}

#[test]
fn no_landed_code_moves() {
    for landed in LANDED {
        assert!(
            ASSIGNED.contains(landed),
            "{landed:?} landed and must stay in ASSIGNED as it is"
        );
    }
}
