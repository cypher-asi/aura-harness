//! One-shot agent installation. Only on a fresh private allocation, never
//! re-claim a possibly busy machine after timeout or a lost reply. The
//! operator reconciles ambiguous allocations. No client-controlled script.
use super::{verify, view, CloudHubs, Error, NewHubVm, Vm, VmStatus, LABEL_ROLE};
use crate::cloud_hubs::{scripts, CloudBuildSource};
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

pub(super) async fn start(
    hubs: &CloudHubs,
    slot: &NewHubVm,
    release: &CloudBuildSource,
    agent: &str,
    owner: &str,
    reservation: Option<super::agents::Reservation<'_>>,
) -> Result<Value, Error> {
    for (key, expected) in [
        (LABEL_ROLE, "agent"),
        ("aura.agent", agent),
        ("aura.owner", owner),
    ] {
        if expected.is_empty() || slot.labels.get(key).map(String::as_str) != Some(expected) {
            return Err(Error::Fleet);
        }
    }
    let boxd = &hubs.boxd;
    if boxd
        .get(&slot.name)
        .await
        .map_err(|_| Error::Fleet)?
        .is_some()
    {
        return Err(Error::Fleet);
    }
    let holder = boxd
        .get(&release.holder)
        .await
        .map_err(|_| Error::Fleet)?
        .filter(|vm| {
            vm.name == release.holder && vm.is_build_holder() && vm.status == VmStatus::Running
        })
        .ok_or(Error::Fleet)?;
    let url = scripts::packed_url(domain(&holder)?, &release.build);
    if let Some(reservation) = reservation {
        reservation.commit(agent, &slot.name, release).await?;
    }
    let vm = allocate(hubs, slot).await?;
    let public_url = format!("https://{}", domain(&vm)?);
    let install = install_command(&url, &release.sha256);
    let result = boxd
        .exec(
            &vm.name,
            &install,
            Some(scripts::capability_stdin(&release.capability)),
            Duration::from_secs(34),
        )
        .await
        .map_err(|_| Error::Fleet)?;
    if result.exit_code != 0 {
        return Err(Error::Fleet);
    }
    claim(hubs, &vm, &vm.name, &release.build, owner, &public_url).await
}

// Creation can return before the domain or the running status. Revalidate
// the entire binding on each bounded read, never wake or adopt another VM.
async fn allocate(hubs: &CloudHubs, slot: &NewHubVm) -> Result<Vm, Error> {
    let mut vm = hubs.boxd.create(slot).await.map_err(|_| Error::Fleet)?;
    for attempt in 0..=8 {
        verify(&vm, slot)?;
        if vm.status == VmStatus::Running && !vm.domain.is_empty() {
            return Ok(vm);
        }
        if attempt == 8 || !matches!(vm.status, VmStatus::Starting | VmStatus::Running) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        vm = hubs
            .boxd
            .get(&slot.name)
            .await
            .map_err(|_| Error::Fleet)?
            .ok_or(Error::Fleet)?;
    }
    Err(Error::Fleet)
}

pub(super) async fn claim(
    hubs: &CloudHubs,
    vm: &Vm,
    instance: &str,
    build: &str,
    owner: &str,
    public_url: &str,
) -> Result<Value, Error> {
    let boxd = &hubs.boxd;
    let node_token = token()?;
    let input = json!({"node_id":vm.name,"node_token":node_token,"mesh_token":token()?,"owner":owner,"public_url":public_url,"role":"agent","expires_in_secs":3600});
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

fn install_command(url: &str, sha: &str) -> String {
    install_node(url, sha, "0.0.0.0")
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

pub(super) fn run_node(bind: &str) -> String {
    format!(
        r#"export AURA_LISTEN_ADDR={bind}:8080 AURA_NODE_REQUIRE_AUTH=1 AURA_CLOUD_NODE=1 AURA_DATA_DIR=/var/lib/aura AURA_WORKSPACE=/workspace
nohup /usr/local/bin/aura run --ui none </dev/null >/var/lib/aura/node.log 2>&1 &
for i in $(seq 1 8); do test -S /var/lib/aura/node.sock && curl -q -fsS --max-time 1 http://127.0.0.1:8080/health >/dev/null && exit 0; sleep 1; done
exit 1"#
    )
}
