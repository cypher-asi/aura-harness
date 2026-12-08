#![allow(clippy::unwrap_used)]

use super::*;
use crate::forge::{Forge, RepoSlug};
use serde_json::{json, Value};

/// A forge whose `gh` answers the branch read with `branch` and the
/// rules read with `rules`; any other call fails, as does a `null` answer.
#[cfg(unix)]
fn forge_answering(dir: &std::path::Path, branch: &Value, rules: &Value) -> GhForge {
    let program = dir.join("gh");
    let answer = |value: &Value| {
        if value.is_null() {
            "echo 'gh: Not Found (HTTP 404)' >&2; exit 1".to_string()
        } else {
            format!("echo '{value}'")
        }
    };
    let script = format!(
        "#!/bin/sh\ncase \"$4\" in\n'repos/o/r/branches/main') {} ;;\n\
         'repos/o/r/rules/branches/main?per_page=100&page=1') {} ;;\n*) exit 1 ;;\nesac\n",
        answer(branch),
        answer(rules),
    );
    aura_core_types::test_support::write_executable(&program, &script).unwrap();
    GhForge::new(RepoSlug::from_remote_url("https://github.com/o/r").unwrap()).with_program(program)
}

#[cfg(unix)]
fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(ToString::to_string).collect()
}

#[cfg(unix)]
#[tokio::test]
async fn protection_and_rulesets_both_name_required_checks() {
    let dir = tempfile::tempdir().unwrap();
    let branch = json!({"protected": true, "protection": {"enabled": true,
        "required_status_checks": {"enforcement_level": "everyone",
            "contexts": ["lint"], "checks": [{"context": "lint", "app_id": 15368}]}}});
    let rules = json!([
        {"type": "deletion"},
        {"type": "required_status_checks", "parameters": {
            "strict_required_status_checks_policy": false,
            "required_status_checks": [{"context": "cargo test", "integration_id": 15368}]}}
    ]);
    let forge = forge_answering(dir.path(), &branch, &rules);
    assert_eq!(
        forge.required_checks("main").await.unwrap(),
        names(&["cargo test", "lint"])
    );
}

/// What `cypher-asi/aura-harness` answers for `main` today: unprotected,
/// with its status checks off, and no active rule.
#[cfg(unix)]
#[tokio::test]
async fn an_unprotected_branch_without_rules_requires_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let branch = json!({"protected": false, "protection": {"enabled": false,
        "required_status_checks": {"checks": [], "contexts": [], "enforcement_level": "off"}}});
    let forge = forge_answering(dir.path(), &branch, &json!([]));
    assert_eq!(forge.required_checks("main").await.unwrap(), names(&[]));
}

#[cfg(unix)]
#[tokio::test]
async fn checks_whose_enforcement_is_off_are_not_required() {
    let dir = tempfile::tempdir().unwrap();
    let branch = json!({"protection": {"enabled": true,
        "required_status_checks": {"contexts": ["lint"], "enforcement_level": "off"}}});
    let forge = forge_answering(dir.path(), &branch, &json!([]));
    assert_eq!(forge.required_checks("main").await.unwrap(), names(&[]));
}

/// A failed read is an error, never "nothing required": that would land
/// without waiting for any check.
#[cfg(unix)]
#[tokio::test]
async fn a_failed_read_of_either_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let branch = json!({"protected": false});
    for (branch, rules) in [(&Value::Null, &json!([])), (&branch, &Value::Null)] {
        let forge = forge_answering(dir.path(), branch, rules);
        assert!(forge.required_checks("main").await.is_err());
    }
    let forge = forge_answering(dir.path(), &json!("not a branch"), &json!([]));
    assert!(forge.required_checks("main").await.is_err());
}

#[test]
fn a_branch_keeps_its_slashes_and_escapes_the_rest() {
    assert_eq!(branch_path("release/v1.2_x"), "release/v1.2_x");
    assert_eq!(branch_path("a b?c#"), "a%20b%3Fc%23");
}
