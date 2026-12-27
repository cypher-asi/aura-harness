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

pub(super) fn install_node(url: &str, sha: &str, bind: &str) -> String {
    format!(
        r#"set -eu
umask 077
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
curl -q -fsS --max-time 20 --max-filesize 536870912 -H @- -o "$t/packed" '{url}'
(ulimit -f 1048576; gzip -dc "$t/packed" > "$t/aura")
echo '{sha}  '"$t/aura" | sha256sum -c --status
sudo -n install -m 0755 "$t/aura" /usr/local/bin/aura
sudo -n install -d -o "$(id -u)" -m 0700 /workspace /var/lib/aura
{start}"#,
        start = run_node(bind)
    )
}

/// Start the node of a machine restored from the published release, whose
/// binary is checked against `sha` first. Nothing is downloaded.
pub(super) fn restored_node(sha: &str, bind: &str) -> String {
    format!(
        r#"set -eu
umask 077
echo '{sha}  /usr/local/bin/aura' | sha256sum -c --status
sudo -n install -d -o "$(id -u)" -m 0700 /var/lib/aura
{start}"#,
        start = run_node(bind)
    )
}

/// Wait for liveness only. Even on snapshot restore, the socket and public
/// `/health` do not imply a claim. Protected routes such as `/v1/processes`
/// return 503 until the new process accepts its claim; waiting on them here
/// would prevent that claim. Validate the stdin claim reply before retaining
/// the instance, handing out credentials or probing a managed runner.
pub(in crate::routes) fn run_node(bind: &str) -> String {
    // Use the harness service verbatim, but never inherit a snapshot's
    // machine.env (especially its public bind address) on a managed VM.
    let identity = if bind == "127.0.0.1" {
        "EnvironmentFile=/etc/aura-runner.env\n"
    } else {
        ""
    };
    concat!(
        "attempts=8\n",
        include_str!("../../../../../../aura-harness/crates/engine/aura-engine-cloud/src/vm/service.sh"),
        include_str!("../../../../../../aura-harness/crates/engine/aura-engine-cloud/src/vm/node.sh"),
        include_str!("../../../../../../aura-harness/crates/engine/aura-engine-cloud/src/vm/node.service"),
        include_str!("../../../../../../aura-harness/crates/engine/aura-engine-cloud/src/vm/ready.sh"),
    )
    .replace("EnvironmentFile=/etc/aura/machine.env", &format!(
        "{identity}UMask=0077\nEnvironment=AURA_LISTEN_ADDR={bind}:8080 AURA_NODE_REQUIRE_AUTH=1 AURA_CLOUD_NODE=1 AURA_DATA_DIR=/var/lib/aura AURA_WORKSPACE=/workspace"
    ))
}
