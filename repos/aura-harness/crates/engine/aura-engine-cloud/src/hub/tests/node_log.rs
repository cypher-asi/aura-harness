//! The tail of a machine's node log, read from its shell
//! ([`CloudHub::node_log`]).

use super::*;
use std::time::Duration;

const READ: Duration = Duration::from_secs(5);

/// A placed agent whose machine's shell answers a log request with `out`, and
/// the commands it was asked to run.
async fn placed_answering(
    out: crate::ExecOutput,
) -> (
    Arc<CloudHub>,
    tempfile::TempDir,
    AgentId,
    Arc<Mutex<Vec<String>>>,
) {
    let (hub, fake, dir) = hub();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    fake.on_exec(Arc::new(move |_, command, _| {
        if command.contains("journalctl ") {
            seen.lock().push(command.to_string());
            out.clone()
        } else {
            crate::ExecOutput::default()
        }
    }));
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    adopt_machine_at(&hub, &fake, (agent, &project, None), "http://127.0.0.1:9").await;
    (hub, dir, agent, asked)
}

#[tokio::test]
async fn the_last_lines_of_the_node_log_are_read_and_capped() {
    let out = crate::ExecOutput {
        exit_code: 0,
        stdout: b"INFO node up\nWARN plan limit reached\n".to_vec(),
        stderr: Vec::new(),
    };
    let (hub, _dir, agent, asked) = placed_answering(out).await;
    let log = hub.node_log(agent, 40, READ).await.expect("read");
    assert_eq!(log, "INFO node up\nWARN plan limit reached\n");
    hub.node_log(agent, 10_000, READ).await.expect("read");
    let asked = asked.lock().clone();
    assert_eq!(asked.len(), 2);
    for (command, count) in asked.iter().zip([40, MAX_NODE_LOG_LINES]) {
        assert!(command.contains(&format!(" -n {count} _SYSTEMD_UNIT=aura-node.service")));
        assert!(command.contains(&format!("tail -n {count} /var/log/aura/node.log")));
    }
}

#[tokio::test]
async fn a_failed_read_or_an_agent_not_placed_says_why() {
    let failed = crate::ExecOutput {
        exit_code: 1,
        stdout: Vec::new(),
        stderr: b"tail: cannot open '/var/log/aura/node.log'".to_vec(),
    };
    let (hub, _dir, agent, _) = placed_answering(failed).await;
    let why = hub.node_log(agent, 40, READ).await.unwrap_err();
    assert!(why.contains("cannot open"), "{why}");
    let why = hub
        .node_log(AgentId::generate(), 40, READ)
        .await
        .unwrap_err();
    assert!(why.contains("doesn't run on a cloud machine"), "{why}");
}

#[cfg(unix)]
#[tokio::test]
async fn log_reader_follows_the_installed_unit_and_skips_stale_files() {
    let (hub, _dir, agent, asked) = placed_answering(crate::ExecOutput::default()).await;
    hub.node_log(agent, 0, READ).await.expect("read");
    let script = format!(
        r#"
systemctl() {{ echo "$OUTPUT"; }}
sudo() {{ printf '%s\n' "$*"; }}
tail() {{ printf '%s\n' "$*"; }}
{}"#,
        asked.lock()[0]
    );
    let journal = "-n journalctl --quiet --no-pager --boot -o cat -n 1 \
                   _SYSTEMD_UNIT=aura-node.service _TRANSPORT=stdout";
    for (output, expected) in [
        ("journal", journal),
        ("append", "-n 1 /var/log/aura/node.log"),
    ] {
        let result = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("OUTPUT", output)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}
