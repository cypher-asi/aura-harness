//! The jail's sandbox settings, its environment, and what it accepts as
//! a build's output.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use super::*;

const CACHE: &str = "/home/boxd/aura-builds/abcd1234/builds";

fn step(kind: StepKind, log: &Path) -> Step<'_> {
    Step {
        kind,
        lane: Lane::Requests,
        settings: vec![("AURA_DIR", "repos/aura-harness".to_string())],
        timeout: Duration::from_secs(600),
        log,
    }
}

fn args(command: &std::process::Command) -> Vec<String> {
    command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn node_env() -> Vec<(OsString, OsString)> {
    [
        ("PATH", "/home/boxd/.cargo/bin:/usr/bin"),
        ("HOME", "/home/boxd"),
        ("RUSTFLAGS", "-C link-arg=-fuse-ld=mold"),
        ("AURA_NODE_AUTH_TOKEN", "node-secret"),
        ("AURA_GH_ABC_12345678", "bxds_placeholder"),
        ("GITHUB_TOKEN", "ghp"),
        ("CARGO_REGISTRY_TOKEN", "cio"),
        ("CARGO_TARGET_DIR", "/home/boxd/target"),
        ("SSH_AUTH_SOCK", "/tmp/ssh.sock"),
    ]
    .into_iter()
    .map(|(name, value)| (name.into(), value.into()))
    .collect()
}

#[test]
fn a_build_runs_as_its_user_sandboxed_and_offline() {
    let jail = Jail::system();
    let log = Path::new("/tmp/build.log");
    let command = jail.command(
        Path::new(CACHE),
        &step(StepKind::Build, log),
        "aura-build-x",
    );
    assert_eq!(command.get_program(), "sudo");
    let args = args(&command);
    for wanted in [
        "-n",
        "systemd-run",
        "--wait",
        "--pipe",
        "--collect",
        "--uid=aura-build",
        "--gid=aura-build",
        "NoNewPrivileges=yes",
        "RestrictSUIDSGID=yes",
        "ProtectHome=yes",
        "ProtectSystem=strict",
        "PrivateTmp=yes",
        "PrivateNetwork=yes",
        "KillMode=control-group",
        "--setenv=CARGO_NET_OFFLINE=true",
    ] {
        assert!(args.iter().any(|arg| arg == wanted), "{wanted} in {args:?}");
    }
    let lane = jail.lane(Path::new(CACHE), Lane::Requests);
    let writable = format!("ReadWritePaths={}", lane.display());
    assert!(
        args.contains(&writable),
        "only its lane is writable: {args:?}"
    );
    assert!(
        args.iter()
            .any(|arg| arg.starts_with("InaccessiblePaths=") && arg.contains("/run/docker.sock")),
        "{args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg.contains(CACHE)),
        "the cache is nowhere in the build's command: {args:?}"
    );
    assert!(lane.starts_with(JAIL_ROOT));
}

#[test]
fn only_the_fetch_step_has_network_and_a_writable_toolchain() {
    let jail = Jail::system();
    let log = Path::new("/tmp/build.log");
    let args = args(&jail.command(Path::new(CACHE), &step(StepKind::Fetch, log), "u"));
    assert!(
        !args.iter().any(|arg| arg == "PrivateNetwork=yes"),
        "{args:?}"
    );
    let writable = args
        .iter()
        .find(|arg| arg.starts_with("ReadWritePaths="))
        .expect("writable paths");
    assert!(
        writable.contains("/var/lib/aura-build/rustup"),
        "{writable}"
    );
    assert!(!args.iter().any(|arg| arg.contains("CARGO_NET_OFFLINE")));
}

#[test]
fn a_build_gets_an_environment_built_from_nothing() {
    let jail = Jail::system();
    let log = Path::new("/tmp/build.log");
    let env = jail.environment_from(Path::new(CACHE), &step(StepKind::Build, log), node_env());
    let names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "PATH",
            "HOME",
            "LANG",
            "CARGO_HOME",
            "RUSTUP_HOME",
            "CARGO_BUILD_JOBS",
            "CARGO_TERM_COLOR",
            "CARGO_NET_OFFLINE",
            "RUSTFLAGS",
            "AURA_DIR",
        ]
    );
    for (name, value) in &env {
        assert!(
            !value.contains("/home/boxd") && !value.contains("secret") && !value.contains("bxds_"),
            "{name}={value}"
        );
    }
}

#[test]
fn an_output_that_leads_elsewhere_is_refused() {
    let top = tempfile::tempdir().expect("tempdir");
    let jail = Jail::unconfined(&top.path().join("jail"));
    let cache = top.path().join("cache");
    std::fs::create_dir_all(&cache).expect("mkdir");
    std::fs::write(cache.join("key"), "the cache's key").expect("write");
    let out = jail.output(&cache, Lane::Tips);
    let out_dir = out.parent().expect("parent").to_path_buf();
    std::fs::create_dir_all(&out_dir).expect("mkdir");
    assert!(jail.read_output(&cache, Lane::Tips).is_err(), "no output");

    std::fs::write(&out, b"aura").expect("write");
    assert_eq!(jail.read_output(&cache, Lane::Tips), Ok(b"aura".to_vec()));

    std::fs::remove_file(&out).expect("rm");
    std::os::unix::fs::symlink(cache.join("key"), &out).expect("symlink");
    let why = jail.read_output(&cache, Lane::Tips).expect_err("a link");
    assert!(why.contains("leads elsewhere"), "{why}");

    std::fs::remove_file(&out).expect("rm");
    std::fs::remove_dir(&out_dir).expect("rmdir");
    std::os::unix::fs::symlink(&cache, &out_dir).expect("symlink");
    std::fs::write(cache.join("aura"), b"planted").expect("write");
    let why = jail
        .read_output(&cache, Lane::Tips)
        .expect_err("a linked folder");
    assert!(why.contains("leads elsewhere"), "{why}");

    std::fs::remove_file(&out_dir).expect("rm");
    std::fs::create_dir_all(&out).expect("a folder named aura");
    assert!(jail.read_output(&cache, Lane::Tips).is_err(), "not a file");
}

#[test]
fn each_cache_gets_its_own_folder_under_the_root() {
    let jail = Jail::system();
    let a = jail.ns(Path::new("/home/boxd/aura-queue/aaaa/builds"));
    let b = jail.ns(Path::new("/home/boxd/aura-builds/aaaa/builds"));
    assert_ne!(a, b);
    assert!(a.starts_with(JAIL_ROOT) && b.starts_with(JAIL_ROOT));
    assert_eq!(
        jail.source(Path::new(CACHE)).file_name().expect("name"),
        "source"
    );
}

/// Builds of two caches share the rustup home: their fetch steps install
/// the toolchain one at a time, or both break it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn toolchain_installs_take_turns() {
    let top = tempfile::tempdir().expect("tempdir");
    let jail = Jail::unconfined(&top.path().join("jail"));
    let caches = [top.path().join("a"), top.path().join("b")];
    for cache in &caches {
        jail.provision(cache).await.expect("provision");
    }
    let rustup = top.path().join("jail/bin/rustup");
    let fake = "#!/bin/sh\n\
                mkdir \"$RUSTUP_HOME/installing\" 2>/dev/null || echo overlap >> \"$RUSTUP_HOME/overlaps\"\n\
                sleep 0.5\n\
                rmdir \"$RUSTUP_HOME/installing\"\n";
    std::fs::write(&rustup, fake).expect("write");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&rustup, mode).expect("chmod");
    let log = top.path().join("fetch.log");
    let fetch = || Step {
        kind: StepKind::Fetch,
        lane: Lane::Tips,
        settings: vec![
            ("AURA_TOOLCHAIN", "1.100.1".to_string()),
            ("AURA_MANIFEST", "/nonexistent/Cargo.toml".to_string()),
        ],
        timeout: Duration::from_secs(60),
        log: &log,
    };
    let (first, second) = (fetch(), fetch());
    let (a, b) = tokio::join!(jail.run(&caches[0], &first), jail.run(&caches[1], &second));
    let shown = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(a.is_ok() && b.is_ok(), "{a:?} {b:?}\n{shown}");
    let overlaps = top.path().join("jail/rustup/overlaps");
    assert!(!overlaps.exists(), "two installs ran at once");
}
