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
        "StandardOutput=journal",
        "StandardError=inherit",
        "User=$user",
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

#[cfg(unix)]
#[test]
fn supervised_services_recover_but_never_replace_an_active_role() {
    use crate::snapshots::START_NODE;
    let dir = tempfile::tempdir().unwrap();
    let fake = r#"
        sudo() { shift; "$@"; }
        systemctl() {
            case "$1" in
                is-active) test -f active;;
                start) test ! -f broken && touch active;;
                *) return 0;;
            esac
        }
        curl() { test -f active; }
    "#;
    let script = START_NODE
        .replace("/run/systemd/system", ".")
        .replace("/etc/systemd/system/", "./")
        .replace("test -S /var/lib/aura/node.sock", "true");
    let run = |script: &str| {
        std::process::Command::new("sh")
            .args(["-c", &format!("{fake}\n{script}")])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    };
    assert!(run(&script));
    assert!(run(&script));
    assert!(!run(&script.replace("machine.env", "other.env")));
    std::fs::remove_file(dir.path().join("active")).unwrap();
    let broken = dir.path().join("broken");
    std::fs::write(&broken, "").unwrap();
    assert!(!run(&script));
    std::fs::remove_file(broken).unwrap();
    assert!(run(&script));
    let unit = std::fs::read_to_string(dir.path().join("aura-node.service")).unwrap();
    assert!(!unit.contains('$'));
}

/// systemctl start can succeed before a Type=simple unit is active.
/// An early status 3 must not escape the readiness loop under set -e.
#[cfg(unix)]
#[test]
fn startup_retries_status_three_and_requires_all_readiness_checks() {
    let dir = tempfile::tempdir().unwrap();
    let script = crate::snapshots::START_NODE
        .replace("/run/systemd/system", ".")
        .replace("/etc/systemd/system/", "./")
        .replace("test -S /var/lib/aura/node.sock", "test -f socket");
    let fake = r#"
        attempts=3
        sudo() { shift; "$@"; }
        sleep() { touch polled; }
        systemctl() {
            case "$1" in
                start) touch started;;
                is-active) test -f started && test -f polled && test -f active || return 3;;
                show) echo 'ExecMainStatus=209';;
            esac
            return 0
        }
        curl() { test -f healthy; }
    "#;
    for missing in ["active", "socket", "healthy", ""] {
        for file in ["active", "socket", "healthy", "started", "polled"] {
            let path = dir.path().join(file);
            if ["started", "polled", missing].contains(&file) {
                let _ = std::fs::remove_file(path);
            } else {
                std::fs::write(path, "").unwrap();
            }
        }
        let result = std::process::Command::new("sh")
            .args(["-c", &format!("{fake}\n{script}")])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(dir.path().join("polled").exists());
        assert_eq!(
            result.status.success(),
            missing.is_empty(),
            "{missing}: {result:?}"
        );
        if !missing.is_empty() {
            let failure = String::from_utf8_lossy(&result.stderr);
            assert!(failure.contains("ExecMainStatus=209"));
            assert!(failure.contains("could not open standard output"));
        }
    }
}
