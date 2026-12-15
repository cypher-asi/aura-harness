//! A machine's named proxies, the routes of its preview links:
//! `ListProxies` reads them, `CreateProxy` makes one, `SetProxyPort`
//! moves one and `DeleteProxy` removes it. The machine's own domain, the
//! default proxy, is never touched here ([`crate::proxy_port`]).

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::{CloudError, CloudResult};
use crate::proto;
use crate::provider::NamedProxy;

/// The named proxies of a `ListProxies` answer: every one but the default.
pub(super) fn named(answer: &proto::ListProxiesResponse) -> Vec<NamedProxy> {
    answer
        .proxies
        .iter()
        .filter(|proxy| !proxy.is_default && !proxy.name.is_empty())
        .map(|proxy| NamedProxy {
            name: proxy.name.clone(),
            port: [proxy.effective_port, proxy.port]
                .into_iter()
                .find(|port| *port > 0)
                .and_then(|port| u16::try_from(port).ok())
                .unwrap_or(0),
            domain: proxy.domain.clone(),
        })
        .collect()
}

impl BoxdProvider {
    /// [`crate::VmProvider::named_proxies`].
    pub(super) async fn list_named(&self, machine: &str) -> CloudResult<Vec<NamedProxy>> {
        let request = proto::ListProxiesRequest {
            vm: machine.to_string(),
            ..Default::default()
        };
        let answer = self
            .unary(
                "ListProxies",
                &self.endpoint_of(machine),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.list_proxies(r).await },
            )
            .await?;
        Ok(named(&answer))
    }

    /// [`crate::VmProvider::open_proxy`]: move `name` to `port` when it
    /// exists, else make it; its domain as boxd says.
    pub(super) async fn open_named(
        &self,
        machine: &str,
        name: &str,
        port: u16,
    ) -> CloudResult<String> {
        let existing = self
            .list_named(machine)
            .await?
            .into_iter()
            .find(|proxy| proxy.name == name);
        if let Some(proxy) = existing {
            if proxy.port != port {
                self.move_named(machine, name, port).await?;
            }
            return Ok(proxy.domain);
        }
        let endpoint = self.endpoint_of(machine);
        let request = proto::CreateProxyRequest {
            name: name.to_string(),
            port: u32::from(port),
            vm: machine.to_string(),
            ..Default::default()
        };
        let made = self
            .unary(
                "CreateProxy",
                &endpoint,
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.create_proxy(r).await },
            )
            .await?;
        if !made.domain.is_empty() {
            return Ok(made.domain);
        }
        self.list_named(machine)
            .await?
            .into_iter()
            .find(|proxy| proxy.name == name && !proxy.domain.is_empty())
            .map(|proxy| proxy.domain)
            .ok_or_else(|| CloudError::InvalidResponse {
                op: "CreateProxy",
                message: format!("boxd gave {machine}'s proxy {name} no domain"),
            })
    }

    async fn move_named(&self, machine: &str, name: &str, port: u16) -> CloudResult<()> {
        let request = proto::SetProxyPortRequest {
            name: name.to_string(),
            port: port.to_string(),
            vm: machine.to_string(),
            ..Default::default()
        };
        self.unary(
            "SetProxyPort",
            &self.endpoint_of(machine),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.set_proxy_port(r).await },
        )
        .await
        .map(|_| ())
    }

    /// [`crate::VmProvider::close_proxy`]; one that is gone is not an
    /// error.
    pub(super) async fn close_named(&self, machine: &str, name: &str) -> CloudResult<()> {
        let request = proto::DeleteProxyRequest {
            name: name.to_string(),
            vm: machine.to_string(),
            ..Default::default()
        };
        match self
            .unary(
                "DeleteProxy",
                &self.endpoint_of(machine),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.delete_proxy(r).await },
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if err.is_not_found() => Ok(()),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_proxy_is_not_a_named_one() {
        let answer = proto::ListProxiesResponse {
            proxies: vec![
                proto::ProxyInfo {
                    name: "default".into(),
                    is_default: true,
                    port: 8080,
                    domain: "aura-ab.boxd.sh".into(),
                    ..Default::default()
                },
                proto::ProxyInfo {
                    name: "web".into(),
                    port: 41000,
                    effective_port: 41000,
                    domain: "web-aura-ab.boxd.sh".into(),
                    ..Default::default()
                },
            ],
        };
        assert_eq!(
            named(&answer),
            vec![NamedProxy {
                name: "web".into(),
                port: 41000,
                domain: "web-aura-ab.boxd.sh".into(),
            }]
        );
    }
}
