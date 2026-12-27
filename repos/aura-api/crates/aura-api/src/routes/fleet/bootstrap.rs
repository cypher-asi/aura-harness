//! One-shot agent installation. Only on a fresh private allocation, never
//! re-claim a possibly busy machine after timeout or a lost reply. The
//! operator reconciles ambiguous allocations. No client-controlled script.
use super::{view, CloudHubs, Error, Vm};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use std::time::Duration;

pub(super) fn token() -> Result<String, Error> {
    let mut key = [0; 32];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| Error::Fleet)?;
    Ok(hex::encode(key))
}

pub(super) fn domain(vm: &Vm) -> Result<&str, Error> {
    if vm.domain == format!("{}.boxd.sh", vm.name) && aura_hub_client::is_machine_name(&vm.name) {
        Ok(&vm.domain)
    } else {
        Err(Error::Fleet)
    }
}

pub(super) async fn claim(
    hubs: &CloudHubs,
    vm: &Vm,
    instance: &str,
    build: &str,
    owner: &str,
    public_url: &str,
    plans: Vec<Value>,
) -> Result<Value, Error> {
    let boxd = &hubs.boxd;
    let node_token = token()?;
    let mut input = json!({"node_id":vm.name,"node_token":node_token,"mesh_token":token()?,"owner":owner,"public_url":public_url,"role":"agent","expires_in_secs":3600});
    if !plans.is_empty() {
        input["plans"] = Value::Array(plans);
    }
    let out = boxd
        .exec(
            instance,
            "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin",
            Some(input.to_string().into_bytes()),
            Duration::from_secs(5),
        )
        .await
        .map_err(|_| Error::Fleet)?;
    if out.exit_code != 0 || out.stdout.len() > 16384 {
        return Err(Error::Fleet);
    }
    let claimed = checked(&out.stdout, &vm.name, build)?;
    Ok(json!({"machines":[view(vm)],"claimed":claimed,"node_token":node_token,"build":build}))
}

pub(super) fn checked(bytes: &[u8], name: &str, build: &str) -> Result<Value, Error> {
    #[derive(serde::Deserialize)]
    struct Answer {
        node_id: String,
        build: String,
        port: u16,
        protocol: u32,
        sealed: usize,
    }
    let answer: Answer = serde_json::from_slice(bytes).map_err(|_| Error::Fleet)?;
    if answer.node_id != name
        || answer.build != build
        || answer.port != 8080
        || answer.protocol != 2
        || answer.sealed != 0
    {
        return Err(Error::Fleet);
    }
    // Allowlist fields. Never forward arbitrary provider output or stderr.
    Ok(json!({"node_id":name,"build":build,"port":8080,"protocol":2,"sealed":0,"tools":[]}))
}

pub(super) fn install_node(url: &str, sha: &str, role: NodeRole) -> String {
    format!(
        r#"set -eu
umask 077
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
curl -q -fsS --max-time 20 --max-filesize 536870912 -H @- -o "$t/packed" '{url}'
(ulimit -f 1048576; gzip -dc "$t/packed" > "$t/aura")
echo '{sha}  '"$t/aura" | sha256sum -c --status
sudo -n install -m 0755 "$t/aura" /usr/local/bin/aura
sudo -n install -d -o "$(id -u)" -m 0700 /workspace
{start}"#,
        start = restored_node(sha, role)
    )
}

/// A runner is only reachable via its authenticated relay.
#[derive(Clone, Copy)]
pub(in crate::routes) enum NodeRole {
    Agent,
    Runner,
}

/// The digest check has a distinct failure from a service startup failure.
pub(in crate::routes) const RELEASE_MISMATCH: i32 = 97;

/// All managed nodes use the same release check, state directory, unit,
/// and readiness probe. Do not inherit a snapshot's machine.env.
pub(in crate::routes) fn restored_node(sha: &str, role: NodeRole) -> String {
    let (bind, identity) = match role {
        NodeRole::Agent => ("0.0.0.0", ""),
        NodeRole::Runner => ("127.0.0.1", "EnvironmentFile=/etc/aura-runner.env\n"),
    };
    let start = aura_launch::vm::START_NODE.replace("EnvironmentFile=/etc/aura/machine.env", &format!(
        "{identity}UMask=0077\nEnvironment=AURA_LISTEN_ADDR={bind}:8080 AURA_NODE_REQUIRE_AUTH=1 AURA_CLOUD_NODE=1 AURA_DATA_DIR=/var/lib/aura AURA_WORKSPACE=/workspace"
    ));
    format!(
        r#"set -eu
umask 077
echo '{sha}  /usr/local/bin/aura' | sha256sum -c --status || exit {RELEASE_MISMATCH}
sudo -n install -d -o "$(id -u)" -m 0700 /var/lib/aura
attempts=8
{start}"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn agent_and_runner_share_exact_boot_and_readiness_with_only_role_environment_changed() {
        let sha = "a".repeat(64);
        let agent = restored_node(&sha, NodeRole::Agent);
        let runner = restored_node(&sha, NodeRole::Runner);
        assert!(agent.contains("AURA_LISTEN_ADDR=0.0.0.0:8080"));
        assert!(runner.contains("AURA_LISTEN_ADDR=127.0.0.1:8080"));
        assert!(runner.contains("EnvironmentFile=/etc/aura-runner.env"));
        assert!(!agent.contains("runner.env"));
        assert!(!agent.contains("machine.env"));
        assert!(agent.contains(aura_launch::vm::NODE_HEALTH));
        // A restored release has no pre-provisioned log directory. Opening
        // a path for stdout can fail with 209 before ExecStart even runs.
        assert!(agent.contains("StandardOutput=journal\nStandardError=inherit"));
        assert!(!agent.contains("/var/log/"));
        assert!(agent.contains("AURA_NODE_REQUIRE_AUTH=1"));
        assert_eq!(
            runner
                .replace("EnvironmentFile=/etc/aura-runner.env\n", "")
                .replace("AURA_LISTEN_ADDR=127.0.0.1", "AURA_LISTEN_ADDR=0.0.0.0"),
            agent
        );
        assert!(install_node("test", &sha, NodeRole::Runner).ends_with(&runner));
    }

    #[cfg(unix)]
    #[test]
    fn every_role_checks_release_before_start_and_waits_through_a_restart() {
        let fake = r#"
            sudo() { shift; "$@"; }
            sleep() { touch retried; }
            curl() { test -f started; }
            systemctl() {
                case "$1" in
                    is-active) test -f retried || return 3;;
                    start) touch started;;
                esac
                return 0
            }
        "#;
        for role in [NodeRole::Agent, NodeRole::Runner] {
            let guest = tempfile::tempdir().unwrap();
            std::fs::write(guest.path().join("aura"), "release").unwrap();
            let run = |sha: &str| {
                let script = restored_node(sha, role)
                    .replace("/usr/local/bin/aura", "./aura")
                    .replace("/run/systemd/system", ".")
                    .replace("/etc/systemd/system/", "./")
                    .replace("/var/lib/aura", "./data")
                    .replace("test -S ./data/node.sock", "test -d ./data");
                std::process::Command::new("sh")
                    .args(["-c", &format!("{fake}\n{script}")])
                    .current_dir(guest.path())
                    .output()
                    .unwrap()
            };
            assert_eq!(run(&"0".repeat(64)).status.code(), Some(RELEASE_MISMATCH));
            assert!(!guest.path().join("started").exists());
            let output = run(&hex::encode(Sha256::digest(b"release")));
            assert!(output.status.success(), "{output:?}");
            assert!(guest.path().join("retried").exists());
        }
    }
}
