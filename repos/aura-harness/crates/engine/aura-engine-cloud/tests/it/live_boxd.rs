//! Live checks against the real boxd API. Ignored by default; run with
//!
//! ```sh
//! cargo test -p aura-engine-cloud --test it -- live_boxd::read_only_calls_succeed --exact --ignored --nocapture
//! ```
//!
//! with `BOXD_API_KEY` set (a `.env` works). `read_only_calls_succeed`
//! creates nothing and costs nothing.

// Integration-test crate: test code may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use aura_engine_cloud::{BoxdProvider, CloudError, MachineOrigin, NewMachine, VmProvider};

fn provider() -> BoxdProvider {
    let _ = aura_config::env_file::load();
    let config = aura_config::CloudConfig::from_env().expect("cloud settings");
    assert!(
        config.is_configured(),
        "{}",
        aura_config::MISSING_CREDENTIAL_NOTICE
    );
    BoxdProvider::from_config(&config).expect("provider")
}

#[tokio::test]
#[ignore = "talks to the real boxd API; needs BOXD_API_KEY"]
async fn read_only_calls_succeed() {
    let boxd = provider();
    let limit = boxd.machine_limit().await.expect("machine limit");
    println!("machines: {} of {}", limit.count, limit.max);
    let machines = boxd.list(&[]).await.expect("list machines");
    println!("listed {} machines", machines.len());
    for machine in &machines {
        println!(
            "  {} {} {}",
            machine.name,
            machine.status.as_str(),
            machine.region
        );
    }
    match boxd.balance().await {
        Ok(balance) => println!("balance: {balance:?}"),
        Err(err) => println!("balance unavailable (fine for API keys): {err}"),
    }
    let snapshot = boxd.snapshot("aura-base").await.expect("snapshot lookup");
    println!("aura-base snapshot: {snapshot:?}");
}

/// A small fresh probe machine, which also deletes itself after 30
/// minutes if the test dies.
fn probe_spec() -> NewMachine {
    let name = format!(
        "aura-probe-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    );
    let mut spec = NewMachine::named(&name);
    spec.size = aura_config::MachineSize::S1x4;
    spec.delete_after_secs = Some(30 * 60);
    spec.labels.insert("aura.role".into(), "probe".into());
    spec
}

/// Run a few commands on `machine`, upload a file and read it back.
async fn probe(boxd: &BoxdProvider, machine: &str) -> Result<(), CloudError> {
    let out = boxd
        .exec(
            machine,
            "cat /etc/os-release | head -2; ldd --version | head -1; uname -m; whoami; \
             sudo -n true && echo sudo-ok; nproc; free -g | head -2; df -h / | tail -1; \
             command -v curl git cc || true",
            None,
            Duration::from_secs(120),
        )
        .await?;
    println!(
        "exit {}\n{}\n{}",
        out.exit_code,
        out.stdout_text(),
        out.stderr_tail(2000)
    );
    let written = boxd
        .upload(machine, "/tmp/aura-probe.txt", b"hello boxd".to_vec())
        .await?;
    let back = boxd.download(machine, "/tmp/aura-probe.txt", 1024).await?;
    println!(
        "uploaded {written} bytes, read back {:?}",
        String::from_utf8_lossy(&back)
    );
    let stdin = boxd
        .exec(
            machine,
            "cat",
            Some(b"piped stdin".to_vec()),
            Duration::from_secs(30),
        )
        .await?;
    println!("stdin echo: {:?}", stdin.stdout_text());
    let info = boxd.get(machine).await?;
    println!("machine: {info:?}");
    Ok(())
}

/// Creates one small fresh machine, runs a few commands, uploads and
/// reads back a file, then destroys it. Costs a fraction of a cent; the
/// machine also deletes itself after 30 minutes if the test dies.
#[tokio::test]
#[ignore = "creates a real boxd machine; needs BOXD_API_KEY"]
async fn a_machine_runs_commands_and_is_destroyed() {
    let boxd = provider();
    let spec = probe_spec();
    let started = std::time::Instant::now();
    let machine = boxd
        .create(&spec, &MachineOrigin::Fresh)
        .await
        .expect("create");
    println!(
        "created {} ({}) in {:?}: {:?}",
        machine.name,
        machine.id,
        started.elapsed(),
        machine.status
    );
    let result = probe(&boxd, &machine.name).await;
    boxd.destroy(&machine.name).await.expect("destroy");
    let gone = boxd.get(&machine.name).await.expect("get after destroy");
    println!("after destroy: {:?}", gone.map(|m| m.status));
    result.expect("probe commands");
}

type FixtureResult = Result<(), Box<dyn std::error::Error>>;

async fn run_xyolo_fixture(boxd: &BoxdProvider, id: &str, binary: Vec<u8>) -> FixtureResult {
    const PATH: &str = "/tmp/aura-xyolo-fixture";
    boxd.upload(id, PATH, binary).await?;
    for test in [
        "xyolo::tests::pinned_after_path_replacement",
        "xyolo::tests::rejects_links_nonfiles_paths_and_oversize",
        "xyolo::tests::rejects_unsafe_roots",
    ] {
        let cmd =
            format!("chmod 700 {PATH} && {PATH} --exact {test} --format pretty --color never");
        let out = boxd.exec(id, &cmd, None, Duration::from_secs(120)).await?;
        let passed = format!("test {test} ... ok");
        if out.exit_code != 0 || !out.stdout_text().lines().any(|line| line == passed) {
            return Err(format!(
                "missing pass for {test} (exit {}): {}\n{}",
                out.exit_code,
                out.stdout_text(),
                out.stderr_tail(2000)
            )
            .into());
        }
        println!("{passed}");
    }
    Ok(())
}

/// Only destroy by provider id. If create lost its response, recover the id
/// by the unique name and verify ownership before attempting deletion.
async fn cleanup_fixture(boxd: &BoxdProvider, id: &str) -> FixtureResult {
    for _ in 0..5 {
        let deletion = boxd.destroy(id).await;
        match boxd.get(id).await {
            Ok(None) => return Ok(()),
            status => eprintln!(
                "cleanup {id}: destroy={deletion:?}, get={:?}",
                status.map(|m| m.map(|m| m.status))
            ),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Err(format!("could not confirm deletion of {id}; check the test org").into())
}

#[tokio::test]
#[ignore = "creates a disposable real boxd VM; see docs/xyolo-verification.md"]
async fn xyolo_guest_fixture() -> FixtureResult {
    // Do not load .env or fall back to the credential's default org.
    let org = std::env::var("AURA_XYOLO_TEST_ORG")?;
    let config = aura_config::CloudConfig::from_env()?;
    if org.trim().is_empty()
        || config.org.as_deref() != Some(&org)
        || std::env::var("AURA_XYOLO_LIVE").as_deref() != Ok("1")
    {
        return Err("require AURA_XYOLO_LIVE=1 and BOXD_ORG matching AURA_XYOLO_TEST_ORG".into());
    }
    let binary = std::fs::read(
        std::env::var_os("AURA_XYOLO_FIXTURE_BINARY").ok_or("missing AURA_XYOLO_FIXTURE_BINARY")?,
    )?;
    if !binary.starts_with(b"\x7fELF") {
        return Err("fixture must be a guest Linux ELF test executable".into());
    }
    let boxd = BoxdProvider::from_config(&config)?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let mut spec = NewMachine::named(format!("xyolo-{}", &nonce[..16]));
    spec.size = aura_config::MachineSize::S1x4;
    spec.delete_after_secs = Some(30 * 60);
    spec.labels.insert("aura.fixture".into(), nonce.clone());
    println!("creating disposable {} in {org}", spec.name);
    let machine = match boxd.create(&spec, &MachineOrigin::Fresh).await {
        Ok(machine) => machine,
        Err(err) => {
            eprintln!("create {} failed: {err}", spec.name);
            if let Some(machine) = boxd.get(&spec.name).await? {
                if machine.labels.get("aura.fixture") == Some(&nonce) {
                    cleanup_fixture(&boxd, &machine.id).await?;
                }
            }
            return Err(err.into());
        }
    };
    let result = run_xyolo_fixture(&boxd, &machine.id, binary).await;
    cleanup_fixture(&boxd, &machine.id).await?;
    println!("confirmed deletion of {}", spec.name);
    result
}

/// Which `org` value boxd's `SetVar` accepts for an unattached secret.
#[tokio::test]
#[ignore = "sets and removes a throwaway boxd secret; needs BOXD_API_KEY"]
async fn which_org_value_secrets_take() {
    let boxd = provider();
    let (orgs, default) = boxd.orgs().await.expect("orgs");
    println!("default org id: {default}");
    let mut candidates = vec![String::new()];
    for (id, slug, name) in &orgs {
        println!("org: id={id} slug={slug} name={name}");
        candidates.extend([id.clone(), slug.clone(), name.clone()]);
    }
    let _ = aura_config::env_file::load();
    for org in candidates {
        let mut config = aura_config::CloudConfig::from_env().expect("cloud settings");
        config.org = (!org.is_empty()).then(|| org.clone());
        let probe = BoxdProvider::from_config(&config).expect("provider");
        let secret = aura_engine_cloud::HostSecret {
            name: "AURA_PROBE_SECRET_ORG".into(),
            value: zeroize::Zeroizing::new("unlinked".into()),
            domains: vec!["example.com".into()],
            replace_in: vec!["headers".into()],
        };
        let set = probe.set_secret(&secret).await;
        println!("org {org:?}: set {set:?}");
        if set.is_ok() {
            println!("  remove {:?}", probe.remove_secret(&secret.name).await);
        }
    }
}
