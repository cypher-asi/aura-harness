//! The client IP that per-IP limits key on.
//!
//! The socket peer address by default. `X-Forwarded-For` is read only
//! when `TRUSTED_PROXY_HOPS` says how many reverse proxies in front of
//! the gateway append to it, and then from the right: everything left
//! of the hops' own entries is whatever the client chose to send.

use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

/// The env var naming how many trusted reverse proxies append to
/// `X-Forwarded-For`, the socket peer included. Unset or `0` ignores
/// the header.
pub const TRUSTED_PROXY_HOPS_ENV: &str = "TRUSTED_PROXY_HOPS";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrustedProxies {
    hops: usize,
}

impl TrustedProxies {
    pub fn new(hops: usize) -> Self {
        Self { hops }
    }

    /// Reads [`TRUSTED_PROXY_HOPS_ENV`]; unset or empty is `0`.
    pub fn from_env() -> Result<Self, String> {
        Self::from_value(std::env::var(TRUSTED_PROXY_HOPS_ENV).ok().as_deref())
    }

    /// `value`, the setting [`TRUSTED_PROXY_HOPS_ENV`] names when it is
    /// set; `None` or empty is `0`.
    pub fn from_value(value: Option<&str>) -> Result<Self, String> {
        match value.map(str::trim) {
            Some(value) if !value.is_empty() => value
                .parse()
                .map(Self::new)
                .map_err(|_| format!("{TRUSTED_PROXY_HOPS_ENV} must be a non-negative integer")),
            _ => Ok(Self::default()),
        }
    }

    pub fn hops(&self) -> usize {
        self.hops
    }

    /// The client address for a request from `peer`. With `n` hops the
    /// client is the `n`th `X-Forwarded-For` entry from the right; with
    /// fewer entries than that, all of them were written by trusted
    /// proxies and the left-most is the furthest one known. An entry
    /// that is not an IP address falls back to the peer.
    pub fn client_ip(&self, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
        if self.hops == 0 {
            return peer.ip();
        }
        let entries: Vec<&[u8]> = headers
            .get_all("x-forwarded-for")
            .iter()
            .flat_map(|value| value.as_bytes().split(|&b| b == b','))
            .collect();
        let Some(entry) = entries
            .len()
            .checked_sub(self.hops)
            .map_or(entries.first(), |index| entries.get(index))
        else {
            return peer.ip();
        };
        std::str::from_utf8(entry)
            .ok()
            .and_then(|entry| entry.trim().parse().ok())
            .unwrap_or_else(|| peer.ip())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const PEER: &str = "10.0.0.5:41000";

    fn headers(forwarded_for: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in forwarded_for {
            headers.append("x-forwarded-for", HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn client(hops: usize, forwarded_for: &[&str]) -> String {
        TrustedProxies::new(hops)
            .client_ip(&headers(forwarded_for), PEER.parse().unwrap())
            .to_string()
    }

    #[test]
    fn without_trusted_hops_forwarded_headers_are_ignored() {
        assert_eq!(client(0, &["203.0.113.9"]), "10.0.0.5");
        assert_eq!(client(0, &["203.0.113.9, 198.51.100.1"]), "10.0.0.5");
        assert_eq!(client(0, &[]), "10.0.0.5");
    }

    #[test]
    fn one_hop_takes_the_right_most_entry() {
        assert_eq!(client(1, &["203.0.113.9"]), "203.0.113.9");
        assert_eq!(client(1, &["192.0.2.44, 203.0.113.9"]), "203.0.113.9");
    }

    #[test]
    fn render_chain_skips_its_proxies_and_the_spoofed_entries() {
        // Render: the client's own entries, then the real client,
        // Cloudflare and Render's load balancer.
        assert_eq!(
            client(3, &["81.107.0.110, 172.71.1.2, 10.1.2.3"]),
            "81.107.0.110"
        );
        assert_eq!(
            client(
                3,
                &["192.0.2.44, 192.0.2.45,81.107.0.110, 172.71.1.2, 10.1.2.3"]
            ),
            "81.107.0.110"
        );
    }

    #[test]
    fn repeated_header_lines_count_as_one_list() {
        assert_eq!(
            client(2, &["192.0.2.44, 81.107.0.110", "172.71.1.2"]),
            "81.107.0.110"
        );
    }

    #[test]
    fn fewer_entries_than_hops_takes_the_left_most() {
        assert_eq!(client(3, &["81.107.0.110, 172.71.1.2"]), "81.107.0.110");
    }

    #[test]
    fn a_missing_or_malformed_entry_falls_back_to_the_peer() {
        assert_eq!(client(1, &[]), "10.0.0.5");
        assert_eq!(client(1, &["203.0.113.9, not-an-ip"]), "10.0.0.5");
        assert_eq!(client(1, &["203.0.113.9, "]), "10.0.0.5");
    }

    #[test]
    fn ipv6_entries_parse() {
        assert_eq!(client(1, &["192.0.2.44, 2001:db8::7"]), "2001:db8::7");
    }
}
