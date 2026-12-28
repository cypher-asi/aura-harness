use super::*;
use crate::cloud_hubs::fake::FakeBoxd;

fn image() -> Image {
    Image {
        build: "a".repeat(16),
        commit: "b".repeat(40),
        sha256: "c".repeat(64),
        run_id: "12".into(),
        attempt: "3".into(),
    }
}

#[tokio::test]
async fn stage_installs_verified_artifact_then_captures_same_instance() {
    let boxd = FakeBoxd::new();
    let image = image();
    let job = image.stage(&boxd).await.unwrap();
    let pin = &job.receipt.snapshot;
    assert!(image.matches(&job.receipt));
    assert_eq!(pin.name, "aura-image-12-3");
    assert_eq!(pin.version, 1);
    let calls = boxd.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0], format!("BuildMachine {} blank", pin.name));
    assert!(calls[2].starts_with(&format!("Exec {} ", job.instance)));
    assert!(calls[2].contains("/aura-image-12-3/aura.gz"));
    assert!(calls[2].find(&image.sha256).unwrap() < calls[2].find("sha256sum -c").unwrap());
    assert!(calls[2].find("sha256sum -c").unwrap() < calls[2].find("install -m 0755").unwrap());
    assert_eq!(
        calls[3],
        format!("CreateSnapshot {} {}", job.instance, pin.name)
    );
    assert!(boxd.ready(pin).await.unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn workspace_layout_refuses_data_then_allows_replacing_empty_target() {
    use std::{fs, os::unix::fs::MetadataExt, process::Command};

    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    let parent = root.path().join("aura-workspaces");
    let current = parent.join("current");
    let script = WORKSPACE_LAYOUT
        .replace("/workspace", "\"$PWD/workspace\"")
        .replace("/var/lib/aura-workspaces", "\"$PWD/aura-workspaces\"")
        .replace("sudo -n ", "");
    let install = || {
        Command::new("sh")
            .args(["-ec", &script])
            .current_dir(root.path())
            .output()
            .unwrap()
    };

    fs::create_dir(&workspace).unwrap();
    let existing = workspace.join(".keep");
    fs::write(&existing, "keep").unwrap();
    assert!(!install().status.success());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "keep");
    fs::remove_file(existing).unwrap();

    let result = install();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read_link(&workspace).unwrap(), current);
    for dir in [&parent, &current] {
        let meta = fs::metadata(dir).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o700);
        assert_eq!(meta.uid(), root.path().metadata().unwrap().uid());
    }
    let checkout = parent.join("checkout");
    fs::create_dir(&checkout).unwrap();
    fs::write(checkout.join("verified"), "ok").unwrap();
    fs::rename(checkout, workspace.canonicalize().unwrap()).unwrap();
    assert_eq!(fs::read_link(&workspace).unwrap(), current);
    assert_eq!(
        fs::read_to_string(workspace.join("verified")).unwrap(),
        "ok"
    );
}

#[tokio::test]
async fn stage_never_captures_after_failed_digest() {
    let boxd = FakeBoxd::new();
    boxd.state().digest_failure = true;
    let response = image().stage(&boxd).await.err().unwrap().into_response();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["x-aura-image-stage"], "install");
    assert_eq!(response.headers()["x-aura-image-reason"], "failed");
    assert!(boxd.calls().last().unwrap().contains("sha256sum -c"));
    assert!(boxd.state().captures.is_empty());
}

#[test]
fn image_input_cannot_supply_source_or_shell_fragments() {
    let mut req = image();
    req.run_id = "12/other".into();
    assert!(req.head().is_err());
    let mut req = image();
    req.sha256 = "'".repeat(64);
    assert!(req.head().is_err());
    assert!(serde_json::from_value::<Image>(json!({"commit":"b".repeat(40),"build":"a".repeat(16),"sha256":"c".repeat(64),"run_id":"12","attempt":"3","url":"https://other.invalid"})).is_err());
}

#[tokio::test]
async fn retry_cannot_allocate_another_machine_before_capture_is_recorded() {
    let boxd = FakeBoxd::new();
    let image = image();
    image.stage(&boxd).await.unwrap();
    assert!(image.stage(&boxd).await.is_err());
    assert_eq!(boxd.state().captures.len(), 1);
}

#[tokio::test]
async fn rerun_checks_for_orphans_without_deleting_them() {
    let boxd = FakeBoxd::new();
    check_prior_staging(&boxd).await.unwrap();
    let job = image().stage(&boxd).await.unwrap();
    assert!(check_prior_staging(&boxd).await.is_err());
    assert!(boxd
        .get(&job.receipt.snapshot.name)
        .await
        .unwrap()
        .is_some());
    boxd.destroy(&job.instance).await.unwrap();
    check_prior_staging(&boxd).await.unwrap();
}

#[test]
fn install_adds_git_and_verified_gh_after_aura() {
    let script = image().install();
    let at = |needle: &str| {
        script
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle}"))
    };
    let aura = at("/usr/local/bin/aura");
    let url = format!(
        "https://github.com/cli/cli/releases/download/v{GH_VERSION}/gh_{GH_VERSION}_linux_amd64.tar.gz"
    );
    assert!(aura < at(GIT_STEP));
    assert!(at(GIT_STEP) < at(&url));
    let digest = at(&format!("echo '{GH_SHA256}  '\"$t/gh.tgz\" | sha256sum -c"));
    assert!(at(&url) < digest);
    assert!(digest < at("/usr/local/bin/gh\n"));
    assert!(at("/usr/local/bin/gh\n") < at("/usr/local/bin/gh --version"));
    assert!(at("/usr/local/bin/gh --version") < at(WORKSPACE_LAYOUT));
    assert!(GH_SHA256.len() == 64 && hex_id(GH_SHA256, 64));
}

/// Runs [`GIT_STEP`] with only `dir` on PATH; `sudo` logs and exits `sudo_exit`.
#[cfg(target_os = "linux")]
fn run_git_step(dir: &std::path::Path, sudo_exit: u8) -> (bool, String) {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    let stub = |name: &str, body: &str| {
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let log = dir.join("sudo.log");
    stub(
        "sudo",
        &format!("echo \"$*\" >> '{}'; exit {sudo_exit}", log.display()),
    );
    let ok = Command::new("/bin/sh")
        .args(["-ec", GIT_STEP])
        .env_clear()
        .env("PATH", dir)
        .output()
        .unwrap()
        .status
        .success();
    (ok, fs::read_to_string(log).unwrap_or_default())
}

#[cfg(target_os = "linux")]
#[test]
fn git_step_leaves_an_existing_git_alone() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    let git = dir.path().join("git");
    fs::write(&git, "#!/bin/sh\necho 'git version 2.43.0'\n").unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let (ok, sudo) = run_git_step(dir.path(), 1);
    assert!(ok);
    assert_eq!(sudo, "");
}

#[cfg(target_os = "linux")]
#[test]
fn git_step_installs_from_apt_and_fails_closed_without_git() {
    let dir = tempfile::tempdir().unwrap();
    let (ok, sudo) = run_git_step(dir.path(), 0);
    assert!(!ok, "a base still without git must never be captured");
    let calls: Vec<&str> = sudo.lines().collect();
    assert_eq!(calls[0], "-n apt-get update -qq");
    assert_eq!(
        calls[1],
        "-n env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends git"
    );
}

#[tokio::test]
async fn publisher_reports_only_safe_categories_and_preserves_retry_status() {
    use crate::cloud_hubs::BoxdError;
    for (operation, why, stage, reason, status, code) in [
        (
            "BuildMachine",
            "quota: private-detail",
            "allocate",
            "capacity",
            503,
            "HUB_RELEASE_UNAVAILABLE",
        ),
        (
            "BuildMachine",
            "did not confirm a private machine: private-detail",
            "allocate",
            "receipt",
            403,
            "FLEET_REFUSED",
        ),
        (
            "CreateSnapshot",
            "private-detail",
            "capture",
            "failed",
            503,
            "HUB_RELEASE_UNAVAILABLE",
        ),
    ] {
        let boxd = FakeBoxd::new();
        boxd.fail_next(
            operation,
            BoxdError::Failed {
                op: operation,
                why: why.into(),
            },
        );
        let response = image().stage(&boxd).await.err().unwrap().into_response();
        assert_eq!(response.status().as_u16(), status);
        let headers = response.headers();
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-aura-image-stage"], stage);
        assert_eq!(headers["x-aura-image-reason"], reason);
        assert!(!format!("{headers:?}").contains("private-detail"));
        let body = axum::body::to_bytes(response.into_body(), 2048)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["error"]["code"], code);
        assert!(!json.to_string().contains("private-detail"));
    }
}

#[tokio::test]
async fn report_a_full_inventory_only_when_confirmed_for_a_refused_create() {
    use crate::cloud_hubs::BoxdError;
    for (op, limit, stage, reason) in [
        ("CreateVm", Some(true), "inventory", "capacity"),
        ("CreateVm", Some(false), "allocate", "precondition"),
        ("CreateVm", None, "allocate", "precondition"),
        ("GetVm", Some(true), "readback", "precondition"),
        ("ListOrgs", Some(true), "inventory", "precondition"),
    ] {
        let boxd = FakeBoxd::new();
        boxd.state().machine_limit_reached = limit;
        boxd.fail_next(
            "BuildMachine",
            BoxdError::Failed {
                op,
                why: "FailedPrecondition: provider-only detail".into(),
            },
        );
        let response = image().stage(&boxd).await.err().unwrap().into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["x-aura-image-stage"], stage);
        assert_eq!(response.headers()["x-aura-image-reason"], reason);
        assert!(!format!("{:?}", response.headers()).contains("provider-only"));
        assert_eq!(boxd.calls().len(), 1);
        assert!(boxd.state().captures.is_empty());
    }
}
