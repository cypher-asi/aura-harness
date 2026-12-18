//! The HTTP calls of a launch: one place that builds each request and
//! reads each answer, a [`LaunchView`] or the server's [`ErrorBody`].

use aura_launch::wire::{Capabilities, ErrorBody, LaunchView};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use uuid::Uuid;

use super::super::{CloudResult, ManagedProvider};
use crate::CloudError;

/// The longest answer read.
const MAX_ANSWER: usize = 256 * 1024;

/// One launch request.
#[derive(Debug, Clone, Copy)]
pub(super) enum Call {
    Start,
    Advance(Uuid),
    Ready(Uuid),
    Sleep(Uuid),
    Wake(Uuid),
    Cancel(Uuid),
}

impl Call {
    const fn op(self) -> &'static str {
        match self {
            Self::Start => "launch start",
            Self::Advance(_) => "launch advance",
            Self::Ready(_) => "launch ready",
            Self::Sleep(_) => "launch sleep",
            Self::Wake(_) => "launch wake",
            Self::Cancel(_) => "launch cancel",
        }
    }
}

impl ManagedProvider {
    /// The API's `/v1/cloud/launches` origin.
    fn launches(&self) -> String {
        self.endpoint
            .replace("/v1/cloud/fleet", "/v1/cloud/launches")
    }

    /// The API's launch capabilities; `None` when it refuses the request
    /// (404 from an API without launches), so it serves none. A 5xx or 408
    /// without an answer (a proxy, a killed function) is unanswered.
    pub(super) async fn capabilities(&self) -> CloudResult<Option<Capabilities>> {
        const OP: &str = "launch capabilities";
        let url = format!("{}/capabilities", self.launches());
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|err| self.request_error(OP, &err))?;
        let status = response.status();
        if status.is_server_error()
            || status == StatusCode::REQUEST_TIMEOUT
            || status == StatusCode::TOO_MANY_REQUESTS
        {
            return Err(CloudError::Transport {
                endpoint: "cloud launches".into(),
                message: format!("{OP} answered HTTP {status}"),
            });
        }
        if !status.is_success() {
            return Ok(None);
        }
        self.read_json(OP, response, 4096).await.map(Some)
    }

    pub(super) async fn launch_call(
        &self,
        call: Call,
        body: &(impl Serialize + Sync),
    ) -> CloudResult<LaunchView> {
        let base = self.launches();
        let (method, url) = match call {
            Call::Start => (Method::POST, base),
            Call::Advance(id) => (Method::POST, format!("{base}/{id}/advance")),
            Call::Ready(id) => (Method::POST, format!("{base}/{id}/ready")),
            Call::Sleep(id) => (Method::POST, format!("{base}/{id}/sleep")),
            Call::Wake(id) => (Method::POST, format!("{base}/{id}/wake")),
            Call::Cancel(id) => (Method::DELETE, format!("{base}/{id}")),
        };
        let token = self.zid_token().await?;
        let mut request = self
            .client
            .request(method.clone(), url)
            .bearer_auth(token.as_str());
        if method == Method::POST {
            request = request.json(body);
        }
        let response = request
            .send()
            .await
            .map_err(|err| self.request_error(call.op(), &err))?;
        self.launch_answer(call.op(), response).await
    }

    /// A view, or the server's failure. A 5xx without a failure body (a
    /// proxy, a killed function) is unanswered and may be retried.
    async fn launch_answer<T: DeserializeOwned>(
        &self,
        op: &'static str,
        response: reqwest::Response,
    ) -> CloudResult<T> {
        let status = response.status();
        if status == StatusCode::OK {
            return self.read_json(op, response, MAX_ANSWER).await;
        }
        match self.read_json::<ErrorBody>(op, response, MAX_ANSWER).await {
            Ok(body) => Err(CloudError::Launch(Box::new(body.error))),
            Err(_) if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT => {
                Err(CloudError::Transport {
                    endpoint: "cloud launches".into(),
                    message: format!("{op} answered HTTP {status}"),
                })
            }
            Err(error) => Err(error),
        }
    }
}
