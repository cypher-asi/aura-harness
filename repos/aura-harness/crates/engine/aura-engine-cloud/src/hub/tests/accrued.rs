//! A machine's running cost is recorded on its ledger and a hub started
//! later, over the same store, counts on from it.

use super::reconnects::place_on;
use super::*;
use crate::MachineStatus;
use aura_core_types::VmEvent;

const MACHINE: &str = "aura-cost-0101";

fn stats(sampled_ms: u64, cpu_busy_secs: f64) -> HostStats {
    HostStats {
        sampled_ms,
        cpu_busy_secs,
        mem_used_bytes: 2 << 30,
        disk_used_bytes: 20 << 30,
        ..HostStats::default()
    }
}

fn accrued_rows(hub: &CloudHub, agent: AgentId) -> Vec<i64> {
    (hub.ledger_rows(agent, 100).into_iter())
        .filter(|row| row.event == VmEvent::Accrued)
        .filter_map(|row| row.usage.map(|usage| usage.cost_micro))
        .collect()
}

#[tokio::test]
async fn a_machines_cost_is_recorded_and_a_new_hub_counts_on_from_it() {
    let (hub, fake, dir) = hub();
    let agent = AgentId::new([5; 32]);
    let hex = agent.to_hex();
    place_on(&hub, &fake, agent, MACHINE, MachineStatus::Running).await;
    let start = now_ms() - 600_000;
    for i in 0..61_u32 {
        hub.track(
            &hex,
            stats(start + u64::from(i) * 5_000, f64::from(i) * 5.0),
        );
    }
    hub.record_accrued_now();
    assert!(
        accrued_rows(&hub, agent).is_empty(),
        "not before the ledger was read"
    );

    hub.seed_meters().await;
    assert!(hub.meter_of(&hex).is_seeded());
    hub.record_accrued_now();
    hub.record_accrued_now();
    let total = hub.cost(agent).expect("a machine").total();
    assert!(total > 0.0);
    let rows = accrued_rows(&hub, agent);
    assert_eq!(rows.len(), 1, "once, while it did not grow: {rows:?}");
    #[allow(clippy::cast_precision_loss)]
    let recorded = rows[0] as f64 / 1_000_000.0;
    assert!((recorded - total).abs() < 1e-6, "{recorded} vs {total}");

    let fresh = FakeProvider::new();
    let later = CloudHub::new(
        CloudConfig::defaults(),
        Arc::clone(&hub.store),
        dir.path().join("cloud-later"),
        Arc::new(fresh.clone()),
        AuraBinary::Installed,
    )
    .expect("hub");
    place_on(&later, &fresh, agent, MACHINE, MachineStatus::Running).await;
    assert!(later.cost(agent).expect("a machine").total().abs() < 1e-12);
    later.seed_meters().await;
    let resumed = later.cost(agent).expect("a machine").total();
    assert!((resumed - recorded).abs() < 1e-9, "{resumed} vs {recorded}");
}
