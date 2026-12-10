//! Keeping fetches of URLs a model or user supplied off local and private
//! networks.
//!
//! A guarded client resolves names through [`PublicResolver`] and connects
//! only to the public addresses it returned, so a name cannot pass a check
//! and then rebind to a private address for the connection. Literal
//! addresses never reach a resolver: [`check_host`] covers them, on the
//! first URL and (through [`redirect_policy`]) on every redirect.

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{ClientBuilder, Url};
use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

/// Redirects a guarded client follows before giving up.
pub const MAX_REDIRECTS: usize = 5;

/// A URL's host is, or only resolves to, a local or private address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{host}` is a local or private address")]
pub struct PrivateAddress {
    pub host: String,
}

/// Whether `ip` is a public unicast address: not loopback, private,
/// link-local, carrier-grade NAT, unique-local, multicast, unspecified,
/// documentation, benchmarking or reserved, nor an IPv6 address carrying
/// such an IPv4 address.
#[must_use]
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let special = ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_broadcast()
        || a == 0
        // Shared address space (carrier-grade NAT), 100.64.0.0/10.
        || (a == 100 && (64..128).contains(&b))
        // IETF protocol assignments, 192.0.0.0/24.
        || (a == 192 && b == 0 && c == 0)
        // 6to4 relay anycast, 192.88.99.0/24.
        || (a == 192 && b == 88 && c == 99)
        // Benchmarking, 198.18.0.0/15.
        || (a == 198 && (18..20).contains(&b))
        // Reserved, 240.0.0.0/4.
        || a >= 240;
    !special
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = embedded_v4(ip) {
        return is_public_v4(v4);
    }
    let s = ip.segments();
    let special = ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        // Unique local, fc00::/7.
        || (s[0] & 0xfe00) == 0xfc00
        // Link-local fe80::/10 and the deprecated site-local fec0::/10.
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] & 0xffc0) == 0xfec0
        // Discard-only, 100::/64.
        || (s[0] == 0x100 && s[1..4] == [0, 0, 0])
        // Local-use NAT64, 64:ff9b:1::/48.
        || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)
        // Teredo 2001::/32 (hides an IPv4 address) and documentation
        // 2001:db8::/32 and 3fff::/20.
        || (s[0] == 0x2001 && (s[1] == 0 || s[1] == 0xdb8))
        || (s[0] == 0x3fff && s[1] < 0x1000);
    !special
}

/// The IPv4 address an IPv6 address stands for: mapped `::ffff:0:0/96`,
/// translated `::ffff:0:0:0/96`, compatible `::/96`, NAT64 `64:ff9b::/96`
/// or 6to4 `2002::/16`.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let o = ip.octets();
    let tail = Ipv4Addr::new(o[12], o[13], o[14], o[15]);
    match ip.segments() {
        [0, 0, 0, 0, 0, 0xffff, ..]
        | [0, 0, 0, 0, 0xffff, 0, ..]
        | [0x64, 0xff9b, 0, 0, 0, 0, ..] => Some(tail),
        [0, 0, 0, 0, 0, 0, ..] if !ip.is_loopback() && !ip.is_unspecified() => Some(tail),
        [0x2002, ..] => Some(Ipv4Addr::new(o[2], o[3], o[4], o[5])),
        _ => None,
    }
}

/// Refuse a URL whose host is a literal non-public address or a
/// `localhost` name. Other names are checked when a guarded client
/// resolves them.
///
/// # Errors
/// When the host is local or private.
pub fn check_host(url: &Url) -> Result<(), PrivateAddress> {
    let Some(host) = url.host_str() else {
        return Ok(());
    };
    let private = match host_ip(host) {
        Some(ip) => !is_public_ip(ip),
        None => is_localhost_name(host),
    };
    if private {
        return Err(PrivateAddress {
            host: host.to_string(),
        });
    }
    Ok(())
}

/// The address a URL host names, if it is a literal; `Url` writes IPv6
/// hosts in brackets.
fn host_ip(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

fn is_localhost_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost")
}

/// Resolves names with the system resolver and returns only their public
/// addresses; a name with none fails with [`PrivateAddress`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let public = public_addrs(&host, found)?;
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// The public addresses among those `host` resolved to.
///
/// # Errors
/// When it resolved only to local or private addresses.
pub fn public_addrs(
    host: &str,
    found: impl IntoIterator<Item = SocketAddr>,
) -> Result<Vec<SocketAddr>, PrivateAddress> {
    let (public, private): (Vec<_>, Vec<_>) = found.into_iter().partition(|a| is_public_ip(a.ip()));
    if public.is_empty() && !private.is_empty() {
        return Err(PrivateAddress {
            host: host.to_string(),
        });
    }
    Ok(public)
}

/// `builder`, made to connect only to public addresses. Proxies are off
/// because a proxy would resolve the name itself, past the check.
pub fn public_only(builder: ClientBuilder) -> ClientBuilder {
    builder.dns_resolver(Arc::new(PublicResolver)).no_proxy()
}

/// A redirect policy that runs [`check_host`] on every hop and stops
/// after `max` redirects.
#[must_use]
pub fn redirect_policy(max: usize) -> Policy {
    Policy::custom(move |attempt| {
        if attempt.previous().len() >= max {
            return attempt.error(format!("stopped after {max} redirects"));
        }
        match check_host(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(e) => attempt.error(e),
        }
    })
}

/// A client builder for URLs a model or user supplied: [`public_only`]
/// with [`redirect_policy`].
pub fn public_client_builder() -> ClientBuilder {
    public_only(reqwest::Client::builder()).redirect(redirect_policy(MAX_REDIRECTS))
}

/// The [`PrivateAddress`] refusal somewhere in `err`'s source chain.
#[must_use]
pub fn refused_host<'a>(err: &'a (dyn Error + 'static)) -> Option<&'a PrivateAddress> {
    let mut next = Some(err);
    while let Some(e) = next {
        if let Some(refused) = e.downcast_ref::<PrivateAddress>() {
            return Some(refused);
        }
        next = e.source();
    }
    None
}

/// The local or private addresses a caller may still reach, for services
/// the operator runs on them. Everything else must be public.
#[derive(Debug, Clone, Default)]
pub struct PrivateAccess {
    /// Any address, for tests and local development.
    pub any: bool,
    /// Services by origin. Loopback hosts match each other, so
    /// `http://127.0.0.1:19847` also allows `http://localhost:19847`.
    pub origins: Vec<Url>,
}

impl PrivateAccess {
    /// Allow the origins of `urls`, skipping any that don't parse.
    #[must_use]
    pub fn origins<'a>(urls: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            any: false,
            origins: urls
                .into_iter()
                .filter_map(|u| Url::parse(u).ok())
                .collect(),
        }
    }

    /// Whether `url` may be fetched without the public-address check.
    #[must_use]
    pub fn allows(&self, url: &Url) -> bool {
        self.any || self.origins.iter().any(|o| same_service(o, url))
    }
}

fn same_service(a: &Url, b: &Url) -> bool {
    if a.origin() == b.origin() {
        return true;
    }
    a.scheme() == b.scheme()
        && a.port_or_known_default() == b.port_or_known_default()
        && is_loopback_host(a)
        && is_loopback_host(b)
}

fn is_loopback_host(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host_ip(host).map_or_else(|| is_localhost_name(host), |ip| ip.is_loopback())
    })
}

#[cfg(test)]
mod tests;
