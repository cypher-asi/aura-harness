//! boxd's messages: the requests [`super::GrpcBoxd`] builds, how its
//! answers map to [`Vm`] and how its gRPC statuses map to [`BoxdError`].
//! Pure, so the tests need no network. Mirrors the harness's
//! `aura-engine-cloud` `boxd::wire` and `token`.

use std::collections::BTreeMap;

use super::proto;
use crate::cloud_hubs::boxd::{BoxdError, NewHubVm, Vm, VmStatus};

/// The longest server message kept in an error.
const MAX_WHY: usize = 300;

/// `raw` as an endpoint URL: `https://` unless it names a scheme (or is
/// local, then `http://`), with no trailing `/`.
pub(super) fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.contains("://") {
        trimmed.to_string()
    } else if trimmed.starts_with("localhost") || trimmed.starts_with("127.") {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    }
}

/// The endpoint for `region` given the home endpoint `base`: only boxd's
/// own cluster has region subdomains (`nyc.boxd.sh:9443`).
pub(super) fn region_endpoint(base: &str, region: &str) -> String {
    if region.is_empty() {
        return base.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    if rest.starts_with("boxd.sh") {
        format!("{scheme}://{region}.{rest}")
    } else {
        base.to_string()
    }
}

/// The API key exchange endpoint for a gRPC base URL: `https://app.<host>`
/// for boxd's own cluster, its regions sharing the home console.
pub(super) fn exchange_url_for(base_url: &str) -> String {
    let without_scheme = base_url
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let host = without_scheme
        .split(['/', ':'])
        .next()
        .unwrap_or(without_scheme);
    let console = if host == "boxd.sh" || host.ends_with(".boxd.sh") {
        "app.boxd.sh".to_string()
    } else {
        format!("app.{host}")
    };
    format!("https://{console}/api/v1/auth/token")
}

/// The org a key acts in when `BOXD_ORG` isn't set: its default org, or
/// its only one, by slug (boxd refuses org ids in some calls).
pub(super) fn pick_org(answer: &proto::ListOrgsResponse) -> Option<String> {
    let slug = |org: &proto::OrgSummary| {
        if org.slug.is_empty() {
            org.name.clone()
        } else {
            org.slug.clone()
        }
    };
    if let Some(org) = answer
        .orgs
        .iter()
        .find(|org| org.id == answer.default_org_id)
    {
        return Some(slug(org));
    }
    match answer.orgs.as_slice() {
        [only] => Some(slug(only)),
        _ => None,
    }
}

/// boxd's status string as making a hub sees it.
pub(super) fn vm_status(raw: &str) -> VmStatus {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "running" | "ready" => VmStatus::Running,
        "creating" | "starting" | "booting" | "pending" | "provisioning" | "restoring"
        | "waking" | "resuming" => VmStatus::Starting,
        "asleep" | "suspended" | "standby" | "paused" | "hibernated" | "hibernating"
        | "stopped" | "stopping" => VmStatus::Stopped,
        _ => VmStatus::Other(trimmed.to_string()),
    }
}

/// What starting a machine in status `raw` takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StartCall {
    /// Running or on its way up: nothing.
    Nothing,
    /// Shut down: `StartVm`.
    Start,
    /// Asleep (standby or hibernated), or a status this build doesn't
    /// know: `WakeVm`.
    Wake,
}

/// The call that starts a machine boxd says is `raw`.
pub(super) fn start_call(raw: &str) -> StartCall {
    match raw.trim().to_ascii_lowercase().as_str() {
        "stopped" | "stopping" => StartCall::Start,
        _ => match vm_status(raw) {
            VmStatus::Running | VmStatus::Starting => StartCall::Nothing,
            VmStatus::Stopped | VmStatus::Other(_) => StartCall::Wake,
        },
    }
}

/// boxd's machine answer as a [`Vm`].
pub(super) fn vm_from(vm: proto::GetVmResponse) -> Vm {
    // `access_domain` is the cluster's (or the org's) domain; the machine
    // answers at `<name>.<access_domain>`.
    let base = if vm.access_domain.is_empty() {
        "boxd.sh"
    } else {
        vm.access_domain.as_str()
    };
    let domain = if base.starts_with(&format!("{}.", vm.name)) {
        base.to_string()
    } else {
        format!("{}.{base}", vm.name)
    };
    Vm {
        status: vm_status(&vm.status),
        isolated: vm.isolated,
        // `org` names the org the machine is shared with; empty, private.
        shared: !vm.org.is_empty() || !vm.org_id.is_empty(),
        labels: vm.labels.into_iter().collect::<BTreeMap<_, _>>(),
        region: vm.region,
        domain,
        name: vm.name,
    }
}

/// The `CreateVm` request for a hub machine: isolated (no in-machine
/// boxd credential), private to the creating account (not shared), with
/// no env, secrets or networks.
pub(super) fn create_vm_request(vm: &NewHubVm, org: &str) -> proto::CreateVmRequest {
    private_machine(vm, org, None, Vec::new())
}

pub(super) fn create_runner_request(
    vm: &NewHubVm,
    org: &str,
    secret: &str,
    snapshot: &str,
) -> proto::CreateVmRequest {
    let base = proto::MachineSpecBase {
        kind: Some(proto::machine_spec_base::Kind::Snapshot(
            snapshot.to_string(),
        )),
    };
    private_machine(vm, org, Some(base), vec![secret.to_string()])
}

pub(super) fn private_machine(
    vm: &NewHubVm,
    org: &str,
    base: Option<proto::MachineSpecBase>,
    secrets: Vec<String>,
) -> proto::CreateVmRequest {
    let spec = proto::MachineSpec {
        version: 1,
        base,
        secrets,
        size: vm.size.clone(),
        labels: vm.labels.clone().into_iter().collect(),
        isolated: true,
        ..Default::default()
    };
    proto::CreateVmRequest {
        name: vm.name.clone(),
        org: org.to_string(),
        shared: false,
        spec: Some(spec),
        ..Default::default()
    }
}

pub(super) fn runner_secret_request(org: &str, secret: &str, value: &str) -> proto::SetVarRequest {
    proto::SetVarRequest {
        org: org.to_string(),
        kind: "secret".into(),
        name: secret.to_string(),
        value: value.to_string(),
        scope: "private-unattached".into(),
        domains: vec!["github.com".into(), "api.github.com".into()],
        replace_in: vec!["headers".into()],
    }
}

/// A reply without `machine` is not an allocation receipt. A later lookup
/// by name could identify an entirely different instance.
pub(super) fn created_runner(
    answer: proto::CreateVmResponse,
    name: &str,
    secret: &str,
) -> Result<proto::GetVmResponse, BoxdError> {
    created_private(answer, name, &[secret])
}

/// Compare the initial receipt and a fresh lookup by the provider ID.
/// An omitted embedded readback is allowed; a contradictory one is not.
pub(super) fn checked_image(
    answer: &proto::CreateVmResponse,
    current: proto::GetVmResponse,
    name: &str,
) -> Result<proto::GetVmResponse, BoxdError> {
    let shared = |vm: &proto::GetVmResponse| !vm.org.is_empty() || !vm.org_id.is_empty();
    let initial = answer.machine.as_ref();
    tracing::warn!(
        create_shared = ?initial.map(shared),
        get_shared = shared(&current),
        get_isolated = current.isolated,
        same_instance = current.vm_id == answer.vm_id && current.name == name,
        "image allocation visibility"
    );
    if let Some(created) = initial {
        if shared(created)
            || !created.isolated
            || !created.networks.is_empty()
            || created.vm_id != current.vm_id
            || created.name != current.name
            || created.labels != current.labels
            || created
                .spec
                .as_ref()
                .is_some_and(|spec| Some(spec) != current.spec.as_ref())
        {
            return Err(BoxdError::Failed {
                op: "CreateVm",
                why: "boxd did not confirm a private machine at creation".into(),
            });
        }
    }
    created_private(
        proto::CreateVmResponse {
            vm_id: answer.vm_id.clone(),
            machine: Some(current),
            ..Default::default()
        },
        name,
        &[],
    )
}

/// Snapshot restores merge lists and maps. Require the exact intended
/// access both at creation and around a live spec change.
pub(super) fn private_access(
    vm: &proto::GetVmResponse,
    spec: &proto::MachineSpec,
    secrets: &[&str],
) -> bool {
    vm.isolated
        && vm.org.is_empty()
        && vm.org_id.is_empty()
        && vm.networks.is_empty()
        && spec.networks.is_empty()
        && spec.env.is_empty()
        && spec.connections.is_empty()
        && spec.agents.is_empty()
        && spec.secrets.as_slice() == secrets
}

pub(super) fn created_private(
    answer: proto::CreateVmResponse,
    name: &str,
    secrets: &[&str],
) -> Result<proto::GetVmResponse, BoxdError> {
    let refused = || BoxdError::Failed {
        op: "CreateVm",
        why: "boxd did not confirm a private machine with the requested access".into(),
    };
    let made = answer.machine.ok_or_else(|| {
        tracing::warn!("private allocation: missing readback");
        refused()
    })?;
    let spec = made.spec.as_ref().ok_or_else(|| {
        tracing::warn!("private allocation: missing spec");
        refused()
    })?;
    if made.name != name
        || (!answer.vm_id.is_empty() && answer.vm_id != made.vm_id)
        || (!answer.name.is_empty() && answer.name != made.name)
        || !private_access(&made, spec, secrets)
    {
        tracing::warn!(
            isolated = made.isolated,
            shared = !made.org.is_empty(),
            org_id = !made.org_id.is_empty(),
            networks = made.networks.len(),
            spec_networks = spec.networks.len(),
            environment = spec.env.len(),
            connections = spec.connections.len(),
            agents = spec.agents.len(),
            secrets = spec.secrets.len(),
            "private allocation: inconsistent readback"
        );
        return Err(refused());
    }
    Ok(made)
}

/// `ListVms`' label selector: one `key=value` per label, ANDed.
pub(super) fn label_selector(labels: &[(&str, &str)]) -> Vec<String> {
    labels
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect()
}

/// The `Exec` chunks: the first names the machine and the command (and
/// says whether stdin follows), the next carries stdin. The stream ending
/// after them is end of input.
pub(super) fn exec_chunks(
    name: &str,
    command: &str,
    stdin: Option<&[u8]>,
) -> Vec<proto::ExecChunk> {
    let mut chunks = vec![proto::ExecChunk {
        vm_id: name.to_string(),
        command: command.to_string(),
        stdin: stdin.is_some(),
        ..Default::default()
    }];
    if let Some(input) = stdin.filter(|input| !input.is_empty()) {
        chunks.push(proto::ExecChunk {
            data: input.to_vec(),
            stdin: true,
            ..Default::default()
        });
    }
    chunks
}

/// Never keep metadata, or a `SetVar` message that could echo its value.
pub(super) fn status_error(op: &'static str, status: &tonic::Status) -> BoxdError {
    use tonic::Code;
    let why = || {
        if op == "SetVar" {
            return format!("{:?}", status.code());
        }
        let message = status.message().trim();
        let cut: String = message.chars().take(MAX_WHY).collect();
        if cut.is_empty() {
            format!("{:?}", status.code())
        } else {
            format!("{:?}: {cut}", status.code())
        }
    };
    match status.code() {
        Code::NotFound => BoxdError::NotFound { op },
        Code::PermissionDenied => BoxdError::PermissionDenied { op },
        Code::AlreadyExists => BoxdError::AlreadyExists { op },
        Code::Unavailable | Code::DeadlineExceeded | Code::Aborted => {
            BoxdError::Unavailable { op, why: why() }
        }
        _ => BoxdError::Failed { op, why: why() },
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
