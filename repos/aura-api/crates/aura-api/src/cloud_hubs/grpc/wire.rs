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

/// A private, isolated allocation with no inherited environment or
/// networks. Only a managed runner receives a named secret.
pub(super) fn private_machine(
    vm: &NewHubVm,
    org: &str,
    snapshot: Option<&str>,
    secret: Option<&str>,
) -> proto::CreateVmRequest {
    let spec = proto::MachineSpec {
        version: 1,
        base: snapshot.map(|id| proto::MachineSpecBase {
            kind: Some(proto::machine_spec_base::Kind::Snapshot(id.to_owned())),
        }),
        secrets: secret.into_iter().map(str::to_owned).collect(),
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

/// The effective machine and its spec must agree with the requested
/// binding. Older fleet servers may omit the spec for a plain create.
pub(super) fn check_machine(
    made: &proto::GetVmResponse,
    vm: &NewHubVm,
    secrets: &[&str],
    require_spec: bool,
) -> Result<(), BoxdError> {
    let access = match &made.spec {
        Some(spec) => private_access(made, spec, secrets) && spec.labels == made.labels,
        None => {
            !require_spec
                && made.isolated
                && made.org.is_empty()
                && made.org_id.is_empty()
                && made.networks.is_empty()
        }
    };
    if !access
        || made.name != vm.name
        || made.labels.len() != vm.labels.len()
        || vm
            .labels
            .iter()
            .any(|(key, value)| made.labels.get(key) != Some(value))
    {
        return Err(BoxdError::Failed {
            op: "CreateVm",
            why: "boxd did not confirm a private machine with the requested labels and access"
                .into(),
        });
    }
    Ok(())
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

// Operations staff can distinguish a blocked account from a rejected
// VM specification. Only fixed category names go to the server log.
// This classification never changes permissions, retries or cleanup.
const CREATE_HINTS: &[(&str, &[&str])] = &[
    (
        "credits",
        &[
            "insufficient credit",
            "insufficient funds",
            "not enough credit",
            "out of credits",
            "no credits",
            "credits exhausted",
            "balance is too low",
            "low balance",
        ],
    ),
    ("top_up", &["top up", "top-up"]),
    ("balance_check", &["credit balance", "funds", "no credit"]),
    (
        "payment_method",
        &["payment method", "credit card", "debit card"],
    ),
    (
        "billing",
        &[
            "payment",
            "charge",
            "billing",
            "subscription",
            "past due",
            "invoice",
            "balance",
            "credit",
            "spending",
        ],
    ),
    (
        "limit",
        &["machine limit", "vm limit", "max_vms", "too many", "quota"],
    ),
    ("image", &["snapshot", "base image", "capture"]),
    (
        "credential",
        &["secret", "api key", "permission", "member key", "token"],
    ),
    (
        "isolation",
        &["isolat", "shared", "network", "egress", "private"],
    ),
    (
        "infrastructure",
        &[
            "capacity",
            "region",
            "host",
            "available",
            "space",
            "resource",
        ],
    ),
    (
        "account_status",
        &[
            "suspend",
            "disable",
            "restrict",
            "block",
            "verification",
            "verify",
        ],
    ),
    (
        "organization",
        &["organization", "organisation", "org ", "account", "owner"],
    ),
    (
        "configuration",
        &[
            "version",
            "size",
            "spec",
            "vcpu",
            "memory",
            "name",
            "delete_after",
        ],
    ),
];

fn create_category(message: &str) -> &'static str {
    let lower = message.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return "empty";
    }
    CREATE_HINTS
        .iter()
        .find(|(_, terms)| terms.iter().any(|term| lower.contains(term)))
        .map_or("unclassified", |(category, _)| *category)
}

/// Never keep metadata, or a `SetVar` message that could echo its value.
pub(super) fn status_error(op: &'static str, status: &tonic::Status) -> BoxdError {
    use tonic::Code;
    if op == "CreateVm" {
        tracing::warn!(
            status = ?status.code(),
            category = create_category(status.message()),
            "Boxd allocation refused"
        );
    }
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
