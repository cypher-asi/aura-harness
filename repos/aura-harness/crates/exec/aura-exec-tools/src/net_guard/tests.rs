use super::*;
use crate::web::test_server::{Reply, TestServer};

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn classifies_local_and_private_addresses() {
    for addr in [
        "0.0.0.0",
        "0.1.2.3",
        "10.1.2.3",
        "100.64.0.1",
        "100.127.255.255",
        "127.0.0.1",
        "127.8.9.10",
        "169.254.169.254",
        "172.16.5.4",
        "172.31.255.255",
        "192.0.0.8",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.0.10",
        "198.18.0.1",
        "198.51.100.7",
        "203.0.113.9",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:0:10.0.0.1",
        "::10.0.0.1",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b:1::1",
        "2002:c0a8:0001::1",
        "100::1",
        "2001::1",
        "2001:db8::1",
        "3fff::1",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
    ] {
        assert!(!is_public_ip(ip(addr)), "{addr} should not be public");
    }
}

#[test]
fn classifies_public_addresses() {
    for addr in [
        "1.1.1.1",
        "8.8.8.8",
        "93.184.216.34",
        "100.63.255.255",
        "100.128.0.1",
        "172.15.0.1",
        "172.32.0.1",
        "192.169.0.1",
        "198.20.0.1",
        "::ffff:8.8.8.8",
        "64:ff9b::808:808",
        "2002:0808:0808::1",
        "2001:4860:4860::8888",
        "2606:4700:4700::1111",
    ] {
        assert!(is_public_ip(ip(addr)), "{addr} should be public");
    }
}

#[test]
fn checks_literal_hosts_and_localhost_names() {
    for url in [
        "http://127.0.0.1/",
        "http://2130706433/",
        "http://0x7f.1/",
        "http://169.254.169.254/latest/meta-data",
        "https://[::1]:8443/",
        "http://[::ffff:10.0.0.1]/",
        "http://localhost:3000/",
        "http://api.LOCALHOST./",
    ] {
        let url = Url::parse(url).unwrap();
        assert!(check_host(&url).is_err(), "{url} should be refused");
    }
    for url in [
        "https://example.com/",
        "http://8.8.8.8/",
        "https://[2606:4700:4700::1111]/",
    ] {
        let url = Url::parse(url).unwrap();
        assert!(check_host(&url).is_ok(), "{url} should pass");
    }
}

#[test]
fn keeps_only_public_resolved_addresses() {
    let addr = |s: &str| SocketAddr::new(ip(s), 443);
    assert_eq!(
        public_addrs("mixed.example", [addr("10.0.0.5"), addr("93.184.216.34")]),
        Ok(vec![addr("93.184.216.34")])
    );
    assert_eq!(
        public_addrs("internal.example", [addr("10.0.0.5"), addr("fd00::5")]),
        Err(PrivateAddress {
            host: "internal.example".into()
        })
    );
}

#[tokio::test]
async fn a_name_resolving_to_loopback_is_refused() {
    let err = PublicResolver
        .resolve("localhost".parse().unwrap())
        .await
        .err()
        .expect("localhost resolves only to loopback");
    assert_eq!(
        refused_host(&*err),
        Some(&PrivateAddress {
            host: "localhost".into()
        })
    );
}

#[tokio::test]
async fn guarded_client_never_connects_to_a_name_resolving_to_loopback() {
    let server = TestServer::start(vec![("/", Reply::ok("text/plain", "secret"))]).await;
    let client = public_client_builder().build().unwrap();
    let url = format!("http://localhost:{}/", server.addr.port());
    let err = client.get(&url).send().await.unwrap_err();
    assert!(refused_host(&err).is_some(), "{err:?}");
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn guarded_client_checks_every_redirect() {
    let target = TestServer::start(vec![("/", Reply::ok("text/plain", "secret"))]).await;
    let to_name = format!("http://localhost:{}/", target.addr.port());
    let server = TestServer::start(vec![
        (
            "/to-metadata",
            Reply::redirect("http://169.254.169.254/latest"),
        ),
        ("/to-name", Reply::redirect(&to_name)),
    ])
    .await;
    let client = public_client_builder().build().unwrap();
    // The first hop is a loopback literal, which no resolver sees; only
    // the redirect hops meet the guard.
    for path in ["/to-metadata", "/to-name"] {
        let err = client.get(server.url(path)).send().await.unwrap_err();
        assert!(refused_host(&err).is_some(), "{path}: {err:?}");
    }
    assert!(target.requests().is_empty());
}

#[test]
fn private_access_allows_configured_origins_and_their_loopback_aliases() {
    let url = |s: &str| Url::parse(s).unwrap();
    let access = PrivateAccess::origins(["http://127.0.0.1:19847", "not a url"]);
    assert!(access.allows(&url("http://127.0.0.1:19847/api/tools/x")));
    assert!(access.allows(&url("http://localhost:19847/api")));
    assert!(access.allows(&url("http://[::1]:19847/")));
    assert!(!access.allows(&url("http://127.0.0.1:8080/")));
    assert!(!access.allows(&url("https://127.0.0.1:19847/")));
    assert!(!access.allows(&url("http://10.0.0.1:19847/")));

    let internal = PrivateAccess::origins(["https://os.internal"]);
    assert!(internal.allows(&url("https://os.internal:443/x")));
    assert!(!internal.allows(&url("https://other.internal/x")));

    assert!(!PrivateAccess::default().allows(&url("http://127.0.0.1:19847/")));
    let any = PrivateAccess {
        any: true,
        ..PrivateAccess::default()
    };
    assert!(any.allows(&url("http://10.0.0.1/")));
}
