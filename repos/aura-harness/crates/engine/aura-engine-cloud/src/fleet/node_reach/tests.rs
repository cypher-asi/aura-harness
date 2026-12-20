use super::*;

const NONE: Transport = Transport {
    timed_out: false,
    connect: false,
    refused: false,
};
const CONNECT: Transport = Transport {
    connect: true,
    ..NONE
};
const REFUSED: Transport = Transport {
    connect: true,
    refused: true,
    ..NONE
};
const TIMED_OUT: Transport = Transport {
    timed_out: true,
    ..NONE
};

fn resolved(addresses: &[&str]) -> Lookup {
    Lookup::Resolved {
        host: "aura-vm-a.boxd.sh".into(),
        addresses: addresses.iter().map(|ip| ip.parse().unwrap()).collect(),
    }
}

const PRIVATE: &str = "the node's name aura-vm-a.boxd.sh resolved to 192.168.4.1, a private or \
     local address, so a DNS block or captive filter on this network (often a router's security \
     or content filter) is redirecting it; allow the name there or try another network";
const UNRESOLVED: &str =
    "the node's name aura-vm-a.boxd.sh did not resolve; check this computer's DNS";
const REFUSED_TEXT: &str =
    "the node refused the connection; check connectivity or a firewall on this network";
const TIMED_OUT_TEXT: &str = "node request timed out after 10s; check connectivity";
const FAILED_TEXT: &str = "node request failed; check connectivity";

#[test]
fn each_failure_gets_the_message_for_its_cause() {
    let failed = Lookup::Failed {
        host: "aura-vm-a.boxd.sh".into(),
    };
    let cases = [
        (resolved(&["192.168.4.1"]), CONNECT, PRIVATE),
        (resolved(&["34.120.7.9", "192.168.4.1"]), REFUSED, PRIVATE),
        (resolved(&["192.168.4.1"]), TIMED_OUT, PRIVATE),
        (resolved(&["34.120.7.9"]), REFUSED, REFUSED_TEXT),
        (resolved(&["34.120.7.9"]), TIMED_OUT, TIMED_OUT_TEXT),
        (resolved(&["34.120.7.9"]), NONE, FAILED_TEXT),
        (failed.clone(), CONNECT, UNRESOLVED),
        (failed, TIMED_OUT, TIMED_OUT_TEXT),
        (Lookup::Skipped, REFUSED, REFUSED_TEXT),
        (Lookup::Skipped, CONNECT, FAILED_TEXT),
        (Lookup::Skipped, TIMED_OUT, TIMED_OUT_TEXT),
    ];
    for (lookup, transport, want) in cases {
        assert_eq!(
            classify(&lookup, transport),
            want,
            "{lookup:?} {transport:?}"
        );
    }
}

#[test]
fn private_local_and_unspecified_addresses_are_redirects_and_public_ones_are_not() {
    for ip in [
        "192.168.4.1",
        "10.0.0.1",
        "172.16.0.1",
        "127.0.0.1",
        "169.254.1.1",
        "100.64.0.1",
        "0.0.0.0",
        "::",
        "::1",
        "fd00::1",
        "fe80::1",
    ] {
        assert!(is_redirected(&ip.parse().unwrap()), "{ip}");
    }
    for ip in ["34.120.7.9", "8.8.8.8", "2606:4700::1111"] {
        assert!(!is_redirected(&ip.parse().unwrap()), "{ip}");
    }
}

/// A loopback port nothing listens on.
fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

async fn failure(url: &str) -> reqwest::Error {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    (client.get(url))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .unwrap_err()
}

#[tokio::test]
async fn a_closed_port_at_an_address_reads_as_refused() {
    let error = failure(&format!("http://127.0.0.1:{}/v1", closed_port())).await;
    assert_eq!(describe(&error).await, REFUSED_TEXT);
}

#[tokio::test]
async fn a_name_that_resolves_to_a_local_address_reads_as_a_dns_block() {
    let error = failure(&format!("http://localhost:{}/v1", closed_port())).await;
    let said = describe(&error).await;
    assert!(
        said.starts_with("the node's name localhost resolved to ")
            && said.contains("a private or local address, so a DNS block or captive filter"),
        "{said}"
    );
}
