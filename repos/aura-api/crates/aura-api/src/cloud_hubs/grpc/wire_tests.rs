use super::*;

#[test]
fn urls_get_a_scheme_and_lose_a_trailing_slash() {
    assert_eq!(normalize_url("boxd.sh:9443/"), "https://boxd.sh:9443");
    assert_eq!(
        normalize_url("https://boxd.sh:9443"),
        "https://boxd.sh:9443"
    );
    assert_eq!(normalize_url("127.0.0.1:9443"), "http://127.0.0.1:9443");
}

#[test]
fn only_boxds_own_cluster_has_region_endpoints() {
    assert_eq!(
        region_endpoint("https://boxd.sh:9443", "nyc"),
        "https://nyc.boxd.sh:9443"
    );
    assert_eq!(
        region_endpoint("https://boxd.sh:9443", ""),
        "https://boxd.sh:9443"
    );
    assert_eq!(
        region_endpoint("https://boxd.example.com:9443", "nyc"),
        "https://boxd.example.com:9443"
    );
}

#[test]
fn the_exchange_is_at_the_home_console() {
    assert_eq!(
        exchange_url_for("https://nyc.boxd.sh:9443"),
        "https://app.boxd.sh/api/v1/auth/token"
    );
    assert_eq!(
        exchange_url_for("https://boxd.example.com:9443"),
        "https://app.boxd.example.com/api/v1/auth/token"
    );
}

fn org(id: &str, slug: &str) -> proto::OrgSummary {
    proto::OrgSummary {
        id: id.to_string(),
        slug: slug.to_string(),
        ..Default::default()
    }
}

#[test]
fn the_default_org_or_the_only_one_is_picked() {
    let answer = proto::ListOrgsResponse {
        orgs: vec![org("1", "one"), org("2", "two")],
        default_org_id: "2".to_string(),
    };
    assert_eq!(pick_org(&answer).as_deref(), Some("two"));
    let only = proto::ListOrgsResponse {
        orgs: vec![org("1", "one")],
        default_org_id: String::new(),
    };
    assert_eq!(pick_org(&only).as_deref(), Some("one"));
    let many = proto::ListOrgsResponse {
        orgs: vec![org("1", "one"), org("2", "two")],
        default_org_id: String::new(),
    };
    assert_eq!(pick_org(&many), None);
}

#[test]
fn statuses_map_to_what_making_a_hub_needs() {
    assert_eq!(vm_status("running"), VmStatus::Running);
    assert_eq!(vm_status("Creating"), VmStatus::Starting);
    assert_eq!(vm_status("asleep"), VmStatus::Stopped);
    assert_eq!(vm_status("odd"), VmStatus::Other("odd".to_string()));
    assert_eq!(start_call("stopped"), StartCall::Start);
    assert_eq!(start_call("asleep"), StartCall::Wake);
    assert_eq!(start_call("running"), StartCall::Nothing);
}

#[test]
fn a_hub_machine_is_created_isolated_and_private_with_its_labels() {
    let vm = NewHubVm {
        name: "aura-hub-x".to_string(),
        size: "2x8".to_string(),
        labels: BTreeMap::from([("aura.role".to_string(), "hub".to_string())]),
    };
    let request = private_machine(&vm, "org-1", None, None);
    assert_eq!(request.name, "aura-hub-x");
    assert_eq!(request.org, "org-1");
    assert!(!request.shared);
    let spec = request.spec.expect("a spec");
    assert!(spec.isolated);
    assert_eq!(spec.size, "2x8");
    assert_eq!(
        spec.labels.get("aura.role").map(String::as_str),
        Some("hub")
    );
    assert!(spec.env.is_empty() && spec.secrets.is_empty() && spec.networks.is_empty());
}

#[test]
fn a_machine_answer_reads_as_a_vm() {
    let answer = proto::GetVmResponse {
        name: "aura-hub-x".to_string(),
        status: "running".to_string(),
        isolated: true,
        region: "nyc".to_string(),
        access_domain: "boxd.sh".to_string(),
        ..Default::default()
    };
    let vm = vm_from(answer);
    assert_eq!(vm.domain, "aura-hub-x.boxd.sh");
    assert!(vm.isolated && !vm.shared);
    assert_eq!(vm.status, VmStatus::Running);
}

#[test]
fn exec_sends_the_command_first_and_stdin_after() {
    let chunks = exec_chunks("m", "cat", Some(b"key"));
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].command, "cat");
    assert!(chunks[0].data.is_empty());
    assert_eq!(chunks[1].data, b"key");
    assert_eq!(exec_chunks("m", "true", None).len(), 1);
}

#[test]
fn statuses_map_to_errors_without_metadata() {
    let not_found = tonic::Status::not_found("no vm");
    assert!(status_error("GetVm", &not_found).is_out_of_reach());
    let denied = tonic::Status::permission_denied("no");
    assert!(status_error("Exec", &denied).is_out_of_reach());
    let down = tonic::Status::unavailable("down");
    assert!(status_error("GetVm", &down).is_transient());
    let exists = tonic::Status::already_exists("taken");
    assert_eq!(
        status_error("CreateVm", &exists),
        BoxdError::AlreadyExists { op: "CreateVm" }
    );
    assert_eq!(label_selector(&[("a", "b")]), vec!["a=b".to_string()]);
}

#[test]
fn create_refusals_use_only_fixed_operator_categories() {
    for (message, expected) in [
        ("Insufficient CREDITS for org [redacted]", "credits"),
        ("unable to read credit balance", "balance_check"),
        ("Top up to allocate", "top_up"),
        ("Payment method required", "payment_method"),
        ("machine limit reached", "limit"),
        ("snapshot not ready", "image"),
        ("No capacity in location", "infrastructure"),
        ("spec not supported", "configuration"),
        ("", "empty"),
        ("unfamiliar value", "unclassified"),
    ] {
        assert_eq!(create_category(message), expected);
    }
}
