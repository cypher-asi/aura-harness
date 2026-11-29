#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::fake::FakeProvider;
use crate::provider::ExecOutput;
use std::sync::Arc;

fn plan(sizes: &[MachineSize]) -> BenchPlan {
    BenchPlan {
        sizes: sizes.to_vec(),
        install: "inst01".to_string(),
        setup: setup_script("https://github.com/o/r.git", None),
        check: check_script(),
        secrets: Vec::new(),
        rates: PriceRates::boxd_list(),
        nonce: "T1".to_string(),
    }
}

fn exit(code: i32) -> ExecOutput {
    ExecOutput {
        exit_code: code,
        stdout: Vec::new(),
        stderr: if code == 0 {
            Vec::new()
        } else {
            b"no toolchain".to_vec()
        },
    }
}

#[tokio::test]
async fn every_size_gets_a_row_and_every_machine_is_destroyed() {
    let provider = FakeProvider::new();
    provider.boot_slowly(2);
    provider.set_largest_size(MachineSize::S16x64);
    provider.shrink(MachineSize::S16x64, MachineSize::S8x32);
    // The 4x16 machine's setup fails; every other step passes.
    provider.on_exec(Arc::new(
        |machine: &str, command: &str, _: Option<&[u8]>| {
            exit(i32::from(
                machine.contains("4x16") && command.contains("rustup"),
            ))
        },
    ));
    let sizes = [
        MachineSize::S4x16,
        MachineSize::S8x32,
        MachineSize::S16x64,
        MachineSize::S32x128,
    ];

    let report = run_bench(&provider, &plan(&sizes)).await;

    assert_eq!(report.rows.len(), 4);
    assert!(matches!(
        &report.rows[0].outcome,
        BenchOutcome::Failed { step: "setup", reason } if reason.contains("no toolchain")
    ));
    assert!(matches!(
        report.rows[1].outcome,
        BenchOutcome::Ran { passed: true, .. }
    ));
    assert_eq!(report.rows[2].given_vcpu, Some(8), "boxd shrank it");
    assert!(matches!(report.rows[3].outcome, BenchOutcome::Refused(_)));
    assert!(
        provider.machine_names().is_empty(),
        "every machine destroyed"
    );
    let made = provider.calls_matching("Create(");
    assert_eq!(made.len(), 4);
    assert!(
        made.iter().all(|call| call.contains("ttl=Some(21600)")),
        "{made:?}"
    );

    let text = report.markdown();
    assert_eq!(
        text.lines().filter(|line| line.starts_with("| ")).count(),
        5
    );
    assert!(text.contains("setup failed"), "{text}");
    assert!(text.contains("boxd gave 8 vCPU instead"), "{text}");
    assert!(text.contains("refused by boxd"), "{text}");
    assert!(text.contains("Pick: **8x32**"), "{text}");
}

#[test]
fn the_pick_is_the_smallest_size_within_a_tenth_of_the_fastest() {
    let ran = |size, warm_secs| BenchRow {
        size,
        given_vcpu: Some(MachineSize::vcpu(size)),
        outcome: BenchOutcome::Ran {
            setup: Duration::from_secs(60),
            cold: Duration::from_secs(warm_secs * 3),
            warm: Duration::from_secs(warm_secs),
            passed: true,
        },
        destroy_error: None,
    };
    let report = BenchReport {
        rows: vec![
            ran(MachineSize::S8x32, 300),
            ran(MachineSize::S16x64, 160),
            ran(MachineSize::S32x128, 150),
        ],
        rates: PriceRates::boxd_list(),
    };
    assert_eq!(report.pick(), Some(MachineSize::S16x64));
    let text = report.markdown();
    assert!(
        text.contains("| 16x64 | 16 | 64 | 1.0 min | 8.0 min | 2.7 min |"),
        "{text}"
    );
}

#[test]
fn the_setup_clones_the_repo_and_the_check_runs_every_project() {
    let setup = setup_script("https://github.com/o/r.git", None);
    assert!(setup.contains("git clone --depth 50 'https://github.com/o/r.git'"));
    assert!(!setup.contains("git-credentials"));
    let private = setup_script(
        "https://github.com/o/r.git",
        Some("AURA_GH_inst01_abcd1234"),
    );
    assert!(
        private.contains("\"$AURA_GH_inst01_abcd1234\""),
        "{private}"
    );
    assert!(setup.contains("cargo-nextest"));
    let check = check_script();
    assert!(check.contains("unset AURA_QUEUE_BASE"));
    assert!(check.contains("bash scripts/queue-check.sh test"));
}
