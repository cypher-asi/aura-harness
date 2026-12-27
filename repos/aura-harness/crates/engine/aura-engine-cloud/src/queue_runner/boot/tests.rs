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
