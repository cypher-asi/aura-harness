use super::*;
use serde_json::json;

fn envelope(ok: bool, exit_code: i32, stdout: &str, stderr: &str) -> String {
    json!({ "ok": ok, "exit_code": exit_code, "stdout": stdout, "stderr": stderr }).to_string()
}

#[test]
fn run_command_shows_stdout() {
    let result = envelope(true, 0, "Cargo.toml\nsrc\n", "");
    assert_eq!(
        format_tool_result("run_command", &result),
        "Cargo.toml\nsrc"
    );
}

#[test]
fn run_command_without_output_says_so() {
    let result = envelope(true, 0, "", "");
    assert_eq!(format_tool_result("run_command", &result), "(no output)");
}

#[test]
fn failed_run_command_shows_exit_code_and_stderr() {
    let result = envelope(false, 2, "", "ls: cannot access 'x'\n");
    assert_eq!(
        format_tool_result("run_command", &result),
        "exit 2\nstderr:\nls: cannot access 'x'"
    );
}

#[test]
fn background_start_shows_pid_job_and_log() {
    let result = "Started in the background (pid 42): cargo test\necho done\n\
                  Job id: 7697e889\nOutput: ./aura_data/processes/7697e889.log\n\
                  You will get a message with the exit status when it ends. Check on it with \
                  job_output and stop it with job_kill.";
    assert_eq!(
        format_tool_result("run_command", result),
        "Started in the background · pid 42\njob 7697e889\nlog ./aura_data/processes/7697e889.log"
    );
}

#[test]
fn non_envelope_result_is_unchanged() {
    assert_eq!(
        format_tool_result("run_command", "Kernel error"),
        "Kernel error"
    );
}

#[test]
fn tool_labels_say_what_the_call_did() {
    let label = |name: &str, args: serde_json::Value| format_tool_label(name, &args.to_string());
    assert_eq!(
        label(
            "read_file",
            json!({ "path": "crates/a/src/provider.rs", "start_line": 1, "end_line": 383 })
        ),
        "Read provider.rs L1-383"
    );
    assert_eq!(
        label("read_file", json!({ "path": "main.rs" })),
        "Read main.rs"
    );
    assert_eq!(
        label(
            "search_code",
            json!({ "pattern": "LinkedAccount", "path": "crates", "include": "*.rs" })
        ),
        "Grepped LinkedAccount in crates (*.rs)"
    );
    assert_eq!(
        label("find_files", json!({ "pattern": "*.toml" })),
        "Found *.toml"
    );
    assert_eq!(label("list_files", json!({})), "Listed .");
    assert_eq!(
        label(
            "edit_file",
            json!({ "path": "src/lib.rs", "old_text": "a" })
        ),
        "Edited lib.rs"
    );
    assert_eq!(
        label("run_command", json!({ "command": "cargo test" })),
        "Ran cargo test"
    );
    assert_eq!(label("git_push", json!({})), "git_push");
    assert_eq!(
        label(
            "task",
            json!({ "subagent_type": "explore", "prompt": "\nFind the router.\n\nThen stop." })
        ),
        "Delegated to @explore: Find the router."
    );
}

#[test]
fn task_result_is_the_subagent_reply() {
    let result = json!({
        "child_agent_id": "99",
        "final_message": "| a | b |\n|---|---|\n",
        "total_input_tokens": 10,
        "total_output_tokens": 2,
        "files_changed": [],
        "exit": { "kind": "completed" },
    });
    assert_eq!(
        format_tool_result("task", &result.to_string()),
        "| a | b |\n|---|---|"
    );

    let failed = json!({
        "final_message": "",
        "files_changed": ["src/a.rs"],
        "exit": { "kind": "failed", "reason": "budget spent" },
    });
    assert_eq!(
        format_tool_result("task", &failed.to_string()),
        "failed: budget spent\n\nfiles changed: src/a.rs"
    );
    assert_eq!(format_tool_result("task", "not json"), "not json");
}

#[test]
fn tool_label_waits_for_complete_args() {
    assert_eq!(format_tool_label("read_file", r#"{"path":"ma"#), "");
}

#[test]
fn tool_label_uses_fields_that_finished_streaming() {
    let streaming = r#"{"path":"web/index.html","content":"<html>\n<script>const a = \"x"#;
    assert_eq!(
        format_tool_label("write_file", streaming),
        "Wrote index.html"
    );
    assert_eq!(
        format_tool_label("run_command", r#"{"command":"npm i","cwd":"we"#),
        "Ran npm i"
    );
    let nested = r#"{"args":["a","b"],"path":"src","pattern":"T"#;
    assert_eq!(
        parse_tool_args(nested),
        json!({ "path": "src" }),
        "nested values and unfinished strings are left out"
    );
}

#[test]
fn other_tools_are_unchanged() {
    let result = envelope(true, 0, "x", "");
    assert_eq!(format_tool_result("read_file", &result), result);
}

#[test]
fn estimates_count_calls_missing_rate_or_usage() {
    assert_eq!(
        format_partial_cost(Some(0.042), 0).as_deref(),
        Some("est. $0.042")
    );
    assert_eq!(
        format_partial_cost(Some(0.042), 2).as_deref(),
        Some("est. $0.042 (2 calls missing rate or usage)")
    );
    assert_eq!(
        format_partial_cost(None, 1).as_deref(),
        Some("1 call missing rate or usage")
    );
    assert_eq!(format_partial_cost(None, 0), None);
}

#[test]
fn counts_take_thousands_separators() {
    let cases = [
        (0, "0"),
        (7, "7"),
        (999, "999"),
        (1_000, "1,000"),
        (51_234, "51,234"),
        (999_999, "999,999"),
        (1_234_567, "1,234,567"),
        (u64::MAX, "18,446,744,073,709,551,615"),
    ];
    for (n, want) in cases {
        assert_eq!(format_count(n), want, "{n}");
    }
}

#[test]
fn model_labels_drop_the_claude_prefix_only() {
    let cases = [
        ("Claude Opus 5.5", "Opus 5.5"),
        ("claude opus 5.5", "opus 5.5"),
        ("CLAUDE Sonnet 4.6", "Sonnet 4.6"),
        ("Claude Haiku 4.5", "Haiku 4.5"),
        ("Claude", "Claude"),
        ("Claude ", "Claude "),
        ("claude-opus-5-5", "claude-opus-5-5"),
        ("Claudette x", "Claudette x"),
        ("GPT-5", "GPT-5"),
        ("qwen3:4b", "qwen3:4b"),
        ("", ""),
        ("Clé", "Clé"),
    ];
    for (label, want) in cases {
        assert_eq!(short_model_label(label), want, "{label:?}");
    }
}

#[test]
fn durations_read_in_their_two_largest_units() {
    let cases = [
        (0, "0s"),
        (59, "59s"),
        (60, "1m 00s"),
        (185, "3m 05s"),
        (3_599, "59m 59s"),
        (3_600, "1h 00m"),
        (7_800, "2h 10m"),
        (90_000, "25h 00m"),
    ];
    for (seconds, want) in cases {
        assert_eq!(format_duration(seconds), want, "{seconds}");
    }
}
