//! Every machine's domain stays on its node: pinned as a new machine is
//! set up, as one made before is next claimed, and as the queue runner's
//! is claimed. A server an agent starts there never takes it.

use super::*;
use crate::provider::{NewMachine, VmProvider};
use crate::proxy_port::ProxyPort;

/// Where boxd's detection leaves the domain of a machine made before
/// domains were pinned, once its agent starts Vite.
const ON_VITE: ProxyPort = ProxyPort {
    port: 5173,
    locked: false,
};

/// A new fleet over `fake`, as a restarted hub has, with `aa`'s machine
/// taken back.
async fn restarted_with_aa(fake: &FakeProvider) -> Arc<VmFleet> {
    let restarted = Arc::new(VmFleet::new(
        Arc::new(fake.clone()),
        Arc::new(MemoryLedger::default()),
        settings(Duration::from_secs(300)),
    ));
    restarted
        .adopt(
            "aa",
            "0://terminal/aa",
            "p1",
            "aura-re36-aa",
            "",
            Vec::new(),
            None,
        )
        .await
        .expect("adopt");
    restarted
}

#[tokio::test]
async fn a_new_machine_keeps_its_domain_on_its_node() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let (boot, mut rx) = BootReporter::channel();
    fleet
        .provision_reported(request("aa", MachineOrigin::Fresh), &boot)
        .await
        .expect("provision");
    assert_eq!(fake.proxy_port("aura-re36-aa"), ProxyPort::on_node());
    let events = format!("{:?}", drain(&mut rx));
    assert!(
        events.contains("its domain stays on the node's port 8080"),
        "{events}"
    );
    fake.listen("aura-re36-aa", 5173);
    assert_eq!(
        fake.proxy_port("aura-re36-aa"),
        ProxyPort::on_node(),
        "the agent's dev server doesn't take the domain"
    );
    assert_eq!(
        fake.calls_matching("PinProxyPort(").len(),
        1,
        "its claim leaves a pinned domain be"
    );
}

#[tokio::test]
async fn a_machine_made_before_gets_its_domain_back_at_its_next_claim() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fleet
        .provision(request("aa", MachineOrigin::Fresh))
        .await
        .expect("aa");
    fake.set_proxy_port("aura-re36-aa", ON_VITE);
    let restarted = restarted_with_aa(&fake).await;
    restarted.ensure_awake("aa").await.expect("claim");
    assert_eq!(fake.proxy_port("aura-re36-aa"), ProxyPort::on_node());
    restarted.claim("aa", &[]).await.expect("claimed again");
    assert_eq!(
        fake.calls_matching("PinProxyPort(").len(),
        2,
        "once as it was set up, then once per hub run"
    );
}

#[tokio::test]
async fn a_pin_boxd_refused_is_tried_again_at_the_next_claim() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    fake.refuse_proxy_pins(true);
    let (boot, mut rx) = BootReporter::channel();
    fleet
        .provision_reported(request("aa", MachineOrigin::Fresh), &boot)
        .await
        .expect("a refused pin doesn't cost the machine");
    let events = format!("{:?}", drain(&mut rx));
    assert!(
        events.contains("a server started there may take its domain until its next claim"),
        "{events}"
    );
    fake.listen("aura-re36-aa", 5173);
    assert_eq!(fake.proxy_port("aura-re36-aa"), ON_VITE);
    fake.refuse_proxy_pins(false);
    fleet.claim("aa", &[]).await.expect("claimed again");
    assert_eq!(fake.proxy_port("aura-re36-aa"), ProxyPort::on_node());
}

#[tokio::test]
async fn the_queue_runner_keeps_its_domain_on_its_node() {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let machine = fake
        .create(&NewMachine::named("aura-mq-p1"), &MachineOrigin::Fresh)
        .await
        .expect("created");
    fake.listen(&machine.name, 3000);
    fleet
        .claim_machine(&machine, None, aura_core_protocol::cloud::NodeRole::Runner)
        .await
        .expect("claimed");
    assert_eq!(fake.proxy_port(&machine.name), ProxyPort::on_node());
}
