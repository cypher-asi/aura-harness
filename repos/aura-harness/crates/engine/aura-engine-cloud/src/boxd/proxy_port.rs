//! A machine's domain pinned to one port in it: `ListProxies` says where
//! boxd's default proxy sends it, `SetProxyPort` pins it there.

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::CloudResult;
use crate::proto;
use crate::proxy_port::ProxyPort;

/// The port boxd forwards to while it has detected none.
const UNDETECTED_PORT: u32 = 8000;

/// Where `answer`'s default proxy sends its traffic: `None` when boxd
/// lists none.
pub(super) fn default_proxy_port(answer: &proto::ListProxiesResponse) -> Option<ProxyPort> {
    let proxy = answer.proxies.iter().find(|proxy| proxy.is_default)?;
    let port = [proxy.effective_port, proxy.port]
        .into_iter()
        .find(|port| *port > 0)
        .unwrap_or(UNDETECTED_PORT);
    Some(ProxyPort {
        port,
        locked: proxy.port_mode == "locked",
    })
}

/// The `SetProxyPort` request pinning `machine`'s default proxy (the one
/// no name addresses) to `port`.
pub(super) fn pin_request(machine: &str, port: u16) -> proto::SetProxyPortRequest {
    proto::SetProxyPortRequest {
        vm: machine.to_string(),
        port: port.to_string(),
        ..Default::default()
    }
}

impl BoxdProvider {
    /// [`crate::VmProvider::pin_proxy_port`]: read where `machine`'s
    /// default proxy sends its traffic, and pin it to `port` unless it is
    /// already. A failed read is only logged: the pin goes ahead.
    pub(super) async fn pin_port(
        &self,
        machine: &str,
        port: u16,
    ) -> CloudResult<Option<ProxyPort>> {
        let endpoint = self.endpoint_of(machine);
        let request = proto::ListProxiesRequest {
            vm: machine.to_string(),
            ..Default::default()
        };
        let listed = self
            .unary(
                "ListProxies",
                &endpoint,
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.list_proxies(r).await },
            )
            .await;
        let before = match listed {
            Ok(answer) => default_proxy_port(&answer),
            Err(err) => {
                tracing::debug!(%machine, error = %err, "couldn't read where the machine's domain points");
                None
            }
        };
        if before.is_some_and(|before| before.is_pinned_to(port)) {
            return Ok(before);
        }
        self.unary(
            "SetProxyPort",
            &endpoint,
            pin_request(machine, port),
            CALL_TIMEOUT,
            |mut c, r| async move { c.set_proxy_port(r).await },
        )
        .await?;
        Ok(before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(
        is_default: bool,
        port_mode: &str,
        port: u32,
        effective_port: u32,
    ) -> proto::ProxyInfo {
        proto::ProxyInfo {
            name: if is_default { "default" } else { "api" }.into(),
            is_default,
            port_mode: port_mode.into(),
            port,
            effective_port,
            ..Default::default()
        }
    }

    fn listed(proxies: Vec<proto::ProxyInfo>) -> proto::ListProxiesResponse {
        proto::ListProxiesResponse { proxies }
    }

    #[test]
    fn the_default_proxy_says_where_the_domain_points() {
        let moved = listed(vec![
            proxy(false, "locked", 3000, 3000),
            proxy(true, "auto", 5173, 5173),
        ]);
        assert_eq!(
            default_proxy_port(&moved),
            Some(ProxyPort {
                port: 5173,
                locked: false
            })
        );
        let pinned = listed(vec![proxy(true, "locked", 8080, 8080)]);
        assert_eq!(default_proxy_port(&pinned), Some(ProxyPort::on_node()));
        assert_eq!(
            default_proxy_port(&listed(vec![proxy(false, "auto", 3000, 3000)])),
            None
        );
    }

    #[test]
    fn an_older_answer_falls_back_to_its_stored_port_then_boxds_default() {
        let stored = listed(vec![proxy(true, "", 8080, 0)]);
        assert_eq!(
            default_proxy_port(&stored),
            Some(ProxyPort {
                port: 8080,
                locked: false
            })
        );
        let undetected = listed(vec![proxy(true, "", 0, 0)]);
        assert_eq!(
            default_proxy_port(&undetected).map(|port| port.port),
            Some(UNDETECTED_PORT)
        );
    }

    #[test]
    fn the_pin_names_the_machine_and_no_proxy() {
        let request = pin_request("aura-fen8-dff2", 8080);
        assert_eq!(request.vm, "aura-fen8-dff2");
        assert_eq!(request.port, "8080");
        assert!(
            request.name.is_empty(),
            "no name addresses the machine's default proxy"
        );
    }
}
