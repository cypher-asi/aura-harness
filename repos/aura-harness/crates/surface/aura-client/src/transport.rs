//! The authenticated account API. Remote origins require TLS; a local
//! development service may bind to loopback.
use super::{Command, Snapshot};
use anyhow::{bail, Context};
use reqwest::{Client, StatusCode, Url};
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
pub struct Endpoint {
    http: Client,
    base: Url,
}

impl Endpoint {
    pub fn new(origin: &str) -> anyhow::Result<Self> {
        let base = Url::parse(origin).context("Invalid account service URL")?;
        let loopback = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(base.scheme() == "https" || (loopback && base.scheme() == "http"))
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.path() != "/"
        {
            bail!("Use an HTTPS service origin, or HTTP on loopback for development");
        }
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(35))
            .build()?;
        Ok(Self { http, base })
    }

    pub fn origin(&self) -> &str {
        self.base.as_str()
    }

    pub async fn snapshot(
        &self,
        token: &str,
        after: Option<Uuid>,
    ) -> anyhow::Result<Option<Snapshot>> {
        let mut req = self
            .http
            .get(self.base.join("v1/account/state")?)
            .bearer_auth(token);
        if let Some(after) = after {
            req = req.query(&[("after", after)]);
        }
        let response = req.send().await?.error_for_status()?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        Ok(Some(response.json().await?))
    }

    pub async fn command(&self, token: &str, cmd: &Command) -> anyhow::Result<()> {
        let response = self
            .http
            .post(self.base.join("v1/account/commands")?)
            .bearer_auth(token)
            .json(cmd)
            .send()
            .await?
            .error_for_status()?;
        anyhow::ensure!(
            response.status() == StatusCode::NO_CONTENT,
            "Unexpected command response: {}",
            response.status()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokens_go_only_to_a_single_trusted_origin() {
        for url in [
            "http://example.org",
            "https://u:p@example.org",
            "https://example.org/x",
            "file:///tmp",
        ] {
            assert!(Endpoint::new(url).is_err());
        }
        assert!(Endpoint::new("http://127.0.0.1:8011").is_ok());
        assert!(Endpoint::new("https://example.org").is_ok());
    }
}
