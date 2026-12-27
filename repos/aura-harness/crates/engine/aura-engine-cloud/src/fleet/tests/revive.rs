//! A node boxd's proxy can't reach, asked on its own machine: started
//! again and claimed when it is down there, its domain pinned back when
//! boxd sent it elsewhere, left alone when only the proxy is lost.

use super::*;
use crate::fleet::Revival;
use crate::proxy_port::ProxyPort;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// A fleet with `aa` placed, whose node answers on its machine when
/// `up`; with how many restarts and claims it got after placing.
async fn placed(
    up: bool,
) -> (
    Arc<VmFleet>,
    FakeProvider,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let (fleet, fake, _) = fleet(Duration::from_secs(300));
    let restarts = Arc::new(AtomicUsize::new(0));
    let claims = Arc::new(AtomicUsize::new(0));
    let alive = Arc::new(AtomicBool::new(up));
    let (r, c, a) = (
        Arc::clone(&restarts),
        Arc::clone(&claims),
        Arc::clone(&alive),
    );
    fake.on_exec(Arc::new(move |_, command, stdin| {
        if command == CLAIM_COMMAND {
            c.fetch_add(1, Ordering::SeqCst);
            let claim: NodeClaim =
                serde_json::from_slice(stdin.unwrap_or_default()).expect("claim");
            return claimed(&claim, NODE_PROTOCOL);
        }
        if command.contains("/health\" >/dev/null") && !command.contains("install_service") {
            let ok = a.load(Ordering::SeqCst);
            return crate::ExecOutput {
                exit_code: if ok { 0 } else { 7 },
                ..crate::ExecOutput::default()
            };
        }
        if command.contains("install_service aura-node.service") {
            r.fetch_add(1, Ordering::SeqCst);
            a.store(true, Ordering::SeqCst);
        }
        crate::ExecOutput::default()
    }));
    fleet
        .provision_reported(request("aa", MachineOrigin::Fresh), &BootReporter::none())
        .await
        .expect("placed");
    restarts.store(0, Ordering::SeqCst);
    claims.store(0, Ordering::SeqCst);
    (fleet, fake, restarts, claims)
}

#[tokio::test]
async fn a_node_down_on_its_machine_is_started_again_and_claimed() {
    let (fleet, _fake, restarts, claims) = placed(false).await;
    assert_eq!(
        fleet.revive_node("aa").await.expect("revived"),
        Revival::Restarted
    );
    assert_eq!(restarts.load(Ordering::SeqCst), 1);
    assert_eq!(
        claims.load(Ordering::SeqCst),
        1,
        "a restarted node starts unclaimed"
    );
}

#[tokio::test]
async fn a_node_up_on_its_machine_is_left_alone_as_a_proxy_fault() {
    let (fleet, fake, restarts, claims) = placed(true).await;
    assert_eq!(
        fake.proxy_port("aura-re36-aa"),
        ProxyPort::on_node(),
        "pinned as it was set up"
    );
    assert_eq!(
        fleet.revive_node("aa").await.expect("asked"),
        Revival::ProxyOnly
    );
    assert_eq!(restarts.load(Ordering::SeqCst), 0);
    assert_eq!(claims.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_node_up_on_its_machine_gets_back_the_domain_boxd_moved() {
    let (fleet, fake, restarts, claims) = placed(true).await;
    let vite = ProxyPort {
        port: 5173,
        locked: false,
    };
    fake.set_proxy_port("aura-re36-aa", vite);
    assert_eq!(
        fleet.revive_node("aa").await.expect("asked"),
        Revival::Repinned(Some(vite))
    );
    assert_eq!(fake.proxy_port("aura-re36-aa"), ProxyPort::on_node());
    assert_eq!(restarts.load(Ordering::SeqCst), 0, "the node was fine");
    assert_eq!(claims.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_node_that_wont_start_says_why_from_its_log() {
    let (fleet, fake, _, _) = placed(false).await;
    fake.on_exec(Arc::new(|_, command, _| crate::ExecOutput {
        exit_code: i32::from(command.contains("/health") || command.contains("install_service")),
        stdout: Vec::new(),
        stderr: if command.contains("install_service") {
            b"aura node did not come up\nError: cannot open store: locked".to_vec()
        } else {
            Vec::new()
        },
    }));
    let err = fleet.revive_node("aa").await.expect_err("won't start");
    assert!(
        err.to_string().contains("cannot open store: locked"),
        "{err}"
    );
}
