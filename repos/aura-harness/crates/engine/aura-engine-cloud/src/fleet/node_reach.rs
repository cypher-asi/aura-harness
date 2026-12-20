//! Why a request to a cloud node got no answer, said so the user can act
//! on it: a name that resolves to a private or local address (a DNS block
//! or captive filter on their network), a name that doesn't resolve, or a
//! refused connection. Anything else keeps the generic connectivity text.
//!
//! The node's name is looked up again only after a request has failed,
//! bounded by [`LOOKUP_LIMIT`], so a working start pays nothing. The
//! message names the host and the address it resolved to, never a body
//! or a credential.

use std::net::IpAddr;
use std::time::Duration;

use crate::host::is_private;

/// Longest the second lookup of a node's name may take.
const LOOKUP_LIMIT: Duration = Duration::from_secs(3);

/// What looking the node's name up again found.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lookup {
    /// Not looked up: the URL names an IP address, or has no host, or the
    /// lookup took too long to say anything
    Skipped,
    /// The addresses the name `host` resolved to
    Resolved {
        host: String,
        addresses: Vec<IpAddr>,
    },
    /// The name `host` did not resolve
    Failed { host: String },
}

/// How the request failed, as reqwest reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Transport {
    timed_out: bool,
    connect: bool,
    refused: bool,
}

/// Why `error`, a request to a node that got no answer, failed, as said
/// to the user.
pub(super) async fn describe(error: &reqwest::Error) -> String {
    let lookup = match error.url() {
        Some(url) => look_up(url).await,
        None => Lookup::Skipped,
    };
    let transport = Transport {
        timed_out: error.is_timeout(),
        connect: error.is_connect(),
        refused: is_refused(error),
    };
    classify(&lookup, transport)
}

/// Look `url`'s host name up again; an IP literal is not looked up.
async fn look_up(url: &reqwest::Url) -> Lookup {
    let Some(host) = url.host_str() else {
        return Lookup::Skipped;
    };
    if host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() {
        return Lookup::Skipped;
    }
    let port = url.port_or_known_default().unwrap_or(443);
    match tokio::time::timeout(LOOKUP_LIMIT, tokio::net::lookup_host((host, port))).await {
        Ok(Ok(addresses)) => Lookup::Resolved {
            host: host.to_string(),
            addresses: addresses.map(|address| address.ip()).collect(),
        },
        Ok(Err(_)) => Lookup::Failed {
            host: host.to_string(),
        },
        Err(_) => Lookup::Skipped,
    }
}

/// Whether the connection was refused, somewhere in `error`'s causes.
fn is_refused(error: &reqwest::Error) -> bool {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(error);
    while let Some(now) = cause {
        if (now.downcast_ref::<std::io::Error>())
            .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            return true;
        }
        cause = now.source();
    }
    false
}

/// Whether a public node's name resolving to `ip` means something on the
/// way redirects it: public names never resolve to such addresses.
fn is_redirected(ip: &IpAddr) -> bool {
    is_private(ip) || ip.is_unspecified()
}

/// The message for a failure `transport` whose lookup found `lookup`. A
/// private address wins over every other cause: it explains them all.
fn classify(lookup: &Lookup, transport: Transport) -> String {
    if let Lookup::Resolved { host, addresses } = lookup {
        if let Some(ip) = addresses.iter().find(|ip| is_redirected(ip)) {
            return format!(
                "the node's name {host} resolved to {ip}, a private or local address, so a DNS block \
                 or captive filter on this network (often a router's security or content \
                 filter) is redirecting it; allow the name there or try another network"
            );
        }
    }
    if let (Lookup::Failed { host }, true) = (lookup, transport.connect) {
        return format!("the node's name {host} did not resolve; check this computer's DNS");
    }
    if transport.refused {
        return "the node refused the connection; check connectivity or a firewall on this network"
            .to_string();
    }
    if transport.timed_out {
        "node request timed out after 10s; check connectivity".to_string()
    } else {
        "node request failed; check connectivity".to_string()
    }
}

#[cfg(test)]
mod tests;
