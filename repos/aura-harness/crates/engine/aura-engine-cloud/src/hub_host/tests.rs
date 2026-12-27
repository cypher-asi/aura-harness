use super::*;

#[test]
fn the_hub_unit_notifies_has_a_watchdog_and_restarts_only_on_failure() {
    for line in [
        "Type=notify",
        "NotifyAccess=main",
        &format!("WatchdogSec={WATCHDOG_SECS}"),
        "Restart=on-failure",
        "StateDirectory=aura-hub",
        "StandardOutput=journal",
        "StandardError=inherit",
        "Environment=AURA_STATE_KEY_FILE=/var/lib/aura-hub/store.key",
    ] {
        assert!(HUB_UNIT.lines().any(|l| l == line), "{line}");
    }
    assert!(!HUB_UNIT.contains("Restart=always"));
}

#[test]
fn the_hub_unit_runs_in_cloud_mode_as_its_own_sandboxed_user() {
    for line in [
        &format!("User={HUB_USER}"),
        &format!("Group={HUB_USER}"),
        &format!("WorkingDirectory={HUB_DATA_DIR}"),
        &format!("Environment=HOME={HUB_DATA_DIR}"),
        &format!("Environment=USER={HUB_USER}"),
        &format!("ExecStart={AURA_BIN} hub serve --cloud --dir {HUB_DATA_DIR}"),
        "NoNewPrivileges=yes",
        "CapabilityBoundingSet=",
        "AmbientCapabilities=",
        "ProtectSystem=strict",
        "ProtectHome=yes",
        "PrivateTmp=yes",
        "RestrictSUIDSGID=yes",
        "UMask=0077",
        "StateDirectoryMode=0700",
        &format!("ReadWritePaths={HUB_DATA_DIR}"),
    ] {
        assert!(HUB_UNIT.lines().any(|l| l == line), "{line}");
    }
    assert!(!HUB_UNIT.contains("@USER@"));
    assert!(!HUB_UNIT.contains("@HOME@"));
    assert!(!HUB_UNIT.contains("User=@"));
    assert_eq!(
        HUB_UNIT.lines().filter(|l| l.starts_with("User=")).count(),
        1
    );
}

#[test]
fn the_install_makes_a_system_user_without_a_shell() {
    let script = install_hub_unit_script();
    assert!(script.contains(&format!("getent passwd {HUB_USER}")));
    assert!(script.contains("useradd --system"));
    assert!(script.contains("--shell /usr/sbin/nologin"));
    assert!(script.contains(&format!("--home-dir {HUB_DATA_DIR}")));
}

#[test]
fn the_install_grants_the_hub_user_no_sudo() {
    let script = install_hub_unit_script();
    for banned in ["usermod", "-aG", "gpasswd -a", "adduser", "visudo", "tee"] {
        assert!(!script.contains(banned), "{banned}");
    }
    let removal = format!("sudo -n rm -f /etc/sudoers.d/{HUB_USER}");
    assert!(script.contains(&removal));
    // The only mention of sudoers.d is the removal.
    assert_eq!(
        script.matches("sudoers").count(),
        script.matches(&removal).count()
    );
    assert!(script.contains(&format!("sudo -n gpasswd -d {HUB_USER} \"$g\"")));
}

#[test]
fn the_install_makes_a_private_data_folder_and_defers_start_until_granted() {
    let script = install_hub_unit_script();
    assert!(script.contains(&format!(
        "sudo -n install -d -o {HUB_USER} -g {HUB_USER} -m 0700 {HUB_DATA_DIR}"
    )));
    assert!(script.contains("sudo -n install -m 0644"));
    assert!(script.contains("cat > \"$unit\""));
    assert!(script.contains("systemctl daemon-reload"));
    for premature in ["systemctl start", "systemctl restart", "enable", "--now"] {
        assert!(!script.contains(premature), "{premature}");
    }
    assert!(script.ends_with(&format!("install_service {HUB_UNIT_NAME}")));
}

#[test]
fn the_checks_script_reports_each_check_and_never_stops_early() {
    let script = hub_checks_script();
    assert!(script.starts_with("set -u\n"));
    assert!(!script.contains("set -e"));
    for part in [
        "exec_start=%s",
        "user=%s",
        "sudo=%s",
        "features=%s",
        "systemctl show -p ExecStart --value aura-hub.service",
        "sudo -n -l -U aura-hub",
        "/usr/local/bin/aura hub build-features",
        "sudo_l=none",
        "features=unknown",
    ] {
        assert!(script.contains(part), "{part}");
    }
}

const GOOD_EXEC: &str = "{ path=/usr/local/bin/aura ; argv[]=/usr/local/bin/aura hub serve \
                         --cloud --dir /var/lib/aura-hub ; ignore_errors=no }";
const NOT_ALLOWED: &str = "User aura-hub is not allowed to run sudo on hub1.";
const GRANTED: &str = "User aura-hub may run the following commands on hub1:     (ALL : ALL) ALL";

fn report(exec_start: &str, user: &str, sudo: &str, features: &str) -> String {
    format!("exec_start={exec_start}\nuser={user}\nsudo={sudo}\nfeatures={features}\n")
}

#[test]
fn a_hub_in_cloud_mode_passes() {
    for (name, out) in [
        ("not allowed", report(GOOD_EXEC, HUB_USER, NOT_ALLOWED, "")),
        ("none", report(GOOD_EXEC, HUB_USER, "none", "zid-gate")),
        ("empty sudo", report(GOOD_EXEC, HUB_USER, "", "a,b c")),
        (
            "unit file",
            report(
                &format!("{AURA_BIN} hub serve --cloud"),
                HUB_USER,
                "none",
                "",
            ),
        ),
    ] {
        let check = parse_hub_checks(&out);
        assert_eq!(check.refusal(), None, "{name}: {check:?}");
    }
}

fn assert_refused(cases: &[(&str, String, &str)]) {
    for (name, out, reason) in cases {
        let refusal = parse_hub_checks(out).refusal();
        let refusal = refusal.unwrap_or_else(|| panic!("{name}: not refused"));
        assert!(refusal.contains(reason), "{name}: {refusal}");
    }
}

#[test]
fn a_hub_not_in_cloud_mode_or_as_another_user_is_refused() {
    let no_cloud = "/usr/local/bin/aura hub serve --dir /var/lib/aura-hub";
    assert_refused(&[
        (
            "missing --cloud",
            report(no_cloud, HUB_USER, "none", ""),
            "--cloud",
        ),
        (
            "--cloudy",
            report("aura --cloudy", HUB_USER, "none", ""),
            "--cloud",
        ),
        (
            "wrong user",
            report(GOOD_EXEC, "ubuntu", "none", ""),
            "ubuntu",
        ),
        (
            "no user",
            report(GOOD_EXEC, "", "none", ""),
            "not `aura-hub`",
        ),
        ("empty report", String::new(), "--cloud"),
    ]);
}

#[test]
fn a_hub_with_sudo_or_a_local_shell_build_is_refused() {
    assert_refused(&[
        (
            "sudo granted",
            report(GOOD_EXEC, HUB_USER, GRANTED, ""),
            "sudo",
        ),
        (
            "sudo (ALL",
            report(GOOD_EXEC, HUB_USER, "(ALL) NOPASSWD: ALL", ""),
            "sudo",
        ),
        (
            "sudo error",
            report(GOOD_EXEC, HUB_USER, "sudo: a password is required", ""),
            "sudo",
        ),
        (
            "local-shell",
            report(GOOD_EXEC, HUB_USER, "none", "desktop,local-shell"),
            "local-shell",
        ),
        (
            "unknown features",
            report(GOOD_EXEC, HUB_USER, "none", "unknown"),
            "features",
        ),
    ]);
}

#[test]
fn missing_sudo_or_features_lines_fail_closed() {
    let no_sudo = format!("exec_start={GOOD_EXEC}\nuser={HUB_USER}\nfeatures=\n");
    assert!(parse_hub_checks(&no_sudo).sudo_grants);
    let no_features = format!("exec_start={GOOD_EXEC}\nuser={HUB_USER}\nsudo=none\n");
    let check = parse_hub_checks(&no_features);
    assert_eq!(check.features, vec!["unknown".to_owned()]);
    assert!(check.refusal().is_some());
}

#[test]
fn the_report_is_parsed_into_its_fields() {
    let check = parse_hub_checks(&report(GOOD_EXEC, HUB_USER, NOT_ALLOWED, "a, b\tc"));
    assert_eq!(
        check,
        HubCheck {
            exec_start: GOOD_EXEC.to_owned(),
            user: HUB_USER.to_owned(),
            sudo_grants: false,
            features: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
        }
    );
}
