use super::*;

#[test]
fn the_unit_restarts_a_failed_node_and_starts_at_boot() {
    for line in [
        "ExecStart=/usr/local/bin/aura run --ui none",
        "EnvironmentFile=/etc/aura/machine.env",
        "Restart=on-failure",
        "StartLimitIntervalSec=0",
        "TimeoutStopSec=30",
        "NotifyAccess=main",
        "WantedBy=multi-user.target",
        "StandardOutput=append:/var/log/aura/node.log",
        "User=@USER@",
    ] {
        assert!(NODE_UNIT.lines().any(|l| l == line), "missing {line}");
    }
    assert!(
        !NODE_UNIT.contains("Restart=always"),
        "a clean stop stays stopped"
    );
    assert!(
        !NODE_UNIT.contains("WatchdogSec="),
        "the node turns the watchdog on itself, so an older one isn't killed"
    );
}

#[test]
fn a_machine_without_systemd_gets_nothing() {
    let script = install_unit_script();
    assert!(script.starts_with(&format!(
        "set -e; if [ ! -d /run/systemd/system ]; then echo '{NO_SYSTEMD}'; exit 0; fi;"
    )));
    assert!(script.contains(&format!("enable {NODE_UNIT_NAME}")));
    assert!(!script.contains("--now"), "a running node isn't restarted");
    assert!(!script.contains("nohup aura run") && !script.contains("/health"));
}

#[test]
fn the_node_is_started_and_stopped_through_its_unit_when_it_has_one() {
    use crate::snapshots::{START_NODE, STOP_NODE};
    assert!(STOP_NODE.starts_with(&format!(
        "if [ -f {NODE_UNIT_PATH} ]; then sudo systemctl stop {NODE_UNIT_NAME} || true; fi; pkill -x aura"
    )));
    assert!(START_NODE.contains(&format!(
        "if [ -f {NODE_UNIT_PATH} ] && [ -d /run/systemd/system ]; then sudo systemctl start {NODE_UNIT_NAME}; \
         else nohup aura run --ui none"
    )));
    for script in [START_NODE, STOP_NODE, &install_unit_script()] {
        let parsed = std::process::Command::new("sh")
            .args(["-n", "-c", script])
            .output()
            .expect("sh");
        assert!(
            parsed.status.success(),
            "{script}: {}",
            String::from_utf8_lossy(&parsed.stderr)
        );
    }
}

#[cfg(unix)]
#[test]
fn the_script_fills_in_the_user_and_home() {
    let dir = tempfile::tempdir().expect("tempdir");
    // `sudo` and `systemctl` replaced by recorders, `install` by a copy.
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let fake = |name: &str, body: &str| {
        let path = bin.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write");
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&path, mode).expect("chmod");
    };
    let out = dir.path().join("unit");
    fake(
        "sudo",
        &format!(
            "if [ \"$1\" = install ]; then cp \"$4\" '{}'; fi",
            out.display()
        ),
    );
    let script = install_unit_script().replacen(
        "if [ ! -d /run/systemd/system ]; then",
        "if false; then",
        1,
    );
    let mut child = std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("sh");
    std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), NODE_UNIT.as_bytes())
        .expect("unit on stdin");
    drop(child.stdin.take());
    assert!(child.wait().expect("ran").success());
    let unit = std::fs::read_to_string(&out).expect("installed");
    assert!(!unit.contains('@'), "{unit}");
    assert!(unit.lines().any(|l| l.starts_with("User=") && l.len() > 5));
}
