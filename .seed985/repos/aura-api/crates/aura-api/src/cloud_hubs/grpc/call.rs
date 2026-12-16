//! One boxd call: the channel to its endpoint, the bearer token, the
//! bound, and one retry after `UNAUTHENTICATED`.

use std::future::Future;
use std::time::Duration;

use tonic::metadata::MetadataValue;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

use super::proto::boxd_api_client::BoxdApiClient;
use super::{locked, wire, GrpcBoxd, CONNECT_TIMEOUT};
use crate::cloud_hubs::boxd::BoxdError;

/// The error for a call `op` boxd didn't answer within `timeout`.
pub(super) fn timed_out(op: &'static str, timeout: Duration) -> BoxdError {
    BoxdError::Unavailable {
        op,
        why: format!("no answer within {} s", timeout.as_secs()),
    }
}

impl GrpcBoxd {
    /// The home endpoint: account, key and fleet calls.
    pub(super) fn home(&self) -> String {
        self.shared.base_url.clone()
    }

    /// The endpoint of the machine called `name`: its region's, once
    /// seen, else the home one.
    pub(super) fn endpoint_of(&self, name: &str) -> String {
        locked(&self.shared.endpoints)
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.home())
    }

    /// Send later calls about `name` to `region`'s endpoint.
    pub(super) fn remember(&self, name: &str, region: &str) {
        let endpoint = wire::region_endpoint(&self.shared.base_url, region);
        locked(&self.shared.endpoints).insert(name.to_string(), endpoint);
    }

    /// The (lazily connecting) channel to `endpoint`.
    pub(super) fn channel(&self, op: &'static str, endpoint: &str) -> Result<Channel, BoxdError> {
        if let Some(channel) = locked(&self.shared.channels).get(endpoint) {
            return Ok(channel.clone());
        }
        let failed = |err: tonic::transport::Error| BoxdError::Failed {
            op,
            why: format!("endpoint {endpoint}: {err}"),
        };
        let mut builder = Endpoint::from_shared(endpoint.to_string())
            .map_err(failed)?
            .connect_timeout(CONNECT_TIMEOUT)
            .http2_keep_alive_interval(Duration::from_secs(30))
            .keep_alive_while_idle(true);
        if endpoint.starts_with("https://") {
            builder = builder
                .tls_config(ClientTlsConfig::new().with_native_roots())
                .map_err(failed)?;
        }
        let channel = builder.connect_lazy();
        locked(&self.shared.channels).insert(endpoint.to_string(), channel.clone());
        Ok(channel)
    }

    /// `message` with this key's bearer token and `timeout` as its
    /// deadline.
    pub(super) async fn request<T>(
        &self,
        message: T,
        timeout: Duration,
    ) -> Result<tonic::Request<T>, BoxdError> {
        let token = self.tokens.bearer().await?;
        let value =
            MetadataValue::try_from(format!("Bearer {}", token.expose())).map_err(|_| {
                BoxdError::Failed {
                    op: "token exchange",
                    why: "boxd's token is not valid header text".into(),
                }
            })?;
        let mut request = tonic::Request::new(message);
        request.metadata_mut().insert("authorization", value);
        request.set_timeout(timeout);
        Ok(request)
    }

    /// Drop the cached token after `UNAUTHENTICATED`, for one retry.
    pub(super) async fn forget_token(&self) {
        self.tokens.invalidate().await;
    }

    /// One unary call `op` on `endpoint` within `timeout`, retried once
    /// with a fresh token after an `UNAUTHENTICATED` answer.
    pub(super) async fn unary<Req, Resp, F, Fut>(
        &self,
        op: &'static str,
        endpoint: &str,
        message: Req,
        timeout: Duration,
        call: F,
    ) -> Result<Resp, BoxdError>
    where
        Req: Clone + Send,
        F: Fn(BoxdApiClient<Channel>, tonic::Request<Req>) -> Fut,
        Fut: Future<Output = Result<tonic::Response<Resp>, tonic::Status>>,
    {
        let channel = self.channel(op, endpoint)?;
        for attempt in 0..2 {
            let request = self.request(message.clone(), timeout).await?;
            let outcome = tokio::time::timeout(
                timeout + Duration::from_secs(1),
                call(BoxdApiClient::new(channel.clone()), request),
            )
            .await
            .map_err(|_| timed_out(op, timeout))?;
            match outcome {
                Ok(response) => return Ok(response.into_inner()),
                Err(status) if status.code() == tonic::Code::Unauthenticated && attempt == 0 => {
                    self.forget_token().await;
                }
                Err(status) => return Err(wire::status_error(op, &status)),
            }
        }
        Err(BoxdError::Failed {
            op,
            why: "boxd refused the key's token".into(),
        })
    }
}
