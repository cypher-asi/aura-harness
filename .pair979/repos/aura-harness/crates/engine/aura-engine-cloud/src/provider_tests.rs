use super::*;

#[test]
fn statuses_parse_boxd_names() {
    assert_eq!(MachineStatus::parse("suspended"), MachineStatus::Standby);
    assert_eq!(
        MachineStatus::parse("Hibernated"),
        MachineStatus::Hibernated
    );
    assert_eq!(MachineStatus::parse("running"), MachineStatus::Running);
    assert_eq!(
        MachineStatus::parse("weird"),
        MachineStatus::Other("weird".into())
    );
    assert!(MachineStatus::Standby.is_asleep());
    assert!(!MachineStatus::Running.is_asleep());
}

#[test]
fn urls_get_a_scheme() {
    let info = MachineInfo {
        id: "1".into(),
        name: "m".into(),
        status: MachineStatus::Running,
        region: String::new(),
        vcpu: 4,
        memory_bytes: 0,
        disk_bytes: 0,
        domain: "m.boxd.sh".into(),
        public_ip: String::new(),
        ssh_port: 0,
        isolated: true,
        shared: false,
        labels: BTreeMap::new(),
        source: None,
        created_ms: 0,
        boot_ms: 0,
        last_connected_ms: 0,
    };
    assert_eq!(info.url(), "https://m.boxd.sh");
    assert_eq!(info.size(), Some(MachineSize::S4x16));
}

#[test]
fn limits_and_exec_output() {
    assert!(MachineLimit { count: 1, max: 2 }.has_room());
    assert!(!MachineLimit { count: 2, max: 2 }.has_room());
    let out = ExecOutput {
        exit_code: 1,
        stdout: b"ok".to_vec(),
        stderr: b"0123456789".to_vec(),
    };
    assert_eq!(out.stderr_tail(4), "6789");
    assert!(!out.success());
}
